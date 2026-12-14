use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use serde_json::Value;
use crate::addons::url_encode_simple;

pub const DEFAULT_TIDAL_MANIFEST_URL: &str = "";
pub const DEFAULT_TIDAL_MANIFEST_JSON: &str = "";

#[derive(Debug, Clone)]
pub struct TidalSearchItem {
    pub opaque_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub artwork_url: Option<String>,
    pub format: String,
    pub audio_quality: String,
}

pub fn tidal_base_url(manifest_url: &str, manifest_json: &str) -> String {
    let from_url = manifest_url.trim().trim_end_matches('/');
    if !from_url.is_empty() {
        return from_url.strip_suffix("/manifest.json").unwrap_or(from_url).trim_end_matches('/').to_string();
    }
    if let Ok(v) = serde_json::from_str::<Value>(manifest_json) {
        if let Some(u) = v.get("url").and_then(|x| x.as_str()) {
            let u = u.trim().trim_end_matches('/');
            return u.strip_suffix("/manifest.json").unwrap_or(u).trim_end_matches('/').to_string();
        }
    }
    String::new()
}

fn shared_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(30)).build())
}

fn http_get_json_status(url: &str) -> Result<(u16, Value), String> {
    match shared_agent().get(url).set("User-Agent", "ReChord-PC/1.0.8").call() {
        Ok(resp) => {
            let st = resp.status();
            let val = resp.into_json::<Value>().map_err(|e| format!("Add-on returned invalid JSON: {e}"))?;
            Ok((st, val))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let raw = resp.into_string().unwrap_or_default();
            let val = serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| serde_json::json!({ "error": format!("HTTP {code}"), "message": raw }));
            Ok((code, val))
        }
        Err(e) => Err(format!("Add-on request failed ({url}): {e}")),
    }
}

fn http_get_json(url: &str) -> Result<Value, String> { let (_st, val) = http_get_json_status(url)?; Ok(val) }

fn parse_tidal_tracks(json: &Value) -> Result<Vec<TidalSearchItem>, String> {
    if let Some(err) = json.get("error").and_then(|v| v.as_str()) {
        if json.get("tracks").and_then(|t| t.as_array()).map(|a| a.is_empty()).unwrap_or(true) {
            return Err(format!("Add-on error: {err}"));
        }
    }
    let mut out = Vec::new();
    if let Some(tracks) = json.get("tracks").and_then(|t| t.as_array()) {
        for t in tracks {
            let gs = |k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let opaque = gs("id");
            if opaque.is_empty() { continue; }
            let art = gs("artworkURL");
            out.push(TidalSearchItem { opaque_id: opaque, title: gs("title"), artist: gs("artist"), album: gs("album"), duration_secs: t.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0), artwork_url: if art.is_empty() { None } else { Some(art) }, format: gs("format"), audio_quality: gs("audioQuality") });
        }
    }
    Ok(out)
}

pub fn normalize_search_tokens(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(|t| t.to_string()).collect()
}

pub fn core_title_part(title: &str) -> &str {
    let mut cut = title.len();
    for sep in [" (", " [", " -"] {
        if let Some(i) = title.find(sep) { if i > 0 && i < cut { cut = i; } }
    }
    title[..cut].trim()
}

pub fn extract_edition_tags(title: &str, album: &str) -> HashSet<&'static str> {
    let mut tags = HashSet::new();
    let combined = format!("{} {}", title.to_lowercase(), album.to_lowercase());
    let toks: HashSet<String> = normalize_search_tokens(&combined).into_iter().collect();
    if toks.contains("japanese") || toks.contains("jpn") || toks.contains("jp") || title.contains("日本語") || album.contains("日本語") { tags.insert("japanese"); }
    if toks.contains("korean") || toks.contains("kor") || toks.contains("kr") || title.contains("한국어") || album.contains("한국어") { tags.insert("korean"); }
    if toks.contains("english") || toks.contains("eng") { tags.insert("english"); }
    if toks.contains("chinese") || toks.contains("mandarin") || toks.contains("cantonese") { tags.insert("chinese"); }
    if toks.contains("spanish") || toks.contains("esp") { tags.insert("spanish"); }
    if ["live", "concert", "tour", "dome", "arena", "stadium", "festival"].iter().any(|k| toks.contains(*k)) { tags.insert("live"); }
    if ["remix", "rmx"].iter().any(|k| toks.contains(*k)) || combined.contains("club mix") || combined.contains("radio edit") { tags.insert("remix"); }
    if ["instrumental", "inst", "karaoke"].iter().any(|k| toks.contains(*k)) || combined.contains("off vocal") { tags.insert("instrumental"); }
    if ["acoustic", "unplugged", "orchestral"].iter().any(|k| toks.contains(*k)) || combined.contains("piano ver") { tags.insert("acoustic"); }
    if ["nightcore", "8d", "slowed"].iter().any(|k| toks.contains(*k)) || combined.contains("sped up") { tags.insert("sped_up"); }
    if ["cover", "tribute"].iter().any(|k| toks.contains(*k)) { tags.insert("cover"); }
    if ["demo", "rehearsal"].iter().any(|k| toks.contains(*k)) { tags.insert("demo"); }
    if title.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c)) { tags.insert("japanese"); }
    tags
}

