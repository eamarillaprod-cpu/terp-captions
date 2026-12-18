use crate::audio::resampler::{AudioRingBuffer, RING_BUFFER_MAX_SAMPLES};
use crate::audio::wasapi_capture::{start_wasapi_capture, CaptureHandle};
use crate::audio::AudioChunk;
use crate::config::{AppSettings, CaptionMode, PaneId, SttProviderKind};
use crate::events::{AppEvent, EventSink};
use crate::stt::deepgram::spawn_deepgram_session;
use crate::stt::diarizer::LocalSpeakerDiarizer;
use crate::stt::local_whisper::{spawn_local_whisper_session, LocalWhisperServer};
use crate::stt::{ConnectionState, StatusPayload, SttCommand, SttEvent, TranscriptPayload};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use tokio::task::JoinHandle;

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
    sink: EventSink,
    settings: Arc<Mutex<AppSettings>>,
    session: AsyncMutex<Option<RunningSession>>,
    is_running: Arc<Mutex<bool>>,
    local_server: Arc<LocalWhisperServer>,
    diarizer: Arc<LocalSpeakerDiarizer>,
}

impl CaptionRouter {
    pub fn new(sink: EventSink, initial_settings: AppSettings) -> Self {
        Self {
            sink,
            settings: Arc::new(Mutex::new(initial_settings)),
            session: AsyncMutex::new(None),
            is_running: Arc::new(Mutex::new(false)),
            local_server: Arc::new(LocalWhisperServer::new()),
            diarizer: Arc::new(LocalSpeakerDiarizer::new()),
        }
    }

