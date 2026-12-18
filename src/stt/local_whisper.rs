use crate::config::PaneId;
use crate::stt::diarizer::LocalSpeakerDiarizer;
use crate::stt::{ConnectionState, StatusPayload, SttCommand, SttEvent, TranscriptPayload};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex as AsyncMutex};

pub const DEFAULT_LOCAL_MODEL: &str = "ggml-small-q5_1.bin";
const LOCAL_SERVER_HOST: &str = "127.0.0.1";
const LOCAL_SERVER_PORT: u16 = 18178;

const SPEECH_RMS_THRESHOLD: f32 = 0.012;
const SILENCE_FINALIZE_MS: u64 = 400;
const INTERIM_INTERVAL_MS: u64 = 350;
const MIN_SPEECH_BYTES: usize = (16_000 * 2 * 250) / 1000;
const MAX_UTTERANCE_BYTES: usize = 16_000 * 2 * 8;
const PRE_SPEECH_MAX_BYTES: usize = (16_000 * 2 * 250) / 1000;

#[derive(Debug, Clone, Serialize)]
pub struct LocalEngineStatus {
    pub installed: bool,
    pub server_found: bool,
    pub model_found: bool,
    pub model_name: String,
    pub base_dir: String,
    pub available_models: Vec<String>,
}

pub fn local_stt_dir() -> Result<PathBuf, String> {
    let base = dirs::config_dir()
        .ok_or_else(|| "Unable to resolve Windows config directory".to_string())?;
    Ok(base.join("terp-captions").join("local-stt"))
}

pub fn server_exe_path() -> Result<PathBuf, String> {
    Ok(local_stt_dir()?.join("bin").join("whisper-server.exe"))
}

pub fn models_dir_path() -> Result<PathBuf, String> {
    Ok(local_stt_dir()?.join("models"))
}

pub fn model_path_for(model_name: &str) -> Result<PathBuf, String> {
    let clean = if model_name.trim().is_empty() {
        DEFAULT_LOCAL_MODEL
    } else {
        model_name.trim()
    };
    Ok(models_dir_path()?.join(clean))
}

