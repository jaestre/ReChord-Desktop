use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use serde_json::Value;
use crate::addons::url_encode_simple;
use crate::platform::process_utils::hidden_command;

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
    pub explicit: bool,
    pub isrc: String,
    pub album_artist: String,
    pub track_number: u32,
    pub track_total: u32,
    pub disc_number: u32,
    pub disc_total: u32,
    pub release_date: String,
    pub copyright: String,
    pub share_url: String,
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

fn json_u32(v: &Value, key: &str, default: u32) -> u32 {
    let raw = v.get(key);
    let n = raw
        .and_then(|x| x.as_u64())
        .or_else(|| raw.and_then(|x| x.as_str()).and_then(|s| s.trim().parse::<u64>().ok()))
        .unwrap_or(0) as u32;
    if n > 0 { n } else { default }
}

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
            let explicit = t.get("explicit").and_then(|v| v.as_bool()).unwrap_or(false);
            let artist = gs("artist");
            let album_artist_raw = gs("albumArtist");
            let album_artist = if album_artist_raw.trim().is_empty() { artist.clone() } else { album_artist_raw };
            let track_number = json_u32(t, "trackNumber", 1);
            let track_total = json_u32(t, "trackTotal", 1).max(track_number);
            let disc_number = json_u32(t, "discNumber", 1);
            let disc_total = json_u32(t, "discTotal", 1).max(disc_number);
            out.push(TidalSearchItem {
                opaque_id: opaque,
                title: gs("title"),
                artist,
                album: gs("album"),
                duration_secs: t.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0),
                artwork_url: if art.is_empty() { None } else { Some(art) },
                format: gs("format"),
                audio_quality: gs("audioQuality"),
                explicit,
                isrc: gs("isrc").trim().to_uppercase(),
                album_artist,
                track_number,
                track_total,
                disc_number,
                disc_total,
                release_date: gs("releaseDate"),
                copyright: gs("copyright"),
                share_url: gs("shareURL"),
            });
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

/// TIDAL-Downloader-NG tag facts returned by the add-on's `/metadata/<id>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TidalMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_number: u32,
    pub track_total: u32,
    pub disc_number: u32,
    pub disc_total: u32,
    pub release_date: String,
    pub copyright: String,
    pub isrc: String,
    pub share_url: String,
    pub artwork_url: String,
    pub lyrics: String,
}

impl TidalMetadata {
    fn fill_from_item(&mut self, item: &TidalSearchItem) {
        fn fill(dst: &mut String, src: &str) {
            if dst.trim().is_empty() && !src.trim().is_empty() { *dst = src.to_string(); }
        }
        fill(&mut self.title, &item.title);
        fill(&mut self.artist, &item.artist);
        fill(&mut self.album, &item.album);
        let item_album_artist = if item.album_artist.trim().is_empty() { item.artist.as_str() } else { item.album_artist.as_str() };
        fill(&mut self.album_artist, item_album_artist);
        if self.track_number == 0 { self.track_number = item.track_number.max(1); }
        if self.track_total == 0 { self.track_total = item.track_total.max(self.track_number).max(1); }
        if self.track_total < self.track_number { self.track_total = self.track_number; }
        if self.disc_number == 0 { self.disc_number = item.disc_number.max(1); }
        if self.disc_total == 0 { self.disc_total = item.disc_total.max(self.disc_number).max(1); }
        if self.disc_total < self.disc_number { self.disc_total = self.disc_number; }
        fill(&mut self.release_date, &item.release_date);
        fill(&mut self.copyright, &item.copyright);
        fill(&mut self.isrc, &item.isrc);
        fill(&mut self.share_url, &item.share_url);
        if self.artwork_url.trim().is_empty() {
            if let Some(url) = item.artwork_url.as_deref() { self.artwork_url = url.to_string(); }
        }
    }
}

fn parse_tidal_metadata(v: &Value) -> TidalMetadata {
    let gs = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    TidalMetadata {
        title: gs("title"),
        artist: gs("artist"),
        album: gs("album"),
        album_artist: gs("albumArtist"),
        track_number: json_u32(v, "trackNumber", 0),
        track_total: json_u32(v, "trackTotal", 0),
        disc_number: json_u32(v, "discNumber", 0),
        disc_total: json_u32(v, "discTotal", 0),
        release_date: gs("releaseDate"),
        copyright: gs("copyright"),
        isrc: gs("isrc").to_uppercase(),
        share_url: gs("shareURL"),
        artwork_url: gs("artworkURL"),
        lyrics: v.get("lyrics").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
    }
}

