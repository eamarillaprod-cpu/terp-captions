use crate::config::PaneId;
use crate::stt::{ConnectionState, StatusPayload, SttCommand, SttEvent, TranscriptPayload};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

#[derive(Debug, Deserialize)]
struct DeepgramMessage {
    #[serde(rename = "type")]
    msg_type: Option<String>,
    is_final: Option<bool>,
    speech_final: Option<bool>,
    channel: Option<DeepgramChannel>,
}

#[derive(Debug, Deserialize)]
struct DeepgramChannel {
    alternatives: Vec<DeepgramAlternative>,
}

#[derive(Debug, Deserialize)]
struct DeepgramAlternative {
    transcript: String,
}

pub fn build_deepgram_url(language: &str, keyterms: &[String]) -> Result<Url, String> {
    let mut url = Url::parse("wss://api.deepgram.com/v1/listen")
        .map_err(|e| format!("Invalid Deepgram URL: {e}"))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("model", "nova-3");
        qp.append_pair("language", language);
        qp.append_pair("encoding", "linear16");
        qp.append_pair("sample_rate", "16000");
        qp.append_pair("channels", "1");
        qp.append_pair("interim_results", "true");
        qp.append_pair("punctuate", "true");
        qp.append_pair("smart_format", "true");
        qp.append_pair("endpointing", "300");
        for term in keyterms {
            let trimmed = term.trim();
            if !trimmed.is_empty() {
                qp.append_pair("keyterm", trimmed);
            }
        }
    }
    Ok(url)
}

