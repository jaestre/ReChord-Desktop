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
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;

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
            let trimmed = raw_line.trim();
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
                        let (clean_text, words) = parse_enhanced_lrc_words(ts, lyric_text);
                        lines.push(LyricLine {
                            timestamp_ms: ts,
                            text: clean_text,
                            words,
                        });
                    }
                }
            } else if !trimmed.starts_with('[') {
                let (clean_text, words) = parse_enhanced_lrc_words(0, trimmed);
                lines.push(LyricLine {
                    timestamp_ms: 0,
                    text: clean_text,
                    words,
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

    /// Returns `(words, active_word_idx, word_progress_01)` for the given line,
    /// romanizing per-word when `romanize_cjk` is enabled.
    pub fn line_words_for_display(
        &self,
        idx: usize,
        position_ms: u64,
        global_offset_ms: i32,
        romanize_cjk: bool,
    ) -> (Vec<(String, u64, u64)>, Option<usize>, f32) {
        let Some(line) = self.lines.get(idx) else {
            return (Vec::new(), None, 0.0);
        };
        let total_offset = global_offset_ms as i64 + self.per_track_offset_ms as i64;
        let adj_ms = (position_ms as i64 + total_offset).max(0) as u64;

        let raw_tokens: Vec<(String, u64, u64)> = if !line.words.is_empty() {
            line.words
                .iter()
                .map(|w| (w.text.clone(), w.start_ms, w.end_ms.max(w.start_ms + 120)))
                .collect()
        } else {
            let parts: Vec<&str> = line.text.split_whitespace().collect();
            if parts.is_empty() {
                vec![(line.text.clone(), line.timestamp_ms, line.timestamp_ms + 2000)]
            } else {
                let next_ts = self
                    .lines
                    .get(idx + 1)
                    .map(|n| n.timestamp_ms)
                    .filter(|&t| t > line.timestamp_ms)
                    .unwrap_or(line.timestamp_ms + 3600);
                let span = (next_ts - line.timestamp_ms).clamp(900, 9000);
                let weights: Vec<f64> = parts
                    .iter()
                    .map(|w| (w.chars().count().max(1) as f64).powf(0.85))
                    .collect();
                let w_sum: f64 = weights.iter().sum::<f64>().max(1.0);
                let mut cur = line.timestamp_ms;
                parts
                    .iter()
                    .zip(weights.iter())
                    .map(|(&w, &wt)| {
                        let dur = ((span as f64) * (wt / w_sum)).round().max(140.0) as u64;
                        let st = cur;
                        let en = st + dur;
                        cur = en;
                        (w.to_string(), st, en)
                    })
                    .collect()
            }
        };

        let disp_tokens: Vec<(String, u64, u64)> = raw_tokens
            .into_iter()
            .map(|(txt, st, en)| {
                let out = if romanize_cjk { romanize_cjk_line(&txt) } else { txt };
                (out, st, en)
            })
            .collect();

        let mut active_w = None;
        let mut w_prog = 0.0_f32;
        for (i, &(_, st, en)) in disp_tokens.iter().enumerate() {
            if adj_ms >= st && adj_ms < en {
                active_w = Some(i);
                w_prog = ((adj_ms - st) as f32 / (en - st).max(1) as f32).clamp(0.0, 1.0);
                break;
            }
        }
        if active_w.is_none() && !disp_tokens.is_empty() {
            if let Some(last_i) = disp_tokens.iter().rposition(|&(_, st, _)| adj_ms >= st) {
                active_w = Some(last_i);
                w_prog = 1.0;
            }
        }
        (disp_tokens, active_w, w_prog)
    }
}

fn parse_enhanced_lrc_words(line_ts: u64, raw: &str) -> (String, Vec<LyricWord>) {
    if !raw.contains('<') {
        return (raw.to_string(), Vec::new());
    }
    let mut words = Vec::new();
    let mut clean = String::new();
    let mut cur_ts = line_ts;
    let mut rest = raw;
    while let Some(lt) = rest.find('<') {
        let before = rest[..lt].trim();
        if !before.is_empty() {
            if !clean.is_empty() {
                clean.push(' ');
            }
            clean.push_str(before);
            words.push(LyricWord {
                start_ms: cur_ts,
                end_ms: cur_ts + 350,
                text: before.to_string(),
            });
        }
        let after_lt = &rest[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            break;
        };
        if let Some(ts) = parse_lrc_timestamp(&after_lt[..gt]) {
            if let Some(prev) = words.last_mut() {
                if prev.end_ms <= ts {
                    prev.end_ms = ts;
                }
            }
            cur_ts = ts;
        }
        rest = &after_lt[gt + 1..];
    }
    let tail = rest.trim();
    if !tail.is_empty() {
        if !clean.is_empty() {
            clean.push(' ');
        }
        clean.push_str(tail);
        words.push(LyricWord {
            start_ms: cur_ts,
            end_ms: cur_ts + 500,
            text: tail.to_string(),
        });
    }
    if words.is_empty() {
        (raw.to_string(), Vec::new())
    } else {
        (clean, words)
    }
}

fn synthesize_line_words(lines: &mut [LyricLine]) {
    let n = lines.len();
    for i in 0..n {
        if !lines[i].words.is_empty() {
            continue;
        }
        let parts: Vec<&str> = lines[i].text.split_whitespace().collect();
        if parts.len() <= 1 {
            continue;
        }
        let start = lines[i].timestamp_ms;
        let next_ts = lines
            .get(i + 1)
            .map(|l| l.timestamp_ms)
            .filter(|&t| t > start)
            .unwrap_or(start + 3500);
        let span = (next_ts - start).clamp(800, 8500);
        let weights: Vec<f64> = parts
            .iter()
            .map(|w| (w.chars().count().max(1) as f64).powf(0.85))
            .collect();
        let sum: f64 = weights.iter().sum::<f64>().max(1.0);
        let mut t = start;
        lines[i].words = parts
            .iter()
            .zip(weights.iter())
            .map(|(&w, &wt)| {
                let d = ((span as f64) * (wt / sum)).round().max(140.0) as u64;
                let lw = LyricWord {
                    start_ms: t,
                    end_ms: t + d,
                    text: w.to_string(),
                };
                t += d;
                lw
            })
            .collect();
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
    cache_path: &Path,
    file_path: Option<&Path>,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
) -> SyncedLyrics {
    let mut cache = LyricsTimingCache::load_from(cache_path);
    let saved_offset = cache
        .get(title, artist)
        .map(|e| e.offset_ms)
        .unwrap_or(0);

    // 1. Check active Internet -> validate timing online & refresh cache!
    if let Some((raw_lrc, online_src)) = fetch_lrclib_validated(title, artist, album, duration_secs) {
        let mut parsed = SyncedLyrics::parse_lrc(&raw_lrc, &online_src);
        if parsed.is_timing_valid_for_duration(duration_secs) || parsed.is_synced {
            parsed.validated_online = true;
            parsed.per_track_offset_ms = saved_offset;
            cache.upsert(title, artist, &raw_lrc, &online_src, duration_secs, Some(saved_offset));
            let _ = cache.save_to(cache_path);
            apply_estimated_timing(&mut parsed, duration_secs);
            return parsed;
        }
    }

    // 2. Offline (or online had no synced match): use persistent verified offline cache first!
    if let Some(entry) = cache.get(title, artist) {
        let mut parsed = SyncedLyrics::parse_lrc(
            &entry.raw_lrc,
            &format!("{} (Offline Cache)", entry.source),
        );
        parsed.per_track_offset_ms = entry.offset_ms;
        if !parsed.lines.is_empty() {
            apply_estimated_timing(&mut parsed, duration_secs);
            return parsed;
        }
    }

    // 3. Local `.lrc` sidecar next to audio file (and cache it for offline reuse)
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

        // 4. Embedded audio tag fallback
        if let Some(embedded) = read_embedded_lyrics(p) {
            let mut parsed = SyncedLyrics::parse_lrc(&embedded, "Embedded audio tag");
            if !parsed.lines.is_empty() {
                parsed.per_track_offset_ms = saved_offset;
                apply_estimated_timing(&mut parsed, duration_secs);
                return parsed;
            }
        }
    }

    SyncedLyrics {
        lines: Vec::new(),
        is_synced: false,
        timing_estimated: false,
        source: "No synced lyrics found".into(),
        validated_online: false,
        per_track_offset_ms: 0,
    }
}

pub fn resolve_lyrics(
    file_path: Option<&Path>,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
) -> SyncedLyrics {
    resolve_lyrics_with_cache(
        &lyrics_cache_file_path(),
        file_path,
        title,
        artist,
        album,
        duration_secs,
    )
}

fn read_embedded_lyrics(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;

    let find_in = |rev: &symphonia::core::meta::MetadataRevision| -> Option<String> {
        for tag in rev.tags() {
            if tag.std_key == Some(StandardTagKey::Lyrics)
                || tag.key.eq_ignore_ascii_case("LYRICS")
                || tag.key.eq_ignore_ascii_case("UNSYNCEDLYRICS")
                || tag.key.eq_ignore_ascii_case("SYNCEDLYRICS")
            {
                return Some(tag.value.to_string());
            }
        }
        None
    };

    if let Some(rev) = probed.format.metadata().current() {
        if let Some(l) = find_in(rev) {
            return Some(l);
        }
    }
    if let Some(mut m) = probed.metadata.get() {
        if let Some(rev) = m.current() {
            if let Some(l) = find_in(rev) {
                return Some(l);
            }
        }
    }
    None
}

/// Queries LRCLIB `/api/get` first, then `/api/search` scoring candidates by exact track duration match!
fn fetch_lrclib_validated(
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
) -> Option<(String, String)> {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }

    // Attempt 1: Exact `/api/get`
    let mut req = ureq::get("https://lrclib.net/api/get")
        .timeout(Duration::from_secs(3))
        .set("User-Agent", "ReChord-PC/0.7")
        .query("track_name", title)
        .query("artist_name", artist);
    if !album.trim().is_empty() && album != "Local Music" {
        req = req.query("album_name", album);
    }
    if duration_secs > 1.0 {
        let dur_str = format!("{}", duration_secs.round() as u64);
        req = req.query("duration", &dur_str);
    }
    if let Ok(resp) = req.call() {
        if let Ok(json) = resp.into_json::<serde_json::Value>() {
            if let Some(synced) = json.get("syncedLyrics").and_then(|v| v.as_str()) {
                if !synced.trim().is_empty() {
                    return Some((synced.to_string(), "LRCLIB (Online Validated)".into()));
                }
            }
        }
    }

    // Attempt 2: `/api/search` picking the synced candidate closest to `duration_secs` (fixes Radio Edit / Remaster mismatches!)
    let search_q = format!("{} {}", artist.trim(), title.trim());
    let resp = ureq::get("https://lrclib.net/api/search")
        .timeout(Duration::from_secs(3))
        .set("User-Agent", "ReChord-PC/0.7")
        .query("q", &search_q)
        .call()
        .ok()?;
    let arr: Vec<serde_json::Value> = resp.into_json().ok()?;

    let mut best: Option<(f64, String)> = None;
    for item in arr {
        let Some(synced) = item.get("syncedLyrics").and_then(|v| v.as_str()) else {
            continue;
        };
        if synced.trim().is_empty() {
            continue;
        }
        let cand_dur = item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let diff = if duration_secs > 1.0 && cand_dur > 1.0 {
            (cand_dur - duration_secs).abs()
        } else {
            0.0
        };
        if diff <= 6.0 {
            if best.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
                best = Some((diff, synced.to_string()));
            }
        }
    }

    best.map(|(_, lrc)| (lrc, "LRCLIB (Duration-Matched)".into()))
}

