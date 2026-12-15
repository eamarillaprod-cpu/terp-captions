use crate::translate::{normalize_short_lang, OfflineDictStatus, TranslationEntry, TranslationResult};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Deserialize)]
pub struct DictRecord {
    pub t: Vec<String>,
    pub p: Option<String>,
}

pub struct DictIndex {
    entries: HashMap<String, DictRecord>,
    folded: HashMap<String, String>,
    sorted_keys: Vec<String>,
}

impl DictIndex {
    pub fn from_map(entries: HashMap<String, DictRecord>) -> Self {
        let mut folded = HashMap::with_capacity(entries.len());
        let mut sorted_keys = Vec::with_capacity(entries.len());
        for k in entries.keys() {
            sorted_keys.push(k.clone());
            let fk = fold_accents(k);
            folded.entry(fk).or_insert_with(|| k.clone());
        }
        sorted_keys.sort_unstable();
        Self {
            entries,
            folded,
            sorted_keys,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn lookup_exact_or_stem(&self, word: &str, source_short: &str) -> Option<(String, &DictRecord)> {
        let cleaned = trim_punctuation(word).to_lowercase();
        if cleaned.is_empty() {
            return None;
        }
        if let Some(rec) = self.entries.get(&cleaned) {
            return Some((cleaned, rec));
        }

        let fk = fold_accents(&cleaned);
        if let Some(orig) = self.folded.get(&fk) {
            if let Some(rec) = self.entries.get(orig) {
                return Some((orig.clone(), rec));
            }
        }

        for candidate in generate_stem_candidates(&cleaned, source_short) {
            if let Some(rec) = self.entries.get(&candidate) {
                return Some((candidate, rec));
            }
            let fc = fold_accents(&candidate);
            if let Some(orig) = self.folded.get(&fc) {
                if let Some(rec) = self.entries.get(orig) {
                    return Some((orig.clone(), rec));
                }
            }
        }

        None
    }

    pub fn prefix_suggestions(&self, prefix: &str, limit: usize) -> Vec<String> {
        let cleaned = trim_punctuation(prefix).to_lowercase();
        if cleaned.len() < 2 {
            return Vec::new();
        }
        let pos = self.sorted_keys.partition_point(|k| k.as_str() < cleaned.as_str());
        let mut out = Vec::new();
        for key in self.sorted_keys.iter().skip(pos).take(limit * 3) {
            if key.starts_with(&cleaned) {
                out.push(key.clone());
                if out.len() >= limit {
                    break;
                }
            } else {
                break;
            }
        }
        out
    }
}

struct LoadedDictionaries {
    en_es: DictIndex,
    es_en: DictIndex,
}

pub struct OfflineDictionary {
    cache: Mutex<Option<LoadedDictionaries>>,
}

impl OfflineDictionary {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    pub fn dict_dir() -> Result<PathBuf, String> {
        let base = dirs::config_dir()
            .ok_or_else(|| "Unable to resolve Windows config directory".to_string())?;
        Ok(base.join("terp-captions").join("dict"))
    }

    fn ensure_loaded(&self) -> Result<(), String> {
        let mut guard = self.cache.lock().unwrap();
        if guard.is_some() {
            return Ok(());
        }
        let dir = Self::dict_dir()?;
        let en_path = dir.join("en-es.json");
        let es_path = dir.join("es-en.json");
        if !en_path.is_file() || !es_path.is_file() {
            return Err(format!(
                "No se encontraron los diccionarios offline en {}",
                dir.display()
            ));
        }

        let en_raw = fs::read_to_string(&en_path)
            .map_err(|e| format!("Error leyendo en-es.json: {e}"))?;
        let es_raw = fs::read_to_string(&es_path)
            .map_err(|e| format!("Error leyendo es-en.json: {e}"))?;

        let en_map: HashMap<String, DictRecord> = serde_json::from_str(&en_raw)
            .map_err(|e| format!("Error parseando en-es.json: {e}"))?;
        let es_map: HashMap<String, DictRecord> = serde_json::from_str(&es_raw)
            .map_err(|e| format!("Error parseando es-en.json: {e}"))?;

        *guard = Some(LoadedDictionaries {
            en_es: DictIndex::from_map(en_map),
            es_en: DictIndex::from_map(es_map),
        });
        Ok(())
    }

    pub fn status(&self) -> OfflineDictStatus {
        let dir_str = Self::dict_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        if self.ensure_loaded().is_err() {
            return OfflineDictStatus {
                installed: false,
                en_es_entries: 0,
                es_en_entries: 0,
                dict_dir: dir_str,
            };
        }
        let guard = self.cache.lock().unwrap();
        let loaded = guard.as_ref().unwrap();
        OfflineDictStatus {
            installed: true,
            en_es_entries: loaded.en_es.len(),
            es_en_entries: loaded.es_en.len(),
            dict_dir: dir_str,
        }
    }

    pub fn lookup(&self, text: &str, source_lang: &str, target_lang: &str) -> Result<TranslationResult, String> {
        self.ensure_loaded()?;
        let guard = self.cache.lock().unwrap();
        let loaded = guard.as_ref().unwrap();

        let src_short = normalize_short_lang(source_lang);
        let index = if src_short == "es" {
            &loaded.es_en
        } else {
            &loaded.en_es
        };

        Ok(lookup_in_index(index, text, source_lang, target_lang))
    }
}

pub fn lookup_in_index(
    index: &DictIndex,
    raw_query: &str,
    source_lang: &str,
    target_lang: &str,
) -> TranslationResult {
    let query = trim_punctuation(raw_query).to_string();
    let src_short = normalize_short_lang(source_lang);

    if query.is_empty() {
        return TranslationResult {
            query: raw_query.trim().to_string(),
            source_lang: source_lang.to_string(),
            target_lang: target_lang.to_string(),
            provider_used: "Diccionario Offline (FreeDict)".into(),
            primary: Vec::new(),
            alternatives: Vec::new(),
            suggestions: Vec::new(),
            warning: Some("Selecciona una palabra o frase para traducir.".into()),
        };
    }

    if let Some((matched_headword, rec)) = index.lookup_exact_or_stem(&query, src_short) {
        let mut iter = rec.t.iter();
        let mut primary = Vec::new();
        if let Some(first) = iter.next() {
            primary.push(TranslationEntry {
                text: first.clone(),
                pos: rec.p.clone(),
                note: if matched_headword != query.to_lowercase() {
                    Some(format!("forma base: {matched_headword}"))
                } else {
                    None
                },
            });
        }
        let alternatives = iter
            .map(|tr| TranslationEntry {
                text: tr.clone(),
                pos: rec.p.clone(),
                note: None,
            })
            .collect();

        return TranslationResult {
            query,
            source_lang: source_lang.to_string(),
            target_lang: target_lang.to_string(),
            provider_used: "Diccionario Offline (FreeDict)".into(),
            primary,
            alternatives,
            suggestions: Vec::new(),
            warning: None,
        };
    }

    // Multi-word phrase breakdown when exact phrase isn't in dictionary
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.len() >= 2 && words.len() <= 8 {
        let mut seen = HashSet::new();
        let mut breakdown = Vec::new();
        for w in &words {
            let cw = trim_punctuation(w);
            if cw.is_empty() || !seen.insert(cw.to_lowercase()) {
                continue;
            }
            if let Some((_, rec)) = index.lookup_exact_or_stem(cw, src_short) {
                if !rec.t.is_empty() {
                    let preview = rec.t.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                    breakdown.push(TranslationEntry {
                        text: preview,
                        pos: rec.p.clone(),
                        note: Some(cw.to_string()),
                    });
                }
            }
        }
        if !breakdown.is_empty() {
            return TranslationResult {
                query,
                source_lang: source_lang.to_string(),
                target_lang: target_lang.to_string(),
                provider_used: "Diccionario Offline (por palabra)".into(),
                primary: Vec::new(),
                alternatives: breakdown,
                suggestions: Vec::new(),
                warning: Some("Frase completa no encontrada en el diccionario local; mostrando equivalencias por palabra (usa API Gratis para frases largas).".into()),
            };
        }
    }

    let suggestions = index.prefix_suggestions(&query, 6);
    TranslationResult {
        query,
        source_lang: source_lang.to_string(),
        target_lang: target_lang.to_string(),
        provider_used: "Diccionario Offline (FreeDict)".into(),
        primary: Vec::new(),
        alternatives: Vec::new(),
        suggestions,
        warning: Some("No se encontró esa entrada en el diccionario offline.".into()),
    }
}

pub fn trim_punctuation(s: &str) -> &str {
    s.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '.' | ',' | ';' | ':' | '!' | '?' | '¿' | '¡' | '"' | '\'' | '(' | ')' | '[' | ']' | '«' | '»' | '—' | '-'
            )
    })
}

