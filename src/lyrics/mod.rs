//! Android-Parity Multi-Provider Synced Lyrics, Strict Recording Matcher,
//! Morphological Romanization & Lossless File Embedding Engine.

use std::collections::{HashMap, HashSet};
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
    #[serde(default)]
    pub end_ms: Option<u64>,
    pub text: String,
    #[serde(default)]
    pub romanized: Option<String>,
    #[serde(default)]
    pub words: Vec<LyricWord>,
    /// Answering / second-voice background vocal (e.g. "(Yeah, yeah)" or Apple TTML `ttm:role="x-bg"`).
    /// Drawn smaller beneath the lead vocal and visible only while being sung!
    #[serde(default)]
    pub background: Option<Box<LyricLine>>,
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
    #[serde(default)]
    pub romanizer_version: u32,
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
        self.upsert_with_romanized(title, artist, raw_lrc, source, duration_secs, preserve_offset, Vec::new());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_with_romanized(
        &mut self,
        title: &str,
        artist: &str,
        raw_lrc: &str,
        source: &str,
        duration_secs: f64,
        preserve_offset: Option<i32>,
        romanized_lines: Vec<String>,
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
                romanized_lines,
                romanizer_version: cjk_romanizer::ROMANIZER_CACHE_VERSION,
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
        let trimmed_all = raw.trim_start_matches('\u{feff}').trim();
        if trimmed_all.starts_with("<tt") || trimmed_all.contains("<tt ") || trimmed_all.contains("<body") {
            let ttml_lines = with_background_vocals(parse_ttml_lyrics(trimmed_all));
            if !ttml_lines.is_empty() {
                return Self {
                    lines: ttml_lines,
                    is_synced: true,
                    timing_estimated: false,
                    source: source.to_string(),
                    validated_online: false,
                    per_track_offset_ms: 0,
                };
            }
        }
        if looks_like_yrc_or_qrc(trimmed_all) {
            let yrc_lines = with_background_vocals(parse_yrc_qrc_lyrics(trimmed_all));
            if !yrc_lines.is_empty() {
                return Self {
                    lines: yrc_lines,
                    is_synced: true,
                    timing_estimated: false,
                    source: source.to_string(),
                    validated_online: false,
                    per_track_offset_ms: 0,
                };
            }
        }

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
                        let (clean, words) = parse_enhanced_lrc_words(ts, lyric_text);
                        lines.push(LyricLine {
                            timestamp_ms: ts,
                            end_ms: words.last().map(|w| w.end_ms),
                            text: clean,
                            romanized: None,
                            words,
                            background: None,
                        });
                    }
                }
            } else if !trimmed.starts_with('[') {
                lines.push(LyricLine {
                    timestamp_ms: 0,
                    end_ms: None,
                    text: trimmed.to_string(),
                    romanized: None,
                    words: Vec::new(),
                    background: None,
                });
            }
        }

        if has_timestamps {
            lines.sort_by_key(|l| l.timestamp_ms);
        }
        synthesize_line_words(&mut lines);
        lines = with_background_vocals(lines);

        Self {
            lines,
            is_synced: has_timestamps,
            timing_estimated: false,
            source: source.to_string(),
            validated_online: false,
            per_track_offset_ms: 0,
        }
    }

    pub fn to_lrc_string(&self) -> String {
        self.lines
            .iter()
            .map(|l| {
                let m = l.timestamp_ms / 60_000;
                let s = (l.timestamp_ms % 60_000) as f64 / 1000.0;
                if let Some(ref bg) = l.background {
                    let bt = bg.text.trim();
                    if bt.starts_with('(') && bt.ends_with(')') {
                        format!("[{m:02}:{s:05.2}] {} {}", l.text, bt)
                    } else {
                        format!("[{m:02}:{s:05.2}] {} ({})", l.text, bt)
                    }
                } else {
                    format!("[{m:02}:{s:05.2}] {}", l.text)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn is_timing_valid_for_duration(&self, track_duration_secs: f64) -> bool {
        if !self.is_synced || self.lines.len() < 3 {
            return false;
        }
        if track_duration_secs <= 5.0 {
            return true;
        }
        let last_ms = self
            .lines
            .iter()
            .map(|l| l.end_ms.unwrap_or(l.timestamp_ms))
            .max()
            .unwrap_or(0);
        let dur_ms = (track_duration_secs * 1000.0) as u64;
        // Reject overrun (> +15s) or severely early-shifted / wrong-cut LRC (ends > 28s before track end).
        let not_overrun = last_ms <= dur_ms.saturating_add(15_000);
        let not_early_cut = if dur_ms > 60_000 {
            dur_ms.saturating_sub(last_ms) <= 28_000
        } else {
            last_ms >= dur_ms / 3
        };
        not_overrun && not_early_cut
    }

    /// Strict accuracy double-check for embedded audio tags (catches radio-edit LRC
    /// embedded in album tracks, intro-shifted LRC, and fake linearly-spaced LRC).
    pub fn is_embedded_timing_trustworthy(&self, track_duration_secs: f64) -> bool {
        if !self.is_timing_valid_for_duration(track_duration_secs) {
            return false;
        }
        // Detect synthetic linear timestamps (e.g. old estimated-timing LRC starting at 00:00.00
        // with identical stride across the first 5 lines).
        if self.lines.len() >= 6 && self.lines[0].timestamp_ms <= 200 {
            let d0 = self.lines[1].timestamp_ms.saturating_sub(self.lines[0].timestamp_ms);
            let linear_fake = d0 >= 1_500
                && (1..5).all(|k| {
                    let dk = self.lines[k + 1].timestamp_ms.saturating_sub(self.lines[k].timestamp_ms);
                    dk.abs_diff(d0) <= 120
                });
            if linear_fake {
                return false;
            }
        }
        // Detect early-intro firing (multiple sung lines packed into first 2.5s of a >90s song).
        if track_duration_secs > 90.0 && self.lines.len() >= 4 {
            let early_lines = self.lines.iter().take(4).filter(|l| l.timestamp_ms < 2_500).count();
            if early_lines >= 3 {
                return false;
            }
        }
        true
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
        if !romanize_cjk {
            return line.text.clone();
        }
        if let Some(ref rom) = line.romanized {
            if !rom.trim().is_empty() && !cjk_romanizer::contains_cjk_script(rom) {
                return rom.clone();
            }
        }
        cjk_romanizer::romanize_cjk_line_strict(&line.text, true)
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

    /// Returns `(line_idx, tokens_with_times, active_word_idx, cue_fade_01)` for
    /// movie-subtitle playback: returns `None` during instrumental gaps or before first cue.
    pub fn active_subtitle_cue(
        &self,
        position_ms: u64,
        global_offset_ms: i32,
        romanize_cjk: bool,
    ) -> Option<(usize, Vec<(String, u64, u64)>, Option<usize>, f32)> {
        if self.lines.is_empty() {
            return None;
        }
        if !self.is_synced && !self.timing_estimated {
            let (tokens, active_w, _) = self.line_words_for_display(0, position_ms, global_offset_ms, romanize_cjk);
            return Some((0, tokens, active_w, 1.0));
        }
        let total_offset = global_offset_ms as i64 + self.per_track_offset_ms as i64;
        let adj_ms = (position_ms as i64 + total_offset).max(0) as u64;
        let idx = self.active_line_index(position_ms, global_offset_ms)?;
        let line = self.lines.get(idx)?;
        let next_ts = self
            .lines
            .get(idx + 1)
            .map(|n| n.timestamp_ms)
            .unwrap_or(line.timestamp_ms.saturating_add(5500));
        let explicit_end = line.end_ms.filter(|&e| e > line.timestamp_ms);
        let cue_end_ms = explicit_end
            .unwrap_or_else(|| line.timestamp_ms.saturating_add(9000))
            .min(next_ts.saturating_sub(80).max(line.timestamp_ms.saturating_add(900)));
        if adj_ms > cue_end_ms.saturating_add(350) {
            return None;
        }
        let elapsed = adj_ms.saturating_sub(line.timestamp_ms) as f32;
        let rem = cue_end_ms.saturating_add(350).saturating_sub(adj_ms) as f32;
        let fade = (elapsed / 180.0).clamp(0.0, 1.0).min((rem / 240.0).clamp(0.0, 1.0));
        let (tokens, active_w, _) = self.line_words_for_display(idx, position_ms, global_offset_ms, romanize_cjk);
        Some((idx, tokens, active_w, fade))
    }

    /// Projects exact word timings (from LyricsPlus/BetterLyrics/Enhanced LRC or syllable weights)
    /// onto either the original or morphologically romanized text.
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
        let disp = self.display_text(idx, romanize_cjk);

        // If NOT romanizing (or line was already Latin) and exact word timings match word count, use them directly!
        let parts: Vec<&str> = disp.split_whitespace().collect();
        let tokens: Vec<(String, u64, u64)> = if !romanize_cjk && !line.words.is_empty() {
            line.words
                .iter()
                .map(|w| (w.text.clone(), w.start_ms, w.end_ms.max(w.start_ms + 120)))
                .collect()
        } else if parts.is_empty() {
            vec![(disp, line.timestamp_ms, line.timestamp_ms + 2000)]
        } else {
            let start_ms = line.words.first().map(|w| w.start_ms).unwrap_or(line.timestamp_ms);
            let next_ts = self
                .lines
                .get(idx + 1)
                .map(|n| n.timestamp_ms)
                .filter(|&t| t > start_ms)
                .unwrap_or(start_ms + 3600);
            let avail_gap = next_ts.saturating_sub(start_ms);
            let char_total: u64 = parts.iter().map(|w| w.chars().count().max(1) as u64).sum();
            let natural_sing_ms = (char_total * 90 + 480).clamp(650, 4800).min(avail_gap.max(450));
            let end_ms = line
                .end_ms
                .or_else(|| line.words.last().map(|w| w.end_ms))
                .filter(|&e| e > start_ms + 250 && e <= next_ts.saturating_add(120))
                .unwrap_or(start_ms + natural_sing_ms);
            let span = end_ms.saturating_sub(start_ms).max(350);
            // If real provider word timings exist, project cumulative progress along the true vocal curve!
            let has_real_curve = line.words.len() >= 2
                && line.words.last().map(|w| w.end_ms).unwrap_or(0) > start_ms + 250;
            let weights: Vec<f64> = parts
                .iter()
                .map(|w| (w.chars().count().max(1) as f64).powf(0.85))
                .collect();
            let sum: f64 = weights.iter().sum::<f64>().max(1.0);
            let sample_curve = |frac: f64| -> u64 {
                let f = frac.clamp(0.0, 1.0);
                if !has_real_curve {
                    return start_ms + (span as f64 * f).round() as u64;
                }
                let src_chars: Vec<f64> = line
                    .words
                    .iter()
                    .map(|w| w.text.chars().count().max(1) as f64)
                    .collect();
                let src_sum: f64 = src_chars.iter().sum::<f64>().max(1.0);
                let target_c = f * src_sum;
                let mut acc = 0.0_f64;
                for (w, &wc) in line.words.iter().zip(src_chars.iter()) {
                    if target_c <= acc + wc {
                        let local_f = ((target_c - acc) / wc.max(1.0)).clamp(0.0, 1.0);
                        let w_span = w.end_ms.saturating_sub(w.start_ms) as f64;
                        return w.start_ms + (w_span * local_f).round() as u64;
                    }
                    acc += wc;
                }
                line.words.last().map(|w| w.end_ms).unwrap_or(end_ms)
            };
            let mut cum = 0.0_f64;
            parts
                .iter()
                .zip(weights.iter())
                .map(|(&w, &wt)| {
                    let st = sample_curve(cum / sum);
                    cum += wt;
                    let en = sample_curve(cum / sum).max(st + 80);
                    (w.to_string(), st, en)
                })
                .collect()
        };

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

    /// Computes the live visibility & progressive word timings of a line's second-voice
    /// background vocal (e.g. `"Yeah, yeah"`). Mirrors Android `PlayerLyrics.kt:3020-3044`:
    /// opens `250 ms` ahead of `backing.timestamp_ms`, fades/rises in over `400 ms`, stays
    /// visible while sung, and fades/collapses completely out over `450 ms` after `end_ms`.
    pub fn active_background_cue(
        &self,
        idx: usize,
        position_ms: u64,
        global_offset_ms: i32,
        romanize_cjk: bool,
    ) -> Option<(Vec<(String, u64, u64)>, f32, u64)> {
        let line = self.lines.get(idx)?;
        let bg = line.background.as_deref()?;
        let total_offset = global_offset_ms as i64 + self.per_track_offset_ms as i64;
        let adj_ms = (position_ms as i64 + total_offset).max(0) as u64;

        let start_ms = bg.words.first().map(|w| w.start_ms).unwrap_or(bg.timestamp_ms);
        let next_ts = self
            .lines
            .get(idx + 1)
            .map(|n| n.timestamp_ms)
            .filter(|&t| t > start_ms)
            .unwrap_or(start_ms.saturating_add(2400));
        let clean_disp = strip_outer_parens(
            &if romanize_cjk {
                bg.romanized
                    .clone()
                    .filter(|r| !r.trim().is_empty() && !cjk_romanizer::contains_cjk_script(r))
                    .unwrap_or_else(|| cjk_romanizer::romanize_cjk_line_strict(&bg.text, true))
            } else {
                bg.text.clone()
            },
        );
        if clean_disp.is_empty() {
            return None;
        }
        let default_dur = ((clean_disp.chars().count().max(2) as u64) * 95 + 420)
            .clamp(700, 2600)
            .min(next_ts.saturating_sub(start_ms).max(700));
        let end_ms = bg
            .end_ms
            .or_else(|| bg.words.last().map(|w| w.end_ms))
            .filter(|&e| e > start_ms + 150)
            .unwrap_or(start_ms.saturating_add(default_dur));

        const BACKING_LEAD_MS: u64 = 250;
        const BACKING_OPEN_MS: f32 = 400.0;
        const BACKING_CLOSE_MS: f32 = 450.0;

        let appear_at = start_ms.saturating_sub(BACKING_LEAD_MS);
        let vanish_at = end_ms.saturating_add(BACKING_CLOSE_MS as u64);
        if adj_ms < appear_at || adj_ms > vanish_at {
            return None;
        }
        let open_in = ((adj_ms.saturating_sub(appear_at)) as f32 / BACKING_OPEN_MS).clamp(0.0, 1.0);
        let open_out = if adj_ms <= end_ms {
            1.0
        } else {
            (1.0 - (adj_ms.saturating_sub(end_ms) as f32 / BACKING_CLOSE_MS)).clamp(0.0, 1.0)
        };
        let open_01 = open_in.min(open_out);
        if open_01 <= 0.01 {
            return None;
        }

        let parts: Vec<&str> = clean_disp.split_whitespace().collect();
        let tokens: Vec<(String, u64, u64)> = if !romanize_cjk && !bg.words.is_empty() {
            bg.words
                .iter()
                .filter_map(|w| {
                    let t = strip_outer_parens(&w.text);
                    if t.is_empty() { None } else { Some((t, w.start_ms, w.end_ms.max(w.start_ms + 100))) }
                })
                .collect()
        } else {
            let span = end_ms.saturating_sub(start_ms).max(300);
            let weights: Vec<f64> = parts.iter().map(|w| (w.chars().count().max(1) as f64).powf(0.85)).collect();
            let sum: f64 = weights.iter().sum::<f64>().max(1.0);
            let mut cur = start_ms;
            parts
                .iter()
                .zip(weights.iter())
                .map(|(&w, &wt)| {
                    let d = ((span as f64) * (wt / sum)).round().max(100.0) as u64;
                    let st = cur;
                    let en = st + d;
                    cur = en;
                    (w.to_string(), st, en)
                })
                .collect()
        };
        if tokens.is_empty() {
            return None;
        }
        Some((tokens, open_01, adj_ms))
    }

    pub fn has_word_timings(&self) -> bool {
        self.lines.iter().any(|l| l.words.len() >= 2)
    }

    pub fn apply_romanized_lines(&mut self, romanized: Vec<String>) {
        for (line, rm) in self.lines.iter_mut().zip(romanized.into_iter()) {
            if !rm.trim().is_empty() {
                line.romanized = Some(rm);
            }
            if let Some(ref mut bg) = line.background {
                if cjk_romanizer::contains_cjk_script(&bg.text) {
                    bg.romanized = Some(cjk_romanizer::romanize_cjk_line_strict(&bg.text, true));
                }
            }
        }
    }
}

/// Strips outer parentheses from a background vocal for display (`"(Yeah, yeah)"` -> `"Yeah, yeah"`).
pub fn strip_outer_parens(text: &str) -> String {
    text.replace(['(', ')', '（', '）'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Android `BackgroundVocals.kt` port: splits trailing parenthesized answering vocals
/// (e.g. `"You're stuck in the middle (Yeah, yeah)"`) into `line.background` so the second
/// voice appears briefly underneath the lead vocal and disappears when finished.
pub fn with_background_vocals(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    lines.into_iter().map(split_trailing_bracket_bg).collect()
}

fn find_trailing_bracket_start(text: &str) -> Option<usize> {
    let trimmed = text.trim_end();
    let close_ch = trimmed.chars().last()?;
    let open_ch = match close_ch {
        ')' => '(',
        '）' => '（',
        _ => return None,
    };
    let mut depth = 0usize;
    for (byte_idx, ch) in trimmed.char_indices().rev() {
        if ch == close_ch {
            depth += 1;
        } else if ch == open_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return if byte_idx > 0 { Some(byte_idx) } else { None };
            }
        }
    }
    None
}

fn split_trailing_bracket_bg(mut line: LyricLine) -> LyricLine {
    if line.background.is_some() || line.text.trim().is_empty() {
        return line;
    }
    let Some(open_byte) = find_trailing_bracket_start(&line.text) else {
        return line;
    };
    let lead = line.text[..open_byte].trim_end().to_string();
    let backing = line.text[open_byte..].trim().to_string();
    if lead.is_empty() || !backing.chars().any(char::is_alphanumeric) {
        return line;
    }
    if line.words.is_empty() {
        let lead_char_count = lead.chars().count().max(1) as u64;
        let bg_char_count = backing.chars().count().max(1) as u64;
        let line_end = line.end_ms.unwrap_or(line.timestamp_ms.saturating_add(3200));
        let span = line_end.saturating_sub(line.timestamp_ms).max(800);
        let split_ms = line.timestamp_ms + (span * lead_char_count) / (lead_char_count + bg_char_count);
        line.text = lead;
        line.end_ms = Some(split_ms.max(line.timestamp_ms + 300));
        line.background = Some(Box::new(LyricLine {
            timestamp_ms: split_ms,
            end_ms: Some(line_end.max(split_ms + 500)),
            text: backing,
            romanized: None,
            words: Vec::new(),
            background: None,
        }));
        return line;
    }
    // Find the first word starting with '(' or '（' matching the trailing bracket
    let split_idx = line.words.iter().rposition(|w| w.text.starts_with('(') || w.text.starts_with('（'));
    if let Some(si) = split_idx.filter(|&i| i > 0) {
        let bg_words = line.words.split_off(si);
        let bg_start = bg_words.first().map(|w| w.start_ms).unwrap_or(line.timestamp_ms);
        let bg_end = bg_words.last().map(|w| w.end_ms);
        line.text = lead;
        line.end_ms = line.words.last().map(|w| w.end_ms).or(line.end_ms);
        line.background = Some(Box::new(LyricLine {
            timestamp_ms: bg_start,
            end_ms: bg_end,
            text: backing,
            romanized: None,
            words: bg_words,
            background: None,
        }));
    }
    line
}

// =============================================================================
// Strict Recording Identity Matcher (Ported from ReChord Android LyricsMatcher)
// =============================================================================

pub fn strip_leading_track_num(s: &str) -> &str {
    let t = s.trim();
    let bytes = t.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() && matches!(bytes[i], b'.' | b'-' | b')' | b' ') {
        t[i..].trim_start_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
    } else {
        t
    }
}

fn strip_brackets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    for ch in s.chars() {
        if matches!(ch, '(' | '[' | '（' | '【') {
            depth += 1;
            out.push(' ');
        } else if matches!(ch, ')' | ']' | '）' | '】') {
            depth = depth.saturating_sub(1);
            out.push(' ');
        } else if depth == 0 {
            out.push(ch);
        }
    }
    out
}

fn extract_bracketed_contents(s: &str) -> Vec<String> {
    let mut res = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    for ch in s.chars() {
        if matches!(ch, '(' | '[' | '（' | '【') {
            depth += 1;
        } else if matches!(ch, ')' | ']' | '）' | '】') {
            if depth == 1 && !cur.trim().is_empty() {
                res.push(cur.trim().to_string());
                cur.clear();
            }
            depth = depth.saturating_sub(1);
        } else if depth > 0 {
            cur.push(ch);
        }
    }
    res
}

fn core_title(title: &str) -> String {
    let no_num = strip_leading_track_num(title);
    let no_br = strip_brackets(no_num);
    let head = no_br.split(" - ").next().unwrap_or(&no_br);
    let norm = normalize_match_str(head);
    if norm.is_empty() {
        normalize_match_str(no_num)
    } else {
        norm
    }
}

fn version_words(title: &str) -> HashSet<String> {
    const VWORDS: &[&str] = &[
        "live", "remix", "remixed", "acoustic", "unplugged", "instrumental",
        "karaoke", "acapella", "cappella", "demo", "cover", "sped", "slowed",
        "reverb", "nightcore", "lofi", "orchestral", "extended", "reimagined",
        "rx", "ii", "iii", "iv", "2", "sequel", "offvocal",
    ];
    let mut extras = extract_bracketed_contents(title).join(" ");
    if let Some((_, after)) = title.split_once(" - ") {
        extras.push(' ');
        extras.push_str(after);
    }
    // Also check tokens at the end of the title itself for sequel tokens like "RX", "II", "2"
    let full_norm = normalize_match_str(title);
    let mut out = HashSet::new();
    for tok in normalize_match_str(&extras).split_whitespace() {
        if VWORDS.contains(&tok) {
            out.insert(tok.to_string());
        }
    }
    for tok in full_norm.split_whitespace() {
        if matches!(tok, "rx" | "ii" | "iii" | "iv" | "2" | "remix" | "instrumental" | "karaoke") {
            out.insert(tok.to_string());
        }
    }
    out
}

fn bilingual_title_cores(title: &str) -> Vec<String> {
    let mut cores = Vec::new();
    let primary = core_title(title);
    if !primary.is_empty() {
        cores.push(primary);
    }
    let no_num = strip_leading_track_num(title);
    let no_br = strip_brackets(no_num);
    for sep in [" - ", " – ", " — ", " / "] {
        if let Some((a, b)) = no_br.split_once(sep) {
            for part in [a, b] {
                let n = normalize_match_str(part);
                if !n.is_empty() && !cores.contains(&n) {
                    cores.push(n);
                }
            }
        }
    }
    cores
}

/// Exact core title (supporting bilingual `"Native - English"` pairs) + exact
/// recording-changing version/sequel word match (still blocks `Black RX` for `Black`).
pub fn titles_match_strict(wanted_title: &str, candidate_title: &str) -> bool {
    let w_cores = bilingual_title_cores(wanted_title);
    let c_cores = bilingual_title_cores(candidate_title);
    if w_cores.is_empty() || c_cores.is_empty() {
        return false;
    }
    if version_words(wanted_title) != version_words(candidate_title) {
        return false;
    }
    for w in &w_cores {
        let w_compact: String = w.chars().filter(|c| !c.is_whitespace()).collect();
        for c in &c_cores {
            if w == c {
                return true;
            }
            let c_compact: String = c.chars().filter(|ch| !ch.is_whitespace()).collect();
            if !w_compact.is_empty() && w_compact == c_compact {
                return true;
            }
        }
    }
    false
}

fn artist_tokens(artist: &str) -> HashSet<String> {
    let t = artist.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("unknown artist") || t.eq_ignore_ascii_case("local music") {
        return HashSet::new();
    }
    let mut set = HashSet::new();
    let cleaned = t.trim_end_matches(" - Topic").trim();
    let full = normalize_match_str(cleaned);
    if !full.is_empty() {
        set.insert(full);
    }
    for br in extract_bracketed_contents(cleaned) {
        let nb = normalize_match_str(&br);
        if !nb.is_empty() {
            set.insert(nb);
        }
    }
    let no_br = strip_brackets(cleaned);
    for sep in [",", ";", "/", "、", "・", " & ", " feat. ", " ft. ", " featuring ", " x ", " and "] {
        if no_br.to_ascii_lowercase().contains(sep.trim()) || no_br.contains(sep) {
            for part in no_br.split(sep) {
                let np = normalize_match_str(part);
                if !np.is_empty() {
                    set.insert(np);
                }
            }
        }
    }
    set
}

pub fn artists_share_credit(wanted_artist: &str, candidate_artist: &str) -> bool {
    let w = artist_tokens(wanted_artist);
    if w.is_empty() {
        return true;
    }
    let c = artist_tokens(candidate_artist);
    if c.is_empty() {
        return false;
    }
    w.iter().any(|wt| c.contains(wt))
}

/// Shared recording-identity verifier used across Add-ons, LyricsPlus, LRCLIB, and KuGou.
pub fn strict_recording_match(
    wanted_title: &str,
    wanted_artist: &str,
    cand_title: &str,
    cand_artist: &str,
    cand_dur_secs: f64,
    wanted_dur_secs: f64,
) -> bool {
    if !titles_match_strict(wanted_title, cand_title) {
        return false;
    }
    if !artists_share_credit(wanted_artist, cand_artist) {
        return false;
    }
    if wanted_dur_secs > 10.0 && cand_dur_secs > 10.0 && (cand_dur_secs - wanted_dur_secs).abs() > 9.0 {
        return false;
    }
    true
}

/// True when the track title, album, or filename explicitly marks an instrumental / off-vocal
/// / karaoke backing version (e.g. `紅蓮華 -Instrumental-`, `Track (Off Vocal)`, `Song -MR-`).
pub fn is_instrumental_track(title: &str, album: &str, file_path: Option<&Path>) -> bool {
    let fname = file_path
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for raw in [title, fname] {
        let low = raw.to_ascii_lowercase();
        if low.contains("instrumental")
            || low.contains("off vocal")
            || low.contains("off-vocal")
            || low.contains("offvocal")
            || low.contains("minus one")
            || low.contains("backing track")
            || low.contains("no vocal")
            || low.contains("karaoke")
            || raw.contains("インスト")
            || raw.contains("オフボーカル")
            || raw.contains("カラオケ")
            || raw.contains("반주")
        {
            return true;
        }
        // Standalone short markers like "(Inst)", "[Inst.]", "-Inst-", "(MR)", "-MR-"
        let norm = normalize_match_str(raw);
        let tokens: Vec<&str> = norm.split_whitespace().collect();
        if tokens.iter().any(|&t| matches!(t, "inst" | "mr" | "offvocal" | "instrumental")) {
            return true;
        }
    }
    let alb_low = album.to_ascii_lowercase();
    alb_low.contains("instrumental") && !title.to_ascii_lowercase().contains("vocal")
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

fn parse_ttml_clock_ms(s: &str) -> Option<u64> {
    let t = s.trim().trim_end_matches('s');
    let parts: Vec<&str> = t.split(':').collect();
    match parts.len() {
        1 => {
            let secs: f64 = parts[0].parse().ok()?;
            Some((secs.max(0.0) * 1000.0).round() as u64)
        }
        2 => {
            let m: u64 = parts[0].parse().ok()?;
            let sec: f64 = parts[1].parse().ok()?;
            Some(m * 60_000 + (sec.max(0.0) * 1000.0).round() as u64)
        }
        3 => {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let sec: f64 = parts[2].parse().ok()?;
            Some(h * 3_600_000 + m * 60_000 + (sec.max(0.0) * 1000.0).round() as u64)
        }
        _ => None,
    }
}

fn xml_attr_val<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("{key}=\"");
    let pos = tag.find(&pat)?;
    let rest = &tag[pos + pat.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn unescape_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}

fn strip_xml_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }
    unescape_xml_entities(&out)
}

/// Parses Apple Music / BetterLyrics TTML `<p begin="..." end="..."><span begin="..." end="...">`.
fn parse_ttml_lyrics(ttml: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    let mut rest = ttml;
    while let Some(p_start) = rest.find("<p ") {
        let after_p = &rest[p_start..];
        let Some(tag_end) = after_p.find('>') else { break; };
        let open_tag = &after_p[..tag_end + 1];
        let body_start = &after_p[tag_end + 1..];
        let Some(p_close) = body_start.find("</p>") else { break; };
        let inner = &body_start[..p_close];
        rest = &body_start[p_close + 4..];

        let line_begin = xml_attr_val(open_tag, "begin").and_then(parse_ttml_clock_ms);
        let line_end = xml_attr_val(open_tag, "end").and_then(parse_ttml_clock_ms);
        let mut lead_words: Vec<LyricWord> = Vec::new();
        let mut bg_words: Vec<LyricWord> = Vec::new();
        let mut bg_plain_parts: Vec<String> = Vec::new();
        let mut s_rest = inner;
        while let Some(sp_i) = s_rest.find("<span ") {
            let sa = &s_rest[sp_i..];
            let Some(se) = sa.find('>') else { break; };
            let stag = &sa[..se + 1];
            let role = xml_attr_val(stag, "ttm:role")
                .or_else(|| xml_attr_val(stag, "role"))
                .unwrap_or("");
            // Find matching closing </span> accounting for nested <span> inside x-bg!
            let sb = &sa[se + 1..];
            let Some(sc) = find_matching_span_close(sb) else { break; };
            let span_body = &sb[..sc];
            s_rest = &sb[sc + 7..];
            if role == "x-translation" || role == "x-roman" {
                continue;
            }
            if role == "x-bg" {
                // Recurse leaf spans inside x-bg container
                let mut inner_bg = span_body;
                let mut found_leaf = false;
                while let Some(bi) = inner_bg.find("<span ") {
                    let ba = &inner_bg[bi..];
                    let Some(be) = ba.find('>') else { break; };
                    let btag = &ba[..be + 1];
                    let bb = &ba[be + 1..];
                    let Some(bc) = bb.find("</span>") else { break; };
                    let btxt = strip_xml_tags(&bb[..bc]).trim().to_string();
                    inner_bg = &bb[bc + 7..];
                    if btxt.is_empty() { continue; }
                    if let Some(wb) = xml_attr_val(btag, "begin").and_then(parse_ttml_clock_ms) {
                        let we = xml_attr_val(btag, "end").and_then(parse_ttml_clock_ms).unwrap_or(wb + 300);
                        bg_words.push(LyricWord { start_ms: wb, end_ms: we.max(wb + 80), text: btxt });
                        found_leaf = true;
                    }
                }
                if !found_leaf {
                    let btxt = strip_xml_tags(span_body).trim().to_string();
                    if !btxt.is_empty() {
                        if let Some(wb) = xml_attr_val(stag, "begin").and_then(parse_ttml_clock_ms) {
                            let we = xml_attr_val(stag, "end").and_then(parse_ttml_clock_ms).unwrap_or(wb + 600);
                            bg_words.push(LyricWord { start_ms: wb, end_ms: we.max(wb + 120), text: btxt });
                        } else {
                            bg_plain_parts.push(btxt);
                        }
                    }
                }
                continue;
            }
            let stxt = strip_xml_tags(span_body).trim().to_string();
            if stxt.is_empty() { continue; }
            if let Some(wb) = xml_attr_val(stag, "begin").and_then(parse_ttml_clock_ms) {
                let we = xml_attr_val(stag, "end").and_then(parse_ttml_clock_ms).unwrap_or(wb + 300);
                lead_words.push(LyricWord { start_ms: wb, end_ms: we.max(wb + 80), text: stxt });
            }
        }
        let full_text = if !lead_words.is_empty() {
            lead_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
        } else {
            strip_xml_tags(inner).split_whitespace().collect::<Vec<_>>().join(" ")
        };
        if full_text.is_empty() { continue; }
        let ts = line_begin.or_else(|| lead_words.first().map(|w| w.start_ms)).unwrap_or(0);
        let en = line_end.or_else(|| lead_words.last().map(|w| w.end_ms));
        let bg_line = if !bg_words.is_empty() {
            let b_txt = bg_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let b_ts = bg_words.first().map(|w| w.start_ms).unwrap_or(ts);
            let b_en = bg_words.last().map(|w| w.end_ms);
            Some(Box::new(LyricLine {
                timestamp_ms: b_ts,
                end_ms: b_en,
                text: b_txt,
                romanized: None,
                words: bg_words,
                background: None,
            }))
        } else if !bg_plain_parts.is_empty() {
            Some(Box::new(LyricLine {
                timestamp_ms: ts,
                end_ms: en,
                text: bg_plain_parts.join(" "),
                romanized: None,
                words: Vec::new(),
                background: None,
            }))
        } else {
            None
        };
        lines.push(LyricLine {
            timestamp_ms: ts,
            end_ms: en,
            text: full_text,
            romanized: None,
            words: lead_words,
            background: bg_line,
        });
    }
    lines.sort_by_key(|l| l.timestamp_ms);
    lines
}

fn normalize_match_str(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\'' && c != '\u{2019}' && c != '\u{2018}')
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_internet_available() -> bool {
    ureq::get("https://lrclib.net/api/search?q=ping")
        .timeout(Duration::from_millis(1500))
        .set("User-Agent", "ReChord-PC/1.18")
        .call()
        .is_ok()
}

/// Plain (unsynced) lyrics MUST stay marked `is_synced = false, timing_estimated = false`
/// instead of inventing fake linear `dur * i / n` timestamps that fire over the intro and
/// drift wildly late -> on-time -> early across verses and bridges.
pub fn apply_estimated_timing(_parsed: &mut SyncedLyrics, _duration_secs: f64) {
    // Intentionally a no-op: only genuine timed lyrics drive karaoke cues.
}

pub fn resolve_lyrics_with_cache(
    cache_path: &Path,
    file_path: Option<&Path>,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
) -> SyncedLyrics {
    resolve_lyrics_with_addons_and_cache(cache_path, file_path, title, artist, album, duration_secs, "", None, None)
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_lyrics_with_addons_and_cache(
    cache_path: &Path,
    file_path: Option<&Path>,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
    video_id: &str,
    addons: Option<&crate::addons::AddonRegistry>,
    vault: Option<&crate::storage::secure_vault::SecureSecrets>,
) -> SyncedLyrics {
    // 0. Instrumental tracks NEVER receive or display vocal lyrics!
    if is_instrumental_track(title, album, file_path) {
        return SyncedLyrics {
            lines: Vec::new(),
            is_synced: false,
            timing_estimated: false,
            source: "Instrumental track (no lyrics)".into(),
            validated_online: false,
            per_track_offset_ms: 0,
        };
    }

    let mut cache = LyricsTimingCache::load_from(cache_path);
    let saved_offset = cache.get(title, artist).map(|e| e.offset_ms).unwrap_or(0);

    // Helper: finalize parsed lyrics, run online Google `dt=rm` morphological romanization
    // when non-Latin text is present, and persist both raw LRC + romanized lines to cache.
    let mut finalize_and_cache = |mut parsed: SyncedLyrics, raw_for_cache: &str, save_to_cache: bool, cache: &mut LyricsTimingCache| -> SyncedLyrics {
        apply_estimated_timing(&mut parsed, duration_secs);
        parsed.per_track_offset_ms = saved_offset;
        let needs_rom = parsed.lines.iter().any(|l| cjk_romanizer::contains_cjk_script(&l.text));
        let rom_lines = if needs_rom {
            let texts: Vec<String> = parsed.lines.iter().map(|l| l.text.clone()).collect();
            let rm = cjk_romanizer::romanize_lines_online(&texts);
            parsed.apply_romanized_lines(rm.clone());
            rm
        } else {
            Vec::new()
        };
        if save_to_cache {
            cache.upsert_with_romanized(
                title,
                artist,
                raw_for_cache,
                &parsed.source,
                duration_secs,
                Some(saved_offset),
                rom_lines,
            );
            let _ = cache.save_to(cache_path);
        }
        parsed
    };

    // 1. Embedded audio tag FIRST only if timestamps pass strict accuracy validation
    //    (rejects wrong-cut radio-edit LRC, early-intro firing, and synthetic linear timestamps!).
    let mut embedded_fallback: Option<(SyncedLyrics, String)> = None;
    if let Some(p) = file_path {
        if let Some(embedded) = read_embedded_lyrics(p) {
            let parsed = SyncedLyrics::parse_lrc(&embedded, "Embedded audio tag");
            if parsed.is_embedded_timing_trustworthy(duration_secs) {
                if let Some(entry) = cache.get(title, artist) {
                    let cached_ok = entry.romanizer_version >= cjk_romanizer::ROMANIZER_CACHE_VERSION
                        && entry.romanized_lines.len() == parsed.lines.len()
                        && !entry.romanized_lines.is_empty()
                        && entry.romanized_lines.iter().all(|l| !cjk_romanizer::contains_cjk_script(l));
                    if cached_ok {
                        let mut p2 = parsed;
                        p2.per_track_offset_ms = entry.offset_ms;
                        p2.apply_romanized_lines(entry.romanized_lines.clone());
                        return p2;
                    }
                }
                return finalize_and_cache(parsed, &embedded, true, &mut cache);
            } else if !parsed.lines.is_empty() {
                // Keep as last-resort fallback if every online synced provider misses.
                embedded_fallback = Some((parsed, embedded));
            }
        }
    }

    // 2. Installed LyricsProvider & TIDAL HiResAudio Add-ons (strictly verified!)
    if let (Some(reg), Some(sec)) = (addons, vault) {
        if let Some((raw, src)) = reg.resolve_lyrics_from_addons(sec, title, artist, album, video_id) {
            let mut parsed = SyncedLyrics::parse_lrc(&raw, &src);
            if parsed.is_timing_valid_for_duration(duration_secs) {
                parsed.validated_online = true;
                return finalize_and_cache(parsed, &raw, true, &mut cache);
            }
        }
    }

    // 3. LyricsPlus (Apple Music / Musixmatch / Spotify syllable-synced, strict LyricsMatcher)
    if let Some(mut parsed) = fetch_lyricsplus_strict(title, artist, album, duration_secs, video_id) {
        if parsed.is_timing_valid_for_duration(duration_secs) {
            parsed.validated_online = true;
            let raw = parsed.to_lrc_string();
            return finalize_and_cache(parsed, &raw, true, &mut cache);
        }
    }

    // 4. BetterLyrics + Portato (TTML word-synced)
    if let Some(mut parsed) = fetch_betterlyrics_strict(title, artist, album, duration_secs) {
        if !parsed.lines.is_empty() {
            parsed.validated_online = true;
            let raw = parsed.to_lrc_string();
            return finalize_and_cache(parsed, &raw, true, &mut cache);
        }
    }

    // 5. LRCLIB (exact `/api/get` + strict `LyricsMatcher` `/api/search` — zero sequel collisions!)
    if let Some((raw_lrc, online_src)) = fetch_lrclib_validated(title, artist, album, duration_secs) {
        let mut parsed = SyncedLyrics::parse_lrc(&raw_lrc, &online_src);
        if parsed.is_timing_valid_for_duration(duration_secs) {
            parsed.validated_online = true;
            return finalize_and_cache(parsed, &raw_lrc, true, &mut cache);
        }
    }

    // 6. KuGou (massive J-Pop / K-Pop / Anime / Tokusatsu catalog, strictly verified by LyricsMatcher)
    if let Some((raw_lrc, src)) = fetch_kugou_strict(title, artist, duration_secs) {
        let mut parsed = SyncedLyrics::parse_lrc(&raw_lrc, &src);
        if parsed.is_timing_valid_for_duration(duration_secs) {
            parsed.validated_online = true;
            return finalize_and_cache(parsed, &raw_lrc, true, &mut cache);
        }
    }

    // 7. SimpMusic (videoId-indexed YouTube Music lyrics)
    if !video_id.trim().is_empty() {
        if let Some((raw_lrc, src)) = fetch_simpmusic(video_id, duration_secs) {
            let mut parsed = SyncedLyrics::parse_lrc(&raw_lrc, &src);
            if !parsed.lines.is_empty() {
                parsed.validated_online = true;
                return finalize_and_cache(parsed, &raw_lrc, true, &mut cache);
            }
        }
    }

    // 8. Persistent verified offline cache (only if previously validated; preserves romanized_lines!)
    if let Some(entry) = cache.get(title, artist) {
        let mut parsed = SyncedLyrics::parse_lrc(&entry.raw_lrc, &format!("{} (Offline Cache)", entry.source));
        parsed.per_track_offset_ms = entry.offset_ms;
        if !parsed.lines.is_empty() {
            apply_estimated_timing(&mut parsed, duration_secs);
            if entry.romanizer_version >= cjk_romanizer::ROMANIZER_CACHE_VERSION
                && entry.romanized_lines.len() == parsed.lines.len()
                && !entry.romanized_lines.is_empty()
            {
                parsed.apply_romanized_lines(entry.romanized_lines.clone());
                return parsed;
            }
            let raw = entry.raw_lrc.clone();
            return finalize_and_cache(parsed, &raw, true, &mut cache);
        }
    }

    // 9. Local `.lrc` sidecar or plain embedded tag fallback
    if let Some(p) = file_path {
        let lrc_path = p.with_extension("lrc");
        if lrc_path.exists() {
            if let Ok(raw) = fs::read_to_string(&lrc_path) {
                let parsed = SyncedLyrics::parse_lrc(&raw, "Local .lrc file");
                if !parsed.lines.is_empty() {
                    return finalize_and_cache(parsed, &raw, true, &mut cache);
                }
            }
        }
        if let Some((parsed, embedded)) = embedded_fallback.take() {
            return finalize_and_cache(parsed, &embedded, false, &mut cache);
        }
    }

    SyncedLyrics {
        lines: Vec::new(),
        is_synced: false,
        timing_estimated: false,
        source: "No lyrics available for this track".into(),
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
    resolve_lyrics_with_cache(&lyrics_cache_file_path(), file_path, title, artist, album, duration_secs)
}

// =============================================================================
// Online Multi-Provider Clients (Android Parity)
// =============================================================================

fn clean_search_title(raw: &str) -> String {
    let mut s = strip_leading_track_num(raw).to_string();
    for sep in [" - ", " – ", " — "] {
        if let Some((a, b)) = s.split_once(sep) {
            if cjk_romanizer::contains_cjk_script(a) && !cjk_romanizer::contains_cjk_script(b) {
                s = a.to_string();
                break;
            }
        }
    }
    s.trim().to_string()
}

fn clean_search_artist(raw: &str) -> String {
    let t = raw.trim().trim_end_matches(" - Topic").trim();
    if t.is_empty() || t.eq_ignore_ascii_case("unknown artist") || t.eq_ignore_ascii_case("local music") {
        return String::new();
    }
    t.to_string()
}

fn fetch_lyricsplus_strict(
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
    video_id: &str,
) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() {
        return None;
    }
    for host in ["https://lyricsplus.prjktla.my.id", "https://lyricsplus.binimum.org"] {
        let mut req = ureq::get(&format!("{host}/v2/lyrics/get"))
            .timeout(Duration::from_secs(4))
            .set("User-Agent", "ReChord/1.18")
            .query("title", &t_clean);
        if !a_clean.is_empty() {
            req = req.query("artist", &a_clean);
        }
        let dur_s = if duration_secs > 1.0 { format!("{}", duration_secs.round() as i64) } else { "-1".into() };
        req = req.query("duration", &dur_s);
        if !album.trim().is_empty() && album != "Local Music" {
            req = req.query("album", album);
        }
        if !video_id.trim().is_empty() {
            req = req.query("id", video_id);
        }
        let Ok(resp) = req.call() else { continue; };
        let Ok(val) = resp.into_json::<serde_json::Value>() else { continue; };
        if val.get("isError").and_then(|v| v.as_bool()) == Some(true) { continue; }
        let meta = val.get("metadata");
        let ret_t = val.get("trackName").or_else(|| val.get("title")).or_else(|| meta.and_then(|m| m.get("trackName").or_else(|| m.get("title")))).and_then(|v| v.as_str()).unwrap_or("");
        let ret_a = val.get("artistName").or_else(|| val.get("artist")).or_else(|| meta.and_then(|m| m.get("artistName").or_else(|| m.get("artist")))).and_then(|v| v.as_str()).unwrap_or("");
        if !ret_t.is_empty() && !titles_match_strict(title, ret_t) {
            continue;
        }
        if !a_clean.is_empty() && !ret_a.is_empty() && !artists_share_credit(&a_clean, ret_a) {
            continue;
        }
        // Structured word/syllable-synced JSON
        if let Some(arr) = val.get("lyrics").and_then(|v| v.as_array()) {
            let mut lines = Vec::new();
            for item in arr {
                let start = item.get("time").and_then(|v| v.as_u64()).unwrap_or(0);
                let dur = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
                let mut words = Vec::new();
                if let Some(syls) = item.get("syllabus").and_then(|v| v.as_array()) {
                    let has_spaces = syls.iter().any(|sy| {
                        sy.get("text").and_then(|v| v.as_str()).map(|s| s.chars().any(char::is_whitespace)).unwrap_or(false)
                    });
                    let mut cur_w = String::new();
                    let mut cur_st = start;
                    let mut cur_en = start;
                    for sy in syls {
                        let st = sy.get("time").and_then(|v| v.as_u64()).unwrap_or(start);
                        let sd = sy.get("duration").and_then(|v| v.as_u64()).unwrap_or(180);
                        let raw_s = sy.get("text").and_then(|v| v.as_str()).unwrap_or("");
                        let trimmed = raw_s.trim();
                        if trimmed.is_empty() {
                            if !cur_w.is_empty() {
                                words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: std::mem::take(&mut cur_w) });
                            }
                            continue;
                        }
                        let starts_ws = raw_s.chars().next().map(char::is_whitespace).unwrap_or(false);
                        let ends_ws = raw_s.chars().last().map(char::is_whitespace).unwrap_or(false);
                        let is_cjk = trimmed.chars().any(cjk_romanizer::is_foreign_script_char);
                        if !has_spaces || is_cjk || starts_ws {
                            if !cur_w.is_empty() {
                                words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: std::mem::take(&mut cur_w) });
                            }
                        }
                        if cur_w.is_empty() {
                            cur_st = st;
                        }
                        cur_w.push_str(trimmed);
                        cur_en = cur_en.max(st + sd.max(60));
                        if !has_spaces || is_cjk || ends_ws {
                            words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: std::mem::take(&mut cur_w) });
                        }
                    }
                    if !cur_w.is_empty() {
                        words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: cur_w });
                    }
                }
                let text = if !words.is_empty() {
                    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
                } else {
                    item.get("text").and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
                };
                if !text.is_empty() {
                    let ts = words.first().map(|w| w.start_ms.min(start)).unwrap_or(start);
                    let en = words.last().map(|w| w.end_ms).or_else(|| if dur > 0 { Some(start + dur) } else { None });
                    lines.push(LyricLine { timestamp_ms: ts, end_ms: en, text, romanized: None, words, background: None });
                }
            }
            if !lines.is_empty() {
                lines.sort_by_key(|l| l.timestamp_ms);
                lines = with_background_vocals(lines);
                return Some(SyncedLyrics {
                    lines,
                    is_synced: true,
                    timing_estimated: false,
                    source: "YouLyPlus (LyricsPlus)".into(),
                    validated_online: true,
                    per_track_offset_ms: 0,
                });
            }
        }
        if let Some(synced) = val.get("syncedLyrics").and_then(|v| v.as_str()) {
            if !synced.trim().is_empty() {
                return Some(SyncedLyrics::parse_lrc(synced, "LyricsPlus"));
            }
        }
        if let Some(plain) = val.get("plainLyrics").and_then(|v| v.as_str()) {
            if !plain.trim().is_empty() {
                return Some(SyncedLyrics::parse_lrc(plain, "LyricsPlus (Plain)"));
            }
        }
    }
    None
}

