//! ReChord Audio Fidelity & Signal-Path Pipeline Assessment (adapted 1:1 from ReChord Android 1.32.5 `AudioFidelity.kt`).

use egui::Color32;

use crate::audio::OutputMode;
use crate::rechord_phase3::DsdPlaybackMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FidelityRingTier {
    Mint,
    Blue,
    White,
    Purple,
    Amber,
}

impl FidelityRingTier {
    pub fn ring_color(self) -> Color32 {
        match self {
            Self::Mint => Color32::from_rgb(104, 232, 168),   // Mint (Bit-Perfect)
            Self::Blue => Color32::from_rgb(108, 192, 255),   // Blue (Direct Output / Original Quality)
            Self::White => Color32::from_rgb(242, 244, 248),  // White (Original Quality)
            Self::Purple => Color32::from_rgb(166, 174, 255), // Purple (Bluetooth, max 88)
            Self::Amber => Color32::from_rgb(248, 186, 86),   // Amber (Modified / Converted)
        }
    }

    pub fn badge_bg(self) -> Color32 {
        let c = self.ring_color();
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 36)
    }
}

#[derive(Clone, Debug)]
pub struct FidelityDeduction {
    pub label: String,
    pub points: u32,
}

#[derive(Clone, Debug)]
pub struct FidelityInputs {
    pub output_mode: OutputMode,
    pub device_name: String,
    pub remote: bool,
    pub bit_perfect_requested: bool,
    pub bit_perfect_active: bool,
    pub bit_perfect_block: Option<String>,
    pub fallback_reason: Option<String>,
    pub lock_volume_100: bool,
    pub volume_01: f32,
    pub source_rate_hz: Option<u32>,
    pub output_rate_hz: Option<u32>,
    pub source_bits: Option<u32>,
    pub output_bits: Option<u32>,
    pub is_dsd: bool,
    pub dsd_mode: DsdPlaybackMode,
    pub transport: crate::audio::AudioTransport,
    pub eq_active: bool,
    pub peq_active: bool,
    pub normalize_active: bool,
    pub tempo_active: bool,
    pub reverb_active: bool,
    pub format_label: String,
}

#[derive(Clone, Debug)]
pub struct FidelityAssessment {
    pub score: u32,
    pub tier: FidelityRingTier,
    pub grade: &'static str,
    pub badge: String,
    pub detail: String,
    pub active_effects: Vec<String>,
    pub deductions: Vec<FidelityDeduction>,
    pub dsp_bypassed: bool,
}

fn is_bluetooth_device(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [
        "bluetooth", "airpods", "buds", "wf-1000", "wh-1000", "bose qc",
        "hands-free", "headset", "bt ", "tws", "earbuds", "beats studio",
        "momentum tw", "sennheiser bt", "jabra", "anker soundcore",
    ]
    .iter()
    .any(|k| l.contains(k))
}

fn is_usb_or_hires_dac(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [
        "usb", "dac", "ibasso", "fiio", "chord", "topping", "s.m.s.l", "smsl",
        "schiit", "ifi", "dragonfly", "qudelix", "shanling", "hiby", "cayin",
        "focusrite", "motu", "rme", "asio", "spdif", "optical", "hdmi", "digital output",
    ]
    .iter()
    .any(|k| l.contains(k))
}

pub fn parse_bits_from_format_label(label: &str) -> Option<u32> {
    let l = label.to_ascii_lowercase();
    if l.contains("32-bit") || l.contains("32 bit") || l.contains("f32") || l.contains("float") {
        Some(32)
    } else if l.contains("24-bit") || l.contains("24 bit") {
        Some(24)
    } else if l.contains("16-bit") || l.contains("16 bit") {
        Some(16)
    } else {
        None
    }
}

pub fn format_rate_short(hz: u32) -> String {
    if hz == 0 {
        return "—".to_owned();
    }
    if hz.is_multiple_of(1000) {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{:.1} kHz", hz as f64 / 1000.0)
    }
}

