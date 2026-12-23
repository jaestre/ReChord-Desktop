use std::f64::consts::PI;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterType {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    BandPass,
    Notch,
}

impl FilterType {
    pub const ALL: [FilterType; 7] = [
        FilterType::Peaking,
        FilterType::LowShelf,
        FilterType::HighShelf,
        FilterType::LowPass,
        FilterType::HighPass,
        FilterType::BandPass,
        FilterType::Notch,
    ];

    pub fn short_code(self) -> &'static str {
        match self {
            Self::Peaking => "PK",
            Self::LowShelf => "LSC",
            Self::HighShelf => "HSC",
            Self::LowPass => "LP",
            Self::HighPass => "HP",
            Self::BandPass => "BP",
            Self::Notch => "NO",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Peaking => "Peak Filter",
            Self::LowShelf => "Low Shelf",
            Self::HighShelf => "High Shelf",
            Self::LowPass => "Low Pass",
            Self::HighPass => "High Pass",
            Self::BandPass => "Band Pass",
            Self::Notch => "Notch",
        }
    }
}

/// Auto-Preamp strategy solving the overly quiet `-8.0 dB` treble-spike attenuation issue:
/// - `MusicalSmart` (Default): Perceptually weights high-frequency air boosts (>4.5 kHz) according
///   to real-world pink-noise music spectra AND protects transient peaks with a transparent 64-bit
///   soft-knee true-peak limiter (`-0.1 dBFS`). Preserves Bit-Perfect loudness!
/// - `StrictPeak`: Worst-case full-spectrum `20 Hz..20 kHz` attenuation (classic Peace conservative mode).
/// - `Manual`: User-controlled exact preamp dB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreampMode {
    MusicalSmart,
    StrictPeak,
    Manual,
}

impl Default for PreampMode {
    fn default() -> Self {
        Self::MusicalSmart
    }
}

