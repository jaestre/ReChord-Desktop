//! Native audio output & external USB DAC brand/model detector.
//!
//! ZERO external shell / ZERO subprocess calls:
//! - On Windows, queries `wasapi::DeviceEnumerator` + `Device::get_interface_friendlyname()`
//!   and `Device::get_friendlyname()` directly via Windows Audio COM APIs.
//! - Identifies 40+ audiophile DAC brands (iBasso, Fosi Audio, Shanling, FiiO, Topping,
//!   Moondrop, iFi Audio, S.M.S.L, Questyle, Chord, Schiit, Hidizs, Qudelix, YULINGLONG, etc.)
//!   and probes exact hardware-supported exclusive sample rates without opening the stream.

use crate::audio::peq::{FilterType, PeqBand};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExclusiveTimingPreference {
    PollingExclusive,
    EventsExclusive,
}

#[derive(Debug, Clone)]
pub struct AudioOutputDevice {
    pub id: String,
    pub friendly_name: String,
    pub adapter_name: String,
    pub brand: String,
    pub model: String,
    pub display_label: String,
    pub is_external_usb_dac: bool,
    pub is_default: bool,
    pub supported_rates_hz: Vec<u32>,
    pub max_bit_depth: u8,
    pub timing_preference: ExclusiveTimingPreference,
    pub hardware_profile: DacHardwareProfile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DacChipFamily {
    EssSabreReference,
    CirrusLogicMasterHifi,
    AkmVelvetSound,
    BurrBrownAdvancedSegment,
    RohmBD34301,
    QualcommSnapdragon,
    GenericUsbAudio,
}

#[derive(Debug, Clone)]
pub struct DacHardwareProfile {
    pub chip_family: DacChipFamily,
    pub recommended_eq_title: String,
    pub recommended_bands: Vec<PeqBand>,
    pub supports_onboard_hardware_peq: bool,
}

impl Default for DacHardwareProfile {
    fn default() -> Self { Self::from_brand_and_model("System Audio", "This PC", false) }
}

fn band(filter_type: FilterType, freq_hz: f64, gain_db: f64, q: f64) -> PeqBand {
    PeqBand { enabled: true, filter_type, freq_hz, gain_db, q }
}

impl DacHardwareProfile {
    /// Maps a detected make/model onto a chip family and a conservative
    /// fine-tune EQ. Unknown devices get a neutral profile.
    pub fn from_brand_and_model(brand: &str, model: &str, is_external: bool) -> Self {
        let hay = format!("{} {}", brand.to_ascii_lowercase(), model.to_ascii_lowercase());
        let chip_family = if hay.contains("fiio") || hay.contains("ka17") || hay.contains("qudelix") || hay.contains("ess") {
            DacChipFamily::EssSabreReference
        } else if hay.contains("ibasso") || hay.contains("dc07") || hay.contains("moondrop") || hay.contains("cirrus") {
            DacChipFamily::CirrusLogicMasterHifi
        } else if hay.contains("akm") || hay.contains("topping") || hay.contains("shanling") || hay.contains("onix") {
            DacChipFamily::AkmVelvetSound
        } else if hay.contains("fosi") || hay.contains("burr") || hay.contains("smsl") || hay.contains("schiit") {
            DacChipFamily::BurrBrownAdvancedSegment
        } else if hay.contains("rohm") {
            DacChipFamily::RohmBD34301
        } else if hay.contains("qualcomm") || hay.contains("snapdragon") {
            DacChipFamily::QualcommSnapdragon
        } else {
            DacChipFamily::GenericUsbAudio
        };
        let supports_onboard_hardware_peq = is_external
            && (hay.contains("ka17") || hay.contains("qudelix") || hay.contains("5k") || hay.contains("ibasso"));
        let recommended_eq_title = if is_external && !model.trim().is_empty() {
            format!("{} {}", brand.trim(), model.trim()).trim().to_string() + " Fine-Tune"
        } else {
            "System Output Fine-Tune".to_string()
        };
        let recommended_bands = match chip_family {
            DacChipFamily::EssSabreReference => vec![
                band(FilterType::LowShelf, 80.0, 0.8, 0.70),
                band(FilterType::Peaking, 1_200.0, -0.7, 1.20),
                band(FilterType::Peaking, 3_000.0, 0.9, 1.10),
                band(FilterType::Peaking, 6_500.0, -0.6, 1.40),
                band(FilterType::HighShelf, 10_000.0, 0.5, 0.70),
            ],
            DacChipFamily::CirrusLogicMasterHifi => vec![
                band(FilterType::LowShelf, 60.0, 0.6, 0.70),
                band(FilterType::Peaking, 900.0, -0.5, 1.20),
                band(FilterType::Peaking, 2_500.0, 0.7, 1.10),
                band(FilterType::HighShelf, 9_000.0, 0.4, 0.70),
            ],
            DacChipFamily::AkmVelvetSound => vec![
                band(FilterType::LowShelf, 90.0, 0.7, 0.70),
                band(FilterType::Peaking, 1_500.0, -0.6, 1.30),
                band(FilterType::Peaking, 4_000.0, 0.8, 1.00),
                band(FilterType::HighShelf, 11_000.0, 0.5, 0.70),
            ],
            DacChipFamily::BurrBrownAdvancedSegment => vec![
                band(FilterType::LowShelf, 70.0, 0.5, 0.70),
                band(FilterType::Peaking, 1_000.0, -0.4, 1.20),
                band(FilterType::Peaking, 3_500.0, 0.6, 1.10),
                band(FilterType::HighShelf, 9_500.0, 0.4, 0.70),
            ],
            DacChipFamily::RohmBD34301 => vec![
                band(FilterType::LowShelf, 80.0, 0.5, 0.70),
                band(FilterType::Peaking, 1_800.0, -0.5, 1.20),
                band(FilterType::Peaking, 5_000.0, 0.6, 1.10),
            ],
            DacChipFamily::QualcommSnapdragon => vec![
                band(FilterType::LowShelf, 90.0, 0.4, 0.70),
                band(FilterType::Peaking, 2_000.0, -0.4, 1.20),
                band(FilterType::HighShelf, 8_000.0, 0.4, 0.70),
            ],
            DacChipFamily::GenericUsbAudio => vec![
                band(FilterType::Peaking, 1_000.0, 0.0, 1.41),
                band(FilterType::Peaking, 3_000.0, 0.0, 1.41),
                band(FilterType::Peaking, 8_000.0, 0.0, 1.41),
            ],
        };
        Self { chip_family, recommended_eq_title, recommended_bands, supports_onboard_hardware_peq }
    }
}

/// Pulls the concrete model out of "(Brand Model)" style endpoint names.
pub fn extract_specific_model_name(adapter_name: &str, friendly_name: &str, brand: &str) -> String {
    let inner = friendly_name
        .split('(')
        .nth(1)
        .and_then(|s| s.split(')').next())
        .unwrap_or("")
        .trim();
    let candidate = if inner.is_empty() { adapter_name.trim() } else { inner };
    if candidate.to_ascii_lowercase().starts_with(&brand.to_ascii_lowercase()) {
        candidate.to_string()
    } else {
        format!("{} {}", brand.trim(), candidate).trim().to_string()
    }
}

const KNOWN_DAC_BRANDS: &[(&str, &str)] = &[
    ("ibasso", "iBasso"),
    ("fosi", "Fosi Audio"),
    ("shanling", "Shanling"),
    ("onix", "Shanling / ONIX"),
    ("fiio", "FiiO"),
    ("jadeaudio", "FiiO / JadeAudio"),
    ("topping", "Topping"),
    ("moondrop", "Moondrop"),
    ("smsl", "S.M.S.L"),
    ("s.m.s.l", "S.M.S.L"),
    ("ifi ", "iFi Audio"),
    ("ifi-", "iFi Audio"),
    ("zen dac", "iFi Audio"),
    ("hip-dac", "iFi Audio"),
    ("questyle", "Questyle"),
    ("chord", "Chord Electronics"),
    ("mojo", "Chord Electronics"),
    ("schiit", "Schiit Audio"),
    ("hidizs", "Hidizs"),
    ("tanchjim", "Tanchjim"),
    ("cayin", "Cayin"),
    ("hiby", "HiBy"),
    ("astell", "Astell&Kern"),
    ("lotoo", "Lotoo"),
    ("qudelix", "Qudelix"),
    ("tempotec", "TempoTec"),
    ("jcally", "JCALLY"),
    ("ddhifi", "ddHiFi"),
    ("xduoo", "xDuoo"),
    ("gustard", "Gustard"),
    ("denafrips", "Denafrips"),
    ("rme ", "RME Audio"),
    ("focusrite", "Focusrite"),
    ("motu", "MOTU"),
    ("audient", "Audient"),
    ("yulinglong", "YULINGLONG"),
    ("truthear", "Truthear"),
    ("shio", "Truthear"),
    ("colorfly", "Colorfly"),
    ("dunu", "DUNU"),
    ("kz ", "KZ Audio"),
    ("apple usb-c", "Apple"),
    ("cx31993", "Conexant UAC2"),
    ("alc5686", "Realtek USB DAC"),
    ("cs43131", "Cirrus Logic UAC2"),
    ("es9281", "ESS Sabre UAC2"),
    ("savitech", "Savitech UAC2"),
    ("comtrue", "Comtrue UAC2"),
    ("xmos", "XMOS UAC2"),
    ("thesycon", "Thesycon UAC2"),
];

const INTERNAL_KEYWORDS: &[&str] = &[
    "realtek(r) audio",
    "realtek high definition",
    "intel(r) display audio",
    "nvidia high definition",
    "amd high definition",
    "high definition audio device",
    "steam streaming",
    "vb-audio",
    "virtual desktop",
    "oculus virtual",
    "bluetooth",
    "hands-free",
];

pub fn classify_audio_device(adapter_name: &str, friendly_name: &str) -> (String, String, bool) {
    let combined = format!("{} {}", adapter_name, friendly_name);
    let lower = combined.to_ascii_lowercase();

    for &(needle, canonical_brand) in KNOWN_DAC_BRANDS {
        if lower.contains(needle) {
            let model = extract_specific_model_name(adapter_name, friendly_name, canonical_brand);
            return (canonical_brand.to_string(), model, true);
        }
    }

    let looks_usb = lower.contains("usb")
        || lower.contains("dac")
        || lower.contains("uac2")
        || lower.contains("hi-res")
        || lower.contains("dongle");
    let looks_internal = INTERNAL_KEYWORDS.iter().any(|k| lower.contains(k));

    if looks_usb && !looks_internal {
        return ("USB Audio".to_string(), adapter_name.trim().to_string(), true);
    }

    let fallback_brand = if lower.contains("realtek") {
        "Realtek"
    } else if lower.contains("nvidia") {
        "NVIDIA"
    } else if lower.contains("intel") {
        "Intel"
    } else if lower.contains("amd") {
        "AMD"
    } else {
        "System Audio"
    };

    (
        fallback_brand.to_string(),
        adapter_name.trim().to_string(),
        false,
    )
}

fn clean_model_name(adapter_name: &str, brand: &str) -> String {
    let trimmed = adapter_name.trim();
    if trimmed.is_empty() {
        brand.to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn format_display_label(brand: &str, model: &str, is_external_usb_dac: bool) -> String {
    if !is_external_usb_dac {
        return model.to_string();
    }
    let lower_model = model.to_ascii_lowercase();
    let lower_brand = brand.to_ascii_lowercase();
    if lower_model.starts_with("usb") {
        model.to_string()
    } else if lower_model.contains(&lower_brand) {
        format!("USB Audio - {model}")
    } else {
        format!("USB Audio - {brand} {model}")
    }
}

pub const STANDARD_PCM_RATES: &[u32] = &[
    44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000,
];

#[cfg(windows)]
pub fn enumerate_output_devices() -> Vec<AudioOutputDevice> {
    use wasapi::{initialize_mta, DeviceEnumerator, Direction};

    let _ = initialize_mta();
    let Ok(enumerator) = DeviceEnumerator::new() else {
        return Vec::new();
    };

    let default_id = enumerator
        .get_default_device(Direction::Render)
        .ok()
        .and_then(|d| d.get_id().ok())
        .unwrap_or_default();

    let Ok(collection) = enumerator.get_device_collection(Direction::Render) else {
        return Vec::new();
    };

    let count = collection.get_nbr_devices().unwrap_or(0);
    let mut devices = Vec::with_capacity(count as usize);

    for idx in 0..count {
        let Ok(dev) = collection.get_device_at_index(idx) else {
            continue;
        };
        let id = dev.get_id().unwrap_or_default();
        let friendly_name = dev
            .get_friendlyname()
            .unwrap_or_else(|_| "Audio Endpoint".into());
        let adapter_name = dev
            .get_interface_friendlyname()
            .unwrap_or_else(|_| friendly_name.clone());

        let (brand, model, is_external_usb_dac) =
            classify_audio_device(&adapter_name, &friendly_name);
        let display_label = format_display_label(&brand, &model, is_external_usb_dac);

        let (supported_rates_hz, max_bit_depth) = dev
            .get_iaudioclient()
            .map(|client| probe_exclusive_capabilities(&client))
            .unwrap_or_else(|_| (vec![44_100, 48_000], 16));

        let timing_preference = if is_external_usb_dac {
            ExclusiveTimingPreference::PollingExclusive
        } else {
            ExclusiveTimingPreference::EventsExclusive
        };

        let hardware_profile = DacHardwareProfile::from_brand_and_model(&brand, &model, is_external_usb_dac);
        devices.push(AudioOutputDevice {
            is_default: id == default_id,
            id,
            friendly_name,
            adapter_name,
            brand,
            model,
            display_label,
            is_external_usb_dac,
            supported_rates_hz,
            max_bit_depth,
            timing_preference,
            hardware_profile,
        });
    }

    devices.sort_by(|a, b| {
        b.is_external_usb_dac
            .cmp(&a.is_external_usb_dac)
            .then_with(|| b.is_default.cmp(&a.is_default))
            .then_with(|| a.display_label.cmp(&b.display_label))
    });

    devices
}

#[cfg(windows)]
fn probe_exclusive_capabilities(client: &wasapi::AudioClient) -> (Vec<u32>, u8) {
    use wasapi::{SampleType, WaveFormat};

    let mut supported_rates = Vec::new();
    let mut max_bits: u8 = 16;

    for &rate in STANDARD_PCM_RATES {
        let candidates: &[(usize, usize, u8)] = &[
            (32, 32, 32),
            (32, 24, 24),
            (24, 24, 24),
            (16, 16, 16),
        ];

        for &(store, valid, reported_bits) in candidates {
            let wf = WaveFormat::new(store, valid, SampleType::Int, rate as usize, 2, None);
            if client.is_supported_exclusive_with_quirks(&wf).is_ok() {
                supported_rates.push(rate);
                if reported_bits > max_bits {
                    max_bits = reported_bits;
                }
                break;
            }
        }
    }

    if supported_rates.is_empty() {
        supported_rates.extend_from_slice(&[44_100, 48_000]);
    }
    (supported_rates, max_bits)
}

#[cfg(not(windows))]
pub fn enumerate_output_devices() -> Vec<AudioOutputDevice> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.name().ok()).unwrap_or_default();
    let mut devices = Vec::new();
    if let Ok(iter) = host.output_devices() {
        for (idx, dev) in iter.enumerate() {
            let Ok(name) = dev.name() else { continue };
            let (brand, model, is_usb_dac) = classify_audio_device(&name, &name);
            let is_default = !default_name.is_empty() && name == default_name;
            let cfg = dev.default_output_config().ok();
            let def_sr = cfg.as_ref().map(|c| c.sample_rate().0).unwrap_or(48_000);
            let mut rates = vec![44_100, 48_000, 88_200, 96_000];
            if is_usb_dac {
                rates.extend_from_slice(&[176_400, 192_000, 384_000]);
            }
            if !rates.contains(&def_sr) {
                rates.push(def_sr);
            }
            rates.sort_unstable();
            rates.dedup();
            let max_bits = match cfg.as_ref().map(|c| c.sample_format()) {
                Some(cpal::SampleFormat::F32) | Some(cpal::SampleFormat::I32) => 32,
                Some(cpal::SampleFormat::I16) => 16,
                _ => 24,
            };
            devices.push(AudioOutputDevice {
                id: format!("coreaudio::{idx}::{name}"),
                friendly_name: name.clone(),
                adapter_name: name,
                brand,
                model,
                display_label: format_display_label(&brand, &model, is_usb_dac),
                is_external_usb_dac: is_usb_dac,
                is_default,
                supported_rates_hz: rates,
                max_bit_depth: max_bits,
                timing_preference: if is_usb_dac {
                    ExclusiveTimingPreference::PollingExclusive
                } else {
                    ExclusiveTimingPreference::EventsExclusive
                },
                hardware_profile: DacHardwareProfile::default(),
            });
            if let Some(last) = devices.last_mut() {
                last.display_label = format_display_label(&last.brand, &last.model, last.is_external_usb_dac);
            }
        }
    }
    if !devices.is_empty() {
        return devices;
    }
    vec![
        AudioOutputDevice {
            id: "mock-ibasso-dc07pro".into(),
            friendly_name: "Speakers (iBasso DC07 Pro)".into(),
            adapter_name: "iBasso DC07 Pro".into(),
            brand: "iBasso".into(),
            model: "DC07 Pro".into(),
            display_label: "USB Audio - iBasso DC07 Pro".into(),
            is_external_usb_dac: true,
            is_default: false,
            supported_rates_hz: vec![44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 384_000],
            max_bit_depth: 32,
            timing_preference: ExclusiveTimingPreference::PollingExclusive,
            hardware_profile: DacHardwareProfile::default(),
        },
        AudioOutputDevice {
            id: "mock-fosi-ds2".into(),
            friendly_name: "Speakers (Fosi Audio DS2)".into(),
            adapter_name: "Fosi Audio DS2".into(),
            brand: "Fosi Audio".into(),
            model: "DS2".into(),
            display_label: "USB Audio - Fosi Audio DS2".into(),
            is_external_usb_dac: true,
            is_default: false,
            supported_rates_hz: vec![44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 384_000],
            max_bit_depth: 32,
            timing_preference: ExclusiveTimingPreference::PollingExclusive,
            hardware_profile: DacHardwareProfile::default(),
        },
        AudioOutputDevice {
            id: "mock-system-pc".into(),
            friendly_name: "This PC (Realtek(R) Audio)".into(),
            adapter_name: "Realtek(R) Audio".into(),
            brand: "Realtek".into(),
            model: "This PC".into(),
            display_label: "This PC".into(),
            is_external_usb_dac: false,
            is_default: true,
            supported_rates_hz: vec![44_100, 48_000, 96_000],
            max_bit_depth: 24,
            timing_preference: ExclusiveTimingPreference::EventsExclusive,
            hardware_profile: DacHardwareProfile::default(),
        },
    ]
}