/// Best-effort metadata fetch; a failure (or an older add-on) simply falls
/// back to the search-row fields so audio downloads never fail over tags.
pub fn tidal_fetch_metadata(base: &str, opaque_id: &str) -> TidalMetadata {
    if base.trim().is_empty() || opaque_id.trim().is_empty() { return TidalMetadata::default(); }
    let url = format!("{}/metadata/{}", base.trim_end_matches('/'), url_encode_simple(opaque_id));
    match http_get_json(&url) {
        Ok(v) if v.get("error").is_none() => parse_tidal_metadata(&v),
        _ => TidalMetadata::default(),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TidalReplayGain {
    pub album_gain: Option<f64>,
    pub album_peak: Option<f64>,
    pub track_gain: Option<f64>,
    pub track_peak: Option<f64>,
}

impl TidalReplayGain {
    fn from_stream_json(v: &Value) -> Self {
        let num = |k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite());
        Self {
            album_gain: num("albumReplayGain"),
            album_peak: num("albumPeakAmplitude"),
            track_gain: num("trackReplayGain"),
            track_peak: num("trackPeakAmplitude"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TidalResolved {
    File { url: String, format: String, codec: String, sample_rate: u32, bit_depth: Option<u8>, bitrate_kbps: u32, replay_gain: TidalReplayGain },
    Dash { mpd_url: String, codec: String, sample_rate: u32, bit_depth: Option<u8>, bitrate_kbps: u32, replay_gain: TidalReplayGain },
}

impl TidalResolved {
    pub fn codec(&self) -> &str { match self { TidalResolved::File { codec, .. } | TidalResolved::Dash { codec, .. } => codec } }
    pub fn sample_rate(&self) -> u32 { match self { TidalResolved::File { sample_rate, .. } | TidalResolved::Dash { sample_rate, .. } => *sample_rate } }
    pub fn bit_depth(&self) -> Option<u8> { match self { TidalResolved::File { bit_depth, .. } | TidalResolved::Dash { bit_depth, .. } => *bit_depth } }
    pub fn bitrate_kbps(&self) -> u32 { match self { TidalResolved::File { bitrate_kbps, .. } | TidalResolved::Dash { bitrate_kbps, .. } => *bitrate_kbps } }
    pub fn replay_gain(&self) -> TidalReplayGain { match self { TidalResolved::File { replay_gain, .. } | TidalResolved::Dash { replay_gain, .. } => *replay_gain } }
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
        let replay_gain = TidalReplayGain::from_stream_json(&v);
        let cand = if manifest_kind.eq_ignore_ascii_case("dash") { TidalResolved::Dash { mpd_url: u.to_string(), codec, sample_rate, bit_depth, bitrate_kbps, replay_gain } } else { TidalResolved::File { url: u.to_string(), format: fmt, codec, sample_rate, bit_depth, bitrate_kbps, replay_gain } };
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
    if t.is_empty() { "stream_track".into() } else { t.into() }
}

/// Unified ReChord streaming download filename standard for ALL streaming sites
/// (YouTube Music, TIDAL, Qobuz, Deezer, Spotify, and any installed download add-on):
/// `{artist_name} - {track_title}{track_explicit}` where `{track_explicit}` is `" (Explicit)"`.
pub fn streaming_file_stem(artist: &str, title: &str, explicit: bool) -> String {
    let a = sanitize_filename(artist);
    let t = sanitize_filename(title);
    let exp = if explicit { " (Explicit)" } else { "" };
    format!("{a} - {t}{exp}")
}

/// Backward-compatible alias backed by `streaming_file_stem`.
pub fn tidal_file_stem(item: &TidalSearchItem) -> String {
    streaming_file_stem(&item.artist, &item.title, item.explicit)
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

fn unique_sibling_temp(dest: &Path, tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = dest.file_name().and_then(|s| s.to_str()).unwrap_or("tidal_track");
    dest.with_file_name(format!(".{base}.{}.{n}.{tag}", std::process::id()))
}

/// Moves a completed temp file onto `dest`. If a concurrent download already
/// produced a complete `dest`, keep that file and drop the duplicate temp.
fn finalize_temp_file(tmp: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() && dest.metadata().map(|m| m.len() > 10_000).unwrap_or(false) {
        let _ = std::fs::remove_file(tmp);
        return Ok(());
    }
    if dest.exists() { let _ = std::fs::remove_file(dest); }
    if let Err(rename_err) = std::fs::rename(tmp, dest) {
        std::fs::copy(tmp, dest).map_err(|copy_err| format!("finalize file failed: {copy_err} (rename: {rename_err})"))?;
        let _ = std::fs::remove_file(tmp);
    }
    Ok(())
}

/// Matches TIDAL-Downloader-NG's `_extract_flac`: FLAC-in-MP4 DASH streams are
/// stream-copied into a native `.flac` (keeps 24-bit), other lossless codecs
/// are transcoded with FFmpeg. Never fakes FLAC for a lossy stream.
fn extract_flac_with_ffmpeg(src: &Path, dest: &Path, source_codec: &str) -> Result<(), String> {
    let codec_l = source_codec.to_ascii_lowercase();
    let audio_codec = if codec_l == "flac" || codec_l.contains("flac") { "copy" } else { "flac" };
    let out = hidden_command("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(src)
        .args(["-map", "0:a:0", "-map_metadata", "0:g", "-c:a", audio_codec, "-f", "flac"])
        .arg(dest)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("ffmpeg unavailable: {e} — install ffmpeg to save FLAC"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = stderr.trim();
        return Err(format!("ffmpeg FLAC extraction failed: {}", if msg.is_empty() { "unknown error" } else { msg }));
    }
    if !dest.is_file() || dest.metadata().map(|m| m.len() < 1000).unwrap_or(true) {
        return Err("ffmpeg FLAC extraction produced no output".into());
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct TidalCover {
    bytes: Vec<u8>,
    ext: &'static str,
}

fn image_ext_from_bytes(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 { return None; }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { return Some("jpg"); }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) { return Some("png"); }
    None
}

/// Best-effort album cover fetch (320px, matching TIDAL-Downloader-NG's default
/// `metadata_cover_dimension`). Cover failures never block the audio download.
fn fetch_tidal_cover(url: &str) -> Option<TidalCover> {
    let url = url.trim();
    if url.is_empty() { return None; }
    let resp = shared_agent().get(url).set("User-Agent", "ReChord-PC/1.0.8").call().ok()?;
    if resp.status() != 200 { return None; }
    let mut bytes = Vec::new();
    resp.into_reader().take(12 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    if let Some(ext) = image_ext_from_bytes(&bytes) {
        return Some(TidalCover { bytes, ext });
    }
    // TIDAL artwork is JPEG; decode anything else (e.g. WebP) to PNG for FFmpeg.
    let img = image::load_from_memory(&bytes).ok()?;
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    if png.is_empty() { None } else { Some(TidalCover { bytes: png, ext: "png" }) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TidalOutFormat {
    /// `audio_copy` stream-copies FLAC; false transcodes another lossless codec to FLAC.
    Flac { audio_copy: bool },
    M4a,
}

fn replaygain_value(v: f64) -> String {
    if !v.is_finite() { return String::new(); }
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" || s.is_empty() { "0".into() } else { s }
}

fn replay_gain_tags(rg: TidalReplayGain) -> Vec<(String, String)> {
    let mut tags = Vec::new();
    let mut push = |key: &str, val: Option<f64>| {
        if let Some(v) = val.filter(|x| x.is_finite()) {
            tags.push((key.to_string(), replaygain_value(v)));
        }
    };
    push("REPLAYGAIN_ALBUM_GAIN", rg.album_gain);
    push("REPLAYGAIN_ALBUM_PEAK", rg.album_peak);
    push("REPLAYGAIN_TRACK_GAIN", rg.track_gain);
    push("REPLAYGAIN_TRACK_PEAK", rg.track_peak);
    tags
}

/// TIDAL-Downloader-NG `set_flac` / `set_mp4` tag set.
fn tidal_tag_pairs(meta: &TidalMetadata, rg: TidalReplayGain, mp4: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let track_n = meta.track_number.max(1);
    let track_t = meta.track_total.max(track_n);
    let disc_n = meta.disc_number.max(1);
    let disc_t = meta.disc_total.max(disc_n);
    let mut push = |k: &str, v: &str| {
        if !v.trim().is_empty() { out.push((k.to_string(), v.trim().to_string())); }
    };
    push(if mp4 { "title" } else { "TITLE" }, &meta.title);
    push(if mp4 { "album" } else { "ALBUM" }, &meta.album);
    push(if mp4 { "album_artist" } else { "ALBUMARTIST" }, &meta.album_artist);
    push(if mp4 { "artist" } else { "ARTIST" }, &meta.artist);
    push(if mp4 { "copyright" } else { "COPYRIGHT" }, &meta.copyright);
    if mp4 {
        push("track", &format!("{track_n}/{track_t}"));
        push("disc", &format!("{disc_n}/{disc_t}"));
    } else {
        push("TRACKNUMBER", &track_n.to_string());
        push("TRACKTOTAL", &track_t.to_string());
        push("DISCNUMBER", &disc_n.to_string());
        push("DISCTOTAL", &disc_t.to_string());
    }
    push(if mp4 { "date" } else { "DATE" }, &meta.release_date);
    push(if mp4 { "lyrics" } else { "LYRICS" }, &meta.lyrics);
    if !mp4 {
        push("ISRC", &meta.isrc);
        push("URL", &meta.share_url);
        for (k, v) in replay_gain_tags(rg) { out.push((k, v)); }
    }
    // FFmpeg's iPod muxer cannot mix `use_metadata_tags` with attached_pic, so
    // MP4 keeps the standard iTunes atoms + embedded cover instead.
    out
}

/// Writes `dest` from `src` with TIDAL-DL-NG tags and an attached front cover via
/// FFmpeg. Returns an error if FFmpeg fails or the output is suspiciously small;
/// callers fall back to the untagged audio so metadata never costs a download.
fn write_tagged_audio_with_ffmpeg(
    src: &Path,
    dest: &Path,
    format: TidalOutFormat,
    meta: &TidalMetadata,
    rg: TidalReplayGain,
    cover: Option<&TidalCover>,
) -> Result<(), String> {
    let cover_path = if let Some(c) = cover {
        let p = unique_sibling_temp(dest, "cover").with_extension(c.ext);
        std::fs::write(&p, &c.bytes).map_err(|e| format!("cover temp write failed: {e}"))?;
        Some(p)
    } else {
        None
    };
    let mp4 = matches!(format, TidalOutFormat::M4a);
    let pairs = tidal_tag_pairs(meta, rg, mp4);
    let mut cmd = hidden_command("ffmpeg");
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"]).arg(src);
    if let Some(cp) = &cover_path { cmd.arg("-i").arg(cp); }
    cmd.args(["-map", "0:a:0"]);
    if cover_path.is_some() {
        cmd.args(["-map", "1:v:0", "-c:v", "copy", "-disposition:v:0", "attached_pic"]);
    }
    cmd.args(["-map_metadata", "-1"]);
    match format {
        TidalOutFormat::Flac { audio_copy } => {
            cmd.args(["-c:a", if audio_copy { "copy" } else { "flac" }, "-f", "flac"]);
        }
        TidalOutFormat::M4a => {
            cmd.args(["-c:a", "copy", "-f", "ipod"]);
        }
    }
    for (k, v) in &pairs {
        cmd.arg("-metadata").arg(format!("{k}={v}"));
    }
    cmd.arg(dest).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    let out = cmd.output();
    if let Some(cp) = cover_path { let _ = std::fs::remove_file(cp); }
    let out = out.map_err(|e| format!("ffmpeg unavailable: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(dest);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffmpeg metadata mux failed: {}", stderr.trim()));
    }
    if !dest.is_file() || dest.metadata().map(|m| m.len() < 1000).unwrap_or(true) {
        let _ = std::fs::remove_file(dest);
        return Err("ffmpeg metadata mux produced no output".into());
    }
    Ok(())
}

fn download_dash_segments(mpd_url: &str, out: &Path) -> Result<(), String> {
    let mpd_text = shared_agent().get(mpd_url).set("User-Agent", "ReChord-PC/1.0.8").call().map_err(|e| format!("DASH manifest fetch failed: {e}"))?.into_string().map_err(|e| format!("DASH manifest unreadable: {e}"))?;
    let plan = plan_dash_download(mpd_url, &mpd_text)?;
    let mut file = std::fs::File::create(out).map_err(|e| format!("cannot create file: {e}"))?;
    let res = (|| {
        if let Some(init) = &plan.init_url { download_bytes_append(init, &mut file)?; }
        match &plan.media {
            DashMedia::List(urls) => for u in urls { download_bytes_append(u, &mut file)?; },
            DashMedia::Template { template, start_number, count } => for i in 0..*count { download_bytes_append(&expand_number_template(template, start_number + i), &mut file)?; },
        }
        Ok(())
    })();
    drop(file);
    if let Err(e) = res { let _ = std::fs::remove_file(out); return Err(e); }
    Ok(())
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
    let stem = streaming_file_stem(&item.artist, &item.title, item.explicit);
    let lossless = is_lossless_codec(resolved.codec());
    // Unified streaming download standard: always produce tagged `.flac` with album art + lyrics!
    let ext = "flac";
    let dest = dest_dir.join(format!("{stem}.{ext}"));
    if dest.exists() && dest.metadata().map(|m| m.len() > 10_000).unwrap_or(false) { return Ok(downloaded(dest)); }
    let mut tags = tidal_fetch_metadata(base, &item.opaque_id);
    tags.fill_from_item(item);
    if tags.lyrics.trim().is_empty() {
        let cache_p = crate::storage::persistence::lyrics_cache_file_path();
        let lyr_res = crate::lyrics::resolve_lyrics_multi_provider(
            &cache_p,
            None,
            &tags.title,
            &tags.artist,
            &tags.album,
            item.duration_secs,
            "",
            None,
            None,
        );
        if !lyr_res.selected.lines.is_empty() {
            tags.lyrics = lyr_res.selected.to_lrc_string();
        }
    }
    let cover = fetch_tidal_cover(&tags.artwork_url);
    let replay_gain = resolved.replay_gain();
    match resolved {
        TidalResolved::File { url, .. } => {
            let raw = unique_sibling_temp(&dest, "part");
            let mut r = match shared_agent().get(&url).set("User-Agent", "ReChord-PC/1.0.8").call() {
                Ok(resp) => resp.into_reader(),
                Err(e) => return Err(format!("Add-on audio download failed: {e}")),
            };
            if let Err(e) = std::fs::File::create(&raw).and_then(|mut out| std::io::copy(&mut r, &mut out)) {
                let _ = std::fs::remove_file(&raw);
                return Err(format!("Writing download failed: {e}"));
            }
            let out_fmt = TidalOutFormat::Flac { audio_copy: lossless };
            let tagged = unique_sibling_temp(&dest, "tagged");
            match write_tagged_audio_with_ffmpeg(&raw, &tagged, out_fmt, &tags, replay_gain, cover.as_ref()) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&raw);
                    if let Err(e) = finalize_temp_file(&tagged, &dest) {
                        let _ = std::fs::remove_file(&tagged);
                        return Err(e);
                    }
                }
                Err(_) => {
                    let _ = std::fs::remove_file(&tagged);
                    if ext == "flac" {
                        // Never store raw MP4/DASH container bytes under a .flac name:
                        // transcode to real FLAC as the last resort.
                        match write_tagged_audio_with_ffmpeg(&raw, &tagged, TidalOutFormat::Flac { audio_copy: false }, &tags, replay_gain, cover.as_ref()) {
                            Ok(()) => {
                                let _ = std::fs::remove_file(&raw);
                                if let Err(e) = finalize_temp_file(&tagged, &dest) {
                                    let _ = std::fs::remove_file(&tagged);
                                    return Err(e);
                                }
                            }
                            Err(e) => {
                                let _ = std::fs::remove_file(&raw);
                                let _ = std::fs::remove_file(&tagged);
                                return Err(format!("Could not produce FLAC from the Add-on stream: {e}"));
                            }
                        }
                    } else if let Err(e) = finalize_temp_file(&raw, &dest) {
                        let _ = std::fs::remove_file(&raw);
                        return Err(e);
                    }
                }
            }
            Ok(downloaded(dest))
        }
        TidalResolved::Dash { mpd_url, codec, .. } => {
            if lossless {
                let tmp_dash = unique_sibling_temp(&dest, "dash");
                let tmp_flac = unique_sibling_temp(&dest, "flacpart");
                let res = (|| {
                    download_dash_segments(&mpd_url, &tmp_dash)?;
                    let audio_copy = codec.to_ascii_lowercase().contains("flac");
                    let tagged_ok = write_tagged_audio_with_ffmpeg(
                        &tmp_dash, &tmp_flac, TidalOutFormat::Flac { audio_copy }, &tags, replay_gain, cover.as_ref(),
                    ).is_ok();
                    if !tagged_ok {
                        let _ = std::fs::remove_file(&tmp_flac);
                        extract_flac_with_ffmpeg(&tmp_dash, &tmp_flac, &codec)?;
                    }
                    finalize_temp_file(&tmp_flac, &dest)
                })();
                let _ = std::fs::remove_file(&tmp_dash);
                if let Err(e) = res { let _ = std::fs::remove_file(&tmp_flac); return Err(e); }
                Ok(downloaded(dest))
            } else {
                let tmp_dash = unique_sibling_temp(&dest, "dashpart");
                let tmp_flac = unique_sibling_temp(&dest, "flacpart");
                let res = (|| {
                    download_dash_segments(&mpd_url, &tmp_dash)?;
                    write_tagged_audio_with_ffmpeg(
                        &tmp_dash,
                        &tmp_flac,
                        TidalOutFormat::Flac { audio_copy: false },
                        &tags,
                        replay_gain,
                        cover.as_ref(),
                    )?;
                    let _ = std::fs::remove_file(&tmp_dash);
                    finalize_temp_file(&tmp_flac, &dest)
                })();
                let _ = std::fs::remove_file(&tmp_dash);
                let _ = std::fs::remove_file(&tmp_flac);
                if let Err(e) = res { return Err(e); }
                Ok(downloaded(dest))
            }
        }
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

#[cfg(test)]
mod naming_tests {
    use super::{parse_tidal_tracks, tidal_file_stem, TidalSearchItem};

    fn item(artist: &str, title: &str, explicit: bool) -> TidalSearchItem {
        TidalSearchItem {
            opaque_id: "tidal_opaque_id".into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_secs: 0.0,
            artwork_url: None,
            format: "flac".into(),
            audio_quality: "LOSSLESS".into(),
            explicit,
            isrc: String::new(),
            album_artist: artist.into(),
            track_number: 1,
            track_total: 1,
            disc_number: 1,
            disc_total: 1,
            release_date: String::new(),
            copyright: String::new(),
            share_url: String::new(),
        }
    }

    #[test]
    fn stem_matches_tidal_dl_ng_template() {
        assert_eq!(tidal_file_stem(&item("TWICE", "YES or YES", false)), "TWICE - YES or YES");
        assert_eq!(tidal_file_stem(&item("TWICE", "YES or YES", true)), "TWICE - YES or YES (Explicit)");
        assert_eq!(tidal_file_stem(&item("A/B", "What?", false)), "A B - What");
    }

    #[test]
    fn parse_tidal_tracks_reads_explicit_flag() {
        let json = serde_json::json!({
            "tracks": [
                { "id": "tidal_1", "title": "Clean", "artist": "Artist", "format": "flac", "explicit": false },
                { "id": "tidal_2", "title": "Dirty", "artist": "Artist", "format": "flac", "explicit": true },
                { "id": "tidal_3", "title": "Legacy", "artist": "Artist", "format": "flac" }
            ]
        });
        let rows = parse_tidal_tracks(&json).unwrap();
        assert!(!rows[0].explicit);
        assert!(rows[1].explicit);
        assert!(!rows[2].explicit, "missing explicit key defaults to false");
    }

    #[test]
    fn parse_metadata_reads_tidal_dl_ng_fields() {
        let v = serde_json::json!({
            "title": "What is Love?",
            "artist": "TWICE",
            "album": "What is Love?",
            "albumArtist": "TWICE",
            "trackNumber": 1, "trackTotal": 5,
            "discNumber": 1, "discTotal": 1,
            "releaseDate": "2021-01-15",
            "copyright": "© 2018 JYP Entertainment Company",
            "isrc": "us5ta1800038",
            "shareURL": "https://tidal.com/browse/track/174883656",
            "artworkURL": "https://resources.tidal.com/images/x/320x320.jpg",
            "lyrics": "[00:01.00] hello"
        });
        let m = super::parse_tidal_metadata(&v);
        assert_eq!(m.track_number, 1);
        assert_eq!(m.track_total, 5);
        assert_eq!(m.disc_total, 1);
        assert_eq!(m.release_date, "2021-01-15");
        assert_eq!(m.isrc, "US5TA1800038");
        assert_eq!(m.share_url, "https://tidal.com/browse/track/174883656");
        assert_eq!(m.lyrics, "[00:01.00] hello");
    }

    #[test]
    fn flac_tags_match_tidal_dl_ng_set() {
        let meta = super::TidalMetadata {
            title: "T".into(), artist: "A".into(), album: "Al".into(), album_artist: "AA".into(),
            track_number: 2, track_total: 7, disc_number: 1, disc_total: 2,
            release_date: "2018-11-05".into(), copyright: "C".into(), isrc: "ISRC1".into(),
            share_url: "https://tidal.com/browse/track/1".into(), artwork_url: String::new(),
            lyrics: "L".into(),
        };
        let rg = super::TidalReplayGain { album_gain: Some(-12.0), album_peak: Some(0.999817), track_gain: Some(-11.5), track_peak: Some(0.5) };
        let tags: std::collections::HashMap<_, _> = super::tidal_tag_pairs(&meta, rg, false).into_iter().collect();
        assert_eq!(tags.get("TITLE").map(String::as_str), Some("T"));
        assert_eq!(tags.get("ALBUMARTIST").map(String::as_str), Some("AA"));
        assert_eq!(tags.get("TRACKNUMBER").map(String::as_str), Some("2"));
        assert_eq!(tags.get("TRACKTOTAL").map(String::as_str), Some("7"));
        assert_eq!(tags.get("DISCTOTAL").map(String::as_str), Some("2"));
        assert_eq!(tags.get("DATE").map(String::as_str), Some("2018-11-05"));
        assert_eq!(tags.get("LYRICS").map(String::as_str), Some("L"));
        assert_eq!(tags.get("REPLAYGAIN_ALBUM_GAIN").map(String::as_str), Some("-12"));
        assert_eq!(tags.get("REPLAYGAIN_ALBUM_PEAK").map(String::as_str), Some("0.999817"));
        assert_eq!(tags.get("REPLAYGAIN_TRACK_GAIN").map(String::as_str), Some("-11.5"));
    }
}


// =============================================================================
// Native TIDAL Account Auth (OAuth2 PKCE Loopback + Direct Access Token Verify)
// =============================================================================

/// Built-in public PKCE client ID for zero-config TIDAL browser sign-on
/// (PKCE requires no client secret; users may optionally override under Advanced).
pub const DEFAULT_TIDAL_PKCE_CLIENT_ID: &str = "zU4XHVVkc2tDPo4t";

#[derive(Debug, Clone)]
pub struct TidalNativeSession {
    pub access_token: String,
    pub refresh_token: String,
    pub user_label: String,
    pub country_code: String,
    pub expires_epoch: u64,
}

/// Validates a TIDAL Bearer access token against `api.tidal.com/v1/sessions`
/// (with fallback to `openapi.tidal.com/v2/users/me`).
pub fn tidal_verify_access_token(raw_token: &str) -> Result<TidalNativeSession, String> {
    let tok = raw_token
        .trim()
        .strip_prefix("Bearer ")
        .or_else(|| raw_token.trim().strip_prefix("bearer "))
        .unwrap_or(raw_token.trim())
        .trim()
        .to_string();
    if tok.len() < 16 {
        return Err("Invalid or empty TIDAL access token.".into());
    }
    if let Ok(resp) = ureq::get("https://api.tidal.com/v1/sessions")
        .timeout(Duration::from_secs(8))
        .set("Authorization", &format!("Bearer {tok}"))
        .set("Accept", "application/json")
        .call()
    {
        if let Ok(val) = resp.into_json::<Value>() {
            let country = val.get("countryCode").and_then(|v| v.as_str()).unwrap_or("US").to_string();
            let uid = val.get("userId").and_then(|v| v.as_i64()).map(|n| format!("TIDAL User #{n}")).unwrap_or_else(|| "TIDAL HiFi".into());
            return Ok(TidalNativeSession {
                access_token: tok,
                refresh_token: String::new(),
                user_label: format!("{uid} ({country})"),
                country_code: country,
                expires_epoch: 0,
            });
        }
    }
    let resp2 = ureq::get("https://openapi.tidal.com/v2/users/me")
        .timeout(Duration::from_secs(8))
        .set("Authorization", &format!("Bearer {tok}"))
        .set("Accept", "application/vnd.api+json")
        .call();
    match resp2 {
        Ok(r) => {
            let val: Value = r.into_json().unwrap_or(Value::Null);
            let uname = val
                .pointer("/data/attributes/username")
                .or_else(|| val.pointer("/data/attributes/firstName"))
                .and_then(|v| v.as_str())
                .unwrap_or("TIDAL Account");
            let country = val
                .pointer("/data/attributes/country")
                .and_then(|v| v.as_str())
                .unwrap_or("US")
                .to_string();
            Ok(TidalNativeSession {
                access_token: tok,
                refresh_token: String::new(),
                user_label: format!("{uname} ({country})"),
                country_code: country,
                expires_epoch: 0,
            })
        }
        Err(ureq::Error::Status(code, _)) => Err(format!("TIDAL rejected access token (HTTP {code}).")),
        Err(e) => Err(format!("Cannot reach TIDAL auth server: {e}")),
    }
}

/// Generates cryptographically strong random bytes using OS-seeded entropy
/// (`RandomState` uses OS `BCryptGenRandom` on Windows / `getrandom` on Unix)
/// mixed through SHA-256 for RFC 7636 PKCE verifiers and CSRF states.
pub fn pkce_random_bytes(len: usize) -> Vec<u8> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = Vec::with_capacity(len);
    let mut counter = 0u64;
    while out.len() < len {
        let mut seed = Vec::with_capacity(48);
        let rs1 = RandomState::new();
        let rs2 = RandomState::new();
        let mut h1 = rs1.build_hasher();
        let mut h2 = rs2.build_hasher();
        h1.write_u64(counter);
        h2.write_u64(std::process::id() as u64 ^ counter.rotate_left(17));
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        seed.extend_from_slice(&h1.finish().to_le_bytes());
        seed.extend_from_slice(&h2.finish().to_le_bytes());
        seed.extend_from_slice(&nanos.to_le_bytes());
        seed.extend_from_slice(&counter.to_le_bytes());
        let digest = sha256_bytes(&seed);
        let take = (len - out.len()).min(digest.len());
        out.extend_from_slice(&digest[..take]);
        counter = counter.wrapping_add(1);
    }
    out
}

pub fn generate_pkce_pair() -> (String, String, String) {
    let verifier = b64url_no_pad(&pkce_random_bytes(32)); // 43 chars RFC 7636
    let challenge = b64url_no_pad(&sha256_bytes(verifier.as_bytes()));
    let state = b64url_no_pad(&pkce_random_bytes(16));
    (verifier, challenge, state)
}

/// Runs a hardened native OAuth 2.0 Authorization Code + PKCE (RFC 7636) flow via
/// `login.tidal.com/authorize` and a temporary `127.0.0.1` loopback listener.
/// Uses `DEFAULT_TIDAL_PKCE_CLIENT_ID` when `custom_client_id` is blank.
pub fn tidal_oauth_pkce_loopback(custom_client_id: &str) -> Result<TidalNativeSession, String> {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let cid = if custom_client_id.trim().is_empty() {
        DEFAULT_TIDAL_PKCE_CLIENT_ID
    } else {
        custom_client_id.trim()
    };
    let listener = TcpListener::bind("127.0.0.1:43951")
        .or_else(|_| TcpListener::bind("127.0.0.1:0"))
        .map_err(|e| format!("Cannot bind local OAuth callback port: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let (verifier, challenge, expected_state) = generate_pkce_pair();
    let auth_url = format!(
        "https://login.tidal.com/authorize?response_type=code&client_id={}&redirect_uri={}&scope=user.read%20collection.read%20playlists.read&code_challenge_method=S256&code_challenge={}&state={}",
        crate::addons::url_encode_simple(cid),
        crate::addons::url_encode_simple(&redirect_uri),
        crate::addons::url_encode_simple(&challenge),
        crate::addons::url_encode_simple(&expected_state),
    );
    crate::platform::process_utils::open_url_in_browser(&auth_url);

    let _ = listener.set_nonblocking(true);
    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    let mut auth_code: Option<String> = None;
    let mut returned_state: Option<String> = None;
    let mut auth_error: Option<String> = None;
    while std::time::Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("");
                if !path.starts_with("/callback") {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
                    continue;
                }
                if let Some(q) = path.split_once('?').map(|(_, q)| q) {
                    for pair in q.split('&') {
                        if let Some((k, v)) = pair.split_once('=') {
                            if k == "code" && !v.is_empty() {
                                auth_code = Some(v.to_string());
                            } else if k == "state" && !v.is_empty() {
                                returned_state = Some(v.to_string());
                            } else if k == "error" && !v.is_empty() {
                                auth_error = Some(v.to_string());
                            }
                        }
                    }
                }
                let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style=\"background:#0d1117;color:#f0f6fc;font-family:sans-serif;text-align:center;padding:48px\"><h2>ReChord Desktop · TIDAL Connected</h2><p>You can close this browser tab and return to ReChord.</p></body></html>";
                let _ = stream.write_all(html.as_bytes());
                let _ = stream.flush();
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => return Err(format!("OAuth loopback error: {e}")),
        }
    }

    if let Some(err) = auth_error {
        return Err(format!("TIDAL sign-in cancelled or denied ({err})."));
    }
    if returned_state.as_deref() != Some(expected_state.as_str()) {
        return Err("TIDAL PKCE state verification failed (CSRF mismatch or timed out).".into());
    }
    let code = auth_code.ok_or_else(|| "Timed out waiting for TIDAL OAuth callback in browser.".to_string())?;
    let tok_resp = ureq::post("https://auth.tidal.com/v1/oauth2/token")
        .timeout(Duration::from_secs(10))
        .send_form(&[
            ("grant_type", "authorization_code"),
            ("client_id", cid),
            ("code", &code),
            ("redirect_uri", &redirect_uri),
            ("code_verifier", &verifier),
        ])
        .map_err(|e| format!("TIDAL OAuth token exchange failed: {e}"))?;
    let val: Value = tok_resp
        .into_json()
        .map_err(|e| format!("Invalid TIDAL token JSON: {e}"))?;
    parse_tidal_token_response(&val, "")
}

/// Renews an expired TIDAL PKCE access token using the stored `refresh_token`.
pub fn tidal_refresh_access_token(custom_client_id: &str, refresh_token: &str) -> Result<TidalNativeSession, String> {
    let rt = refresh_token.trim();
    if rt.is_empty() {
        return Err("No TIDAL refresh token stored — sign in again.".into());
    }
    let cid = if custom_client_id.trim().is_empty() {
        DEFAULT_TIDAL_PKCE_CLIENT_ID
    } else {
        custom_client_id.trim()
    };
    let resp = ureq::post("https://auth.tidal.com/v1/oauth2/token")
        .timeout(Duration::from_secs(10))
        .send_form(&[
            ("grant_type", "refresh_token"),
            ("client_id", cid),
            ("refresh_token", rt),
        ])
        .map_err(|e| format!("TIDAL token refresh failed: {e}"))?;
    let val: Value = resp.into_json().map_err(|e| format!("Invalid TIDAL refresh JSON: {e}"))?;
    parse_tidal_token_response(&val, rt)
}

fn parse_tidal_token_response(val: &Value, fallback_refresh: &str) -> Result<TidalNativeSession, String> {
    let access = val
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "TIDAL token response missing access_token.".to_string())?
        .to_string();
    let refresh = val
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_refresh)
        .to_string();
    let expires_in = val.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(86_400);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut sess = tidal_verify_access_token(&access).unwrap_or(TidalNativeSession {
        access_token: access,
        refresh_token: String::new(),
        user_label: "TIDAL Linked (PKCE)".into(),
        country_code: "US".into(),
        expires_epoch: now.saturating_add(expires_in),
    });
    sess.refresh_token = refresh;
    sess.expires_epoch = now.saturating_add(expires_in);
    Ok(sess)
}

/// Searches TIDAL catalog directly using a signed-in PKCE Bearer token.
pub fn tidal_native_search_tracks(
    query: &str,
    access_token: &str,
    country_code: &str,
    limit: usize,
) -> Result<Vec<TidalSearchItem>, String> {
    let q = query.trim();
    let tok = access_token.trim();
    if q.is_empty() || tok.is_empty() || tok.starts_with("cookie::") {
        return Ok(Vec::new());
    }
    let cc = if country_code.trim().is_empty() { "US" } else { country_code.trim() };
    let resp = shared_agent()
        .get("https://api.tidal.com/v1/search/tracks")
        .set("Authorization", &format!("Bearer {tok}"))
        .set("Accept", "application/json")
        .query("query", q)
        .query("countryCode", cc)
        .query("limit", &limit.clamp(1, 25).to_string())
        .call()
        .map_err(|e| format!("TIDAL native search failed: {e}"))?;
    let val: Value = resp.into_json().map_err(|e| format!("TIDAL search JSON error: {e}"))?;
    let items = val.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let id = it.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string))).unwrap_or_default();
        let title = it.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if id.is_empty() || title.is_empty() { continue; }
        let artist = it.pointer("/artist/name")
            .or_else(|| it.pointer("/artists/0/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Artist")
            .trim()
            .to_string();
        let album = it.pointer("/album/title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let dur = it.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let quality = it.get("audioQuality").and_then(|v| v.as_str()).unwrap_or("LOSSLESS").to_string();
        let explicit = it.get("explicit").and_then(|v| v.as_bool()).unwrap_or(false);
        let cover_uuid = it.pointer("/album/cover").and_then(|v| v.as_str()).unwrap_or("");
        let artwork_url = if !cover_uuid.is_empty() {
            Some(format!("https://resources.tidal.com/images/{}/640x640.jpg", cover_uuid.replace('-', "/")))
        } else {
            None
        };
        let album_artist = it.pointer("/album/artist/name")
            .or_else(|| it.pointer("/artists/0/name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(artist.as_str())
            .to_string();
        let isrc = it.get("isrc").and_then(|v| v.as_str()).unwrap_or("").trim().to_uppercase();
        let release_date = it.pointer("/releaseDate").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let track_number = json_u32(&it, "trackNumber", 0);
        let track_total = json_u32(&it, "trackTotal", 0).max(track_number);
        let disc_number = json_u32(&it, "discNumber", 0);
        let disc_total = json_u32(&it, "discTotal", 0).max(disc_number);
        let share_url = it.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
        out.push(TidalSearchItem {
            opaque_id: id,
            title,
            artist,
            album,
            duration_secs: dur,
            artwork_url,
            format: "FLAC".into(),
            audio_quality: quality,
            explicit,
            isrc,
            album_artist,
            track_number,
            track_total,
            disc_number,
            disc_total,
            release_date,
            copyright: String::new(),
            share_url,
        });
    }
    Ok(out)
}

fn b64url_no_pad(bytes: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4 + 2) / 3);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i] as u32;
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        if i + 1 < bytes.len() { out.push(TBL[((n >> 6) & 63) as usize] as char); }
        if i + 2 < bytes.len() { out.push(TBL[(n & 63) as usize] as char); }
        i += 3;
    }
    out
}

fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        let vals = [a, b, c, d, e, f, g, hh];
        for i in 0..8 { h[i] = h[i].wrapping_add(vals[i]); }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}


/// Metadata payload for finalizing ANY streaming-platform add-on download into a
/// standardized FLAC file (`{artist_name} - {track_title}{track_explicit}.flac`)
/// with embedded album cover art and embedded synced lyrics.
#[derive(Debug, Clone, Default)]
pub struct StreamingDownloadSpec {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub explicit: bool,
    pub duration_secs: f64,
    pub cover_url: Option<String>,
    pub lyrics_lrc: Option<String>,
    pub year: Option<String>,
    pub track_number: Option<u32>,
    pub source_url: Option<String>,
}

/// Converts any downloaded streaming audio file (FLAC, M4A, AAC, Opus, MP3, WebM, MP4)
/// into a standardized FLAC file named `{artist_name} - {track_title}{track_explicit}.flac`:
/// 1. Converts to FLAC via `ffmpeg` (`-c:a copy` if already FLAC, else `-c:a flac`).
/// 2. Preserves or fetches the album cover as `attached_pic`.
/// 3. Embeds synced lyrics into the FLAC `LYRICS` Vorbis comment (fetching automatically if absent).
pub fn finalize_streaming_download_to_flac(
    raw_src: &Path,
    dest_dir: &Path,
    spec: &StreamingDownloadSpec,
) -> Result<PathBuf, String> {
    if !raw_src.is_file() {
        return Err("Downloaded temporary audio file is missing.".into());
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("Cannot create downloads folder: {e}"))?;
    let stem = streaming_file_stem(&spec.artist, &spec.title, spec.explicit);
    let dest = dest_dir.join(format!("{stem}.flac"));

    let cover = crate::library::extract_embedded_cover_art_bytes(raw_src)
        .and_then(|bytes| {
            let ext = image_ext_from_bytes(&bytes)?;
            Some(TidalCover { bytes, ext })
        })
        .or_else(|| spec.cover_url.as_deref().and_then(fetch_tidal_cover));

    let lyrics = spec
        .lyrics_lrc
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| crate::lyrics::read_embedded_lyrics(raw_src))
        .unwrap_or_else(|| {
            let cache_p = crate::storage::persistence::lyrics_cache_file_path();
            let res = crate::lyrics::resolve_lyrics_multi_provider(
                &cache_p,
                None,
                &spec.title,
                &spec.artist,
                &spec.album,
                spec.duration_secs,
                "",
                None,
                None,
            );
            if !res.selected.lines.is_empty() {
                res.selected.to_lrc_string()
            } else {
                String::new()
            }
        });

    let meta = TidalMetadata {
        title: spec.title.clone(),
        artist: spec.artist.clone(),
        album_artist: spec.artist.clone(),
        album: spec.album.clone(),
        track_number: spec.track_number.unwrap_or(0),
        track_total: 0,
        disc_number: 0,
        disc_total: 0,
        release_date: spec.year.clone().unwrap_or_default(),
        isrc: String::new(),
        copyright: String::new(),
        share_url: spec.source_url.clone().unwrap_or_default(),
        artwork_url: spec.cover_url.clone().unwrap_or_default(),
        lyrics,
    };

    let already_flac = raw_src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("flac"))
        .unwrap_or(false)
        && std::fs::File::open(raw_src)
            .and_then(|mut f| {
                use std::io::Read;
                let mut hdr = [0u8; 4];
                f.read_exact(&mut hdr)?;
                Ok(&hdr == b"fLaC")
            })
            .unwrap_or(false);

    let tmp_out = unique_sibling_temp(&dest, "flac_norm");
    let res = write_tagged_audio_with_ffmpeg(
        raw_src,
        &tmp_out,
        TidalOutFormat::Flac { audio_copy: already_flac },
        &meta,
        TidalReplayGain::default(),
        cover.as_ref(),
    );
    match res {
        Ok(()) => finalize_temp_file(&tmp_out, &dest).map(|()| dest),
        Err(_) if already_flac => {
            let _ = std::fs::remove_file(&tmp_out);
            write_tagged_audio_with_ffmpeg(
                raw_src,
                &tmp_out,
                TidalOutFormat::Flac { audio_copy: false },
                &meta,
                TidalReplayGain::default(),
                cover.as_ref(),
            )?;
            finalize_temp_file(&tmp_out, &dest).map(|()| dest)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_out);
            Err(format!("FFmpeg FLAC conversion failed: {e}"))
        }
    }
}

