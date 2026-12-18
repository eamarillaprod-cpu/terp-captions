pub mod resampler;
pub mod wasapi_capture;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: crate::config::AudioSourceKind,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub pcm_le_bytes: Vec<u8>,
    pub rms_level: f32,
}
