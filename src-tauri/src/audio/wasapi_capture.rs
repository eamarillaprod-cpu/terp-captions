use crate::audio::resampler::{
    samples_to_le_bytes, AudioRingBuffer, InputAudioFormat, PcmResampler, SampleFormatKind,
};
use crate::audio::{AudioChunk, AudioDeviceInfo};
use crate::config::AudioSourceKind;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use wasapi::{
    get_default_device_for_role, initialize_mta, DeviceCollection, Direction, Role, SampleType,
    StreamMode,
};

pub fn list_audio_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    let _ = initialize_mta();
    let mut devices = Vec::new();

    if let Ok(list) = collect_direction(Direction::Render, AudioSourceKind::System) {
        devices.extend(list);
    }
    if let Ok(list) = collect_direction(Direction::Capture, AudioSourceKind::Microphone) {
        devices.extend(list);
    }

    Ok(devices)
}

fn collect_direction(
    direction: Direction,
    kind: AudioSourceKind,
) -> Result<Vec<AudioDeviceInfo>, String> {
    let default_id = get_default_device_for_role(&direction, &Role::Console)
        .ok()
        .and_then(|d| d.get_id().ok());

    let collection = DeviceCollection::new(&direction)
        .map_err(|e| format!("Device collection error: {e:?}"))?;

    let count = collection
        .get_nbr_devices()
        .map_err(|e| format!("Device count error: {e:?}"))?;

    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(dev) = collection.get_device_at_index(idx) {
            let id = dev.get_id().unwrap_or_default();
            let name = dev
                .get_friendlyname()
                .unwrap_or_else(|_| format!("Device {idx}"));
            let is_default = default_id.as_ref().is_some_and(|def| def == &id);
            out.push(AudioDeviceInfo {
                id,
                name,
                kind,
                is_default,
            });
        }
    }
    Ok(out)
}

pub struct CaptureHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

pub fn start_wasapi_capture(
    source_kind: AudioSourceKind,
    device_id: Option<String>,
    chunk_tx: mpsc::Sender<AudioChunk>,
    ring_buffer: Arc<Mutex<AudioRingBuffer>>,
    on_error: Arc<dyn Fn(String) + Send + Sync>,
) -> CaptureHandle {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop_flag);

    let join_handle = std::thread::Builder::new()
        .name("wasapi-capture".into())
        .spawn(move || {
            if let Err(err) = run_capture_loop(
                source_kind,
                device_id.as_deref(),
                thread_stop,
                chunk_tx,
                ring_buffer,
            ) {
                on_error(err);
            }
        })
        .ok();

    CaptureHandle {
        stop_flag,
        join_handle,
    }
}

fn find_device(direction: Direction, device_id: Option<&str>) -> Result<wasapi::Device, String> {
    if let Some(target_id) = device_id.filter(|s| !s.trim().is_empty()) {
        if let Ok(collection) = DeviceCollection::new(&direction) {
            if let Ok(count) = collection.get_nbr_devices() {
                for idx in 0..count {
                    if let Ok(dev) = collection.get_device_at_index(idx) {
                        if dev.get_id().ok().as_deref() == Some(target_id) {
                            return Ok(dev);
                        }
                    }
                }
            }
        }
    }

    get_default_device_for_role(&direction, &Role::Console)
        .map_err(|e| format!("No default audio device found ({direction:?}): {e:?}"))
}