pub fn spawn_deepgram_session(
    pane: PaneId,
    language: String,
    api_key: String,
    keyterms: Vec<String>,
    event_tx: mpsc::Sender<SttEvent>,
) -> mpsc::Sender<SttCommand> {
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SttCommand>(128);

    tokio::spawn(async move {
        let mut backoff_ms = 600u64;

        'reconnect: loop {
            let _ = event_tx
                .send(SttEvent::Status(StatusPayload {
                    state: ConnectionState::Connecting,
                    message: format!("Conectando Deepgram ({language})..."),
                }))
                .await;

            let url = match build_deepgram_url(&language, &keyterms) {
                Ok(u) => u,
                Err(err) => {
                    let _ = event_tx
                        .send(SttEvent::Status(StatusPayload {
                            state: ConnectionState::Error,
                            message: err,
                        }))
                        .await;
                    break;
                }
            };

            let mut request = match url.as_str().into_client_request() {
                Ok(req) => req,
                Err(err) => {
                    let _ = event_tx
                        .send(SttEvent::Status(StatusPayload {
                            state: ConnectionState::Error,
                            message: format!("Error construyendo solicitud WS: {err}"),
                        }))
                        .await;
                    break;
                }
            };

            let auth_header = match HeaderValue::from_str(&format!("Token {}", api_key.trim())) {
                Ok(val) => val,
                Err(_) => {
                    let _ = event_tx
                        .send(SttEvent::Status(StatusPayload {
                            state: ConnectionState::Error,
                            message: "API Key de Deepgram inválida (caracteres no válidos)".into(),
                        }))
                        .await;
                    break;
                }
            };
            request.headers_mut().insert("Authorization", auth_header);

            let ws_stream = match connect_async(request).await {
                Ok((stream, _)) => stream,
                Err(err) => {
                    let _ = event_tx
                        .send(SttEvent::Status(StatusPayload {
                            state: ConnectionState::Error,
                            message: format!("Error de conexión Deepgram: {err}"),
                        }))
                        .await;

                    // Wait for either reconnect backoff or FinalizeAndClose
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {
                            backoff_ms = (backoff_ms * 2).min(8000);
                            continue 'reconnect;
                        }
                        cmd = cmd_rx.recv() => {
                            match cmd {
                                None | Some(SttCommand::FinalizeAndClose) => break 'reconnect,
                                Some(SttCommand::Audio(_)) => {
                                    backoff_ms = (backoff_ms * 2).min(8000);
                                    continue 'reconnect;
                                }
                            }
                        }
                    }
                }
            };

            backoff_ms = 600;
            let _ = event_tx
                .send(SttEvent::Status(StatusPayload {
                    state: ConnectionState::Listening,
                    message: format!("Escuchando ({language})"),
                }))
                .await;

            let (mut ws_sink, mut ws_read) = ws_stream.split();
            let mut keepalive_interval = tokio::time::interval(Duration::from_secs(8));
            keepalive_interval.tick().await; // consume immediate tick

            let mut graceful_close = false;

            loop {
                tokio::select! {
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(SttCommand::Audio(pcm)) => {
                                if !pcm.is_empty() {
                                    if ws_sink.send(Message::Binary(pcm.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                            Some(SttCommand::FinalizeAndClose) | None => {
                                graceful_close = true;
                                let _ = ws_sink
                                    .send(Message::Text(r#"{"type":"Finalize"}"#.into()))
                                    .await;
                                // Wait briefly for Deepgram's final flush before closing socket.
                                let flush_deadline = tokio::time::Instant::now() + Duration::from_millis(380);
                                while tokio::time::Instant::now() < flush_deadline {
                                    let remaining = flush_deadline.saturating_duration_since(tokio::time::Instant::now());
                                    match tokio::time::timeout(remaining, ws_read.next()).await {
                                        Ok(Some(Ok(Message::Text(txt)))) => {
                                            if let Some(payload) = parse_deepgram_payload(pane, &language, &txt) {
                                                let done = payload.is_final;
                                                let _ = event_tx.send(SttEvent::Transcript(payload)).await;
                                                if done {
                                                    break;
                                                }
                                            }
                                        }
                                        _ => break,
                                    }
                                }
                                let _ = ws_sink
                                    .send(Message::Text(r#"{"type":"CloseStream"}"#.into()))
                                    .await;
                                let _ = ws_sink.close().await;
                                break;
                            }
                        }
                    }
                    _ = keepalive_interval.tick() => {
                        if ws_sink
                            .send(Message::Text(r#"{"type":"KeepAlive"}"#.into()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    msg = ws_read.next() => {
                        match msg {
                            Some(Ok(Message::Text(txt))) => {
                                if let Some(payload) = parse_deepgram_payload(pane, &language, &txt) {
                                    let _ = event_tx.send(SttEvent::Transcript(payload)).await;
                                }
                            }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }

            if graceful_close {
                break 'reconnect;
            }
            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
            backoff_ms = (backoff_ms * 2).min(8000);
        }
    });

    cmd_tx
}

fn parse_deepgram_payload(pane: PaneId, language: &str, raw: &str) -> Option<TranscriptPayload> {
    let parsed: DeepgramMessage = serde_json::from_str(raw).ok()?;
    if parsed.msg_type.as_deref() != Some("Results") {
        return None;
    }
    let transcript = parsed
        .channel?
        .alternatives
        .into_iter()
        .next()?
        .transcript;
    if transcript.trim().is_empty() {
        return None;
    }
    Some(TranscriptPayload {
        pane,
        language: language.to_string(),
        text: transcript,
        is_final: parsed.is_final.unwrap_or(false),
        speech_final: parsed.speech_final.unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nova3_url_with_es_419_and_keyterms() {
        let url = build_deepgram_url("es-419", &["cardiología".into(), " ".into(), "MRI".into()])
            .expect("url builds");
        let s = url.as_str();
        assert!(s.contains("model=nova-3"));
        assert!(s.contains("language=es-419"));
        assert!(s.contains("encoding=linear16"));
        assert!(s.contains("sample_rate=16000"));
        assert!(s.contains("keyterm=cardiolog%C3%ADa"));
        assert!(s.contains("keyterm=MRI"));
    }

    #[test]
    fn parses_deepgram_results_json() {
        let json = r#"{
          "type": "Results",
          "is_final": true,
          "speech_final": true,
          "channel": { "alternatives": [{ "transcript": "Hola, buenos días." }] }
        }"#;
        let payload = parse_deepgram_payload(PaneId::A, "es-419", json).unwrap();
        assert_eq!(payload.pane, PaneId::A);
        assert_eq!(payload.language, "es-419");
        assert_eq!(payload.text, "Hola, buenos días.");
        assert!(payload.is_final);
        assert!(payload.speech_final);
    }
}
