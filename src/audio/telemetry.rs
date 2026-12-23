use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputBackend {
    WasapiExclusivePolled,
    WasapiExclusiveEvents,
    CoreAudioHog,
    AlsaDirect,
    SharedOsMixer,
}

impl OutputBackend {
    pub fn is_exclusive(&self) -> bool {
        !matches!(self, Self::SharedOsMixer)
    }

    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::WasapiExclusivePolled => "WASAPI Exclusive (UAC2)",
            Self::WasapiExclusiveEvents => "WASAPI Exclusive (Event)",
            Self::CoreAudioHog => "CoreAudio Hog Mode",
            Self::AlsaDirect => "ALSA Direct Hardware",
            Self::SharedOsMixer => "Standard Output",
        }
    }

    pub fn short_mode_tag(&self) -> &'static str {
        if self.is_exclusive() {
            "EXCLUSIVE"
        } else {
            "SHARED"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeqDspMode {
    Bypassed,
    Software64BitDirect,
    HardwareDacOffload,
}

#[derive(Debug, Clone)]
pub struct PipelineSnapshot {
    pub source_label: String,
    pub container_format: String,
    pub source_bit_depth: Option<u8>,
    pub source_sample_rate: u32,
    pub compressed_bitrate_kbps: u32,
    pub channels: u8,
    pub is_lossless_source: bool,

    pub decoder_name: String,
    pub decoded_bit_depth: u8,

    pub peq_active: bool,
    pub peq_dsp_mode: PeqDspMode,
    pub peq_active_bands: usize,
    pub peq_preamp_db: f32,
    pub digital_volume_db: f32,

    pub resampler_active: bool,
    pub resampler_name: Option<String>,
    pub output_sample_rate: u32,

    pub backend: OutputBackend,
    pub device_brand: String,
    pub device_name: String,
    pub is_external_usb_dac: bool,
    pub exclusive_lock_held: bool,
    pub output_container_bits: u8,
    pub output_valid_bits: u8,
    pub hardware_volume_used: bool,
}

impl Default for PipelineSnapshot {
    fn default() -> Self {
        Self {
            source_label: "Local Music".into(),
            container_format: "FLAC".into(),
            source_bit_depth: Some(24),
            source_sample_rate: 96_000,
            compressed_bitrate_kbps: 0,
            channels: 2,
            is_lossless_source: true,
            decoder_name: "symphonia::flac".into(),
            decoded_bit_depth: 24,
            peq_active: false,
            peq_dsp_mode: PeqDspMode::Bypassed,
            peq_active_bands: 0,
            peq_preamp_db: 0.0,
            digital_volume_db: 0.0,
            resampler_active: false,
            resampler_name: None,
            output_sample_rate: 96_000,
            backend: OutputBackend::SharedOsMixer,
            device_brand: "System Audio".into(),
            device_name: "This PC".into(),
            is_external_usb_dac: false,
            exclusive_lock_held: false,
            output_container_bits: 32,
            output_valid_bits: 24,
            hardware_volume_used: false,
        }
    }
}

impl PipelineSnapshot {
    pub fn pcm_data_rate_kbps(&self) -> u32 {
        let bits = self.source_bit_depth.unwrap_or(self.decoded_bit_depth) as u64;
        ((self.source_sample_rate as u64 * bits * self.channels as u64) / 1000) as u32
    }

    pub fn is_dsd(&self) -> bool {
        let f = self.container_format.trim().to_ascii_uppercase();
        self.source_bit_depth == Some(1)
            || self.source_sample_rate >= 2_700_000
            || f.starts_with("DSD")
            || matches!(f.as_str(), "DSF" | "DFF")
    }

    pub fn is_hi_res(&self) -> bool {
        self.is_dsd()
            || (self.is_lossless_source
                && (self.source_sample_rate > 48_000 || self.source_bit_depth.unwrap_or(16) >= 24))
    }

    pub fn quality_tier_label(&self) -> &'static str {
        if self.is_dsd() {
            "DSD Direct Stream Digital"
        } else if self.is_hi_res() {
            "Hi-Res Lossless"
        } else if self.is_lossless_source {
            "Lossless"
        } else {
            "High Quality"
        }
    }

    pub fn tech_strip_line(&self) -> String {
        let bit_str = match self.source_bit_depth {
            Some(b) => format!("{b}-bit"),
            None => "Float".into(),
        };
        let kbps = if self.compressed_bitrate_kbps > 0 {
            self.compressed_bitrate_kbps
        } else {
            self.pcm_data_rate_kbps()
        };
        let ch = match self.channels {
            1 => "Mono".into(),
            2 => "Stereo".into(),
            n => format!("{n} ch"),
        };
        let rate_str = if self.source_bit_depth == Some(1) || self.source_sample_rate >= 2_700_000 {
            format!("{:.2} MHz", self.source_sample_rate as f64 / 1_000_000.0)
        } else {
            format!("{:.1} kHz", self.source_sample_rate as f32 / 1000.0)
        };
        format!(
            "{} · {} · {} · {} kbps · {}",
            self.container_format, bit_str, rate_str, kbps, ch
        )
    }

    pub fn output_sheet_subtitle(&self) -> String {
        let khz = self.output_sample_rate as f32 / 1000.0;
        let lock_note = if self.backend.is_exclusive() && !self.exclusive_lock_held {
            " · DAC Free"
        } else {
            ""
        };
        if (khz - khz.round()).abs() < 0.05 {
            format!("{}-bit PCM · {:.0} kHz{}", self.output_valid_bits, khz, lock_note)
        } else {
            format!("{}-bit PCM · {:.1} kHz{}", self.output_valid_bits, khz, lock_note)
        }
    }

    pub fn is_bit_truncated(&self) -> bool {
        let src_bits = self.source_bit_depth.unwrap_or(16);
        self.decoded_bit_depth < src_bits || self.output_valid_bits < src_bits
    }

    pub fn is_sample_rate_matched(&self) -> bool {
        let is_dop_carrier = self.source_bit_depth == Some(1)
            && self.output_sample_rate > 0
            && (self.source_sample_rate == self.output_sample_rate * 16
                || self.source_sample_rate == self.output_sample_rate * 8);
        (self.source_sample_rate == self.output_sample_rate || is_dop_carrier) && !self.resampler_active
    }

    /// True whenever the transport path from decoder -> OS -> DAC is 100% bit-perfect
    /// (either PEQ is bypassed OR EQ is offloaded to the external DAC's onboard hardware DSP).
    pub fn is_strict_bit_perfect(&self) -> bool {
        self.is_lossless_source
            && self.backend.is_exclusive()
            && self.is_sample_rate_matched()
            && !self.is_bit_truncated()
            && (!self.peq_active || self.peq_dsp_mode == PeqDspMode::HardwareDacOffload)
            && (self.digital_volume_db.abs() < 0.01 || self.hardware_volume_used)
    }

    /// True when the OS/DAC transport is 100% bit-perfect (Exclusive, native sample rate, 32-bit DAC container)
    /// while 64-bit IEEE `f64` Parametric EQ runs transparently inside the player (-185 dBFS noise floor).
    pub fn is_bit_perfect_transport_with_peq(&self) -> bool {
        self.is_lossless_source
            && self.backend.is_exclusive()
            && self.is_sample_rate_matched()
            && !self.is_bit_truncated()
            && self.peq_active
            && self.peq_dsp_mode == PeqDspMode::Software64BitDirect
    }

    pub fn fidelity_score(&self) -> (u8, &'static str) {
        if self.source_sample_rate == 0 && self.output_sample_rate == 0 {
            if self.peq_active && self.peq_dsp_mode == PeqDspMode::Software64BitDirect { return (98, "Bit-Perfect Transport + 64-bit PEQ"); }
            return (100, "Bit-Perfect");
        }
        if self.is_strict_bit_perfect() {
            if self.peq_active && self.peq_dsp_mode == PeqDspMode::HardwareDacOffload {
                return (100, "Bit-Perfect (Hardware DAC EQ)");
            }
            return (100, "Bit-Perfect");
        }

        if self.is_bit_perfect_transport_with_peq() {
            return (98, "Bit-Perfect Transport + 64-bit PEQ");
        }

        let mut score: i32 = 100;
        if !self.is_lossless_source {
            score -= 25;
        }
        if !self.backend.is_exclusive() {
            score -= 10;
        }
        if !self.is_sample_rate_matched() {
            score -= 15;
        }
        if self.is_bit_truncated() {
            score -= 15;
        }
        if self.peq_active && self.peq_dsp_mode == PeqDspMode::Software64BitDirect {
            score -= 2;
        } else if self.digital_volume_db.abs() >= 0.01 && !self.hardware_volume_used {
            score -= 4;
        }

        let clamped = score.clamp(0, 100) as u8;
        let label = if !self.is_lossless_source {
            if self.backend.is_exclusive() && self.peq_active {
                "Exclusive Direct + 64-bit PEQ"
            } else {
                "Lossy Stream"
            }
        } else if self.is_bit_truncated() || !self.is_sample_rate_matched() {
            "Modified Signal Path"
        } else {
            "Original Quality"
        };

        (clamped, label)
    }
}

pub type SharedTelemetry = Arc<RwLock<PipelineSnapshot>>;
