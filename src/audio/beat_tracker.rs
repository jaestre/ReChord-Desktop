use std::fs::File;
use std::path::Path;

use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Compact per-track real-time 4-band frequency envelopes & beat onset schedule
/// computed offline in a background thread without touching the audio output path.
#[derive(Debug, Clone)]
pub struct BeatTrackProfile {
    pub track_id: String,
    /// Step size in seconds for envelopes (0.02s = 50 Hz).
    pub step_secs: f32,
    /// Normalized 0.0..=1.0 low-passed (140 Hz) bass energy at 50 Hz.
    pub bass_envelope: Vec<f32>,
    /// True 4-band crossover envelopes (20-60 Hz sub, 60-200 Hz mid-bass, 200-2500 Hz mids, >2500 Hz treble).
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
        Self::sample_slice(&self.bass_envelope, &self.bass_envelope, self.step_secs, pos_secs)
    }

    fn sample_slice(slice_env: &[f32], fallback: &[f32], step_secs: f32, pos_secs: f32) -> f32 {
        let env = if slice_env.is_empty() { fallback } else { slice_env };
        if env.is_empty() || pos_secs < 0.0 {
            return 0.0;
        }
        let idx_f = pos_secs / Self::step_secs_safe(step_secs);
        let i0 = idx_f.floor().max(0.0) as usize;
        if i0 >= env.len() {
            return 0.0;
        }
        let i1 = (i0 + 1).min(env.len() - 1);
        let frac = (idx_f - i0 as f32).clamp(0.0, 1.0);
        env[i0] * (1.0 - frac) + env[i1] * frac
    }

    #[inline]
    fn step_secs_safe(step_secs: f32) -> f32 {
        step_secs.max(0.005)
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

/// Real-time 4-band + 140 Hz crossover RMS accumulator at 50 Hz bin rate.
struct CrossoverBinAccumulator {
    a60: f32,
    a140: f32,
    a200: f32,
    a2500: f32,
    lp60: f32,
    lp140: f32,
    lp200: f32,
    lp2500: f32,
    bin_samples: usize,
    max_bins: usize,
    count: usize,
    sq_bass: f32,
    sq_sub: f32,
    sq_midb: f32,
    sq_mid: f32,
    sq_treb: f32,
    raw_bass: Vec<f32>,
    raw_sub: Vec<f32>,
    raw_midb: Vec<f32>,
    raw_mid: Vec<f32>,
    raw_treb: Vec<f32>,
}

impl CrossoverBinAccumulator {
    fn new(sample_rate: f32, step_secs: f32, max_bins: usize) -> Self {
        let sr = sample_rate.max(8_000.0);
        let dt = 1.0_f32 / sr;
        let alpha = |fc: f32| -> f32 {
            let rc = 1.0_f32 / (2.0 * std::f32::consts::PI * fc);
            (dt / (rc + dt)).clamp(0.0005, 0.95)
        };
        let bin_samples = ((sr * step_secs).round() as usize).max(64);
        Self {
            a60: alpha(60.0),
            a140: alpha(140.0),
            a200: alpha(200.0),
            a2500: alpha(2500.0),
            lp60: 0.0,
            lp140: 0.0,
            lp200: 0.0,
            lp2500: 0.0,
            bin_samples,
            max_bins,
            count: 0,
            sq_bass: 0.0,
            sq_sub: 0.0,
            sq_midb: 0.0,
            sq_mid: 0.0,
            sq_treb: 0.0,
            raw_bass: Vec::with_capacity(10_000),
            raw_sub: Vec::with_capacity(10_000),
            raw_midb: Vec::with_capacity(10_000),
            raw_mid: Vec::with_capacity(10_000),
            raw_treb: Vec::with_capacity(10_000),
        }
    }

    #[inline]
    fn is_full(&self) -> bool {
        self.raw_bass.len() >= self.max_bins
    }

    #[inline]
    fn push(&mut self, s: f32) {
        self.lp60 += self.a60 * (s - self.lp60);
        self.lp140 += self.a140 * (s - self.lp140);
        self.lp200 += self.a200 * (s - self.lp200);
        self.lp2500 += self.a2500 * (s - self.lp2500);

        let sub = self.lp60;
        let midb = self.lp200 - self.lp60;
        let mid = self.lp2500 - self.lp200;
        let treb = s - self.lp2500;

        self.sq_bass += self.lp140 * self.lp140;
        self.sq_sub += sub * sub;
        self.sq_midb += midb * midb;
        self.sq_mid += mid * mid;
        self.sq_treb += treb * treb;
        self.count += 1;

        if self.count >= self.bin_samples {
            let inv = 1.0_f32 / self.count as f32;
            self.raw_bass.push((self.sq_bass * inv).sqrt());
            self.raw_sub.push((self.sq_sub * inv).sqrt());
            self.raw_midb.push((self.sq_midb * inv).sqrt());
            self.raw_mid.push((self.sq_mid * inv).sqrt());
            self.raw_treb.push((self.sq_treb * inv).sqrt());
            self.sq_bass = 0.0;
            self.sq_sub = 0.0;
            self.sq_midb = 0.0;
            self.sq_mid = 0.0;
            self.sq_treb = 0.0;
            self.count = 0;
        }
    }
}

fn normalize_p97(raw: &[f32]) -> Vec<f32> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut sorted = raw.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p97 = sorted[(sorted.len() * 97 / 100).min(sorted.len() - 1)].max(1e-4);
    raw.iter().map(|&v| (v / p97).clamp(0.0, 1.0)).collect()
}

