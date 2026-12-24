//! Android-parity Two-Tier Romanization Engine (Romaji, Romaja, Pinyin & All Non-Latin Scripts).
//!
//! - **Tier 1 (Online Morphological — identical to ReChord Android `LyricsTranslation.kt`):**
//!   POSTs batched lyric lines delimited by private-use markers `\u{E000}0001\u{E001}` to
//!   `https://translate.googleapis.com/translate_a/single` (`client=dict-chrome-ex`, `sl=auto`,
//!   `tl=en`, `dt=rm`), extracting exact morphological phonetic romanization (`root[0][i][3]`)
//!   with natural word spacing and zero raw Kanji/Hanzi/Hangul characters. Results are persisted
//!   in `lyrics_cache.json` (`romanized_lines`) so offline playback reuses them instantaneously.
//! - **Tier 2 (Offline Deterministic Fallback):**
//!   Inline furigana extraction, Kana digraphs (yōon / katakana loans), sokuon gemination,
//!   chōonpu vowel lengthening, Korean Hangul liaison, common Kanji compounds, and strict
//!   zero-foreign-character enforcement.

use std::time::Duration;

const TRANSLATE_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
const MAX_BATCH_CHARS: usize = 3_200;

/// True when `ch` belongs to a non-Latin script (CJK, Kana, Hangul, Cyrillic, Thai, Arabic, Devanagari, etc.).
#[inline]
pub fn is_foreign_script_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x0400..=0x052F).contains(&cp) // Cyrillic
        || (0x0590..=0x06FF).contains(&cp) // Hebrew / Arabic
        || (0x0900..=0x0E7F).contains(&cp) // Indic / Thai
        || (0x3040..=0x30FF).contains(&cp) // Hiragana / Katakana
        || (0x3400..=0x9FFF).contains(&cp) // CJK Unified Ideographs
        || (0xAC00..=0xD7A3).contains(&cp) // Hangul Syllables
        || (0xF900..=0xFAFF).contains(&cp) // CJK Compatibility Ideographs
}

#[inline]
pub fn is_cjk_ideograph(ch: char) -> bool {
    let cp = ch as u32;
    (0x4E00..=0x9FFF).contains(&cp) || (0x3400..=0x4DBF).contains(&cp)
}

pub fn contains_cjk_script(text: &str) -> bool {
    text.chars().any(is_foreign_script_char)
}

fn marker(index: usize) -> String {
    format!("\u{E000}{index:04}\u{E001}")
}

fn split_marked(body: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\u{E000}' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '\u{E001}' {
                parts.push(cur.trim().to_string());
                cur.clear();
                i = j + 1;
                continue;
            }
        }
        cur.push(chars[i]);
        i += 1;
    }
    parts.push(cur.trim().to_string());
    parts
}

fn request_romanization_batch(lines: &[&str]) -> Option<Vec<String>> {
    if lines.is_empty() {
        return Some(Vec::new());
    }
    let mut payload = String::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            payload.push('\n');
            payload.push_str(&marker(idx));
            payload.push('\n');
        }
        payload.push_str(line);
    }
    let resp = ureq::post(TRANSLATE_ENDPOINT)
        .timeout(Duration::from_secs(6))
        .set("User-Agent", "ReChord/1.17")
        .set("Accept", "application/json")
        .send_form(&[
            ("client", "dict-chrome-ex"),
            ("sl", "auto"),
            ("tl", "en"),
            ("dt", "rm"),
            ("q", &payload),
        ])
        .ok()?;
    let root: serde_json::Value = resp.into_json().ok()?;
    let segs = root.get(0)?.as_array()?;
    let mut romanized_body = String::new();
    for seg in segs {
        if let Some(arr) = seg.as_array() {
            if let Some(rm) = arr.get(3).and_then(|v| v.as_str()) {
                romanized_body.push_str(rm);
            } else if let Some(orig) = arr.get(1).and_then(|v| v.as_str()) {
                // Keep marker tokens / pure ASCII segments intact
                if !contains_cjk_script(orig) {
                    romanized_body.push_str(orig);
                }
            }
        }
    }
    if romanized_body.trim().is_empty() {
        return None;
    }
    let parts = split_marked(&romanized_body);
    if parts.len() != lines.len() {
        return None;
    }
    Some(
        parts
            .into_iter()
            .zip(lines.iter())
            .map(|(rm, orig)| {
                let cleaned = sanitize_romanized_output(&rm);
                if cleaned.is_empty() {
                    romanize_cjk_line_strict(orig, true)
                } else {
                    cleaned
                }
            })
            .collect(),
    )
}