fn fetch_betterlyrics_strict(title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() || a_clean.is_empty() {
        return None;
    }
    for (ep, label) in [
        ("https://lyrics-api.boidu.dev/getLyrics", "BetterLyrics (TTML)"),
        ("https://lyrics-api.boidu.dev/qq/getLyrics", "BetterLyrics Portato"),
    ] {
        let mut req = ureq::get(ep)
            .timeout(Duration::from_secs(4))
            .set("User-Agent", "ReChord/1.18")
            .query("s", &t_clean)
            .query("a", &a_clean);
        if duration_secs > 1.0 {
            let d = format!("{}", duration_secs.round() as u64);
            req = req.query("d", &d);
        }
        if !album.trim().is_empty() && album != "Local Music" {
            req = req.query("al", album);
        }
        let Ok(resp) = req.call() else { continue; };
        let Ok(body) = resp.into_string() else { continue; };
        if body.trim().is_empty() { continue; }
        let raw_doc = if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            v.get("ttml")
                .or_else(|| v.get("lyrics"))
                .or_else(|| v.get("syncedLyrics"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            body
        };
        if raw_doc.trim().is_empty() { continue; }
        let parsed = SyncedLyrics::parse_lrc(&raw_doc, label);
        if !parsed.lines.is_empty() && (duration_secs <= 5.0 || parsed.is_timing_valid_for_duration(duration_secs)) {
            return Some(parsed);
        }
    }
    None
}

fn fetch_lrclib_validated(title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<(String, String)> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    let try_get = |t_q: &str, a_q: &str, alb_q: Option<&str>| -> Option<(String, String)> {
        if t_q.is_empty() || a_q.is_empty() { return None; }
        let mut req = ureq::get("https://lrclib.net/api/get")
            .timeout(Duration::from_secs(3))
            .set("User-Agent", "ReChord/1.18")
            .query("track_name", t_q)
            .query("artist_name", a_q);
        if let Some(al) = alb_q.filter(|s| !s.trim().is_empty() && *s != "Local Music") {
            req = req.query("album_name", al);
        }
        if duration_secs > 1.0 && alb_q.is_some() {
            let dur_str = format!("{}", duration_secs.round() as u64);
            req = req.query("duration", &dur_str);
        }
        let json = req.call().ok()?.into_json::<serde_json::Value>().ok()?;
        let ret_t = json.get("trackName").or_else(|| json.get("name")).and_then(|v| v.as_str()).unwrap_or(t_q);
        let ret_a = json.get("artistName").and_then(|v| v.as_str()).unwrap_or(a_q);
        let ret_d = json.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if !strict_recording_match(title, artist, ret_t, ret_a, ret_d, duration_secs) {
            return None;
        }
        if let Some(synced) = json.get("syncedLyrics").and_then(|v| v.as_str()) {
            if !synced.trim().is_empty() { return Some((synced.to_string(), "LRCLIB (Exact Match)".into())); }
        }
        if let Some(plain) = json.get("plainLyrics").and_then(|v| v.as_str()) {
            if !plain.trim().is_empty() { return Some((plain.to_string(), "LRCLIB (Plain)".into())); }
        }
        None
    };

    if let Some(hit) = try_get(title, artist, Some(album))
        .or_else(|| try_get(&t_clean, &a_clean, None))
    {
        return Some(hit);
    }

    let mut queries: Vec<String> = Vec::new();
    let alt_titles = bilingual_title_cores(title);
    if !a_clean.is_empty() {
        queries.push(format!("{a_clean} {t_clean}"));
    }
    queries.push(t_clean.clone());
    for alt in alt_titles {
        if !alt.eq_ignore_ascii_case(&t_clean) {
            if !a_clean.is_empty() {
                queries.push(format!("{a_clean} {alt}"));
            }
            queries.push(alt);
        }
    }
    let mut best_synced: Option<(f64, String)> = None;
    let mut best_plain: Option<String> = None;

    for q in queries {
        let qt = q.trim();
        if qt.is_empty() { continue; }
        let Ok(resp) = ureq::get("https://lrclib.net/api/search")
            .timeout(Duration::from_secs(3))
            .set("User-Agent", "ReChord/1.18")
            .query("q", qt)
            .call()
        else { continue; };
        let Ok(arr) = resp.into_json::<Vec<serde_json::Value>>() else { continue; };
        for item in arr {
            let cand_title = item.get("trackName").or_else(|| item.get("name")).and_then(|v| v.as_str()).unwrap_or("");
            let cand_artist = item.get("artistName").and_then(|v| v.as_str()).unwrap_or("");
            let cand_dur = item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if !strict_recording_match(title, artist, cand_title, cand_artist, cand_dur, duration_secs) {
                continue;
            }
            let diff = if duration_secs > 1.0 && cand_dur > 1.0 { (cand_dur - duration_secs).abs() } else { 5.0 };
            if let Some(synced) = item.get("syncedLyrics").and_then(|v| v.as_str()) {
                if !synced.trim().is_empty() && best_synced.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
                    best_synced = Some((diff, synced.to_string()));
                }
            } else if best_plain.is_none() {
                if let Some(plain) = item.get("plainLyrics").and_then(|v| v.as_str()) {
                    if !plain.trim().is_empty() { best_plain = Some(plain.to_string()); }
                }
            }
        }
        if best_synced.is_some() { break; }
    }
    if let Some((_, lrc)) = best_synced { return Some((lrc, "LRCLIB (Strict Match)".into())); }
    best_plain.map(|p| (p, "LRCLIB (Plain)".into()))
}

