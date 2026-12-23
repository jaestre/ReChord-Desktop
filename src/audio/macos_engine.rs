#![cfg(not(windows))]

use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::Receiver;
use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::{
    DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_ALAC, CODEC_TYPE_FLAC, CODEC_TYPE_MP3,
    CODEC_TYPE_OPUS, CODEC_TYPE_PCM_F32LE, CODEC_TYPE_PCM_S16BE, CODEC_TYPE_PCM_S16LE,
    CODEC_TYPE_PCM_S24BE, CODEC_TYPE_PCM_S24LE, CODEC_TYPE_PCM_S32BE, CODEC_TYPE_PCM_S32LE,
    CODEC_TYPE_VORBIS, CODEC_TYPE_WAVPACK,
};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use crate::audio::dac_detector::{classify_audio_device, format_display_label};
use crate::audio::dsd::{DsdBlockReader, DsdDecimator, DsdPlaybackConfig, is_dsd_path};
use crate::audio::peq::{ParametricEqProcessor, SharedPeqConfig, TpdfDither};
use crate::audio::telemetry::{OutputBackend, PeqDspMode, PipelineSnapshot, SharedTelemetry};
use crate::audio::wasapi_engine::StreamControlMsg;

fn codec_format_label(codec: symphonia::core::codecs::CodecType) -> Option<&'static str> {
    match codec {
        CODEC_TYPE_FLAC => Some("FLAC"),
        CODEC_TYPE_ALAC => Some("ALAC"),
        CODEC_TYPE_AAC => Some("AAC"),
        CODEC_TYPE_MP3 => Some("MP3"),
        CODEC_TYPE_VORBIS => Some("OGG"),
        CODEC_TYPE_OPUS => Some("OPUS"),
        CODEC_TYPE_WAVPACK => Some("WAVPACK"),
        _ => None,
    }
}

fn is_codec_lossless(codec: symphonia::core::codecs::CodecType) -> bool {
    matches!(
        codec,
        CODEC_TYPE_FLAC
            | CODEC_TYPE_ALAC
            | CODEC_TYPE_WAVPACK
            | CODEC_TYPE_PCM_S16LE
            | CODEC_TYPE_PCM_S16BE
            | CODEC_TYPE_PCM_S24LE
            | CODEC_TYPE_PCM_S24BE
            | CODEC_TYPE_PCM_S32LE
            | CODEC_TYPE_PCM_S32BE
            | CODEC_TYPE_PCM_F32LE
    )
}

fn select_cpal_device(host: &cpal::Host, device_id: Option<&str>) -> Option<cpal::Device> {
    if let Some(id) = device_id.filter(|s| !s.trim().is_empty()) {
        if let Ok(mut devs) = host.output_devices() {
            if let Some(found) = devs.find(|d| {
                d.name()
                    .map(|n| n.eq_ignore_ascii_case(id) || id.contains(&n) || n.contains(id))
                    .unwrap_or(false)
            }) {
                return Some(found);
            }
        }
    }
    host.default_output_device()
}

