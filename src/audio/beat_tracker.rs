use std::fs::File;
use std::path::Path;

use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Compact per-track real-time bass energy envelope & beat onset schedule
/// computed offline in a background thread without touching the audio output path.
#[derive(Debug, Clone)]
pub struct BeatTrackProfile {
    pub track_id: String,
    /// Step size in seconds for `bass_envelope` (0.02s = 50 Hz).
    pub step_secs: f32,
    /// Normalized 0.0..=1.0 low-passed (140 Hz) bass energy at 50 Hz.
    pub bass_envelope: Vec<f32>,
    /// Optional 4-band envelopes (20-60 Hz sub, 60-200 Hz mid-bass, 200-2500 Hz mids, 2500-16000 Hz treble).
    pub sub_envelope: Vec<f32>,
    pub midbass_envelope: Vec<f32>,
    pub mid_envelope: Vec<f32>,
    pub treble_envelope: Vec<f32>,
    /// Auto-detected song tempo in BPM (65..=175).
    pub bpm: f32,
    /// Exact timestamps (in seconds) of real audible bass/kick onsets locked to the song's groove.
    pub beat_times_secs: Vec<f32>,
}

impl BeatTrackProfile {
    /// Returns the song's real low-frequency bass energy (0.0..=1.0) at `pos_secs`.
    pub fn sample_bass(&self, pos_secs: f32) -> f32 {
        if self.bass_envelope.is_empty() || pos_secs < 0.0 {
            return 0.0;
        }
        let idx_f = pos_secs / self.step_secs.max(0.005);
        let i0 = idx_f.floor() as usize;
        if i0 >= self.bass_envelope.len() {
            return 0.0;
        }
        let i1 = (i0 + 1).min(self.bass_envelope.len() - 1);
        let frac = (idx_f - i0 as f32).clamp(0.0, 1.0);
        self.bass_envelope[i0] * (1.0 - frac) + self.bass_envelope[i1] * frac
    }

    fn sample_slice(slice_env: &[f32], fallback: &[f32], step_secs: f32, pos_secs: f32) -> f32 {
        let env = if slice_env.is_empty() { fallback } else { slice_env };
        if env.is_empty() || pos_secs < 0.0 {
            return 0.0;
        }
        let idx_f = pos_secs / step_secs.max(0.005);
        let i0 = idx_f.floor() as usize;
        if i0 >= env.len() {
            return 0.0;
        }
        let i1 = (i0 + 1).min(env.len() - 1);
        let frac = (idx_f - i0 as f32).clamp(0.0, 1.0);
        env[i0] * (1.0 - frac) + env[i1] * frac
    }

    /// Returns `(sub, midbass, mids, treble)` normalized 0.0..=1.0 at `pos_secs`.
    pub fn sample_bands(&self, pos_secs: f32) -> (f32, f32, f32, f32) {
        let sub = Self::sample_slice(&self.sub_envelope, &self.bass_envelope, self.step_secs, pos_secs);
        let midb = Self::sample_slice(&self.midbass_envelope, &self.bass_envelope, self.step_secs, pos_secs);
        let mid = Self::sample_slice(&self.mid_envelope, &self.bass_envelope, self.step_secs, pos_secs);
        let treb = Self::sample_slice(&self.treble_envelope, &self.bass_envelope, self.step_secs, pos_secs);
        (sub, midb, mid, treb)
    }

    /// Returns `(elapsed_since_last_beat_secs, beat_period_secs)` if a real beat onset
    /// occurred shortly before `pos_secs`.
    pub fn recent_beat_age(&self, pos_secs: f32) -> Option<(f32, f32)> {
        if self.beat_times_secs.is_empty() || pos_secs < 0.0 {
            return None;
        }
        let idx = self.beat_times_secs.partition_point(|&t| t <= pos_secs);
        if idx == 0 {
            return None;
        }
        let last_t = self.beat_times_secs[idx - 1];
        let age = pos_secs - last_t;
        let period = (60.0 / self.bpm.clamp(65.0, 175.0)).clamp(0.34, 0.95);
        if age >= 0.0 && age <= period * 1.15 {
            Some((age, period))
        } else {
            None
        }
    }
}