fn fetch_kugou_strict(title: &str, artist: &str, duration_secs: f64) -> Option<(String, String)> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let kw = if a_clean.is_empty() { t_clean.clone() } else { format!("{t_clean} - {a_clean}") };

    let mut req = ureq::get("https://lyrics.kugou.com/search")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("ver", "1")
        .query("man", "yes")
        .query("client", "pc")
        .query("keyword", &kw);
    if duration_secs > 1.0 {
        let d_ms = format!("{}", (duration_secs * 1000.0).round() as u64);
        req = req.query("duration", &d_ms);
    }
    let val: serde_json::Value = req.call().ok()?.into_json().ok()?;
    let cands = val.get("candidates")?.as_array()?;
    let mut matching: Vec<(f64, String, String)> = Vec::new();
    for c in cands {
        let song = c.get("song").and_then(|v| v.as_str()).unwrap_or("");
        let singer = c.get("singer").and_then(|v| v.as_str()).unwrap_or("");
        let dur_s = c.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0;
        if !strict_recording_match(title, artist, song, singer, dur_s, duration_secs) {
            continue;
        }
        let id = c.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let ak = c.get("accesskey").and_then(|v| v.as_str()).unwrap_or("");
        if id.is_empty() || ak.is_empty() { continue; }
        let diff = if duration_secs > 1.0 && dur_s > 1.0 { (dur_s - duration_secs).abs() } else { 5.0 };
        matching.push((diff, id.to_string(), ak.to_string()));
    }
    matching.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, id, ak) in matching.into_iter().take(2) {
        let Ok(resp) = ureq::get("https://lyrics.kugou.com/download")
            .timeout(Duration::from_secs(4))
            .set("User-Agent", "ReChord/1.18")
            .query("fmt", "lrc")
            .query("charset", "utf8")
            .query("client", "pc")
            .query("ver", "1")
            .query("id", &id)
            .query("accesskey", &ak)
            .call()
        else { continue; };
        let Ok(dl) = resp.into_json::<serde_json::Value>() else { continue; };
        let Some(b64) = dl.get("content").and_then(|v| v.as_str()) else { continue; };
        if let Some(lrc) = decode_base64_utf8(b64) {
            if !lrc.trim().is_empty() {
                return Some((lrc, "KuGou (Strict Match)".into()));
            }
        }
    }
    None
}