pub fn fold_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

fn generate_stem_candidates(word: &str, source_short: &str) -> Vec<String> {
    let mut cands = Vec::new();
    if source_short == "es" {
        if let Some(stem) = word.strip_suffix("mente") {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
            }
        }
        if let Some(stem) = word.strip_suffix("es") {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
            }
        }
        if let Some(stem) = word.strip_suffix('s') {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
            }
        }
    } else {
        if let Some(stem) = word.strip_suffix("ies") {
            if stem.len() >= 2 {
                cands.push(format!("{stem}y"));
            }
        }
        if let Some(stem) = word.strip_suffix("es") {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
            }
        }
        if let Some(stem) = word.strip_suffix('s') {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
            }
        }
        if let Some(stem) = word.strip_suffix("ing") {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
                cands.push(format!("{stem}e"));
            }
        }
        if let Some(stem) = word.strip_suffix("ed") {
            if stem.len() >= 3 {
                cands.push(stem.to_string());
                cands.push(format!("{stem}e"));
            }
        }
    }
    cands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> DictIndex {
        let mut map = HashMap::new();
        map.insert(
            "cardiología".into(),
            DictRecord {
                t: vec!["cardiology".into()],
                p: Some("n".into()),
            },
        );
        map.insert(
            "dolor".into(),
            DictRecord {
                t: vec!["pain".into(), "ache".into()],
                p: Some("n".into()),
            },
        );
        map.insert(
            "schedule".into(),
            DictRecord {
                t: vec!["programar".into(), "horario".into()],
                p: Some("v".into()),
            },
        );
        map.insert(
            "patient".into(),
            DictRecord {
                t: vec!["paciente".into()],
                p: Some("n".into()),
            },
        );
        DictIndex::from_map(map)
    }

    #[test]
    fn resolves_exact_and_accent_folded_and_punctuation() {
        let idx = sample_index();
        let res = lookup_in_index(&idx, "¿cardiologia?", "es-419", "en-US");
        assert_eq!(res.primary.len(), 1);
        assert_eq!(res.primary[0].text, "cardiology");
    }

    #[test]
    fn resolves_stems_and_multiword_breakdown() {
        let idx = sample_index();
        let stemmed = lookup_in_index(&idx, "scheduled", "en-US", "es-419");
        assert_eq!(stemmed.primary[0].text, "programar");

        let phrase = lookup_in_index(&idx, "patient scheduled", "en-US", "es-419");
        assert_eq!(phrase.alternatives.len(), 2);
        assert_eq!(phrase.alternatives[0].note.as_deref(), Some("patient"));
    }
}