pub fn list_available_models() -> Vec<String> {
    let Ok(dir) = models_dir_path() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut models: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("bin") {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
        .collect();
    models.sort();
    models
}

pub fn get_local_stt_status(selected_model: &str) -> LocalEngineStatus {
    let clean_model = if selected_model.trim().is_empty() {
        DEFAULT_LOCAL_MODEL.to_string()
    } else {
        selected_model.trim().to_string()
    };
    let base_dir = local_stt_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let server_found = server_exe_path().map(|p| p.is_file()).unwrap_or(false);
    let model_found = model_path_for(&clean_model)
        .map(|p| p.is_file())
        .unwrap_or(false);
    let available_models = list_available_models();
    LocalEngineStatus {
        installed: server_found && model_found,
        server_found,
        model_found,
        model_name: clean_model,
        base_dir,
        available_models,
    }
}

#[derive(Debug, Deserialize)]
struct WhisperInferenceResponse {
    text: String,
    #[serde(default)]
    language: Option<String>,
}

pub struct WhisperInferenceOutput {
    pub text: String,
    pub detected_language: Option<String>,
}

pub struct LocalWhisperServer {
    child: Arc<Mutex<Option<Child>>>,
    loaded_model: Arc<Mutex<Option<String>>>,
    start_lock: AsyncMutex<()>,
    infer_lock: AsyncMutex<()>,
    client: reqwest::Client,
}

impl LocalWhisperServer {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            child: Arc::new(Mutex::new(None)),
            loaded_model: Arc::new(Mutex::new(None)),
            start_lock: AsyncMutex::new(()),
            infer_lock: AsyncMutex::new(()),
            client,
        }
    }

    fn base_url(&self) -> String {
        format!("http://{LOCAL_SERVER_HOST}:{LOCAL_SERVER_PORT}")
    }

    pub async fn ensure_running(&self, model_filename: &str) -> Result<(), String> {
        let target_model = if model_filename.trim().is_empty() {
            DEFAULT_LOCAL_MODEL.to_string()
        } else {
            model_filename.trim().to_string()
        };

        let _guard = self.start_lock.lock().await;
        let same_model = self
            .loaded_model
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|m| m == target_model);

        if same_model && self.is_healthy().await {
            return Ok(());
        }

        let exe = server_exe_path()?;
        let model = model_path_for(&target_model)?;
        if !exe.is_file() {
            return Err(format!(
                "No se encontró whisper-server.exe en {}",
                exe.display()
            ));
        }
        if !model.is_file() {
            return Err(format!(
                "No se encontró el modelo local {} en {}",
                target_model,
                model.display()
            ));
        }

        let bin_dir = exe
            .parent()
            .ok_or_else(|| "Ruta de binario inválida".to_string())?;

        self.kill_child_only();

        let mut cmd = Command::new(&exe);
        cmd.current_dir(bin_dir)
            .args([
                "-m",
                model.to_string_lossy().as_ref(),
                "--host",
                LOCAL_SERVER_HOST,
                "--port",
                &LOCAL_SERVER_PORT.to_string(),
                "-t",
                "6",
                "-bo",
                "1",
                "-bs",
                "1",
                "-ac",
                "512",
                "-nf",
                "-sns",
                "-nt",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let spawned = cmd
            .spawn()
            .map_err(|e| format!("No se pudo iniciar whisper-server.exe: {e}"))?;
        if let Ok(mut slot) = self.child.lock() {
            *slot = Some(spawned);
        }
        if let Ok(mut lm) = self.loaded_model.lock() {
            *lm = Some(target_model);
        }

        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            if self.is_healthy().await {
                // Pre-warm CUDA kernels with 0.5s silence so the very first spoken sentence runs at ~180ms.
                let warmup_wav = encode_pcm16_wav(&vec![0u8; 16_000], 16_000);
                let _ = self.infer(warmup_wav, "es", &[]).await;
                return Ok(());
            }
            if let Ok(mut slot) = self.child.lock() {
                if let Some(child) = slot.as_mut() {
                    if let Ok(Some(status)) = child.try_wait() {
                        *slot = None;
                        if let Ok(mut lm) = self.loaded_model.lock() {
                            *lm = None;
                        }
                        return Err(format!(
                            "whisper-server.exe terminó inesperadamente ({status})"
                        ));
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        Err("Tiempo de espera agotado al iniciar el modelo local en GPU".into())
    }

    async fn is_healthy(&self) -> bool {
        let url = format!("{}/", self.base_url());
        matches!(
            self.client
                .get(url)
                .timeout(Duration::from_millis(600))
                .send()
                .await,
            Ok(resp) if resp.status().is_success()
        )
    }

    pub async fn infer(
        &self,
        wav_bytes: Vec<u8>,
        language: &str,
        keyterms: &[String],
    ) -> Result<Option<WhisperInferenceOutput>, String> {
        let _infer_guard = self.infer_lock.lock().await;
        let url = format!("{}/inference", self.base_url());
        let file_part = reqwest::multipart::Part::bytes(wav_bytes)
            .file_name("chunk.wav")
            .mime_str("audio/wav")
            .map_err(|e| format!("Multipart error: {e}"))?;

        let lang_code = whisper_lang_code(language);
        let response_format = if lang_code == "auto" {
            "verbose_json"
        } else {
            "json"
        };

        let mut form = reqwest::multipart::Form::new()
            .part("file", file_part)
            .text("language", lang_code.to_string())
            .text("temperature", "0.0")
            .text("response_format", response_format);

        if !keyterms.is_empty() {
            let prompt = keyterms
                .iter()
                .map(|t| t.trim())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if !prompt.is_empty() {
                form = form.text("prompt", prompt);
            }
        }

        let resp = self
            .client
            .post(url)
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("Error llamando a whisper-server: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("whisper-server respondió HTTP {}", resp.status()));
        }

        let parsed: WhisperInferenceResponse = resp
            .json()
            .await
            .map_err(|e| format!("Respuesta JSON inválida de whisper-server: {e}"))?;

        let Some(text) = clean_whisper_text(&parsed.text) else {
            return Ok(None);
        };
        let detected_language = parsed
            .language
            .as_deref()
            .map(normalize_whisper_detected_lang);
        Ok(Some(WhisperInferenceOutput {
            text,
            detected_language,
        }))
    }

    fn kill_child_only(&self) {
        if let Ok(mut slot) = self.child.lock() {
            if let Some(mut child) = slot.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Ok(mut lm) = self.loaded_model.lock() {
            *lm = None;
        }
    }

    pub fn shutdown(&self) {
        self.kill_child_only();
    }
}

impl Drop for LocalWhisperServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_local_whisper_session(
    server: Arc<LocalWhisperServer>,
    diarizer: Arc<LocalSpeakerDiarizer>,
    diarize: bool,
    diarization_threshold: f32,
    model_name: String,
    pane: PaneId,
    language: String,
    keyterms: Vec<String>,
    event_tx: mpsc::Sender<SttEvent>,
) -> mpsc::Sender<SttCommand> {
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SttCommand>(128);

    tokio::spawn(async move {
        let _ = event_tx
            .send(SttEvent::Status(StatusPayload {
                state: ConnectionState::Connecting,
                message: if diarize {
                    "Cargando Whisper local (Hablantes · Auto)...".into()
                } else {
                    format!("Cargando Whisper local ({language})...")
                },
            }))
            .await;

        if let Err(err) = server.ensure_running(&model_name).await {
            let _ = event_tx
                .send(SttEvent::Status(StatusPayload {
                    state: ConnectionState::Error,
                    message: err,
                }))
                .await;
            while let Some(cmd) = cmd_rx.recv().await {
                if matches!(cmd, SttCommand::FinalizeAndClose) {
                    break;
                }
            }
            return;
        }

        let _ = event_tx
            .send(SttEvent::Status(StatusPayload {
                state: ConnectionState::Listening,
                message: if diarize {
                    "Local GPU activo (Hablantes · Auto)".into()
                } else {
                    format!("Local GPU activo ({language})")
                },
            }))
            .await;

        let mut pre_speech: VecDeque<u8> = VecDeque::with_capacity(PRE_SPEECH_MAX_BYTES + 2048);
        let mut utterance: Vec<u8> = Vec::with_capacity(MAX_UTTERANCE_BYTES);
        let mut in_speech = false;
        let mut last_speech_at = Instant::now();
        let mut last_interim_at = Instant::now();

        let in_flight = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(0));
        let last_interim_text = Arc::new(Mutex::new(String::new()));

        let mut tick = tokio::time::interval(Duration::from_millis(60));
        tick.tick().await;

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(SttCommand::Audio(pcm)) => {
                            if pcm.is_empty() {
                                continue;
                            }
                            let rms = compute_i16_le_rms(&pcm);
                            let now = Instant::now();

                            if rms >= SPEECH_RMS_THRESHOLD {
                                last_speech_at = now;
                                if !in_speech {
                                    in_speech = true;
                                    utterance.clear();
                                    utterance.extend(pre_speech.drain(..));
                                    last_interim_at = now;
                                    if let Ok(mut prev) = last_interim_text.lock() {
                                        prev.clear();
                                    }
                                }
                                utterance.extend_from_slice(&pcm);
                            } else if in_speech {
                                utterance.extend_from_slice(&pcm);
                            } else {
                                push_pre_speech(&mut pre_speech, &pcm);
                            }

                            if in_speech && utterance.len() >= MAX_UTTERANCE_BYTES {
                                let pcm_snapshot = std::mem::take(&mut utterance);
                                in_speech = false;
                                pre_speech.clear();
                                let cur_gen = generation.fetch_add(1, Ordering::SeqCst) + 1;
                                if let Ok(mut prev) = last_interim_text.lock() {
                                    prev.clear();
                                }
                                spawn_final_inference(
                                    Arc::clone(&server),
                                    Arc::clone(&diarizer),
                                    diarize,
                                    diarization_threshold,
                                    pcm_snapshot,
                                    pane,
                                    language.clone(),
                                    keyterms.clone(),
                                    event_tx.clone(),
                                    cur_gen,
                                    Arc::clone(&generation),
                                );
                            }
                        }
                        Some(SttCommand::FinalizeAndClose) | None => {
                            if in_speech && utterance.len() >= MIN_SPEECH_BYTES {
                                let pcm_snapshot = std::mem::take(&mut utterance);
                                let cur_gen = generation.fetch_add(1, Ordering::SeqCst) + 1;
                                let handle = spawn_final_inference(
                                    Arc::clone(&server),
                                    Arc::clone(&diarizer),
                                    diarize,
                                    diarization_threshold,
                                    pcm_snapshot,
                                    pane,
                                    language.clone(),
                                    keyterms.clone(),
                                    event_tx.clone(),
                                    cur_gen,
                                    Arc::clone(&generation),
                                );
                                let _ = tokio::time::timeout(Duration::from_millis(800), handle).await;
                            }
                            break;
                        }
                    }
                }
                _ = tick.tick() => {
                    if !in_speech {
                        continue;
                    }
                    let silent_ms = last_speech_at.elapsed().as_millis() as u64;
                    if silent_ms >= SILENCE_FINALIZE_MS {
                        if utterance.len() >= MIN_SPEECH_BYTES {
                            let pcm_snapshot = std::mem::take(&mut utterance);
                            let cur_gen = generation.fetch_add(1, Ordering::SeqCst) + 1;
                            if let Ok(mut prev) = last_interim_text.lock() {
                                prev.clear();
                            }
                            spawn_final_inference(
                                Arc::clone(&server),
                                Arc::clone(&diarizer),
                                diarize,
                                diarization_threshold,
                                pcm_snapshot,
                                pane,
                                language.clone(),
                                keyterms.clone(),
                                event_tx.clone(),
                                cur_gen,
                                Arc::clone(&generation),
                            );
                        } else {
                            utterance.clear();
                        }
                        in_speech = false;
                        pre_speech.clear();
                    } else if last_interim_at.elapsed().as_millis() as u64 >= INTERIM_INTERVAL_MS
                        && utterance.len() >= MIN_SPEECH_BYTES
                        && !in_flight.swap(true, Ordering::SeqCst)
                    {
                        last_interim_at = Instant::now();
                        let pcm_snapshot = utterance.clone();
                        let cur_gen = generation.load(Ordering::SeqCst);
                        let srv = Arc::clone(&server);
                        let lang = language.clone();
                        let terms = keyterms.clone();
                        let tx = event_tx.clone();
                        let flight_flag = Arc::clone(&in_flight);
                        let gen_ref = Arc::clone(&generation);
                        let last_txt = Arc::clone(&last_interim_text);

                        tokio::spawn(async move {
                            let wav = encode_pcm16_wav(&pcm_snapshot, 16_000);
                            match srv.infer(wav, &lang, &terms).await {
                                Ok(Some(out)) => {
                                    // Drop stale interim if utterance already finalized while inferring.
                                    if gen_ref.load(Ordering::SeqCst) == cur_gen {
                                        let changed = last_txt
                                            .lock()
                                            .map(|mut prev| {
                                                if *prev == out.text {
                                                    false
                                                } else {
                                                    *prev = out.text.clone();
                                                    true
                                                }
                                            })
                                            .unwrap_or(true);
                                        if changed {
                                            let _ = tx
                                                .send(SttEvent::Transcript(TranscriptPayload {
                                                    pane,
                                                    language: lang,
                                                    text: out.text,
                                                    is_final: false,
                                                    speech_final: false,
                                                    speaker: None,
                                                    detected_language: out.detected_language,
                                                }))
                                                .await;
                                        }
                                    }
                                }
                                Ok(None) => {}
                                Err(err) => {
                                    let _ = tx
                                        .send(SttEvent::Status(StatusPayload {
                                            state: ConnectionState::Error,
                                            message: err,
                                        }))
                                        .await;
                                }
                            }
                            flight_flag.store(false, Ordering::SeqCst);
                        });
                    }
                }
            }
        }
    });

    cmd_tx
}