fn fetch_simpmusic(video_id: &str, duration_secs: f64) -> Option<(String, String)> {
    let vid = video_id.trim();
    if vid.is_empty() { return None; }
    let url = format!("https://api-lyrics.simpmusic.org/v1/{vid}");
    let val: serde_json::Value = ureq::get(&url)
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let arr = val.get("data").and_then(|v| v.as_array())?;
    for item in arr {
        if let Some(s) = item.get("syncedLyrics").and_then(|v| v.as_str()) {
            if !s.trim().is_empty() {
                let p = SyncedLyrics::parse_lrc(s, "SimpMusic");
                if duration_secs <= 5.0 || p.is_timing_valid_for_duration(duration_secs) {
                    return Some((s.to_string(), "SimpMusic".into()));
                }
            }
        }
    }
    for item in arr {
        if let Some(p) = item.get("plainLyrics").and_then(|v| v.as_str()) {
            if !p.trim().is_empty() {
                return Some((p.to_string(), "SimpMusic (Plain)".into()));
            }
        }
    }
    None
}

fn decode_base64_utf8(input: &str) -> Option<String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in clean {
        if b == b'=' { break; }
        let v = val(b)?;
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    String::from_utf8(out).ok()
}

// =============================================================================
// Embedded Lyrics Reader & Permanent Lossless File Embedder
// =============================================================================

