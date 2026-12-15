use crate::translate::offline::OfflineDictionary;
use crate::translate::{normalize_short_lang, TranslationEntry, TranslationResult};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

#[derive(Deserialize)]
struct MyMemoryResponse {
    #[serde(rename = "responseData")]
    response_data: MyMemoryData,
    matches: Option<Vec<MyMemoryMatch>>,
}

#[derive(Deserialize)]
struct MyMemoryData {
    #[serde(rename = "translatedText")]
    translated_text: String,
}

#[derive(Deserialize)]
struct MyMemoryMatch {
    translation: Option<String>,
}

pub async fn translate_free_api(
    text: &str,
    source_lang: &str,
    target_lang: &str,
    offline_dict: &OfflineDictionary,
) -> Result<TranslationResult, String> {
    let src = normalize_short_lang(source_lang);
    let dst = normalize_short_lang(target_lang);

    let mut url = Url::parse("https://api.mymemory.translated.net/get")
        .map_err(|e| format!("Invalid URL: {e}"))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("q", text.trim());
        qp.append_pair("langpair", &format!("{src}|{dst}"));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Error conectando con API gratuita: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("API gratuita respondió HTTP {}", resp.status()));
    }

    let parsed: MyMemoryResponse = resp
        .json()
        .await
        .map_err(|e| format!("Respuesta JSON inválida: {e}"))?;

    let main_text = parsed.response_data.translated_text.trim().to_string();
    let mut alternatives = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if !main_text.is_empty() {
        seen.insert(main_text.to_lowercase());
    }

    if let Some(matches) = parsed.matches {
        for m in matches {
            if let Some(tr) = m.translation {
                let clean = tr.trim().to_string();
                if !clean.is_empty() && seen.insert(clean.to_lowercase()) {
                    alternatives.push(TranslationEntry {
                        text: clean,
                        pos: None,
                        note: None,
                    });
                    if alternatives.len() >= 5 {
                        break;
                    }
                }
            }
        }
    }

    if text.split_whitespace().count() <= 2 {
        if let Ok(dict_res) = offline_dict.lookup(text, source_lang, target_lang) {
            for entry in dict_res.primary.into_iter().chain(dict_res.alternatives) {
                if seen.insert(entry.text.to_lowercase()) {
                    alternatives.push(entry);
                    if alternatives.len() >= 7 {
                        break;
                    }
                }
            }
        }
    }

    Ok(TranslationResult {
        query: text.trim().to_string(),
        source_lang: source_lang.to_string(),
        target_lang: target_lang.to_string(),
        provider_used: "API Gratuita (MyMemory)".into(),
        primary: if main_text.is_empty() {
            Vec::new()
        } else {
            vec![TranslationEntry {
                text: main_text,
                pos: None,
                note: None,
            }]
        },
        alternatives,
        suggestions: Vec::new(),
        warning: None,
    })
}
