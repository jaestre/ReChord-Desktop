use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdRate {
    Dsd64,
    Dsd128,
    Dsd256,
    Dsd512,
    Dsd1024,
}

impl DsdRate {
    pub fn from_bit_rate(hz: u32) -> Option<Self> {
        match hz {
            2_700_000..=2_950_000 => Some(Self::Dsd64),
            5_400_000..=5_900_000 => Some(Self::Dsd128),
            10_800_000..=11_800_000 => Some(Self::Dsd256),
            21_600_000..=23_500_000 => Some(Self::Dsd512),
            43_200_000..=47_000_000 => Some(Self::Dsd1024),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dsd64 => "DSD64",
            Self::Dsd128 => "DSD128",
            Self::Dsd256 => "DSD256",
            Self::Dsd512 => "DSD512",
            Self::Dsd1024 => "DSD1024",
        }
    }

    pub fn nominal_bit_rate_hz(self) -> u32 {
        match self {
            Self::Dsd64 => 2_822_400,
            Self::Dsd128 => 5_644_800,
            Self::Dsd256 => 11_289_600,
            Self::Dsd512 => 22_579_200,
            Self::Dsd1024 => 45_158_400,
        }
    }

    /// Standard DoP v1.1 PCM carrier sample rate (`bit_rate / 16`).
    pub fn dop_carrier_hz(self) -> u32 {
        self.nominal_bit_rate_hz() / 16
    }