fn finalize_beat_profile(track_id: String, step_secs: f32, acc: CrossoverBinAccumulator) -> Option<BeatTrackProfile> {
    if acc.raw_bass.len() < 25 {
        return None;
    }
    let bass_envelope = normalize_p97(&acc.raw_bass);
    let sub_envelope = normalize_p97(&acc.raw_sub);
    let midbass_envelope = normalize_p97(&acc.raw_midb);
    let mid_envelope = normalize_p97(&acc.raw_mid);
    let treble_envelope = normalize_p97(&acc.raw_treb);

    let n = bass_envelope.len();
    let mut flux = vec![0.0_f32; n];
    for i in 1..n {
        flux[i] = (bass_envelope[i] - bass_envelope[i - 1]).max(0.0);
    }

    let win_start = if n > 3000 { 500 } else { 0 };
    let win_end = (win_start + 4500).min(n);
    let mut best_lag = 25usize;
    let mut best_score = -1.0_f32;
    for lag in 17..=44 {
        if win_end <= win_start + lag + 10 {
            break;
        }
        let mut acc_f = 0.0_f32;
        let len = win_end - win_start - lag;
        for i in win_start..(win_end - lag) {
            acc_f += flux[i] * flux[i + lag];
        }
        let mut score = acc_f / len.max(1) as f32;
        let cand_bpm = 60.0 / (lag as f32 * step_secs);
        let prior = 1.0 - 0.14 * ((cand_bpm - 118.0) / 55.0).powi(2);
        score *= prior.max(0.75);
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }
    let bpm = (60.0 / (best_lag as f32 * step_secs)).clamp(68.0, 172.0);

    let min_gap_bins = ((best_lag as f32 * 0.68).round() as usize).max(11);
    let mut beat_times_secs = Vec::with_capacity(n / best_lag.max(1) + 8);
    let mut last_beat_bin: isize = -(min_gap_bins as isize);

    for i in 2..(n.saturating_sub(2)) {
        if (i as isize - last_beat_bin) < min_gap_bins as isize {
            continue;
        }
        let cur = flux[i];
        if cur < 0.08 || bass_envelope[i] < 0.22 {
            continue;
        }
        if cur < flux[i - 1] || cur < flux[i + 1] {
            continue;
        }
        let lo = i.saturating_sub(12);
        let hi = (i + 13).min(n);
        let local_mean: f32 = flux[lo..hi].iter().sum::<f32>() / (hi - lo).max(1) as f32;
        if cur >= (local_mean * 1.65).max(0.09) {
            beat_times_secs.push(i as f32 * step_secs);
            last_beat_bin = i as isize;
        }
    }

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

/// Decodes up to 12 minutes of an audio file in a background thread into true 4-band
/// crossover envelopes (Sub, Mid-Bass, Mids, Treble), detects real BPM via onset-flux
/// autocorrelation, and extracts real kick/bass onset times for speaker cone excursion.
pub fn analyze_track_beats(track_id: String, path: &Path) -> Option<BeatTrackProfile> {
    let step_secs = 0.02_f32;
    let max_bins = 36_000usize;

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
        let mut acc = CrossoverBinAccumulator::new(target_hz as f32, step_secs, max_bins);
        while !acc.is_full() {
            let n_ch_bytes = match reader.read_next_planar_msb(&mut planar, align_step) {
                Ok(n) if n > 0 => n,
                _ => break,
            };
            let usable = (n_ch_bytes / step_bytes) * step_bytes;
            if usable == 0 {
                break;
            }
            dec.decimate_planar_msb(&planar, usable, &mut f64_buf);
            for frame in f64_buf.chunks_exact(ch) {
                let mono = ((frame[0] + frame[ch - 1]) * 0.5) as f32;
                acc.push(mono);
                if acc.is_full() {
                    break;
                }
            }
        }
        return finalize_beat_profile(track_id, step_secs, acc);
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

    let mut acc = CrossoverBinAccumulator::new(sample_rate, step_secs, max_bins);

    loop {
        if acc.is_full() {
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
                    for ch in 0..chans { m += b.chan(ch)[f] as f32 / 32_768.0; }
                    acc.push(m * inv_ch);
                }
            }
            AudioBufferRef::S24(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans { m += b.chan(ch)[f].inner() as f32 / 8_388_608.0; }
                    acc.push(m * inv_ch);
                }
            }
            AudioBufferRef::S32(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans { m += b.chan(ch)[f] as f32 / 2_147_483_648.0; }
                    acc.push(m * inv_ch);
                }
            }
            AudioBufferRef::F32(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans { m += b.chan(ch)[f]; }
                    acc.push(m * inv_ch);
                }
            }
            AudioBufferRef::F64(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans { m += b.chan(ch)[f] as f32; }
                    acc.push(m * inv_ch);
                }
            }
            AudioBufferRef::U8(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans { m += (b.chan(ch)[f] as f32 - 128.0) / 128.0; }
                    acc.push(m * inv_ch);
                }
            }
            AudioBufferRef::U16(b) => {
                for f in 0..frames {
                    let mut m = 0.0_f32;
                    for ch in 0..chans { m += (b.chan(ch)[f] as f32 - 32_768.0) / 32_768.0; }
                    acc.push(m * inv_ch);
                }
            }
            _ => {}
        }
    }

    finalize_beat_profile(track_id, step_secs, acc)
}