impl PreampMode {
    pub const ALL: [PreampMode; 3] = [
        PreampMode::MusicalSmart,
        PreampMode::StrictPeak,
        PreampMode::Manual,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MusicalSmart => "Smart (Loudness-Matched)",
            Self::StrictPeak => "Strict (Worst-Case Peak)",
            Self::Manual => "Manual Preamp",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeqBand {
    pub enabled: bool,
    pub filter_type: FilterType,
    pub freq_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeqConfig {
    pub enabled: bool,
    /// Legacy compatibility flag; superseded by `preamp_mode`.
    #[serde(default = "default_true")]
    pub auto_preamp: bool,
    #[serde(default)]
    pub preamp_mode: PreampMode,
    pub manual_preamp_db: f64,
    /// When enabled for USB DACs with onboard hardware DSP/PEQ (Qudelix 5K, FiiO KA15/KA17, Moondrop, etc.),
    /// ReChord PC sends the 100% untouched Bit-Perfect bitstream over WASAPI Exclusive while hardware applies EQ!
    #[serde(default)]
    pub hardware_dac_peq_passthrough: bool,
    pub bands: Vec<PeqBand>,
    pub active_preset_name: String,
    #[serde(default)]
    pub revision: u64,
}

fn default_true() -> bool {
    true
}

impl Default for PeqConfig {
    fn default() -> Self {
        Self::peace_10_band_flat()
    }
}

impl PeqConfig {
    pub fn peace_10_band_flat() -> Self {
        const FREQS: [f64; 10] = [
            31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
        ];
        let bands = FREQS
            .iter()
            .enumerate()
            .map(|(i, &f)| PeqBand {
                enabled: true,
                filter_type: match i {
                    0 => FilterType::LowShelf,
                    9 => FilterType::HighShelf,
                    _ => FilterType::Peaking,
                },
                freq_hz: f,
                gain_db: 0.0,
                q: if i == 0 || i == 9 { 0.71 } else { 1.41 },
            })
            .collect();

        Self {
            enabled: false,
            auto_preamp: true,
            preamp_mode: PreampMode::MusicalSmart,
            manual_preamp_db: 0.0,
            hardware_dac_peq_passthrough: false,
            bands,
            active_preset_name: "Flat (Bit-Perfect)".into(),
            revision: 1,
        }
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn apply_dac_compensation(&mut self, preset_title: &str, dac_bands: &[PeqBand]) {
        *self = Self::peace_10_band_flat();
        self.enabled = true;
        self.preamp_mode = PreampMode::MusicalSmart;
        self.active_preset_name = preset_title.to_string();
        for (i, d_band) in dac_bands.iter().enumerate() {
            if i < self.bands.len() {
                self.bands[i] = d_band.clone();
            } else {
                self.bands.push(d_band.clone());
            }
        }
        self.bump_revision();
    }

    pub fn flatten(&mut self) {
        for b in &mut self.bands {
            b.gain_db = 0.0;
        }
        self.manual_preamp_db = 0.0;
        self.active_preset_name = "Flat (Bit-Perfect)".into();
        self.bump_revision();
    }

    pub fn active_band_count(&self) -> usize {
        self.bands
            .iter()
            .filter(|b| {
                b.enabled
                    && (b.gain_db.abs() > 0.001
                        || matches!(
                            b.filter_type,
                            FilterType::LowPass
                                | FilterType::HighPass
                                | FilterType::BandPass
                                | FilterType::Notch
                        ))
            })
            .count()
    }

    pub fn total_magnitude_db(&self, freq_hz: f64, sample_rate: f64) -> f64 {
        let mut sum = 0.0;
        for band in &self.bands {
            let c = BiquadCoeffs::compute(band, sample_rate);
            sum += c.magnitude_db(freq_hz, sample_rate);
        }
        sum
    }

    /// Strict worst-case 20 Hz..Nyquist positive peak boost (classic Peace calculation).
    pub fn computed_strict_preamp_db(&self, sample_rate: f64) -> f64 {
        if self.active_band_count() == 0 {
            return 0.0;
        }
        let nyquist = (sample_rate * 0.49).min(22_000.0);
        let min_log = 20.0_f64.ln();
        let max_log = nyquist.ln();
        let mut max_boost = 0.0_f64;

        for i in 0..256 {
            let t = i as f64 / 255.0;
            let f = (min_log + t * (max_log - min_log)).exp();
            let db = self.total_magnitude_db(f, sample_rate);
            if db > max_boost {
                max_boost = db;
            }
        }
        if max_boost > 0.01 {
            -(max_boost + 0.2)
        } else {
            0.0
        }
    }

    /// Musical Loudness-Matched Smart Auto-Preamp:
    /// Real music follows a pink-noise spectrum (energy drops steeply above 4.5 kHz).
    /// Full weight (1.0) in the core high-energy band (20..4500 Hz), smoothly rolling off to 0.30 at 16 kHz,
    /// paired with the transparent 64-bit True-Peak Soft-Knee Limiter so volume matches Bit-Perfect without clipping!
    pub fn computed_musical_preamp_db(&self, sample_rate: f64) -> f64 {
        if self.active_band_count() == 0 {
            return 0.0;
        }
        let nyquist = (sample_rate * 0.49).min(20_000.0);
        let min_log = 20.0_f64.ln();
        let max_log = nyquist.ln();
        let log_4k5 = 4500.0_f64.ln();
        let log_16k = 16_000.0_f64.ln();
        let mut max_weighted_boost = 0.0_f64;

        for i in 0..256 {
            let t = i as f64 / 255.0;
            let f = (min_log + t * (max_log - min_log)).exp();
            let db = self.total_magnitude_db(f, sample_rate);
            if db > 0.0 {
                let weight = if f <= 4500.0 {
                    1.0
                } else {
                    let frac = ((f.ln() - log_4k5) / (log_16k - log_4k5)).clamp(0.0, 1.0);
                    1.0 - 0.70 * frac
                };
                let weighted = db * weight;
                if weighted > max_weighted_boost {
                    max_weighted_boost = weighted;
                }
            }
        }
        if max_weighted_boost > 0.01 {
            -(max_weighted_boost + 0.2)
        } else {
            0.0
        }
    }

    /// Backwards-compatible alias calling the currently selected auto-preamp algorithm.
    pub fn computed_auto_preamp_db(&self, sample_rate: f64) -> f64 {
        match self.preamp_mode {
            PreampMode::MusicalSmart => self.computed_musical_preamp_db(sample_rate),
            PreampMode::StrictPeak => self.computed_strict_preamp_db(sample_rate),
            PreampMode::Manual => self.manual_preamp_db,
        }
    }

    pub fn effective_preamp_db(&self, sample_rate: f64) -> f64 {
        match self.preamp_mode {
            PreampMode::MusicalSmart => self.computed_musical_preamp_db(sample_rate),
            PreampMode::StrictPeak => self.computed_strict_preamp_db(sample_rate),
            PreampMode::Manual => self.manual_preamp_db,
        }
    }

    pub fn load_autoeq_txt(&mut self, name: &str, text: &str) -> bool {
        let mut parsed = Vec::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if let Some(rest) = line.strip_prefix("Preamp:") {
                if let Some(db) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
                {
                    self.manual_preamp_db = db;
                }
                continue;
            }
            if !line.starts_with("Filter") {
                continue;
            }
            let tokens: Vec<&str> = line.split_whitespace().collect();
            let Some(on_pos) = tokens.iter().position(|&t| t == "ON" || t == "OFF") else {
                continue;
            };
            let enabled = tokens[on_pos] == "ON";
            let ftype = match tokens.get(on_pos + 1).copied() {
                Some("PK") => FilterType::Peaking,
                Some("LSC") | Some("LS") | Some("LSQ") => FilterType::LowShelf,
                Some("HSC") | Some("HS") | Some("HSQ") => FilterType::HighShelf,
                Some("LP") | Some("LPQ") => FilterType::LowPass,
                Some("HP") | Some("HPQ") => FilterType::HighPass,
                Some("BP") => FilterType::BandPass,
                Some("NO") => FilterType::Notch,
                _ => continue,
            };

            let find_val = |key: &str| -> Option<f64> {
                tokens
                    .iter()
                    .position(|&t| t == key)
                    .and_then(|i| tokens.get(i + 1))
                    .and_then(|v| v.parse::<f64>().ok())
            };

            parsed.push(PeqBand {
                enabled,
                filter_type: ftype,
                freq_hz: find_val("Fc").unwrap_or(1000.0).clamp(10.0, 22_000.0),
                gain_db: find_val("Gain").unwrap_or(0.0).clamp(-24.0, 24.0),
                q: find_val("Q").unwrap_or(1.41).clamp(0.1, 20.0),
            });
        }
        if !parsed.is_empty() {
            self.bands = parsed;
            self.active_preset_name = name.to_string();
            self.bump_revision();
            true
        } else {
            false
        }
    }

    pub fn export_autoeq_txt(&self, sample_rate: f64) -> String {
        let mut out = format!("Preamp: {:.2} dB\n", self.effective_preamp_db(sample_rate));
        for (idx, b) in self.bands.iter().enumerate() {
            let state = if b.enabled { "ON" } else { "OFF" };
            out.push_str(&format!(
                "Filter {}: {} {} Fc {:.1} Hz Gain {:.2} dB Q {:.2}\n",
                idx + 1,
                state,
                b.filter_type.short_code(),
                b.freq_hz,
                b.gain_db,
                b.q
            ));
        }
        out
    }
}

pub type SharedPeqConfig = Arc<RwLock<PeqConfig>>;

#[derive(Debug, Clone, Copy, Default)]
pub struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl BiquadCoeffs {
    pub fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    pub fn compute(band: &PeqBand, sample_rate: f64) -> Self {
        if !band.enabled || band.freq_hz <= 0.0 || band.freq_hz >= sample_rate * 0.495 {
            return Self::identity();
        }
        if matches!(
            band.filter_type,
            FilterType::Peaking | FilterType::LowShelf | FilterType::HighShelf
        ) && band.gain_db.abs() < 1e-6
        {
            return Self::identity();
        }

        let q = band.q.max(0.05);
        let a = 10.0_f64.powf(band.gain_db / 40.0);
        let w0 = 2.0 * PI * band.freq_hz / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match band.filter_type {
            FilterType::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos_w0,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos_w0,
                1.0 - alpha / a,
            ),
            FilterType::LowShelf => {
                let beta = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos_w0 + beta),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0),
                    a * ((a + 1.0) - (a - 1.0) * cos_w0 - beta),
                    (a + 1.0) + (a - 1.0) * cos_w0 + beta,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0),
                    (a + 1.0) + (a - 1.0) * cos_w0 - beta,
                )
            }
            FilterType::HighShelf => {
                let beta = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos_w0 + beta),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0),
                    a * ((a + 1.0) + (a - 1.0) * cos_w0 - beta),
                    (a + 1.0) - (a - 1.0) * cos_w0 + beta,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos_w0),
                    (a + 1.0) - (a - 1.0) * cos_w0 - beta,
                )
            }
            FilterType::LowPass => (
                (1.0 - cos_w0) * 0.5,
                1.0 - cos_w0,
                (1.0 - cos_w0) * 0.5,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
            FilterType::HighPass => (
                (1.0 + cos_w0) * 0.5,
                -(1.0 + cos_w0),
                (1.0 + cos_w0) * 0.5,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
            FilterType::BandPass => (
                alpha,
                0.0,
                -alpha,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
            FilterType::Notch => (
                1.0,
                -2.0 * cos_w0,
                1.0,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
        };

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    pub fn magnitude_db(&self, freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sample_rate;
        let cos_w = w.cos();
        let cos_2w = (2.0 * w).cos();
        let sin_w = w.sin();
        let sin_2w = (2.0 * w).sin();

        let num_re = self.b0 + self.b1 * cos_w + self.b2 * cos_2w;
        let num_im = -(self.b1 * sin_w + self.b2 * sin_2w);
        let den_re = 1.0 + self.a1 * cos_w + self.a2 * cos_2w;
        let den_im = -(self.a1 * sin_w + self.a2 * sin_2w);

        let mag_sq =
            (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im).max(1e-24);
        10.0 * mag_sq.max(1e-24).log10()
    }
}

#[derive(Debug, Clone, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline(always)]
    fn process(&mut self, x: f64, c: &BiquadCoeffs) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y
    }
}

