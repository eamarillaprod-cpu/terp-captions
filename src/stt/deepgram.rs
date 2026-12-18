use crate::config::PaneId;
use crate::stt::{ConnectionState, StatusPayload, SttCommand, SttEvent, TranscriptPayload};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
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
    #[serde(default)]
    words: Vec<DeepgramWord>,
    #[serde(default)]
    languages: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct DeepgramWord {
    word: Option<String>,
    punctuated_word: Option<String>,
    speaker: Option<u32>,
    language: Option<String>,
}

pub fn build_deepgram_url(
    language: &str,
    keyterms: &[String],
    diarize: bool,
) -> Result<Url, String> {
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
        if diarize {
            qp.append_pair("diarize", "true");
        }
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
    diarize: bool,
    event_tx: mpsc::Sender<SttEvent>,
) -> mpsc::Sender<SttCommand> {
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SttCommand>(128);

    tokio::spawn(async move {
        let mut backoff_ms = 600u64;
        let mut speaker_map: HashMap<u32, u32> = HashMap::new();

        'reconnect: loop {
            let _ = event_tx
                .send(SttEvent::Status(StatusPayload {
                    state: ConnectionState::Connecting,
                    message: if diarize {
                        "Conectando Deepgram (Hablantes · Multi)...".into()
                    } else {
                        format!("Conectando Deepgram ({language})...")
                    },
                }))
                .await;

            let url = match build_deepgram_url(&language, &keyterms, diarize) {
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
                    message: if diarize {
                        "Escuchando (Hablantes · Multi)".into()
                    } else {
                        format!("Escuchando ({language})")
                    },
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
                                            let payloads = parse_deepgram_payloads(
                                                pane,
                                                &language,
                                                diarize,
                                                &txt,
                                                &mut speaker_map,
                                            );
                                            let mut done = false;
                                            for payload in payloads {
                                                done = done || payload.is_final;
                                                let _ = event_tx
                                                    .send(SttEvent::Transcript(payload))
                                                    .await;
                                            }
                                            if done {
                                                break;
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
                                let payloads = parse_deepgram_payloads(
                                    pane,
                                    &language,
                                    diarize,
                                    &txt,
                                    &mut speaker_map,
                                );
                                for payload in payloads {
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

fn normalize_detected_lang(code: &str) -> String {
    let lower = code.trim().to_lowercase();
    if lower.starts_with("es") || lower == "spanish" {
        "es-419".to_string()
    } else if lower.starts_with("en") || lower == "english" {
        "en-US".to_string()
    } else {
        code.trim().to_string()
    }
}

fn map_speaker_id(raw_speaker: u32, speaker_map: &mut HashMap<u32, u32>) -> u32 {
    if let Some(&mapped) = speaker_map.get(&raw_speaker) {
        return mapped;
    }
    let next_id = (speaker_map.len() as u32) + 1;
    speaker_map.insert(raw_speaker, next_id);
    next_id
}

fn parse_deepgram_payloads(
    pane: PaneId,
    language: &str,
    diarize: bool,
    raw: &str,
    speaker_map: &mut HashMap<u32, u32>,
) -> Vec<TranscriptPayload> {
    let Ok(parsed) = serde_json::from_str::<DeepgramMessage>(raw) else {
        return Vec::new();
    };
    if parsed.msg_type.as_deref() != Some("Results") {
        return Vec::new();
    }
    let Some(alt) = parsed
        .channel
        .and_then(|ch| ch.alternatives.into_iter().next())
    else {
        return Vec::new();
    };
    if alt.transcript.trim().is_empty() {
        return Vec::new();
    }

    let is_final = parsed.is_final.unwrap_or(false);
    let speech_final = parsed.speech_final.unwrap_or(false);
    let fallback_lang = alt
        .languages
        .first()
        .map(|l| normalize_detected_lang(l));

    if !diarize || alt.words.is_empty() {
        return vec![TranscriptPayload {
            pane,
            language: language.to_string(),
            text: alt.transcript,
            is_final,
            speech_final,
            speaker: if diarize { Some(1) } else { None },
            detected_language: fallback_lang,
        }];
    }

    // Group consecutive words by speaker ID
    let mut groups: Vec<(u32, Vec<String>, Option<String>)> = Vec::new();
    let mut last_raw_speaker = 0u32;

    for w in &alt.words {
        let token = w
            .punctuated_word
            .as_deref()
            .or(w.word.as_deref())
            .unwrap_or("")
            .trim();
        if token.is_empty() {
            continue;
        }
        let raw_spk = w.speaker.unwrap_or(last_raw_speaker);
        last_raw_speaker = raw_spk;
        let word_lang = w.language.as_deref().map(normalize_detected_lang);

        if let Some(last_group) = groups.last_mut() {
            if last_group.0 == raw_spk {
                last_group.1.push(token.to_string());
                if last_group.2.is_none() && word_lang.is_some() {
                    last_group.2 = word_lang;
                }
                continue;
            }
        }
        groups.push((raw_spk, vec![token.to_string()], word_lang));
    }

    if groups.is_empty() {
        return vec![TranscriptPayload {
            pane,
            language: language.to_string(),
            text: alt.transcript,
            is_final,
            speech_final,
            speaker: Some(1),
            detected_language: fallback_lang,
        }];
    }

    // For interim results, emit a single payload with the most recent speaker so UI stays smooth.
    if !is_final {
        let last_raw = groups.last().map(|g| g.0).unwrap_or(0);
        let mapped = map_speaker_id(last_raw, speaker_map);
        let det_lang = groups
            .last()
            .and_then(|g| g.2.clone())
            .or(fallback_lang);
        return vec![TranscriptPayload {
            pane,
            language: language.to_string(),
            text: alt.transcript,
            is_final: false,
            speech_final: false,
            speaker: Some(mapped),
            detected_language: det_lang,
        }];
    }

    let total = groups.len();
    groups
        .into_iter()
        .enumerate()
        .map(|(idx, (raw_spk, tokens, grp_lang))| {
            let mapped = map_speaker_id(raw_spk, speaker_map);
            TranscriptPayload {
                pane,
                language: language.to_string(),
                text: tokens.join(" "),
                is_final: true,
                speech_final: speech_final && idx + 1 == total,
                speaker: Some(mapped),
                detected_language: grp_lang.or_else(|| fallback_lang.clone()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nova3_url_with_es_419_and_keyterms() {
        let url = build_deepgram_url(
            "es-419",
            &["cardiología".into(), " ".into(), "MRI".into()],
            false,
        )
        .expect("url builds");
        let s = url.as_str();
        assert!(s.contains("model=nova-3"));
        assert!(s.contains("language=es-419"));
        assert!(s.contains("encoding=linear16"));
        assert!(s.contains("sample_rate=16000"));
        assert!(s.contains("keyterm=cardiolog%C3%ADa"));
        assert!(s.contains("keyterm=MRI"));
        assert!(!s.contains("diarize=true"));
    }

    #[test]
    fn builds_nova3_url_with_diarize_and_multi() {
        let url = build_deepgram_url("multi", &[], true).expect("url builds");
        let s = url.as_str();
        assert!(s.contains("language=multi"));
        assert!(s.contains("diarize=true"));
    }

    #[test]
    fn parses_deepgram_results_json() {
        let json = r#"{
          "type": "Results",
          "is_final": true,
          "speech_final": true,
          "channel": { "alternatives": [{ "transcript": "Hola, buenos días." }] }
        }"#;
        let mut map = HashMap::new();
        let payloads = parse_deepgram_payloads(PaneId::A, "es-419", false, json, &mut map);
        assert_eq!(payloads.len(), 1);
        let payload = &payloads[0];
        assert_eq!(payload.pane, PaneId::A);
        assert_eq!(payload.language, "es-419");
        assert_eq!(payload.text, "Hola, buenos días.");
        assert!(payload.is_final);
        assert!(payload.speech_final);
        assert_eq!(payload.speaker, None);
    }

    #[test]
    fn groups_diarized_words_by_speaker() {
        let json = r#"{
          "type": "Results",
          "is_final": true,
          "speech_final": true,
          "channel": {
            "alternatives": [{
              "transcript": "Hola doctor. Good morning.",
              "words": [
                { "word": "hola", "punctuated_word": "Hola", "speaker": 2, "language": "es" },
                { "word": "doctor", "punctuated_word": "doctor.", "speaker": 2, "language": "es" },
                { "word": "good", "punctuated_word": "Good", "speaker": 0, "language": "en" },
                { "word": "morning", "punctuated_word": "morning.", "speaker": 0, "language": "en" }
              ]
            }]
          }
        }"#;
        let mut map = HashMap::new();
        let payloads = parse_deepgram_payloads(PaneId::A, "multi", true, json, &mut map);
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0].speaker, Some(1));
        assert_eq!(payloads[0].text, "Hola doctor.");
        assert_eq!(payloads[0].detected_language.as_deref(), Some("es-419"));
        assert_eq!(payloads[1].speaker, Some(2));
        assert_eq!(payloads[1].text, "Good morning.");
        assert_eq!(payloads[1].detected_language.as_deref(), Some("en-US"));
    }
}