/// Zero-config TIDAL browser sign-on: detects the signed-in browser session on `tidal.com`
/// without requiring a developer Client ID or manual token copy/paste.
pub fn tidal_browser_sign_in_detect() -> Result<TidalNativeSession, String> {
    let cookie = crate::integrations::cookie_extract::extract_domain_cookie_header(&["tidal.com"])?;
    let resp = shared_agent()
        .get("https://listen.tidal.com/v1/sessions")
        .set("Cookie", &cookie)
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36")
        .call();
    if let Ok(r) = resp {
        if let Ok(val) = r.into_json::<Value>() {
            let uid_num = val.get("userId").and_then(|v| v.as_i64()).unwrap_or(0);
            if uid_num > 0 {
                let country = val.get("countryCode").and_then(|v| v.as_str()).unwrap_or("US").to_string();
                return Ok(TidalNativeSession {
                    access_token: format!("cookie::{cookie}"),
                    refresh_token: String::new(),
                    user_label: format!("TIDAL User #{uid_num} ({country})"),
                    country_code: country,
                    expires_epoch: 0,
                });
            }
        }
    }
    Err("No verified TIDAL user session found — sign in via the TIDAL browser window.".into())
}


/// Pure-Rust Base64 decoder (handles standard & URL-safe alphabets with optional whitespace/padding).
pub fn decode_base64_bytes(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TidalNativeManifest {
    Bts {
        urls: Vec<String>,
        mime_type: String,
        codecs: String,
    },
    DashXml {
        mpd_xml: String,
    },
}

/// Parses TIDAL's `/v1/tracks/{id}/playbackinfopostpaywall` JSON response into either a
/// direct BTS URL manifest (`application/vnd.tidal.bts`) or DASH MPD XML (`application/dash+xml`).
pub fn parse_tidal_playback_manifest(
    val: &Value,
) -> Result<(TidalNativeManifest, String, u32, Option<u8>, u32, TidalReplayGain), String> {
    let mime = val
        .get("manifestMimeType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let raw_b64 = val
        .get("manifest")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "TIDAL playbackinfo response missing manifest.".to_string())?;
    let decoded = decode_base64_bytes(raw_b64)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| "TIDAL playbackinfo manifest base64 decode failed.".to_string())?;

    let sample_rate = val.get("sampleRate").and_then(Value::as_u64).unwrap_or(0) as u32;
    let bit_depth = val.get("bitDepth").and_then(Value::as_u64).map(|b| b as u8);
    let rg = TidalReplayGain {
        track_gain: val.get("trackReplayGain").and_then(Value::as_f64),
        track_peak: val.get("trackPeakAmplitude").and_then(Value::as_f64),
        album_gain: val.get("albumReplayGain").and_then(Value::as_f64),
        album_peak: val.get("albumPeakAmplitude").and_then(Value::as_f64),
    };
    let aq = val.get("audioQuality").and_then(Value::as_str).unwrap_or("LOSSLESS");

    if mime.contains("vnd.tidal.bts") || decoded.trim_start().starts_with('{') {
        let j: Value = serde_json::from_str(&decoded)
            .map_err(|e| format!("Invalid TIDAL BTS manifest JSON: {e}"))?;
        let urls: Vec<String> = j
            .get("urls")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .filter(|u| u.starts_with("http"))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if urls.is_empty() {
            return Err("TIDAL BTS manifest contained no stream URLs.".into());
        }
        let mime_type = j.get("mimeType").and_then(Value::as_str).unwrap_or("audio/flac").to_string();
        let codecs = j.get("codecs").and_then(Value::as_str).unwrap_or("flac").to_string();
        let codec_out = if codecs.is_empty() {
            if mime_type.contains("flac") { "flac".into() } else { "mp4a.40.2".into() }
        } else {
            codecs.clone()
        };
        let bitrate = if is_lossless_codec(&codec_out) { 1411 } else { 320 };
        return Ok((
            TidalNativeManifest::Bts { urls, mime_type, codecs },
            codec_out,
            sample_rate,
            bit_depth,
            bitrate,
            rg,
        ));
    }

    if mime.contains("dash+xml") || decoded.contains("<MPD") {
        let codec_out = if decoded.to_ascii_lowercase().contains("flac") || aq.contains("LOSSLESS") {
            "flac".to_string()
        } else {
            "mp4a.40.2".to_string()
        };
        let bitrate = if is_lossless_codec(&codec_out) { 2116 } else { 320 };
        return Ok((
            TidalNativeManifest::DashXml { mpd_xml: decoded },
            codec_out,
            sample_rate,
            bit_depth,
            bitrate,
            rg,
        ));
    }

    Err(format!("Unsupported TIDAL manifest MIME type: {mime}"))
}