pub fn is_edition_compatible(target_title: &str, target_album: &str, cand_title: &str, cand_album: &str) -> bool {
    extract_edition_tags(target_title, target_album) == extract_edition_tags(cand_title, cand_album)
}

fn quality_bonus(x: &TidalSearchItem) -> i32 {
    if is_hires_quality(&x.audio_quality) { 16 } else if x.format.eq_ignore_ascii_case("flac") || x.audio_quality.eq_ignore_ascii_case("LOSSLESS") { 10 } else { -25 }
}

fn duration_bonus(expected: f64, actual: f64) -> i32 {
    if expected <= 1.0 || actual <= 1.0 { return 0; }
    match (actual - expected).abs() { d if d <= 2.5 => 30, d if d <= 6.0 => 12, d if d <= 12.0 => 0, d if d <= 25.0 => -20, _ => -55 }
}

pub fn item_rank_full(query: &str, seed_title: &str, seed_album: &str, expected_duration_secs: f64, x: &TidalSearchItem) -> i32 {
    let mut score = search_match_score(query, &x.title, &x.artist) + quality_bonus(x) + duration_bonus(expected_duration_secs, x.duration_secs);
    let t_tags = extract_edition_tags(seed_title, seed_album);
    let c_tags = extract_edition_tags(&x.title, &x.album);
    let extra = c_tags.difference(&t_tags).count() as i32;
    let missing = t_tags.difference(&c_tags).count() as i32;
    if extra > 0 || missing > 0 { score -= 180 * extra + 120 * missing; } else if !t_tags.is_empty() { score += 75; }
    if !seed_album.trim().is_empty() && !x.album.trim().is_empty() {
        let sa = normalize_search_tokens(seed_album);
        let ca = normalize_search_tokens(&x.album);
        if !sa.is_empty() && sa == ca { score += 55; }
    }
    score
}

pub fn search_match_score(query: &str, title: &str, artist: &str) -> i32 {
    let q_tokens = normalize_search_tokens(query);
    let q: HashSet<String> = q_tokens.iter().cloned().collect();
    if q.is_empty() { return 0; }
    let (t, a) = (normalize_search_tokens(title), normalize_search_tokens(artist));
    let (tset, aset): (HashSet<&String>, HashSet<&String>) = (t.iter().collect(), a.iter().collect());
    let mut score: i32 = 0;
    for tok in &q { if tset.contains(tok) { score += 10; } if aset.contains(tok) { score += 6; } }
    for tok in &tset { if !q.contains(*tok) { score -= 4; } }
    for tok in &aset { if !q.contains(*tok) { score -= 6; } }
    let mut covered: HashSet<String> = HashSet::new();
    for tok in tset.iter().chain(aset.iter()) { if q.contains(*tok) { covered.insert((*tok).clone()); } }
    if covered == q && tset.union(&aset).filter(|tok| !q.contains(**tok)).count() == 0 { score += 90; }
    if t == q_tokens { score += 40; }
    score
}

pub fn strict_filter_results(query: &str, items: Vec<TidalSearchItem>) -> Vec<TidalSearchItem> {
    strict_filter_results_with_context(query, query, "", items)
}

pub fn strict_filter_results_with_context(query: &str, target_title: &str, target_album: &str, items: Vec<TidalSearchItem>) -> Vec<TidalSearchItem> {
    filter_search_results(query, target_title, target_album, items, false)
}

/// Interactive Search tab only: keeps exact editions first, then appends
/// same-song edition variants (Japanese version, live, remix...) that the
/// edition-parity gate would hide, so the user can still see and pick them.
/// Automatic resolution never uses this.
pub fn interactive_filter_results(query: &str, items: Vec<TidalSearchItem>) -> Vec<TidalSearchItem> {
    filter_search_results(query, query, "", items, true)
}

