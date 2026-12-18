use crate::stt::local_whisper::models_dir_path;
use ort::session::Session;
use ort::value::Tensor;
use rustfft::{num_complex::Complex, FftPlanner};
use serde::Serialize;
use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::Mutex;

pub const SPEAKER_MODEL_FILENAME: &str = "speaker-campplus.onnx";

const SAMPLE_RATE: f32 = 16_000.0;
const FRAME_LEN: usize = 400; // 25 ms
const FRAME_SHIFT: usize = 160; // 10 ms
const FFT_SIZE: usize = 512;
const NUM_MEL_BINS: usize = 80;
const LOW_FREQ: f32 = 20.0;
const HIGH_FREQ: f32 = 7_600.0;
const PRE_EMPHASIS: f32 = 0.97;

const MIN_ENROLL_SAMPLES: usize = 8_800; // 0.55 s of speech
const MIN_FIRST_SPEAKER_SAMPLES: usize = 4_800; // 0.30 s for initial speaker
const MAX_SPEAKERS: usize = 12;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiarizerStatus {
    pub installed: bool,
    pub model_name: String,
    pub model_path: String,
}

pub fn speaker_model_path() -> Result<PathBuf, String> {
    Ok(models_dir_path()?.join(SPEAKER_MODEL_FILENAME))
}

pub fn get_diarizer_status() -> DiarizerStatus {
    let path = speaker_model_path().ok();
    let installed = path.as_ref().is_some_and(|p| p.is_file());
    DiarizerStatus {
        installed,
        model_name: SPEAKER_MODEL_FILENAME.to_string(),
        model_path: path
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
    }
}

#[derive(Debug, Clone)]
struct SpeakerProfile {
    id: u32,
    centroid: Vec<f32>,
    count: u32,
}

#[derive(Debug, Default)]
pub struct SpeakerClusterer {
    profiles: Vec<SpeakerProfile>,
    last_speaker: Option<u32>,
}

impl SpeakerClusterer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.profiles.clear();
        self.last_speaker = None;
    }

    pub fn last_speaker(&self) -> Option<u32> {
        self.last_speaker
    }

    pub fn assign_embedding(&mut self, embedding: &[f32], threshold: f32) -> u32 {
        let norm = l2_normalize(embedding);
        if norm.is_empty() {
            return self.last_speaker.unwrap_or(1);
        }

        let mut best_idx: Option<usize> = None;
        let mut best_sim = -1.0f32;
        for (idx, profile) in self.profiles.iter().enumerate() {
            let sim = cosine_similarity(&profile.centroid, &norm);
            if sim > best_sim {
                best_sim = sim;
                best_idx = Some(idx);
            }
        }

        if let Some(idx) = best_idx {
            if best_sim >= threshold || self.profiles.len() >= MAX_SPEAKERS {
                let profile = &mut self.profiles[idx];
                let alpha = if profile.count < 8 { 0.22 } else { 0.10 };
                for (c, &v) in profile.centroid.iter_mut().zip(norm.iter()) {
                    *c = (1.0 - alpha) * *c + alpha * v;
                }
                profile.centroid = l2_normalize(&profile.centroid);
                profile.count = profile.count.saturating_add(1);
                let id = profile.id;
                self.last_speaker = Some(id);
                return id;
            }
        }

        let new_id = (self.profiles.len() as u32) + 1;
        self.profiles.push(SpeakerProfile {
            id: new_id,
            centroid: norm,
            count: 1,
        });
        self.last_speaker = Some(new_id);
        new_id
    }
}

struct FbankExtractor {
    window: Vec<f32>,
    mel_filters: Vec<Vec<(usize, f32)>>,
}

impl FbankExtractor {
    fn new() -> Self {
        // Povey window (Kaldi default): (0.5 - 0.5 * cos(2*pi*i/(N-1)))^0.85
        let window: Vec<f32> = (0..FRAME_LEN)
            .map(|i| {
                let hann = 0.5 - 0.5 * (2.0 * PI * i as f32 / (FRAME_LEN - 1) as f32).cos();
                hann.max(0.0).powf(0.85)
            })
            .collect();

        let mel_filters = build_mel_filterbank(NUM_MEL_BINS, FFT_SIZE, SAMPLE_RATE, LOW_FREQ, HIGH_FREQ);
        Self {
            window,
            mel_filters,
        }
    }