fn download_dash_segments_from_xml(mpd_xml: &str, out: &Path) -> Result<(), String> {
    let plan = plan_dash_download("", mpd_xml)?;
    let mut file = std::fs::File::create(out).map_err(|e| format!("cannot create DASH temp file: {e}"))?;
    let res = (|| {
        if let Some(init) = &plan.init_url {
            download_bytes_append(init, &mut file)?;
        }
        match &plan.media {
            DashMedia::List(urls) => {
                for u in urls {
                    download_bytes_append(u, &mut file)?;
                }
            }
            DashMedia::Template { template, start_number, count } => {
                for i in 0..*count {
                    download_bytes_append(&expand_number_template(template, start_number + i), &mut file)?;
                }
            }
        }
        Ok(())
    })();
    drop(file);
    if let Err(e) = res {
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    Ok(())
}

/// Returns TIDAL's audio quality ladder (`HI_RES_LOSSLESS` 24-bit -> `LOSSLESS` 16-bit only when `allow_lossy` is false).
pub fn tidal_quality_ladder(allow_lossy: bool) -> &'static [&'static str] {
    if allow_lossy {
        &["HI_RES_LOSSLESS", "LOSSLESS", "HIGH", "LOW"]
    } else {
        &["HI_RES_LOSSLESS", "LOSSLESS"]
    }
}