fn linear_resample_interleaved(
    input: &[f64],
    in_rate: u32,
    out_rate: u32,
    channels: usize,
    phase: &mut f64,
    out: &mut Vec<f64>,
) {
    out.clear();
    if in_rate == out_rate || channels == 0 || input.is_empty() {
        out.extend_from_slice(input);
        return;
    }
    let ratio = in_rate as f64 / out_rate as f64;
    let frames = input.len() / channels;
    if frames < 2 {
        out.extend_from_slice(input);
        return;
    }
    while *phase + 1.0 < frames as f64 {
        let idx = *phase as usize;
        let frac = *phase - idx as f64;
        for ch in 0..channels {
            let s0 = input[idx * channels + ch];
            let s1 = input[(idx + 1) * channels + ch];
            out.push(s0 + (s1 - s0) * frac);
        }
        *phase += ratio;
    }
    *phase -= frames as f64;
    if *phase < 0.0 {
        *phase = 0.0;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn play_file_macos_coreaudio_controlled(
    path: &Path,
    source_label: &str,
    device_id: Option<&str>,
    prefer_exclusive: bool,
    release_exclusive_on_pause: bool,
    lead_in_silence_ms: u32,
    shared_peq: SharedPeqConfig,
    telemetry: SharedTelemetry,
    volume_bits: Arc<AtomicU32>,
    played_ms_out: Arc<AtomicU64>,
    duration_ms_out: Arc<AtomicU64>,
    ctrl_rx: &Receiver<StreamControlMsg>,
    stop_flag: &Arc<AtomicBool>,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    play_file_macos_coreaudio_controlled_with_dsd(
        path, source_label, device_id, prefer_exclusive, release_exclusive_on_pause, lead_in_silence_ms,
        DsdPlaybackConfig::default(), shared_peq, telemetry, volume_bits, played_ms_out, duration_ms_out, ctrl_rx, stop_flag,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn play_file_macos_coreaudio_controlled_with_dsd(
    path: &Path,
    source_label: &str,
    device_id: Option<&str>,
    prefer_exclusive: bool,
    _release_exclusive_on_pause: bool,
    _lead_in_silence_ms: u32,
    dsd_cfg: DsdPlaybackConfig,
    shared_peq: SharedPeqConfig,
    telemetry: SharedTelemetry,
    volume_bits: Arc<AtomicU32>,
    played_ms_out: Arc<AtomicU64>,
    duration_ms_out: Arc<AtomicU64>,
    ctrl_rx: &Receiver<StreamControlMsg>,
    stop_flag: &Arc<AtomicBool>,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    if is_dsd_path(path) {
        return play_dsd_macos_coreaudio_controlled(
            path, source_label, device_id, prefer_exclusive, dsd_cfg, shared_peq, telemetry, volume_bits, played_ms_out, duration_ms_out, ctrl_rx, stop_flag,
        );
    }
    let file = File::open(path)?;
    let file_size_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format_reader = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())?
        .format;
    let track = format_reader
        .default_track()
        .ok_or("No supported audio track found")?;
    let (track_id, codec_params) = (track.id, track.codec_params.clone());
    let src_rate = codec_params.sample_rate.ok_or("Unknown sample rate")?;
    let channels = codec_params.channels.map(|c| c.count()).unwrap_or(2).max(1);
    let source_bits = codec_params.bits_per_sample.unwrap_or(24) as u8;
    let is_lossless = is_codec_lossless(codec_params.codec) || codec_params.bits_per_sample.is_some();
    let total_frames = codec_params.n_frames.unwrap_or(0);
    let duration_secs = if total_frames > 0 {
        total_frames as f64 / src_rate as f64
    } else {
        0.0
    };
    duration_ms_out.store((duration_secs * 1000.0) as u64, Ordering::Relaxed);
    played_ms_out.store(0, Ordering::Relaxed);

    let compressed_bitrate_kbps = if duration_secs > 1.0 && file_size_bytes > 0 {
        ((file_size_bytes as f64 * 8.0) / (duration_secs * 1000.0)) as u32
    } else {
        0
    };

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())?;
    let mut peq_proc = ParametricEqProcessor::new(src_rate, channels);
    peq_proc.sync_from_shared(&shared_peq);

    let host = cpal::default_host();
    let device = select_cpal_device(&host, device_id).ok_or("No macOS CoreAudio output device")?;
    let raw_dev_name = device.name().unwrap_or_else(|_| "MacBook Audio".into());
    let (brand, model, is_usb_dac) = classify_audio_device(&raw_dev_name, &raw_dev_name);
    let display_name = format_display_label(&brand, &model, is_usb_dac);

    let supported_cfg = device
        .default_output_config()
        .map_err(|e| format!("CoreAudio output config failed: {e}"))?;
    let out_rate = supported_cfg.sample_rate().0.max(44_100);
    let out_channels = supported_cfg.channels().max(1) as usize;

    let ring_samples: Arc<Mutex<VecDeque<f32>>> =
        Arc::new(Mutex::new(VecDeque::with_capacity(out_rate as usize * out_channels * 2)));
    let paused_flag = Arc::new(AtomicBool::new(false));
    let stream_vol = Arc::clone(&volume_bits);
    let stream_ring = Arc::clone(&ring_samples);
    let stream_paused = Arc::clone(&paused_flag);

    let stream_cfg = cpal::StreamConfig {
        channels: out_channels as u16,
        sample_rate: cpal::SampleRate(out_rate),
        buffer_size: cpal::BufferSize::Default,
    };

    let err_fn = |err| eprintln!("ReChord macOS CoreAudio stream error: {err}");
    let stream = match supported_cfg.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| {
                if stream_paused.load(Ordering::Relaxed) {
                    data.fill(0.0);
                    return;
                }
                let vol = f32::from_bits(stream_vol.load(Ordering::Relaxed)).clamp(0.0, 1.0);
                let mut q = stream_ring.lock().unwrap_or_else(|e| e.into_inner());
                for slot in data.iter_mut() {
                    *slot = q.pop_front().unwrap_or(0.0) * vol;
                }
            },
            err_fn,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [i16], _| {
                if stream_paused.load(Ordering::Relaxed) {
                    data.fill(0);
                    return;
                }
                let vol = f32::from_bits(stream_vol.load(Ordering::Relaxed)).clamp(0.0, 1.0);
                let mut q = stream_ring.lock().unwrap_or_else(|e| e.into_inner());
                for slot in data.iter_mut() {
                    let s = (q.pop_front().unwrap_or(0.0) * vol).clamp(-1.0, 1.0);
                    *slot = (s * i16::MAX as f32) as i16;
                }
            },
            err_fn,
            None,
        )?,
        _ => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| {
                if stream_paused.load(Ordering::Relaxed) {
                    data.fill(0.0);
                    return;
                }
                let vol = f32::from_bits(stream_vol.load(Ordering::Relaxed)).clamp(0.0, 1.0);
                let mut q = stream_ring.lock().unwrap_or_else(|e| e.into_inner());
                for slot in data.iter_mut() {
                    *slot = q.pop_front().unwrap_or(0.0) * vol;
                }
            },
            err_fn,
            None,
        )?,
    };
    stream.play()?;

    let resampled = src_rate != out_rate;
    let init_vol = f32::from_bits(volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    if let Ok(mut snap) = telemetry.write() {
        let dig_vol_db = if init_vol >= 0.995 {
            0.0
        } else {
            20.0 * init_vol.max(0.0001).log10()
        };
        let peq_mode = if !peq_proc.is_any_eq_active() {
            PeqDspMode::Bypassed
        } else if peq_proc.hardware_dac_passthrough {
            PeqDspMode::HardwareDacOffload
        } else {
            PeqDspMode::Software64BitDirect
        };
        *snap = PipelineSnapshot {
            source_label: source_label.to_string(),
            container_format: codec_format_label(codec_params.codec)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("PCM")
                        .to_uppercase()
                }),
            source_bit_depth: codec_params.bits_per_sample.map(|b| b as u8),
            source_sample_rate: src_rate,
            compressed_bitrate_kbps,
            channels: channels as u8,
            is_lossless_source: is_lossless,
            decoder_name: format!("symphonia::{:?}", codec_params.codec),
            decoded_bit_depth: source_bits,
            peq_active: peq_proc.is_any_eq_active(),
            peq_dsp_mode: peq_mode,
            peq_active_bands: peq_proc.active_bands,
            peq_preamp_db: peq_proc.effective_preamp_db,
            digital_volume_db: dig_vol_db,
            resampler_active: resampled,
            resampler_name: if resampled {
                Some("CoreAudio Linear SRC".into())
            } else {
                None
            },
            output_sample_rate: out_rate,
            backend: if prefer_exclusive && is_usb_dac {
                OutputBackend::CoreAudioHog
            } else {
                OutputBackend::SharedOsMixer
            },
            device_brand: brand,
            device_name: display_name,
            is_external_usb_dac: is_usb_dac,
            exclusive_lock_held: false,
            output_container_bits: 32,
            output_valid_bits: 24,
            hardware_volume_used: false,
        };
    }

    let _dither = TpdfDither::new();
    let mut f64_buf: Vec<f64> = Vec::new();
    let mut src_buf: Vec<f64> = Vec::new();
    let mut resample_phase = 0.0_f64;
    let mut reached_eof = false;
    let mut played_frames = 0_u64;

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            return Ok(false);
        }
        while let Ok(msg) = ctrl_rx.try_recv() {
            match msg {
                StreamControlMsg::Stop => return Ok(false),
                StreamControlMsg::SetPaused(p) => paused_flag.store(p, Ordering::Relaxed),
                StreamControlMsg::SeekSecs(target_secs) => {
                    let clamped = target_secs.max(0.0);
                    let _ = format_reader.seek(
                        SeekMode::Coarse,
                        SeekTo::Time {
                            time: Time::new(clamped.trunc() as u64, clamped.fract()),
                            track_id: Some(track_id),
                        },
                    );
                    decoder.reset();
                    if let Ok(mut q) = ring_samples.lock() {
                        q.clear();
                    }
                    played_frames = (clamped * src_rate as f64) as u64;
                    played_ms_out.store((clamped * 1000.0) as u64, Ordering::Relaxed);
                    reached_eof = false;
                }
            }
        }

        if paused_flag.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(25));
            continue;
        }

        let buffered = ring_samples
            .lock()
            .map(|q| q.len())
            .unwrap_or(0);
        if buffered > out_rate as usize * out_channels / 2 {
            thread::sleep(Duration::from_millis(12));
            continue;
        }

        if reached_eof {
            if buffered == 0 {
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        match format_reader.next_packet() {
            Ok(packet) => {
                if packet.track_id() != track_id {
                    continue;
                }
                let Ok(decoded) = decoder.decode(&packet) else {
                    continue;
                };
                f64_buf.clear();
                let frames_in_pkt = match decoded {
                    AudioBufferRef::F32(buf) => {
                        let n = buf.frames();
                        for f in 0..n {
                            for ch in 0..channels {
                                f64_buf.push(buf.chan(ch % buf.spec().channels.count())[f] as f64);
                            }
                        }
                        n
                    }
                    AudioBufferRef::S16(buf) => {
                        let n = buf.frames();
                        for f in 0..n {
                            for ch in 0..channels {
                                f64_buf.push(buf.chan(ch % buf.spec().channels.count())[f] as f64 / 32768.0);
                            }
                        }
                        n
                    }
                    AudioBufferRef::S24(buf) => {
                        let n = buf.frames();
                        for f in 0..n {
                            for ch in 0..channels {
                                f64_buf.push(buf.chan(ch % buf.spec().channels.count())[f].inner() as f64 / 8_388_608.0);
                            }
                        }
                        n
                    }
                    AudioBufferRef::S32(buf) => {
                        let n = buf.frames();
                        for f in 0..n {
                            for ch in 0..channels {
                                f64_buf.push(buf.chan(ch % buf.spec().channels.count())[f] as f64 / 2_147_483_648.0);
                            }
                        }
                        n
                    }
                    _ => 0,
                };
                if frames_in_pkt == 0 {
                    continue;
                }
                peq_proc.sync_from_shared(&shared_peq);
                peq_proc.process_interleaved(&mut f64_buf, 1.0);

                linear_resample_interleaved(
                    &f64_buf,
                    src_rate,
                    out_rate,
                    channels,
                    &mut resample_phase,
                    &mut src_buf,
                );

                if let Ok(mut q) = ring_samples.lock() {
                    let out_frames = src_buf.len() / channels.max(1);
                    for f in 0..out_frames {
                        for oc in 0..out_channels {
                            let ic = oc % channels.max(1);
                            let s = src_buf[f * channels.max(1) + ic].clamp(-1.0, 1.0) as f32;
                            q.push_back(s);
                        }
                    }
                }

                played_frames += frames_in_pkt as u64;
                played_ms_out.store((played_frames * 1000) / src_rate.max(1) as u64, Ordering::Relaxed);
            }
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                reached_eof = true;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
            }
            Err(_) => {
                reached_eof = true;
            }
        }
    }
}