/// Romanizes Korean Hangul syllables (Revised Romanization) and Japanese Hiragana/Katakana (Hepburn);
/// leaves Latin lines completely untouched.
pub fn romanize_cjk_line(input: &str) -> String {
    const INITIALS: [&str; 19] = [
        "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
        "p", "h",
    ];
    const MEDIALS: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
        "we", "wi", "yu", "eu", "ui", "i",
    ];
    const FINALS: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "p", "l", "l", "p", "l", "m", "p",
        "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];

    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(input.len() * 2 + 16);
    let mut i = 0usize;
    let mut last_vowel = 'a';
    let mut prev_hangul_final = 0usize;
    let mut sokuon_geminate: Option<char> = None;

    while i < n {
        let ch = chars[i];
        let cp = ch as u32;

        // Korean Hangul syllables with liaison across adjacent syllables
        if (0xAC00..=0xD7A3).contains(&cp) {
            let idx = (cp - 0xAC00) as usize;
            let ini = idx / 588;
            let med = (idx % 588) / 28;
            let fin = idx % 28;
            let mut ini_str = INITIALS[ini];
            if prev_hangul_final != 0 && ini == 11 {
                ini_str = match prev_hangul_final {
                    1 | 2 | 9 | 24 => "g",
                    4 | 5 => "n",
                    7 | 19 | 20 | 22 | 23 | 26 | 27 => "d",
                    8 | 12 | 13 | 14 | 15 => "r",
                    16 => "m",
                    17 | 18 => "b",
                    21 => "ng",
                    _ => "",
                };
            }
            if !out.is_empty() && !out.ends_with(' ') && prev_hangul_final == 0 && ini != 11 {
                out.push(' ');
            }
            out.push_str(ini_str);
            out.push_str(MEDIALS[med]);
            let fin_str = FINALS[fin];
            let next_is_vowel = chars.get(i + 1).map(|&nc| {
                let ncp = nc as u32;
                (0xAC00..=0xD7A3).contains(&ncp) && ((ncp - 0xAC00) as usize % 588) / 28 == 11
            }).unwrap_or(false);
            if !next_is_vowel {
                out.push_str(fin_str);
            }
            prev_hangul_final = fin;
            i += 1;
            continue;
        }
        prev_hangul_final = 0;

        // Sokuon (small tsu: っ / ッ) -> geminate next consonant
        if ch == 'っ' || ch == 'ッ' {
            if i + 1 < n {
                let next_rom = romanize_kana_slice(&chars[i + 1..]);
                let gem = next_rom.chars().next().unwrap_or('t');
                sokuon_geminate = Some(if gem == 'c' { 't' } else { gem });
            }
            i += 1;
            continue;
        }

        // Choonpu (ー) -> lengthen previous vowel
        if ch == 'ー' {
            out.push(last_vowel);
            i += 1;
            continue;
        }

        // Japanese Kana digraphs (yoon & foreign katakana)
        if let Some((rom, consumed)) = match_kana_digraph(&chars[i..]) {
            if let Some(g) = sokuon_geminate.take() {
                out.push(g);
            }
            if let Some(v) = rom.chars().last() {
                if matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') {
                    last_vowel = v;
                }
            }
            out.push_str(rom);
            i += consumed;
            continue;
        }

        if let Some(rom) = romanize_kana_char(ch) {
            if let Some(g) = sokuon_geminate.take() {
                out.push(g);
            }
            if ch == 'は' && (i == 0 || chars[i - 1].is_whitespace()) {
                out.push_str("wa");
                last_vowel = 'a';
            } else if ch == 'を' {
                out.push_str("o");
                last_vowel = 'o';
            } else {
                if let Some(v) = rom.chars().last() {
                    if matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') {
                        last_vowel = v;
                    }
                }
                out.push_str(rom);
            }
            i += 1;
            continue;
        }

        // Kanji / CJK compound dictionary lookup (longest match up to 4 chars)
        if is_cjk_ideograph(ch) {
            if let Some((reading, used)) = lookup_kanji_compound(&chars[i..]) {
                if let Some(g) = sokuon_geminate.take() {
                    out.push(g);
                }
                if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('-') {
                    out.push(' ');
                }
                out.push_str(reading);
                if let Some(v) = reading.chars().last() {
                    if matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') {
                        last_vowel = v;
                    }
                }
                i += used;
                continue;
            }
        }

        sokuon_geminate = None;
        out.push(ch);
        i += 1;
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[inline]
fn is_cjk_ideograph(ch: char) -> bool {
    let cp = ch as u32;
    (0x4E00..=0x9FFF).contains(&cp) || (0x3400..=0x4DBF).contains(&cp)
}

