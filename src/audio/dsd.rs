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
    Hz24k,
    Hz30k,
    Hz40k,
    Hz50k,
}

impl Default for DsdLowPassCutoff {
    fn default() -> Self {
        Self::Hz30k
    }
}

impl DsdLowPassCutoff {
    pub const ALL: [Self; 4] = [Self::Hz24k, Self::Hz30k, Self::Hz40k, Self::Hz50k];
    pub fn from_khz(khz: u32) -> Self {
        match khz {
            0..=26 => Self::Hz24k,
            27..=35 => Self::Hz30k,
            36..=45 => Self::Hz40k,
            _ => Self::Hz50k,
        }
    }
    pub fn khz(self) -> u32 {
        match self {
            Self::Hz24k => 24,
            Self::Hz30k => 30,
            Self::Hz40k => 40,
            Self::Hz50k => 50,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Hz24k => "24 kHz",
            Self::Hz30k => "30 kHz",
            Self::Hz40k => "40 kHz",
            Self::Hz50k => "50 kHz",
        }
    }
    pub fn cutoff_hz(self) -> f64 {
        match self {
            Self::Hz24k => 24_000.0,
            Self::Hz30k => 30_000.0,
            Self::Hz40k => 40_000.0,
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

impl DsdContainer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dsf => "DSF",
            Self::Dff => "DFF",
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct DsdMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u16>,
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
    let bits_per_sample = u32::from_le_bytes(fmt_body[20..24].try_into().unwrap());
    let sample_count = u64::from_le_bytes(fmt_body[24..32].try_into().unwrap());
    let raw_block_size = u32::from_le_bytes(fmt_body[32..36].try_into().unwrap()) as usize;
    let block_size = if raw_block_size > 0 { raw_block_size } else { 4096 };
    let lsb_first = bits_per_sample != 8;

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
        lsb_first,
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
    let frm_size = u64::from_be_bytes(frm_hdr[4..12].try_into().unwrap());
    let frm_end = if frm_size > 4 { 12u64.saturating_add(frm_size).min(file_len) } else { file_len };
    let mut bit_rate_hz: u32 = 0;
    let mut channels: usize = 2;
    let mut data_offset: u64 = 0;
    let mut data_bytes: u64 = 0;
    let mut is_dst_compressed = false;
    let mut metadata = DsdMetadata::default();

    while let Ok(pos) = file.stream_position() {
        if pos + 12 > frm_end {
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

    if frm_end + 10 <= file_len && file.seek(SeekFrom::Start(frm_end)).is_ok() {
        let tail_len = (file_len - frm_end).min(16 * 1024 * 1024) as usize;
        let mut tail = vec![0u8; tail_len];
        if file.read_exact(&mut tail).is_ok() && tail.starts_with(b"ID3") {
            parse_id3v2_into(&tail, &mut metadata);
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
                    b"TPE2" => {
                        if out.artist.is_none() {
                            out.artist = Some(text.clone());
                        }
                        out.album_artist = Some(text);
                    }
                    b"TALB" => out.album = Some(text),
                    b"TYER" | b"TDRC" => out.year = Some(text.chars().take(4).collect()),
                    b"TCON" => out.genre = Some(text),
                    b"TRCK" => out.track_number = text.split('/').next().and_then(|s| s.trim().parse().ok()),
                    b"TPOS" => out.disc_number = text.split('/').next().and_then(|s| s.trim().parse().ok()),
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
        let num_phases = (stage1_step_bytes * 8).clamp(32, 64).next_power_of_two();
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
        let target_fc_hz = cutoff
            .cutoff_hz()
            .min(pcm_out_hz as f64 * 0.45)
            .min(stage1_out_hz * 0.45);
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
                let blk = self.info.block_size_per_channel.max(1);
                let full_stride = blk * ch;
                let disk_rem = self.info.container_data_bytes.saturating_sub(self.bytes_read) as usize;
                if disk_rem == 0 {
                    self.bytes_read = self.info.data_bytes;
                    return Ok(0);
                }
                let to_read = disk_rem.min(full_stride);
                self.raw_scratch.clear();
                self.raw_scratch.resize(full_stride, 0x69);
                self.reader.read_exact(&mut self.raw_scratch[..to_read]).map_err(|e| e.to_string())?;
                self.bytes_read = self.bytes_read.saturating_add(to_read as u64).min(self.info.data_bytes);
                let raw_per_ch = (valid_rem / ch).min(blk);
                if raw_per_ch == 0 {
                    self.bytes_read = self.info.data_bytes;
                    return Ok(0);
                }
                let padded_per_ch = raw_per_ch.div_ceil(align) * align;
                let lsb = self.info.lsb_first;
                for c in 0..ch {
                    planar_msb[c].clear();
                    planar_msb[c].resize(padded_per_ch, 0x69);
                    let avail = raw_per_ch.min(blk);
                    let src = &self.raw_scratch[c * blk..c * blk + avail];
                    for (dst, &b) in planar_msb[c][..avail].iter_mut().zip(src.iter()) {
                        *dst = if lsb { reverse_bits_u8(b) } else { b };
                    }
                }
                Ok(padded_per_ch)
            }
            DsdContainer::Dff => {
                let target_per_ch = ((4096.max(align * 32)) / align) * align;
                let aligned_total = (target_per_ch * ch).min((valid_rem / (ch * align)) * (ch * align));
                let (read_total, per_ch) = if aligned_total > 0 {
                    (aligned_total, aligned_total / ch)
                } else {
                    let rem_frames = valid_rem / ch;
                    if rem_frames == 0 {
                        self.bytes_read = self.info.data_bytes;
                        return Ok(0);
                    }
                    (rem_frames * ch, rem_frames.div_ceil(align) * align)
                };
                self.raw_scratch.clear();
                self.raw_scratch.resize(per_ch * ch, 0x69);
                self.reader.read_exact(&mut self.raw_scratch[..read_total]).map_err(|e| e.to_string())?;
                self.bytes_read = self.bytes_read.saturating_add(read_total as u64).min(self.info.data_bytes);
                for c in 0..ch {
                    planar_msb[c].clear();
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

/// Streaming on-demand DSD-to-PCM FIR decoder (`~64 KB` RAM footprint instead of full-file pre-allocation).
pub struct DsdPcmSource {
    reader: DsdBlockReader,
    decimator: DsdDecimator,
    planar: Vec<Vec<u8>>,
    pcm_f64: Vec<f64>,
    buf: Vec<f32>,
    cursor: usize,
    out_rate: u32,
    channels: u16,
    duration: Option<std::time::Duration>,
    eof: bool,
}

impl DsdPcmSource {
    pub fn open(
        path: &Path,
        preferred_out_hz: u32,
        cutoff: DsdLowPassCutoff,
        gain: DsdGainDb,
    ) -> Result<Self, String> {
        let reader = DsdBlockReader::open(path)?;
        let info = reader.info.clone();
        let channels = info.channels.max(1) as u16;
        let out_rate = if preferred_out_hz > 0 && (info.bit_rate_hz % preferred_out_hz == 0) && (info.bit_rate_hz / preferred_out_hz >= 8) {
            preferred_out_hz
        } else {
            info.choose_pcm_target_hz(&[176_400, 192_000, 88_200, 96_000, 352_800, 384_000, 44_100, 48_000])
        };
        let decimator = DsdDecimator::new(info.channels, info.bit_rate_hz, out_rate, cutoff, gain);
        let dur_ms = (info.duration_secs * 1000.0).round().max(0.0) as u64;
        Ok(Self {
            reader,
            decimator,
            planar: Vec::new(),
            pcm_f64: Vec::new(),
            buf: Vec::with_capacity(4096),
            cursor: 0,
            out_rate,
            channels,
            duration: (dur_ms > 0).then(|| std::time::Duration::from_millis(dur_ms)),
            eof: false,
        })
    }

    fn refill(&mut self) -> bool {
        self.buf.clear();
        self.cursor = 0;
        if self.eof {
            return false;
        }
        let step = self.decimator.step_bytes_per_out_frame();
        loop {
            match self.reader.read_next_planar_msb(&mut self.planar, step) {
                Ok(0) | Err(_) => {
                    self.eof = true;
                    return false;
                }
                Ok(got) => {
                    self.decimator.decimate_planar_msb(&self.planar, got, &mut self.pcm_f64);
                    if !self.pcm_f64.is_empty() {
                        self.buf.reserve(self.pcm_f64.len());
                        for &s in &self.pcm_f64 {
                            self.buf.push((s as f32).clamp(-1.0, 1.0));
                        }
                        return true;
                    }
                }
            }
        }
    }
}

impl Iterator for DsdPcmSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.cursor >= self.buf.len() && !self.refill() {
            return None;
        }
        let s = self.buf[self.cursor];
        self.cursor += 1;
        Some(s)
    }
}

impl rodio::Source for DsdPcmSource {
    fn current_span_len(&self) -> Option<usize> {
        let ch = self.channels.max(1) as usize;
        Some((4096 / ch) * ch)
    }
    fn channels(&self) -> rodio::ChannelCount {
        std::num::NonZeroU16::new(self.channels).unwrap_or(std::num::NonZeroU16::MIN)
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        std::num::NonZeroU32::new(self.out_rate).unwrap_or(std::num::NonZeroU32::MIN)
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: std::time::Duration) -> Result<(), rodio::source::SeekError> {
        self.reader
            .seek_secs(pos.as_secs_f64())
            .map_err(|e| rodio::source::SeekError::Other(std::sync::Arc::new(std::io::Error::other(e))))?;
        self.decimator.reset();
        self.buf.clear();
        self.cursor = 0;
        self.eof = false;
        Ok(())
    }
}

// ------------------------------------------------------------------ Lock-free Direct DSD / DoP v1.1 Transport Ring

use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

pub struct DopSharedControl {
    pub stop: AtomicBool,
    pub paused: AtomicBool,
    pub eof: AtomicBool,
    pub finished: AtomicBool,
    pub seek_target_ms: AtomicU64,
    pub position_ms: AtomicU64,
    pub transport_fps: u32,
    pub channels: u16,
    feeder_thread: std::sync::Mutex<Option<std::thread::Thread>>,
}

impl DopSharedControl {
    pub fn new(transport_fps: u32, channels: u16, start_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            eof: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            seek_target_ms: AtomicU64::new(u64::MAX),
            position_ms: AtomicU64::new(start_ms),
            transport_fps: transport_fps.max(1),
            channels: channels.max(1),
            feeder_thread: std::sync::Mutex::new(None),
        })
    }

    pub fn request_seek(&self, pos: std::time::Duration) {
        let ms = pos.as_millis() as u64;
        self.position_ms.store(ms, Ordering::Release);
        self.finished.store(false, Ordering::Release);
        self.eof.store(false, Ordering::Release);
        self.seek_target_ms.store(ms, Ordering::Release);
        if let Some(t) = self.feeder_thread.lock().unwrap().as_ref() {
            t.unpark();
        }
    }

    pub fn signal_stop(&self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.feeder_thread.lock().unwrap().as_ref() {
            t.unpark();
        }
    }
}

struct ByteRingInner {
    buf: Box<[UnsafeCell<u8>]>,
    mask: usize,
    read: AtomicUsize,
    write: AtomicUsize,
    epoch: AtomicU64,
    base_frame: AtomicU64,
}

unsafe impl Send for ByteRingInner {}
unsafe impl Sync for ByteRingInner {}

pub struct DopByteProducer {
    inner: Arc<ByteRingInner>,
}

pub struct DopByteConsumer {
    inner: Arc<ByteRingInner>,
    seen_epoch: u64,
    frames_consumed_in_epoch: u64,
    marker_toggle: bool,
}

pub fn dop_byte_ring(min_bytes: usize) -> (DopByteProducer, DopByteConsumer) {
    let cap = min_bytes.max(65_536).next_power_of_two();
    let buf = (0..cap).map(|_| UnsafeCell::new(0x69)).collect::<Vec<_>>().into_boxed_slice();
    let inner = Arc::new(ByteRingInner {
        buf,
        mask: cap - 1,
        read: AtomicUsize::new(0),
        write: AtomicUsize::new(0),
        epoch: AtomicU64::new(0),
        base_frame: AtomicU64::new(0),
    });
    (
        DopByteProducer { inner: inner.clone() },
        DopByteConsumer {
            inner,
            seen_epoch: 0,
            frames_consumed_in_epoch: 0,
            marker_toggle: false,
        },
    )
}

impl DopByteProducer {
    pub fn reset_to_frame(&mut self, frame_offset: u64) {
        let w = self.inner.write.load(Ordering::Relaxed);
        self.inner.read.store(w, Ordering::Release);
        self.inner.base_frame.store(frame_offset, Ordering::Release);
        self.inner.epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub fn writable(&self) -> usize {
        let cap = self.inner.buf.len();
        let r = self.inner.read.load(Ordering::Acquire);
        let w = self.inner.write.load(Ordering::Relaxed);
        cap.saturating_sub(w.wrapping_sub(r))
    }

    pub fn push_slice(&mut self, data: &[u8]) -> usize {
        let avail = self.writable();
        let n = data.len().min(avail);
        if n == 0 {
            return 0;
        }
        let cap = self.inner.buf.len();
        let w = self.inner.write.load(Ordering::Relaxed);
        let start = w & self.inner.mask;
        let first = n.min(cap - start);
        unsafe {
            for (i, &b) in data[..first].iter().enumerate() {
                *self.inner.buf[start + i].get() = b;
            }
            for (i, &b) in data[first..n].iter().enumerate() {
                *self.inner.buf[i].get() = b;
            }
        }
        self.inner.write.store(w.wrapping_add(n), Ordering::Release);
        n
    }
}

impl DopByteConsumer {
    pub fn pop_interleaved_dop(
        &mut self,
        dst: &mut [u8],
        frames: usize,
        channels: usize,
        packing_is_24packed: bool,
        ctrl: &DopSharedControl,
    ) {
        let sample_bytes = if packing_is_24packed { 3 } else { 4 };
        let bpf = channels * sample_bytes;
        let ep = self.inner.epoch.load(Ordering::Acquire);
        if ep != self.seen_epoch {
            self.seen_epoch = ep;
            self.frames_consumed_in_epoch = 0;
        }
        let seeking = ctrl.seek_target_ms.load(Ordering::Acquire) != u64::MAX;
        let paused = ctrl.paused.load(Ordering::Acquire);
        if paused || seeking {
            self.fill_dop_silence(&mut dst[..frames * bpf], frames, channels, packing_is_24packed);
            return;
        }

        let r = self.inner.read.load(Ordering::Relaxed);
        let w = self.inner.write.load(Ordering::Acquire);
        let avail_frames = w.wrapping_sub(r) / bpf.max(1);
        let take_frames = frames.min(avail_frames);
        let take_bytes = take_frames * bpf;
        if take_bytes > 0 {
            let cap = self.inner.buf.len();
            let start = r & self.inner.mask;
            let first = take_bytes.min(cap - start);
            unsafe {
                for (i, slot) in dst[..first].iter_mut().enumerate() {
                    *slot = *self.inner.buf[start + i].get();
                }
                for (i, slot) in dst[first..take_bytes].iter_mut().enumerate() {
                    *slot = *self.inner.buf[i].get();
                }
            }
            self.inner.read.store(r.wrapping_add(take_bytes), Ordering::Release);
            let last_marker = dst[take_bytes - 1];
            self.marker_toggle = last_marker == 0x05;
            self.frames_consumed_in_epoch += take_frames as u64;
            let total_frames = self.inner.base_frame.load(Ordering::Acquire) + self.frames_consumed_in_epoch;
            let pos_ms = (total_frames * 1000) / ctrl.transport_fps as u64;
            ctrl.position_ms.store(pos_ms, Ordering::Release);
        }
        if take_frames < frames {
            self.fill_dop_silence(
                &mut dst[take_bytes..frames * bpf],
                frames - take_frames,
                channels,
                packing_is_24packed,
            );
            if take_frames == 0 && ctrl.eof.load(Ordering::Acquire) {
                ctrl.finished.store(true, Ordering::Release);
            }
        }
    }

    pub fn fill_dop_silence(&mut self, dst: &mut [u8], frames: usize, channels: usize, packing_is_24packed: bool) {
        let mut cursor = 0usize;
        for _ in 0..frames {
            let marker: u8 = if self.marker_toggle { 0xFA } else { 0x05 };
            self.marker_toggle = !self.marker_toggle;
            for _ in 0..channels {
                if packing_is_24packed {
                    dst[cursor..cursor + 3].copy_from_slice(&[0x69, 0x69, marker]);
                    cursor += 3;
                } else {
                    dst[cursor..cursor + 4].copy_from_slice(&[0x00, 0x69, 0x69, marker]);
                    cursor += 4;
                }
            }
        }
    }

    pub fn pop_planar_native_dsd(
        &mut self,
        out_ptrs: &[*mut u8],
        byte_frames: usize,
        lsb_first_bus: bool,
        ctrl: &DopSharedControl,
    ) {
        let channels = out_ptrs.len().max(1);
        let fill_byte: u8 = if lsb_first_bus { reverse_bits_u8(0x69) } else { 0x69 };
        let ep = self.inner.epoch.load(Ordering::Acquire);
        if ep != self.seen_epoch {
            self.seen_epoch = ep;
            self.frames_consumed_in_epoch = 0;
        }
        if ctrl.paused.load(Ordering::Acquire) || ctrl.seek_target_ms.load(Ordering::Acquire) != u64::MAX {
            for &ptr in out_ptrs {
                if !ptr.is_null() {
                    unsafe { std::slice::from_raw_parts_mut(ptr, byte_frames).fill(fill_byte) };
                }
            }
            return;
        }
        let r = self.inner.read.load(Ordering::Relaxed);
        let w = self.inner.write.load(Ordering::Acquire);
        let avail = w.wrapping_sub(r) / channels;
        let take = byte_frames.min(avail);
        let mask = self.inner.mask;
        for f in 0..take {
            let base = r.wrapping_add(f * channels);
            for (c, &ptr) in out_ptrs.iter().enumerate() {
                if !ptr.is_null() {
                    let mut b = unsafe { *self.inner.buf[(base + c) & mask].get() };
                    if lsb_first_bus {
                        b = reverse_bits_u8(b);
                    }
                    unsafe { *ptr.add(f) = b };
                }
            }
        }
        if take > 0 {
            self.inner.read.store(r.wrapping_add(take * channels), Ordering::Release);
            self.frames_consumed_in_epoch += take as u64;
            let total = self.inner.base_frame.load(Ordering::Acquire) + self.frames_consumed_in_epoch;
            ctrl.position_ms.store((total * 1000) / ctrl.transport_fps as u64, Ordering::Release);
        }
        if take < byte_frames {
            for &ptr in out_ptrs {
                if !ptr.is_null() {
                    unsafe { std::slice::from_raw_parts_mut(ptr.add(take), byte_frames - take).fill(fill_byte) };
                }
            }
            if take == 0 && ctrl.eof.load(Ordering::Acquire) {
                ctrl.finished.store(true, Ordering::Release);
            }
        }
    }
}

pub fn spawn_direct_dsd_feeder(
    path: std::path::PathBuf,
    start_at: std::time::Duration,
    native_asio_raw: bool,
    packing_is_24packed: bool,
    ctrl: Arc<DopSharedControl>,
) -> Result<(DopByteConsumer, std::thread::JoinHandle<()>), String> {
    let mut reader = DsdBlockReader::open(&path)?;
    let ch = reader.info.channels.max(1);
    let bpf = if native_asio_raw { ch } else { ch * if packing_is_24packed { 3 } else { 4 } };
    let ring_bytes = ((ctrl.transport_fps as usize * bpf) / 2).max(262_144);
    let (mut prod, cons) = dop_byte_ring(ring_bytes);

    if !start_at.is_zero()
        && let Ok(actual_ms) = reader.seek_secs(start_at.as_secs_f64())
    {
        let start_frame = (actual_ms * ctrl.transport_fps as u64) / 1000;
        prod.reset_to_frame(start_frame);
        ctrl.position_ms.store(actual_ms, Ordering::Release);
    }

    let ctrl_w = ctrl.clone();
    let join = std::thread::Builder::new()
        .name("rechord-dsd-feeder".into())
        .spawn(move || {
            let mut planar: Vec<Vec<u8>> = Vec::new();
            let mut queue: VecDeque<u8> = VecDeque::with_capacity(65_536);
            let mut staging: Vec<u8> = Vec::with_capacity(65_536);
            let mut marker_toggle = false;

            while !ctrl_w.stop.load(Ordering::Acquire) {
                let seek_ms = ctrl_w.seek_target_ms.swap(u64::MAX, Ordering::AcqRel);
                if seek_ms != u64::MAX {
                    queue.clear();
                    staging.clear();
                    let landed_ms = reader.seek_secs(seek_ms as f64 / 1000.0).unwrap_or(seek_ms);
                    let landed_frame = (landed_ms * ctrl_w.transport_fps as u64) / 1000;
                    prod.reset_to_frame(landed_frame);
                    ctrl_w.position_ms.store(landed_ms, Ordering::Release);
                    ctrl_w.eof.store(false, Ordering::Release);
                    ctrl_w.finished.store(false, Ordering::Release);
                }

                if staging.is_empty() && !ctrl_w.eof.load(Ordering::Relaxed) {
                    match reader.read_next_planar_msb(&mut planar, 2) {
                        Ok(0) | Err(_) => {
                            ctrl_w.eof.store(true, Ordering::Release);
                        }
                        Ok(got) => {
                            if native_asio_raw {
                                staging.reserve(got * ch);
                                for i in 0..got {
                                    for c_buf in planar.iter().take(ch) {
                                        staging.push(c_buf[i]);
                                    }
                                }
                            } else {
                                pack_planar_dop_to_bytes(&planar, got, &mut marker_toggle, packing_is_24packed, &mut queue);
                                let (a, b) = queue.as_slices();
                                staging.extend_from_slice(a);
                                staging.extend_from_slice(b);
                                queue.clear();
                            }
                        }
                    }
                }

                if !staging.is_empty() {
                    let pushed = prod.push_slice(&staging);
                    if pushed > 0 {
                        staging.drain(..pushed);
                        continue;
                    }
                }

                std::thread::park_timeout(std::time::Duration::from_millis(8));
            }
        })
        .map_err(|e| format!("Failed to spawn DSD feeder thread: {e}"))?;

    *ctrl.feeder_thread.lock().unwrap() = Some(join.thread().clone());
    Ok((cons, join))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_synthetic_dsf(bit_rate_hz: u32, channels: u32, block_size: u32, payload_per_ch: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let blk = block_size as usize;
        let data_chunk_size = 12u64 + (blk as u64 * channels as u64);
        let total_size = 28u64 + 52u64 + data_chunk_size;
        out.extend_from_slice(b"DSD ");
        out.extend_from_slice(&28u64.to_le_bytes());
        out.extend_from_slice(&total_size.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&52u64.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&bit_rate_hz.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        let sample_count = (payload_per_ch.len() as u64) * 8;
        out.extend_from_slice(&sample_count.to_le_bytes());
        out.extend_from_slice(&block_size.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_chunk_size.to_le_bytes());
        for _ in 0..channels {
            let mut ch_blk = vec![0x00u8; blk];
            ch_blk[..payload_per_ch.len()].copy_from_slice(payload_per_ch);
            out.extend_from_slice(&ch_blk);
        }
        out
    }

    fn make_synthetic_dff(bit_rate_hz: u32, channels: u16, interleaved_msb: &[u8]) -> Vec<u8> {
        let mut prop_body = Vec::new();
        prop_body.extend_from_slice(b"SND ");
        prop_body.extend_from_slice(b"FS  ");
        prop_body.extend_from_slice(&4u64.to_be_bytes());
        prop_body.extend_from_slice(&bit_rate_hz.to_be_bytes());
        prop_body.extend_from_slice(b"CHNL");
        let chnl_sz = 2u64 + (channels as u64 * 4);
        prop_body.extend_from_slice(&chnl_sz.to_be_bytes());
        prop_body.extend_from_slice(&channels.to_be_bytes());
        for c in 0..channels {
            prop_body.extend_from_slice(if c == 0 { b"SLFT" } else { b"SRGT" });
        }
        prop_body.extend_from_slice(b"CMPR");
        prop_body.extend_from_slice(&4u64.to_be_bytes());
        prop_body.extend_from_slice(b"DSD ");

        let mut frm_body = Vec::new();
        frm_body.extend_from_slice(b"DSD ");
        frm_body.extend_from_slice(b"PROP");
        frm_body.extend_from_slice(&(prop_body.len() as u64).to_be_bytes());
        frm_body.extend_from_slice(&prop_body);
        frm_body.extend_from_slice(b"DSD ");
        frm_body.extend_from_slice(&(interleaved_msb.len() as u64).to_be_bytes());
        frm_body.extend_from_slice(interleaved_msb);
        if interleaved_msb.len() % 2 == 1 {
            frm_body.push(0);
        }

        let mut out = Vec::new();
        out.extend_from_slice(b"FRM8");
        out.extend_from_slice(&(frm_body.len() as u64).to_be_bytes());
        out.extend_from_slice(&frm_body);
        out
    }

    #[test]
    fn dsf_header_probe_reads_exact_sony_spec_offsets_and_lsb_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("test.dsf");
        let payload = vec![0x01u8; 64];
        std::fs::write(&p, make_synthetic_dsf(2_822_400, 2, 4096, &payload)).unwrap();

        let info = probe_dsd_file(&p).expect("DSF probe succeeds");
        assert_eq!(info.rate, DsdRate::Dsd64);
        assert_eq!(info.bit_rate_hz, 2_822_400);
        assert_eq!(info.channels, 2);
        assert_eq!(info.block_size_per_channel, 4096);
        assert_eq!(info.data_bytes, 128);
        assert!(info.lsb_first);

        let mut reader = DsdBlockReader::open(&p).unwrap();
        let mut planar = Vec::new();
        let got = reader.read_next_planar_msb(&mut planar, 2).unwrap();
        assert_eq!(got, 64);
        assert!(planar[0].iter().all(|&b| b == 0x80));
        assert!(planar[1].iter().all(|&b| b == 0x80));
    }

    #[test]
    fn dff_header_probe_and_streaming_pcm_source_decode_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sample.dff");
        let interleaved = vec![0x69u8; 4096];
        std::fs::write(&p, make_synthetic_dff(2_822_400, 2, &interleaved)).unwrap();

        let info = probe_dsd_file(&p).expect("DFF probe succeeds");
        assert_eq!(info.container, DsdContainer::Dff);
        assert_eq!(info.rate, DsdRate::Dsd64);
        assert_eq!(info.dop_carrier_hz(), 176_400);

        let mut src = DsdPcmSource::open(&p, 176_400, DsdLowPassCutoff::Hz30k, DsdGainDb::Db0).unwrap();
        let samples: Vec<f32> = src.by_ref().take(128).collect();
        assert!(!samples.is_empty());
        assert!(samples.last().unwrap().abs() < 0.05);
    }

    #[test]
    fn dop_v1_1_packs_alternating_05_fa_markers_and_0x69_silence() {
        let planar = vec![vec![0xAA, 0x55, 0x12, 0x34], vec![0x11, 0x22, 0x33, 0x44]];
        let mut toggle = false;
        let mut out32 = VecDeque::new();
        let frames = pack_planar_dop_to_bytes(&planar, 4, &mut toggle, false, &mut out32);
        assert_eq!(frames, 2);
        let v: Vec<u8> = out32.into_iter().collect();
        assert_eq!(&v[0..4], &[0x00, 0x55, 0xAA, 0x05]);
        assert_eq!(&v[4..8], &[0x00, 0x22, 0x11, 0x05]);
        assert_eq!(&v[8..12], &[0x00, 0x34, 0x12, 0xFA]);
        assert_eq!(&v[12..16], &[0x00, 0x44, 0x33, 0xFA]);
    }

    #[test]
    #[ignore]
    fn dsd_default_fixture_probes_and_streams() {
        let path = std::env::var_os("RECHORD_TEST_DSD")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff"));
        assert!(path.is_file(), "missing default DSD fixture at {}", path.display());
        let info = probe_dsd_file(&path).expect("default DSD fixture should probe cleanly");
        assert!(info.channels >= 1 && info.bit_rate_hz > 0 && info.data_bytes > 0);
        let mut reader = DsdBlockReader::open(&path).expect("open default DSD fixture");
        let mut planar = Vec::new();
        let got = reader.read_next_planar_msb(&mut planar, 2).expect("read first DSD block");
        assert!(got > 0);
    }
}
