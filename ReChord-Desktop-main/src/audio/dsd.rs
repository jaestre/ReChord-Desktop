use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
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
    /// Supports both 44.1 kHz-family (2.8224..45.1584 MHz) and 48 kHz-family (3.072..49.152 MHz) DSD.
    pub fn from_bit_rate(hz: u32) -> Option<Self> {
        match hz {
            2_700_000..=3_200_000 => Some(Self::Dsd64),
            5_400_000..=6_300_000 => Some(Self::Dsd128),
            10_800_000..=12_600_000 => Some(Self::Dsd256),
            21_600_000..=25_200_000 => Some(Self::Dsd512),
            43_200_000..=50_400_000 => Some(Self::Dsd1024),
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

    pub fn multiplier_x64(self) -> u32 {
        match self {
            Self::Dsd64 => 1,
            Self::Dsd128 => 2,
            Self::Dsd256 => 4,
            Self::Dsd512 => 8,
            Self::Dsd1024 => 16,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DsdTransitionMode {
    HybridSmart,
    UnifiedSeamless,
    StrictNativeDirect,
}

impl Default for DsdTransitionMode {
    fn default() -> Self {
        Self::HybridSmart
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DsdLowPassCutoff {
    Hz30k,
    Hz50k,
}

impl Default for DsdLowPassCutoff {
    fn default() -> Self {
        Self::Hz30k
    }
}

impl DsdLowPassCutoff {
    pub const ALL: [Self; 2] = [Self::Hz30k, Self::Hz50k];
    pub fn label(self) -> &'static str {
        match self {
            Self::Hz30k => "30 kHz",
            Self::Hz50k => "50 kHz",
        }
    }
    pub fn cutoff_hz(self) -> f64 {
        match self {
            Self::Hz30k => 30_000.0,
            Self::Hz50k => 50_000.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DsdGainDb {
    Db0,
    Db3,
    Db6,
}

impl Default for DsdGainDb {
    fn default() -> Self {
        Self::Db6
    }
}

impl DsdGainDb {
    pub const ALL: [Self; 3] = [Self::Db0, Self::Db3, Self::Db6];
    pub fn label(self) -> &'static str {
        match self {
            Self::Db0 => "0 dB",
            Self::Db3 => "+3 dB",
            Self::Db6 => "+6 dB",
        }
    }
    pub fn linear_gain(self) -> f64 {
        match self {
            Self::Db0 => 1.0,
            Self::Db3 => 1.4125375446,
            Self::Db6 => 1.9952623149,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DsdPlaybackConfig {
    pub mode: DsdTransitionMode,
    pub cutoff: DsdLowPassCutoff,
    pub gain: DsdGainDb,
    pub headroom_3db: bool,
}

impl Default for DsdPlaybackConfig {
    fn default() -> Self {
        Self {
            mode: DsdTransitionMode::HybridSmart,
            cutoff: DsdLowPassCutoff::Hz30k,
            gain: DsdGainDb::Db6,
            headroom_3db: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsdContainer {
    Dsf,
    Dff,
}

#[derive(Debug, Default, Clone)]
pub struct DsdMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<String>,
    pub track_number: Option<u32>,
    pub genre: Option<String>,
    pub lyrics: Option<String>,
    pub cover_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct DsdTrackInfo {
    pub container: DsdContainer,
    pub rate: DsdRate,
    pub bit_rate_hz: u32,
    pub channels: usize,
    pub block_size_per_channel: usize,
    pub data_offset: u64,
    /// Valid audio bytes across all channels (clamped to DSF sample_count/8 so trailing 0x00 pad is never played).
    pub data_bytes: u64,
    /// Actual container data chunk byte length on disk (for reading DSF's final padded block safely).
    pub container_data_bytes: u64,
    pub duration_secs: f64,
    pub lsb_first: bool,
    pub metadata: DsdMetadata,
}

impl DsdTrackInfo {
    pub fn is_48k_family(&self) -> bool {
        (self.bit_rate_hz % 48_000) == 0
    }

    pub fn dop_carrier_hz(&self) -> u32 {
        self.bit_rate_hz / 16
    }

    /// Preferred integer PCM decimation target rates in descending quality order.
    pub fn pcm_target_candidates(&self) -> &'static [u32] {
        if self.is_48k_family() {
            &[384_000, 192_000, 96_000, 48_000]
        } else {
            &[352_800, 176_400, 88_200, 44_100]
        }
    }

    pub fn choose_pcm_target_hz(&self, supported_rates: &[u32]) -> u32 {
        for &c in self.pcm_target_candidates() {
            if supported_rates.is_empty() || supported_rates.contains(&c) {
                if (self.bit_rate_hz as usize) >= (c as usize * 8) {
                    return c;
                }
            }
        }
        if self.is_48k_family() { 96_000 } else { 88_200 }
    }
}

pub fn is_dsd_extension(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "dsf" | "dff")
}

pub fn is_dsd_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(is_dsd_extension)
        .unwrap_or(false)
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
        Err("Unrecognized DSD container header (expected DSF 'DSD ' or DSDIFF 'FRM8').".into())
    }
}

fn probe_dsf(file: &mut File) -> Result<DsdTrackInfo, String> {
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut dsd_hdr = [0u8; 28];
    file.read_exact(&mut dsd_hdr).map_err(|e| format!("DSF header read failed: {e}"))?;
    let meta_ptr = u64::from_le_bytes(dsd_hdr[20..28].try_into().unwrap());

    let mut fmt_hdr = [0u8; 12];
    file.read_exact(&mut fmt_hdr).map_err(|e| format!("DSF fmt header failed: {e}"))?;
    if &fmt_hdr[0..4] != b"fmt " {
        return Err("DSF missing fmt chunk".into());
    }
    let fmt_size = u64::from_le_bytes(fmt_hdr[4..12].try_into().unwrap()).max(52);
    let mut fmt_body = [0u8; 40];
    file.read_exact(&mut fmt_body).map_err(|e| format!("DSF fmt body failed: {e}"))?;
    if fmt_size > 52 {
        let _ = file.seek(SeekFrom::Current((fmt_size - 52) as i64));
    }

    let channels = u32::from_le_bytes(fmt_body[12..16].try_into().unwrap()).clamp(1, 8) as usize;
    let bit_rate_hz = u32::from_le_bytes(fmt_body[16..20].try_into().unwrap());
    let sample_count = u64::from_le_bytes(fmt_body[28..36].try_into().unwrap());
    let block_size = (u32::from_le_bytes(fmt_body[36..40].try_into().unwrap()) as usize).max(1);

    let mut data_hdr = [0u8; 12];
    file.read_exact(&mut data_hdr).map_err(|e| format!("DSF data header failed: {e}"))?;
    if &data_hdr[0..4] != b"data" {
        return Err("DSF missing data chunk".into());
    }
    let data_chunk_size = u64::from_le_bytes(data_hdr[4..12].try_into().unwrap());
    let data_offset = file.stream_position().map_err(|e| e.to_string())?;
    let container_data_bytes = data_chunk_size.saturating_sub(12).min(file_len.saturating_sub(data_offset));
    let sample_data_bytes = if sample_count > 0 && channels > 0 {
        ((sample_count / 8).saturating_mul(channels as u64)).min(container_data_bytes)
    } else {
        container_data_bytes
    };
    let data_bytes = if sample_data_bytes > 0 { sample_data_bytes } else { container_data_bytes };

    let rate = DsdRate::from_bit_rate(bit_rate_hz)
        .ok_or_else(|| format!("Unsupported DSD bit rate: {bit_rate_hz} Hz"))?;
    let duration_secs = if bit_rate_hz > 0 && sample_count > 0 {
        sample_count as f64 / bit_rate_hz as f64
    } else if bit_rate_hz > 0 && channels > 0 {
        (data_bytes as f64 * 8.0) / (bit_rate_hz as f64 * channels as f64)
    } else {
        0.0
    };

    let mut metadata = DsdMetadata::default();
    if meta_ptr >= data_offset && meta_ptr + 10 < file_len && file.seek(SeekFrom::Start(meta_ptr)).is_ok() {
        let len = (file_len - meta_ptr).min(16 * 1024 * 1024) as usize;
        let mut id3_buf = vec![0u8; len];
        if file.read_exact(&mut id3_buf).is_ok() {
            parse_id3v2_into(&id3_buf, &mut metadata);
        }
    }

    Ok(DsdTrackInfo {
        container: DsdContainer::Dsf,
        rate,
        bit_rate_hz,
        channels,
        block_size_per_channel: block_size,
        data_offset,
        data_bytes,
        container_data_bytes,
        duration_secs,
        lsb_first: true,
        metadata,
    })
}

fn read_dff_counted_string(file: &mut File, size: u64) -> Option<String> {
    if !(4..=4096).contains(&size) {
        return None;
    }
    let mut b = vec![0u8; size as usize];
    file.read_exact(&mut b).ok()?;
    let cnt = u32::from_be_bytes(b[0..4].try_into().unwrap()) as usize;
    let slice = &b[4..(4 + cnt).min(b.len())];
    let s = String::from_utf8_lossy(slice).trim_matches('\0').trim().to_string();
    if s.is_empty() { None } else { Some(s) }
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
    let mut is_dst_compressed = false;
    let mut metadata = DsdMetadata::default();

    while let Ok(pos) = file.stream_position() {
        if pos + 12 > file_len {
            break;
        }
        let mut ch_hdr = [0u8; 12];
        if file.read_exact(&mut ch_hdr).is_err() {
            break;
        }
        let id = &ch_hdr[0..4];
        let size = u64::from_be_bytes(ch_hdr[4..12].try_into().unwrap());
        let payload_start = pos + 12;
        let next_top = payload_start.saturating_add(size.saturating_add(size & 1));

        if id == b"PROP" && size >= 4 {
            let mut prop_type = [0u8; 4];
            if file.read_exact(&mut prop_type).is_ok() && &prop_type == b"SND " {
                let prop_end = payload_start.saturating_add(size).min(file_len);
                while let Ok(sub_pos) = file.stream_position() {
                    if sub_pos + 12 > prop_end {
                        break;
                    }
                    let mut sub = [0u8; 12];
                    if file.read_exact(&mut sub).is_err() {
                        break;
                    }
                    let sub_id = &sub[0..4];
                    let sub_size = u64::from_be_bytes(sub[4..12].try_into().unwrap());
                    let sub_payload = sub_pos + 12;
                    let sub_next = sub_payload.saturating_add(sub_size.saturating_add(sub_size & 1));
                    if sub_id == b"FS  " && sub_size >= 4 {
                        let mut b = [0u8; 4];
                        if file.read_exact(&mut b).is_ok() {
                            bit_rate_hz = u32::from_be_bytes(b);
                        }
                    } else if sub_id == b"CHNL" && sub_size >= 2 {
                        let mut b = [0u8; 2];
                        if file.read_exact(&mut b).is_ok() {
                            channels = (u16::from_be_bytes(b) as usize).clamp(1, 8);
                        }
                    } else if sub_id == b"CMPR" && sub_size >= 4 {
                        let mut cmpr = [0u8; 4];
                        if file.read_exact(&mut cmpr).is_ok() && &cmpr != b"DSD " {
                            is_dst_compressed = true;
                        }
                    }
                    if file.seek(SeekFrom::Start(sub_next)).is_err() {
                        break;
                    }
                }
            }
        } else if id == b"DIIN" && size >= 12 {
            // Standard DSDIFF 1.5 metadata container holding DITI (title) and DIAR (artist).
            let diin_end = payload_start.saturating_add(size).min(file_len);
            while let Ok(sub_pos) = file.stream_position() {
                if sub_pos + 12 > diin_end {
                    break;
                }
                let mut sub = [0u8; 12];
                if file.read_exact(&mut sub).is_err() {
                    break;
                }
                let sub_id = &sub[0..4];
                let sub_size = u64::from_be_bytes(sub[4..12].try_into().unwrap());
                let sub_payload = sub_pos + 12;
                let sub_next = sub_payload.saturating_add(sub_size.saturating_add(sub_size & 1));
                if sub_id == b"DITI" {
                    if let Some(s) = read_dff_counted_string(file, sub_size) {
                        metadata.title = Some(s);
                    }
                } else if sub_id == b"DIAR" {
                    if let Some(s) = read_dff_counted_string(file, sub_size) {
                        metadata.artist = Some(s);
                    }
                }
                if file.seek(SeekFrom::Start(sub_next)).is_err() {
                    break;
                }
            }
        } else if id == b"DSD " {
            data_offset = payload_start;
            data_bytes = size.min(file_len.saturating_sub(payload_start));
        } else if id == b"DST " {
            is_dst_compressed = true;
        } else if id == b"DITI" {
            if let Some(s) = read_dff_counted_string(file, size) {
                metadata.title = Some(s);
            }
        } else if id == b"DIAR" {
            if let Some(s) = read_dff_counted_string(file, size) {
                metadata.artist = Some(s);
            }
        } else if (id == b"ID3 " || id == b"id3 ") && size >= 10 && size <= 16 * 1024 * 1024 {
            let mut b = vec![0u8; size as usize];
            if file.read_exact(&mut b).is_ok() {
                parse_id3v2_into(&b, &mut metadata);
            }
        }

        if file.seek(SeekFrom::Start(next_top)).is_err() {
            break;
        }
    }

    if is_dst_compressed && data_bytes == 0 {
        return Err("DST-compressed DSDIFF (.dff) is not supported yet — convert to uncompressed DSF or DFF.".into());
    }
    if data_offset == 0 || data_bytes == 0 {
        return Err("DSDIFF (.dff) file is missing an uncompressed DSD audio chunk.".into());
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
        container_data_bytes: data_bytes,
        duration_secs,
        lsb_first: false,
        metadata,
    })
}

fn parse_id3v2_into(buf: &[u8], out: &mut DsdMetadata) {
    if buf.len() < 10 || &buf[0..3] != b"ID3" {
        return;
    }
    let ver = buf[3];
    let tag_size = (((buf[6] & 0x7F) as usize) << 21)
        | (((buf[7] & 0x7F) as usize) << 14)
        | (((buf[8] & 0x7F) as usize) << 7)
        | ((buf[9] & 0x7F) as usize);
    let end = (10 + tag_size).min(buf.len());
    let mut pos = 10usize;
    while pos + 10 <= end {
        let fid = &buf[pos..pos + 4];
        if fid[0] == 0 {
            break;
        }
        let fsize = if ver == 4 {
            (((buf[pos + 4] & 0x7F) as usize) << 21)
                | (((buf[pos + 5] & 0x7F) as usize) << 14)
                | (((buf[pos + 6] & 0x7F) as usize) << 7)
                | ((buf[pos + 7] & 0x7F) as usize)
        } else {
            u32::from_be_bytes(buf[pos + 4..pos + 8].try_into().unwrap()) as usize
        };
        pos += 10;
        if fsize == 0 || pos + fsize > end {
            break;
        }
        let payload = &buf[pos..pos + fsize];
        pos += fsize;
        if fid == b"APIC" && payload.len() > 16 && out.cover_bytes.is_none() {
            let enc = payload[0];
            let mut i = 1usize;
            while i < payload.len() && payload[i] != 0 {
                i += 1;
            }
            i = (i + 2).min(payload.len());
            if enc == 1 || enc == 2 {
                while i + 1 < payload.len() && !(payload[i] == 0 && payload[i + 1] == 0) {
                    i += 2;
                }
                i += 2;
            } else {
                while i < payload.len() && payload[i] != 0 {
                    i += 1;
                }
                i += 1;
            }
            if i < payload.len() {
                out.cover_bytes = Some(payload[i..].to_vec());
            }
        } else if fid[0] == b'T' && !payload.is_empty() {
            if let Some(text) = decode_id3_text(payload) {
                match fid {
                    b"TIT2" => out.title = Some(text),
                    b"TPE1" => out.artist = Some(text),
                    b"TPE2" if out.artist.is_none() => out.artist = Some(text),
                    b"TALB" => out.album = Some(text),
                    b"TYER" | b"TDRC" => out.year = Some(text.chars().take(4).collect()),
                    b"TCON" => out.genre = Some(text),
                    b"TRCK" => out.track_number = text.split('/').next().and_then(|s| s.trim().parse().ok()),
                    b"TXXX" => {
                        let up = text.to_ascii_uppercase();
                        if up.contains("LYRICS") || up.contains("SYNCEDLYRICS") {
                            if let Some((_, val)) = text.split_once('\0').or_else(|| text.split_once('=')) {
                                let v = val.trim();
                                if !v.is_empty() && out.lyrics.is_none() {
                                    out.lyrics = Some(v.to_string());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if fid == b"USLT" && payload.len() > 6 && out.lyrics.is_none() {
            if let Some(txt) = decode_id3_uslt(payload) {
                if !txt.is_empty() {
                    out.lyrics = Some(txt);
                }
            }
        }
    }
}

fn decode_id3_uslt(payload: &[u8]) -> Option<String> {
    let enc = payload[0];
    let body = &payload[4..];
    let text_bytes = match enc {
        1 | 2 => {
            let mut i = 0usize;
            while i + 1 < body.len() {
                if body[i] == 0 && body[i + 1] == 0 { i += 2; break; }
                i += 2;
            }
            &body[i.min(body.len())..]
        }
        _ => {
            let i = body.iter().position(|&b| b == 0).map(|p| p + 1).unwrap_or(0);
            &body[i.min(body.len())..]
        }
    };
    let mut owned = vec![enc];
    owned.extend_from_slice(text_bytes);
    decode_id3_text(&owned)
}

fn decode_id3_text(payload: &[u8]) -> Option<String> {
    let enc = payload[0];
    let body = &payload[1..];
    let s = match enc {
        1 => {
            let le = body.starts_with(&[0xFF, 0xFE]);
            let slice = if body.starts_with(&[0xFF, 0xFE]) || body.starts_with(&[0xFE, 0xFF]) {
                &body[2..]
            } else {
                body
            };
            let u16s: Vec<u16> = slice
                .chunks_exact(2)
                .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
                .collect();
            String::from_utf16_lossy(&u16s)
        }
        2 => {
            let u16s: Vec<u16> = body.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&u16s)
        }
        _ => String::from_utf8_lossy(body).into_owned(),
    };
    let trimmed = s.trim_matches('\0').trim().to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

#[inline(always)]
pub const fn reverse_bits_u8(mut b: u8) -> u8 {
    b = ((b & 0xF0) >> 4) | ((b & 0x0F) << 4);
    b = ((b & 0xCC) >> 2) | ((b & 0x33) << 2);
    b = ((b & 0xAA) >> 1) | ((b & 0x55) << 1);
    b
}

/// Packs planar MSB-first DSD bytes into DoP v1.1 PCM frames (`0x05`/`0xFA` alternating MSB marker).
pub fn pack_planar_dop_to_bytes(
    planar_msb: &[Vec<u8>],
    frames_per_ch_bytes: usize,
    marker_toggle: &mut bool,
    packing_is_24packed: bool,
    out_bytes: &mut VecDeque<u8>,
) -> usize {
    let ch = planar_msb.len().max(1);
    let dop_frames = frames_per_ch_bytes / 2;
    out_bytes.reserve(dop_frames * ch * if packing_is_24packed { 3 } else { 4 });
    for f in 0..dop_frames {
        let marker: u8 = if *marker_toggle { 0xFA } else { 0x05 };
        *marker_toggle = !*marker_toggle;
        let b_idx = f * 2;
        for c in 0..ch {
            let b0 = planar_msb[c][b_idx];
            let b1 = planar_msb[c][b_idx + 1];
            if packing_is_24packed {
                out_bytes.extend([b1, b0, marker]);
            } else {
                out_bytes.extend([0u8, b1, b0, marker]);
            }
        }
    }
    dop_frames
}

/// Emits valid `0x69` DoP-framed DSD silence frames to prevent pops during start/stop/switch.
pub fn push_dop_silence_bytes(
    dop_frames: usize,
    channels: usize,
    marker_toggle: &mut bool,
    packing_is_24packed: bool,
    out_bytes: &mut VecDeque<u8>,
) {
    let ch = channels.max(1);
    out_bytes.reserve(dop_frames * ch * if packing_is_24packed { 3 } else { 4 });
    for _ in 0..dop_frames {
        let marker: u8 = if *marker_toggle { 0xFA } else { 0x05 };
        *marker_toggle = !*marker_toggle;
        for _ in 0..ch {
            if packing_is_24packed {
                out_bytes.extend([0x69, 0x69, marker]);
            } else {
                out_bytes.extend([0u8, 0x69, 0x69, marker]);
            }
        }
    }
}

/// Symmetric 15-tap linear-phase 2x half-band FIR decimator stage (16-slot power-of-2 ring).
struct HalfBand2xStage {
    ring: Vec<[f64; 16]>,
    pos: Vec<usize>,
}

impl HalfBand2xStage {
    // 15-tap Blackman-windowed half-band coefficients (even offsets = 0 except center = 0.5)
    const H1: f64 = 0.312516;
    const H3: f64 = -0.088430;
    const H5: f64 = 0.031520;
    const H7: f64 = -0.005606;

    fn new(channels: usize) -> Self {
        Self {
            ring: vec![[0.0_f64; 16]; channels.max(1)],
            pos: vec![0usize; channels.max(1)],
        }
    }

    fn reset(&mut self) {
        for r in &mut self.ring {
            r.fill(0.0);
        }
        self.pos.fill(0);
    }

    fn decimate_interleaved(&mut self, input: &[f64], channels: usize, output: &mut Vec<f64>) {
        output.clear();
        let ch = channels.max(1);
        let in_frames = input.len() / ch;
        let out_frames = in_frames / 2;
        output.reserve(out_frames * ch);
        for f in 0..out_frames {
            let i0 = (f * 2) * ch;
            let i1 = i0 + ch;
            for c in 0..ch {
                let r = &mut self.ring[c];
                let mut p = self.pos[c];
                r[p] = input[i0 + c];
                p = (p + 1) & 15;
                r[p] = input[i1 + c];
                p = (p + 1) & 15;
                self.pos[c] = p;
                // Center sample is at (p - 8) & 15
                let c0 = r[(p.wrapping_sub(8)) & 15];
                let s1 = r[(p.wrapping_sub(7)) & 15] + r[(p.wrapping_sub(9)) & 15];
                let s3 = r[(p.wrapping_sub(5)) & 15] + r[(p.wrapping_sub(11)) & 15];
                let s5 = r[(p.wrapping_sub(3)) & 15] + r[(p.wrapping_sub(13)) & 15];
                let s7 = r[(p.wrapping_sub(1)) & 15] + r[(p.wrapping_sub(15)) & 15];
                output.push(0.5 * c0 + Self::H1 * s1 + Self::H3 * s3 + Self::H5 * s5 + Self::H7 * s7);
            }
        }
    }
}

/// Multi-stage linear-phase polyphase byte-LUT FIR decimator (Gesemann `dsd2pcm` + cascaded 2x half-band).
/// Guarantees >= 8x FIR overlap and > 100 dB ultrasonic rejection across DSD64..DSD1024 to any PCM target rate.
pub struct DsdDecimator {
    channels: usize,
    stage1_step_bytes: usize,
    total_step_bytes: usize,
    num_phases: usize,
    phase_mask: usize,
    tables: Vec<[f64; 256]>,
    history: Vec<Vec<u8>>,
    hist_cursor: Vec<usize>,
    hb_stages: Vec<HalfBand2xStage>,
    scratch_a: Vec<f64>,
    scratch_b: Vec<f64>,
    gain: f64,
}

impl DsdDecimator {
    pub fn new(
        channels: usize,
        bit_rate_hz: u32,
        pcm_out_hz: u32,
        cutoff: DsdLowPassCutoff,
        gain: DsdGainDb,
    ) -> Self {
        let ch = channels.max(1);
        let dec_bits_raw = ((bit_rate_hz / pcm_out_hz.max(1)).max(8)) as usize;
        // Round total byte decimation ratio to nearest power of two (1..=128 bytes/frame).
        let total_step_bytes = (dec_bits_raw / 8).max(1).next_power_of_two().min(128);
        // Stage 1 handles up to 8 bytes/step (64:1) with a 64-byte power-of-2 ring (8x overlap!).
        let stage1_step_bytes = total_step_bytes.min(8);
        let num_phases = (stage1_step_bytes * 8).clamp(16, 64).next_power_of_two();
        let phase_mask = num_phases - 1;
        let total_taps = num_phases * 8;
        let stage1_dec_bits = stage1_step_bytes * 8;
        let mut hb_count = 0usize;
        let mut rem_ratio = total_step_bytes / stage1_step_bytes;
        while rem_ratio > 1 {
            hb_count += 1;
            rem_ratio >>= 1;
        }
        let stage1_out_hz = (bit_rate_hz as f64) / (stage1_dec_bits as f64);
        let target_fc_hz = if hb_count == 0 {
            cutoff.cutoff_hz().min(pcm_out_hz as f64 * 0.45)
        } else {
            (stage1_out_hz * 0.42).max(cutoff.cutoff_hz())
        };
        let fc = (target_fc_hz / bit_rate_hz.max(1) as f64).min(0.45 / stage1_dec_bits as f64);

        let mut taps = vec![0.0_f64; total_taps];
        let center = (total_taps - 1) as f64 * 0.5;
        let mut tap_sum = 0.0_f64;
        for (i, slot) in taps.iter_mut().enumerate() {
            let x = i as f64 - center;
            let sinc = if x.abs() < 1e-9 {
                2.0 * fc
            } else {
                (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x)
            };
            let w_arg = 2.0 * std::f64::consts::PI * i as f64 / (total_taps - 1) as f64;
            let win = 0.35875 - 0.48829 * w_arg.cos() + 0.14128 * (2.0 * w_arg).cos() - 0.01168 * (3.0 * w_arg).cos();
            let h = sinc * win;
            *slot = h;
            tap_sum += h;
        }
        if tap_sum.abs() > 1e-12 {
            for t in &mut taps {
                *t /= tap_sum;
            }
        }
        let mut tables = vec![[0.0_f64; 256]; num_phases];
        for p in 0..num_phases {
            let sub = &taps[p * 8..(p + 1) * 8];
            for byte_val in 0..256usize {
                let mut acc = 0.0_f64;
                for bit in 0..8 {
                    let s = if ((byte_val as u8) & (0x80 >> bit)) != 0 { 1.0 } else { -1.0 };
                    acc += s * sub[bit];
                }
                tables[p][byte_val] = acc;
            }
        }
        let hb_stages = (0..hb_count).map(|_| HalfBand2xStage::new(ch)).collect();
        Self {
            channels: ch,
            stage1_step_bytes,
            total_step_bytes,
            num_phases,
            phase_mask,
            tables,
            history: vec![vec![0x69u8; num_phases]; ch],
            hist_cursor: vec![0usize; ch],
            hb_stages,
            scratch_a: Vec::new(),
            scratch_b: Vec::new(),
            gain: gain.linear_gain(),
        }
    }

    pub fn step_bytes_per_out_frame(&self) -> usize {
        self.total_step_bytes
    }

    pub fn reset(&mut self) {
        for h in &mut self.history {
            h.fill(0x69);
        }
        self.hist_cursor.fill(0);
        for st in &mut self.hb_stages {
            st.reset();
        }
    }

    pub fn decimate_planar_msb(
        &mut self,
        planar_msb: &[Vec<u8>],
        frames_per_ch_bytes: usize,
        out_f64: &mut Vec<f64>,
    ) {
        let ch = self.channels.min(planar_msb.len());
        let usable = (frames_per_ch_bytes / self.total_step_bytes) * self.total_step_bytes;
        if usable == 0 || ch == 0 {
            out_f64.clear();
            return;
        }
        let s1_frames = usable / self.stage1_step_bytes;
        let apply_gain_in_s1 = self.hb_stages.is_empty();
        let target = if apply_gain_in_s1 { &mut *out_f64 } else { &mut self.scratch_a };
        target.clear();
        target.reserve(s1_frames * ch);
        let mask = self.phase_mask;
        for f in 0..s1_frames {
            let base = f * self.stage1_step_bytes;
            for c in 0..ch {
                let hist = &mut self.history[c];
                let cur = self.hist_cursor[c];
                for k in 0..self.stage1_step_bytes {
                    hist[(cur + k) & mask] = planar_msb[c][base + k];
                }
                let next_cur = (cur + self.stage1_step_bytes) & mask;
                self.hist_cursor[c] = next_cur;
                let mut sum = 0.0_f64;
                for p in 0..self.num_phases {
                    let b = hist[(next_cur + p) & mask] as usize;
                    sum += self.tables[p][b];
                }
                if apply_gain_in_s1 {
                    target.push((sum * self.gain).clamp(-1.0, 1.0));
                } else {
                    target.push(sum);
                }
            }
        }
        if apply_gain_in_s1 {
            return;
        }
        let n_hb = self.hb_stages.len();
        let mut use_a_as_src = true;
        for (idx, st) in self.hb_stages.iter_mut().enumerate() {
            let is_last = idx + 1 == n_hb;
            if is_last {
                let src = if use_a_as_src { &self.scratch_a } else { &self.scratch_b };
                st.decimate_interleaved(src, ch, out_f64);
                let g = self.gain;
                for s in out_f64.iter_mut() {
                    *s = (*s * g).clamp(-1.0, 1.0);
                }
            } else if use_a_as_src {
                st.decimate_interleaved(&self.scratch_a, ch, &mut self.scratch_b);
                use_a_as_src = false;
            } else {
                st.decimate_interleaved(&self.scratch_b, ch, &mut self.scratch_a);
                use_a_as_src = true;
            }
        }
    }
}

pub struct DsdBlockReader {
    reader: BufReader<File>,
    pub info: DsdTrackInfo,
    bytes_read: u64,
    raw_scratch: Vec<u8>,
}

impl DsdBlockReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        let info = probe_dsd_file(path)?;
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(info.data_offset)).map_err(|e| e.to_string())?;
        Ok(Self {
            reader: BufReader::with_capacity(2 * 1024 * 1024, file),
            info,
            bytes_read: 0,
            raw_scratch: Vec::new(),
        })
    }

    pub fn seek_secs(&mut self, target_secs: f64) -> Result<u64, String> {
        let ch = self.info.channels.max(1) as u64;
        let bytes_per_sec_per_ch = (self.info.bit_rate_hz as u64) / 8;
        let target_ch_byte = (target_secs.max(0.0) * bytes_per_sec_per_ch as f64) as u64;
        let aligned_offset = match self.info.container {
            DsdContainer::Dsf => {
                let blk = self.info.block_size_per_channel as u64;
                ((target_ch_byte / blk) * blk * ch).min(self.info.data_bytes)
            }
            DsdContainer::Dff => ((target_ch_byte & !127) * ch).min(self.info.data_bytes),
        };
        self.reader
            .seek(SeekFrom::Start(self.info.data_offset + aligned_offset))
            .map_err(|e| e.to_string())?;
        self.bytes_read = aligned_offset;
        Ok(if bytes_per_sec_per_ch > 0 { ((aligned_offset / ch) * 1000) / bytes_per_sec_per_ch } else { 0 })
    }

    pub fn read_next_planar_msb(&mut self, planar_msb: &mut Vec<Vec<u8>>, align_step: usize) -> Result<usize, String> {
        let valid_rem = self.info.data_bytes.saturating_sub(self.bytes_read) as usize;
        if valid_rem == 0 {
            return Ok(0);
        }
        let ch = self.info.channels.max(1);
        if planar_msb.len() != ch {
            *planar_msb = vec![Vec::new(); ch];
        }
        let align = align_step.max(2);
        match self.info.container {
            DsdContainer::Dsf => {
                let blk = self.info.block_size_per_channel;
                let full_stride = blk * ch;
                let disk_rem = self.info.container_data_bytes.saturating_sub(self.bytes_read) as usize;
                if disk_rem < full_stride {
                    self.bytes_read = self.info.data_bytes;
                    return Ok(0);
                }
                self.raw_scratch.resize(full_stride, 0x69);
                self.reader.read_exact(&mut self.raw_scratch).map_err(|e| e.to_string())?;
                self.bytes_read = self.bytes_read.saturating_add(full_stride as u64).min(self.info.data_bytes);
                let valid_per_ch = ((valid_rem / ch).min(blk) / align) * align;
                if valid_per_ch == 0 {
                    return Ok(0);
                }
                for c in 0..ch {
                    planar_msb[c].resize(valid_per_ch, 0x69);
                    let src = &self.raw_scratch[c * blk..c * blk + valid_per_ch];
                    for (dst, &b) in planar_msb[c].iter_mut().zip(src.iter()) {
                        *dst = reverse_bits_u8(b);
                    }
                }
                Ok(valid_per_ch)
            }
            DsdContainer::Dff => {
                let target_per_ch = ((4096.max(align * 32)) / align) * align;
                let want_total = (target_per_ch * ch).min((valid_rem / (ch * align)) * (ch * align));
                if want_total == 0 {
                    self.bytes_read = self.info.data_bytes;
                    return Ok(0);
                }
                let per_ch = want_total / ch;
                self.raw_scratch.resize(want_total, 0x69);
                self.reader.read_exact(&mut self.raw_scratch).map_err(|e| e.to_string())?;
                self.bytes_read += want_total as u64;
                for c in 0..ch {
                    planar_msb[c].resize(per_ch, 0x69);
                }
                for i in 0..per_ch {
                    let base = i * ch;
                    for c in 0..ch {
                        planar_msb[c][i] = self.raw_scratch[base + c];
                    }
                }
                Ok(per_ch)
            }
        }
    }
}