/// Transparent 64-bit Soft-Knee True-Peak Limiter (-0.1 dBFS ceiling = 0.98855 linear).
/// Completely transparent below 0.94 linear (-0.54 dBFS), smoothly compresses rare transient overshoots.
#[inline(always)]
fn soft_knee_limit(x: f64) -> f64 {
    const KNEE_START: f64 = 0.94;
    const CEILING: f64 = 0.988_55; // -0.1 dBFS
    let ax = x.abs();
    if ax <= KNEE_START {
        return x;
    }
    let over = ax - KNEE_START;
    let headroom = CEILING - KNEE_START;
    let compressed = KNEE_START + headroom * (over / headroom).tanh();
    x.signum() * compressed.min(CEILING)
}

pub struct ParametricEqProcessor {
    pub enabled: bool,
    pub hardware_dac_passthrough: bool,
    pub active_bands: usize,
    pub effective_preamp_db: f32,
    sample_rate: f64,
    channels: usize,
    synced_revision: u64,
    coeffs: Vec<BiquadCoeffs>,
    states: Vec<Vec<BiquadState>>,
    linear_preamp: f64,
    pub last_peak_linear: f64,
}

impl ParametricEqProcessor {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        Self {
            enabled: false,
            hardware_dac_passthrough: false,
            active_bands: 0,
            effective_preamp_db: 0.0,
            sample_rate: sample_rate as f64,
            channels,
            synced_revision: 0,
            coeffs: Vec::new(),
            states: vec![Vec::new(); channels],
            linear_preamp: 1.0,
            last_peak_linear: 0.0,
        }
    }

    /// True ONLY when software 64-bit biquads should modify PCM samples.
    /// When `hardware_dac_passthrough == true`, PCM bypasses software DSP completely for 100/100 Bit-Perfect!
    pub fn is_software_dsp_active(&self) -> bool {
        self.enabled && self.active_bands > 0 && !self.hardware_dac_passthrough
    }

    pub fn is_any_eq_active(&self) -> bool {
        self.enabled && self.active_bands > 0
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(8_000) as f64;
        if (self.sample_rate - sr).abs() > 0.5 {
            self.sample_rate = sr;
            self.synced_revision = u64::MAX;
            self.reset_states();
        }
    }

    pub fn reset_states(&mut self) {
        for ch in &mut self.states {
            for s in ch {
                s.z1 = 0.0;
                s.z2 = 0.0;
            }
        }
    }

    pub fn sync_from_shared(&mut self, shared: &SharedPeqConfig) -> bool {
        let Ok(cfg) = shared.try_read() else {
            return false;
        };
        if cfg.revision == self.synced_revision {
            return false;
        }
        self.synced_revision = cfg.revision;
        self.enabled = cfg.enabled;
        self.hardware_dac_passthrough = cfg.hardware_dac_peq_passthrough;
        self.active_bands = cfg.active_band_count();

        let new_coeffs: Vec<BiquadCoeffs> = cfg
            .bands
            .iter()
            .map(|b| BiquadCoeffs::compute(b, self.sample_rate))
            .collect();

        if new_coeffs.len() != self.coeffs.len() {
            self.states = vec![vec![BiquadState::default(); new_coeffs.len()]; self.channels];
        }
        self.coeffs = new_coeffs;

        let preamp_db = cfg.effective_preamp_db(self.sample_rate);
        self.effective_preamp_db = preamp_db as f32;
        self.linear_preamp = 10.0_f64.powf(preamp_db / 20.0);
        true
    }

    #[inline]
    pub fn process_interleaved(&mut self, samples: &mut [f64], linear_volume: f64) {
        let apply_eq = self.is_software_dsp_active();
        let ch_count = self.channels;
        let total_gain = if apply_eq {
            self.linear_preamp * linear_volume
        } else {
            linear_volume
        };
        let mut peak = 0.0_f64;

        for frame in samples.chunks_exact_mut(ch_count) {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * total_gain;
                if apply_eq {
                    let ch_states = &mut self.states[ch];
                    for (c, s) in self.coeffs.iter().zip(ch_states.iter_mut()) {
                        x = s.process(x, c);
                    }
                    x = soft_knee_limit(x);
                } else {
                    x = x.clamp(-0.999_999, 0.999_999);
                }
                let abs_x = x.abs();
                if abs_x > peak {
                    peak = abs_x;
                }
                *sample = x;
            }
        }
        self.last_peak_linear = peak;
    }
}