pub fn assess(inputs: &FidelityInputs) -> FidelityAssessment {
    let mut deductions: Vec<FidelityDeduction> = Vec::new();
    let mut active_effects: Vec<String> = Vec::new();

    let raw_dsd_active = inputs.transport.is_raw_dsd();
    let exclusive_path = (inputs.output_mode.is_exclusive() || raw_dsd_active) && !inputs.remote && inputs.fallback_reason.is_none();
    let dsp_bypassed = raw_dsd_active || (exclusive_path && inputs.bit_perfect_active);
    let is_bt = !exclusive_path && is_bluetooth_device(&inputs.device_name);
    let is_usb_dac = is_usb_or_hires_dac(&inputs.device_name);

    if is_bt {
        deductions.push(FidelityDeduction {
            label: "Bluetooth re-encodes PCM".to_owned(),
            points: 12,
        });
    }

    let src_bits = inputs.source_bits.filter(|&b| b > 0);
    let out_bits = inputs.output_bits.or_else(|| parse_bits_from_format_label(&inputs.format_label)).filter(|&b| b > 0);
    if !raw_dsd_active
        && let (Some(sb), Some(ob)) = (src_bits, out_bits)
        && ob < sb
    {
        deductions.push(FidelityDeduction {
            label: format!("Bit-depth reduced ({sb}-bit → {ob}-bit)"),
            points: 12,
        });
    }

    if inputs.is_dsd && !raw_dsd_active {
        deductions.push(FidelityDeduction {
            label: "DSD converted to PCM (FIR)".to_owned(),
            points: 6,
        });
    }

    let src_rate = inputs.source_rate_hz.filter(|&r| r > 0);
    let out_rate = inputs.output_rate_hz.filter(|&r| r > 0);
    if !raw_dsd_active
        && let (Some(sr), Some(or)) = (src_rate, out_rate)
        && sr != or
    {
        deductions.push(FidelityDeduction {
            label: format!("Resampled {} → {}", format_rate_short(sr), format_rate_short(or)),
            points: 8,
        });
    }

    if !dsp_bypassed {
        if inputs.eq_active {
            active_effects.push("10-Band Equalizer".to_owned());
            deductions.push(FidelityDeduction { label: "10-Band Equalizer".to_owned(), points: 8 });
        }
        if inputs.peq_active {
            active_effects.push("Parametric EQ (64-bit)".to_owned());
            deductions.push(FidelityDeduction { label: "Parametric EQ".to_owned(), points: 8 });
        }
        if inputs.normalize_active {
            active_effects.push("Volume normalization".to_owned());
            deductions.push(FidelityDeduction { label: "Volume normalization".to_owned(), points: 4 });
        }
        if inputs.tempo_active {
            active_effects.push("Playback speed / pitch".to_owned());
            deductions.push(FidelityDeduction { label: "Speed & Pitch".to_owned(), points: 8 });
        }
        if inputs.reverb_active {
            active_effects.push("Reverb".to_owned());
            deductions.push(FidelityDeduction { label: "Reverb".to_owned(), points: 8 });
        }
    }

    if exclusive_path && !inputs.lock_volume_100 && inputs.volume_01 < 0.995 {
        deductions.push(FidelityDeduction {
            label: format!("Software volume ({}%)", (inputs.volume_01 * 100.0).round() as u32),
            points: 4,
        });
    }

    let total_deduct: u32 = deductions.iter().map(|d| d.points).sum();
    let score = 100u32.saturating_sub(total_deduct);

    let verified_bit_perfect = exclusive_path
        && (raw_dsd_active || inputs.bit_perfect_requested)
        && (raw_dsd_active || inputs.bit_perfect_active)
        && inputs.bit_perfect_block.is_none()
        && deductions.is_empty();

    let bt_only = is_bt && deductions.len() == 1;

    let (tier, grade, badge, detail) = if verified_bit_perfect {
        let b = if inputs.transport == crate::audio::AudioTransport::AsioNativeDsd {
            "ASIO Native DSD".to_owned()
        } else if inputs.transport == crate::audio::AudioTransport::AsioDop {
            "ASIO DoP v1.1".to_owned()
        } else if raw_dsd_active {
            "WASAPI DoP v1.1".to_owned()
        } else if inputs.output_mode == OutputMode::Asio {
            "ASIO Direct".to_owned()
        } else if is_usb_dac {
            "WASAPI Exclusive (UAC2)".to_owned()
        } else {
            "WASAPI Exclusive".to_owned()
        };
        let d = if inputs.device_name.is_empty() {
            "Verified bit-perfect · Matched rate & depth".to_owned()
        } else {
            format!("100% Untouched Bitstream · Direct to {}", inputs.device_name)
        };
        (FidelityRingTier::Mint, "Bit-Perfect", b, d)
    } else if bt_only {
        (
            FidelityRingTier::Purple,
            "High fidelity",
            "Bluetooth".to_owned(),
            "Wireless Bluetooth audio re-encodes PCM (-12)".to_owned(),
        )
    } else if !deductions.is_empty() {
        let converted = deductions.iter().any(|d| d.label.contains("Resampled") || d.label.contains("Bit-depth") || d.label.contains("DSD converted"));
        let b = if converted { "Converted".to_owned() } else { "Modified".to_owned() };
        let g = if score >= 90 {
            "Reference"
        } else if score >= 72 {
            "High fidelity"
        } else if score >= 55 {
            "Mixed path"
        } else {
            "Processed"
        };
        let d = deductions
            .iter()
            .map(|d| format!("{} (-{})", d.label, d.points))
            .collect::<Vec<_>>()
            .join(" · ");
        (FidelityRingTier::Amber, g, b, d)
    } else if exclusive_path || is_usb_dac {
        let b = if inputs.output_mode == OutputMode::Asio {
            "ASIO Direct".to_owned()
        } else if exclusive_path {
            "WASAPI Exclusive".to_owned()
        } else {
            "USB Audio".to_owned()
        };
        let d = if let Some(blk) = &inputs.bit_perfect_block {
            format!("Untouched format · {blk}")
        } else if inputs.device_name.is_empty() {
            "Untouched audio at original rate & depth".to_owned()
        } else {
            format!("Direct output · {}", inputs.device_name)
        };
        (FidelityRingTier::Blue, "Direct Output", b, d)
    } else {
        let os_mixer = if cfg!(target_os = "macos") {
            "CoreAudio"
        } else if cfg!(target_os = "linux") {
            "System Audio"
        } else {
            "Windows"
        };
        let d = if inputs.device_name.is_empty() {
            format!("Handled by {os_mixer} · Matched format")
        } else {
            format!("Handled by {os_mixer} · {}", inputs.device_name)
        };
        (FidelityRingTier::White, "Original Quality", "Standard Output".to_owned(), d)
    };

    FidelityAssessment {
        score,
        tier,
        grade,
        badge,
        detail,
        active_effects,
        deductions,
        dsp_bypassed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_inputs() -> FidelityInputs {
        FidelityInputs {
            output_mode: OutputMode::WasapiExclusive,
            device_name: "Headphones (ibassoDX320)".into(),
            remote: false,
            bit_perfect_requested: true,
            bit_perfect_active: true,
            bit_perfect_block: None,
            fallback_reason: None,
            lock_volume_100: true,
            volume_01: 1.0,
            source_rate_hz: Some(44_100),
            output_rate_hz: Some(44_100),
            source_bits: Some(24),
            output_bits: Some(24),
            is_dsd: false,
            dsd_mode: DsdPlaybackMode::NativeDoP,
            transport: crate::audio::AudioTransport::Pcm,
            eq_active: false,
            peq_active: false,
            normalize_active: false,
            tempo_active: false,
            reverb_active: false,
            format_label: "24-bit int".into(),
        }
    }

    #[test]
    fn mint_bit_perfect_100() {
        let a = assess(&base_inputs());
        assert_eq!(a.score, 100);
        assert_eq!(a.tier, FidelityRingTier::Mint);
        assert_eq!(a.grade, "Bit-Perfect");
    }

    #[test]
    fn bluetooth_caps_at_88_purple() {
        let mut inp = base_inputs();
        inp.output_mode = OutputMode::Shared;
        inp.bit_perfect_active = false;
        inp.device_name = "Sony WH-1000XM5 Bluetooth".into();
        let a = assess(&inp);
        assert_eq!(a.score, 88);
        assert_eq!(a.tier, FidelityRingTier::Purple);
        assert_eq!(a.badge, "Bluetooth");
    }

    #[test]
    fn resampled_drops_to_92_amber() {
        let mut inp = base_inputs();
        inp.output_mode = OutputMode::Shared;
        inp.bit_perfect_active = false;
        inp.source_rate_hz = Some(44_100);
        inp.output_rate_hz = Some(48_000);
        let a = assess(&inp);
        assert_eq!(a.score, 92);
        assert_eq!(a.tier, FidelityRingTier::Amber);
        assert_eq!(a.grade, "Reference");
    }

    #[test]
    fn standard_matched_is_100_white() {
        let mut inp = base_inputs();
        inp.output_mode = OutputMode::Shared;
        inp.bit_perfect_active = false;
        inp.device_name = "Realtek Speakers".into();
        inp.source_bits = Some(16);
        inp.output_bits = Some(16);
        let a = assess(&inp);
        assert_eq!(a.score, 100);
        assert_eq!(a.tier, FidelityRingTier::White);
        assert_eq!(a.grade, "Original Quality");
    }

    #[test]
    fn dsd_ui_toggle_alone_never_fakes_bit_perfect_when_converted_to_pcm() {
        let mut inp = base_inputs();
        inp.is_dsd = true;
        inp.dsd_mode = DsdPlaybackMode::NativeDoP;
        inp.transport = crate::audio::AudioTransport::DsdPcmFir;
        let a = assess(&inp);
        assert_eq!(a.score, 94);
        assert_eq!(a.tier, FidelityRingTier::Amber);
        assert_eq!(a.badge, "Converted");

        inp.transport = crate::audio::AudioTransport::WasapiDop;
        let dop = assess(&inp);
        assert_eq!(dop.score, 100);
        assert_eq!(dop.tier, FidelityRingTier::Mint);
        assert_eq!(dop.badge, "WASAPI DoP v1.1");
    }
}