fn run_capture_loop(
    source_kind: AudioSourceKind,
    device_id: Option<&str>,
    stop_flag: Arc<AtomicBool>,
    chunk_tx: mpsc::Sender<AudioChunk>,
    ring_buffer: Arc<Mutex<AudioRingBuffer>>,
) -> Result<(), String> {
    let _ = initialize_mta();

    let device_dir = match source_kind {
        AudioSourceKind::System => Direction::Render,
        AudioSourceKind::Microphone => Direction::Capture,
    };

    let device = find_device(device_dir, device_id)?;
    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| format!("Failed opening AudioClient: {e:?}"))?;

    let mix_format = audio_client
        .get_mixformat()
        .map_err(|e| format!("Failed reading mixformat: {e:?}"))?;

    let sample_type = mix_format
        .get_subformat()
        .map_err(|e| format!("Unsupported audio subformat: {e:?}"))?;

    let sample_kind = match (sample_type, mix_format.get_bitspersample()) {
        (SampleType::Float, 32) => SampleFormatKind::F32,
        (SampleType::Int, 16) => SampleFormatKind::I16,
        (SampleType::Int, 32) => SampleFormatKind::I32,
        (other, bits) => {
            return Err(format!("Unsupported WASAPI sample format: {other:?} {bits}-bit"))
        }
    };

    let input_fmt = InputAudioFormat {
        sample_rate: mix_format.get_samplespersec(),
        channels: mix_format.get_nchannels(),
        sample_kind,
    };
    let block_align = mix_format.get_blockalign() as usize;

    let (default_period, _min_period) = audio_client
        .get_device_period()
        .map_err(|e| format!("Failed querying device period: {e:?}"))?;

    // PollingShared prevents event-handle blocking during complete system silence.
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: (default_period * 4).max(400_000),
    };

    // CRITICAL: Loopback capture opens a Render device, but initializes the stream with Direction::Capture.
    audio_client
        .initialize_client(&mix_format, &Direction::Capture, &mode)
        .map_err(|e| format!("Failed initializing WASAPI capture client: {e:?}"))?;

    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| format!("Failed getting AudioCaptureClient: {e:?}"))?;

    audio_client
        .start_stream()
        .map_err(|e| format!("Failed starting WASAPI stream: {e:?}"))?;

    let mut resampler = PcmResampler::new(input_fmt);
    let mut sample_queue: VecDeque<u8> = VecDeque::with_capacity(8192);
    // Send 40 ms chunks (640 samples = 1280 bytes at 16 kHz mono i16)
    const CHUNK_SAMPLES: usize = 640;
    let mut pending_samples: Vec<i16> = Vec::with_capacity(CHUNK_SAMPLES * 2);
    let mut rms_acc = 0.0f32;
    let mut rms_count = 0usize;
    let mut last_packet_time = Instant::now();

    while !stop_flag.load(Ordering::Relaxed) {
        match capture_client.read_from_device_to_deque(&mut sample_queue) {
            Ok(_) => {
                if sample_queue.is_empty() {
                    // During system loopback silence, WASAPI may emit no packets.
                    // Keep stream timing steady with quiet 20 ms sleep.
                    if source_kind == AudioSourceKind::System
                        && last_packet_time.elapsed() >= Duration::from_millis(200)
                    {
                        last_packet_time = Instant::now();
                        let _ = chunk_tx.try_send(AudioChunk {
                            pcm_le_bytes: Vec::new(),
                            rms_level: 0.0,
                        });
                    }
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }

                last_packet_time = Instant::now();
                let usable_bytes = (sample_queue.len() / block_align) * block_align;
                if usable_bytes == 0 {
                    std::thread::sleep(Duration::from_millis(8));
                    continue;
                }

                let raw: Vec<u8> = sample_queue.drain(..usable_bytes).collect();
                let (pcm, rms) = resampler.process_bytes(&raw);
                if !pcm.is_empty() {
                    if let Ok(mut ring) = ring_buffer.lock() {
                        ring.push_samples(&pcm);
                    }
                    pending_samples.extend_from_slice(&pcm);
                    rms_acc += rms;
                    rms_count += 1;

                    while pending_samples.len() >= CHUNK_SAMPLES {
                        let slice: Vec<i16> = pending_samples.drain(..CHUNK_SAMPLES).collect();
                        let avg_rms = if rms_count > 0 {
                            (rms_acc / rms_count as f32).clamp(0.0, 1.0)
                        } else {
                            rms
                        };
                        rms_acc = 0.0;
                        rms_count = 0;
                        let _ = chunk_tx.try_send(AudioChunk {
                            pcm_le_bytes: samples_to_le_bytes(&slice),
                            rms_level: avg_rms,
                        });
                    }
                }
            }
            Err(e) => {
                let _ = audio_client.stop_stream();
                return Err(format!("WASAPI read error: {e:?}"));
            }
        }
    }

    let _ = audio_client.stop_stream();
    Ok(())
}