pub fn read_embedded_lyrics(path: &Path) -> Option<String> {
    if crate::audio::dsd::is_dsd_path(path) {
        if let Ok(info) = crate::audio::dsd::probe_dsd_file(path) {
            if let Some(l) = info.metadata.lyrics {
                if !l.trim().is_empty() { return Some(l); }
            }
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
    let mut probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let find_in = |rev: &symphonia::core::meta::MetadataRevision| -> Option<String> {
        for tag in rev.tags() {
            let k = tag.key.to_ascii_lowercase();
            if tag.std_key == Some(StandardTagKey::Lyrics)
                || k == "lyrics"
                || k == "unsyncedlyrics"
                || k == "syncedlyrics"
                || k == "©lyr"
                || k.starts_with("uslt")
                || k.starts_with("sylt")
                || k.contains("lyrics")
            {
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
        } else {
            let _ = f.seek(SeekFrom::Current(blen as i64));
        }
        if is_last { break; }
    }
    None
}

pub fn embed_lyrics_in_audio_file(path: &Path, lyrics_text: &str) -> Result<(), String> {
    let trimmed = lyrics_text.trim();
    if trimmed.is_empty() { return Err("Empty lyrics".into()); }
    if !path.is_file() { return Err("Audio file not found".into()); }
    if crate::audio::dsd::is_dsd_path(path) {
        return Err("DSD lyrics cached in lyrics_cache.json".into());
    }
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
    let mut vendor = "ReChord-PC/1.18".to_string();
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


fn find_matching_span_close(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut pos = 0usize;
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        let rem = &s[pos..];
        let next_open = rem.find("<span");
        let next_close = rem.find("</span>");
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                pos += o + 5;
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(pos + c);
                }
                pos += c + 7;
            }
            _ => return None,
        }
    }
    None
}