#[allow(clippy::too_many_arguments)]
fn spawn_final_inference(
    server: Arc<LocalWhisperServer>,
    diarizer: Arc<LocalSpeakerDiarizer>,
    diarize: bool,
    diarization_threshold: f32,
    pcm_snapshot: Vec<u8>,
    pane: PaneId,
    language: String,
    keyterms: Vec<String>,
    event_tx: mpsc::Sender<SttEvent>,
    _expected_gen: u64,
    _gen_ref: Arc<AtomicU64>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let wav = encode_pcm16_wav(&pcm_snapshot, 16_000);

        let speaker_fut = async {
            if !diarize {
                return None;
            }
            let d = Arc::clone(&diarizer);
            let pcm_for_diarizer = pcm_snapshot;
            let res = tokio::task::spawn_blocking(move || {
                d.identify_pcm(&pcm_for_diarizer, diarization_threshold)
            })
            .await;
            match res {
                Ok(Ok(spk)) => spk,
                _ => Some(1),
            }
        };

        let (infer_res, speaker) = tokio::join!(server.infer(wav, &language, &keyterms), speaker_fut);

        match infer_res {
            Ok(Some(out)) => {
                let _ = event_tx
                    .send(SttEvent::Transcript(TranscriptPayload {
                        pane,
                        language,
                        text: out.text,
                        is_final: true,
                        speech_final: true,
                        speaker,
                        detected_language: out.detected_language,
                    }))
                    .await;
            }
            Ok(None) => {}
            Err(err) => {
                let _ = event_tx
                    .send(SttEvent::Status(StatusPayload {
                        state: ConnectionState::Error,
                        message: err,
                    }))
                    .await;
            }
        }
    })
}