    fn compute(&self, samples: &[f32]) -> Option<(usize, Vec<f32>)> {
        if samples.len() < FRAME_LEN {
            return None;
        }
        let num_frames = 1 + (samples.len() - FRAME_LEN) / FRAME_SHIFT;
        if num_frames < 10 {
            return None;
        }

        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let mut fft_buf = vec![Complex::new(0.0f32, 0.0f32); FFT_SIZE];
        let mut power = vec![0.0f32; FFT_SIZE / 2 + 1];
        let mut features = vec![0.0f32; num_frames * NUM_MEL_BINS];

        for frame_idx in 0..num_frames {
            let start = frame_idx * FRAME_SHIFT;
            let frame = &samples[start..start + FRAME_LEN];

            // Remove DC offset per frame (Kaldi default)
            let mean = frame.iter().copied().sum::<f32>() / FRAME_LEN as f32;

            for i in 0..FRAME_LEN {
                let cur = frame[i] - mean;
                let prev = if i == 0 { cur } else { frame[i - 1] - mean };
                let emph = cur - PRE_EMPHASIS * prev;
                fft_buf[i] = Complex::new(emph * self.window[i], 0.0);
            }
            for item in &mut fft_buf[FRAME_LEN..FFT_SIZE] {
                *item = Complex::new(0.0, 0.0);
            }

            fft.process(&mut fft_buf);

            for (k, p) in power.iter_mut().enumerate() {
                let c = fft_buf[k];
                *p = c.re * c.re + c.im * c.im;
            }

            let out_offset = frame_idx * NUM_MEL_BINS;
            for (m, filter) in self.mel_filters.iter().enumerate() {
                let mut energy = 0.0f32;
                for &(bin, weight) in filter {
                    energy += power[bin] * weight;
                }
                features[out_offset + m] = energy.max(1e-10).ln();
            }
        }

        // Per-utterance CMN (subtract mean per mel bin across all frames)
        for m in 0..NUM_MEL_BINS {
            let mut sum = 0.0f32;
            for t in 0..num_frames {
                sum += features[t * NUM_MEL_BINS + m];
            }
            let mean = sum / num_frames as f32;
            for t in 0..num_frames {
                features[t * NUM_MEL_BINS + m] -= mean;
            }
        }

        Some((num_frames, features))
    }
}

pub struct LocalSpeakerDiarizer {
    session: Mutex<Option<Session>>,
    clusterer: Mutex<SpeakerClusterer>,
    fbank: FbankExtractor,
}

impl LocalSpeakerDiarizer {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
            clusterer: Mutex::new(SpeakerClusterer::new()),
            fbank: FbankExtractor::new(),
        }
    }

    pub fn reset_speakers(&self) {
        if let Ok(mut c) = self.clusterer.lock() {
            c.reset();
        }
    }

    fn ensure_loaded(&self) -> Result<(), String> {
        let mut guard = self
            .session
            .lock()
            .map_err(|_| "Diarizer session lock poisoned".to_string())?;
        if guard.is_some() {
            return Ok(());
        }
        let path = speaker_model_path()?;
        if !path.is_file() {
            return Err(format!(
                "No se encontró el modelo de voces {} en {}",
                SPEAKER_MODEL_FILENAME,
                path.display()
            ));
        }

        let session = Session::builder()
            .map_err(|e| format!("Error creando sesión ONNX: {e}"))?
            .with_intra_threads(2)
            .map_err(|e| format!("Error configurando hilos ONNX: {e}"))?
            .commit_from_file(&path)
            .map_err(|e| format!("Error cargando modelo ONNX de hablantes: {e}"))?;

        *guard = Some(session);
        Ok(())
    }

    pub fn identify_pcm(&self, pcm_le_bytes: &[u8], threshold: f32) -> Result<Option<u32>, String> {
        let samples = pcm16_le_to_f32(pcm_le_bytes);
        let voiced = trim_silence(&samples, 0.008);

        let has_existing_speaker = self
            .clusterer
            .lock()
            .ok()
            .and_then(|c| c.last_speaker())
            .is_some();

        if voiced.len() < MIN_ENROLL_SAMPLES {
            if has_existing_speaker {
                return Ok(self.clusterer.lock().ok().and_then(|c| c.last_speaker()));
            }
            if voiced.len() < MIN_FIRST_SPEAKER_SAMPLES {
                return Ok(Some(1));
            }
        }

        let Some((num_frames, fbank_data)) = self.fbank.compute(voiced) else {
            return Ok(self
                .clusterer
                .lock()
                .ok()
                .and_then(|c| c.last_speaker())
                .or(Some(1)));
        };

        self.ensure_loaded()?;

        let input_tensor = Tensor::from_array(([1usize, num_frames, NUM_MEL_BINS], fbank_data))
            .map_err(|e| format!("Error creando tensor FBank: {e}"))?;

        let embedding: Vec<f32> = {
            let mut guard = self
                .session
                .lock()
                .map_err(|_| "Diarizer session lock poisoned".to_string())?;
            let session = guard
                .as_mut()
                .ok_or_else(|| "Sesión ONNX no inicializada".to_string())?;

            let outputs = session
                .run(ort::inputs![input_tensor])
                .map_err(|e| format!("Error ejecutando inferencia ONNX: {e}"))?;

            let (_, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("Error leyendo embedding ONNX: {e}"))?;
            data.to_vec()
        };

        let mut clusterer = self
            .clusterer
            .lock()
            .map_err(|_| "Clusterer lock poisoned".to_string())?;
        let speaker_id = clusterer.assign_embedding(&embedding, threshold);
        Ok(Some(speaker_id))
    }
}

fn pcm16_le_to_f32(pcm: &[u8]) -> Vec<f32> {
    let mut out = Vec::with_capacity(pcm.len() / 2);
    for chunk in pcm.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
        out.push(s);
    }
    out
}