fn filter_search_results(query: &str, target_title: &str, target_album: &str, items: Vec<TidalSearchItem>, keep_variants: bool) -> Vec<TidalSearchItem> {
    if items.is_empty() { return items; }
    let edition_ok: Vec<TidalSearchItem> = items.iter().filter(|it| is_edition_compatible(target_title, target_album, &it.title, &it.album)).cloned().collect();
    let pool = if edition_ok.is_empty() { items.clone() } else { edition_ok };
    let scores: Vec<i32> = pool.iter().map(|t| search_match_score(query, &t.title, &t.artist)).collect();
    let best = scores.iter().copied().max().unwrap_or(0);
    let q_tokens: HashSet<String> = normalize_search_tokens(query).into_iter().collect();
    let mut kept: Vec<TidalSearchItem> = if best < 40 {
        pool
    } else {
        let cutoff = best - 25;
        pool.into_iter().zip(scores).filter(|(item, sc)| {
            if *sc >= cutoff { return true; }
            let core = core_title_part(&item.title);
            let mut covered: HashSet<String> = normalize_search_tokens(core).into_iter().collect();
            covered.extend(normalize_search_tokens(&item.artist));
            q_tokens.iter().all(|t| covered.contains(t))
        }).map(|(item, _)| item).collect()
    };
    if !keep_variants || q_tokens.is_empty() { return kept; }
    // v1.05 rebuild: same-song variants that failed edition parity stay visible
    // below the exact rows instead of disappearing entirely.
    let mut variants: Vec<TidalSearchItem> = items.into_iter().filter(|item| {
        if is_edition_compatible(target_title, target_album, &item.title, &item.album) { return false; }
        if kept.iter().any(|k| k.opaque_id == item.opaque_id) { return false; }
        let mut covered: HashSet<String> = normalize_search_tokens(core_title_part(&item.title)).into_iter().collect();
        covered.extend(normalize_search_tokens(&item.artist));
        q_tokens.iter().all(|t| covered.contains(t))
    }).collect();
    variants.sort_by(|x, y| search_match_score(query, &y.title, &y.artist).cmp(&search_match_score(query, &x.title, &x.artist)));
    variants.truncate(10);
    kept.append(&mut variants);
    kept
}

pub fn is_hires_quality(label: &str) -> bool {
    let up = label.to_ascii_uppercase();
    up.contains("HI_RES") || up.contains("HI-RES") || up.contains("HIRES")
}

pub fn rank_tidal_results(query: &str, items: &mut Vec<TidalSearchItem>) {
    items.sort_by(|x, y| search_match_score(query, &y.title, &y.artist).cmp(&search_match_score(query, &x.title, &x.artist)));
}

pub fn tidal_search(base: &str, query: &str) -> Result<Vec<TidalSearchItem>, String> {
    tidal_search_impl(base, query, false)
}

/// Search-tab flavour: exact editions first, then same-song edition variants.
pub fn tidal_search_interactive(base: &str, query: &str) -> Result<Vec<TidalSearchItem>, String> {
    tidal_search_impl(base, query, true)
}

fn tidal_search_impl(base: &str, query: &str, keep_variants: bool) -> Result<Vec<TidalSearchItem>, String> {
    if base.trim().is_empty() { return Err("There are no add-ons loaded. Please load an add-on file".into()); }
    let q = query.trim();
    if q.is_empty() { return Ok(Vec::new()); }
    let (ht, ha) = match q.split_once(' ') { Some((f, r)) if !r.trim().is_empty() => (r.trim(), f.trim()), _ => (q, "") };
    let mut url = format!("{}/search?q={}&quality=HI_RES_LOSSLESS&title={}", base.trim_end_matches('/'), url_encode_simple(q), url_encode_simple(ht));
    if !ha.is_empty() { url.push_str(&format!("&artist={}", url_encode_simple(ha))); }
    let mut out = parse_tidal_tracks(&http_get_json(&url)?)?;
    rank_tidal_results(q, &mut out);
    Ok(if keep_variants { interactive_filter_results(q, out) } else { strict_filter_results_with_context(q, q, "", out) })
}

pub fn tidal_search_with_hints(base: &str, title: &str, artist: &str) -> Result<Vec<TidalSearchItem>, String> {
    tidal_search_exact(base, title, artist, "", 0.0)
}