fn push_pre_speech(buf: &mut VecDeque<u8>, pcm: &[u8]) {
    for &b in pcm {
        if buf.len() >= PRE_SPEECH_MAX_BYTES {
            buf.pop_front();
        }
        buf.push_back(b);
    }
}

fn compute_i16_le_rms(pcm: &[u8]) -> f32 {
    let sample_count = pcm.len() / 2;
    if sample_count == 0 {
        return 0.0;
    }
    let mut sum_sq = 0.0f64;
    for chunk in pcm.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f64 / 32768.0;
        sum_sq += s * s;
    }
    (sum_sq / sample_count as f64).sqrt().clamp(0.0, 1.0) as f32
}

pub fn encode_pcm16_wav(pcm_le_bytes: &[u8], sample_rate: u32) -> Vec<u8> {
    let data_len = pcm_le_bytes.len() as u32;
    let riff_len = 36u32.saturating_add(data_len);
    let byte_rate = sample_rate * 2;
    let mut wav = Vec::with_capacity(44 + pcm_le_bytes.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_len.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm_le_bytes);
    wav
}

pub fn whisper_lang_code(lang: &str) -> &str {
    let lower = lang.trim();
    if lower.eq_ignore_ascii_case("auto") || lower.eq_ignore_ascii_case("multi") {
        "auto"
    } else if lower.starts_with("es") || lower.starts_with("ES") {
        "es"
    } else if lower.starts_with("en") || lower.starts_with("EN") {
        "en"
    } else {
        lower.split('-').next().unwrap_or("auto")
    }
}

