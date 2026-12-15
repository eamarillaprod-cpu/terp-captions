use tauri::AppHandle;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

pub fn register_toggle_shortcut(app: &AppHandle, combo: &str) -> Result<String, String> {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        return Err("El atajo no puede estar vacío".into());
    }

    let manager = app.global_shortcut();
    let _ = manager.unregister_all();

    manager
        .register(trimmed)
        .map_err(|e| format!("No se pudo registrar el atajo '{trimmed}': {e}"))?;

    Ok(trimmed.to_string())
}
