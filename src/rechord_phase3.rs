//! ReChord-on-BitChord 4.0.0 Phase 3 Audiophile Audio Core.
//!
//! Bridges ReChord's audiophile DSP and playback routing into BitChord 4.0.0's
//! `src/audio.rs`, `src/audio/eq.rs`, `src/audio/wasapi.rs`, and `src/ui/queue.rs`:
//! - DSD64 to DSD1024 rate detection, DoP v1.1 24-bit carrier math, and PCM LPF specs
//! - 64-bit Parametric EQ bands, filter types, Peace/AutoEQ profile parsing, and headroom
//! - WASAPI Exclusive master toggle + nested USB DAC & auto-release lock policies
//! - Play Queue auto-fill source (`LocalLibrary`, `Streaming`, `Mixed`) + non-repeat shuffle

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdRate {
    Dsd64,
    Dsd128,
    Dsd256,
    Dsd512,
    Dsd1024,
}

impl DsdRate {
    pub const ALL: [Self; 5] = [
        Self::Dsd64,
        Self::Dsd128,
        Self::Dsd256,
        Self::Dsd512,
        Self::Dsd1024,
    ];

    pub fn from_sample_rate_hz(hz: u32) -> Option<Self> {
        match hz {
            2_822_400 => Some(Self::Dsd64),
            5_644_800 => Some(Self::Dsd128),
            11_289_600 => Some(Self::Dsd256),
            22_579_200 => Some(Self::Dsd512),
            45_158_400 => Some(Self::Dsd1024),
            _ => None,
        }
    }

