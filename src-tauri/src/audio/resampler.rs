use std::collections::VecDeque;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// 300 ms at 16 kHz mono 16-bit PCM = 4800 samples = 9600 bytes.
pub const RING_BUFFER_MAX_SAMPLES: usize = (TARGET_SAMPLE_RATE as usize * 300) / 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormatKind {
    F32,
    I16,
    I32,
}

#[derive(Debug, Clone, Copy)]
pub struct InputAudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_kind: SampleFormatKind,
}

/// Stateful linear-interpolation resampler and downmixer to mono 16 kHz i16 PCM.
pub struct PcmResampler {
    input_rate: u32,
    channels: usize,
    sample_kind: SampleFormatKind,
    phase: f64,
    prev_sample: f32,
    has_prev: bool,
}

impl PcmResampler {
    pub fn new(fmt: InputAudioFormat) -> Self {
        Self {
            input_rate: fmt.sample_rate.max(8_000),
            channels: (fmt.channels as usize).max(1),
            sample_kind: fmt.sample_kind,
            phase: 0.0,
            prev_sample: 0.0,
            has_prev: false,
        }
    }

    pub fn process_bytes(&mut self, raw: &[u8]) -> (Vec<i16>, f32) {
        let mono = decode_to_mono_f32(raw, self.channels, self.sample_kind);
        if mono.is_empty() {
            return (Vec::new(), 0.0);
        }

        let rms = compute_rms(&mono);
        if self.input_rate == TARGET_SAMPLE_RATE {
            let out: Vec<i16> = mono.iter().map(|&s| f32_to_i16(s)).collect();
            self.prev_sample = *mono.last().unwrap_or(&0.0);
            self.has_prev = true;
            return (out, rms);
        }

        let step = self.input_rate as f64 / TARGET_SAMPLE_RATE as f64;
        let mut out = Vec::with_capacity(((mono.len() as f64) / step) as usize + 2);

        // Prepend previous tail sample so interpolation stays continuous across frames.
        let mut series = Vec::with_capacity(mono.len() + 1);
        if self.has_prev {
            series.push(self.prev_sample);
        } else {
            series.push(mono[0]);
        }
        series.extend_from_slice(&mono);

        // When prepending 1 sample, index 0 in `mono` sits at position 1.0 in `series`.
        let mut pos = 1.0 + self.phase;
        let max_pos = (series.len() - 1) as f64;

        while pos <= max_pos {
            let idx = pos.floor() as usize;
            let frac = (pos - idx as f64) as f32;
            let s0 = series[idx];
            let s1 = series[(idx + 1).min(series.len() - 1)];
            let interp = s0 + (s1 - s0) * frac;
            out.push(f32_to_i16(interp));
            pos += step;
        }

        self.phase = pos - (series.len() as f64);
        self.prev_sample = *mono.last().unwrap_or(&0.0);
        self.has_prev = true;

        (out, rms)
    }
}

pub fn samples_to_le_bytes(samples: &[i16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn decode_to_mono_f32(raw: &[u8], channels: usize, kind: SampleFormatKind) -> Vec<f32> {
    let bytes_per_sample = match kind {
        SampleFormatKind::F32 | SampleFormatKind::I32 => 4,
        SampleFormatKind::I16 => 2,
    };
    let frame_size = bytes_per_sample * channels;
    if frame_size == 0 || raw.len() < frame_size {
        return Vec::new();
    }

    let frame_count = raw.len() / frame_size;
    let mut mono = Vec::with_capacity(frame_count);
    let inv_ch = 1.0 / channels as f32;

    for frame in 0..frame_count {
        let base = frame * frame_size;
        let mut sum = 0.0f32;
        for ch in 0..channels {
            let off = base + ch * bytes_per_sample;
            let val = match kind {
                SampleFormatKind::F32 => {
                    let s = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                    if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }
                }
                SampleFormatKind::I16 => {
                    let s = i16::from_le_bytes([raw[off], raw[off + 1]]);
                    s as f32 / 32768.0
                }
                SampleFormatKind::I32 => {
                    let s = i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                    s as f32 / 2_147_483_648.0
                }
            };
            sum += val;
        }
        mono.push((sum * inv_ch).clamp(-1.0, 1.0));
    }
    mono
}

fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt().clamp(0.0, 1.0)
}

#[inline]
fn f32_to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Fixed-capacity ring buffer storing the latest ~300 ms of 16 kHz mono PCM samples.
pub struct AudioRingBuffer {
    cap: usize,
    buf: VecDeque<i16>,
}

impl AudioRingBuffer {
    pub fn new(capacity_samples: usize) -> Self {
        Self {
            cap: capacity_samples.max(1),
            buf: VecDeque::with_capacity(capacity_samples.max(1)),
        }
    }

    pub fn push_samples(&mut self, samples: &[i16]) {
        for &s in samples {
            if self.buf.len() == self.cap {
                self.buf.pop_front();
            }
            self.buf.push_back(s);
        }
    }

    pub fn snapshot_le_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.buf.len() * 2);
        for &s in &self.buf {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        bytes
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsamples_48khz_stereo_f32_to_16khz_mono_i16() {
        let mut resampler = PcmResampler::new(InputAudioFormat {
            sample_rate: 48_000,
            channels: 2,
            sample_kind: SampleFormatKind::F32,
        });

        // 480 stereo frames = 10 ms at 48 kHz -> ~160 mono samples at 16 kHz.
        let mut raw = Vec::with_capacity(480 * 2 * 4);
        for _ in 0..480 {
            raw.extend_from_slice(&0.5f32.to_le_bytes());
            raw.extend_from_slice(&0.5f32.to_le_bytes());
        }

        let (pcm, rms) = resampler.process_bytes(&raw);
        assert!((159..=161).contains(&pcm.len()), "got {} samples", pcm.len());
        assert!((rms - 0.5).abs() < 0.01);
        assert!(pcm.iter().all(|&s| (s - 16384).abs() <= 2));
    }

    #[test]
    fn passes_through_16khz_mono_i16() {
        let mut resampler = PcmResampler::new(InputAudioFormat {
            sample_rate: 16_000,
            channels: 1,
            sample_kind: SampleFormatKind::I16,
        });
        let input = vec![1000i16, -2000, 3000, -4000];
        let bytes = samples_to_le_bytes(&input);
        let (out, rms) = resampler.process_bytes(&bytes);
        assert_eq!(out.len(), 4);
        assert!((out[0] - 1000).abs() <= 1);
        assert!((out[3] + 4000).abs() <= 1);
        assert!(rms > 0.05);
    }

    #[test]
    fn ring_buffer_keeps_only_latest_samples() {
        let mut ring = AudioRingBuffer::new(4);
        ring.push_samples(&[1, 2, 3, 4, 5, 6]);
        let bytes = ring.snapshot_le_bytes();
        let recovered: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(recovered, vec![3, 4, 5, 6]);
    }
}
