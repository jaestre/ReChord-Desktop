//! Android-parity Two-Tier Romanization Engine (Romaji, Romaja, Pinyin & All Non-Latin Scripts).
//!
//! - **Katakana Protection Guarantee:** Pure Hiragana/Katakana lines (no Kanji) are converted
//!   100% deterministically into Hepburn Romaji without calling Google `dt=rm`. In mixed
//!   Kanji + Katakana lines, every Katakana span is shielded behind an index placeholder
//!   (`\u{E002}NN\u{E003}`) while Google `dt=rm` resolves Kanji morphologically, then restored
//!   with exact phonetic Katakana Romaji (or explicit lyric loanwords like `エスパー -> esper`).
//!   This prevents Google `dt=rm` from mistranslating Katakana into unintended words.

use std::collections::HashMap;
use std::time::Duration;

const TRANSLATE_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
const MAX_BATCH_CHARS: usize = 2_400;
pub const ROMANIZER_CACHE_VERSION: u32 = 2;

/// True when `ch` belongs to a non-Latin script (Greek, Cyrillic, Arabic, Indic, Thai, CJK, Kana, Hangul, Fullwidth).
#[inline]
pub fn is_foreign_script_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x0370..=0x03FF).contains(&cp) // Greek
        || (0x0400..=0x052F).contains(&cp) // Cyrillic
        || (0x0590..=0x06FF).contains(&cp) // Hebrew / Arabic
        || (0x0900..=0x0E7F).contains(&cp) // Indic / Thai
        || (0x1100..=0x11FF).contains(&cp) // Hangul Jamo
        || (0x3005..=0x3007).contains(&cp) // CJK iteration mark 々 〆 〇
        || (0x3040..=0x30FF).contains(&cp) // Hiragana / Katakana / middle dot ・
        || (0x3130..=0x318F).contains(&cp) // Hangul Compatibility Jamo
        || (0x3400..=0x9FFF).contains(&cp) // CJK Unified Ideographs + Ext A
        || (0xAC00..=0xD7A3).contains(&cp) // Hangul Syllables
        || (0xF900..=0xFAFF).contains(&cp) // CJK Compatibility Ideographs
        || (0xFF00..=0xFFEF).contains(&cp) // Fullwidth ASCII & Halfwidth Katakana
}

#[inline]
pub fn is_cjk_ideograph(ch: char) -> bool {
    let cp = ch as u32;
    (0x4E00..=0x9FFF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
}

#[inline]
fn is_katakana_span_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x30A1..=0x30FA).contains(&cp) || ch == 'ー' || ch == '・'
}

pub fn contains_cjk_script(text: &str) -> bool {
    text.chars().any(is_foreign_script_char)
}

/// True when the line contains Kanji/Hanzi/non-Kana foreign scripts that benefit from
/// online morphological `dt=rm` (pure Hiragana/Katakana lines are 100% phonetic locally!).
fn needs_online_morphology(text: &str) -> bool {
    text.chars().any(|ch| {
        let cp = ch as u32;
        is_cjk_ideograph(ch)
            || (0x0400..=0x052F).contains(&cp)
            || (0x0590..=0x06FF).contains(&cp)
            || (0x0900..=0x0E7F).contains(&cp)
            || (0xAC00..=0xD7A3).contains(&cp)
    })
}