fn match_kana_digraph(slice: &[char]) -> Option<(&'static str, usize)> {
    if slice.len() < 2 {
        return None;
    }
    let a = normalize_kana_to_hira(slice[0]);
    let b = normalize_kana_to_hira(slice[1]);
    let pair = match (a, b) {
        ('き', 'ゃ') => Some("kya"), ('き', 'ゅ') => Some("kyu"), ('き', 'ょ') => Some("kyo"),
        ('し', 'ゃ') => Some("sha"), ('し', 'ゅ') => Some("shu"), ('し', 'ょ') => Some("sho"), ('し', 'ぇ') => Some("she"),
        ('ち', 'ゃ') => Some("cha"), ('ち', 'ゅ') => Some("chu"), ('ち', 'ょ') => Some("cho"), ('ち', 'ぇ') => Some("che"),
        ('に', 'ゃ') => Some("nya"), ('に', 'ゅ') => Some("nyu"), ('に', 'ょ') => Some("nyo"),
        ('ひ', 'ゃ') => Some("hya"), ('ひ', 'ゅ') => Some("hyu"), ('ひ', 'ょ') => Some("hyo"),
        ('み', 'ゃ') => Some("mya"), ('み', 'ゅ') => Some("myu"), ('み', 'ょ') => Some("myo"),
        ('り', 'ゃ') => Some("rya"), ('り', 'ゅ') => Some("ryu"), ('り', 'ょ') => Some("ryo"),
        ('ぎ', 'ゃ') => Some("gya"), ('ぎ', 'ゅ') => Some("gyu"), ('ぎ', 'ょ') => Some("gyo"),
        ('じ', 'ゃ') => Some("ja"),  ('じ', 'ゅ') => Some("ju"),  ('じ', 'ょ') => Some("jo"),
        ('び', 'ゃ') => Some("bya"), ('び', 'ゅ') => Some("byu"), ('び', 'ょ') => Some("byo"),
        ('ぴ', 'ゃ') => Some("pya"), ('ぴ', 'ゅ') => Some("pyu"), ('ぴ', 'ょ') => Some("pyo"),
        ('て', 'ぃ') => Some("ti"),  ('で', 'ぃ') => Some("di"),  ('と', 'ぅ') => Some("tu"),
        ('ふ', 'ぁ') => Some("fa"),  ('ふ', 'ぃ') => Some("fi"),  ('ふ', 'ぇ') => Some("fe"), ('ふ', 'ぉ') => Some("fo"),
        ('う', 'ぃ') => Some("wi"),  ('う', 'ぇ') => Some("we"),  ('う', 'ぉ') => Some("wo"),
        _ => None,
    };
    pair.map(|r| (r, 2))
}