/// Detects NetEase YRC / QQ Music QRC word-timed format (`[start,dur](wStart,wDur,0)word`).
pub fn looks_like_yrc_or_qrc(raw: &str) -> bool {
    raw.lines().take(40).any(|l| {
        let t = l.trim();
        t.starts_with('[')
            && t.contains(',')
            && t.contains(']')
            && t.contains('(')
            && t.contains(')')
    })
}

/// Parses NetEase YRC (`[lineStart,lineDur](wordStart,wordDur,0)text`) and QQ QRC (`[lineStart,lineDur]text(wordStart,wordDur)`).
pub fn parse_yrc_qrc_lyrics(raw: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let t = raw_line.trim_start_matches('\u{feff}').trim();
        if !t.starts_with('[') { continue; }
        let Some(close_br) = t.find(']') else { continue; };
        let hdr = &t[1..close_br];
        let Some((s_str, d_str)) = hdr.split_once(',') else { continue; };
        let Ok(line_start) = s_str.trim().parse::<u64>() else { continue; };
        let line_dur = d_str.trim().parse::<u64>().unwrap_or(0);
        let body = &t[close_br + 1..];
        if body.trim().is_empty() { continue; }

        let mut words: Vec<LyricWord> = Vec::new();
        let mut cur_w = String::new();
        let mut cur_st = line_start;
        let mut cur_en = line_start;
        let mut rest = body;
        while let Some(op) = rest.find('(') {
            let before = &rest[..op];
            let after_op = &rest[op + 1..];
            let Some(cl) = after_op.find(')') else { break; };
            let tuple = &after_op[..cl];
            let nums: Vec<u64> = tuple.split(',').filter_map(|p| p.trim().parse::<u64>().ok()).collect();
            rest = &after_op[cl + 1..];
            if nums.len() < 2 { continue; }
            let (ws, wd) = (nums[0], nums[1]);
            // NetEase YRC places text AFTER `(ws,wd,0)` until next `(`; QQ QRC places text BEFORE `(ws,wd)`!
            let next_op = rest.find('(').unwrap_or(rest.len());
            let after_txt = &rest[..next_op];
            let seg_raw = if !before.trim().is_empty() && after_txt.trim().is_empty() {
                before
            } else {
                rest = &rest[next_op..];
                after_txt
            };
            let trimmed = seg_raw.trim();
            if trimmed.is_empty() {
                if !cur_w.is_empty() {
                    words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: std::mem::take(&mut cur_w) });
                }
                continue;
            }
            let starts_ws = seg_raw.chars().next().map(char::is_whitespace).unwrap_or(false);
            let ends_ws = seg_raw.chars().last().map(char::is_whitespace).unwrap_or(false);
            let is_cjk = trimmed.chars().any(cjk_romanizer::is_foreign_script_char);
            if starts_ws || is_cjk {
                if !cur_w.is_empty() {
                    words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: std::mem::take(&mut cur_w) });
                }
            }
            if cur_w.is_empty() { cur_st = ws; }
            cur_w.push_str(trimmed);
            cur_en = cur_en.max(ws + wd.max(60));
            if ends_ws || is_cjk {
                words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: std::mem::take(&mut cur_w) });
            }
        }
        if !cur_w.is_empty() {
            words.push(LyricWord { start_ms: cur_st, end_ms: cur_en.max(cur_st + 80), text: cur_w });
        }
        if words.is_empty() { continue; }
        let full_text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        let ts = words.first().map(|w| w.start_ms.min(line_start)).unwrap_or(line_start);
        let en = words.last().map(|w| w.end_ms).or_else(|| if line_dur > 0 { Some(line_start + line_dur) } else { None });
        lines.push(LyricLine {
            timestamp_ms: ts,
            end_ms: en,
            text: full_text,
            romanized: None,
            words,
            background: None,
        });
    }
    lines.sort_by_key(|l| l.timestamp_ms);
    lines
}

// =============================================================================
// Full Android Lyrics Provider Suite + Interactive Provider Picker Registry
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LyricsProviderId {
    YouLyPlus,
    BetterLyrics,
    LrcRed,
    SimpMusic,
    LrcLib,
    Deezer,
    NetEase,
    QqMusic,
    KuGou,
    BiniLyrics,
    BetterLyricsPortato,
    Unison,
    Addons,
    Embedded,
}

impl LyricsProviderId {
    pub const ALL: &'static [Self] = &[
        Self::YouLyPlus,
        Self::BetterLyrics,
        Self::LrcRed,
        Self::SimpMusic,
        Self::LrcLib,
        Self::Deezer,
        Self::NetEase,
        Self::QqMusic,
        Self::KuGou,
        Self::BiniLyrics,
        Self::BetterLyricsPortato,
        Self::Unison,
        Self::Addons,
        Self::Embedded,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::YouLyPlus => "YouLyPlus (LyricsPlus)",
            Self::BetterLyrics => "BetterLyrics",
            Self::LrcRed => "lrc.red",
            Self::SimpMusic => "SimpMusic",
            Self::LrcLib => "LRCLIB",
            Self::Deezer => "Deezer",
            Self::NetEase => "NetEase",
            Self::QqMusic => "QQ Music",
            Self::KuGou => "KuGou",
            Self::BiniLyrics => "BiniLyrics",
            Self::BetterLyricsPortato => "BetterLyrics Portato",
            Self::Unison => "Unison",
            Self::Addons => "Installed Add-ons",
            Self::Embedded => "Embedded Audio Tag",
        }
    }

    pub fn is_word_synced_capable(self) -> bool {
        matches!(
            self,
            Self::YouLyPlus
                | Self::BetterLyrics
                | Self::LrcRed
                | Self::SimpMusic
                | Self::Deezer
                | Self::NetEase
                | Self::BiniLyrics
                | Self::BetterLyricsPortato
                | Self::Unison
        )
    }

    pub fn is_on_demand_default(self) -> bool {
        matches!(self, Self::BiniLyrics | Self::BetterLyricsPortato | Self::Unison)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderFetchStatus {
    Found,
    NotFound,
    TapToFetch,
    Fetching,
}

#[derive(Debug, Clone)]
pub struct ProviderFetchEntry {
    pub id: LyricsProviderId,
    pub status: ProviderFetchStatus,
    pub lyrics: Option<SyncedLyrics>,
}

#[derive(Debug, Clone)]
pub struct LyricsMultiFetchResult {
    pub selected: SyncedLyrics,
    pub active_provider: Option<LyricsProviderId>,
    pub providers: Vec<ProviderFetchEntry>,
}

fn fetch_lrcred_strict(title: &str, artist: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let q = if a_clean.is_empty() { t_clean.clone() } else { format!("{t_clean} {a_clean}") };
    let val: serde_json::Value = ureq::get("https://lrc.red/search.json")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("q", &q)
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let hits = val.get("hits")?.as_array()?;
    let mut best: Option<(f64, String)> = None;
    for h in hits {
        let isrc = h.get("isrc").and_then(|v| v.as_str()).unwrap_or("").trim().to_ascii_uppercase();
        if isrc.len() != 12 || !isrc.bytes().all(|b| b.is_ascii_alphanumeric()) { continue; }
        let ht = h.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let ha = h.get("artist").and_then(|v| v.as_str()).unwrap_or("");
        let hd = h.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if !strict_recording_match(title, artist, ht, ha, hd, duration_secs) { continue; }
        let diff = if duration_secs > 1.0 && hd > 1.0 { (hd - duration_secs).abs() } else { 3.0 };
        if best.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
            best = Some((diff, isrc));
        }
    }
    let (_, isrc) = best?;
    let ttml = ureq::get(&format!("https://lrc.red/s/{isrc}.ttml"))
        .timeout(Duration::from_secs(5))
        .set("User-Agent", "ReChord/1.18")
        .call()
        .ok()?
        .into_string()
        .ok()?;
    let parsed = SyncedLyrics::parse_lrc(&ttml, "lrc.red");
    if parsed.is_timing_valid_for_duration(duration_secs) { Some(parsed) } else { None }
}

fn fetch_binilyrics_strict(title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let mut req = ureq::get("https://lyrics-api.binimum.org/")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("track", &t_clean);
    if !a_clean.is_empty() { req = req.query("artist", &a_clean); }
    if !album.trim().is_empty() && album != "Local Music" { req = req.query("album", album); }
    if duration_secs > 1.0 {
        let d = format!("{}", duration_secs.round() as u64);
        req = req.query("duration", &d);
    }
    let val: serde_json::Value = req.call().ok()?.into_json().ok()?;
    let results = val.get("results")?.as_array()?;
    let mut best_url: Option<(f64, String)> = None;
    for r in results {
        let rt = r.get("track_name").and_then(|v| v.as_str()).unwrap_or("");
        let ra = r.get("artist_name").and_then(|v| v.as_str()).unwrap_or("");
        let rd = r.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let lurl = r.get("lyricsUrl").and_then(|v| v.as_str()).unwrap_or("");
        if !lurl.starts_with("http") { continue; }
        if !strict_recording_match(title, artist, rt, ra, rd, duration_secs) { continue; }
        let diff = if duration_secs > 1.0 && rd > 1.0 { (rd - duration_secs).abs() } else { 3.0 };
        if best_url.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
            best_url = Some((diff, lurl.to_string()));
        }
    }
    let (_, doc_url) = best_url?;
    let doc = ureq::get(&doc_url)
        .timeout(Duration::from_secs(5))
        .set("User-Agent", "ReChord/1.18")
        .call()
        .ok()?
        .into_string()
        .ok()?;
    let parsed = SyncedLyrics::parse_lrc(&doc, "BiniLyrics");
    if parsed.is_timing_valid_for_duration(duration_secs) { Some(parsed) } else { None }
}

