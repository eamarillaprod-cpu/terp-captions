pub mod deepgram;
pub mod diarizer;
pub mod local_whisper;
pub mod router;

use crate::config::PaneId;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptPayload {
    pub pane: PaneId,
    pub language: String,
    pub text: String,
    pub is_final: bool,
    pub speech_final: bool,
    pub speaker: Option<u32>,
    pub detected_language: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub state: ConnectionState,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionState {
    Idle,
    Connecting,
    Listening,
    Paused,
    Error,
}

#[derive(Debug, Clone)]
pub enum SttEvent {
    Transcript(TranscriptPayload),
    Status(StatusPayload),
}

pub enum SttCommand {
    Audio(Vec<u8>),
    FinalizeAndClose,
}
