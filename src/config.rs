use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CaptionMode {
    Unified,
    Bilingual,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SplitLayout {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum PaneId {
    A,
    B,
}

impl PaneId {
    pub fn other(self) -> Self {
        match self {
            PaneId::A => PaneId::B,
            PaneId::B => PaneId::A,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AudioSourceKind {
    System,
    Microphone,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SttProviderKind {
    Deepgram,
    Demo,
    Local,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TranslationProviderKind {
    #[serde(alias = "deepl")]
    Offline,
    FreeApi,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub caption_mode: CaptionMode,
    pub diarization_threshold: f32,
    pub layout: SplitLayout,
    pub pane_a_lang: String,
    pub pane_b_lang: String,
    pub active_pane: PaneId,
    pub toggle_hotkey: String,
    pub font_size: u32,
    pub font_family: String,
    pub opacity: f32,
    pub always_on_top: bool,
    pub audio_source: AudioSourceKind,
    pub audio_device_id: Option<String>,
    pub stt_provider: SttProviderKind,
    pub local_model: String,
    pub deepgram_api_key: String,
    pub keyterms: Vec<String>,
    pub translation_provider: TranslationProviderKind,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            caption_mode: CaptionMode::Unified,
            diarization_threshold: 0.58,
            layout: SplitLayout::Horizontal,
            pane_a_lang: "es-419".to_string(),
            pane_b_lang: "en-US".to_string(),
            active_pane: PaneId::A,
            toggle_hotkey: "Alt+Space".to_string(),
            font_size: 20,
            font_family: "Segoe UI".to_string(),
            opacity: 0.86,
            always_on_top: true,
            audio_source: AudioSourceKind::System,
            audio_device_id: None,
            stt_provider: SttProviderKind::Local,
            local_model: "ggml-small-q5_1.bin".to_string(),
            deepgram_api_key: String::new(),
            keyterms: Vec::new(),
            translation_provider: TranslationProviderKind::Offline,
        }
    }
}

impl AppSettings {
    pub fn language_for(&self, pane: PaneId) -> &str {
        match pane {
            PaneId::A => &self.pane_a_lang,
            PaneId::B => &self.pane_b_lang,
        }
    }

    pub fn sanitized(mut self) -> Self {
        self.diarization_threshold = self.diarization_threshold.clamp(0.35, 0.85);
        self.font_size = self.font_size.clamp(12, 48);
        self.opacity = self.opacity.clamp(0.55, 1.0);
        if self.pane_a_lang.trim().is_empty() {
            self.pane_a_lang = "es-419".to_string();
        }
        if self.pane_b_lang.trim().is_empty() {
            self.pane_b_lang = "en-US".to_string();
        }
        if self.toggle_hotkey.trim().is_empty() {
            self.toggle_hotkey = "Alt+Space".to_string();
        }
        if self.local_model.trim().is_empty() {
            self.local_model = "ggml-small-q5_1.bin".to_string();
        }
        self.keyterms = self
            .keyterms
            .into_iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        self
    }
}

pub fn settings_path() -> Result<PathBuf, String> {
    let base = dirs::config_dir()
        .ok_or_else(|| "Unable to resolve Windows config directory".to_string())?;
    Ok(base.join("terp-captions").join("settings.json"))
}

pub fn load_settings() -> AppSettings {
    let Ok(path) = settings_path() else {
        return AppSettings::default();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return AppSettings::default();
    };
    serde_json::from_str::<AppSettings>(&contents)
        .map(AppSettings::sanitized)
        .unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating config dir: {e}"))?;
    }
    let clean = settings.clone().sanitized();
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|e| format!("Failed serializing settings: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json).map_err(|e| format!("Failed writing temp settings: {e}"))?;
    fs::rename(&tmp_path, &path).map_err(|e| format!("Failed replacing settings file: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_bounds_and_defaults() {
        let dirty = AppSettings {
            font_size: 99,
            opacity: 0.1,
            pane_a_lang: "  ".into(),
            keyterms: vec!["  Cardiología ".into(), "".into()],
            ..Default::default()
        };
        let clean = dirty.sanitized();
        assert_eq!(clean.font_size, 48);
        assert!((clean.opacity - 0.55).abs() < f32::EPSILON);
        assert_eq!(clean.pane_a_lang, "es-419");
        assert_eq!(clean.keyterms, vec!["Cardiología".to_string()]);
    }
}