fn fetch_netease_strict(title: &str, artist: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let q = if a_clean.is_empty() { t_clean.clone() } else { format!("{t_clean} {a_clean}") };
    let val: serde_json::Value = ureq::get("https://music.163.com/api/search/get")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("s", &q)
        .query("type", "1")
        .query("limit", "10")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let songs = val.pointer("/result/songs")?.as_array()?;
    let mut best_id: Option<(f64, u64)> = None;
    for s in songs {
        let Some(id) = s.get("id").and_then(|v| v.as_u64()) else { continue; };
        let st = s.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let sa = s.get("artists").and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|a| a.get("name").and_then(|v| v.as_str())).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let sd = s.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0;
        if !strict_recording_match(title, artist, st, &sa, sd, duration_secs) { continue; }
        let diff = if duration_secs > 1.0 && sd > 1.0 { (sd - duration_secs).abs() } else { 4.0 };
        if best_id.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
            best_id = Some((diff, id));
        }
    }
    let (_, song_id) = best_id?;
    let lyr_val: serde_json::Value = ureq::get("https://music.163.com/api/song/lyric")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("id", &song_id.to_string())
        .query("lv", "1")
        .query("yv", "1")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let raw = lyr_val.pointer("/yrc/lyric").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty())
        .or_else(|| lyr_val.pointer("/lrc/lyric").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()))?;
    let parsed = SyncedLyrics::parse_lrc(raw, "NetEase");
    if parsed.is_timing_valid_for_duration(duration_secs) { Some(parsed) } else { None }
}

fn fetch_qq_music_strict(title: &str, artist: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let q = if a_clean.is_empty() { t_clean.clone() } else { format!("{t_clean} {a_clean}") };
    let search_body = serde_json::json!({
        "req": {
            "module": "music.search.SearchCgiService",
            "method": "DoSearchForQQMusicDesktop",
            "param": { "query": q, "num_per_page": 10, "page_num": 1, "search_type": 0 }
        }
    });
    let val: serde_json::Value = ureq::post("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .send_json(search_body)
        .ok()?
        .into_json()
        .ok()?;
    let list = val.pointer("/req/data/body/song/list")?.as_array()?;
    let mut best: Option<(f64, u64, String)> = None;
    for s in list {
        let Some(id) = s.get("id").and_then(|v| v.as_u64()) else { continue; };
        let mid = s.get("mid").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let st = s.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let sa = s.get("singer").and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|a| a.get("name").and_then(|v| v.as_str())).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let sd = s.get("interval").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if !strict_recording_match(title, artist, st, &sa, sd, duration_secs) { continue; }
        let diff = if duration_secs > 1.0 && sd > 1.0 { (sd - duration_secs).abs() } else { 4.0 };
        if best.as_ref().map(|(bd, _, _)| diff < *bd).unwrap_or(true) {
            best = Some((diff, id, mid));
        }
    }
    let (_, song_id, song_mid) = best?;
    let lyr_body = serde_json::json!({
        "req": {
            "module": "music.musichallSong.PlayLyricInfo",
            "method": "GetPlayLyricInfo",
            "param": { "songID": song_id, "songMID": song_mid }
        }
    });
    let lval: serde_json::Value = ureq::post("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .send_json(lyr_body)
        .ok()?
        .into_json()
        .ok()?;
    let b64 = lval.pointer("/req/data/lyric").and_then(|v| v.as_str())?;
    let decoded = decode_base64_utf8(b64)?;
    let parsed = SyncedLyrics::parse_lrc(&decoded, "QQ Music");
    if parsed.is_timing_valid_for_duration(duration_secs) { Some(parsed) } else { None }
}

fn fetch_deezer_lyrics_strict(title: &str, artist: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let q = if a_clean.is_empty() { t_clean.clone() } else { format!("{t_clean} {a_clean}") };
    let sval: serde_json::Value = ureq::get("https://api.deezer.com/search")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("q", &q)
        .query("limit", "10")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let data = sval.get("data")?.as_array()?;
    let mut best_id: Option<(f64, u64)> = None;
    for s in data {
        let Some(id) = s.get("id").and_then(|v| v.as_u64()) else { continue; };
        let st = s.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let sa = s.pointer("/artist/name").and_then(|v| v.as_str()).unwrap_or("");
        let sd = s.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if !strict_recording_match(title, artist, st, sa, sd, duration_secs) { continue; }
        let diff = if duration_secs > 1.0 && sd > 1.0 { (sd - duration_secs).abs() } else { 4.0 };
        if best_id.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
            best_id = Some((diff, id));
        }
    }
    let (_, track_id) = best_id?;
    let jwt_val: serde_json::Value = ureq::get("https://auth.deezer.com/login/anonymous")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("jo", "p")
        .query("rto", "c")
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let jwt = jwt_val.get("jwt").and_then(|v| v.as_str()).filter(|s| !s.is_empty())?;
    let gql = serde_json::json!({
        "query": format!(
            "query {{ track(trackId: \"{track_id}\") {{ lyrics {{ text synchronizedLines {{ milliseconds line }} synchronizedWordByWordLines {{ start words {{ start end word }} }} }} }} }}"
        )
    });
    let resp_val: serde_json::Value = ureq::post("https://pipe.deezer.com/api")
        .timeout(Duration::from_secs(5))
        .set("Authorization", &format!("Bearer {jwt}"))
        .set("User-Agent", "ReChord/1.18")
        .send_json(gql)
        .ok()?
        .into_json()
        .ok()?;
    let lyr = resp_val.pointer("/data/track/lyrics")?;

    // Word-by-word first!
    if let Some(wbw) = lyr.get("synchronizedWordByWordLines").and_then(|v| v.as_array()) {
        let mut lines = Vec::new();
        for row in wbw {
            let Some(start) = row.get("start").and_then(|v| v.as_u64()) else { continue; };
            let mut words = Vec::new();
            if let Some(ws) = row.get("words").and_then(|v| v.as_array()) {
                for w in ws {
                    let wst = w.get("start").and_then(|v| v.as_u64()).unwrap_or(start);
                    let wen = w.get("end").and_then(|v| v.as_u64()).unwrap_or(wst + 250);
                    let txt = w.get("word").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if !txt.is_empty() {
                        words.push(LyricWord { start_ms: wst, end_ms: wen.max(wst + 80), text: txt.to_string() });
                    }
                }
            }
            if !words.is_empty() {
                let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
                let en = words.last().map(|w| w.end_ms);
                lines.push(LyricLine { timestamp_ms: start, end_ms: en, text, romanized: None, words, background: None });
            }
        }
        if !lines.is_empty() {
            lines.sort_by_key(|l| l.timestamp_ms);
            let parsed = SyncedLyrics {
                lines: with_background_vocals(lines),
                is_synced: true,
                timing_estimated: false,
                source: "Deezer".into(),
                validated_online: true,
                per_track_offset_ms: 0,
            };
            if parsed.is_timing_valid_for_duration(duration_secs) { return Some(parsed); }
        }
    }

    // Line-synced fallback
    if let Some(sl) = lyr.get("synchronizedLines").and_then(|v| v.as_array()) {
        let mut lines = Vec::new();
        for row in sl {
            let Some(ms) = row.get("milliseconds").and_then(|v| v.as_u64()) else { continue; };
            let txt = row.get("line").and_then(|v| v.as_str()).unwrap_or("").trim();
            if !txt.is_empty() {
                lines.push(LyricLine { timestamp_ms: ms, end_ms: None, text: txt.to_string(), romanized: None, words: Vec::new(), background: None });
            }
        }
        if !lines.is_empty() {
            lines.sort_by_key(|l| l.timestamp_ms);
            synthesize_line_words(&mut lines);
            let parsed = SyncedLyrics {
                lines: with_background_vocals(lines),
                is_synced: true,
                timing_estimated: false,
                source: "Deezer".into(),
                validated_online: true,
                per_track_offset_ms: 0,
            };
            if parsed.is_timing_valid_for_duration(duration_secs) { return Some(parsed); }
        }
    }
    None
}

fn fetch_unison_strict(title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() { return None; }
    let mut req = ureq::get("https://unison.boidu.dev/lyrics")
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("song", &t_clean);
    if !a_clean.is_empty() { req = req.query("artist", &a_clean); }
    if !album.trim().is_empty() && album != "Local Music" { req = req.query("album", album); }
    if duration_secs > 1.0 {
        let d = format!("{}", duration_secs.round() as u64);
        req = req.query("duration", &d);
    }
    let val: serde_json::Value = req.call().ok()?.into_json().ok()?;
    if val.get("success").and_then(|v| v.as_bool()) != Some(true) { return None; }
    let data = val.get("data")?;
    let ds = data.get("song").and_then(|v| v.as_str()).unwrap_or("");
    let da = data.get("artist").and_then(|v| v.as_str()).unwrap_or("");
    if !ds.is_empty() && !titles_match_strict(title, ds) { return None; }
    if !a_clean.is_empty() && !da.is_empty() && !artists_share_credit(&a_clean, da) { return None; }
    let body = data.get("lyrics").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty())?;
    let parsed = SyncedLyrics::parse_lrc(body, "Unison");
    if parsed.is_timing_valid_for_duration(duration_secs) { Some(parsed) } else { None }
}

fn fetch_betterlyrics_single(endpoint: &str, label: &str, title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<SyncedLyrics> {
    let t_clean = clean_search_title(title);
    let a_clean = clean_search_artist(artist);
    if t_clean.is_empty() || a_clean.is_empty() { return None; }
    let mut req = ureq::get(endpoint)
        .timeout(Duration::from_secs(4))
        .set("User-Agent", "ReChord/1.18")
        .query("s", &t_clean)
        .query("a", &a_clean);
    if duration_secs > 1.0 {
        let d = format!("{}", duration_secs.round() as u64);
        req = req.query("d", &d);
    }
    if !album.trim().is_empty() && album != "Local Music" { req = req.query("al", album); }
    let body = req.call().ok()?.into_string().ok()?;
    if body.trim().is_empty() { return None; }
    let raw_doc = if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
        v.get("ttml").or_else(|| v.get("lyrics")).or_else(|| v.get("syncedLyrics")).and_then(|x| x.as_str()).unwrap_or("").to_string()
    } else {
        body
    };
    if raw_doc.trim().is_empty() { return None; }
    let parsed = SyncedLyrics::parse_lrc(&raw_doc, label);
    if !parsed.lines.is_empty() && (duration_secs <= 5.0 || parsed.is_timing_valid_for_duration(duration_secs)) {
        Some(parsed)
    } else {
        None
    }
}