/// Cleans any stray marker artifacts or residual foreign glyphs from a romanized line.
pub fn sanitize_romanized_output(text: &str) -> String {
    let filtered: String = text
        .chars()
        .filter(|&c| c != '\u{E000}' && c != '\u{E001}' && !is_foreign_script_char(c))
        .collect();
    filtered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Batch-romanizes an entire track's lyric lines using Android's Google `dt=rm` endpoint,
/// falling back line-by-line to the deterministic offline transliterator if offline.
/// Guarantees every returned line contains zero foreign script characters.
pub fn romanize_lines_online(lines: &[String]) -> Vec<String> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = lines.iter().map(|l| romanize_cjk_line_strict(l, true)).collect();

    // Collect indices that actually contain non-Latin text
    let non_latin_indices: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| contains_cjk_script(l))
        .map(|(i, _)| i)
        .collect();
    if non_latin_indices.is_empty() {
        return lines.to_vec();
    }

    let mut cur_idx: Vec<usize> = Vec::new();
    let mut cur_texts: Vec<&str> = Vec::new();
    let mut cur_len = 0usize;

    let flush = |idxs: &mut Vec<usize>, texts: &mut Vec<&str>, out_vec: &mut Vec<String>| {
        if idxs.is_empty() {
            return;
        }
        if let Some(batch_res) = request_romanization_batch(texts) {
            for (&orig_i, rm) in idxs.iter().zip(batch_res.into_iter()) {
                if !rm.is_empty() && !contains_cjk_script(&rm) {
                    out_vec[orig_i] = rm;
                }
            }
        }
        idxs.clear();
        texts.clear();
    };

    for idx in non_latin_indices {
        let t = lines[idx].trim();
        let added = t.len() + 10;
        if !cur_idx.is_empty() && cur_len + added > MAX_BATCH_CHARS {
            flush(&mut cur_idx, &mut cur_texts, &mut out);
            cur_len = 0;
        }
        cur_idx.push(idx);
        cur_texts.push(t);
        cur_len += added;
    }
    flush(&mut cur_idx, &mut cur_texts, &mut out);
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

    let stripped = strip_inline_furigana_keep_reading(input);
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
    if let Some((r, _)) = match_kana_digraph(slice) { return r; }
    slice.first().and_then(|&c| romanize_kana_char(c)).unwrap_or("t")
}

fn normalize_kana_to_hira(ch: char) -> char {
    let cp = ch as u32;
    if (0x30A1..=0x30F6).contains(&cp) { char::from_u32(cp - 0x60).unwrap_or(ch) } else { ch }
}

fn lookup_kanji_phrase(slice: &[char]) -> Option<(&'static str, usize)> {
    const PHRASES: &[(&str, &str)] = &[
        ("仮面ライダー", "kamen raidaa"), ("分かり合え", "wakariae"), ("分かり合う", "wakariau"),
        ("分かり合", "wakaria"), ("晩餐歌", "bansanka"), ("弾き語り", "hikigatari"),
        ("存在証明", "sonzai shoumei"), ("何十回", "nanjuukai"), ("後悔", "koukai"),
        ("運命", "unmei"), ("心臓", "shinzou"), ("世界", "sekai"), ("瞬間", "shunkan"),
        ("未来", "mirai"), ("愛情", "aijou"), ("永遠", "eien"), ("記憶", "kioku"),
        ("約束", "yakusoku"), ("希望", "kibou"), ("涙", "namida"), ("一緒", "issho"),
        ("勝手", "katte"), ("曖昧", "aimai"), ("大体", "daitai"), ("味気", "ajike"),
        ("以外", "igai"), ("最高", "saikou"), ("頂戴", "choudai"), ("一生", "isshou"),
        ("無理", "muri"), ("全身", "zenshin"), ("秒針", "byoushin"), ("幸福", "koufuku"),
        ("幸せ", "shiawase"), ("朝日", "asahi"), ("肝心", "kanjin"), ("本当", "hontou"),
        ("大切", "taisetsu"), ("分厚", "buatsu"), ("突き破", "tsukiyab"), ("泣かす", "nakasu"),
        ("泣かせ", "nakase"), ("泣く", "naku"), ("居れ", "ire"), ("居る", "iru"),
        ("忘れ", "wasure"), ("欲し", "hosh"), ("違う", "chigau"), ("食べ", "tabe"),
        ("会いた", "aita"), ("教え", "oshie"), ("過ご", "sugo"), ("得ら", "era"),
        ("並べ", "narabe"), ("吐き出", "hakida"), ("吸い込", "suiko"), ("残し", "nokoshi"),
        ("切り刻", "kirikiza"), ("響い", "hibii"), ("始ま", "hajima"), ("終わら", "owara"),
        ("走っ", "hashi"), ("置い", "oi"), ("笑え", "warae"), ("試し", "tameshi"),
        ("数え", "kazoe"), ("変わっ", "kawa"), ("怯え", "obie"), ("育て", "sodate"),
        ("通っ", "kayo"), ("信じ", "shinji"), ("思っ", "omo"), ("生や", "haya"),
        ("揺らい", "yurai"), ("追いつ", "oitsu"), ("追い越", "oikos"), ("集め", "atsume"),
        ("地球", "chikyuu"), ("太陽", "taiyou"), ("勇気", "yuuki"), ("宇宙", "uchuu"),
        ("大事", "daiji"), ("明日", "ashita"), ("仮面", "kamen"), ("黒い", "kuroi"),
        ("赤い", "akai"), ("光", "hikari"), ("影", "kage"), ("声", "koe"), ("風", "kaze"),
        ("空", "sora"), ("星", "hoshi"), ("夜", "yoru"), ("朝", "asa"), ("夢", "yume"),
        ("愛", "ai"), ("心", "kokoro"), ("君", "kimi"), ("僕", "boku"), ("私", "watashi"),
        ("手", "te"), ("目", "me"), ("息", "iki"), ("命", "inochi"), ("胸", "mune"),
        ("痛", "ita"), ("顔", "kao"), ("願", "nega"), ("戦", "tataka"), ("燃", "mo"),
        ("闇", "yami"), ("果", "hate"), ("怒", "ika"), ("放", "hana"), ("奥", "oku"),
        ("知", "shi"), ("人", "hito"), ("身", "mi"), ("傷", "kizu"), ("恐", "oso"),
        ("悪", "aku"), ("沈", "shizu"), ("与", "ata"), ("激", "hage"), ("時", "toki"),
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
        'わ' => "wa", 'を' => "o", 'ん' => "n", 'ー' => "",
        _ => return None,
    })
}
