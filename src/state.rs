use crate::config::PaneId;
use crate::stt::TranscriptPayload;

pub const CAPTION_LINE_HEIGHT_RATIO: f32 = 1.35;
const MAX_HISTORY_SEGMENTS: usize = 120;
const MAX_MERGED_SEGMENT_CHARS: usize = 240;

#[derive(Debug, Clone, Copy)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn from_rgb(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LanguageMeta {
    pub code: &'static str,
    pub short_label: &'static str,
    pub name: &'static str,
    pub accent: Rgba,
    pub tint_bg: Rgba,
}

pub const SUPPORTED_LANGUAGES: &[LanguageMeta] = &[
    LanguageMeta {
        code: "es-419",
        short_label: "ES",
        name: "Español (LATAM)",
        accent: Rgba::from_rgb(52, 211, 153, 1.0),
        tint_bg: Rgba::from_rgb(52, 211, 153, 0.14),
    },
    LanguageMeta {
        code: "en-US",
        short_label: "EN",
        name: "English (US)",
        accent: Rgba::from_rgb(56, 189, 248, 1.0),
        tint_bg: Rgba::from_rgb(56, 189, 248, 0.14),
    },
];

pub const FONT_OPTIONS: &[(&str, &str)] = &[
    ("Segoe UI", "Segoe UI (Sistema)"),
    ("Inter", "Inter"),
    ("Atkinson Hyperlegible", "Atkinson Hyperlegible"),
    ("JetBrains Mono", "JetBrains Mono"),
];

pub const LOCAL_MODEL_OPTIONS: &[(&str, &str)] = &[
    (
        "ggml-small-q5_1.bin",
        "Small Q5_1 — Balanceado (Recomendado · ~180 ms)",
    ),
    (
        "ggml-base-q5_1.bin",
        "Base Q5_1 — Ultra rápido (~80 ms)",
    ),
    (
        "ggml-large-v3-turbo-q5_0.bin",
        "Large v3 Turbo Q5_0 — Máxima precisión",
    ),
];

pub fn get_language_meta(code: &str) -> LanguageMeta {
    SUPPORTED_LANGUAGES
        .iter()
        .copied()
        .find(|item| item.code.eq_ignore_ascii_case(code))
        .unwrap_or(LanguageMeta {
            code: "es-419",
            short_label: if code.to_ascii_lowercase().starts_with("en") {
                "EN"
            } else {
                "ES"
            },
            name: "Idioma",
            accent: Rgba::from_rgb(167, 139, 250, 1.0),
            tint_bg: Rgba::from_rgb(167, 139, 250, 0.14),
        })
}

pub fn short_lang_badge(code: &str) -> Option<&'static str> {
    let lower = code.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "auto" || lower == "multi" {
        return None;
    }
    if lower.starts_with("es") {
        Some("ES")
    } else if lower.starts_with("en") {
        Some("EN")
    } else {
        Some(get_language_meta(code).short_label)
    }
}

#[derive(Debug, Clone)]
pub struct SpeakerStyle {
    pub label: String,
    pub accent: Rgba,
    pub tint_bg: Rgba,
}

const SPEAKER_PALETTE: &[(Rgba, Rgba)] = &[
    (Rgba::from_rgb(56, 189, 248, 1.0), Rgba::from_rgb(56, 189, 248, 0.16)),   // Sky
    (Rgba::from_rgb(52, 211, 153, 1.0), Rgba::from_rgb(52, 211, 153, 0.16)),   // Emerald
    (Rgba::from_rgb(251, 191, 36, 1.0), Rgba::from_rgb(251, 191, 36, 0.16)),   // Amber
    (Rgba::from_rgb(192, 132, 252, 1.0), Rgba::from_rgb(192, 132, 252, 0.16)), // Purple
    (Rgba::from_rgb(251, 113, 133, 1.0), Rgba::from_rgb(251, 113, 133, 0.16)), // Rose
    (Rgba::from_rgb(251, 146, 60, 1.0), Rgba::from_rgb(251, 146, 60, 0.16)),   // Orange
    (Rgba::from_rgb(45, 212, 191, 1.0), Rgba::from_rgb(45, 212, 191, 0.16)),   // Teal
    (Rgba::from_rgb(244, 114, 182, 1.0), Rgba::from_rgb(244, 114, 182, 0.16)), // Pink
];