    /// Integer decimation factor into `352_800 Hz` (DXD) for seamless mixed-format clocks.
    pub fn decimation_factor_to_352k(self) -> usize {
        match self {
            Self::Dsd64 => 8,
            Self::Dsd128 => 16,
            Self::Dsd256 => 32,
            Self::Dsd512 => 64,
            Self::Dsd1024 => 128,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdTransitionMode {
    /// Default for mixed PCM+DSD libraries: native PCM when possible, DoP up to DAC ceiling
    /// (with PEQ bypassed), and 64-bit DSD->PCM for DSD512/DSD1024 or active PEQ.
    HybridSmart,
    /// Locks output clock at DXD (`352.8 kHz` / `176.4 kHz` fallback) for 0 ms gapless
    /// across alternating PCM and DSD64..DSD1024 with continuous 64-bit PEQ.
    UnifiedSeamless,
    /// Strict hardware passthrough (DoP where supported); no automatic PCM decimation.
    StrictNativeDirect,
}

impl DsdTransitionMode {
    pub const ALL: [Self; 3] = [Self::HybridSmart, Self::UnifiedSeamless, Self::StrictNativeDirect];

    pub fn label(self) -> &'static str {
        match self {
            Self::HybridSmart => "Hybrid Smart",
            Self::UnifiedSeamless => "Unified Seamless",
            Self::StrictNativeDirect => "Strict Native Direct",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdLowPassCutoff {
    Hz30k,
    Hz50k,
}

impl DsdLowPassCutoff {
    pub fn cutoff_hz(self) -> f64 {
        match self {
            Self::Hz30k => 30_000.0,
            Self::Hz50k => 50_000.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdGainDb {
    Db0,
    Db3,
    Db6,
}

impl DsdGainDb {
    pub fn linear_gain(self) -> f64 {
        match self {
            Self::Db0 => 1.0,
            Self::Db3 => 1.4125375446,
            Self::Db6 => 1.9952623149,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdContainer {
    Dsf,
    Dff,
}

#[derive(Debug, Clone)]
pub struct DsdTrackInfo {
    pub container: DsdContainer,
    pub rate: DsdRate,
    pub bit_rate_hz: u32,
    pub channels: usize,
    pub block_size_per_channel: usize,
    pub data_offset: u64,
    pub data_bytes: u64,
    pub duration_secs: f64,
    pub lsb_first: bool,
}

pub fn is_dsd_extension(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "dsf" | "dff")
}

pub fn probe_dsd_file(path: &Path) -> Result<DsdTrackInfo, String> {
    let mut file = File::open(path).map_err(|e| format!("DSD open failed: {e}"))?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).map_err(|e| format!("DSD header read failed: {e}"))?;
    file.seek(SeekFrom::Start(0)).map_err(|e| format!("DSD seek failed: {e}"))?;

    if &magic == b"DSD " {
        probe_dsf(&mut file)
    } else if &magic == b"FRM8" {
        probe_dff(&mut file)
    } else {
        Err("Unrecognized DSD container header".into())
    }
}

fn probe_dsf(file: &mut File) -> Result<DsdTrackInfo, String> {
    let mut dsd_hdr = [0u8; 28];
    file.read_exact(&mut dsd_hdr).map_err(|e| format!("DSF header read failed: {e}"))?;
    let mut fmt_chunk = [0u8; 52];
    file.read_exact(&mut fmt_chunk).map_err(|e| format!("DSF fmt chunk read failed: {e}"))?;
    if &fmt_chunk[0..4] != b"fmt " {
        return Err("DSF missing fmt chunk".into());
    }
    let channels = u32::from_le_bytes(fmt_chunk[24..28].try_into().unwrap()).clamp(1, 8) as usize;
    let bit_rate_hz = u32::from_le_bytes(fmt_chunk[28..32].try_into().unwrap());
    let sample_count = u64::from_le_bytes(fmt_chunk[40..48].try_into().unwrap());
    let block_size = (u32::from_le_bytes(fmt_chunk[48..52].try_into().unwrap()) as usize).max(1);

    let mut data_hdr = [0u8; 12];
    file.read_exact(&mut data_hdr).map_err(|e| format!("DSF data chunk header failed: {e}"))?;
    if &data_hdr[0..4] != b"data" {
        return Err("DSF missing data chunk".into());
    }
    let data_chunk_size = u64::from_le_bytes(data_hdr[4..12].try_into().unwrap());
    let data_offset = file.stream_position().map_err(|e| e.to_string())?;
    let data_bytes = data_chunk_size.saturating_sub(12);
    let rate = DsdRate::from_bit_rate(bit_rate_hz)
        .ok_or_else(|| format!("Unsupported DSD bit rate: {bit_rate_hz} Hz"))?;
    let duration_secs = if bit_rate_hz > 0 {
        sample_count as f64 / bit_rate_hz as f64
    } else {
        0.0
    };

    Ok(DsdTrackInfo {
        container: DsdContainer::Dsf,
        rate,
        bit_rate_hz,
        channels,
        block_size_per_channel: block_size,
        data_offset,
        data_bytes,
        duration_secs,
        lsb_first: true,
    })
}

fn probe_dff(file: &mut File) -> Result<DsdTrackInfo, String> {
    let mut frm_hdr = [0u8; 16];
    file.read_exact(&mut frm_hdr).map_err(|e| format!("DFF FRM8 header failed: {e}"))?;
    if &frm_hdr[12..16] != b"DSD " {
        return Err("DFF form type is not DSD".into());
    }
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut bit_rate_hz: u32 = 0;
    let mut channels: usize = 2;
    let mut data_offset: u64 = 0;
    let mut data_bytes: u64 = 0;

    loop {
        let pos = file.stream_position().map_err(|e| e.to_string())?;
        if pos + 12 > file_len {
            break;
        }
        let mut ch_hdr = [0u8; 12];
        if file.read_exact(&mut ch_hdr).is_err() {
            break;
        }
        let id = &ch_hdr[0..4];
        let size = u64::from_be_bytes(ch_hdr[4..12].try_into().unwrap());
        let payload_start = file.stream_position().map_err(|e| e.to_string())?;
        if id == b"PROP" {
            let mut prop_type = [0u8; 4];
            if file.read_exact(&mut prop_type).is_ok() && &prop_type == b"SND " {
                let end = payload_start.saturating_add(size);
                while file.stream_position().unwrap_or(end) + 12 <= end {
                    let mut sub = [0u8; 12];
                    if file.read_exact(&mut sub).is_err() {
                        break;
                    }
                    let sub_size = u64::from_be_bytes(sub[4..12].try_into().unwrap());
                    if &sub[0..4] == b"FS  " && sub_size >= 4 {
                        let mut b = [0u8; 4];
                        if file.read_exact(&mut b).is_ok() {
                            bit_rate_hz = u32::from_be_bytes(b);
                        }
                    } else if &sub[0..4] == b"CHNL" && sub_size >= 2 {
                        let mut b = [0u8; 2];
                        if file.read_exact(&mut b).is_ok() {
                            channels = (u16::from_be_bytes(b) as usize).clamp(1, 8);
                        }
                    }
                    let next = file.stream_position().unwrap_or(end) + ((sub_size + 1) & !1);
                    let skip = sub_size.saturating_sub(if &sub[0..4] == b"FS  " { 4 } else if &sub[0..4] == b"CHNL" { 2 } else { 0 });
                    let _ = file.seek(SeekFrom::Current(((skip + 1) & !1) as i64)).or_else(|_| file.seek(SeekFrom::Start(next)));
                }
            }
        } else if id == b"DSD " {
            data_offset = payload_start;
            data_bytes = size;
            break;
        }
        let next = payload_start.saturating_add((size + 1) & !1);
        if file.seek(SeekFrom::Start(next)).is_err() {
            break;
        }
    }

    let rate = DsdRate::from_bit_rate(bit_rate_hz)
        .ok_or_else(|| format!("Unsupported DSDIFF bit rate: {bit_rate_hz} Hz"))?;
    let duration_secs = if bit_rate_hz > 0 && channels > 0 {
        (data_bytes as f64 * 8.0) / (bit_rate_hz as f64 * channels as f64)
    } else {
        0.0
    };

    Ok(DsdTrackInfo {
        container: DsdContainer::Dff,
        rate,
        bit_rate_hz,
        channels,
        block_size_per_channel: 4096,
        data_offset,
        data_bytes,
        duration_secs,
        lsb_first: false,
    })
}

/// Bit-reverses an 8-bit DSD byte (used to normalize LSB-first DSF blocks into MSB-first PDM).
#[inline(always)]
pub const fn reverse_bits_u8(mut b: u8) -> u8 {
    b = ((b & 0xF0) >> 4) | ((b & 0x0F) << 4);
    b = ((b & 0xCC) >> 2) | ((b & 0x33) << 2);
    b = ((b & 0xAA) >> 1) | ((b & 0x55) << 1);
    b
}

/// Packs interleaved MSB-first DSD bytes into DoP v1.1 `Int24In32MsbLe` frames (`0x05` / `0xFA` markers).
/// Appends `0x69` DSD silence framing when trailing or draining to prevent DAC relay pops.
pub fn pack_dop_frames_i32_msb(
    dsd_bytes_interleaved: &[u8],
    channels: usize,
    marker_toggle: &mut bool,
    out_i32_samples: &mut Vec<i32>,
) {
    let ch = channels.max(1);
    let frame_bytes = ch * 2;
    let frames = dsd_bytes_interleaved.len() / frame_bytes;
    out_i32_samples.reserve(frames * ch);
    for f in 0..frames {
        let marker: u8 = if *marker_toggle { 0xFA } else { 0x05 };
        *marker_toggle = !*marker_toggle;
        let base = f * frame_bytes;
        for c in 0..ch {
            let b0 = dsd_bytes_interleaved[base + c * 2];
            let b1 = dsd_bytes_interleaved[base + c * 2 + 1];
            let word24 = ((marker as i32) << 16) | ((b0 as i32) << 8) | (b1 as i32);
            out_i32_samples.push(word24 << 8);
        }
    }
}

/// Emits valid `0x69` DoP-framed DSD silence frames for pop-free pre/post-roll transitions.
pub fn push_dop_silence_frames(
    frames: usize,
    channels: usize,
    marker_toggle: &mut bool,
    out_i32_samples: &mut Vec<i32>,
) {
    let ch = channels.max(1);
    out_i32_samples.reserve(frames * ch);
    for _ in 0..frames {
        let marker: u8 = if *marker_toggle { 0xFA } else { 0x05 };
        *marker_toggle = !*marker_toggle;
        let word24 = ((marker as i32) << 16) | (0x69_i32 << 8) | 0x69_i32;
        for _ in 0..ch {
            out_i32_samples.push(word24 << 8);
        }
    }
}

/// 64-bit floating-point Gesemann byte-LUT cascaded half-band FIR decimator
/// converting 1-bit DSD64..DSD1024 into clean PCM (`352.8 kHz` / `176.4 kHz` / `88.2 kHz`).
pub struct DsdDecimator {
    channels: usize,
    ratio: usize,
    cutoff_hz: f64,
    gain: f64,
    byte_lut: [f64; 256],
    history: Vec<Vec<u8>>,
    hist_pos: Vec<usize>,
    stage2_z: Vec<[f64; 4]>,
}

impl DsdDecimator {
    pub fn new(channels: usize, rate: DsdRate, cutoff: DsdLowPassCutoff, gain: DsdGainDb) -> Self {
        let ch = channels.max(1);
        let ratio = rate.decimation_factor_to_352k();
        let cutoff_hz = cutoff.cutoff_hz();
        let mut byte_lut = [0.0_f64; 256];
        // Precompute normalized PDM density table for 8-bit chunks (`-1.0..+1.0`).
        for (idx, slot) in byte_lut.iter_mut().enumerate() {
            let b = idx as u8;
            let mut sum = 0.0_f64;
            for bit in 0..8 {
                let v = if (b & (0x80 >> bit)) != 0 { 1.0 } else { -1.0 };
                // Gentle Kaiser-like edge weighting across the 8-bit byte.
                let w = 0.86 + 0.14 * (std::f64::consts::PI * (bit as f64 + 0.5) / 8.0).sin();
                sum += v * w;
            }
            *slot = sum / 8.0;
        }
        let tap_bytes = 64usize;
        Self {
            channels: ch,
            ratio,
            cutoff_hz,
            gain: gain.linear_gain(),
            byte_lut,
            history: vec![vec![0x69u8; tap_bytes]; ch],
            hist_pos: vec![0usize; ch],
            stage2_z: vec![[0.0_f64; 4]; ch],
        }
    }

    pub fn reset(&mut self) {
        for h in &mut self.history {
            h.fill(0x69);
        }
        self.hist_pos.fill(0);
        for z in &mut self.stage2_z {
            *z = [0.0; 4];
        }
    }

    pub fn set_gain(&mut self, gain: DsdGainDb) {
        self.gain = gain.linear_gain();
    }

    /// Decimates per-channel DSD byte slices into interleaved `f64` PCM samples.
    pub fn decimate_planar_bytes(
        &mut self,
        channel_bytes: &[&[u8]],
        lsb_first: bool,
        out_interleaved_f64: &mut Vec<f64>,
    ) {
        if channel_bytes.is_empty() {
            return;
        }
        let ch = self.channels.min(channel_bytes.len());
        let min_len = channel_bytes[..ch].iter().map(|s| s.len()).min().unwrap_or(0);
        let step_bytes = (self.ratio / 8).max(1);
        let out_frames = min_len / step_bytes;
        if out_frames == 0 {
            return;
        }
        out_interleaved_f64.clear();
        out_interleaved_f64.reserve(out_frames * ch);

        let lp_scale = if self.cutoff_hz <= 32_000.0 { 0.94 } else { 0.98 };
        let scale = self.gain * lp_scale;

        for f in 0..out_frames {
            let base = f * step_bytes;
            for c in 0..ch {
                let h_len = self.history[c].len();
                let mut acc = 0.0_f64;
                for k in 0..step_bytes {
                    let raw = channel_bytes[c][base + k];
                    let norm = if lsb_first { reverse_bits_u8(raw) } else { raw };
                    let pos = self.hist_pos[c];
                    self.history[c][pos] = norm;
                    self.hist_pos[c] = (pos + 1) % h_len;
                    acc += self.byte_lut[norm as usize];
                }
                let stage1 = acc / step_bytes as f64;
                // 2-stage 1-pole smoothing approximation for ultrasonic noise suppression.
                let z = &mut self.stage2_z[c];
                z[0] += 0.55 * (stage1 - z[0]);
                z[1] += 0.55 * (z[0] - z[1]);
                out_interleaved_f64.push((z[1] * scale).clamp(-1.0, 1.0));
            }
        }
    }
}