    pub async fn reset_speakers(&self) {
        self.diarizer.reset_speakers();
        let cfg = self.get_settings();
        let is_running = *self.is_running.lock().unwrap();
        if is_running
            && cfg.caption_mode == CaptionMode::Unified
            && cfg.stt_provider == SttProviderKind::Deepgram
        {
            let _ = self.stop().await;
            let _ = self.start().await;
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
        let needs_capture_restart = prev.caption_mode != clean.caption_mode
            || (prev.diarization_threshold - clean.diarization_threshold).abs() > 0.001
            || prev.audio_source != clean.audio_source
            || prev.audio_device_id != clean.audio_device_id
            || prev.stt_provider != clean.stt_provider
            || prev.local_model != clean.local_model
            || prev.deepgram_api_key != clean.deepgram_api_key
            || prev.keyterms != clean.keyterms;

        let active_lang_changed = clean.caption_mode == CaptionMode::Bilingual
            && (prev.active_pane != clean.active_pane
                || prev.language_for(prev.active_pane) != clean.language_for(clean.active_pane));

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
            self.sink.emit(AppEvent::Status(StatusPayload {
                state: ConnectionState::Error,
                message: "Falta la API Key de Deepgram. Agrégala en Ajustes o activa el Modo Demo."
                    .into(),
            }));
            return Err("Missing Deepgram API key".into());
        }

        let ring_buffer = Arc::new(Mutex::new(AudioRingBuffer::new(RING_BUFFER_MAX_SAMPLES)));
        let (audio_tx, mut audio_rx) = mpsc::channel::<AudioChunk>(64);
        let (event_tx, mut event_rx) = mpsc::channel::<SttEvent>(64);

        let is_unified = cfg.caption_mode == CaptionMode::Unified;
        let pane = if is_unified { PaneId::A } else { cfg.active_pane };
        let language = if is_unified {
            match cfg.stt_provider {
                SttProviderKind::Deepgram => "multi".to_string(),
                _ => "auto".to_string(),
            }
        } else {
            cfg.language_for(pane).to_string()
        };

        let stt_tx = spawn_provider_session(
            &cfg,
            pane,
            language.clone(),
            is_unified,
            Arc::clone(&self.local_server),
            Arc::clone(&self.diarizer),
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
            let err_sink = self.sink.clone();
            Some(start_wasapi_capture(
                cfg.audio_source,
                cfg.audio_device_id.clone(),
                audio_tx,
                Arc::clone(&ring_buffer),
                Arc::new(move |err| {
                    err_sink.emit(AppEvent::Status(StatusPayload {
                        state: ConnectionState::Error,
                        message: err,
                    }));
                }),
            ))
        };

        let event_sink = self.sink.clone();
        let event_pump = tokio::spawn(async move {
            while let Some(ev) = event_rx.recv().await {
                match ev {
                    SttEvent::Transcript(payload) => {
                        event_sink.emit(AppEvent::Transcript(payload));
                    }
                    SttEvent::Status(status) => {
                        event_sink.emit(AppEvent::Status(status));
                    }
                }
            }
        });

        let audio_sink = self.sink.clone();
        let tx_for_pump = Arc::clone(&stt_tx_shared);
        let audio_pump = tokio::spawn(async move {
            let mut last_level_emit = Instant::now();
            while let Some(chunk) = audio_rx.recv().await {
                if last_level_emit.elapsed() >= Duration::from_millis(65) {
                    last_level_emit = Instant::now();
                    audio_sink.emit(AppEvent::AudioLevel(chunk.rms_level));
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

        self.sink.emit(AppEvent::AudioLevel(0.0));
        self.sink.emit(AppEvent::Status(StatusPayload {
            state: ConnectionState::Paused,
            message: "Subtítulos en pausa".into(),
        }));
        Ok(())
    }

    pub async fn set_active_pane(&self, target: PaneId) -> Result<PaneId, String> {
        let (is_unified, language) = {
            let mut cfg = self.settings.lock().unwrap();
            cfg.active_pane = target;
            (
                cfg.caption_mode == CaptionMode::Unified,
                cfg.language_for(target).to_string(),
            )
        };

        if is_unified {
            return Ok(PaneId::A);
        }

        self.sink.emit(AppEvent::ActivePaneChanged {
            active_pane: target,
            language,
        });

        let is_running = *self.is_running.lock().unwrap();
        if is_running {
            self.switch_active_pane(target).await?;
        }
        Ok(target)
    }

    pub async fn toggle_active_pane(&self) -> Result<PaneId, String> {
        let (is_unified, next) = {
            let cfg = self.settings.lock().unwrap();
            (cfg.caption_mode == CaptionMode::Unified, cfg.active_pane.other())
        };
        if is_unified {
            return Ok(PaneId::A);
        }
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
            false,
            Arc::clone(&self.local_server),
            Arc::clone(&self.diarizer),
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
    diarize: bool,
    local_server: Arc<LocalWhisperServer>,
    diarizer: Arc<LocalSpeakerDiarizer>,
    event_tx: mpsc::Sender<SttEvent>,
) -> mpsc::Sender<SttCommand> {
    match cfg.stt_provider {
        SttProviderKind::Deepgram => spawn_deepgram_session(
            pane,
            language,
            cfg.deepgram_api_key.clone(),
            cfg.keyterms.clone(),
            diarize,
            event_tx,
        ),
        SttProviderKind::Local => spawn_local_whisper_session(
            local_server,
            diarizer,
            diarize,
            cfg.diarization_threshold,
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

        let unified_script: [(u32, &str, &str); 6] = [
            (
                1,
                "en-US",
                "Good morning, could you please confirm your full name and date of birth?",
            ),
            (
                2,
                "es-419",
                "Buenos días, me llamo Carlos Mendoza y nací el catorce de mayo.",
            ),
            (
                1,
                "en-US",
                "Thank you. The doctor mentioned that your lab results look stable.",
            ),
            (
                3,
                "es-419",
                "Disculpe, soy la esposa del paciente, ¿necesita tomar el medicamento en ayunas?",
            ),
            (
                1,
                "en-US",
                "Yes, please take one tablet every morning before breakfast.",
            ),
            (
                2,
                "es-419",
                "Perfecto, muchas gracias por la aclaración.",
            ),
        ];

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
            let (mode, pane, lang) = {
                let s = settings.lock().unwrap();
                (
                    s.caption_mode,
                    s.active_pane,
                    s.language_for(s.active_pane).to_string(),
                )
            };

            let (speaker, phrase_lang, phrase) = if mode == CaptionMode::Unified {
                let (spk, l, p) = unified_script[idx % unified_script.len()];
                (Some(spk), l.to_string(), p)
            } else {
                let p = if lang.starts_with("es") {
                    es_phrases[idx % es_phrases.len()]
                } else {
                    en_phrases[idx % en_phrases.len()]
                };
                (None, lang.clone(), p)
            };

            let words: Vec<&str> = phrase.split_whitespace().collect();
            let mut acc = String::new();

            for (w_idx, word) in words.iter().enumerate() {
                if !acc.is_empty() {
                    acc.push(' ');
                }
                acc.push_str(word);

                let (cur_mode, cur_pane, cur_lang) = {
                    let s = settings.lock().unwrap();
                    (
                        s.caption_mode,
                        s.active_pane,
                        s.language_for(s.active_pane).to_string(),
                    )
                };
                if cur_mode != mode
                    || (mode == CaptionMode::Bilingual && (cur_pane != pane || cur_lang != lang))
                {
                    let _ = event_tx
                        .send(SttEvent::Transcript(TranscriptPayload {
                            pane,
                            language: phrase_lang.clone(),
                            text: acc.clone(),
                            is_final: true,
                            speech_final: true,
                            speaker,
                            detected_language: if mode == CaptionMode::Unified {
                                Some(phrase_lang.clone())
                            } else {
                                None
                            },
                        }))
                        .await;
                    break;
                }

                let is_last = w_idx + 1 == words.len();
                let _ = event_tx
                    .send(SttEvent::Transcript(TranscriptPayload {
                        pane,
                        language: phrase_lang.clone(),
                        text: acc.clone(),
                        is_final: is_last,
                        speech_final: is_last,
                        speaker,
                        detected_language: if mode == CaptionMode::Unified {
                            Some(phrase_lang.clone())
                        } else {
                            None
                        },
                    }))
                    .await;

                tokio::time::sleep(Duration::from_millis(if is_last { 750 } else { 190 })).await;
            }
            idx = idx.wrapping_add(1);
        }
    })
}