pub fn tidal_search_exact(base: &str, title: &str, artist: &str, album: &str, expected_duration_secs: f64) -> Result<Vec<TidalSearchItem>, String> {
    if base.trim().is_empty() { return Err("There are no add-ons loaded. Please load an add-on file".into()); }
    let ct = title.split(" (Official").next().unwrap_or(title).split(" [Official").next().unwrap_or(title).trim();
    let ca = artist.split(',').next().unwrap_or(artist).split(" & ").next().unwrap_or(artist).trim();
    if ct.is_empty() && ca.is_empty() { return Ok(Vec::new()); }
    let combined = format!("{ct} {ca}").trim().to_string();
    let mut url = format!("{}/search?q={}&quality=HI_RES_LOSSLESS", base.trim_end_matches('/'), url_encode_simple(&combined));
    if !ct.is_empty() { url.push_str(&format!("&title={}", url_encode_simple(ct))); }
    if !ca.is_empty() { url.push_str(&format!("&artist={}", url_encode_simple(ca))); }
    if !album.trim().is_empty() { url.push_str(&format!("&album={}", url_encode_simple(album.trim()))); }
    if expected_duration_secs > 1.0 { url.push_str(&format!("&duration={:.0}", expected_duration_secs)); }
    let raw = parse_tidal_tracks(&http_get_json(&url)?)?;
    let mut out = strict_filter_results_with_context(&combined, title, album, raw);
    out.sort_by(|x, y| item_rank_full(&combined, title, album, expected_duration_secs, y).cmp(&item_rank_full(&combined, title, album, expected_duration_secs, x)));
    Ok(out)
}

