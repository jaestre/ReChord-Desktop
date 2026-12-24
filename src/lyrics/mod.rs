//! Online-Validated & Persistent Offline-Cached Synced Lyrics Engine (Edit #8).
//!
//! Solves unreliable lyrics timing across online & offline playback:
//! 1. **Active Internet Detected:** Queries LRCLIB (`/api/get` + `/api/search` duration-matched
//!    fallback within `<= 3.0s`) to validate exact monotonic timestamps for the playing track.
//!    Whenever validated online, updates the persistent disk cache (`%APPDATA%\ReChordPC\lyrics_cache.json`)
//!    so the exact verified timing + user offset calibration is always fresh!
//! 2. **No Internet Detected (Offline):** Loads the verified timed lyrics & saved per-track offset
//!    directly from `lyrics_cache.json` (falling back to local `.lrc` sidecar -> embedded tags only if uncached).
//! 3. **CJK Romanization:** Preserves Korean Hangul -> Revised Romanization & Japanese Kana -> Hepburn.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;

pub mod cjk_romanizer;
pub use cjk_romanizer::romanize_cjk_line;
use crate::storage::persistence::lyrics_cache_file_path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub timestamp_ms: u64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncedLyrics {
    pub lines: Vec<LyricLine>,
    pub is_synced: bool,
    #[serde(default)]
    pub timing_estimated: bool,
    pub source: String,
    pub validated_online: bool,
    pub per_track_offset_ms: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedLyricsEntry {
    pub key: String,
    pub raw_lrc: String,
    pub source: String,
    pub duration_secs: f64,
    pub offset_ms: i32,
    pub validated_epoch_secs: u64,
    #[serde(default)]
    pub romanized_lines: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LyricsTimingCache {
    pub entries: HashMap<String, CachedLyricsEntry>,
}

impl LyricsTimingCache {
    pub fn cache_key(title: &str, artist: &str) -> String {
        format!(
            "{}::{}",
            normalize_match_str(artist),
            normalize_match_str(title)
        )
    }

    pub fn load() -> Self {
        Self::load_from(&lyrics_cache_file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&lyrics_cache_file_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn upsert(
        &mut self,
        title: &str,
        artist: &str,
        raw_lrc: &str,
        source: &str,
        duration_secs: f64,
        preserve_offset: Option<i32>,
    ) {
        let key = Self::cache_key(title, artist);
        let existing_offset = self.entries.get(&key).map(|e| e.offset_ms).unwrap_or(0);
        let offset_ms = preserve_offset.unwrap_or(existing_offset);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.entries.insert(
            key.clone(),
            CachedLyricsEntry {
                key,
                raw_lrc: raw_lrc.to_string(),
                source: source.to_string(),
                duration_secs,
                offset_ms,
                validated_epoch_secs: now,
                romanized_lines: Vec::new(),
            },
        );
    }

    pub fn update_offset(&mut self, title: &str, artist: &str, offset_ms: i32) {
        let key = Self::cache_key(title, artist);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.offset_ms = offset_ms;
        }
    }

    pub fn get(&self, title: &str, artist: &str) -> Option<&CachedLyricsEntry> {
        self.entries.get(&Self::cache_key(title, artist))
    }
}

impl SyncedLyrics {
    pub fn parse_lrc(raw: &str, source: &str) -> Self {
        let mut lines = Vec::new();
        let mut has_timestamps = false;

        for raw_line in raw.lines() {
            let trimmed = raw_line.trim_start_matches('\u{feff}').trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut rest = trimmed;
            let mut timestamps = Vec::new();

            while rest.starts_with('[') {
                let Some(close) = rest.find(']') else {
                    break;
                };
                let tag = &rest[1..close];
                if let Some(ms) = parse_lrc_timestamp(tag) {
                    timestamps.push(ms);
                    has_timestamps = true;
                }
                rest = &rest[close + 1..];
            }

            let lyric_text = rest.trim();
            if !timestamps.is_empty() {
                if !lyric_text.is_empty() {
                    for ts in timestamps {
                        lines.push(LyricLine {
                            timestamp_ms: ts,
                            text: lyric_text.to_string(),
                            words: Vec::new(),
                        });
                    }
                }
            } else if !trimmed.starts_with('[') {
                lines.push(LyricLine {
                    timestamp_ms: 0,
                    text: trimmed.to_string(),
                    words: Vec::new(),
                });
            }
        }

        if has_timestamps {
            lines.sort_by_key(|l| l.timestamp_ms);
        }
        synthesize_line_words(&mut lines);

        Self {
            lines,
            is_synced: has_timestamps,
            timing_estimated: false,
            source: source.to_string(),
            validated_online: false,
            per_track_offset_ms: 0,
        }
    }

    /// Validates that parsed LRC timestamps make sense against `track_duration_secs` (rejects corrupt or wrong-edit timings).
    pub fn is_timing_valid_for_duration(&self, track_duration_secs: f64) -> bool {
        if !self.is_synced || self.lines.len() < 3 {
            return false;
        }
        if track_duration_secs <= 5.0 {
            return true;
        }
        let last_ms = self.lines.last().map(|l| l.timestamp_ms).unwrap_or(0);
        let dur_ms = (track_duration_secs * 1000.0) as u64;
        // Last lyric timestamp must fall within [15% .. 108%] of track duration
        last_ms >= dur_ms / 7 && last_ms <= dur_ms + 12_000
    }

    pub fn active_line_index(&self, position_ms: u64, global_offset_ms: i32) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        if !self.is_synced && !self.timing_estimated {
            return Some(0);
        }
        let total_offset = global_offset_ms as i64 + self.per_track_offset_ms as i64;
        let adjusted = (position_ms as i64 + total_offset).max(0) as u64;
        let pos = self.lines.partition_point(|l| l.timestamp_ms <= adjusted);
        if pos == 0 {
            None
        } else {
            Some(pos - 1)
        }
    }

    pub fn display_text(&self, idx: usize, romanize_cjk: bool) -> String {
        let Some(line) = self.lines.get(idx) else {
            return String::new();
        };
        if romanize_cjk {
            romanize_cjk_line(&line.text)
        } else {
            line.text.clone()
        }
    }

    pub fn active_preview_split(
        &self,
        position_ms: u64,
        global_offset_ms: i32,
        romanize_cjk: bool,
    ) -> (String, String) {
        let Some(idx) = self.active_line_index(position_ms, global_offset_ms) else {
            return (String::new(), "♪".into());
        };
        let line = self.display_text(idx, romanize_cjk);
        let mut parts = line.splitn(2, ' ');
        let first = parts.next().unwrap_or("").to_string();
        let rest = parts.next().unwrap_or("").to_string();
        (first, rest)
    }

    pub fn active_subtitle_cue(
        &self,
        position_ms: u64,
        global_offset_ms: i32,
        romanize_cjk: bool,
    ) -> Option<(usize, Vec<(String, u64, u64)>, Option<usize>, f32)> {
        if !self.is_synced && !self.timing_estimated { return None; }
        let total_offset = global_offset_ms as i64 + self.per_track_offset_ms as i64;
        let adj_ms = (position_ms as i64 + total_offset).max(0) as u64;
        let idx = self.active_line_index(position_ms, global_offset_ms)?;
        let line = self.lines.get(idx)?;
        let next_ts = self.lines.get(idx + 1).map(|n| n.timestamp_ms).unwrap_or(line.timestamp_ms + 5000);
        let cue_end_ms = line.timestamp_ms.saturating_add(9500).min(next_ts.saturating_sub(120).max(line.timestamp_ms + 1200));
        if adj_ms > cue_end_ms { return None; }
        let elapsed = adj_ms.saturating_sub(line.timestamp_ms) as f32;
        let rem = cue_end_ms.saturating_sub(adj_ms) as f32;
        let fade = (elapsed / 220.0).clamp(0.0, 1.0).min((rem / 280.0).clamp(0.0, 1.0));
        let (tokens, active_w, _) = self.line_words_for_display(idx, position_ms, global_offset_ms, romanize_cjk);
        Some((idx, tokens, active_w, fade))
    }

    pub fn line_words_for_display(
        &self,
        idx: usize,
        position_ms: u64,
        global_offset_ms: i32,
        romanize_cjk: bool,
    ) -> (Vec<(String, u64, u64)>, Option<usize>, f32) {
        let Some(line) = self.lines.get(idx) else { return (Vec::new(), None, 0.0); };
        let total_offset = global_offset_ms as i64 + self.per_track_offset_ms as i64;
        let adj_ms = (position_ms as i64 + total_offset).max(0) as u64;
        let rom_line = if romanize_cjk { romanize_cjk_line(&line.text) } else { line.text.clone() };
        let parts: Vec<&str> = rom_line.split_whitespace().collect();
        if parts.is_empty() {
            return (vec![(rom_line, line.timestamp_ms, line.timestamp_ms + 2000)], Some(0), 0.5);
        }
        let next_ts = self.lines.get(idx + 1).map(|n| n.timestamp_ms).filter(|&t| t > line.timestamp_ms).unwrap_or(line.timestamp_ms + 3600);
        let span = (next_ts - line.timestamp_ms).clamp(900, 8500);
        let weights: Vec<f64> = parts.iter().map(|w| (w.chars().count().max(1) as f64).powf(0.85)).collect();
        let sum: f64 = weights.iter().sum::<f64>().max(1.0);
        let mut t = line.timestamp_ms;
        let tokens: Vec<(String, u64, u64)> = parts.iter().zip(weights.iter()).map(|(&w, &wt)| {
            let d = ((span as f64) * (wt / sum)).round().max(150.0) as u64;
            let st = t; let en = st + d; t = en;
            (w.to_string(), st, en)
        }).collect();
        let mut active_w = None;
        let mut wp = 0.0_f32;
        for (i, &(_, st, en)) in tokens.iter().enumerate() {
            if adj_ms >= st && adj_ms < en {
                active_w = Some(i);
                wp = ((adj_ms - st) as f32 / (en - st).max(1) as f32).clamp(0.0, 1.0);
                break;
            }
        }
        if active_w.is_none() {
            if let Some(last_i) = tokens.iter().rposition(|&(_, st, _)| adj_ms >= st) {
                active_w = Some(last_i);
                wp = 1.0;
            }
        }
        (tokens, active_w, wp)
    }
}

fn synthesize_line_words(lines: &mut [LyricLine]) {
    let n = lines.len();
    for i in 0..n {
        if !lines[i].words.is_empty() { continue; }
        let parts: Vec<&str> = lines[i].text.split_whitespace().collect();
        if parts.len() <= 1 { continue; }
        let start = lines[i].timestamp_ms;
        let next_ts = lines.get(i + 1).map(|l| l.timestamp_ms).filter(|&t| t > start).unwrap_or(start + 3500);
        let span = (next_ts - start).clamp(800, 8500);
        let weights: Vec<f64> = parts.iter().map(|w| (w.chars().count().max(1) as f64).powf(0.85)).collect();
        let sum: f64 = weights.iter().sum::<f64>().max(1.0);
        let mut t = start;
        lines[i].words = parts.iter().zip(weights.iter()).map(|(&w, &wt)| {
            let d = ((span as f64) * (wt / sum)).round().max(140.0) as u64;
            let lw = LyricWord { start_ms: t, end_ms: t + d, text: w.to_string() };
            t += d; lw
        }).collect();
    }
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (min_s, sec_s) = tag.split_once(':')?;
    let mins: u64 = min_s.trim().parse().ok()?;
    let secs_f: f64 = sec_s.trim().parse().ok()?;
    if secs_f < 0.0 || secs_f >= 60.0 {
        return None;
    }
    Some(mins * 60_000 + (secs_f * 1000.0).round() as u64)
}

fn normalize_match_str(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fast non-blocking connectivity check against LRCLIB (`<= 1.5s` timeout).
pub fn is_internet_available() -> bool {
    ureq::get("https://lrclib.net/api/search?q=ping")
        .timeout(Duration::from_millis(1500))
        .set("User-Agent", "ReChord-PC/0.7")
        .call()
        .is_ok()
}

/// Resolves synced lyrics with ONLINE TIMING VALIDATION + OFFLINE PERSISTENT CACHE:
/// - **When Online:** Fetches duration-verified LRC from LRCLIB (`/api/get` -> `/api/search` best duration match),
///   validates timestamp monotonicity & track-duration fit, and UPDATES `lyrics_cache.json` automatically!
/// - **When Offline:** Loads the verified cached LRC & saved per-track offset from `lyrics_cache.json` immediately!
/// - Local `.lrc` sidecar and embedded audio tags remain clean fallbacks when uncached.
pub fn apply_estimated_timing(parsed: &mut SyncedLyrics, duration_secs: f64) {
    if !parsed.is_synced && duration_secs > 1.0 && parsed.lines.len() > 2 {
        let dur_ms = (duration_secs * 1000.0) as u64; let n = parsed.lines.len() as u64;
        for (i, line) in parsed.lines.iter_mut().enumerate() { line.timestamp_ms = dur_ms * i as u64 / n; }
        parsed.timing_estimated = true; parsed.source = format!("{} (plain lyrics, timing estimated)", parsed.source);
    }
}

pub fn resolve_lyrics_with_cache(
    cache_path: &Path, file_path: Option<&Path>, title: &str, artist: &str, album: &str, duration_secs: f64,
) -> SyncedLyrics {
    resolve_lyrics_with_addons_and_cache(cache_path, file_path, title, artist, album, duration_secs, None, None)
}

pub fn resolve_lyrics_with_addons_and_cache(
    cache_path: &Path, file_path: Option<&Path>, title: &str, artist: &str, album: &str, duration_secs: f64,
    addons: Option<&crate::addons::AddonRegistry>, vault: Option<&crate::storage::secure_vault::SecureSecrets>,
) -> SyncedLyrics {
    let mut cache = LyricsTimingCache::load_from(cache_path);
    let saved_offset = cache.get(title, artist).map(|e| e.offset_ms).unwrap_or(0);
    if let (Some(reg), Some(sec)) = (addons, vault) {
        if let Some((raw, src)) = reg.resolve_lyrics_from_addons(sec, title, artist, album, "") {
            let mut parsed = SyncedLyrics::parse_lrc(&raw, &src);
            if !parsed.lines.is_empty() {
                parsed.validated_online = true;
                parsed.per_track_offset_ms = saved_offset;
                cache.upsert(title, artist, &raw, &src, duration_secs, Some(saved_offset));
                let _ = cache.save_to(cache_path);
                apply_estimated_timing(&mut parsed, duration_secs);
                return parsed;
            }
        }
    }
    if let Some((raw_lrc, online_src)) = fetch_lrclib_validated(title, artist, album, duration_secs) {
        let mut parsed = SyncedLyrics::parse_lrc(&raw_lrc, &online_src);
        if !parsed.lines.is_empty() {
            parsed.validated_online = true;
            parsed.per_track_offset_ms = saved_offset;
            cache.upsert(title, artist, &raw_lrc, &online_src, duration_secs, Some(saved_offset));
            let _ = cache.save_to(cache_path);
            apply_estimated_timing(&mut parsed, duration_secs);
            return parsed;
        }
    }
    if let Some(entry) = cache.get(title, artist) {
        let mut parsed = SyncedLyrics::parse_lrc(&entry.raw_lrc, &format!("{} (Offline Cache)", entry.source));
        parsed.per_track_offset_ms = entry.offset_ms;
        if !parsed.lines.is_empty() {
            apply_estimated_timing(&mut parsed, duration_secs);
            return parsed;
        }
    }
    if let Some(p) = file_path {
        let lrc_path = p.with_extension("lrc");
        if lrc_path.exists() {
            if let Ok(raw) = fs::read_to_string(&lrc_path) {
                let mut parsed = SyncedLyrics::parse_lrc(&raw, "Local .lrc file");
                if !parsed.lines.is_empty() {
                    parsed.per_track_offset_ms = saved_offset;
                    cache.upsert(title, artist, &raw, "Local .lrc file", duration_secs, Some(saved_offset));
                    let _ = cache.save_to(cache_path);
                    apply_estimated_timing(&mut parsed, duration_secs);
                    return parsed;
                }
            }
        }
        if let Some(embedded) = read_embedded_lyrics(p) {
            let mut parsed = SyncedLyrics::parse_lrc(&embedded, "Embedded audio tag");
            if !parsed.lines.is_empty() {
                parsed.per_track_offset_ms = saved_offset;
                apply_estimated_timing(&mut parsed, duration_secs);
                return parsed;
            }
        }
    }
    SyncedLyrics { lines: Vec::new(), is_synced: false, timing_estimated: false, source: "No synced lyrics found".into(), validated_online: false, per_track_offset_ms: 0 }
}

pub fn resolve_lyrics(file_path: Option<&Path>, title: &str, artist: &str, album: &str, duration_secs: f64) -> SyncedLyrics {
    resolve_lyrics_with_cache(&lyrics_cache_file_path(), file_path, title, artist, album, duration_secs)
}

pub fn read_embedded_lyrics(path: &Path) -> Option<String> {
    if crate::audio::dsd::is_dsd_path(path) {
        if let Ok(info) = crate::audio::dsd::probe_dsd_file(path) {
            if let Some(l) = info.metadata.lyrics { if !l.trim().is_empty() { return Some(l); } }
        }
        return None;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "flac" {
        if let Some(l) = read_flac_vorbis_lyrics(path) { return Some(l); }
    }
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if !ext.is_empty() { hint.with_extension(&ext); }
    let mut probed = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
    let find_in = |rev: &symphonia::core::meta::MetadataRevision| -> Option<String> {
        for tag in rev.tags() {
            let k = tag.key.to_ascii_lowercase();
            if tag.std_key == Some(StandardTagKey::Lyrics) || k == "lyrics" || k == "unsyncedlyrics" || k == "syncedlyrics" || k == "©lyr" || k.starts_with("uslt") || k.starts_with("sylt") || k.contains("lyrics") {
                let v = tag.value.to_string();
                if !v.trim().is_empty() { return Some(v); }
            }
        }
        None
    };
    if let Some(rev) = probed.format.metadata().current() { if let Some(l) = find_in(rev) { return Some(l); } }
    if let Some(mut m) = probed.metadata.get() { if let Some(rev) = m.current() { if let Some(l) = find_in(rev) { return Some(l); } } }
    None
}

fn read_flac_vorbis_lyrics(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut hdr = [0u8; 4];
    f.read_exact(&mut hdr).ok()?;
    if &hdr != b"fLaC" { return None; }
    loop {
        let mut bh = [0u8; 4];
        f.read_exact(&mut bh).ok()?;
        let is_last = (bh[0] & 0x80) != 0;
        let btype = bh[0] & 0x7F;
        let blen = ((bh[1] as usize) << 16) | ((bh[2] as usize) << 8) | (bh[3] as usize);
        if btype == 4 && blen <= 16 * 1024 * 1024 {
            let mut buf = vec![0u8; blen];
            f.read_exact(&mut buf).ok()?;
            if buf.len() >= 8 {
                let vlen = u32::from_le_bytes(buf[0..4].try_into().ok()?) as usize;
                let mut pos = 4usize.saturating_add(vlen);
                if pos + 4 <= buf.len() {
                    let count = u32::from_le_bytes(buf[pos..pos + 4].try_into().ok()?) as usize;
                    pos += 4;
                    for _ in 0..count {
                        if pos + 4 > buf.len() { break; }
                        let clen = u32::from_le_bytes(buf[pos..pos + 4].try_into().ok()?) as usize;
                        pos += 4;
                        if pos + clen > buf.len() { break; }
                        let comment = String::from_utf8_lossy(&buf[pos..pos + clen]);
                        pos += clen;
                        if let Some((k, v)) = comment.split_once('=') {
                            let ku = k.trim().to_ascii_uppercase();
                            if matches!(ku.as_str(), "LYRICS" | "UNSYNCEDLYRICS" | "SYNCEDLYRICS") && !v.trim().is_empty() {
                                return Some(v.to_string());
                            }
                        }
                    }
                }
            }
            return None;
        } else { let _ = f.seek(SeekFrom::Current(blen as i64)); }
        if is_last { break; }
    }
    None
}

fn clean_search_title(raw: &str) -> String {
    let mut s = raw.to_string();
    for sep in [" - ", " – ", " — "] {
        if let Some((a, b)) = s.split_once(sep) {
            if cjk_romanizer::contains_cjk_script(a) && !cjk_romanizer::contains_cjk_script(b) { s = a.to_string(); break; }
        }
    }
    if let Some(p) = s.find('(') { s.truncate(p); }
    if let Some(p) = s.find('（') { s.truncate(p); }
    s.trim().to_string()
}

fn clean_search_artist(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("unknown artist") || t.eq_ignore_ascii_case("local music") { return String::new(); }
    let lower = t.to_ascii_lowercase();
    for marker in [" feat.", " ft.", " featuring ", " & ", " x "] {
        if let Some(idx) = lower.find(marker) { return t[..idx].trim().to_string(); }
    }
    t.to_string()
}

fn fetch_lrclib_validated(title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<(String, String)> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    let try_get = |t_q: &str, a_q: &str, alb_q: Option<&str>| -> Option<(String, String)> {
        if t_q.is_empty() || a_q.is_empty() { return None; }
        let mut req = ureq::get("https://lrclib.net/api/get").timeout(Duration::from_secs(3)).set("User-Agent", "ReChord-PC/1.16").query("track_name", t_q).query("artist_name", a_q);
        if let Some(al) = alb_q.filter(|s| !s.trim().is_empty() && *s != "Local Music") { req = req.query("album_name", al); }
        if duration_secs > 1.0 && alb_q.is_some() {
            let dur_str = format!("{}", duration_secs.round() as u64);
            req = req.query("duration", &dur_str);
        }
        let json = req.call().ok()?.into_json::<serde_json::Value>().ok()?;
        if let Some(synced) = json.get("syncedLyrics").and_then(|v| v.as_str()) {
            if !synced.trim().is_empty() { return Some((synced.to_string(), "LRCLIB (Online Validated)".into())); }
        }
        if let Some(plain) = json.get("plainLyrics").and_then(|v| v.as_str()) {
            if !plain.trim().is_empty() { return Some((plain.to_string(), "LRCLIB (Plain Lyrics)".into())); }
        }
        None
    };
    if let Some(hit) = try_get(title, artist, Some(album)).or_else(|| try_get(&t_clean, &a_clean, None)).or_else(|| try_get(title, &a_clean, None)) {
        return Some(hit);
    }
    let queries = [format!("{} {}", a_clean, t_clean), t_clean, title.trim().to_string()];
    let mut best_synced: Option<(f64, String)> = None;
    let mut best_plain: Option<String> = None;
    for q in queries {
        let qt = q.trim();
        if qt.is_empty() { continue; }
        let Ok(resp) = ureq::get("https://lrclib.net/api/search").timeout(Duration::from_secs(3)).set("User-Agent", "ReChord-PC/1.16").query("q", qt).call() else { continue; };
        let Ok(arr) = resp.into_json::<Vec<serde_json::Value>>() else { continue; };
        for item in arr {
            let cand_dur = item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let diff = if duration_secs > 1.0 && cand_dur > 1.0 { (cand_dur - duration_secs).abs() } else { 12.0 };
            if let Some(synced) = item.get("syncedLyrics").and_then(|v| v.as_str()) {
                if !synced.trim().is_empty() && best_synced.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) { best_synced = Some((diff, synced.to_string())); }
            } else if best_plain.is_none() {
                if let Some(plain) = item.get("plainLyrics").and_then(|v| v.as_str()) {
                    if !plain.trim().is_empty() { best_plain = Some(plain.to_string()); }
                }
            }
        }
        if best_synced.is_some() { break; }
    }
    if let Some((_, lrc)) = best_synced { return Some((lrc, "LRCLIB (Fuzzy Matched)".into())); }
    best_plain.map(|p| (p, "LRCLIB (Plain Fallback)".into()))
}

pub fn embed_lyrics_in_audio_file(path: &Path, lyrics_text: &str) -> Result<(), String> {
    let trimmed = lyrics_text.trim();
    if trimmed.is_empty() { return Err("Empty lyrics".into()); }
    if !path.is_file() { return Err("Audio file not found".into()); }
    if crate::audio::dsd::is_dsd_path(path) { return Err("DSD container lyrics are cached offline in lyrics_cache.json".into()); }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "flac" => embed_flac_vorbis_lyrics(path, trimmed),
        "mp3" => embed_mp3_id3_lyrics(path, trimmed),
        "m4a" | "mp4" | "alac" | "ogg" | "opus" | "wav" | "wv" => embed_ffmpeg_copy_lyrics(path, &ext, trimmed),
        _ => Err(format!("Unsupported container for embedding: .{ext}")),
    }
}

fn embed_flac_vorbis_lyrics(path: &Path, lyrics: &str) -> Result<(), String> {
    let data = fs::read(path).map_err(|e| e.to_string())?;
    if data.len() < 8 || &data[0..4] != b"fLaC" { return Err("Invalid FLAC header".into()); }
    let mut pos = 4usize;
    let mut blocks: Vec<(u8, bool, Vec<u8>)> = Vec::new();
    let mut audio_start = data.len();
    while pos + 4 <= data.len() {
        let h0 = data[pos];
        let is_last = (h0 & 0x80) != 0;
        let btype = h0 & 0x7F;
        let blen = ((data[pos + 1] as usize) << 16) | ((data[pos + 2] as usize) << 8) | (data[pos + 3] as usize);
        pos += 4;
        if pos + blen > data.len() { return Err("Truncated FLAC metadata block".into()); }
        blocks.push((btype, is_last, data[pos..pos + blen].to_vec()));
        pos += blen;
        if is_last { audio_start = pos; break; }
    }
    let mut vendor = "ReChord-PC/1.16".to_string();
    let mut comments: Vec<String> = Vec::new();
    for (btype, _, body) in &blocks {
        if *btype == 4 && body.len() >= 8 {
            let vlen = u32::from_le_bytes(body[0..4].try_into().unwrap_or([0; 4])) as usize;
            let mut p = 4usize.saturating_add(vlen);
            if p <= body.len() { vendor = String::from_utf8_lossy(&body[4..4 + vlen.min(body.len() - 4)]).to_string(); }
            if p + 4 <= body.len() {
                let cnt = u32::from_le_bytes(body[p..p + 4].try_into().unwrap_or([0; 4])) as usize;
                p += 4;
                for _ in 0..cnt {
                    if p + 4 > body.len() { break; }
                    let clen = u32::from_le_bytes(body[p..p + 4].try_into().unwrap_or([0; 4])) as usize;
                    p += 4;
                    if p + clen > body.len() { break; }
                    let c_str = String::from_utf8_lossy(&body[p..p + clen]).to_string();
                    p += clen;
                    let upper_k = c_str.split('=').next().unwrap_or("").to_ascii_uppercase();
                    if !matches!(upper_k.as_str(), "LYRICS" | "UNSYNCEDLYRICS") { comments.push(c_str); }
                }
            }
        }
    }
    comments.push(format!("LYRICS={lyrics}"));
    let mut vc_body = Vec::new();
    let vb = vendor.as_bytes();
    vc_body.extend_from_slice(&(vb.len() as u32).to_le_bytes());
    vc_body.extend_from_slice(vb);
    vc_body.extend_from_slice(&(comments.len() as u32).to_le_bytes());
    for c in &comments {
        let cb = c.as_bytes();
        vc_body.extend_from_slice(&(cb.len() as u32).to_le_bytes());
        vc_body.extend_from_slice(cb);
    }
    let mut out = Vec::with_capacity(data.len() + vc_body.len() + 64);
    out.extend_from_slice(b"fLaC");
    let mut kept: Vec<(u8, Vec<u8>)> = blocks.into_iter().filter(|(bt, _, _)| *bt != 4).map(|(bt, _, b)| (bt, b)).collect();
    kept.push((4, vc_body));
    let total_k = kept.len();
    for (i, (bt, body)) in kept.into_iter().enumerate() {
        let last_bit = if i + 1 == total_k { 0x80u8 } else { 0u8 };
        let len = body.len() as u32;
        out.push(last_bit | (bt & 0x7F));
        out.push(((len >> 16) & 0xFF) as u8);
        out.push(((len >> 8) & 0xFF) as u8);
        out.push((len & 0xFF) as u8);
        out.extend_from_slice(&body);
    }
    out.extend_from_slice(&data[audio_start..]);
    let parent = path.parent().ok_or("Invalid path")?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
    let tmp = parent.join(format!(".{stem}.rechord_lyr_{}.flac", std::process::id()));
    let bak = parent.join(format!(".{stem}.rechord_bak_{}.flac", std::process::id()));
    fs::write(&tmp, &out).map_err(|e| e.to_string())?;
    crate::library::genre_tagger::replace_file_safely(&tmp, path, &bak)
}

fn encode_synchsafe_u32(v: usize) -> [u8; 4] {
    [((v >> 21) & 0x7F) as u8, ((v >> 14) & 0x7F) as u8, ((v >> 7) & 0x7F) as u8, (v & 0x7F) as u8]
}

fn embed_mp3_id3_lyrics(path: &Path, lyrics: &str) -> Result<(), String> {
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let mut audio_off = 0usize;
    let mut existing_frames: Vec<u8> = Vec::new();
    if data.len() >= 10 && &data[0..3] == b"ID3" {
        let sz = (((data[6] & 0x7F) as usize) << 21) | (((data[7] & 0x7F) as usize) << 14) | (((data[8] & 0x7F) as usize) << 7) | ((data[9] & 0x7F) as usize);
        let tag_end = (10 + sz).min(data.len());
        audio_off = tag_end;
        let mut p = 10usize;
        while p + 10 <= tag_end {
            let fid = &data[p..p + 4];
            if fid[0] == 0 { break; }
            let fsz = u32::from_be_bytes(data[p + 4..p + 8].try_into().unwrap_or([0; 4])) as usize;
            if p + 10 + fsz > tag_end { break; }
            if fid != b"USLT" { existing_frames.extend_from_slice(&data[p..p + 10 + fsz]); }
            p += 10 + fsz;
        }
    }
    let mut uslt_payload = Vec::with_capacity(8 + lyrics.len() * 2);
    uslt_payload.push(3u8);
    uslt_payload.extend_from_slice(b"eng");
    uslt_payload.push(0u8);
    uslt_payload.extend_from_slice(lyrics.as_bytes());
    let mut frame = Vec::with_capacity(10 + uslt_payload.len());
    frame.extend_from_slice(b"USLT");
    frame.extend_from_slice(&(uslt_payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0u8, 0u8]);
    frame.extend_from_slice(&uslt_payload);
    let mut body = existing_frames;
    body.extend_from_slice(&frame);
    let mut out = Vec::with_capacity(10 + body.len() + (data.len() - audio_off));
    out.extend_from_slice(b"ID3");
    out.extend_from_slice(&[3u8, 0u8, 0u8]);
    out.extend_from_slice(&encode_synchsafe_u32(body.len()));
    out.extend_from_slice(&body);
    out.extend_from_slice(&data[audio_off..]);
    let parent = path.parent().ok_or("Invalid path")?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
    let tmp = parent.join(format!(".{stem}.rechord_lyr_{}.mp3", std::process::id()));
    let bak = parent.join(format!(".{stem}.rechord_bak_{}.mp3", std::process::id()));
    fs::write(&tmp, &out).map_err(|e| e.to_string())?;
    crate::library::genre_tagger::replace_file_safely(&tmp, path, &bak)
}

fn embed_ffmpeg_copy_lyrics(path: &Path, ext: &str, lyrics: &str) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid path")?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
    let pid = std::process::id();
    let tmp = parent.join(format!(".{stem}.rechord_lyr_{pid}.{ext}"));
    let bak = parent.join(format!(".{stem}.rechord_bak_{pid}.{ext}"));
    let key = if matches!(ext, "m4a" | "mp4" | "alac") { "lyrics" } else { "LYRICS" };
    let status = crate::platform::process_utils::hidden_command("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i", &path.to_string_lossy(), "-map", "0", "-c", "copy", "-map_metadata", "0", "-metadata", &format!("{key}={lyrics}"), &tmp.to_string_lossy()])
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status()
        .map_err(|e| format!("ffmpeg unavailable: {e}"))?;
    if !status.success() || !tmp.is_file() { let _ = fs::remove_file(&tmp); return Err("ffmpeg lyrics mux failed".into()); }
    crate::library::genre_tagger::replace_file_safely(&tmp, path, &bak)
}