/// Fetches a single lyrics provider on-demand (used by the interactive "Choose lyrics provider" modal).
#[allow(clippy::too_many_arguments)]
pub fn fetch_single_provider(
    provider: LyricsProviderId,
    file_path: Option<&Path>,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
    video_id: &str,
    addons: Option<&crate::addons::AddonRegistry>,
    vault: Option<&crate::storage::secure_vault::SecureSecrets>,
) -> Option<SyncedLyrics> {
    let mut hit = match provider {
        LyricsProviderId::YouLyPlus => fetch_lyricsplus_strict(title, artist, album, duration_secs, video_id)
            .filter(|p| p.is_timing_valid_for_duration(duration_secs)),
        LyricsProviderId::BetterLyrics => fetch_betterlyrics_single("https://lyrics-api.boidu.dev/getLyrics", "BetterLyrics", title, artist, album, duration_secs),
        LyricsProviderId::BetterLyricsPortato => fetch_betterlyrics_single("https://lyrics-api.boidu.dev/qq/getLyrics", "BetterLyrics Portato", title, artist, album, duration_secs),
        LyricsProviderId::LrcRed => fetch_lrcred_strict(title, artist, duration_secs),
        LyricsProviderId::BiniLyrics => fetch_binilyrics_strict(title, artist, album, duration_secs),
        LyricsProviderId::SimpMusic => fetch_simpmusic(video_id, duration_secs).map(|(raw, _)| SyncedLyrics::parse_lrc(&raw, "SimpMusic")),
        LyricsProviderId::LrcLib => fetch_lrclib_validated(title, artist, album, duration_secs)
            .map(|(raw, _)| SyncedLyrics::parse_lrc(&raw, "LRCLIB"))
            .filter(|p| p.is_timing_valid_for_duration(duration_secs)),
        LyricsProviderId::Deezer => fetch_deezer_lyrics_strict(title, artist, duration_secs),
        LyricsProviderId::NetEase => fetch_netease_strict(title, artist, duration_secs),
        LyricsProviderId::QqMusic => fetch_qq_music_strict(title, artist, duration_secs),
        LyricsProviderId::KuGou => fetch_kugou_strict(title, artist, duration_secs)
            .map(|(raw, _)| SyncedLyrics::parse_lrc(&raw, "KuGou"))
            .filter(|p| p.is_timing_valid_for_duration(duration_secs)),
        LyricsProviderId::Unison => fetch_unison_strict(title, artist, album, duration_secs),
        LyricsProviderId::Addons => {
            if let (Some(reg), Some(sec)) = (addons, vault) {
                reg.resolve_lyrics_from_addons(sec, title, artist, album, video_id)
                    .map(|(raw, src)| SyncedLyrics::parse_lrc(&raw, &src))
                    .filter(|p| p.is_timing_valid_for_duration(duration_secs))
            } else {
                None
            }
        }
        LyricsProviderId::Embedded => file_path
            .and_then(read_embedded_lyrics)
            .map(|raw| SyncedLyrics::parse_lrc(&raw, "Embedded Audio Tag"))
            .filter(|p| !p.lines.is_empty()),
    }?;
    hit.validated_online = !matches!(provider, LyricsProviderId::Embedded);
    if hit.lines.iter().any(|l| cjk_romanizer::contains_cjk_script(&l.text)) {
        let texts: Vec<String> = hit.lines.iter().map(|l| l.text.clone()).collect();
        hit.apply_romanized_lines(cjk_romanizer::romanize_lines_online(&texts));
    }
    Some(hit)
}

/// Android-parity multi-provider lyrics lookup: queries word-synced + catalog providers in
/// parallel batches, prefers word-synced providers (YouLyPlus / lrc.red / BetterLyrics /
/// NetEase YRC / Deezer word-by-word) over line-only LRC, caches results + romanization,
/// and returns every provider's status for the interactive "Choose lyrics provider" modal!
#[allow(clippy::too_many_arguments)]
pub fn resolve_lyrics_multi_provider(
    cache_path: &Path,
    file_path: Option<&Path>,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: f64,
    video_id: &str,
    addons: Option<&crate::addons::AddonRegistry>,
    vault: Option<&crate::storage::secure_vault::SecureSecrets>,
) -> LyricsMultiFetchResult {
    let default_entries = || -> Vec<ProviderFetchEntry> {
        LyricsProviderId::ALL
            .iter()
            .map(|&id| ProviderFetchEntry {
                id,
                status: if id.is_on_demand_default() {
                    ProviderFetchStatus::TapToFetch
                } else {
                    ProviderFetchStatus::NotFound
                },
                lyrics: None,
            })
            .collect()
    };

    if is_instrumental_track(title, album, file_path) {
        return LyricsMultiFetchResult {
            selected: SyncedLyrics {
                lines: Vec::new(),
                is_synced: false,
                timing_estimated: false,
                source: "Instrumental track (no lyrics)".into(),
                validated_online: false,
                per_track_offset_ms: 0,
            },
            active_provider: None,
            providers: default_entries(),
        };
    }

    let mut cache = LyricsTimingCache::load_from(cache_path);
    let saved_offset = cache.get(title, artist).map(|e| e.offset_ms).unwrap_or(0);

    // Query primary Android providers concurrently using std::thread::scope!
    let auto_providers: &[LyricsProviderId] = &[
        LyricsProviderId::YouLyPlus,
        LyricsProviderId::BetterLyrics,
        LyricsProviderId::LrcRed,
        LyricsProviderId::LrcLib,
        LyricsProviderId::NetEase,
        LyricsProviderId::Deezer,
        LyricsProviderId::KuGou,
        LyricsProviderId::QqMusic,
        LyricsProviderId::SimpMusic,
        LyricsProviderId::Addons,
        LyricsProviderId::Embedded,
    ];

    let mut fetched_map: HashMap<LyricsProviderId, Option<SyncedLyrics>> = HashMap::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(auto_providers.len());
        for &pid in auto_providers {
            if pid == LyricsProviderId::SimpMusic && video_id.trim().is_empty() {
                continue;
            }
            if pid == LyricsProviderId::Embedded && file_path.is_none() {
                continue;
            }
            handles.push((
                pid,
                s.spawn(move || {
                    let res = match pid {
                        LyricsProviderId::YouLyPlus => fetch_lyricsplus_strict(title, artist, album, duration_secs, video_id)
                            .filter(|p| p.is_timing_valid_for_duration(duration_secs)),
                        LyricsProviderId::BetterLyrics => fetch_betterlyrics_single("https://lyrics-api.boidu.dev/getLyrics", "BetterLyrics", title, artist, album, duration_secs),
                        LyricsProviderId::LrcRed => fetch_lrcred_strict(title, artist, duration_secs),
                        LyricsProviderId::SimpMusic => fetch_simpmusic(video_id, duration_secs).map(|(raw, _)| SyncedLyrics::parse_lrc(&raw, "SimpMusic")),
                        LyricsProviderId::LrcLib => fetch_lrclib_validated(title, artist, album, duration_secs)
                            .map(|(raw, _)| SyncedLyrics::parse_lrc(&raw, "LRCLIB"))
                            .filter(|p| p.is_timing_valid_for_duration(duration_secs)),
                        LyricsProviderId::Deezer => fetch_deezer_lyrics_strict(title, artist, duration_secs),
                        LyricsProviderId::NetEase => fetch_netease_strict(title, artist, duration_secs),
                        LyricsProviderId::QqMusic => fetch_qq_music_strict(title, artist, duration_secs),
                        LyricsProviderId::KuGou => fetch_kugou_strict(title, artist, duration_secs)
                            .map(|(raw, _)| SyncedLyrics::parse_lrc(&raw, "KuGou"))
                            .filter(|p| p.is_timing_valid_for_duration(duration_secs)),
                        LyricsProviderId::Addons => {
                            if let (Some(reg), Some(sec)) = (addons, vault) {
                                reg.resolve_lyrics_from_addons(sec, title, artist, album, video_id)
                                    .map(|(raw, src)| SyncedLyrics::parse_lrc(&raw, &src))
                                    .filter(|p| p.is_timing_valid_for_duration(duration_secs))
                            } else {
                                None
                            }
                        }
                        LyricsProviderId::Embedded => file_path
                            .and_then(read_embedded_lyrics)
                            .map(|raw| SyncedLyrics::parse_lrc(&raw, "Embedded Audio Tag"))
                            .filter(|p| p.is_embedded_timing_trustworthy(duration_secs)),
                        _ => None,
                    };
                    res
                }),
            ));
        }
        for (pid, h) in handles {
            fetched_map.insert(pid, h.join().ok().flatten());
        }
    });

    // Rank winners: word-synced providers lead (YouLyPlus > lrc.red > BetterLyrics > NetEase > Deezer > SimpMusic),
    // then Addons > LRCLIB > KuGou > QQ Music > Embedded!
    let rank_order = [
        LyricsProviderId::YouLyPlus,
        LyricsProviderId::LrcRed,
        LyricsProviderId::BetterLyrics,
        LyricsProviderId::NetEase,
        LyricsProviderId::Deezer,
        LyricsProviderId::SimpMusic,
        LyricsProviderId::Addons,
        LyricsProviderId::LrcLib,
        LyricsProviderId::KuGou,
        LyricsProviderId::QqMusic,
        LyricsProviderId::Embedded,
    ];

    let mut chosen_id: Option<LyricsProviderId> = None;
    let mut chosen_lyrics: Option<SyncedLyrics> = None;

    // Pass 1: Prefer genuine word-synced results!
    for &pid in &rank_order {
        if let Some(Some(lyr)) = fetched_map.get(&pid) {
            if lyr.has_word_timings() && pid.is_word_synced_capable() {
                chosen_id = Some(pid);
                chosen_lyrics = Some(lyr.clone());
                break;
            }
        }
    }
    // Pass 2: Any valid line-synced result!
    if chosen_lyrics.is_none() {
        for &pid in &rank_order {
            if let Some(Some(lyr)) = fetched_map.get(&pid) {
                if lyr.is_synced && !lyr.lines.is_empty() {
                    chosen_id = Some(pid);
                    chosen_lyrics = Some(lyr.clone());
                    break;
                }
            }
        }
    }

    // Pass 3: Fallback to offline cache / local .lrc if completely offline
    let mut selected = if let Some(mut lyr) = chosen_lyrics {
        lyr.validated_online = !matches!(chosen_id, Some(LyricsProviderId::Embedded));
        lyr.per_track_offset_ms = saved_offset;
        let needs_rom = lyr.lines.iter().any(|l| cjk_romanizer::contains_cjk_script(&l.text));
        let rom_lines = if needs_rom {
            let texts: Vec<String> = lyr.lines.iter().map(|l| l.text.clone()).collect();
            let rm = cjk_romanizer::romanize_lines_online(&texts);
            lyr.apply_romanized_lines(rm.clone());
            rm
        } else {
            Vec::new()
        };
        let raw = lyr.to_lrc_string();
        cache.upsert_with_romanized(title, artist, &raw, &lyr.source, duration_secs, Some(saved_offset), rom_lines);
        let _ = cache.save_to(cache_path);
        lyr
    } else {
        resolve_lyrics_with_addons_and_cache(cache_path, file_path, title, artist, album, duration_secs, video_id, addons, vault)
    };

    // Keep chosen lyrics synchronized inside fetched_map so switching back preserves romanization
    if let Some(cid) = chosen_id {
        fetched_map.insert(cid, Some(selected.clone()));
    }
    selected.per_track_offset_ms = saved_offset;

    let providers = LyricsProviderId::ALL
        .iter()
        .map(|&id| {
            if id.is_on_demand_default() {
                ProviderFetchEntry { id, status: ProviderFetchStatus::TapToFetch, lyrics: None }
            } else if let Some(Some(lyr)) = fetched_map.remove(&id) {
                ProviderFetchEntry { id, status: ProviderFetchStatus::Found, lyrics: Some(lyr) }
            } else {
                ProviderFetchEntry { id, status: ProviderFetchStatus::NotFound, lyrics: None }
            }
        })
        .collect();

    LyricsMultiFetchResult {
        selected,
        active_provider: chosen_id,
        providers,
    }
}