#[allow(clippy::too_many_arguments)]
fn play_dsd_macos_coreaudio_controlled(
    path: &Path,
    source_label: &str,
    device_id: Option<&str>,
    prefer_exclusive: bool,
    dsd_cfg: DsdPlaybackConfig,
    shared_peq: SharedPeqConfig,
    telemetry: SharedTelemetry,
    volume_bits: Arc<AtomicU32>,
    played_ms_out: Arc<AtomicU64>,
    duration_ms_out: Arc<AtomicU64>,
    ctrl_rx: &Receiver<StreamControlMsg>,
    stop_flag: &Arc<AtomicBool>,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let mut reader = DsdBlockReader::open(path).map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { e.into() })?;
    let info = reader.info.clone();
    let channels = info.channels.max(1);
    duration_ms_out.store((info.duration_secs * 1000.0) as u64, Ordering::Relaxed);
    played_ms_out.store(0, Ordering::Relaxed);

    let host = cpal::default_host();
    let device = select_cpal_device(&host, device_id).ok_or("No macOS CoreAudio output device")?;
    let raw_dev_name = device.name().unwrap_or_else(|_| "MacBook Audio".into());
    let (brand, model, is_usb_dac) = classify_audio_device(&raw_dev_name, &raw_dev_name);
    let display_name = format_display_label(&brand, &model, is_usb_dac);

    let supported_cfg = device
        .default_output_config()
        .map_err(|e| format!("CoreAudio output config failed: {e}"))?;
    let out_rate = supported_cfg.sample_rate().0.max(44_100);
    let out_channels = supported_cfg.channels().max(1) as usize;
    let dec_rate = info.choose_pcm_target_hz(&[out_rate, 176_400, 192_000, 88_200, 96_000, 44_100, 48_000]);

    let mut decimator = DsdDecimator::new(channels, info.bit_rate_hz, dec_rate, dsd_cfg.cutoff, dsd_cfg.gain);
    let mut peq_proc = ParametricEqProcessor::new(dec_rate, channels);
    peq_proc.sync_from_shared(&shared_peq);

    let ring_samples: Arc<Mutex<VecDeque<f32>>> =
        Arc::new(Mutex::new(VecDeque::with_capacity(out_rate as usize * out_channels * 2)));
    let paused_flag = Arc::new(AtomicBool::new(false));
    let stream_vol = Arc::clone(&volume_bits);
    let stream_ring = Arc::clone(&ring_samples);
    let stream_paused = Arc::clone(&paused_flag);

    let stream_cfg = cpal::StreamConfig {
        channels: out_channels as u16,
        sample_rate: cpal::SampleRate(out_rate),
        buffer_size: cpal::BufferSize::Default,
    };
    let err_fn = |err| eprintln!("ReChord macOS DSD CoreAudio stream error: {err}");
    let stream = match supported_cfg.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| {
                if stream_paused.load(Ordering::Relaxed) {
                    data.fill(0.0);
                    return;
                }
                let vol = f32::from_bits(stream_vol.load(Ordering::Relaxed)).clamp(0.0, 1.0);
                if let Ok(mut q) = stream_ring.lock() {
                    for slot in data.iter_mut() {
                        *slot = q.pop_front().unwrap_or(0.0) * vol;
                    }
                } else {
                    data.fill(0.0);
                }
            },
            err_fn,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [i16], _| {
                if stream_paused.load(Ordering::Relaxed) {
                    data.fill(0);
                    return;
                }
                let vol = f32::from_bits(stream_vol.load(Ordering::Relaxed)).clamp(0.0, 1.0);
                if let Ok(mut q) = stream_ring.lock() {
                    for slot in data.iter_mut() {
                        let s = (q.pop_front().unwrap_or(0.0) * vol).clamp(-1.0, 1.0);
                        *slot = (s * 32767.0) as i16;
                    }
                } else {
                    data.fill(0);
                }
            },
            err_fn,
            None,
        )?,
        _ => return Err("Unsupported CoreAudio output format".into()),
    };
    stream.play()?;

    if let Ok(mut snap) = telemetry.write() {
        let vol_f = f32::from_bits(volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        *snap = PipelineSnapshot {
            source_label: source_label.to_string(),
            container_format: info.rate.label().to_string(),
            source_bit_depth: Some(1),
            source_sample_rate: info.bit_rate_hz,
            compressed_bitrate_kbps: ((info.bit_rate_hz as u64 * channels as u64) / 1000) as u32,
            channels: channels as u8,
            is_lossless_source: true,
            decoder_name: format!("rechord::dsd ({} → {:.1} kHz 64-bit FIR)", info.rate.label(), dec_rate as f32 / 1000.0),
            decoded_bit_depth: 32,
            peq_active: peq_proc.is_any_eq_active(),
            peq_dsp_mode: if !peq_proc.is_any_eq_active() { PeqDspMode::Bypassed } else { PeqDspMode::Software64BitDirect },
            peq_active_bands: peq_proc.active_bands,
            peq_preamp_db: peq_proc.effective_preamp_db,
            digital_volume_db: if vol_f >= 0.995 { 0.0 } else { 20.0 * vol_f.max(0.0001).log10() },
            resampler_active: true,
            resampler_name: Some(format!("64-bit Polyphase DSD→PCM ({} LPF)", dsd_cfg.cutoff.label())),
            output_sample_rate: out_rate,
            backend: if prefer_exclusive && is_usb_dac { OutputBackend::CoreAudioHog } else { OutputBackend::SharedOsMixer },
            device_brand: brand,
            device_name: display_name,
            is_external_usb_dac: is_usb_dac,
            exclusive_lock_held: false,
            output_container_bits: 32,
            output_valid_bits: 24,
            hardware_volume_used: false,
        };
    }

    let mut planar_msb: Vec<Vec<u8>> = Vec::new();
    let mut f64_buf: Vec<f64> = Vec::new();
    let mut src_buf: Vec<f64> = Vec::new();
    let mut resample_phase = 0.0_f64;
    let mut reached_eof = false;
    let mut played_frames = 0_u64;
    let align_step = decimator.step_bytes_per_out_frame().max(2);

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            return Ok(false);
        }
        while let Ok(msg) = ctrl_rx.try_recv() {
            match msg {
                StreamControlMsg::Stop => return Ok(false),
                StreamControlMsg::SetPaused(p) => paused_flag.store(p, Ordering::Relaxed),
                StreamControlMsg::SeekSecs(target_secs) => {
                    if let Ok(actual_ms) = reader.seek_secs(target_secs) {
                        decimator.reset();
                        peq_proc.reset_states();
                        if let Ok(mut q) = ring_samples.lock() { q.clear(); }
                        played_frames = (actual_ms * dec_rate as u64) / 1000;
                        played_ms_out.store(actual_ms, Ordering::Relaxed);
                        reached_eof = false;
                    }
                }
            }
        }
        if paused_flag.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        let buffered = ring_samples.lock().map(|q| q.len()).unwrap_or(0);
        if buffered > (out_rate as usize * out_channels) / 3 {
            thread::sleep(Duration::from_millis(8));
            continue;
        }
        if reached_eof {
            if buffered == 0 {
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(15));
            continue;
        }
        match reader.read_next_planar_msb(&mut planar_msb, align_step) {
            Ok(0) => reached_eof = true,
            Ok(n_ch_bytes) => {
                decimator.decimate_planar_msb(&planar_msb, n_ch_bytes, &mut f64_buf);
                if dsd_cfg.headroom_3db {
                    for s in &mut f64_buf { *s *= 0.7079457844; }
                }
                let frames_in = f64_buf.len() / channels;
                peq_proc.sync_from_shared(&shared_peq);
                peq_proc.process_interleaved(&mut f64_buf, 1.0);
                linear_resample_interleaved(&f64_buf, dec_rate, out_rate, channels, &mut resample_phase, &mut src_buf);
                if let Ok(mut q) = ring_samples.lock() {
                    let out_frames = src_buf.len() / channels;
                    for f in 0..out_frames {
                        for oc in 0..out_channels {
                            let s = src_buf[f * channels + (oc % channels)].clamp(-1.0, 1.0) as f32;
                            q.push_back(s);
                        }
                    }
                }
                played_frames += frames_in as u64;
                played_ms_out.store((played_frames * 1000) / dec_rate.max(1) as u64, Ordering::Relaxed);
            }
            Err(e) => return Err(e.into()),
        }
    }
}