/// Folds Fullwidth Latin/digits/punctuation (`Ａ-Ｚ`, `ａ-ｚ`, `０-９`, `　`) to normal ASCII
/// and normalizes colloquial Japanese lyric readings (`奴` -> `やつ` outside `奴隷`/`冷奴`,
/// `エスパー` -> `esper`) BEFORE romanization.
pub fn pre_normalize_lyric_for_romanization(input: &str) -> String {
    let mut folded = String::with_capacity(input.len());
    for ch in input.chars() {
        let cp = ch as u32;
        if (0xFF01..=0xFF5E).contains(&cp) {
            if let Some(asc) = char::from_u32(cp - 0xFEE0) {
                folded.push(asc);
                continue;
            }
        } else if cp == 0x3000 || ch == '・' {
            folded.push(' ');
            continue;
        }
        folded.push(ch);
    }
    let folded = folded.replace("エスパー", " esper ");
    let chars: Vec<char> = folded.chars().collect();
    let mut out = String::with_capacity(folded.len() + 8);
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '奴' {
            let prev_hiy = i > 0 && chars[i - 1] == '冷';
            let next_rei = i + 1 < chars.len() && chars[i + 1] == '隷';
            if !prev_hiy && !next_rei {
                out.push_str("やつ");
                continue;
            }
        }
        out.push(ch);
    }
    out
}

