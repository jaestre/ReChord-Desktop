#![cfg(windows)]
use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use crossbeam_channel::Receiver;
use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_ALAC, CODEC_TYPE_FLAC, CODEC_TYPE_MP3, CODEC_TYPE_OPUS, CODEC_TYPE_PCM_F32LE, CODEC_TYPE_PCM_S16BE, CODEC_TYPE_PCM_S16LE, CODEC_TYPE_PCM_S24BE, CODEC_TYPE_PCM_S24LE, CODEC_TYPE_PCM_S32BE, CODEC_TYPE_PCM_S32LE, CODEC_TYPE_VORBIS, CODEC_TYPE_WAVPACK};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use wasapi::{initialize_mta, AudioClient, AudioRenderClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
use crate::audio::dac_detector::{classify_audio_device, format_display_label};
use crate::audio::peq::{ParametricEqProcessor, SharedPeqConfig, TpdfDither};
use crate::audio::telemetry::{OutputBackend, PeqDspMode, PipelineSnapshot, SharedTelemetry};

#[derive(Debug, Clone)]
pub enum StreamControlMsg { SetPaused(bool), SeekSecs(f64), Stop }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetSamplePacking { Int16Le, Int24PackedLe, Int24In32MsbLe, Int32Le, Float32Le }
struct NegotiatedFormat { wave_format: WaveFormat, packing: TargetSamplePacking, store_bits: u8, valid_bits: u8, is_exclusive: bool }
struct ActiveWasapiSink { render_client: AudioRenderClient, audio_client: AudioClient, negotiated: NegotiatedFormat, backend_kind: OutputBackend, bytes_per_frame: usize, device_brand: String, device_name: String, is_external_usb_dac: bool, started: bool }
impl Drop for ActiveWasapiSink { fn drop(&mut self) { let _ = self.audio_client.stop_stream(); } }

fn negotiate_format(audio_client: &AudioClient, sample_rate: u32, channels: usize, source_bits: u8, allow_exclusive: bool, prefer_32bit_for_peq: bool) -> Option<NegotiatedFormat> {
    if allow_exclusive {
        let candidates: Vec<(usize, usize, TargetSamplePacking)> = if prefer_32bit_for_peq {
            vec![(32, 32, TargetSamplePacking::Int32Le), (32, 24, TargetSamplePacking::Int24In32MsbLe), (24, 24, TargetSamplePacking::Int24PackedLe), (16, 16, TargetSamplePacking::Int16Le)]
        } else if source_bits <= 16 {
            vec![(16, 16, TargetSamplePacking::Int16Le), (32, 24, TargetSamplePacking::Int24In32MsbLe), (32, 32, TargetSamplePacking::Int32Le), (24, 24, TargetSamplePacking::Int24PackedLe)]
        } else if source_bits <= 24 {
            vec![(32, 24, TargetSamplePacking::Int24In32MsbLe), (24, 24, TargetSamplePacking::Int24PackedLe), (32, 32, TargetSamplePacking::Int32Le), (16, 16, TargetSamplePacking::Int16Le)]
        } else {
            vec![(32, 32, TargetSamplePacking::Int32Le), (32, 24, TargetSamplePacking::Int24In32MsbLe), (24, 24, TargetSamplePacking::Int24PackedLe)]
        };
        for (store_bits, valid_bits, packing) in candidates {
            let desired = WaveFormat::new(store_bits, valid_bits, SampleType::Int, sample_rate as usize, channels, None);
            if let Ok(accepted) = audio_client.is_supported_exclusive_with_quirks(&desired) {
                return Some(NegotiatedFormat { wave_format: accepted, packing, store_bits: store_bits as u8, valid_bits: valid_bits as u8, is_exclusive: true });
            }
        }
    }
    Some(NegotiatedFormat { wave_format: WaveFormat::new(32, 32, SampleType::Float, sample_rate as usize, channels, None), packing: TargetSamplePacking::Float32Le, store_bits: 32, valid_bits: 24, is_exclusive: false })
}
fn acquire_wasapi_sink(device_id: Option<&str>, sample_rate: u32, channels: usize, source_bits: u8, prefer_exclusive: bool, prefer_32bit_for_peq: bool) -> Result<ActiveWasapiSink, Box<dyn std::error::Error + Send + Sync>> {
    let enumerator = DeviceEnumerator::new()?;
    let device: Device = match device_id { Some(id) if !id.is_empty() => enumerator.get_device(id).or_else(|_| enumerator.get_default_device(Direction::Render))?, _ => enumerator.get_default_device(Direction::Render)? };
    let friendly = device.get_friendlyname().unwrap_or_else(|_| "Audio Device".into());
    let adapter = device.get_interface_friendlyname().unwrap_or_else(|_| friendly.clone());
    let (brand, model, is_external_usb_dac) = classify_audio_device(&adapter, &friendly);
    let display_name = format_display_label(&brand, &model, is_external_usb_dac);
    let mut audio_client = device.get_iaudioclient()?;
    let negotiated = negotiate_format(&audio_client, sample_rate, channels, source_bits, prefer_exclusive, prefer_32bit_for_peq).ok_or("Unable to negotiate any WASAPI playback format")?;
    let (default_period, min_period) = audio_client.get_device_period()?;
    let period = default_period.max(min_period);
    let (stream_mode, backend_kind) = if negotiated.is_exclusive { (StreamMode::PollingExclusive { buffer_duration_hns: period * 4, period_hns: period }, OutputBackend::WasapiExclusivePolled) } else { (StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: period * 4 }, OutputBackend::SharedOsMixer) };
    audio_client.initialize_client(&negotiated.wave_format, Direction::Render, stream_mode, None)?;
    let render_client = audio_client.get_audiorenderclient()?;
    let bytes_per_frame = negotiated.wave_format.get_blockalign() as usize;
    Ok(ActiveWasapiSink { render_client, audio_client, negotiated, backend_kind, bytes_per_frame, device_brand: brand, device_name: display_name, is_external_usb_dac, started: false })
}
fn codec_format_label(codec: symphonia::core::codecs::CodecType) -> Option<&'static str> {
    match codec { CODEC_TYPE_FLAC => Some("FLAC"), CODEC_TYPE_ALAC => Some("ALAC"), CODEC_TYPE_AAC => Some("AAC"), CODEC_TYPE_MP3 => Some("MP3"), CODEC_TYPE_VORBIS => Some("OGG"), CODEC_TYPE_OPUS => Some("OPUS"), CODEC_TYPE_WAVPACK => Some("WAVPACK"), _ => None }
}
fn is_codec_lossless(codec: symphonia::core::codecs::CodecType) -> bool {
    matches!(codec, CODEC_TYPE_FLAC | CODEC_TYPE_ALAC | CODEC_TYPE_WAVPACK | CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S16BE | CODEC_TYPE_PCM_S24LE | CODEC_TYPE_PCM_S24BE | CODEC_TYPE_PCM_S32LE | CODEC_TYPE_PCM_S32BE | CODEC_TYPE_PCM_F32LE)
}
#[allow(clippy::too_many_arguments)]
pub fn play_file_wasapi_controlled(
    path: &Path, source_label: &str, device_id: Option<&str>, prefer_exclusive: bool, release_exclusive_on_pause: bool,
    lead_in_silence_ms: u32, shared_peq: SharedPeqConfig, telemetry: SharedTelemetry, volume_bits: Arc<AtomicU32>,
    played_ms_out: Arc<AtomicU64>, duration_ms_out: Arc<AtomicU64>, ctrl_rx: &Receiver<StreamControlMsg>, stop_flag: &Arc<AtomicBool>,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let _ = initialize_mta();
    let file = File::open(path)?; let file_size_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new(); if let Some(ext) = path.extension().and_then(|e| e.to_str()) { hint.with_extension(ext); }
    let mut format_reader = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())?.format;
    let track = format_reader.default_track().ok_or("No supported audio track found")?;
    let (track_id, codec_params) = (track.id, track.codec_params.clone());
    let sample_rate = codec_params.sample_rate.ok_or("Unknown sample rate")?;
    let channels = codec_params.channels.map(|c| c.count()).unwrap_or(2);
    let source_bits = codec_params.bits_per_sample.unwrap_or(24) as u8;
    let is_lossless = is_codec_lossless(codec_params.codec) || codec_params.bits_per_sample.is_some();
    let total_frames = codec_params.n_frames.unwrap_or(0);
    let duration_secs = if total_frames > 0 { total_frames as f64 / sample_rate as f64 } else { 0.0 };
    duration_ms_out.store((duration_secs * 1000.0) as u64, Ordering::Relaxed); played_ms_out.store(0, Ordering::Relaxed);
    let compressed_bitrate_kbps = if duration_secs > 1.0 && file_size_bytes > 0 { ((file_size_bytes as f64 * 8.0) / (duration_secs * 1000.0)) as u32 } else { 0 };
    let mut decoder = symphonia::default::get_codecs().make(&codec_params, &DecoderOptions::default())?;
    let mut peq_proc = ParametricEqProcessor::new(sample_rate, channels); peq_proc.sync_from_shared(&shared_peq);
    let mut active_sink: Option<ActiveWasapiSink> = Some(acquire_wasapi_sink(device_id, sample_rate, channels, source_bits, prefer_exclusive, peq_proc.is_software_dsp_active())?);
    let update_telemetry = |sink_opt: &Option<ActiveWasapiSink>, peq: &ParametricEqProcessor, vol_f: f32| {
        if let Ok(mut snap) = telemetry.write() {
            let dig_vol_db = if vol_f >= 0.995 { 0.0 } else { 20.0 * vol_f.max(0.0001).log10() };
            let peq_mode = if !peq.is_any_eq_active() { PeqDspMode::Bypassed } else if peq.hardware_dac_passthrough { PeqDspMode::HardwareDacOffload } else { PeqDspMode::Software64BitDirect };
            if let Some(sink) = sink_opt {
                *snap = PipelineSnapshot {
                    source_label: source_label.to_string(), container_format: codec_format_label(codec_params.codec).map(|s| s.to_string()).unwrap_or_else(|| path.extension().and_then(|e| e.to_str()).unwrap_or("PCM").to_uppercase()),
                    source_bit_depth: codec_params.bits_per_sample.map(|b| b as u8), source_sample_rate: sample_rate, compressed_bitrate_kbps, channels: channels as u8, is_lossless_source: is_lossless,
                    decoder_name: format!("symphonia::{:?}", codec_params.codec), decoded_bit_depth: source_bits, peq_active: peq.is_any_eq_active(), peq_dsp_mode: peq_mode,
                    peq_active_bands: peq.active_bands, peq_preamp_db: peq.effective_preamp_db, digital_volume_db: dig_vol_db, resampler_active: !sink.negotiated.is_exclusive,
                    resampler_name: if sink.negotiated.is_exclusive { None } else { Some("Windows WASAPI Shared Mixer".into()) }, output_sample_rate: sample_rate,
                    backend: sink.backend_kind.clone(), device_brand: sink.device_brand.clone(), device_name: sink.device_name.clone(), is_external_usb_dac: sink.is_external_usb_dac,
                    exclusive_lock_held: sink.negotiated.is_exclusive, output_container_bits: sink.negotiated.store_bits, output_valid_bits: sink.negotiated.valid_bits, hardware_volume_used: false,
                };
            } else {
                snap.exclusive_lock_held = false; snap.backend = OutputBackend::SharedOsMixer; snap.is_lossless_source = true;
                snap.source_bit_depth = None; snap.source_sample_rate = 0; snap.output_sample_rate = 0; snap.decoded_bit_depth = 0; snap.output_valid_bits = 0; snap.compressed_bitrate_kbps = 0;
            }
        }
    };
    let init_vol = f32::from_bits(volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    update_telemetry(&active_sink, &peq_proc, init_vol);
    let init_bpf = active_sink.as_ref().map(|s| s.bytes_per_frame).unwrap_or(8);
    let mut byte_fifo: VecDeque<u8> = VecDeque::with_capacity(init_bpf * 16_384);
    let mut leadin_frames: u64 = 0;
    if let Some(ref sink) = active_sink { if sink.negotiated.is_exclusive && sink.is_external_usb_dac && lead_in_silence_ms > 0 { let sf = ((sample_rate as u64 * lead_in_silence_ms as u64) / 1000) as usize; leadin_frames = sf as u64; byte_fifo.resize(sf * sink.bytes_per_frame, 0u8); } }
    let (mut dither, mut f64_scratch, mut paused, mut reached_eof, mut played_frames) = (TpdfDither::new(), Vec::new(), false, false, 0u64);
    loop {
        if stop_flag.load(Ordering::Relaxed) { drop(active_sink.take()); update_telemetry(&None, &peq_proc, init_vol); return Ok(false); }
        let mut batch = Vec::new(); while let Ok(msg) = ctrl_rx.try_recv() { batch.push(msg); }
        let mut effective = Vec::with_capacity(batch.len());
        for msg in batch { match msg { StreamControlMsg::SetPaused(p) => { if matches!(effective.last(), Some(StreamControlMsg::SetPaused(_))) { effective.pop(); } effective.push(StreamControlMsg::SetPaused(p)); } other => effective.push(other) } }
        for msg in effective {
            match msg {
                StreamControlMsg::Stop => { drop(active_sink.take()); update_telemetry(&None, &peq_proc, init_vol); return Ok(false); }
                StreamControlMsg::SetPaused(p) => if p != paused {
                    paused = p;
                    if paused { if release_exclusive_on_pause { drop(active_sink.take()); update_telemetry(&None, &peq_proc, init_vol); } else if let Some(ref sink) = active_sink { if sink.started { let _ = sink.audio_client.stop_stream(); } } }
                    else if active_sink.is_none() { match acquire_wasapi_sink(device_id, sample_rate, channels, source_bits, prefer_exclusive, peq_proc.is_software_dsp_active()) { Ok(ns) => { active_sink = Some(ns); update_telemetry(&active_sink, &peq_proc, f32::from_bits(volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)); } Err(e) => { eprintln!("ReChord: DAC re-acquire failed: {e}"); paused = true; } } }
                    else if let Some(ref sink) = active_sink { if sink.started { let _ = sink.audio_client.start_stream(); } }
                },
                StreamControlMsg::SeekSecs(target_secs) => {
                    let clamped = target_secs.max(0.0); let mk = || SeekTo::Time { time: Time::new(clamped.trunc() as u64, clamped.fract()), track_id: Some(track_id) };
                    if format_reader.seek(SeekMode::Accurate, mk()).is_ok() || format_reader.seek(SeekMode::Coarse, mk()).is_ok() { decoder.reset(); peq_proc.reset_states(); byte_fifo.clear(); reached_eof = false; played_frames = (clamped * sample_rate as f64) as u64 + leadin_frames; played_ms_out.store((clamped * 1000.0) as u64, Ordering::Relaxed); }
                }
            }
        }
        if paused { thread::sleep(Duration::from_millis(16)); continue; }
        let Some(ref mut sink) = active_sink else { thread::sleep(Duration::from_millis(16)); continue; };
        let vol_f = f32::from_bits(volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0); let unity_volume = vol_f >= 0.995;
        if peq_proc.sync_from_shared(&shared_peq) {
            if let Ok(mut snap) = telemetry.try_write() {
                snap.peq_active = peq_proc.is_any_eq_active();
                snap.peq_dsp_mode = if !peq_proc.is_any_eq_active() { PeqDspMode::Bypassed } else if peq_proc.hardware_dac_passthrough { PeqDspMode::HardwareDacOffload } else { PeqDspMode::Software64BitDirect };
                snap.peq_active_bands = peq_proc.active_bands; snap.peq_preamp_db = peq_proc.effective_preamp_db; snap.digital_volume_db = if unity_volume { 0.0 } else { 20.0 * vol_f.max(0.0001).log10() };
            }
        }
        let (bpf, packing) = (sink.bytes_per_frame, sink.negotiated.packing);
        while !reached_eof && byte_fifo.len() < bpf * 8_192 {
            let packet = match format_reader.next_packet() { Ok(p) => p, Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => { reached_eof = true; break; } Err(e) => return Err(Box::new(e)) };
            if packet.track_id() != track_id { continue; }
            let decoded = match decoder.decode(&packet) { Ok(buf) => buf, Err(SymphoniaError::DecodeError(_)) => continue, Err(e) => return Err(Box::new(e)) };
            if peq_proc.is_software_dsp_active() || !unity_volume || packing == TargetSamplePacking::Float32Le { audio_buf_to_interleaved_f64(&decoded, &mut f64_scratch); peq_proc.process_interleaved(&mut f64_scratch, vol_f as f64); pack_f64_dithered(&f64_scratch, packing, &mut dither, &mut byte_fifo); } else { pack_bit_perfect_int(&decoded, packing, &mut byte_fifo); }
        }
        if byte_fifo.is_empty() && reached_eof { thread::sleep(Duration::from_millis(80)); drop(active_sink.take()); update_telemetry(&None, &peq_proc, vol_f); return Ok(true); }
        let avail_frames = sink.audio_client.get_available_space_in_frames()? as usize;
        let frames_to_write = avail_frames.min(byte_fifo.len() / bpf);
        if frames_to_write > 0 {
            sink.render_client.write_to_device_from_deque(frames_to_write, &mut byte_fifo, None)?;
            played_frames = played_frames.saturating_add(frames_to_write as u64);
            let padding = sink.audio_client.get_current_padding().unwrap_or(0) as u64;
            played_ms_out.store((played_frames.saturating_sub(padding).saturating_sub(leadin_frames) * 1000) / sample_rate as u64, Ordering::Relaxed);
        }
        if !sink.started { sink.audio_client.start_stream()?; sink.started = true; } else { thread::sleep(Duration::from_millis(5)); }
    }
}
fn pack_bit_perfect_int(buf: &AudioBufferRef<'_>, packing: TargetSamplePacking, out: &mut VecDeque<u8>) {
    let (frames, channels) = (buf.frames(), buf.spec().channels.count());
    let wr = |s32: i32, out: &mut VecDeque<u8>| match packing { TargetSamplePacking::Int16Le => out.extend(((s32 >> 16) as i16).to_le_bytes()), TargetSamplePacking::Int24PackedLe => { let b = (s32 >> 8).to_le_bytes(); out.extend([b[0], b[1], b[2]]); } TargetSamplePacking::Int24In32MsbLe => out.extend((s32 & !0xFF).to_le_bytes()), TargetSamplePacking::Int32Le => out.extend(s32.to_le_bytes()), TargetSamplePacking::Float32Le => out.extend(((s32 as f32) / 2_147_483_648.0).to_le_bytes()) };
    match buf { AudioBufferRef::S16(b) => for f in 0..frames { for ch in 0..channels { wr((b.chan(ch)[f] as i32) << 16, out); } }, AudioBufferRef::S24(b) => for f in 0..frames { for ch in 0..channels { wr(b.chan(ch)[f].inner() << 8, out); } }, AudioBufferRef::S32(b) => for f in 0..frames { for ch in 0..channels { wr(b.chan(ch)[f], out); } }, AudioBufferRef::F32(b) => for f in 0..frames { for ch in 0..channels { wr((b.chan(ch)[f].clamp(-1.0, 1.0) * 2_147_483_647.0) as i32, out); } }, _ => {} }
}
fn audio_buf_to_interleaved_f64(buf: &AudioBufferRef<'_>, out: &mut Vec<f64>) {
    let (frames, channels) = (buf.frames(), buf.spec().channels.count()); out.clear(); out.reserve(frames * channels);
    match buf { AudioBufferRef::S16(b) => for f in 0..frames { for ch in 0..channels { out.push(b.chan(ch)[f] as f64 / 32_768.0); } }, AudioBufferRef::S24(b) => for f in 0..frames { for ch in 0..channels { out.push(b.chan(ch)[f].inner() as f64 / 8_388_608.0); } }, AudioBufferRef::S32(b) => for f in 0..frames { for ch in 0..channels { out.push(b.chan(ch)[f] as f64 / 2_147_483_648.0); } }, AudioBufferRef::F32(b) => for f in 0..frames { for ch in 0..channels { out.push(b.chan(ch)[f] as f64); } }, AudioBufferRef::F64(b) => for f in 0..frames { for ch in 0..channels { out.push(b.chan(ch)[f]); } }, _ => {} }
}
fn pack_f64_dithered(samples: &[f64], packing: TargetSamplePacking, dither: &mut TpdfDither, out: &mut VecDeque<u8>) {
    match packing { TargetSamplePacking::Int16Le => for &s in samples { out.extend(dither.quantize_i16(s).to_le_bytes()); }, TargetSamplePacking::Int24PackedLe => for &s in samples { let b = dither.quantize_i24(s).to_le_bytes(); out.extend([b[0], b[1], b[2]]); }, TargetSamplePacking::Int24In32MsbLe => for &s in samples { out.extend((dither.quantize_i24(s) << 8).to_le_bytes()); }, TargetSamplePacking::Int32Le => for &s in samples { out.extend(dither.quantize_i32(s).to_le_bytes()); }, TargetSamplePacking::Float32Le => for &s in samples { out.extend((s as f32).to_le_bytes()); } }
}