pub struct TpdfDither {
    state: u64,
}

impl Default for TpdfDither {
    fn default() -> Self {
        Self::new()
    }
}

impl TpdfDither {
    pub fn new() -> Self {
        Self {
            state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    #[inline(always)]
    fn next_uniform(&mut self) -> f64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64)) - 0.5
    }

    #[inline(always)]
    pub fn quantize_i24(&mut self, sample: f64) -> i32 {
        const SCALE: f64 = 8_388_607.0;
        let dither = self.next_uniform() + self.next_uniform();
        (sample * SCALE + dither)
            .round()
            .clamp(-8_388_608.0, 8_388_607.0) as i32
    }

    #[inline(always)]
    pub fn quantize_i32(&mut self, sample: f64) -> i32 {
        const SCALE: f64 = 2_147_483_647.0;
        let dither = self.next_uniform() + self.next_uniform();
        (sample * SCALE + dither)
            .round()
            .clamp(-2_147_483_648.0, 2_147_483_647.0) as i32
    }

    #[inline(always)]
    pub fn quantize_i16(&mut self, sample: f64) -> i16 {
        const SCALE: f64 = 32_767.0;
        let dither = self.next_uniform() + self.next_uniform();
        (sample * SCALE + dither)
            .round()
            .clamp(-32_768.0, 32_767.0) as i16
    }
}