pub fn normalize_whisper_detected_lang(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    if lower == "spanish" || lower.starts_with("es") {
        "es-419".to_string()
    } else if lower == "english" || lower.starts_with("en") {
        "en-US".to_string()
    } else {
        raw.trim().to_string()
    }
}

pub fn clean_whisper_text(raw: &str) -> Option<String> {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    if collapsed.is_empty() {
        return None;
    }

    let is_bracketed = (collapsed.starts_with('[') && collapsed.ends_with(']'))
        || (collapsed.starts_with('(') && collapsed.ends_with(')'));
    if is_bracketed {
        return None;
    }

    let lower = collapsed.to_lowercase();
    const HALLUCINATIONS: &[&str] = &[
        "gracias por ver",
        "gracias por ver.",
        "subtítulos realizados por",
        "subtítulos por la comunidad de amara.org",
        "thanks for watching!",
        "thanks for watching.",
        "...",
    ];
    if HALLUCINATIONS.contains(&lower.as_str()) {
        return None;
    }

    Some(collapsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_pcm16_wav_header() {
        let pcm = vec![0u8, 0, 1, 0, 255, 127];
        let wav = encode_pcm16_wav(&pcm, 16_000);
        assert_eq!(wav.len(), 44 + 6);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]), 42);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 6);
    }

    #[test]
    fn maps_bcp47_codes_to_whisper_languages() {
        assert_eq!(whisper_lang_code("es-419"), "es");
        assert_eq!(whisper_lang_code("en-US"), "en");
        assert_eq!(whisper_lang_code("fr-FR"), "fr");
    }

    #[test]
    fn filters_silence_hallucinations_and_keeps_real_text() {
        assert_eq!(clean_whisper_text(" [BLANK_AUDIO] \n"), None);
        assert_eq!(clean_whisper_text("(Música)"), None);
        assert_eq!(clean_whisper_text(" Gracias por ver.\n"), None);
        assert_eq!(
            clean_whisper_text("  Hola,\n buenos días. "),
            Some("Hola, buenos días.".to_string())
        );
    }
}