fn trim_silence(samples: &[f32], rms_threshold: f32) -> &[f32] {
    const WIN: usize = 320; // 20 ms
    if samples.len() <= WIN * 2 {
        return samples;
    }
    let mut start = 0usize;
    while start + WIN < samples.len() {
        if slice_rms(&samples[start..start + WIN]) >= rms_threshold {
            break;
        }
        start += WIN;
    }
    let mut end = samples.len();
    while end > start + WIN {
        if slice_rms(&samples[end - WIN..end]) >= rms_threshold {
            break;
        }
        end -= WIN;
    }
    if end <= start {
        samples
    } else {
        &samples[start..end]
    }
}

fn slice_rms(slice: &[f32]) -> f32 {
    if slice.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = slice.iter().map(|&x| x * x).sum();
    (sum_sq / slice.len() as f32).sqrt()
}

fn hz_to_mel(hz: f32) -> f32 {
    1127.0 * (1.0 + hz / 700.0).ln()
}

fn mel_to_hz(mel: f32) -> f32 {
    700.0 * ((mel / 1127.0).exp() - 1.0)
}

fn build_mel_filterbank(
    num_bins: usize,
    fft_size: usize,
    sample_rate: f32,
    low_freq: f32,
    high_freq: f32,
) -> Vec<Vec<(usize, f32)>> {
    let mel_low = hz_to_mel(low_freq);
    let mel_high = hz_to_mel(high_freq);
    let mel_step = (mel_high - mel_low) / (num_bins + 1) as f32;
    let fft_bin_width = sample_rate / fft_size as f32;
    let num_fft_bins = fft_size / 2 + 1;

    let mut filters = Vec::with_capacity(num_bins);
    for m in 0..num_bins {
        let left_mel = mel_low + m as f32 * mel_step;
        let center_mel = mel_low + (m + 1) as f32 * mel_step;
        let right_mel = mel_low + (m + 2) as f32 * mel_step;

        let left_hz = mel_to_hz(left_mel);
        let center_hz = mel_to_hz(center_mel);
        let right_hz = mel_to_hz(right_mel);

        let mut weights = Vec::new();
        for k in 0..num_fft_bins {
            let freq = k as f32 * fft_bin_width;
            if freq > left_hz && freq < right_hz {
                let w = if freq <= center_hz {
                    (freq - left_hz) / (center_hz - left_hz).max(1e-6)
                } else {
                    (right_hz - freq) / (right_hz - center_hz).max(1e-6)
                };
                if w > 0.0 {
                    weights.push((k, w));
                }
            }
        }
        filters.push(weights);
    }
    filters
}

fn l2_normalize(v: &[f32]) -> Vec<f32> {
    let norm = v.iter().map(|&x| x * x).sum::<f32>().sqrt();
    if norm <= 1e-12 {
        return Vec::new();
    }
    v.iter().map(|&x| x / norm).collect()
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(&x, &y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_distinct_and_returning_speakers() {
        let mut tracker = SpeakerClusterer::new();
        let spk_a = vec![1.0, 0.0, 0.0, 0.0];
        let spk_a2 = vec![0.96, 0.15, 0.0, 0.0];
        let spk_b = vec![0.0, 1.0, 0.0, 0.0];
        let spk_c = vec![0.0, 0.0, 1.0, 0.0];

        assert_eq!(tracker.assign_embedding(&spk_a, 0.6), 1);
        assert_eq!(tracker.assign_embedding(&spk_b, 0.6), 2);
        assert_eq!(tracker.assign_embedding(&spk_a2, 0.6), 1);
        assert_eq!(tracker.assign_embedding(&spk_c, 0.6), 3);

        tracker.reset();
        assert_eq!(tracker.last_speaker(), None);
        assert_eq!(tracker.assign_embedding(&spk_b, 0.6), 1);
    }

    #[test]
    fn fbank_extractor_outputs_expected_dimensions() {
        let extractor = FbankExtractor::new();
        // 1 second of 440 Hz sine wave at 16 kHz
        let samples: Vec<f32> = (0..16_000)
            .map(|i| (2.0 * PI * 440.0 * i as f32 / SAMPLE_RATE).sin() * 0.5)
            .collect();
        let (frames, data) = extractor.compute(&samples).expect("fbank computed");
        assert_eq!(frames, 98);
        assert_eq!(data.len(), frames * NUM_MEL_BINS);
        assert!(data.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn onnx_model_smoke_test_if_installed() {
        if !get_diarizer_status().installed {
            return;
        }
        let diarizer = LocalSpeakerDiarizer::new();
        // Generate 1 second of 16kHz PCM16 LE tone
        let mut pcm = Vec::with_capacity(16_000 * 2);
        for i in 0..16_000 {
            let s = ((2.0 * PI * 220.0 * i as f32 / SAMPLE_RATE).sin() * 16_000.0) as i16;
            pcm.extend_from_slice(&s.to_le_bytes());
        }
        let spk = diarizer
            .identify_pcm(&pcm, 0.58)
            .expect("ONNX inference succeeded");
        assert_eq!(spk, Some(1));
    }
}