/// Resolves and downloads/streams a TIDAL track natively using the signed-in user's PKCE
/// Bearer access token (`api.tidal.com/v1/tracks/{id}/playbackinfopostpaywall`) — no external
/// Vercel add-on required! Automatically retries with `refresh_token` on HTTP 401.
#[allow(clippy::too_many_arguments)]
pub fn tidal_native_download_to(
    item: &TidalSearchItem,
    access_token: &str,
    refresh_token: &str,
    custom_client_id: &str,
    country_code: &str,
    dest_dir: &Path,
    allow_lossy: bool,
    finalize_to_flac: bool,
) -> Result<TidalDownloaded, String> {
    let mut tok = access_token.trim().to_string();
    if tok.is_empty() || tok.starts_with("cookie::") {
        return Err("TIDAL PKCE access token missing — sign in to TIDAL in Sources & Add-ons.".into());
    }
    let cc = if country_code.trim().is_empty() { "US" } else { country_code.trim() };
    let qualities: &[&str] = tidal_quality_ladder(allow_lossy);

    let mut refreshed_once = false;
    let mut last_err = String::new();
    let mut resolved: Option<(TidalNativeManifest, String, u32, Option<u8>, u32, TidalReplayGain)> = None;

    'outer: for &q in qualities {
        loop {
            let url = format!("https://api.tidal.com/v1/tracks/{}/playbackinfopostpaywall", item.opaque_id);
            let resp = shared_agent()
                .get(&url)
                .set("Authorization", &format!("Bearer {tok}"))
                .set("Accept", "application/json")
                .query("audioquality", q)
                .query("playbackmode", "STREAM")
                .query("assetpresentation", "FULL")
                .query("countryCode", cc)
                .call();
            match resp {
                Ok(r) => {
                    match r.into_json::<Value>().map_err(|e| e.to_string()).and_then(|v| parse_tidal_playback_manifest(&v)) {
                        Ok(parsed) => {
                            resolved = Some(parsed);
                            break 'outer;
                        }
                        Err(e) => {
                            last_err = e;
                            break;
                        }
                    }
                }
                Err(ureq::Error::Status(401, _)) if !refreshed_once && !refresh_token.trim().is_empty() => {
                    refreshed_once = true;
                    match tidal_refresh_access_token(custom_client_id, refresh_token) {
                        Ok(new_sess) => {
                            tok = new_sess.access_token;
                            continue;
                        }
                        Err(e) => {
                            last_err = format!("TIDAL session expired ({e})");
                            break 'outer;
                        }
                    }
                }
                Err(ureq::Error::Status(code, r)) => {
                    let body = r.into_string().unwrap_or_default();
                    last_err = format!("TIDAL playbackinfo HTTP {code} ({q}): {}", body.chars().take(160).collect::<String>());
                    break;
                }
                Err(e) => {
                    last_err = format!("TIDAL network error: {e}");
                    break;
                }
            }
        }
    }

    let (manifest, codec, sample_rate, bit_depth, bitrate_kbps, _rg) = resolved.ok_or_else(|| {
        if last_err.is_empty() {
            "TIDAL did not return a playable stream for this track.".to_string()
        } else {
            last_err
        }
    })?;

    std::fs::create_dir_all(dest_dir).map_err(|e| format!("Cannot create destination folder: {e}"))?;
    let stem = streaming_file_stem(&item.artist, &item.title, item.explicit);
    let lossless = is_lossless_codec(&codec);
    let raw_ext = if lossless { "flac" } else { "m4a" };
    let target_dest = if finalize_to_flac {
        dest_dir.join(format!("{stem}.flac"))
    } else {
        dest_dir.join(format!("tidal_{}.{raw_ext}", item.opaque_id))
    };

    if target_dest.is_file() && target_dest.metadata().map(|m| m.len() > 16_000).unwrap_or(false) {
        return Ok(TidalDownloaded {
            path: target_dest,
            codec,
            sample_rate,
            bit_depth,
            bitrate_kbps,
        });
    }

    let tmp_raw = unique_sibling_temp(&target_dest, "native_raw");
    match manifest {
        TidalNativeManifest::Bts { urls, .. } => {
            let mut ok = false;
            let mut fetch_err = String::new();
            for u in &urls {
                match shared_agent().get(u).set("User-Agent", "ReChord-PC/1.18").call() {
                    Ok(resp) => {
                        let mut reader = resp.into_reader();
                        if let Err(e) = std::fs::File::create(&tmp_raw).and_then(|mut f| std::io::copy(&mut reader, &mut f)) {
                            fetch_err = format!("Writing TIDAL stream failed: {e}");
                        } else {
                            ok = true;
                            break;
                        }
                    }
                    Err(e) => fetch_err = format!("TIDAL stream fetch failed: {e}"),
                }
            }
            if !ok {
                let _ = std::fs::remove_file(&tmp_raw);
                return Err(fetch_err);
            }
        }
        TidalNativeManifest::DashXml { mpd_xml } => {
            download_dash_segments_from_xml(&mpd_xml, &tmp_raw)?;
        }
    }

    let final_path = if finalize_to_flac {
        let spec = StreamingDownloadSpec {
            artist: item.artist.clone(),
            title: item.title.clone(),
            album: item.album.clone(),
            explicit: item.explicit,
            duration_secs: item.duration_secs,
            cover_url: item.artwork_url.clone(),
            lyrics_lrc: None,
            year: if item.release_date.is_empty() { None } else { Some(item.release_date.clone()) },
            track_number: if item.track_number > 0 { Some(item.track_number) } else { None },
            source_url: if item.share_url.is_empty() { None } else { Some(item.share_url.clone()) },
        };
        let res = finalize_streaming_download_to_flac(&tmp_raw, dest_dir, &spec);
        let _ = std::fs::remove_file(&tmp_raw);
        res?
    } else if lossless {
        // For DASH FLAC-in-MP4 containers, unwrap to native `.flac` when ffmpeg is available;
        // if ffmpeg is absent on the user's machine, save as `.m4a` so Symphonia's ISO-MP4 + FLAC
        // demuxer still plays the lossless stream seamlessly!
        let mut hdr = [0u8; 16];
        let n_hdr = std::fs::File::open(&tmp_raw)
            .and_then(|mut f| f.read(&mut hdr))
            .unwrap_or(0);
        let is_raw_flac = n_hdr >= 4 && &hdr[..4] == b"fLaC";
        if is_raw_flac {
            finalize_temp_file(&tmp_raw, &target_dest)?;
            target_dest
        } else {
            let tmp_flac = unique_sibling_temp(&target_dest, "unwrapped");
            if extract_flac_with_ffmpeg(&tmp_raw, &tmp_flac, &codec).is_ok() {
                let _ = std::fs::remove_file(&tmp_raw);
                finalize_temp_file(&tmp_flac, &target_dest)?;
                target_dest
            } else {
                let _ = std::fs::remove_file(&tmp_flac);
                let fallback_ext = crate::integrations::youtube_music::sniff_audio_ext(&hdr[..n_hdr], "m4a");
                let fallback_dest = dest_dir.join(format!("tidal_{}.{fallback_ext}", item.opaque_id));
                finalize_temp_file(&tmp_raw, &fallback_dest)?;
                fallback_dest
            }
        }
    } else {
        // For lossy M4A/DASH streams, remux with faststart when ffmpeg is present so Symphonia seeks cleanly.
        let tmp_remux = unique_sibling_temp(&target_dest, "remux").with_extension("m4a");
        let remux_ok = hidden_command("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&tmp_raw)
            .args(["-map", "0:a:0", "-c:a", "copy", "-movflags", "+faststart", "-f", "mp4"])
            .arg(&tmp_remux)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success() && tmp_remux.metadata().map(|m| m.len() > 4096).unwrap_or(false))
            .unwrap_or(false);
        if remux_ok {
            let _ = std::fs::remove_file(&tmp_raw);
            finalize_temp_file(&tmp_remux, &target_dest)?;
        } else {
            let _ = std::fs::remove_file(&tmp_remux);
            finalize_temp_file(&tmp_raw, &target_dest)?;
        }
        target_dest
    };

    Ok(TidalDownloaded {
        path: final_path,
        codec,
        sample_rate,
        bit_depth,
        bitrate_kbps,
    })
}