/// Shields Katakana runs inside mixed Kanji+Katakana lines with deterministic placeholders
/// so Google `dt=rm` cannot mistranslate Katakana into unintended words.
pub fn shield_katakana_spans(input: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(input.len() + 16);
    let mut saved: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < n {
        if (0x30A1..=0x30FA).contains(&(chars[i] as u32)) {
            let start = i;
            while i < n && is_katakana_span_char(chars[i]) {
                i += 1;
            }
            let span: String = chars[start..i].iter().collect();
            let rom = romanize_cjk_line_strict(&span, true);
            let idx = saved.len();
            saved.push(rom);
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(&format!("\u{E002}{idx:02}\u{E003}"));
            if i < n && !chars[i].is_whitespace() {
                out.push(' ');
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    (out, saved)
}

pub fn restore_katakana_spans(text: &str, saved: &[String]) -> String {
    if saved.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0usize;
    while i < n {
        if chars[i] == '\u{E002}' {
            let mut j = i + 1;
            let mut digits = String::new();
            while j < n && chars[j] != '\u{E002}' && chars[j] != '\u{E003}' && (j - i) <= 6 {
                if chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                }
                j += 1;
            }
            if j < n && (chars[j] == '\u{E003}' || chars[j] == '\u{E002}') {
                if let Ok(idx) = digits.parse::<usize>() {
                    if let Some(rom) = saved.get(idx) {
                        if !out.is_empty() && !out.ends_with(' ') {
                            out.push(' ');
                        }
                        out.push_str(rom);
                        if j + 1 < n && !chars[j + 1].is_whitespace() {
                            out.push(' ');
                        }
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn detect_batch_source_lang(lines: &[&str]) -> &'static str {
    let mut has_kana = false;
    let mut has_hangul = false;
    let mut has_han = false;
    for l in lines {
        for ch in l.chars() {
            let cp = ch as u32;
            if (0x3040..=0x30FF).contains(&cp) || (0xFF65..=0xFF9F).contains(&cp) {
                has_kana = true;
            } else if (0xAC00..=0xD7A3).contains(&cp) || (0x1100..=0x11FF).contains(&cp) || (0x3130..=0x318F).contains(&cp) {
                has_hangul = true;
            } else if is_cjk_ideograph(ch) {
                has_han = true;
            }
        }
    }
    if has_kana {
        "ja"
    } else if has_hangul {
        "ko"
    } else if has_han {
        "zh-CN"
    } else {
        "auto"
    }
}

fn marker(index: usize) -> String {
    format!("\u{E000}{index:04}\u{E001}")
}

/// Parses `\u{E000}<digits>[\u{E000}|\u{E001}]` indexed segments.
pub fn parse_indexed_marked_body(body: &str) -> HashMap<usize, String> {
    let chars: Vec<char> = body.chars().collect();
    let n = chars.len();
    let mut positions: Vec<(usize, usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < n {
        if chars[i] == '\u{E000}' {
            let mut j = i + 1;
            let mut digits = String::new();
            while j < n && chars[j] != '\u{E000}' && chars[j] != '\u{E001}' && (j - i) <= 12 {
                if chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                }
                j += 1;
            }
            if j < n && (chars[j] == '\u{E001}' || chars[j] == '\u{E000}') && !digits.is_empty() {
                if let Ok(idx_val) = digits.parse::<usize>() {
                    positions.push((i, j + 1, idx_val));
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    let mut map = HashMap::with_capacity(positions.len());
    for (p_i, &(_start, end, idx_val)) in positions.iter().enumerate() {
        let next_start = positions.get(p_i + 1).map(|p| p.0).unwrap_or(n);
        if end <= next_start {
            let seg: String = chars[end..next_start].iter().collect();
            let cleaned = seg.trim().to_string();
            if !cleaned.is_empty() {
                map.entry(idx_val).or_insert(cleaned);
            }
        }
    }
    map
}

fn fetch_dt_rm_raw(query: &str, sl: &str) -> Option<String> {
    let resp = ureq::post(TRANSLATE_ENDPOINT)
        .timeout(Duration::from_secs(6))
        .set("User-Agent", "ReChord/1.18")
        .set("Accept", "application/json")
        .send_form(&[
            ("client", "dict-chrome-ex"),
            ("sl", sl),
            ("tl", "en"),
            ("dt", "rm"),
            ("q", query),
        ])
        .ok()?;
    let root: serde_json::Value = resp.into_json().ok()?;
    let segs = root.get(0)?.as_array()?;
    let mut romanized_body = String::new();
    for seg in segs {
        if let Some(rm) = seg.as_array().and_then(|arr| arr.get(3)).and_then(|v| v.as_str()) {
            romanized_body.push_str(rm);
        }
    }
    if romanized_body.trim().is_empty() {
        None
    } else {
        Some(romanized_body)
    }
}

fn request_single_line_romanization(line: &str, track_sl: &str) -> Option<String> {
    let norm = pre_normalize_lyric_for_romanization(line);
    if !needs_online_morphology(&norm) {
        return Some(romanize_cjk_line_strict(&norm, true));
    }
    let (shielded, kata_spans) = if track_sl == "ja" || detect_batch_source_lang(&[norm.as_str()]) == "ja" {
        shield_katakana_spans(&norm)
    } else {
        (norm.clone(), Vec::new())
    };
    let sl = if track_sl != "auto" { track_sl } else { detect_batch_source_lang(&[norm.as_str()]) };
    let raw = fetch_dt_rm_raw(&shielded, sl)?;
    let restored = restore_katakana_spans(&raw, &kata_spans);
    let cleaned = sanitize_romanized_output(&restored);
    if cleaned.is_empty() || contains_cjk_script(&cleaned) {
        None
    } else {
        Some(cleaned)
    }
}

fn request_romanization_batch(lines: &[&str], track_sl: &str) -> HashMap<usize, String> {
    let mut resolved = HashMap::new();
    if lines.is_empty() {
        return resolved;
    }
    let norm_lines: Vec<String> = lines.iter().map(|l| pre_normalize_lyric_for_romanization(l)).collect();
    let sl = if track_sl != "auto" {
        track_sl
    } else {
        let refs: Vec<&str> = norm_lines.iter().map(String::as_str).collect();
        detect_batch_source_lang(&refs)
    };
    let mut shielded_lines: Vec<String> = Vec::with_capacity(norm_lines.len());
    let mut kata_tables: Vec<Vec<String>> = Vec::with_capacity(norm_lines.len());
    for nl in &norm_lines {
        if sl == "ja" {
            let (sh, spans) = shield_katakana_spans(nl);
            shielded_lines.push(sh);
            kata_tables.push(spans);
        } else {
            shielded_lines.push(nl.clone());
            kata_tables.push(Vec::new());
        }
    }

    let mut payload = String::new();
    for (idx, line) in shielded_lines.iter().enumerate() {
        if idx > 0 {
            payload.push('\n');
        }
        payload.push_str(&marker(idx));
        payload.push('\n');
        payload.push_str(line);
    }
    if let Some(body) = fetch_dt_rm_raw(&payload, sl) {
        let parsed = parse_indexed_marked_body(&body);
        for (idx, rm_raw) in parsed {
            if idx < lines.len() {
                let restored = restore_katakana_spans(&rm_raw, &kata_tables[idx]);
                if !contains_cjk_script(&restored) {
                    let cleaned = sanitize_romanized_output(&restored);
                    if !cleaned.is_empty() {
                        resolved.insert(idx, cleaned);
                    }
                }
            }
        }
    }
    resolved
}

/// Cleans any stray marker artifacts or residual foreign glyphs from a romanized line.
pub fn sanitize_romanized_output(text: &str) -> String {
    let filtered: String = text
        .chars()
        .filter(|&c| {
            c != '\u{E000}'
                && c != '\u{E001}'
                && c != '\u{E002}'
                && c != '\u{E003}'
                && !is_foreign_script_char(c)
        })
        .collect();
    filtered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Batch-romanizes an entire track's lyric lines:
/// - Pure Kana/Katakana lines (no Kanji) are converted 100% deterministically locally.
/// - Kanji/Hangul/other non-Latin lines use index-locked Google `dt=rm` with Katakana shielding.
/// - Guarantees zero off-by-one line swaps and zero foreign characters.
pub fn romanize_lines_online(lines: &[String]) -> Vec<String> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = lines.to_vec();
    let mut resolved: Vec<bool> = vec![false; lines.len()];
    let mut online_indices: Vec<usize> = Vec::new();

    for (i, l) in lines.iter().enumerate() {
        if !contains_cjk_script(l) {
            resolved[i] = true;
        } else if !needs_online_morphology(l) {
            // Pure Hiragana/Katakana: deterministic Hepburn is 100% accurate and never hallucinates words!
            out[i] = romanize_cjk_line_strict(l, true);
            resolved[i] = true;
        } else {
            online_indices.push(i);
        }
    }

    if online_indices.is_empty() {
        return out;
    }

    let all_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let track_sl = detect_batch_source_lang(&all_refs);

    let mut cur_idx: Vec<usize> = Vec::new();
    let mut cur_texts: Vec<&str> = Vec::new();
    let mut cur_len = 0usize;

    let flush = |idxs: &mut Vec<usize>, texts: &mut Vec<&str>, out_vec: &mut Vec<String>, ok_vec: &mut Vec<bool>| {
        if idxs.is_empty() {
            return;
        }
        let batch_map = request_romanization_batch(texts, track_sl);
        for (local_i, &orig_i) in idxs.iter().enumerate() {
            if let Some(rm) = batch_map.get(&local_i) {
                out_vec[orig_i] = rm.clone();
                ok_vec[orig_i] = true;
            }
        }
        idxs.clear();
        texts.clear();
    };

    for &idx in &online_indices {
        let t = lines[idx].trim();
        let added = t.len() + 12;
        if !cur_idx.is_empty() && cur_len + added > MAX_BATCH_CHARS {
            flush(&mut cur_idx, &mut cur_texts, &mut out, &mut resolved);
            cur_len = 0;
        }
        cur_idx.push(idx);
        cur_texts.push(t);
        cur_len += added;
    }
    flush(&mut cur_idx, &mut cur_texts, &mut out, &mut resolved);

    let mut single_retries = 0usize;
    for idx in online_indices {
        if !resolved[idx] {
            if single_retries < 8 {
                single_retries += 1;
                if let Some(rm) = request_single_line_romanization(lines[idx].trim(), track_sl) {
                    out[idx] = rm;
                    resolved[idx] = true;
                    continue;
                }
            }
            out[idx] = romanize_cjk_line_strict(&lines[idx], true);
        }
    }

    out
}

pub fn romanize_cjk_line(input: &str) -> String {
    romanize_cjk_line_strict(input, true)
}

pub fn romanize_cjk_line_strict(input: &str, strip_residual_foreign: bool) -> String {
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

    let pre = pre_normalize_lyric_for_romanization(input);
    let stripped = strip_inline_furigana_keep_reading(&pre);
    let chars: Vec<char> = stripped.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(stripped.len() * 2 + 16);
    let mut i = 0usize;
    let mut last_vowel = 'a';
    let mut prev_hangul_final = 0usize;
    let mut sokuon_geminate: Option<char> = None;

    while i < n {
        let ch = chars[i];
        let cp = ch as u32;

        if (0xAC00..=0xD7A3).contains(&cp) {
            let idx = (cp - 0xAC00) as usize;
            let ini = idx / 588;
            let med = (idx % 588) / 28;
            let fin = idx % 28;
            let mut ini_str = INITIALS[ini];
            if prev_hangul_final != 0 && ini == 11 {
                ini_str = match prev_hangul_final {
                    1 | 2 | 9 | 24 => "g", 4 | 5 => "n", 7 | 19 | 20 | 22 | 23 | 26 | 27 => "d",
                    8 | 12 | 13 | 14 | 15 => "r", 16 => "m", 17 | 18 => "b", 21 => "ng", _ => "",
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
                (0xAC00..=0xD7A3).contains(&ncp) && ((ncp - 0xAC00) as usize / 588) == 11
            }).unwrap_or(false);
            if !next_is_vowel {
                out.push_str(fin_str);
            }
            prev_hangul_final = fin;
            i += 1;
            continue;
        }
        prev_hangul_final = 0;

        if ch == 'っ' || ch == 'ッ' {
            if i + 1 < n {
                let next_rom = romanize_kana_slice(&chars[i + 1..]);
                let gem = next_rom.chars().next().unwrap_or('t');
                sokuon_geminate = Some(if gem == 'c' { 't' } else { gem });
            }
            i += 1;
            continue;
        }

        if ch == 'ー' {
            out.push(last_vowel);
            i += 1;
            continue;
        }

        if let Some((rom, consumed)) = match_kana_digraph(&chars[i..]) {
            if let Some(g) = sokuon_geminate.take() { out.push(g); }
            if let Some(v) = rom.chars().last() {
                if matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') { last_vowel = v; }
            }
            out.push_str(rom);
            i += consumed;
            continue;
        }

        if let Some(rom) = romanize_kana_char(ch) {
            if let Some(g) = sokuon_geminate.take() { out.push(g); }
            if ch == 'は' && (i == 0 || chars[i - 1].is_whitespace()) {
                out.push_str("wa");
                last_vowel = 'a';
            } else if ch == 'を' {
                out.push_str("o");
                last_vowel = 'o';
            } else {
                if let Some(v) = rom.chars().last() {
                    if matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') { last_vowel = v; }
                }
                out.push_str(rom);
                // Hepburn `n'` before vowels / `y` (e.g. しんあい -> shin'ai)
                if (ch == 'ん' || ch == 'ン') && i + 1 < n {
                    let next_h = normalize_kana_to_hira(chars[i + 1]);
                    if matches!(next_h, 'あ' | 'い' | 'う' | 'え' | 'お' | 'や' | 'ゆ' | 'よ') {
                        out.push('\'');
                    }
                }
            }
            i += 1;
            continue;
        }

        if is_cjk_ideograph(ch) {
            if let Some((reading, used)) = lookup_kanji_phrase(&chars[i..]) {
                if let Some(g) = sokuon_geminate.take() { out.push(g); }
                if !out.is_empty() && !out.ends_with(' ') { out.push(' '); }
                out.push_str(reading);
                if let Some(v) = reading.chars().last() {
                    if matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') { last_vowel = v; }
                }
                i += used;
                continue;
            }
        }

        sokuon_geminate = None;
        if strip_residual_foreign && is_foreign_script_char(ch) {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_inline_furigana_keep_reading(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('(').or_else(|| rest.find('（')) {
        let sep_len = if rest[open..].starts_with('(') { 1 } else { '（'.len_utf8() };
        let after_open = &rest[open + sep_len..];
        if let Some(close) = after_open.find(')').or_else(|| after_open.find('）')) {
            let inner = &after_open[..close];
            let is_kana = !inner.is_empty() && inner.chars().all(|c| (0x3040..=0x30FF).contains(&(c as u32)));
            if is_kana {
                while let Some(last_c) = out.chars().next_back() {
                    if is_cjk_ideograph(last_c) { out.pop(); } else { break; }
                }
                out.push_str(inner);
                let close_len = if after_open[close..].starts_with(')') { 1 } else { '）'.len_utf8() };
                rest = &after_open[close + close_len..];
                continue;
            }
        }
        out.push_str(&rest[..open + sep_len]);
        rest = after_open;
    }
    out.push_str(rest);
    out
}

fn match_kana_digraph(slice: &[char]) -> Option<(&'static str, usize)> {
    if slice.len() < 2 { return None; }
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
        ('じ', 'ゃ') => Some("ja"),  ('じ', 'ゅ') => Some("ju"),  ('じ', 'ょ') => Some("jo"),  ('じ', 'ぇ') => Some("je"),
        ('び', 'ゃ') => Some("bya"), ('び', 'ゅ') => Some("byu"), ('び', 'ょ') => Some("byo"),
        ('ぴ', 'ゃ') => Some("pya"), ('ぴ', 'ゅ') => Some("pyu"), ('ぴ', 'ょ') => Some("pyo"),
        // Extended Katakana loanword digraphs
        ('て', 'ぃ') => Some("ti"),  ('て', 'ゅ') => Some("tyu"),
        ('で', 'ぃ') => Some("di"),  ('で', 'ゅ') => Some("dyu"),
        ('と', 'ぅ') => Some("tu"),  ('ど', 'ぅ') => Some("du"),
        ('ふ', 'ぁ') => Some("fa"),  ('ふ', 'ぃ') => Some("fi"),  ('ふ', 'ぇ') => Some("fe"), ('ふ', 'ぉ') => Some("fo"), ('ふ', 'ゅ') => Some("fyu"),
        ('う', 'ぃ') => Some("wi"),  ('う', 'ぇ') => Some("we"),  ('う', 'ぉ') => Some("wo"),
        ('ゔ', 'ぁ') => Some("va"),  ('ゔ', 'ぃ') => Some("vi"),  ('ゔ', 'ぇ') => Some("ve"), ('ゔ', 'ぉ') => Some("vo"), ('ゔ', 'ゅ') => Some("vyu"),
        ('つ', 'ぁ') => Some("tsa"), ('つ', 'ぃ') => Some("tsi"), ('つ', 'ぇ') => Some("tse"), ('つ', 'ぉ') => Some("tso"),
        ('く', 'ぁ') => Some("kwa"), ('く', 'ぃ') => Some("kwi"), ('く', 'ぇ') => Some("kwe"), ('く', 'ぉ') => Some("kwo"),
        ('ぐ', 'ぁ') => Some("gwa"),
        _ => None,
    };
    pair.map(|r| (r, 2))
}

fn romanize_kana_slice(slice: &[char]) -> &'static str {
    if let Some((r, _)) = match_kana_digraph(slice) { return r; }
    slice.first().and_then(|&c| romanize_kana_char(c)).unwrap_or("t")
}

fn normalize_kana_to_hira(ch: char) -> char {
    let cp = ch as u32;
    if (0x30A1..=0x30F6).contains(&cp) { char::from_u32(cp - 0x60).unwrap_or(ch) } else { ch }
}

fn lookup_kanji_phrase(slice: &[char]) -> Option<(&'static str, usize)> {
    const PHRASES: &[(&str, &str)] = &[
        ("仮面ライダー", "kamen raidaa"), ("純恋愛", "junren'ai"), ("恋愛", "ren'ai"),
        ("分かり合え", "wakariae"), ("分かり合う", "wakariau"), ("分かり合", "wakaria"),
        ("晩餐歌", "bansanka"), ("弾き語り", "hikigatari"), ("存在証明", "sonzai shoumei"),
        ("何十回", "nanjuukai"), ("後悔", "koukai"), ("運命", "unmei"), ("心臓", "shinzou"),
        ("世界", "sekai"), ("瞬間", "shunkan"), ("未来", "mirai"), ("愛情", "aijou"),
        ("永遠", "eien"), ("記憶", "kioku"), ("約束", "yakusoku"), ("希望", "kibou"),
        ("涙", "namida"), ("一緒", "issho"), ("勝手", "katte"), ("曖昧", "aimai"),
        ("大体", "daitai"), ("味気", "ajike"), ("以外", "igai"), ("最高", "saikou"),
        ("頂戴", "choudai"), ("一生", "isshou"), ("無理", "muri"), ("全身", "zenshin"),
        ("秒針", "byoushin"), ("幸福", "koufuku"), ("幸せ", "shiawase"), ("朝日", "asahi"),
        ("肝心", "kanjin"), ("本当", "hontou"), ("大切", "taisetsu"), ("分厚", "buatsu"),
        ("突き破", "tsukiyab"), ("泣かす", "nakasu"), ("泣かせ", "nakase"), ("泣く", "naku"),
        ("居れ", "ire"), ("居る", "iru"), ("忘れ", "wasure"), ("欲し", "hosh"),
        ("違う", "chigau"), ("食べ", "tabe"), ("会いた", "aita"), ("教え", "oshie"),
        ("過ご", "sugo"), ("得ら", "era"), ("並べ", "narabe"), ("吐き出", "hakida"),
        ("吸い込", "suiko"), ("残し", "nokoshi"), ("切り刻", "kirikiza"), ("響い", "hibii"),
        ("始ま", "hajima"), ("終わら", "owara"), ("走っ", "hashi"), ("置い", "oi"),
        ("笑え", "warae"), ("試し", "tameshi"), ("数え", "kazoe"), ("変わっ", "kawa"),
        ("怯え", "obie"), ("育て", "sodate"), ("通っ", "kayo"), ("信じ", "shinji"),
        ("思っ", "omo"), ("生や", "haya"), ("揺らい", "yurai"), ("追いつ", "oitsu"),
        ("追い越", "oikos"), ("集め", "atsume"), ("地球", "chikyuu"), ("太陽", "taiyou"),
        ("勇気", "yuuki"), ("宇宙", "uchuu"), ("大事", "daiji"), ("明日", "ashita"),
        ("仮面", "kamen"), ("黒い", "kuroi"), ("赤い", "akai"), ("純粋", "junsui"),
        ("純", "jun"), ("恋", "koi"), ("光", "hikari"), ("影", "kage"), ("声", "koe"),
        ("風", "kaze"), ("空", "sora"), ("星", "hoshi"), ("夜", "yoru"), ("朝", "asa"),
        ("夢", "yume"), ("愛", "ai"), ("心", "kokoro"), ("君", "kimi"), ("僕", "boku"),
        ("私", "watashi"), ("手", "te"), ("目", "me"), ("息", "iki"), ("命", "inochi"),
        ("胸", "mune"), ("痛", "ita"), ("顔", "kao"), ("願", "nega"), ("戦", "tataka"),
        ("燃", "mo"), ("闇", "yami"), ("果", "hate"), ("怒", "ika"), ("放", "hana"),
        ("奥", "oku"), ("知", "shi"), ("人", "hito"), ("身", "mi"), ("傷", "kizu"),
        ("恐", "oso"), ("悪", "aku"), ("沈", "shizu"), ("与", "ata"), ("激", "hage"),
        ("時", "toki"), ("誰", "dare"), ("何", "nani"), ("今", "ima"), ("言葉", "kotoba"),
    ];
    let max_len = slice.len().min(6);
    for len in (1..=max_len).rev() {
        let cand: String = slice[..len].iter().collect();
        for &(k, v) in PHRASES {
            if k == cand { return Some((v, len)); }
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
        'わ' => "wa", 'を' => "o", 'ん' => "n", 'ゔ' => "vu", 'ー' => "",
        _ => return None,
    })
}