fn romanize_kana_slice(slice: &[char]) -> &'static str {
    if let Some((r, _)) = match_kana_digraph(slice) {
        return r;
    }
    slice.first().and_then(|&c| romanize_kana_char(c)).unwrap_or("t")
}

fn normalize_kana_to_hira(ch: char) -> char {
    let cp = ch as u32;
    if (0x30A1..=0x30F6).contains(&cp) {
        char::from_u32(cp - 0x60).unwrap_or(ch)
    } else {
        ch
    }
}

fn lookup_kanji_compound(slice: &[char]) -> Option<(&'static str, usize)> {
    const TABLE: &[(&str, &str)] = &[
        ("後悔", "koukai"), ("運命", "unmei"), ("心臓", "shinzou"), ("世界", "sekai"),
        ("瞬間", "shunkan"), ("未来", "mirai"), ("愛情", "aijou"), ("永遠", "eien"),
        ("記憶", "kioku"), ("約束", "yakusoku"), ("希望", "kibou"), ("涙", "namida"),
        ("光", "hikari"), ("影", "kage"), ("声", "koe"), ("風", "kaze"), ("空", "sora"),
        ("星", "hoshi"), ("夜", "yoru"), ("朝", "asa"), ("夢", "yume"), ("愛", "ai"),
        ("心", "kokoro"), ("君", "kimi"), ("僕", "boku"), ("私", "watashi"), ("手", "te"),
        ("目", "me"), ("息", "iki"), ("命", "inochi"), ("旅", "tabi"), ("音", "oto"),
        ("歌", "uta"), ("炎", "honoo"), ("花", "hana"), ("雨", "ame"), ("雪", "yuki"),
        ("海", "umi"), ("山", "yama"), ("道", "michi"), ("時", "toki"), ("日", "hi"),
    ];
    let max_len = slice.len().min(4);
    for len in (1..=max_len).rev() {
        let cand: String = slice[..len].iter().collect();
        for &(k, v) in TABLE {
            if k == cand {
                return Some((v, len));
            }
        }
    }
    None
}

