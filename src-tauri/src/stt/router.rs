use crate::audio::resampler::{AudioRingBuffer, RING_BUFFER_MAX_SAMPLES};
use crate::audio::wasapi_capture::{start_wasapi_capture, CaptureHandle};
use crate::audio::AudioChunk;
use crate::config::{AppSettings, PaneId, SttProviderKind};
use crate::stt::deepgram::spawn_deepgram_session;
use crate::stt::local_whisper::{spawn_local_whisper_session, LocalWhisperServer};
use crate::stt::{ConnectionState, StatusPayload, SttCommand, SttEvent, TranscriptPayload};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePaneChangedPayload {
    pub active_pane: PaneId,
    pub language: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevelPayload {
    pub level: f32,
}

struct RunningSession {
    capture: Option<CaptureHandle>,
    active_stt_tx: Arc<Mutex<mpsc::Sender<SttCommand>>>,
    event_tx: mpsc::Sender<SttEvent>,
    audio_pump: JoinHandle<()>,
    event_pump: JoinHandle<()>,
    demo_task: Option<JoinHandle<()>>,
    ring_buffer: Arc<Mutex<AudioRingBuffer>>,
}

pub struct CaptionRouter {
    app: AppHandle,
    settings: Arc<Mutex<AppSettings>>,
    session: AsyncMutex<Option<RunningSession>>,
    is_running: Arc<Mutex<bool>>,
    local_server: Arc<LocalWhisperServer>,
}

impl CaptionRouter {
    pub fn new(app: AppHandle, initial_settings: AppSettings) -> Self {
        Self {
            app,
            settings: Arc::new(Mutex::new(initial_settings)),
            session: AsyncMutex::new(None),
            is_running: Arc::new(Mutex::new(false)),
            local_server: Arc::new(LocalWhisperServer::new()),
        }
    }

    pub fn shutdown(&self) {
        self.local_server.shutdown();
    }

    pub fn get_settings(&self) -> AppSettings {
        self.settings.lock().unwrap().clone()
    }

    pub async fn update_settings(&self, next: AppSettings) -> AppSettings {
        let prev = self.get_settings();
        let clean = next.sanitized();
        *self.settings.lock().unwrap() = clean.clone();

        let was_running = *self.is_running.lock().unwrap();
        let needs_capture_restart = prev.audio_source != clean.audio_source
            || prev.audio_device_id != clean.audio_device_id
            || prev.stt_provider != clean.stt_provider
            || prev.local_model != clean.local_model
            || prev.deepgram_api_key != clean.deepgram_api_key
            || prev.keyterms != clean.keyterms;

        let active_lang_changed = prev.active_pane != clean.active_pane
            || prev.language_for(prev.active_pane) != clean.language_for(clean.active_pane);

        if was_running {
            if needs_capture_restart {
                let _ = self.stop().await;
                let _ = self.start().await;
            } else if active_lang_changed {
                let _ = self.switch_active_pane(clean.active_pane).await;
            }
        }

        clean
    }

    pub async fn start(&self) -> Result<(), String> {
        let mut guard = self.session.lock().await;
        if guard.is_some() {
            return Ok(());
        }

        let cfg = self.get_settings();
        if cfg.stt_provider == SttProviderKind::Deepgram && cfg.deepgram_api_key.trim().is_empty() {
            let _ = self.app.emit(
                "caption-status",
                StatusPayload {
                    state: ConnectionState::Error,
                    message: "Falta la API Key de Deepgram. Agrégala en Ajustes o activa el Modo Demo."
                        .into(),
                },
            );
            return Err("Missing Deepgram API key".into());
        }

        let ring_buffer = Arc::new(Mutex::new(AudioRingBuffer::new(RING_BUFFER_MAX_SAMPLES)));
        let (audio_tx, mut audio_rx) = mpsc::channel::<AudioChunk>(64);
        let (event_tx, mut event_rx) = mpsc::channel::<SttEvent>(64);

        let pane = cfg.active_pane;
        let language = cfg.language_for(pane).to_string();

        let stt_tx = spawn_provider_session(
            &cfg,
            pane,
            language.clone(),
            Arc::clone(&self.local_server),
            event_tx.clone(),
        );
        let stt_tx_shared = Arc::new(Mutex::new(stt_tx));

        let demo_task = if cfg.stt_provider == SttProviderKind::Demo {
            Some(spawn_demo_feeder(
                Arc::clone(&self.settings),
                event_tx.clone(),
            ))
        } else {
            None
        };

        let capture = if cfg.stt_provider == SttProviderKind::Demo {
            None
        } else {
            let err_app = self.app.clone();
            Some(start_wasapi_capture(
                cfg.audio_source,
                cfg.audio_device_id.clone(),
                audio_tx,
                Arc::clone(&ring_buffer),
                Arc::new(move |err| {
                    let _ = err_app.emit(
                        "caption-status",
                        StatusPayload {
                            state: ConnectionState::Error,
                            message: err,
                        },
                    );
                }),
            ))
        };

        let app_events = self.app.clone();
        let event_pump = tokio::spawn(async move {
            while let Some(ev) = event_rx.recv().await {
                match ev {
                    SttEvent::Transcript(payload) => {
                        let _ = app_events.emit("caption-transcript", payload);
                    }
                    SttEvent::Status(status) => {
                        let _ = app_events.emit("caption-status", status);
                    }
                }
            }
        });

        let app_audio = self.app.clone();
        let tx_for_pump = Arc::clone(&stt_tx_shared);
        let audio_pump = tokio::spawn(async move {
            let mut last_level_emit = Instant::now();
            while let Some(chunk) = audio_rx.recv().await {
                if last_level_emit.elapsed() >= Duration::from_millis(65) {
                    last_level_emit = Instant::now();
                    let _ = app_audio.emit(
                        "audio-level",
                        AudioLevelPayload {
                            level: chunk.rms_level,
                        },
                    );
                }
                if !chunk.pcm_le_bytes.is_empty() {
                    let current_tx = tx_for_pump.lock().unwrap().clone();
                    let _ = current_tx.try_send(SttCommand::Audio(chunk.pcm_le_bytes));
                }
            }
        });

        *guard = Some(RunningSession {
            capture,
            active_stt_tx: stt_tx_shared,
            event_tx,
            audio_pump,
            event_pump,
            demo_task,
            ring_buffer,
        });
        *self.is_running.lock().unwrap() = true;

        Ok(())
    }

    pub async fn stop(&self) -> Result<(), String> {
        let taken = self.session.lock().await.take();
        *self.is_running.lock().unwrap() = false;

        if let Some(sess) = taken {
            if let Some(cap) = sess.capture {
                tokio::task::spawn_blocking(move || cap.stop()).await.ok();
            }
            if let Some(demo) = sess.demo_task {
                demo.abort();
            }
            let prev_tx = sess.active_stt_tx.lock().unwrap().clone();
            let _ = prev_tx.send(SttCommand::FinalizeAndClose).await;
            sess.audio_pump.abort();
            // Give event_pump a short window to deliver Finalize flush, then abort.
            tokio::time::sleep(Duration::from_millis(350)).await;
            sess.event_pump.abort();
        }

        let _ = self.app.emit(
            "audio-level",
            AudioLevelPayload { level: 0.0 },
        );
        let _ = self.app.emit(
            "caption-status",
            StatusPayload {
                state: ConnectionState::Paused,
                message: "Subtítulos en pausa".into(),
            },
        );
        Ok(())
    }

    pub async fn set_active_pane(&self, target: PaneId) -> Result<PaneId, String> {
        let language = {
            let mut cfg = self.settings.lock().unwrap();
            cfg.active_pane = target;
            cfg.language_for(target).to_string()
        };

        let _ = self.app.emit(
            "active-pane-changed",
            ActivePaneChangedPayload {
                active_pane: target,
                language,
            },
        );

        let is_running = *self.is_running.lock().unwrap();
        if is_running {
            self.switch_active_pane(target).await?;
        }
        Ok(target)
    }

    pub async fn toggle_active_pane(&self) -> Result<PaneId, String> {
        let next = self.settings.lock().unwrap().active_pane.other();
        self.set_active_pane(next).await
    }

    async fn switch_active_pane(&self, target: PaneId) -> Result<(), String> {
        let cfg = self.get_settings();
        if cfg.stt_provider == SttProviderKind::Demo {
            return Ok(());
        }

        // Swap the active STT session in place while keeping WASAPI capture, audio_pump,
        // event_pump, and the warm LocalWhisperServer running uninterrupted.
        let guard = self.session.lock().await;
        let Some(sess) = guard.as_ref() else {
            return Ok(());
        };

        let pre_roll = sess
            .ring_buffer
            .lock()
            .map(|r| r.snapshot_le_bytes())
            .unwrap_or_default();

        let language = cfg.language_for(target).to_string();
        let new_tx = spawn_provider_session(
            &cfg,
            target,
            language,
            Arc::clone(&self.local_server),
            sess.event_tx.clone(),
        );

        if !pre_roll.is_empty() {
            let _ = new_tx.try_send(SttCommand::Audio(pre_roll));
        }

        let prev_tx = {
            let mut slot = sess.active_stt_tx.lock().unwrap();
            std::mem::replace(&mut *slot, new_tx)
        };

        tokio::spawn(async move {
            let _ = prev_tx.send(SttCommand::FinalizeAndClose).await;
        });

        Ok(())
    }
}

fn spawn_provider_session(
    cfg: &AppSettings,
    pane: PaneId,
    language: String,
    local_server: Arc<LocalWhisperServer>,
    event_tx: mpsc::Sender<SttEvent>,
) -> mpsc::Sender<SttCommand> {
    match cfg.stt_provider {
        SttProviderKind::Deepgram => spawn_deepgram_session(
            pane,
            language,
            cfg.deepgram_api_key.clone(),
            cfg.keyterms.clone(),
            event_tx,
        ),
        SttProviderKind::Local => spawn_local_whisper_session(
            local_server,
            cfg.local_model.clone(),
            pane,
            language,
            cfg.keyterms.clone(),
            event_tx,
        ),
        SttProviderKind::Demo => {
            let (tx, mut rx) = mpsc::channel::<SttCommand>(8);
            tokio::spawn(async move {
                while let Some(cmd) = rx.recv().await {
                    if matches!(cmd, SttCommand::FinalizeAndClose) {
                        break;
                    }
                }
            });
            tx
        }
    }
}

fn spawn_demo_feeder(
    settings: Arc<Mutex<AppSettings>>,
    event_tx: mpsc::Sender<SttEvent>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let _ = event_tx
            .send(SttEvent::Status(StatusPayload {
                state: ConnectionState::Listening,
                message: "Modo Demo activo".into(),
            }))
            .await;

        let es_phrases = [
            "Buenos días, ¿me confirma su nombre completo y fecha de nacimiento por favor?",
            "El paciente comenta que el dolor comenzó ayer después del almuerzo.",
            "Vamos a revisar los resultados del examen antes de programar la próxima consulta.",
            "Por favor indíqueme si ha tenido fiebre o dificultad para respirar.",
        ];
        let en_phrases = [
            "Good morning, could you please confirm your full name and date of birth?",
            "The doctor mentioned that the lab results look stable and within normal range.",
            "We will schedule a follow-up call next Tuesday at ten in the morning.",
            "Please let us know if you have any questions about the new medication.",
        ];

        let mut idx = 0usize;
        loop {
            let (pane, lang) = {
                let s = settings.lock().unwrap();
                (s.active_pane, s.language_for(s.active_pane).to_string())
            };
            let phrase = if lang.starts_with("es") {
                es_phrases[idx % es_phrases.len()]
            } else {
                en_phrases[idx % en_phrases.len()]
            };
            let words: Vec<&str> = phrase.split_whitespace().collect();
            let mut acc = String::new();

            for (w_idx, word) in words.iter().enumerate() {
                if !acc.is_empty() {
                    acc.push(' ');
                }
                acc.push_str(word);

                let (cur_pane, cur_lang) = {
                    let s = settings.lock().unwrap();
                    (s.active_pane, s.language_for(s.active_pane).to_string())
                };
                if cur_pane != pane || cur_lang != lang {
                    // Flush current partial cleanly to the previous pane when user switches.
                    let _ = event_tx
                        .send(SttEvent::Transcript(TranscriptPayload {
                            pane,
                            language: lang.clone(),
                            text: acc.clone(),
                            is_final: true,
                            speech_final: true,
                        }))
                        .await;
                    break;
                }

                let is_last = w_idx + 1 == words.len();
                let _ = event_tx
                    .send(SttEvent::Transcript(TranscriptPayload {
                        pane,
                        language: lang.clone(),
                        text: acc.clone(),
                        is_final: is_last,
                        speech_final: is_last,
                    }))
                    .await;

                tokio::time::sleep(Duration::from_millis(if is_last { 750 } else { 190 })).await;
            }
            idx = idx.wrapping_add(1);
        }
    })
}