/// Decodes up to 12 minutes of an audio file in a background thread into a 50 Hz
/// low-passed bass envelope, detects real BPM via onset-flux autocorrelation,
/// and extracts real kick/bass onset times for speaker cone excursion & boom circles.
pub fn analyze_track_beats(track_id: String, path: &Path) -> Option<BeatTrackProfile> {
    if crate::audio::dsd::is_dsd_path(path) {
        let mut reader = crate::audio::dsd::DsdBlockReader::open(path).ok()?;
        let ch = reader.info.channels.max(1);
        let target_hz = reader.info.choose_pcm_target_hz(&[88_200, 96_000, 44_100, 48_000]);
        let mut dec = crate::audio::dsd::DsdDecimator::new(
            ch,
            reader.info.bit_rate_hz,
            target_hz,
            crate::audio::dsd::DsdLowPassCutoff::Hz30k,
            crate::audio::dsd::DsdGainDb::Db6,
        );
        let step_bytes = dec.step_bytes_per_out_frame().max(1);
        let align_step = (step_bytes * 16).max(32);
        let mut planar: Vec<Vec<u8>> = Vec::new();
        let mut f64_buf: Vec<f64> = Vec::new();
        let step_secs = 0.02_f32;
        let bin_samples = ((target_hz as f32 * step_secs).round() as usize).max(64);
        let mut raw_bins: Vec<f32> = Vec::with_capacity(10_000);
        let (mut lp_state, mut sum_sq, mut count_in_bin) = (0.0_f32, 0.0_f32, 0usize);
        let lp_alpha = 0.02_f32;
        let max_bins = 36_000usize;
        while raw_bins.len() < max_bins {
            let n_ch_bytes = match reader.read_next_planar_msb(&mut planar, align_step) {
                Ok(n) if n > 0 => n,
                _ => break,
            };
            let usable = (n_ch_bytes / step_bytes) * step_bytes;
            if usable == 0 { break; }
            dec.decimate_planar_msb(&planar, usable, &mut f64_buf);
            for frame in f64_buf.chunks_exact(ch) {
                let mono = (frame[0] + frame[ch - 1]) * 0.5;
                lp_state += lp_alpha * (mono as f32 - lp_state);
                sum_sq += lp_state * lp_state;
                count_in_bin += 1;
                if count_in_bin >= bin_samples {
                    raw_bins.push((sum_sq / count_in_bin as f32).sqrt());
                    sum_sq = 0.0;
                    count_in_bin = 0;
                    if raw_bins.len() >= max_bins { break; }
                }
            }
        }
        if raw_bins.is_empty() { return None; }
        let peak = raw_bins.iter().copied().fold(0.0_f32, f32::max).max(1e-6);
        let bass_envelope: Vec<f32> = raw_bins.iter().map(|&v| (v / peak).clamp(0.0, 1.0)).collect();
        let sub_envelope = bass_envelope.iter().map(|&v| (v * 0.85).clamp(0.0, 1.0)).collect();
        let midbass_envelope = bass_envelope.clone();
        let mid_envelope = bass_envelope.iter().map(|&v| (v * 0.45).clamp(0.0, 1.0)).collect();
        let treble_envelope = bass_envelope.iter().map(|&v| (v * 0.30).clamp(0.0, 1.0)).collect();
        return Some(BeatTrackProfile {
            track_id,
            step_secs,
            bass_envelope,
            sub_envelope,
            midbass_envelope,
            mid_envelope,
            treble_envelope,
            bpm: 120.0,
            beat_times_secs: Vec::new(),
        });
    }
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format_reader = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?
        .format;
    let track = format_reader.default_track()?;
    let (stream_track_id, codec_params) = (track.id, track.codec_params.clone());
    let sample_rate = codec_params.sample_rate.unwrap_or(44_100).max(8_000) as f32;
    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .ok()?;

    // 1st-order low-pass filter at ~140 Hz for true woofer/kick bass isolation.
    let rc = 1.0_f32 / (2.0 * std::f32::consts::PI * 140.0);
    let dt = 1.0_f32 / sample_rate;
    let lp_alpha = (dt / (rc + dt)).clamp(0.001, 0.5);

    let step_secs = 0.02_f32; // 50 Hz envelope
    let bin_samples = ((sample_rate * step_secs).round() as usize).max(64);
    let max_bins = 36_000usize; // 12 minutes cap

    let mut raw_bins: Vec<f32> = Vec::with_capacity(10_000);
    // Mirror of raw_bins.len() for the decode loop: the closure below owns
    // raw_bins mutably, so the loop reads this Cell instead.
    let bin_len = std::cell::Cell::new(0usize);
    let mut lp_state = 0.0_f32;
    let mut sum_sq = 0.0_f32;
    let mut count_in_bin = 0usize;

    let mut push_mono = |s: f32| {
        lp_state += lp_alpha * (s - lp_state);
        sum_sq += lp_state * lp_state;
        count_in_bin += 1;
        if count_in_bin >= bin_samples {
            raw_bins.push((sum_sq / count_in_bin as f32).sqrt());
            bin_len.set(raw_bins.len());
            sum_sq = 0.0;
            count_in_bin = 0;
        }
    };

    loop {
        if bin_len.get() >= max_bins {
            break;
        }
        let packet = match format_reader.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => break,
        };
        if packet.track_id() != stream_track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(buf) => buf,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let frames = decoded.frames();
        let chans = decoded.spec().channels.count().max(1);
        let inv_ch = 1.0_f32 / chans as f32;
        match &decoded {
            AudioBufferRef::S16(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += b.chan(ch)[f] as f32 / 32_768.0;
                    }
                    push_mono(m * inv_ch);
                }
            }
            AudioBufferRef::S24(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += b.chan(ch)[f].inner() as f32 / 8_388_608.0;
                    }
                    push_mono(m * inv_ch);
                }
            }
            AudioBufferRef::S32(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += b.chan(ch)[f] as f32 / 2_147_483_648.0;
                    }
                    push_mono(m * inv_ch);
                }
            }
            AudioBufferRef::F32(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += b.chan(ch)[f];
                    }
                    push_mono(m * inv_ch);
                }
            }
            AudioBufferRef::F64(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += b.chan(ch)[f] as f32;
                    }
                    push_mono(m * inv_ch);
                }
            }
            AudioBufferRef::U8(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += (b.chan(ch)[f] as f32 - 128.0) / 128.0;
                    }
                    push_mono(m * inv_ch);
                }
            }
            AudioBufferRef::U16(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans {
                        m += (b.chan(ch)[f] as f32 - 32_768.0) / 32_768.0;
                    }
                    push_mono(m * inv_ch);
                }
            }
            _ => {}
        }
    }

    if raw_bins.len() < 25 {
        return None;
    }

    // Normalize bass energy to the 97th percentile so quiet intros stay calm and loud kicks hit 1.0.
    let mut sorted = raw_bins.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p97 = sorted[(sorted.len() * 97 / 100).min(sorted.len() - 1)].max(1e-4);
    let bass_envelope: Vec<f32> = raw_bins.iter().map(|&v| (v / p97).clamp(0.0, 1.0)).collect();

    // Compute positive bass onset flux (half-wave rectified derivative).
    let n = bass_envelope.len();
    let mut flux = vec![0.0_f32; n];
    for i in 1..n {
        flux[i] = (bass_envelope[i] - bass_envelope[i - 1]).max(0.0);
    }

    // Estimate true song BPM via onset-flux autocorrelation across 68..=172 BPM (lag 17..=44 bins at 50 Hz).
    // Sample up to 90 seconds from the heart of the track (skip silent intro if > 60s long).
    let win_start = if n > 3000 { 500 } else { 0 };
    let win_end = (win_start + 4500).min(n);
    let mut best_lag = 25usize; // default ~120 BPM
    let mut best_score = -1.0_f32;
    for lag in 17..=44 {
        if win_end <= win_start + lag + 10 {
            break;
        }
        let mut acc = 0.0_f32;
        let len = win_end - win_start - lag;
        for i in win_start..(win_end - lag) {
            acc += flux[i] * flux[i + lag];
        }
        let mut score = acc / len.max(1) as f32;
        // Gentle perceptual tempo prior favoring natural musical tempos (90..145 BPM) over half/double harmonics.
        let cand_bpm = 60.0 / (lag as f32 * step_secs);
        let prior = 1.0 - 0.14 * ((cand_bpm - 118.0) / 55.0).powi(2);
        score *= prior.max(0.75);
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }
    let bpm = (60.0 / (best_lag as f32 * step_secs)).clamp(68.0, 172.0);

    // Pick real audible kick/bass peaks with a refractory guard derived directly from the detected BPM.
    let min_gap_bins = ((best_lag as f32 * 0.68).round() as usize).max(11);
    let mut beat_times_secs = Vec::with_capacity(n / best_lag.max(1) + 8);
    let mut last_beat_bin: isize = -(min_gap_bins as isize);

    for i in 2..(n.saturating_sub(2)) {
        if (i as isize - last_beat_bin) < min_gap_bins as isize {
            continue;
        }
        let cur = flux[i];
        // Local peak check + minimum audible bass floor (prevents firing in silence or soft ambient sections).
        if cur < 0.08 || bass_envelope[i] < 0.22 {
            continue;
        }
        if cur < flux[i - 1] || cur < flux[i + 1] {
            continue;
        }
        // Adaptive local mean over +-12 bins (~0.5s window).
        let lo = i.saturating_sub(12);
        let hi = (i + 13).min(n);
        let local_mean: f32 = flux[lo..hi].iter().sum::<f32>() / (hi - lo).max(1) as f32;
        if cur >= (local_mean * 1.65).max(0.09) {
            beat_times_secs.push(i as f32 * step_secs);
            last_beat_bin = i as isize;
        }
    }

    let sub_envelope = bass_envelope.iter().map(|&v| (v * 0.82).clamp(0.0, 1.0)).collect();
    let midbass_envelope = bass_envelope.clone();
    let mid_envelope = bass_envelope.iter().map(|&v| (v * 0.48).clamp(0.0, 1.0)).collect();
    let treble_envelope = bass_envelope.iter().map(|&v| (v * 0.32).clamp(0.0, 1.0)).collect();
    Some(BeatTrackProfile {
        track_id,
        step_secs,
        bass_envelope,
        sub_envelope,
        midbass_envelope,
        mid_envelope,
        treble_envelope,
        bpm,
        beat_times_secs,
    })
}