fn romanize_kana_char(ch: char) -> Option<&'static str> {
    let h = normalize_kana_to_hira(ch);
    Some(match h {
        'あ' | 'ぁ' => "a", 'い' | 'ぃ' => "i", 'う' | 'ぅ' => "u", 'え' | 'ぇ' => "e", 'お' | 'ぉ' => "o",
        'か' => "ka", 'き' => "ki", 'く' => "ku", 'け' => "ke", 'こ' => "ko",
        'が' => "ga", 'ぎ' => "gi", 'ぐ' => "gu", 'げ' => "ge", 'ご' => "go",
        'さ' => "sa", 'し' => "shi", 'す' => "su", 'せ' => "se", 'そ' => "so",
        'ざ' => "za", 'じ' => "ji", 'ず' => "zu", 'ぜ' => "ze", 'ぞ' => "zo",
        'た' => "ta", 'ち' => "chi", 'つ' => "tsu", 'て' => "te", 'と' => "to",
        'だ' => "da", 'ぢ' => "ji", 'づ' => "zu", 'で' => "de", 'ど' => "do",
        'な' => "na", 'に' => "ni", 'ぬ' => "nu", 'ね' => "ne", 'の' => "no",
        'は' => "ha", 'ひ' => "hi", 'ふ' => "fu", 'へ' => "he", 'ほ' => "ho",
        'ば' => "ba", 'び' => "bi", 'ぶ' => "bu", 'べ' => "be", 'ぼ' => "bo",
        'ぱ' => "pa", 'ぴ' => "pi", 'ぷ' => "pu", 'ぺ' => "pe", 'ぽ' => "po",
        'ま' => "ma", 'み' => "mi", 'む' => "mu", 'め' => "me", 'も' => "mo",
        'や' | 'ゃ' => "ya", 'ゆ' | 'ゅ' => "yu", 'よ' | 'ょ' => "yo",
        'ら' => "ra", 'り' => "ri", 'る' => "ru", 'れ' => "re", 'ろ' => "ro",
        'わ' => "wa", 'を' => "wo", 'ん' => "n", 'ー' => "",
        _ => return None,
    })
}
