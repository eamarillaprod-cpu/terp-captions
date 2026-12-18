pub mod offline;
pub mod online;

use crate::config::TranslationProviderKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationQuery {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub provider_override: Option<TranslationProviderKind>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationEntry {
    pub text: String,
    pub pos: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationResult {
    pub query: String,
    pub source_lang: String,
    pub target_lang: String,
    pub provider_used: String,
    pub primary: Vec<TranslationEntry>,
    pub alternatives: Vec<TranslationEntry>,
    pub suggestions: Vec<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineDictStatus {
    pub installed: bool,
    pub en_es_entries: usize,
    pub es_en_entries: usize,
    pub dict_dir: String,
}

pub fn normalize_short_lang(lang: &str) -> &'static str {
    if lang.trim().to_ascii_lowercase().starts_with("es") {
        "es"
    } else {
        "en"
    }
}