pub fn tidal_fetch_featured_tracks(base: &str) -> Vec<TidalSearchItem> {
    const QUERIES: [&str; 4] = ["Kendrick Lamar", "Daft Punk", "Bruno Mars", "TWICE"];
    let batches: Vec<Vec<TidalSearchItem>> = std::thread::scope(|s| {
        let handles: Vec<_> = QUERIES.iter().map(|&q| s.spawn(move || tidal_search(base, q).unwrap_or_default())).collect();
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    let mut out = Vec::new();
    for items in batches {
        for it in items.into_iter().filter(|x| x.artwork_url.is_some()).take(3) {
            if !out.iter().any(|e: &TidalSearchItem| e.opaque_id == it.opaque_id) { out.push(it); }
            if out.len() >= 10 { return out; }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub enum TidalResolved {
    File { url: String, format: String, codec: String, sample_rate: u32, bit_depth: Option<u8>, bitrate_kbps: u32 },
    Dash { mpd_url: String, codec: String, sample_rate: u32, bit_depth: Option<u8>, bitrate_kbps: u32 },
}

impl TidalResolved {
    pub fn codec(&self) -> &str { match self { TidalResolved::File { codec, .. } | TidalResolved::Dash { codec, .. } => codec } }
    pub fn sample_rate(&self) -> u32 { match self { TidalResolved::File { sample_rate, .. } | TidalResolved::Dash { sample_rate, .. } => *sample_rate } }
    pub fn bit_depth(&self) -> Option<u8> { match self { TidalResolved::File { bit_depth, .. } | TidalResolved::Dash { bit_depth, .. } => *bit_depth } }
    pub fn bitrate_kbps(&self) -> u32 { match self { TidalResolved::File { bitrate_kbps, .. } | TidalResolved::Dash { bitrate_kbps, .. } => *bitrate_kbps } }
    pub fn is_lossless(&self) -> bool { is_lossless_codec(self.codec()) && self.bit_depth().unwrap_or(16) >= 16 }
    pub fn quality_score(&self) -> u64 {
        let base: u64 = if self.is_lossless() { if self.bit_depth().unwrap_or(16) >= 24 || self.sample_rate() > 48_000 { 300_000_000 } else { 200_000_000 } } else { 10_000_000 };
        base + (self.sample_rate() as u64 * self.bit_depth().unwrap_or(16) as u64)
    }
}

#[derive(Debug, Clone)]
pub struct TidalDownloaded { pub path: PathBuf, pub codec: String, pub sample_rate: u32, pub bit_depth: Option<u8>, pub bitrate_kbps: u32 }

pub fn is_lossless_codec(codec: &str) -> bool { let c = codec.trim().to_ascii_lowercase(); c.contains("flac") || c.contains("alac") || c.contains("mqa") }
pub fn is_lossy_codec(codec: &str) -> bool { let c = codec.trim().to_ascii_lowercase(); !is_lossless_codec(&c) && (c == "aac" || c.starts_with("mp4a") || c.contains("opus") || c == "mp3") }
pub fn tidal_format_label(codec: &str) -> Option<String> {
    let c = codec.trim().to_ascii_lowercase();
    if c.is_empty() { None } else if c.contains("flac") || c.contains("mqa") { Some("FLAC".into()) } else if c.contains("alac") { Some("ALAC".into()) } else if c == "aac" || c.starts_with("mp4a") { Some("AAC".into()) } else { Some(c.chars().take(12).collect::<String>().to_uppercase()) }
}

pub fn tidal_resolve_stream(base: &str, opaque_id: &str) -> Result<TidalResolved, String> { tidal_resolve_stream_with_policy(base, opaque_id, true) }

pub fn tidal_resolve_stream_with_policy(base: &str, opaque_id: &str, require_lossless_16bit: bool) -> Result<TidalResolved, String> {
    resolve_stream_impl(base, opaque_id, require_lossless_16bit, false)
}

/// Interactive playback: accepts the lossy rendition (explicitly, and honestly
/// labelled) when the add-on has no >= 16-bit lossless version. The server
/// requires `allow_lossy=1` for this, so it is never a silent substitution.
pub fn tidal_resolve_stream_interactive(base: &str, opaque_id: &str) -> Result<TidalResolved, String> {
    resolve_stream_impl(base, opaque_id, false, true)
}

fn resolve_stream_impl(base: &str, opaque_id: &str, require_lossless_16bit: bool, allow_lossy: bool) -> Result<TidalResolved, String> {
    let base = base.trim_end_matches('/');
    let (mut best, mut last_err): (Option<TidalResolved>, String) = (None, String::new());
    for quality in ["HI_RES_LOSSLESS", "CD_16BIT"] {
        let mut url = format!("{}/stream/{}?quality={}", base, url_encode_simple(opaque_id), quality);
        if allow_lossy { url.push_str("&allow_lossy=1"); }
        let (status, v) = match http_get_json_status(&url) { Ok(pair) => pair, Err(e) => { last_err = e; continue; } };
        if let Some(e) = v.get("error").and_then(|x| x.as_str()) {
            let msg = v.get("message").and_then(|x| x.as_str()).unwrap_or(e);
            last_err = format!("Add-on stream error ({quality}, HTTP {status}): {msg}");
            continue;
        }
        let manifest_kind = v.get("manifest").and_then(|x| x.as_str()).unwrap_or("none").to_string();
        let fmt = v.get("format").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let mut codec = v.get("codec").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if codec.is_empty() && fmt.eq_ignore_ascii_case("flac") { codec = "flac".into(); }
        let sample_rate = v.get("sampleRate").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let bit_depth = v.get("bitDepth").and_then(|x| x.as_u64()).filter(|b| *b > 0).map(|b| b.min(255) as u8);
        let bitrate_kbps = (v.get("bitrate").and_then(|x| x.as_u64()).unwrap_or(0) / 1000) as u32;
        let Some(u) = v.get("url").and_then(|x| x.as_str()) else { last_err = "Add-on stream response had no URL.".into(); continue; };
        if !u.starts_with("http") { last_err = "Add-on stream returned a non-HTTP URL.".into(); continue; }
        let cand = if manifest_kind.eq_ignore_ascii_case("dash") { TidalResolved::Dash { mpd_url: u.to_string(), codec, sample_rate, bit_depth, bitrate_kbps } } else { TidalResolved::File { url: u.to_string(), format: fmt, codec, sample_rate, bit_depth, bitrate_kbps } };
        if best.as_ref().map(|b| cand.quality_score() > b.quality_score()).unwrap_or(true) { best = Some(cand); }
        if let Some(ref b) = best { if b.is_lossless() && (b.bit_depth().unwrap_or(16) >= 24 || b.sample_rate() > 48_000) { return Ok(best.unwrap()); } }
    }
    match best {
        Some(res) if !require_lossless_16bit || res.is_lossless() => Ok(res),
        Some(lossy) => Err(format!("Rejected lossy {} stream ({} kbps) — minimum 16-bit lossless FLAC required.", lossy.codec().to_uppercase(), lossy.bitrate_kbps())),
        None => Err(if last_err.is_empty() { "No >= 16-bit lossless stream available from Add-on.".to_string() } else { last_err }),
    }
}

pub fn tidal_find_and_download_for_track(base: &str, title: &str, artist: &str, expected_duration_secs: f64, dest_dir: &Path) -> Result<(TidalSearchItem, TidalDownloaded), String> {
    tidal_find_and_download_exact(base, title, artist, "", expected_duration_secs, dest_dir)
}

pub fn tidal_find_and_download_exact(base: &str, title: &str, artist: &str, album: &str, expected_duration_secs: f64, dest_dir: &Path) -> Result<(TidalSearchItem, TidalDownloaded), String> {
    let candidates = tidal_search_exact(base, title, artist, album, expected_duration_secs)?;
    let mut last_err = format!("No >= 16-bit lossless Add-on match for \"{title}\" — {artist}");
    for cand in candidates.into_iter().take(3) {
        if !is_edition_compatible(title, album, &cand.title, &cand.album) { continue; }
        if expected_duration_secs > 1.0 && cand.duration_secs > 1.0 && (cand.duration_secs - expected_duration_secs).abs() > 15.0 { continue; }
        match tidal_download_to(base, &cand, dest_dir) { Ok(dl) => return Ok((cand, dl)), Err(e) => last_err = e }
    }
    Err(last_err)
}

pub fn sanitize_filename(s: &str) -> String {
    let c: String = s.chars().map(|ch| if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control() { ' ' } else { ch }).collect();
    let t = c.trim();
    if t.is_empty() { "tidal_track".into() } else { t.into() }
}

/// Decodes XML entities (`&amp;` etc.) that appear inside MPD attribute values.
/// TIDAL's segment URLs carry signed query strings, so a raw `&amp;` in the
/// URL turns `Signature` into `amp;Signature` and the CDN answers 403.
fn xml_unescape(s: &str) -> String {
    if !s.contains('&') { return s.to_string(); }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';') else { out.push_str(tail); return out; };
        let ent = &tail[1..semi];
        let decoded = match ent {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'),
            "quot" => Some('"'), "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => { out.push(c); rest = &tail[semi + 1..]; }
            None => { out.push('&'); rest = &tail[1..]; }
        }
    }
    out.push_str(rest);
    out
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let n = format!("{name}=\""); let s = tag.find(&n)? + n.len(); Some(xml_unescape(&tag[s..s + tag[s..].find('"')?]))
}

fn parse_iso8601_duration_secs(s: &str) -> Option<f64> {
    let (mut t, mut num) = (0.0f64, String::new());
    for c in s.strip_prefix('P')?.chars() {
        match c { 'H' => { t += num.parse::<f64>().ok()? * 3600.0; num.clear(); } 'M' => { t += num.parse::<f64>().ok()? * 60.0; num.clear(); } 'S' => { t += num.parse::<f64>().ok()?; num.clear(); } '0'..='9' | '.' => num.push(c), _ => {} }
    }
    Some(t)
}

fn expand_number_template(template: &str, n: u64) -> String {
    let chars: Vec<char> = template.chars().collect();
    let (mut out, mut i) = (String::with_capacity(template.len()), 0usize);
    while i < chars.len() {
        if chars[i] == '$' {
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == '$') {
                let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                if let Some(rest) = inner.strip_prefix("Number") {
                    if let Some(w) = rest.strip_prefix('%').and_then(|w| w.strip_suffix('d')).and_then(|w| w.parse::<usize>().ok()) { out.push_str(&format!("{n:0width$}", width = w)); }
                    else { out.push_str(&n.to_string()); }
                    i += rel + 2; continue;
                }
            }
        }
        out.push(chars[i]); i += 1;
    }
    out
}

fn resolve_relative_url(base_url: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") { return rel.to_string(); }
    if let Some(se) = base_url.find("://") { if let Some(sl) = base_url[se + 3..].find('/') { if let Some(st) = rel.strip_prefix('/') { return format!("{}/{st}", &base_url[..se + 3 + sl]); } } }
    match base_url.rfind('/') { Some(idx) => format!("{}{rel}", &base_url[..=idx]), None => rel.to_string() }
}

enum DashMedia { Template { template: String, start_number: u64, count: u64 }, List(Vec<String>) }
struct DashPlan { init_url: Option<String>, media: DashMedia }

fn plan_dash_download(mpd_url: &str, mpd: &str) -> Result<DashPlan, String> {
    let rep_region: Option<(usize, usize)> = {
        let starts: Vec<usize> = mpd.match_indices("<Representation").map(|(i, _)| i).collect();
        if starts.len() > 1 {
            let mut best: Option<(usize, i64)> = None;
            for &st in &starts {
                let tag = &mpd[st..mpd[st..].find('>').map(|i| st + i).unwrap_or(mpd.len())];
                let codecs = xml_attr(tag, "codecs").unwrap_or_default().to_ascii_lowercase();
                let bw: i64 = xml_attr(tag, "bandwidth").and_then(|v| v.parse().ok()).unwrap_or(0);
                let score = if codecs.contains("flac") || codecs.contains("alac") { 1_000_000_000 + bw } else { bw };
                if best.map(|(_, bs)| score > bs).unwrap_or(true) { best = Some((st, score)); }
            }
            best.map(|(st, _)| (st, starts.iter().copied().find(|&x| x > st).or_else(|| mpd.find("</AdaptationSet>").filter(|&e| e > st)).unwrap_or(mpd.len())))
        } else { None }
    };
    let scoped = rep_region.map(|(a, b)| &mpd[a..b]);
    if mpd.contains("<SegmentURL") {
        let source = match scoped { Some(s) if s.contains("<SegmentURL") => s, _ => mpd };
        let urls: Vec<String> = source.split("<SegmentURL").filter_map(|p| xml_attr(p, "media").map(|m| resolve_relative_url(mpd_url, &m))).collect();
        if !urls.is_empty() {
            let init_in = |text: &str| text.split("<Initialization").nth(1).and_then(|r| xml_attr(r.split('>').next().unwrap_or(""), "sourceURL")).map(|u| resolve_relative_url(mpd_url, &u));
            return Ok(DashPlan { init_url: init_in(source).or_else(|| init_in(mpd)), media: DashMedia::List(urls) });
        }
    }
    let tpl_start = match scoped { Some(s) if s.contains("<SegmentTemplate") => rep_region.map(|(a, _)| a).unwrap_or(0) + s.find("<SegmentTemplate").unwrap(), _ => mpd.find("<SegmentTemplate").ok_or("MPD has no SegmentTemplate or SegmentList")? };
    let tpl_tag = &mpd[tpl_start..=mpd[tpl_start..].find('>').map(|i| tpl_start + i).ok_or("malformed MPD")?];
    let media_template = xml_attr(tpl_tag, "media").ok_or("SegmentTemplate missing media")?;
    let init_url = xml_attr(tpl_tag, "initialization").map(|u| resolve_relative_url(mpd_url, &u));
    let timescale: f64 = xml_attr(tpl_tag, "timescale").and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let start_number: u64 = xml_attr(tpl_tag, "startNumber").and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut count: Option<u64> = None;
    if let Some(tl_start) = mpd.find("<SegmentTimeline") {
        let tl_end = mpd[tl_start..].find("</SegmentTimeline>").map(|i| tl_start + i).unwrap_or(mpd.len());
        let mut total = 0u64;
        for part in mpd[tl_start..tl_end].split("<S ") {
            let stag = part.split('>').next().unwrap_or("");
            if stag.contains("d=\"") { total += xml_attr(stag, "r").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) + 1; }
        }
        if total > 0 { count = Some(total); }
    }
    if count.is_none() {
        if let (Some(sd), Some(pr)) = (xml_attr(tpl_tag, "duration").and_then(|v| v.parse::<f64>().ok()), mpd.find("mediaPresentationDuration").and_then(|i| xml_attr(&mpd[i..], "mediaPresentationDuration")).and_then(|v| parse_iso8601_duration_secs(&v))) {
            if sd > 0.0 { count = Some((pr * timescale / sd).ceil() as u64); }
        }
    }
    Ok(DashPlan { init_url, media: DashMedia::Template { template: resolve_relative_url(mpd_url, &media_template), start_number, count: count.ok_or("cannot determine DASH segment count")? } })
}

fn download_bytes_append(url: &str, file: &mut std::fs::File) -> Result<(), String> {
    // Defensive: never send a URL that still carries XML-escaped ampersands.
    let url = xml_unescape(url);
    let mut r = shared_agent().get(&url).set("User-Agent", "ReChord-PC/1.0.8").call().map_err(|e| format!("segment download failed: {e}"))?.into_reader();
    std::io::copy(&mut r, file).map_err(|e| format!("writing segment failed: {e}"))?;
    Ok(())
}

fn download_dash_to(mpd_url: &str, dest: &Path) -> Result<PathBuf, String> {
    let mpd_text = shared_agent().get(mpd_url).set("User-Agent", "ReChord-PC/1.0.8").call().map_err(|e| format!("DASH manifest fetch failed: {e}"))?.into_string().map_err(|e| format!("DASH manifest unreadable: {e}"))?;
    let plan = plan_dash_download(mpd_url, &mpd_text)?;
    let part = dest.with_extension("mp4.part");
    let mut file = std::fs::File::create(&part).map_err(|e| format!("cannot create file: {e}"))?;
    let res = (|| {
        if let Some(init) = &plan.init_url { download_bytes_append(init, &mut file)?; }
        match &plan.media {
            DashMedia::List(urls) => for u in urls { download_bytes_append(u, &mut file)?; },
            DashMedia::Template { template, start_number, count } => for i in 0..*count { download_bytes_append(&expand_number_template(template, start_number + i), &mut file)?; },
        }
        Ok(())
    })();
    drop(file);
    if let Err(e) = res { let _ = std::fs::remove_file(&part); return Err(e); }
    std::fs::rename(&part, dest).map_err(|e| format!("finalize DASH file failed: {e}"))?;
    Ok(dest.to_path_buf())
}

pub fn tidal_download_to(base: &str, item: &TidalSearchItem, dest_dir: &Path) -> Result<TidalDownloaded, String> {
    tidal_download_to_policy(base, item, dest_dir, false)
}

pub fn tidal_download_to_policy(base: &str, item: &TidalSearchItem, dest_dir: &Path, allow_lossy: bool) -> Result<TidalDownloaded, String> {
    if base.trim().is_empty() { return Err("There are no add-ons loaded. Please load an add-on file".into()); }
    let resolved = if allow_lossy { tidal_resolve_stream_interactive(base, &item.opaque_id)? } else { tidal_resolve_stream_with_policy(base, &item.opaque_id, true)? };
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("Cannot create destination folder: {e}"))?;
    let meta = (resolved.codec().to_string(), resolved.sample_rate(), resolved.bit_depth(), resolved.bitrate_kbps());
    let downloaded = |path: PathBuf| TidalDownloaded { path, codec: meta.0.clone(), sample_rate: meta.1, bit_depth: meta.2, bitrate_kbps: meta.3 };
    let stem = format!("{} - {} [{}-{}k-{}bit-{}]", sanitize_filename(&item.artist), sanitize_filename(&item.title), sanitize_filename(resolved.codec()), resolved.sample_rate() / 1000, resolved.bit_depth().map(|b| b.to_string()).unwrap_or_default(), sanitize_filename(&item.opaque_id));
    let dest = match &resolved {
        TidalResolved::File { format, codec, .. } => dest_dir.join(format!("{stem}.{}", if format.eq_ignore_ascii_case("flac") || is_lossless_codec(codec) { "flac" } else { "m4a" })),
        TidalResolved::Dash { .. } => dest_dir.join(format!("{stem}.mp4")),
    };
    if dest.exists() && dest.metadata().map(|m| m.len() > 10_000).unwrap_or(false) { return Ok(downloaded(dest)); }
    match resolved {
        TidalResolved::File { url, .. } => {
            let part = dest.with_extension("part");
            let mut r = shared_agent().get(&url).set("User-Agent", "ReChord-PC/1.0.8").call().map_err(|e| format!("Add-on audio download failed: {e}"))?.into_reader();
            if let Err(e) = std::fs::File::create(&part).and_then(|mut out| std::io::copy(&mut r, &mut out)) {
                let _ = std::fs::remove_file(&part);
                return Err(format!("Writing download failed: {e}"));
            }
            std::fs::rename(&part, &dest).map_err(|e| format!("Finalize download failed: {e}"))?;
            Ok(downloaded(dest))
        }
        TidalResolved::Dash { mpd_url, .. } => download_dash_to(&mpd_url, &dest).map(downloaded),
    }
}

#[cfg(test)]
mod xml_entity_tests {
    use super::{xml_attr, xml_unescape};

    #[test]
    fn segment_url_ampersands_are_decoded() {
        let raw = "https://cdn.example/0.mp4?Policy=abc&amp;Signature=def&amp;Key-Pair-Id=gh";
        let tag = format!("media=\"{raw}\"");
        let got = xml_attr(&tag, "media").unwrap();
        assert_eq!(got, "https://cdn.example/0.mp4?Policy=abc&Signature=def&Key-Pair-Id=gh");
        assert!(!got.contains("&amp;"));
    }

    #[test]
    fn numeric_entities_and_plain_text_still_work() {
        assert_eq!(xml_unescape("a&#38;b&#x26;c"), "a&b&c");
        assert_eq!(xml_unescape("no entities"), "no entities");
        assert_eq!(xml_unescape("dangling & char"), "dangling & char");
    }
}