pub fn get_speaker_style(speaker: u32) -> SpeakerStyle {
    let safe_id = speaker.max(1);
    let (accent, tint_bg) = SPEAKER_PALETTE[((safe_id - 1) as usize) % SPEAKER_PALETTE.len()];
    SpeakerStyle {
        label: format!("Hablante {safe_id}"),
        accent,
        tint_bg,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineCapacityMetrics {
    pub line_height_px: f32,
    pub max_lines: u32,
    pub viewport_height_px: f32,
}

pub fn compute_max_visible_lines(container_height_px: f32, font_size_px: u32) -> LineCapacityMetrics {
    let safe_font = (font_size_px as f32).max(10.0);
    let line_height_px = (safe_font * CAPTION_LINE_HEIGHT_RATIO).round().max(12.0);
    let safe_height = container_height_px.max(0.0);
    let max_lines = ((safe_height / line_height_px).floor() as u32).max(1);
    LineCapacityMetrics {
        line_height_px,
        max_lines,
        viewport_height_px: max_lines as f32 * line_height_px,
    }
}

#[derive(Debug, Clone, Default)]
pub struct PaneTranscriptState {
    pub committed_lines: Vec<String>,
    pub interim_text: String,
}

#[derive(Debug, Clone, Default)]
pub struct BilingualTranscripts {
    pub a: PaneTranscriptState,
    pub b: PaneTranscriptState,
}

impl BilingualTranscripts {
    pub fn pane(&self, id: PaneId) -> &PaneTranscriptState {
        match id {
            PaneId::A => &self.a,
            PaneId::B => &self.b,
        }
    }

    pub fn pane_mut(&mut self, id: PaneId) -> &mut PaneTranscriptState {
        match id {
            PaneId::A => &mut self.a,
            PaneId::B => &mut self.b,
        }
    }

    pub fn apply(&mut self, event: &TranscriptPayload) {
        let trimmed = event.text.trim();
        if trimmed.is_empty() {
            return;
        }
        let pane = self.pane_mut(event.pane);
        if event.is_final {
            pane.committed_lines.push(trimmed.to_string());
            if pane.committed_lines.len() > MAX_HISTORY_SEGMENTS {
                let overflow = pane.committed_lines.len() - MAX_HISTORY_SEGMENTS;
                pane.committed_lines.drain(0..overflow);
            }
            pane.interim_text.clear();
        } else {
            pane.interim_text = trimmed.to_string();
        }
    }

    pub fn clear(&mut self) {
        self.a.committed_lines.clear();
        self.a.interim_text.clear();
        self.b.committed_lines.clear();
        self.b.interim_text.clear();
    }

    pub fn swap(&mut self) {
        std::mem::swap(&mut self.a, &mut self.b);
    }
}

#[derive(Debug, Clone)]
pub struct UnifiedSegment {
    pub speaker: u32,
    pub language: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct UnifiedInterim {
    pub speaker: Option<u32>,
    pub language: String,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct UnifiedTranscriptState {
    pub segments: Vec<UnifiedSegment>,
    pub interim: Option<UnifiedInterim>,
}

impl UnifiedTranscriptState {
    pub fn apply(&mut self, event: &TranscriptPayload) {
        let trimmed = event.text.trim();
        if trimmed.is_empty() {
            return;
        }
        let resolved_lang = event
            .detected_language
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| (!event.language.is_empty()).then_some(event.language.as_str()))
            .unwrap_or("es-419")
            .to_string();

        if event.is_final {
            let speaker = event.speaker.filter(|&s| s > 0).unwrap_or(1);
            if let Some(last) = self.segments.last_mut() {
                if last.speaker == speaker
                    && last.text.len() + 1 + trimmed.len() <= MAX_MERGED_SEGMENT_CHARS
                {
                    last.language = resolved_lang;
                    last.text.push(' ');
                    last.text.push_str(trimmed);
                    self.interim = None;
                    return;
                }
            }
            self.segments.push(UnifiedSegment {
                speaker,
                language: resolved_lang,
                text: trimmed.to_string(),
            });
            if self.segments.len() > MAX_HISTORY_SEGMENTS {
                let overflow = self.segments.len() - MAX_HISTORY_SEGMENTS;
                self.segments.drain(0..overflow);
            }
            self.interim = None;
        } else {
            self.interim = Some(UnifiedInterim {
                speaker: event.speaker.filter(|&s| s > 0),
                language: resolved_lang,
                text: trimmed.to_string(),
            });
        }
    }

    pub fn clear(&mut self) {
        self.segments.clear();
        self.interim = None;
    }

    pub fn speaker_count(&self) -> usize {
        let mut seen = Vec::<u32>::new();
        for seg in &self.segments {
            if !seen.contains(&seg.speaker) {
                seen.push(seg.speaker);
            }
        }
        if let Some(sp) = self.interim.as_ref().and_then(|i| i.speaker) {
            if !seen.contains(&sp) {
                seen.push(sp);
            }
        }
        seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_line_capacity_prevents_partial_lines() {
        let m = compute_max_visible_lines(100.0, 20);
        // 20 * 1.35 = 27px; floor(100 / 27) = 3 lines = 81px
        assert_eq!(m.line_height_px, 27.0);
        assert_eq!(m.max_lines, 3);
        assert_eq!(m.viewport_height_px, 81.0);
    }

    #[test]
    fn bilingual_reducer_applies_interim_and_final() {
        let mut state = BilingualTranscripts::default();
        state.apply(&TranscriptPayload {
            pane: PaneId::A,
            language: "es-419".into(),
            text: "Hola".into(),
            is_final: false,
            speech_final: false,
            speaker: None,
            detected_language: None,
        });
        assert_eq!(state.a.interim_text, "Hola");
        assert!(state.a.committed_lines.is_empty());

        state.apply(&TranscriptPayload {
            pane: PaneId::A,
            language: "es-419".into(),
            text: "Hola mundo".into(),
            is_final: true,
            speech_final: true,
            speaker: None,
            detected_language: None,
        });
        assert_eq!(state.a.committed_lines, vec!["Hola mundo"]);
        assert!(state.a.interim_text.is_empty());
    }

    #[test]
    fn unified_reducer_merges_same_speaker() {
        let mut state = UnifiedTranscriptState::default();
        state.apply(&TranscriptPayload {
            pane: PaneId::A,
            language: "es-419".into(),
            text: "Buenos días".into(),
            is_final: true,
            speech_final: true,
            speaker: Some(1),
            detected_language: Some("es-419".into()),
        });
        state.apply(&TranscriptPayload {
            pane: PaneId::A,
            language: "es-419".into(),
            text: "¿cómo está?".into(),
            is_final: true,
            speech_final: true,
            speaker: Some(1),
            detected_language: Some("es-419".into()),
        });
        assert_eq!(state.segments.len(), 1);
        assert_eq!(state.segments[0].text, "Buenos días ¿cómo está?");
    }
}
