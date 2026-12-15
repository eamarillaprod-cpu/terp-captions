pub mod audio;
pub mod config;
pub mod hotkeys;
pub mod stt;
pub mod translate;

use crate::audio::wasapi_capture::list_audio_devices as enumerate_devices;
use crate::audio::AudioDeviceInfo;
use crate::config::{load_settings, save_settings, AppSettings, PaneId, TranslationProviderKind};
use crate::stt::local_whisper::{get_local_stt_status as query_local_stt_status, LocalEngineStatus};
use crate::stt::router::CaptionRouter;
use crate::translate::offline::OfflineDictionary;
use crate::translate::online::translate_free_api;
use crate::translate::{OfflineDictStatus, TranslationQuery, TranslationRequest, TranslationResult};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::ShortcutState;

struct AppState {
    router: Arc<CaptionRouter>,
    pane_lines: std::sync::Mutex<(u32, u32)>,
    translator_query: std::sync::Mutex<Option<TranslationQuery>>,
    offline_dict: Arc<OfflineDictionary>,
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.router.get_settings()
}

#[tauri::command]
async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let prev = state.router.get_settings();
    let updated = state.router.update_settings(settings).await;
    save_settings(&updated)?;

    if prev.always_on_top != updated.always_on_top {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.set_always_on_top(updated.always_on_top);
        }
    }

    if prev.toggle_hotkey != updated.toggle_hotkey {
        hotkeys::register_toggle_shortcut(&app, &updated.toggle_hotkey)?;
    }

    let _ = app.emit("settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn get_pane_lines(state: State<'_, AppState>) -> (u32, u32) {
    *state.pane_lines.lock().unwrap()
}

#[tauri::command]
async fn open_settings_window(
    app: AppHandle,
    state: State<'_, AppState>,
    lines_a: Option<u32>,
    lines_b: Option<u32>,
) -> Result<(), String> {
    if let (Some(la), Some(lb)) = (lines_a, lines_b) {
        *state.pane_lines.lock().unwrap() = (la, lb);
    }

    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App("index.html".into()))
        .title("Configuración — terp-captions")
        .inner_size(580.0, 690.0)
        .min_inner_size(460.0, 520.0)
        .center()
        .resizable(true)
        .decorations(true)
        .always_on_top(true)
        .build()
        .map_err(|e| format!("No se pudo abrir la ventana de configuración: {e}"))?;

    Ok(())
}

#[tauri::command]
fn list_audio_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    enumerate_devices()
}

#[tauri::command]
fn get_local_stt_status(state: State<'_, AppState>) -> LocalEngineStatus {
    let model = state.router.get_settings().local_model;
    query_local_stt_status(&model)
}

#[tauri::command]
fn get_offline_dict_status(state: State<'_, AppState>) -> OfflineDictStatus {
    state.offline_dict.status()
}

#[tauri::command]
fn get_initial_translation_query(state: State<'_, AppState>) -> Option<TranslationQuery> {
    state.translator_query.lock().unwrap().clone()
}

#[tauri::command]
async fn open_translator_window(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    source_lang: String,
    target_lang: String,
) -> Result<(), String> {
    let query = TranslationQuery {
        text,
        source_lang,
        target_lang,
    };
    *state.translator_query.lock().unwrap() = Some(query.clone());

    if let Some(win) = app.get_webview_window("translator") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit("translator-query", &query);
        return Ok(());
    }

    WebviewWindowBuilder::new(&app, "translator", WebviewUrl::App("index.html".into()))
        .title("Traducción — terp-captions")
        .inner_size(450.0, 400.0)
        .min_inner_size(360.0, 280.0)
        .center()
        .resizable(true)
        .decorations(true)
        .always_on_top(true)
        .build()
        .map_err(|e| format!("No se pudo abrir la ventana de traducción: {e}"))?;

    Ok(())
}

#[tauri::command]
async fn translate_text(
    state: State<'_, AppState>,
    request: TranslationRequest,
) -> Result<TranslationResult, String> {
    let cfg = state.router.get_settings();
    let provider = request.provider_override.unwrap_or(cfg.translation_provider);
    let dict = Arc::clone(&state.offline_dict);

    match provider {
        TranslationProviderKind::Offline => {
            let text = request.text;
            let src = request.source_lang;
            let dst = request.target_lang;
            tokio::task::spawn_blocking(move || dict.lookup(&text, &src, &dst))
                .await
                .map_err(|e| format!("Translation task failed: {e}"))?
        }
        TranslationProviderKind::FreeApi => {
            translate_free_api(
                &request.text,
                &request.source_lang,
                &request.target_lang,
                &dict,
            )
            .await
        }
    }
}

#[tauri::command]
async fn set_active_pane(state: State<'_, AppState>, pane: PaneId) -> Result<PaneId, String> {
    let res = state.router.set_active_pane(pane).await?;
    let current = state.router.get_settings();
    let _ = save_settings(&current);
    Ok(res)
}

#[tauri::command]
async fn toggle_active_pane(state: State<'_, AppState>) -> Result<PaneId, String> {
    let res = state.router.toggle_active_pane().await?;
    let current = state.router.get_settings();
    let _ = save_settings(&current);
    Ok(res)
}

#[tauri::command]
async fn start_captions(state: State<'_, AppState>) -> Result<(), String> {
    state.router.start().await
}

#[tauri::command]
async fn stop_captions(state: State<'_, AppState>) -> Result<(), String> {
    state.router.stop().await
}

#[tauri::command]
async fn set_hotkey(
    app: AppHandle,
    state: State<'_, AppState>,
    hotkey: String,
) -> Result<String, String> {
    let registered = hotkeys::register_toggle_shortcut(&app, &hotkey)?;
    let mut cfg = state.router.get_settings();
    cfg.toggle_hotkey = registered.clone();
    let updated = state.router.update_settings(cfg).await;
    save_settings(&updated)?;
    Ok(registered)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_settings = load_settings();
    let initial_hotkey = initial_settings.toggle_hotkey.clone();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        if let Some(state) = app.try_state::<AppState>() {
                            let router = Arc::clone(&state.router);
                            tauri::async_runtime::spawn(async move {
                                let _ = router.toggle_active_pane().await;
                            });
                        }
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            let router = Arc::new(CaptionRouter::new(handle.clone(), initial_settings.clone()));
            app.manage(AppState {
                router,
                pane_lines: std::sync::Mutex::new((3, 3)),
                translator_query: std::sync::Mutex::new(None),
                offline_dict: Arc::new(OfflineDictionary::new()),
            });

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_always_on_top(initial_settings.always_on_top);
                #[cfg(target_os = "windows")]
                {
                    let _ = window_vibrancy::apply_acrylic(&window, Some((14, 17, 24, 210)));
                }
            }

            // Register initial global shortcut; ignore non-fatal conflicts on startup.
            let _ = hotkeys::register_toggle_shortcut(&handle, &initial_hotkey);

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, WindowEvent::CloseRequested { .. }) {
                for label in ["settings", "translator"] {
                    if let Some(child_win) = window.app_handle().get_webview_window(label) {
                        let _ = child_win.close();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            get_pane_lines,
            open_settings_window,
            open_translator_window,
            get_initial_translation_query,
            translate_text,
            get_offline_dict_status,
            list_audio_devices,
            set_active_pane,
            toggle_active_pane,
            start_captions,
            stop_captions,
            set_hotkey,
            get_local_stt_status,
        ])
        .build(tauri::generate_context!())
        .expect("error while building terp-captions")
        .run(|app_handle, event| {
            if let RunEvent::Exit = event {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.router.shutdown();
                }
            }
        });
}