    /// DoP v1.1 PCM carrier sample rate (DSD bit-clock / 16).
    pub fn dop_carrier_hz(self) -> u32 {
        match self {
            Self::Dsd64 => 176_400,
            Self::Dsd128 => 352_800,
            Self::Dsd256 => 705_600,
            Self::Dsd512 => 1_411_200,
            Self::Dsd1024 => 2_822_400,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dsd64 => "DSD64 (2.8 MHz)",
            Self::Dsd128 => "DSD128 (5.6 MHz)",
            Self::Dsd256 => "DSD256 (11.3 MHz)",
            Self::Dsd512 => "DSD512 (22.6 MHz)",
            Self::Dsd1024 => "DSD1024 (45.2 MHz)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DsdPlaybackMode {
    /// Native DoP v1.1 / ASIO DSD bit-exact framing to external USB DACs & DAPs (default: DSD->DSD).
    #[default]
    NativeDoP,
    /// Multi-stage FIR low-pass decimation to 24-bit/32-bit PCM (explicit opt-in fallback).
    PcmFir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParametricFilterType {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParametricEqBand {
    pub enabled: bool,
    pub filter: ParametricFilterType,
    pub frequency_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParametricEqConfig {
    pub enabled: bool,
    pub preamp_db: f64,
    pub intersample_headroom_3db: bool,
    pub bands: Vec<ParametricEqBand>,
}

impl Default for ParametricEqConfig {
    fn default() -> Self {
        let freqs = [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
        let bands = freqs
            .iter()
            .map(|&f| ParametricEqBand {
                enabled: true,
                filter: ParametricFilterType::Peaking,
                frequency_hz: f,
                gain_db: 0.0,
                q: 1.0,
            })
            .collect();
        Self {
            enabled: false,
            preamp_db: 0.0,
            intersample_headroom_3db: true,
            bands,
        }
    }
}

/// Parses Peace / EqualizerAPO filter lines into `ParametricEqBand` entries.
pub fn parse_peace_eq_lines(text: &str) -> Vec<ParametricEqBand> {
    let mut out = Vec::new();
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') || s.starts_with(';') {
            continue;
        }
        // Format: Filter <n>: ON <TYPE> Fc <hz> Hz Gain <db> dB Q <q>
        let lower = s.to_ascii_lowercase();
        let Some(fc_pos) = lower.find(" fc ") else { continue };
        let filter = if lower[..fc_pos].contains("hsc") || lower[..fc_pos].contains("high shelf") {
            ParametricFilterType::HighShelf
        } else if lower[..fc_pos].contains("lsc") || lower[..fc_pos].contains("low shelf") {
            ParametricFilterType::LowShelf
        } else if lower[..fc_pos].contains("lp") {
            ParametricFilterType::LowPass
        } else if lower[..fc_pos].contains("hp") {
            ParametricFilterType::HighPass
        } else {
            ParametricFilterType::Peaking
        };
        let rest = &s[fc_pos + 4..];
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let freq = tokens.first().and_then(|t| t.parse::<f64>().ok()).unwrap_or(1000.0);
        let mut gain = 0.0f64;
        let mut q = 1.0f64;
        for (i, tok) in tokens.iter().enumerate() {
            if tok.eq_ignore_ascii_case("gain") {
                if let Some(v) = tokens.get(i + 1).and_then(|t| t.parse::<f64>().ok()) {
                    gain = v;
                }
            } else if tok.eq_ignore_ascii_case("q") {
                if let Some(v) = tokens.get(i + 1).and_then(|t| t.parse::<f64>().ok()) {
                    q = v.max(0.1);
                }
            }
        }
        out.push(ParametricEqBand {
            enabled: !lower[..fc_pos].contains(" off "),
            filter,
            frequency_hz: freq.clamp(20.0, 22_000.0),
            gain_db: gain.clamp(-24.0, 24.0),
            q,
        });
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasapiExclusiveConfig {
    pub enabled: bool,
    pub prefer_usb_dac_exclusive: bool,
    pub auto_release_on_pause_stop: bool,
    pub lead_in_silence_ms: u32,
}

impl Default for WasapiExclusiveConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            prefer_usb_dac_exclusive: true,
            auto_release_on_pause_stop: true,
            lead_in_silence_ms: 400,
        }
    }
}

impl WasapiExclusiveConfig {
    pub fn effective_exclusive_for_device(self, is_external_usb_dac: bool) -> bool {
        self.enabled && (!is_external_usb_dac || self.prefer_usb_dac_exclusive)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueueAutofillSource {
    #[default]
    Streaming,
    LocalLibrary,
    Mixed,
}

impl QueueAutofillSource {
    pub const ALL: [Self; 3] = [Self::Streaming, Self::LocalLibrary, Self::Mixed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming",
            Self::LocalLibrary => "Media Library",
            Self::Mixed => "Mixed (Library + Stream)",
        }
    }
}

/// Non-repeating smart-shuffle index picker avoiding the last `window` played track IDs.
pub fn pick_non_repeat_index(
    candidate_ids: &[String],
    recent_history: &[String],
    window: usize,
    seed: u64,
) -> Option<usize> {
    if candidate_ids.is_empty() {
        return None;
    }
    let lookback = window.min(recent_history.len());
    let recent = &recent_history[recent_history.len() - lookback..];
    let eligible: Vec<usize> = candidate_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !recent.contains(id))
        .map(|(i, _)| i)
        .collect();
    let pool = if eligible.is_empty() {
        (0..candidate_ids.len()).collect()
    } else {
        eligible
    };
    Some(pool[(seed as usize) % pool.len()])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitChordOutputMode {
    Shared,
    WasapiExclusive,
    Asio,
}

impl BitChordOutputMode {
    pub const ALL: [Self; 3] = [Self::Shared, Self::WasapiExclusive, Self::Asio];

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "exclusive" | "wasapi_exclusive" => Self::WasapiExclusive,
            "asio" => Self::Asio,
            _ => Self::Shared,
        }
    }

    pub fn is_hardware_exclusive(self) -> bool {
        matches!(self, Self::WasapiExclusive | Self::Asio)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputModeBridge {
    pub mode: BitChordOutputMode,
    pub bit_perfect: bool,
    pub lock_volume_100: bool,
    pub asio_driver: Option<String>,
    pub wasapi_exclusive_opts: WasapiExclusiveConfig,
}

impl Default for OutputModeBridge {
    fn default() -> Self {
        Self {
            mode: BitChordOutputMode::Shared,
            bit_perfect: true,
            lock_volume_100: false,
            asio_driver: None,
            wasapi_exclusive_opts: WasapiExclusiveConfig::default(),
        }
    }
}

impl OutputModeBridge {
    /// Preserves BitChord 4.0.0's Shared / Exclusive / ASIO bit-perfect routing
    /// while applying ReChord's master WASAPI Exclusive toggle & USB DAC options.
    pub fn effective_bit_perfect(&self, is_external_usb_dac: bool) -> bool {
        match self.mode {
            BitChordOutputMode::Shared => false,
            BitChordOutputMode::WasapiExclusive => {
                self.bit_perfect
                    && self
                        .wasapi_exclusive_opts
                        .effective_exclusive_for_device(is_external_usb_dac)
            }
            BitChordOutputMode::Asio => self.bit_perfect,
        }
    }

    /// DSD64–DSD256 can use Native DoP v1.1 on Exclusive/ASIO bit-perfect outputs;
    /// DSD512–DSD1024 or Shared mode use PCM FIR decimation.
    pub fn dsd_mode_for_rate(&self, rate: DsdRate, is_external_usb_dac: bool) -> DsdPlaybackMode {
        let can_dop = self.effective_bit_perfect(is_external_usb_dac)
            && matches!(rate, DsdRate::Dsd64 | DsdRate::Dsd128 | DsdRate::Dsd256);
        if can_dop {
            DsdPlaybackMode::NativeDoP
        } else {
            DsdPlaybackMode::PcmFir
        }
    }
}


/// Encodes `ParametricEqConfig` into a compact ASCII persistence string (zero extra serde derives).
pub fn encode_peq_config(cfg: &ParametricEqConfig) -> String {
    let en = if cfg.enabled { "1" } else { "0" };
    let hr = if cfg.intersample_headroom_3db { "1" } else { "0" };
    let pre = if cfg.preamp_db.is_finite() { cfg.preamp_db.clamp(-18.0, 12.0) } else { 0.0 };
    let mut bands_out = Vec::with_capacity(cfg.bands.len());
    for b in &cfg.bands {
        let ben = if b.enabled { "1" } else { "0" };
        let ft = match b.filter {
            ParametricFilterType::Peaking => "PK",
            ParametricFilterType::LowShelf => "LS",
            ParametricFilterType::HighShelf => "HS",
            ParametricFilterType::LowPass => "LP",
            ParametricFilterType::HighPass => "HP",
        };
        let f = if b.frequency_hz.is_finite() { b.frequency_hz.clamp(20.0, 20000.0) } else { 1000.0 };
        let g = if b.gain_db.is_finite() { b.gain_db.clamp(-18.0, 18.0) } else { 0.0 };
        let q = if b.q.is_finite() { b.q.clamp(0.1, 12.0) } else { 1.0 };
        bands_out.push(format!("{ben}:{ft}:{f:.3}:{g:.3}:{q:.3}"));
    }
    format!("{en}|{pre:.3}|{hr}|{}", bands_out.join(";"))
}

/// Decodes a string written by `encode_peq_config()`, rejecting NaN/Inf and clamping values.
pub fn decode_peq_config(raw: &str) -> Option<ParametricEqConfig> {
    let mut parts = raw.splitn(4, '|');
    let enabled = parts.next()? == "1";
    let preamp_db = parts.next()?.parse::<f64>().ok().filter(|v| v.is_finite())?.clamp(-18.0, 12.0);
    let intersample_headroom_3db = parts.next()? == "1";
    let bands_raw = parts.next().unwrap_or("");
    let mut bands = Vec::new();
    for entry in bands_raw.split(';').filter(|s| !s.is_empty()) {
        let mut fs = entry.split(':');
        let b_en = fs.next()? == "1";
        let filter = match fs.next()? {
            "LS" => ParametricFilterType::LowShelf,
            "HS" => ParametricFilterType::HighShelf,
            "LP" => ParametricFilterType::LowPass,
            "HP" => ParametricFilterType::HighPass,
            _ => ParametricFilterType::Peaking,
        };
        let frequency_hz = fs.next()?.parse::<f64>().ok().filter(|v| v.is_finite())?.clamp(20.0, 20000.0);
        let gain_db = fs.next()?.parse::<f64>().ok().filter(|v| v.is_finite())?.clamp(-18.0, 18.0);
        let q = fs.next()?.parse::<f64>().ok().filter(|v| v.is_finite())?.clamp(0.1, 12.0);
        bands.push(ParametricEqBand { enabled: b_en, filter, frequency_hz, gain_db, q });
    }
    if bands.is_empty() {
        bands = ParametricEqConfig::default().bands;
    }
    Some(ParametricEqConfig { enabled, preamp_db, intersample_headroom_3db, bands })
}
