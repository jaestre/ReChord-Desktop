//! Native YouTube Music InnerTube (`WEB_REMIX`) client (v1.01 — Goal 10 Music Video Optimization).
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use crate::integrations::streaming::{normalize_search_tokens, search_match_score};
use crate::library::{MediaKind, TrackEntry};
use crate::platform::process_utils::hidden_command;
use crate::storage::persistence::data_root_dir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YtmSearchItem {
    pub video_id: String, pub title: String, pub artist: String, pub album: String,
    pub duration_str: String, pub duration_secs: f64, pub thumbnail_url: Option<String>, pub is_video: bool,
}

impl YtmSearchItem {
    pub fn to_track_entry(&self, cached_audio_path: Option<PathBuf>, source_label: &str) -> TrackEntry {
        let id = if self.is_video { format!("video::{}", self.video_id) } else { format!("ytm::{}", self.video_id) };
        let probed = cached_audio_path.as_deref().filter(|p| p.exists()).map(|p| crate::library::probe_audio_file(p, &id));
        let format = if self.is_video { "MP4".into() } else {
            probed.as_ref().map(|p| p.format.clone()).filter(|f| !f.is_empty()).unwrap_or_else(|| {
                cached_audio_path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str()).map(|e| e.to_ascii_uppercase()).unwrap_or_else(|| "STREAM".into())
            })
        };
        TrackEntry {
            id, title: self.title.clone(), artist: self.artist.clone(), album: self.album.clone(),
            genre: if self.is_video { "Music Video".into() } else { String::new() },
            year: None, track_number: None,
            duration_secs: if self.duration_secs > 0.0 { self.duration_secs } else { probed.as_ref().map(|p| p.duration_secs).unwrap_or(0.0) },
            format, sample_rate: probed.as_ref().map(|p| p.sample_rate).unwrap_or(0),
            bit_depth: probed.as_ref().and_then(|p| p.bit_depth),
            bitrate_kbps: probed.as_ref().map(|p| p.bitrate_kbps).unwrap_or(0),
            channels: probed.as_ref().map(|p| p.channels).filter(|&c| c > 0).unwrap_or(2),
            media_kind: if self.is_video { MediaKind::Video } else { MediaKind::Audio },
            video_width: if self.is_video { 1920 } else { 0 }, video_height: if self.is_video { 1080 } else { 0 },
            video_fps: if self.is_video { 30.0 } else { 0.0 }, video_is_hdr: false,
            file_path: cached_audio_path.map(|p| p.to_string_lossy().to_string()),
            stream_url: None, youtube_video_id: Some(self.video_id.clone()), source_label: source_label.to_string(),
            favorite: false, star_rating: 0, play_count: 0, last_played_epoch_secs: 0, added_epoch_secs: 0,
            cover_url: self.thumbnail_url.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SearchCacheEntry { epoch_secs: u64, items: Vec<YtmSearchItem> }

fn memory_search_cache() -> &'static RwLock<HashMap<String, SearchCacheEntry>> {
    static CACHE: OnceLock<RwLock<HashMap<String, SearchCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn now_secs() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// Keeps only the cookies YouTube Music needs for authenticated innertube
/// calls. Browser exports can carry hundreds of kilobytes of unrelated
/// cookies, and servers abort the connection when the header is that large.
fn essential_ytm_cookies(cookie_header: &str) -> String {
    // Drop session-token and analytics noise, which is most of the bulk in a
    // browser export; keep everything else that might matter for auth.
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for part in cookie_header.split(';') {
        let part = part.trim();
        let Some((k, v)) = part.split_once('=') else { continue };
        let k = k.trim();
        let noisy = k.starts_with("ST-")
            || k.starts_with("_ga")
            || k.starts_with("__utm")
            || k.starts_with("_gid")
            || k.starts_with("_gat")
            || k.starts_with("_gcl")
            || k == "SMSV"
            || v.len() > 4000;
        if noisy || !seen.insert(k.to_string()) { continue; }
        out.push(part.to_string());
    }
    out.join("; ")
}

fn read_cached_search(key: &str, max_age_secs: u64) -> Option<Vec<YtmSearchItem>> {
    let now = now_secs();
    if let Ok(guard) = memory_search_cache().read() {
        if let Some(ent) = guard.get(key) {
            if now.saturating_sub(ent.epoch_secs) <= max_age_secs && !ent.items.is_empty() { return Some(ent.items.clone()); }
        }
    }
    let disk_path = data_root_dir().join("cache").join("ytm_search_cache.json");
    let raw = std::fs::read_to_string(&disk_path).ok()?;
    let map: HashMap<String, SearchCacheEntry> = serde_json::from_str(&raw).ok()?;
    let ent = map.get(key)?;
    if now.saturating_sub(ent.epoch_secs) <= max_age_secs && !ent.items.is_empty() {
        if let Ok(mut guard) = memory_search_cache().write() { guard.insert(key.to_string(), ent.clone()); }
        return Some(ent.items.clone());
    }
    None
}

fn write_cached_search(key: &str, items: &[YtmSearchItem]) {
    if items.is_empty() { return; }
    let ent = SearchCacheEntry { epoch_secs: now_secs(), items: items.to_vec() };
    if let Ok(mut guard) = memory_search_cache().write() {
        if guard.len() > 256 { guard.clear(); }
        guard.insert(key.to_string(), ent.clone());
    }
    let disk_path = data_root_dir().join("cache").join("ytm_search_cache.json");
    let mut disk_map: HashMap<String, SearchCacheEntry> = std::fs::read_to_string(&disk_path).ok().and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default();
    if disk_map.len() > 256 { disk_map.clear(); }
    disk_map.insert(key.to_string(), ent);
    if let Ok(json) = serde_json::to_string(&disk_map) { let _ = std::fs::write(disk_path, json); }
}

pub fn sha1_hex(input: &[u8]) -> String {
    let (mut h0, mut h1, mut h2, mut h3, mut h4): (u32, u32, u32, u32, u32) = (0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0);
    let bit_len = (input.len() as u64) * 8;
    let mut msg = input.to_vec(); msg.push(0x80);
    while (msg.len() % 64) != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i { 0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999), 20..=39 => (b ^ c ^ d, 0x6ED9_EBA1), 40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC), _ => (b ^ c ^ d, 0xCA62_C1D6) };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = temp;
        }
        h0 = h0.wrapping_add(a); h1 = h1.wrapping_add(b); h2 = h2.wrapping_add(c); h3 = h3.wrapping_add(d); h4 = h4.wrapping_add(e);
    }
    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

pub const WEB_REMIX_CLIENT_VERSION: &str = "1.20250101.01.00";
pub const WEB_REMIX_CLIENT_ID: &str = "67";

fn ytm_visitor_data_slot() -> &'static RwLock<Option<String>> {
    static VISITOR: OnceLock<RwLock<Option<String>>> = OnceLock::new();
    VISITOR.get_or_init(|| RwLock::new(None))
}

/// Clears cached InnerTube `visitorData` whenever the linked YouTube Music account changes.
pub fn reset_ytm_visitor_data() {
    if let Ok(mut slot) = ytm_visitor_data_slot().write() {
        *slot = None;
    }
}

pub fn build_sapisidhash_header(cookie_header: &str, origin: &str) -> Option<String> {
    // Match ReChord Android `Innertube.kt` (`SAPISID_NAMES`): check `__Secure-3PAPISID`,
    // `SAPISID`, AND `__Secure-1PAPISID` so modern Chrome/Edge cookie jars without legacy
    // `SAPISID` still sign authenticated `FEmusic_home` requests properly!
    let (mut sapisid, mut secure_3p, mut secure_1p): (Option<&str>, Option<&str>, Option<&str>) =
        (None, None, None);
    for part in cookie_header.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            let (key, val) = (k.trim(), v.trim());
            if val.is_empty() {
                continue;
            }
            if key == "__Secure-3PAPISID" {
                secure_3p = Some(val);
            } else if key == "SAPISID" {
                sapisid = Some(val);
            } else if key == "__Secure-1PAPISID" {
                secure_1p = Some(val);
            }
        }
    }
    let sid = secure_3p.or(sapisid).or(secure_1p)?;
    let ts = now_secs();
    let hash = sha1_hex(format!("{ts} {sid} {origin}").as_bytes());
    Some(format!("SAPISIDHASH {ts}_{hash}"))
}

fn ytm_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(10))
            .build()
    })
}

fn ytm_context() -> Value {
    let visitor = ytm_visitor_data_slot()
        .read()
        .ok()
        .and_then(|g| g.clone());
    let mut client = serde_json::Map::new();
    client.insert("clientName".into(), Value::String("WEB_REMIX".into()));
    client.insert("clientVersion".into(), Value::String(WEB_REMIX_CLIENT_VERSION.into()));
    client.insert("hl".into(), Value::String("en".into()));
    client.insert("gl".into(), Value::String("US".into()));
    if let Some(v) = visitor {
        if !v.is_empty() {
            client.insert("visitorData".into(), Value::String(v));
        }
    }
    json!({
        "client": Value::Object(client),
        "user": { "lockedSafetyMode": false },
        "request": { "useSsl": true }
    })
}

/// v1.08b: the signed-in YouTube Music account avatar, for the profile chip.
pub fn fetch_ytm_avatar_url(cookie_header: &str) -> Option<String> {
    if cookie_header.trim().is_empty() { return None; }
    let body = json!({
        "context": ytm_context(),
        "accountMenuRequest": { "isAccountMenuOpened": true }
    });
    let json = match post_innertube(
        "https://music.youtube.com/youtubei/v1/account/account_menu?prettyPrint=false",
        body,
        cookie_header,
    ) {
        Ok(j) => j,
        Err(e) => {
            let _ = std::fs::write(
                "C:\\Users\\JAESTER\\AppData\\Local\\Temp\\opencode\\avatar_api_debug.txt",
                format!("account_menu error: {e}\n"),
            );
            return None;
        }
    };
    fn find_thumb(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(thumbs) = map.get("thumbnails").and_then(|t| t.as_array()) {
                    if let Some(url) = thumbs.first().and_then(|t| t.get("url")).and_then(|u| u.as_str()) {
                        if url.starts_with("http") { return Some(url.to_string()); }
                    }
                }
                for val in map.values() {
                    if let Some(found) = find_thumb(val) { return Some(found); }
                }
                None
            }
            Value::Array(items) => {
                for item in items { if let Some(found) = find_thumb(item) { return Some(found); } }
                None
            }
            _ => None,
        }
    }
    let thumb = find_thumb(&json);
    thumb
}
/// Downloads raw image bytes for an avatar URL using the app's HTTP agent.
pub fn fetch_image_bytes(url: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let response = ytm_agent().get(url).call().ok()?;
    let mut reader = response.into_reader();
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).ok()?;
    if bytes.is_empty() { None } else { Some(bytes) }
}

fn post_innertube(endpoint: &str, body: Value, cookie_header: &str) -> Result<Value, String> {
    let origin = "https://music.youtube.com";
    let mut req = ytm_agent()
        .post(endpoint)
        .set("Content-Type", "application/json")
        .set("Accept-Language", "en-US,en;q=0.9")
        .set("Origin", origin)
        .set("X-Origin", origin)
        .set("Referer", "https://music.youtube.com/")
        .set("X-YouTube-Client-Name", WEB_REMIX_CLIENT_ID)
        .set("X-YouTube-Client-Version", WEB_REMIX_CLIENT_VERSION)
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        );

    if let Some(vis) = ytm_visitor_data_slot().read().ok().and_then(|g| g.clone()) {
        if !vis.is_empty() {
            req = req.set("X-Goog-Visitor-Id", &vis);
        }
    }
    if !cookie_header.trim().is_empty() {
        let cleaned = essential_ytm_cookies(cookie_header);
        req = req
            .set("Cookie", cleaned.as_str())
            .set("X-Goog-AuthUser", "0");
        if let Some(auth) = build_sapisidhash_header(&cleaned, origin) {
            req = req.set("Authorization", &auth);
        }
    }
    let resp_json: Value = req
        .send_json(body)
        .map_err(|e| format!("YTM request failed: {e}"))?
        .into_json()
        .map_err(|e| format!("YTM JSON parse failed: {e}"))?;

    // Persist session `visitorData` if we don't have one yet (matches Android `Innertube.kt:1360-1362`)
    let need_vis = ytm_visitor_data_slot()
        .read()
        .map(|g| g.is_none())
        .unwrap_or(false);
    if need_vis {
        if let Some(vd) = resp_json
            .pointer("/responseContext/visitorData")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            if let Ok(mut slot) = ytm_visitor_data_slot().write() {
                if slot.is_none() {
                    *slot = Some(vd.to_string());
                }
            }
        }
    }
    Ok(resp_json)
}

pub fn search_youtube_music_songs(query: &str, cookie_header: &str) -> Result<Vec<YtmSearchItem>, String> {
    let q = query.trim();
    if q.is_empty() { return Ok(Vec::new()); }
    let cache_key = format!("songs::{}", q.to_ascii_lowercase());
    if let Some(cached) = read_cached_search(&cache_key, 900) { return Ok(cached); }
    let body = json!({ "context": ytm_context(), "query": q, "params": "EgWKAQIIAWoMEAMQBBAJEAoQBRAV" });
    let json = post_innertube("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", body.clone(), cookie_header)
        .or_else(|e| if !cookie_header.trim().is_empty() { post_innertube("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", body, "") } else { Err(e) })?;
    let mut results = Vec::new();
    collect_music_renderers(&json, &mut results, false);
    results.sort_by(|a, b| search_match_score(q, &b.title, &b.artist).cmp(&search_match_score(q, &a.title, &a.artist)));
    let best = results.iter().map(|it| search_match_score(q, &it.title, &it.artist)).max().unwrap_or(0);
    if best >= 40 {
        let cutoff = best - 25;
        let q_tokens: HashSet<String> = normalize_search_tokens(q).into_iter().collect();
        results.retain(|it| {
            if search_match_score(q, &it.title, &it.artist) >= cutoff { return true; }
            let core = it.title.split(" (").next().unwrap_or(&it.title).split(" -").next().unwrap_or(&it.title);
            let mut covered: HashSet<String> = normalize_search_tokens(core).into_iter().collect();
            covered.extend(normalize_search_tokens(&it.artist));
            q_tokens.iter().all(|t| covered.contains(t))
        });
    }
    write_cached_search(&cache_key, &results);
    Ok(results)
}

/// v1.06.02: the artist's YouTube Music photo, for artist-page avatars.
/// Searches YTM, reads the artist card(s) and returns the thumbnail URL when
/// the card really is this artist (token-subset match on the card title).
pub fn search_youtube_music_artist_photo(artist: &str, cookie_header: &str) -> Option<String> {
    let q = artist.trim();
    if q.is_empty() { return None; }
    let body = json!({ "context": ytm_context(), "query": q });
    let json = post_innertube("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", body.clone(), cookie_header)
        .or_else(|_| if !cookie_header.trim().is_empty() { post_innertube("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", body, "") } else { Err("no cookie".to_string()) })
        .ok()?;
    let mut cards: Vec<(String, String)> = Vec::new();
    collect_artist_cards(&json, &mut cards);
    let q_norm = normalize_search_tokens(q);
    let mut best: Option<(usize, String)> = None;
    for (title, thumb) in cards {
        let t = normalize_search_tokens(&title);
        let score = if t == q_norm { 100 } else if !q_norm.is_empty() && q_norm.iter().all(|tok| t.contains(tok)) { 60 } else { 0 };
        if score > 0 && best.as_ref().map(|(bs, _)| score > *bs).unwrap_or(true) { best = Some((score, thumb)); }
    }
    best.map(|(_, thumb)| thumb)
}

/// Recursively pulls (artist name, thumbnail) pairs out of a YTM search page.
fn collect_artist_cards(v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(map) => {
            if let Some(card) = map.get("musicCardShelfRenderer") {
                let title = card.pointer("/title/runs/0/text").and_then(|t| t.as_str()).unwrap_or("");
                let thumb = card.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                    .and_then(|t| t.as_array()).and_then(|a| a.last())
                    .and_then(|t| t.get("url")).and_then(|u| u.as_str()).unwrap_or("");
                if !title.is_empty() && !thumb.is_empty() { out.push((title.to_string(), thumb.to_string())); }
            }
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                let title = item.pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/text").and_then(|t| t.as_str()).unwrap_or("");
                let sub = item.pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text/runs/0/text").and_then(|t| t.as_str()).unwrap_or("");
                let thumb = item.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                    .and_then(|t| t.as_array()).and_then(|a| a.last())
                    .and_then(|t| t.get("url")).and_then(|u| u.as_str()).unwrap_or("");
                if !title.is_empty() && !thumb.is_empty() && sub.to_lowercase().contains("artist") {
                    out.push((title.to_string(), thumb.to_string()));
                }
            }
            for v in map.values() { collect_artist_cards(v, out); }
        }
        Value::Array(arr) => for v in arr { collect_artist_cards(v, out); },
        _ => {}
    }
}

pub fn search_youtube_music_videos(query: &str, cookie_header: &str) -> Result<Vec<YtmSearchItem>, String> {
    let q = query.trim();
    if q.is_empty() { return Ok(Vec::new()); }
    let cache_key = format!("videos::{}", q.to_ascii_lowercase());
    if let Some(cached) = read_cached_search(&cache_key, 1800) { return Ok(cached); }
    let mv_body = json!({ "context": ytm_context(), "query": q, "params": "EgWKAQIQAWoMEAMQBBAJEAoQBRAV" });
    let mut items = Vec::new();
    if let Ok(json) = post_innertube("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", mv_body.clone(), cookie_header)
        .or_else(|e| if !cookie_header.trim().is_empty() { post_innertube("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", mv_body, "") } else { Err(e) }) {
        collect_music_renderers(&json, &mut items, true);
        for it in &mut items {
            it.is_video = true;
            if it.album.is_empty() || it.album == "YouTube Music" { it.album = "YouTube Music Video".into(); }
            if it.thumbnail_url.is_none() && !it.video_id.is_empty() { it.thumbnail_url = Some(format!("https://i.ytimg.com/vi/{}/maxresdefault.jpg", it.video_id)); }
        }
    }
    if items.is_empty() {
        let out = hidden_command("yt-dlp")
            .args(["--flat-playlist", "--no-warnings", "--print", "%(id)s\t%(title)s\t%(uploader)s\t%(duration)s", &format!("ytsearch12:{q} official music video")])
            .output()
            .map_err(|e| format!("Could not launch yt-dlp for video search ({e})."))?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                if parts.len() < 2 || parts[0].trim().is_empty() { continue; }
                let dur = parts.get(3).and_then(|d| d.trim().parse::<f64>().ok()).unwrap_or(0.0);
                items.push(YtmSearchItem { video_id: parts[0].trim().to_string(), title: parts[1].trim().to_string(), artist: parts.get(2).map(|a| a.trim()).filter(|a| !a.is_empty()).unwrap_or("YouTube").to_string(), album: "YouTube Video".into(), duration_str: format!("{}:{:02}", (dur as u64) / 60, (dur as u64) % 60), duration_secs: dur, thumbnail_url: Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", parts[0].trim())), is_video: true });
            }
        }
    }
    items.sort_by(|a, b| search_match_score(q, &b.title, &b.artist).cmp(&search_match_score(q, &a.title, &a.artist)));
    write_cached_search(&cache_key, &items);
    Ok(items)
}

pub fn fetch_browse_shelf(browse_id: &str, cookie_header: &str) -> Result<Vec<YtmSearchItem>, String> {
    let body = json!({ "context": ytm_context(), "browseId": browse_id });
    let val = post_innertube("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false", body.clone(), cookie_header)
        .or_else(|e| if !cookie_header.trim().is_empty() { post_innertube("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false", body, "") } else { Err(e) })?;
    let mut items = Vec::new();
    collect_two_row_renderers(&val, &mut items);
    collect_music_renderers(&val, &mut items, false);
    Ok(items)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YtmShelfLayout {
    #[default]
    Card,
    List4Row,
    VideoWide,
}

#[derive(Debug, Clone, Default)]
pub struct YtmHomeSection {
    pub title: String,
    pub strapline: String,
    pub layout: YtmShelfLayout,
    pub items: Vec<YtmSearchItem>,
}

pub fn extract_innertube_continuation(root: &Value) -> Option<String> {
    match root {
        Value::Object(map) => {
            if let Some(cir) = map.get("continuationItemRenderer") {
                if let Some(tok) = cir
                    .pointer("/continuationEndpoint/continuationCommand/token")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Some(tok.to_string());
                }
                if let Some(cmds) = cir
                    .pointer("/continuationEndpoint/commandExecutorCommand/commands")
                    .and_then(|v| v.as_array())
                {
                    for cmd in cmds {
                        if let Some(tok) = cmd
                            .pointer("/continuationCommand/token")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                        {
                            return Some(tok.to_string());
                        }
                    }
                }
            }
            if let Some(ncd) = map.get("nextContinuationData") {
                if let Some(tok) = ncd
                    .get("continuation")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Some(tok.to_string());
                }
            }
            for val in map.values() {
                if let Some(found) = extract_innertube_continuation(val) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(extract_innertube_continuation),
        _ => None,
    }
}

pub fn parse_ytm_home_page_json(root: &Value) -> (Vec<YtmHomeSection>, Option<String>) {
    let mut sections = Vec::new();
    collect_home_shelves(root, &mut sections);
    (sections, extract_innertube_continuation(root))
}

pub fn fetch_ytm_home_sections(cookie_header: &str) -> Result<Vec<YtmHomeSection>, String> {
    let url = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";
    let body = json!({ "context": ytm_context(), "browseId": "FEmusic_home" });
    let (first_val, eff_cookie) = match post_innertube(url, body.clone(), cookie_header) {
        Ok(v) => (v, cookie_header),
        Err(e) if !cookie_header.trim().is_empty() => (post_innertube(url, body, "")?, ""),
        Err(e) => return Err(e),
    };

    let (mut sections, mut next_tok) = parse_ytm_home_page_json(&first_val);
    let mut visited_tokens: HashSet<String> = HashSet::new();

    for _ in 0..4 {
        let Some(tok) = next_tok.take() else { break };
        if !visited_tokens.insert(tok.clone()) {
            break;
        }
        let enc_tok = crate::addons::url_encode_simple(&tok);
        let cont_url = format!(
            "https://music.youtube.com/youtubei/v1/browse?ctoken={enc_tok}&continuation={enc_tok}&type=next&prettyPrint=false"
        );
        let cont_body = json!({ "context": ytm_context(), "continuation": tok });
        let Ok(cont_val) = post_innertube(&cont_url, cont_body, eff_cookie) else {
            break;
        };
        let (more_shelves, tok2) = parse_ytm_home_page_json(&cont_val);
        if more_shelves.is_empty() && tok2.is_none() {
            break;
        }
        sections.extend(more_shelves);
        next_tok = tok2;
    }

    let has_new_rel = sections
        .iter()
        .any(|s| s.title.to_ascii_lowercase().contains("new release"));
    if !has_new_rel {
        if let Ok(nr_items) = fetch_new_releases(eff_cookie) {
            if !nr_items.is_empty() {
                sections.push(YtmHomeSection {
                    title: "New releases".into(),
                    strapline: String::new(),
                    layout: YtmShelfLayout::Card,
                    items: nr_items,
                });
            }
        }
    }

    let mut merged: Vec<YtmHomeSection> = Vec::new();
    for mut sec in sections {
        if sec.items.is_empty() {
            continue;
        }
        sec.items.truncate(24);
        if let Some(ex) = merged
            .iter_mut()
            .find(|e| e.title.eq_ignore_ascii_case(&sec.title))
        {
            for it in sec.items {
                if !ex
                    .items
                    .iter()
                    .any(|x| x.video_id == it.video_id && x.title == it.title)
                {
                    ex.items.push(it);
                }
            }
            ex.items.truncate(24);
        } else {
            merged.push(sec);
        }
    }
    Ok(merged)
}

fn join_runs_text(runs_opt: Option<&Value>) -> String {
    runs_opt
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                .collect::<String>()
        })
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn collect_home_shelves(v: &Value, out: &mut Vec<YtmHomeSection>) {
    match v {
        Value::Object(map) => {
            if let Some(shelf) = map.get("musicCarouselShelfRenderer") {
                let hdr = shelf.pointer("/header/musicCarouselShelfBasicHeaderRenderer");
                let title = hdr
                    .and_then(|h| {
                        let r = join_runs_text(h.pointer("/title/runs"));
                        if !r.is_empty() {
                            Some(r)
                        } else {
                            h.pointer("/title/simpleText")
                                .and_then(|t| t.as_str())
                                .map(str::to_string)
                        }
                    })
                    .unwrap_or_default();
                let strapline = hdr
                    .map(|h| join_runs_text(h.pointer("/strapline/runs")))
                    .unwrap_or_default();

                if !title.is_empty() {
                    let mut two_row_items = Vec::new();
                    let mut list_items = Vec::new();
                    let tl = title.to_ascii_lowercase();
                    let force_vid = tl.contains("video") || tl.contains("listen together");
                    collect_two_row_renderers(shelf, &mut two_row_items);
                    collect_music_renderers(shelf, &mut list_items, force_vid);

                    let from_list = two_row_items.is_empty() && !list_items.is_empty();
                    let mut items = two_row_items;
                    for li in list_items {
                        if !items.iter().any(|x| x.video_id == li.video_id) {
                            items.push(li);
                        }
                    }
                    if force_vid {
                        for it in &mut items {
                            it.is_video = true;
                        }
                    }
                    if !items.is_empty() {
                        let vid_cnt = items.iter().filter(|i| i.is_video).count();
                        let layout = if from_list
                            || tl.contains("song mixes")
                            || tl.contains("quick picks")
                            || tl == "songs"
                        {
                            YtmShelfLayout::List4Row
                        } else if force_vid
                            || strapline.to_ascii_lowercase().contains("station")
                            || (items.len() >= 2 && vid_cnt * 2 >= items.len())
                        {
                            YtmShelfLayout::VideoWide
                        } else {
                            YtmShelfLayout::Card
                        };
                        out.push(YtmHomeSection {
                            title,
                            strapline,
                            layout,
                            items,
                        });
                    }
                }
                return;
            }
            if let Some(shelf) = map.get("musicShelfRenderer") {
                let r = join_runs_text(shelf.pointer("/title/runs"));
                let title = if !r.is_empty() {
                    r
                } else {
                    shelf
                        .pointer("/title/simpleText")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .to_string()
                };
                if !title.is_empty() {
                    let mut items = Vec::new();
                    collect_music_renderers(shelf, &mut items, false);
                    collect_two_row_renderers(shelf, &mut items);
                    if !items.is_empty() {
                        out.push(YtmHomeSection {
                            title,
                            strapline: String::new(),
                            layout: YtmShelfLayout::List4Row,
                            items,
                        });
                    }
                }
                return;
            }
            for val in map.values() {
                collect_home_shelves(val, out);
            }
        }
        Value::Array(arr) => {
            for val in arr {
                collect_home_shelves(val, out);
            }
        }
        _ => {}
    }
}

pub fn resolve_ytm_collection_tracks(
    video_id_token: &str,
    title: &str,
    artist: &str,
    cookie_header: &str,
) -> Vec<YtmSearchItem> {
    if let Some(pid) = video_id_token.strip_prefix("playlist:") {
        let pid_clean = pid.strip_prefix("VL").unwrap_or(pid);
        if let Ok(val) = post_innertube(
            "https://music.youtube.com/youtubei/v1/next?prettyPrint=false",
            json!({
                "context": ytm_context(),
                "playlistId": pid_clean,
                "isAudioOnly": true,
                "enablePersistentPlaylistPanel": true
            }),
            cookie_header,
        ) {
            let mut items = Vec::new();
            collect_playlist_panel_renderers(&val, &mut items, false);
            collect_music_renderers(&val, &mut items, false);
            if !items.is_empty() {
                return items;
            }
        }
        let browse_id = if pid.starts_with("VL") { pid.to_string() } else { format!("VL{pid}") };
        if let Ok(items) = fetch_browse_shelf(&browse_id, cookie_header) {
            let playable: Vec<YtmSearchItem> = items
                .into_iter()
                .filter(|i| !i.video_id.starts_with("browse:") && !i.video_id.starts_with("playlist:"))
                .collect();
            if !playable.is_empty() {
                return playable;
            }
        }
    } else if let Some(bid) = video_id_token.strip_prefix("browse:") {
        if (bid.starts_with("MPRE") || bid.starts_with("VL") || bid.starts_with("FEmusic"))
            && !bid.contains(' ')
        {
            if let Ok(val) = post_innertube(
                "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false",
                json!({ "context": ytm_context(), "browseId": bid }),
                cookie_header,
            ) {
                let mut items = Vec::new();
                collect_music_renderers(&val, &mut items, false);
                collect_playlist_panel_renderers(&val, &mut items, false);
                for it in &mut items {
                    if it.artist == "YouTube Music" && !artist.trim().is_empty() {
                        it.artist = artist.to_string();
                    }
                    if it.album == "YouTube Music" && !title.trim().is_empty() {
                        it.album = title.to_string();
                    }
                }
                if !items.is_empty() {
                    return items;
                }
            }
        }
    }

    let q = if !artist.trim().is_empty()
        && !artist.eq_ignore_ascii_case("YouTube Music")
        && !artist.starts_with("Mix")
    {
        format!("{title} {artist}")
    } else {
        title.to_string()
    };
    search_youtube_music_songs(&q, cookie_header).unwrap_or_default()
}

pub fn fetch_new_releases(cookie_header: &str) -> Result<Vec<YtmSearchItem>, String> {
    let items = fetch_browse_shelf("FEmusic_new_releases", cookie_header).unwrap_or_default();
    if !items.is_empty() { return Ok(items); }
    if !cookie_header.trim().is_empty() { let g = fetch_browse_shelf("FEmusic_new_releases", "").unwrap_or_default(); if !g.is_empty() { return Ok(g); } }
    search_youtube_music_songs("new music releases 2026 official", "")
}

pub fn fetch_home_feed(cookie_header: &str) -> Result<Vec<YtmSearchItem>, String> {
    for (bid, ck) in [("FEmusic_home", cookie_header), ("FEmusic_explore", cookie_header), ("FEmusic_new_releases", cookie_header), ("FEmusic_explore", ""), ("FEmusic_home", ""), ("FEmusic_new_releases", "")] {
        if let Ok(items) = fetch_browse_shelf(bid, ck) {
            let with_art: Vec<YtmSearchItem> = items.into_iter().filter(|it| it.thumbnail_url.is_some()).collect();
            if !with_art.is_empty() { return Ok(with_art); }
        }
    }
    search_youtube_music_songs("top global hits official", "")
}

pub fn fetch_related_songs_mode(video_id: &str, cookie_header: &str, video_mode: bool) -> Result<Vec<YtmSearchItem>, String> {
    let vid = video_id.trim();
    if vid.is_empty() { return Ok(Vec::new()); }
    let val = post_innertube("https://music.youtube.com/youtubei/v1/next?prettyPrint=false", json!({ "context": ytm_context(), "videoId": vid, "playlistId": format!("RDAMVM{vid}"), "isAudioOnly": !video_mode, "enablePersistentPlaylistPanel": true }), cookie_header)?;
    let mut items = Vec::new();
    collect_playlist_panel_renderers(&val, &mut items, video_mode);
    collect_music_renderers(&val, &mut items, video_mode);
    Ok(items)
}

pub fn fetch_related_songs(video_id: &str, cookie_header: &str) -> Result<Vec<YtmSearchItem>, String> { fetch_related_songs_mode(video_id, cookie_header, false) }

pub fn recommendation_items(seed_video_id: &str, seed_artist: &str, items: Vec<YtmSearchItem>) -> Vec<YtmSearchItem> {
    let seed_a = seed_artist.trim().to_ascii_lowercase();
    let (mut other, mut same) = (Vec::new(), Vec::new());
    for it in items {
        if !seed_video_id.is_empty() && it.video_id == seed_video_id { continue; }
        let ia = it.artist.trim().to_ascii_lowercase();
        if !seed_a.is_empty() && (ia == seed_a || ia.contains(&seed_a) || seed_a.contains(&ia)) { same.push(it); } else { other.push(it); }
    }
    other.extend(same); other
}

pub fn fetch_recommendation_items(seed_video_id: &str, seed_artist: &str, seed_title: &str, cookie_header: &str) -> Vec<YtmSearchItem> {
    let mut resolved_vid = seed_video_id.trim().to_string();
    if resolved_vid.is_empty() && !seed_title.trim().is_empty() {
        let q = format!("{} {}", seed_artist.trim(), seed_title.trim());
        let first = search_youtube_music_songs(&q, cookie_header).ok().filter(|v| !v.is_empty()).or_else(|| if !cookie_header.trim().is_empty() { search_youtube_music_songs(&q, "").ok() } else { None });
        if let Some(hit) = first.and_then(|v| v.into_iter().next()) { resolved_vid = hit.video_id; }
    }
    let mut raw = Vec::new();
    if !resolved_vid.is_empty() {
        raw = fetch_related_songs(&resolved_vid, cookie_header).unwrap_or_default();
        if raw.is_empty() && !cookie_header.trim().is_empty() { raw = fetch_related_songs(&resolved_vid, "").unwrap_or_default(); }
    }
    if raw.is_empty() {
        let fq = if !seed_artist.trim().is_empty() && seed_artist != "Unknown Artist" { format!("{} songs", seed_artist.trim()) } else { format!("{} mix", seed_title.trim()) };
        raw = search_youtube_music_songs(&fq, cookie_header).unwrap_or_default();
        if raw.is_empty() && !cookie_header.trim().is_empty() { raw = search_youtube_music_songs(&fq, "").unwrap_or_default(); }
    }
    let st_low = seed_title.trim().to_lowercase();
    let filtered: Vec<YtmSearchItem> = raw.into_iter().filter(|it| it.title.trim().to_lowercase() != st_low).collect();
    recommendation_items(&resolved_vid, seed_artist, filtered)
}

pub fn fetch_video_recommendation_items(seed_video_id: &str, seed_artist: &str, seed_title: &str, cookie_header: &str) -> Vec<YtmSearchItem> {
    let mut resolved_vid = seed_video_id.trim().to_string();
    if resolved_vid.is_empty() && !seed_title.trim().is_empty() {
        let q = format!("{} {}", seed_artist.trim(), seed_title.trim());
        if let Some(hit) = search_youtube_music_videos(&q, cookie_header).ok().and_then(|v| v.into_iter().next()) { resolved_vid = hit.video_id; }
    }
    let mut raw: Vec<YtmSearchItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if !resolved_vid.is_empty() {
        seen.insert(resolved_vid.clone());
        for mut it in fetch_related_songs_mode(&resolved_vid, cookie_header, true).unwrap_or_default() {
            if it.video_id.is_empty() || !seen.insert(it.video_id.clone()) { continue; }
            it.is_video = true;
            if it.album.is_empty() || it.album == "Up Next Radio" { it.album = "YouTube Music Video".into(); }
            if it.thumbnail_url.is_none() { it.thumbnail_url = Some(format!("https://i.ytimg.com/vi/{}/maxresdefault.jpg", it.video_id)); }
            raw.push(it);
        }
    }
    let mut queries = Vec::new();
    if !seed_artist.trim().is_empty() && seed_artist != "Unknown Artist" && seed_artist != "YouTube" { queries.push(format!("{} official music video", seed_artist.trim())); }
    if !seed_title.trim().is_empty() { queries.push(format!("{} music video mix", seed_title.trim())); }
    queries.push("official music video hits 2026".into());
    for fq in queries {
        if raw.len() >= 55 { break; }
        if let Ok(more) = search_youtube_music_videos(&fq, cookie_header) {
            for mut it in more {
                if it.video_id.is_empty() || !seen.insert(it.video_id.clone()) { continue; }
                it.is_video = true; raw.push(it);
                if raw.len() >= 55 { break; }
            }
        }
    }
    let st_low = seed_title.trim().to_lowercase();
    let filtered: Vec<YtmSearchItem> = raw.into_iter().filter(|it| it.title.trim().to_lowercase() != st_low).collect();
    recommendation_items(&resolved_vid, seed_artist, filtered)
}

fn collect_playlist_panel_renderers(val: &Value, out: &mut Vec<YtmSearchItem>, is_video: bool) {
    match val {
        Value::Object(m) => {
            if let Some(it) = m.get("playlistPanelVideoRenderer") {
                if let Some(p) = parse_panel_video_item(it, is_video) { if !out.iter().any(|x| x.video_id == p.video_id) { out.push(p); } }
            }
            for v in m.values() { collect_playlist_panel_renderers(v, out, is_video); }
        }
        Value::Array(a) => for v in a { collect_playlist_panel_renderers(v, out, is_video); },
        _ => {}
    }
}

fn parse_panel_video_item(item: &Value, is_video: bool) -> Option<YtmSearchItem> {
    let video_id = item.get("videoId")?.as_str()?.to_string();
    let title: String = item.pointer("/title/runs")?.as_array()?.iter().filter_map(|r| r.get("text").and_then(|t| t.as_str())).collect();
    if title.trim().is_empty() { return None; }
    let artist = item.pointer("/longBylineText/runs").or_else(|| item.pointer("/shortBylineText/runs")).and_then(|v| v.as_array()).and_then(|a| a.first()).and_then(|r| r.get("text")).and_then(|t| t.as_str()).unwrap_or("Recommended").to_string();
    let duration_str = item.pointer("/lengthText/runs/0/text").and_then(|t| t.as_str()).unwrap_or("3:30").to_string();
    let thumbnail_url = item.pointer("/thumbnail/thumbnails").and_then(|t| t.as_array()).and_then(|a| a.last()).and_then(|t| t.get("url")).and_then(|u| u.as_str()).map(|s| s.to_string());
    Some(YtmSearchItem { video_id, title, artist, album: if is_video { "YouTube Music Video".into() } else { "Up Next Radio".into() }, duration_secs: parse_mm_ss(&duration_str), duration_str, thumbnail_url, is_video })
}

fn collect_two_row_renderers(val: &Value, out: &mut Vec<YtmSearchItem>) {
    match val {
        Value::Object(m) => {
            if let Some(it) = m.get("musicTwoRowItemRenderer") {
                if let Some(p) = parse_two_row_item(it) { if !out.iter().any(|x| x.video_id == p.video_id && x.title == p.title) { out.push(p); } }
            }
            for v in m.values() { collect_two_row_renderers(v, out); }
        }
        Value::Array(a) => for v in a { collect_two_row_renderers(v, out); },
        _ => {}
    }
}

fn parse_two_row_item(item: &Value) -> Option<YtmSearchItem> {
    let title = join_runs_text(item.pointer("/title/runs"));
    if title.is_empty() {
        return None;
    }

    let direct_vid = item
        .pointer("/navigationEndpoint/watchEndpoint/videoId")
        .or_else(|| {
            item.pointer(
                "/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
            )
        })
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    let playlist_id = item
        .pointer("/navigationEndpoint/watchPlaylistEndpoint/playlistId")
        .or_else(|| {
            item.pointer(
                "/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchPlaylistEndpoint/playlistId",
            )
        })
        .or_else(|| item.pointer("/navigationEndpoint/watchEndpoint/playlistId"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    let browse_id = item
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    let resolved_id = if !direct_vid.is_empty() {
        direct_vid.to_string()
    } else if !playlist_id.is_empty() {
        format!("playlist:{playlist_id}")
    } else if !browse_id.is_empty() {
        format!("browse:{browse_id}")
    } else {
        format!("browse:{title}")
    };

    let subtitle_full = join_runs_text(item.pointer("/subtitle/runs"));
    let artist = if !subtitle_full.is_empty() {
        subtitle_full.clone()
    } else {
        "YouTube Music".to_string()
    };

    let aspect = item.get("aspectRatio").and_then(|v| v.as_str()).unwrap_or("");
    let mv_type = item
        .pointer("/navigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")
        .or_else(|| item.pointer("/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let thumbs = item
        .pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(|t| t.as_array());
    let wide_thumb = thumbs
        .and_then(|a| a.last())
        .map(|t| {
            let w = t.get("width").and_then(|v| v.as_u64()).unwrap_or(1);
            let h = t.get("height").and_then(|v| v.as_u64()).unwrap_or(1);
            w > h + h / 4
        })
        .unwrap_or(false);
    let is_video = aspect.contains("16_9")
        || aspect.contains("RECTANGLE")
        || mv_type.contains("OMV")
        || mv_type.contains("UGC")
        || wide_thumb
        || subtitle_full.to_ascii_lowercase().contains("views")
        || subtitle_full.to_ascii_lowercase().contains("watching");

    let thumbnail_url = thumbs
        .and_then(|a| a.last())
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .map(|s| s.to_string());

    Some(YtmSearchItem {
        video_id: resolved_id,
        title,
        artist,
        album: if is_video { "YouTube Video".into() } else { "Featured".into() },
        duration_str: "3:30".into(),
        duration_secs: 210.0,
        thumbnail_url,
        is_video,
    })
}

fn collect_music_renderers(val: &Value, out: &mut Vec<YtmSearchItem>, is_video: bool) {
    match val {
        Value::Object(m) => {
            if let Some(it) = m.get("musicResponsiveListItemRenderer") {
                if let Some(p) = parse_list_item(it, is_video) { if !out.iter().any(|x| x.video_id == p.video_id) { out.push(p); } }
            }
            for v in m.values() { collect_music_renderers(v, out, is_video); }
        }
        Value::Array(a) => for v in a { collect_music_renderers(v, out, is_video); },
        _ => {}
    }
}

fn parse_list_item(item: &Value, is_video: bool) -> Option<YtmSearchItem> {
    let video_id = item.pointer("/playlistItemData/videoId").or_else(|| item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId")).and_then(|v| v.as_str())?.to_string();
    let cols = item.get("flexColumns")?.as_array()?;
    let col0_text: String = cols.first()?.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")?.as_array()?.iter().filter_map(|r| r.get("text").and_then(|t| t.as_str())).collect();
    if col0_text.trim().is_empty() { return None; }
    let (mut artist, mut album, mut duration_str) = ("YouTube Music".to_string(), if is_video { "YouTube Music Video".to_string() } else { "YouTube Music".to_string() }, "3:00".to_string());
    if let Some(runs) = cols.get(1).and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")).and_then(|r| r.as_array()) {
        let parts: Vec<String> = runs.iter().filter_map(|r| r.get("text").and_then(|t| t.as_str())).map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != "•" && s != "·" && s != "Song" && s != "Video").collect();
        if let Some(f) = parts.first() { artist = f.clone(); }
        if parts.len() >= 2 {
            if let Some(last) = parts.last() {
                if last.contains(':') { duration_str = last.clone(); if parts.len() >= 3 { album = parts[1].clone(); } }
                else { album = parts[1].clone(); }
            }
        }
    }
    let thumbnail_url = item.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").and_then(|t| t.as_array()).and_then(|a| a.last()).and_then(|t| t.get("url")).and_then(|u| u.as_str()).map(|s| s.to_string());
    Some(YtmSearchItem { video_id, title: col0_text, artist, album, duration_secs: parse_mm_ss(&duration_str), duration_str, thumbnail_url, is_video })
}

fn parse_mm_ss(s: &str) -> f64 {
    let parts: Vec<f64> = s.split(':').filter_map(|p| p.trim().parse::<f64>().ok()).collect();
    match parts.as_slice() { [m, sec] => m * 60.0 + sec, [h, m, sec] => h * 3600.0 + m * 60.0 + sec, _ => 180.0 }
}

/// Direct, seekable video stream URL. FFmpeg reads it progressively, so
/// playback starts after a small buffer instead of waiting for the full MP4.
pub fn resolve_video_stream_url(video_id: &str, cap_720p: bool) -> Result<String, String> {
    let safe_id: String = video_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if safe_id.is_empty() { return Err("Invalid video ID.".into()); }
    let fmt = if cap_720p {
        "bv*[ext=mp4][height<=720]/b[ext=mp4][height<=720]/bv*[height<=720]+ba/b[height<=720]/b"
    } else {
        "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/b"
    };
    let out = hidden_command("yt-dlp")
        .args(["-g", "-f", fmt, "--no-playlist", "--no-warnings", &format!("https://www.youtube.com/watch?v={safe_id}")])
        .output()
        .map_err(|e| format!("Could not launch yt-dlp ({e})."))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stderr.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("").trim().to_string();
        return Err(if detail.is_empty() { "yt-dlp could not resolve a video URL.".into() } else { detail });
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find(|l| l.starts_with("http"))
        .map(|l| l.trim().to_string())
        .ok_or_else(|| "yt-dlp returned no video URL.".to_string())
}

pub fn download_video_mp4(video_id: &str, dest_dir: &Path, cap_720p: bool) -> Result<PathBuf, String> {
    // v1.04: serialize downloads so two workers never write the same MP4 at once.
    static VIDEO_DOWNLOAD_LOCK: Mutex<()> = Mutex::new(());
    let _dl_guard = VIDEO_DOWNLOAD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let safe_id: String = video_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if safe_id.is_empty() { return Err("Invalid video ID.".into()); }
    for ext in ["mp4", "webm", "mkv"] {
        let p = dest_dir.join(format!("{safe_id}.{ext}"));
        if p.exists() && p.metadata().map(|m| m.len() > 100_000).unwrap_or(false) { return Ok(p); }
    }
    let tpl = dest_dir.join(format!("{safe_id}.%(ext)s"));
    let status = hidden_command("yt-dlp")
        .args([
            "-f",
            // Progressive (single-request) streams first for the fastest start;
            // 720p by default to avoid pulling 1080p/4K/8K data.
            if cap_720p { "b[ext=mp4][height<=720]/bv*[ext=mp4][height<=720]+ba[ext=m4a]/b[height<=720]/b" }
            else { "b[ext=mp4]/bv*[ext=mp4]+ba[ext=m4a]/b" },
            "--concurrent-fragments", "8",
            "--merge-output-format", "mp4",
            "--no-playlist", "--no-warnings",
            "-o", tpl.to_str().unwrap_or("video.%(ext)s"),
            &format!("https://www.youtube.com/watch?v={video_id}"),
        ])
        .status()
        .map_err(|e| format!("Could not launch yt-dlp ({e})."))?;
    if !status.success() { return Err("yt-dlp failed to download the video.".into()); }
    for ext in ["mp4", "webm", "mkv"] { let p = dest_dir.join(format!("{safe_id}.{ext}")); if p.exists() { return Ok(p); } }
    Err("yt-dlp finished but no video file was found.".into())
}

/// v1.04: Pre-buffers a resolved video stream before playback starts.
///
/// Downloads the stream into `{id}.part.mp4` and returns that path as soon as
/// roughly `fraction` of the MP4 is on disk (or `max_wait` elapses), so ffmpeg
/// starts on a local file with a healthy head start instead of racing the
/// network. The remainder keeps downloading in the background; once complete
/// the file is promoted to `{id}.mp4` and `next_video_id` (if any) is
/// pre-downloaded - a fully buffered video always has its successor warmed up.
#[allow(clippy::too_many_arguments)]
pub fn prebuffer_video_stream(
    video_id: &str,
    stream_url: &str,
    dest_dir: &Path,
    fraction: f32,
    max_wait: Duration,
    next_video_id: Option<&str>,
    cap_720p: bool,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let safe_id: String = video_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if safe_id.is_empty() { return Err("Invalid video ID.".into()); }
    let final_path = dest_dir.join(format!("{safe_id}.mp4"));
    if final_path.exists() && final_path.metadata().map(|m| m.len() > 100_000).unwrap_or(false) {
        // Already fully buffered: warm the next video immediately.
        if let Some(next) = next_video_id {
            let (dir, next) = (dest_dir.to_path_buf(), next.to_string());
            std::thread::spawn(move || { let _ = download_video_mp4(&next, &dir, cap_720p); });
        }
        return Ok(final_path);
    }
    let part_path = dest_dir.join(format!("{safe_id}.part.mp4"));
    let total = Arc::new(AtomicU64::new(0));
    let finished = Arc::new(AtomicBool::new(false));
    {
        let (url, part, final_p, dir, next) = (
            stream_url.to_string(), part_path.clone(), final_path.clone(),
            dest_dir.to_path_buf(), next_video_id.map(|s| s.to_string()),
        );
        let (total, finished) = (Arc::clone(&total), Arc::clone(&finished));
        std::thread::spawn(move || {
            let ok = (|| -> Result<(), String> {
                let resp = ytm_agent().get(&url).call().map_err(|e| format!("prebuffer request failed: {e}"))?;
                if let Some(len) = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok()) { total.store(len, Ordering::Relaxed); }
                let mut reader = resp.into_reader();
                let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
                std::io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
                std::io::Write::flush(&mut file).map_err(|e| e.to_string())?;
                drop(file);
                if std::fs::rename(&part, &final_p).is_err() {
                    std::fs::copy(&part, &final_p).map_err(|e| e.to_string())?;
                    let _ = std::fs::remove_file(&part);
                }
                Ok(())
            })();
            finished.store(true, Ordering::Relaxed);
            if ok.is_ok() {
                if let Some(next) = next { let _ = download_video_mp4(&next, &dir, cap_720p); }
            }
        });
    }
    // Wait until the requested fraction is buffered (or the wait cap elapses).
    let start = std::time::Instant::now();
    loop {
        if final_path.exists() { break; }
        let have = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        let want = total.load(Ordering::Relaxed);
        let done = finished.load(Ordering::Relaxed);
        if have > 0 && (done || (want > 0 && have as f32 >= want as f32 * fraction.clamp(0.01, 1.0))) { break; }
        if start.elapsed() >= max_wait { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    if final_path.exists() { Ok(final_path) }
    else if std::fs::metadata(&part_path).map(|m| m.len() > 0).unwrap_or(false) { Ok(part_path) }
    else { Err("prebuffer produced no data".into()) }
}

/// Sniffs real audio container magic bytes so Symphonia always receives the matching file extension.
pub fn sniff_audio_ext(head: &[u8], fallback: &'static str) -> &'static str {
    if head.len() >= 4 && &head[..4] == b"fLaC" {
        return "flac";
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return "m4a";
    }
    if head.len() >= 4 && &head[..4] == b"OggS" {
        return "ogg";
    }
    if head.len() >= 4 && head[..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return "webm";
    }
    if head.len() >= 3 && &head[..3] == b"ID3" {
        return "mp3";
    }
    if head.len() >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0 {
        return "mp3";
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        return "wav";
    }
    fallback
}

/// Pure selector: picks the best direct-URL audio format from a YouTube InnerTube
/// `/youtubei/v1/player` JSON response (prefers Symphonia-native `audio/mp4` AAC first,
/// then `audio/webm` Opus, sorted by bitrate descending).
pub fn select_best_innertube_audio_format(val: &Value) -> Option<(String, &'static str)> {
    let status = val
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !status.is_empty() && !status.eq_ignore_ascii_case("OK") {
        return None;
    }
    let adaptive = val
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array);
    let legacy = val.pointer("/streamingData/formats").and_then(Value::as_array);

    let mut best: Option<(i64, String, &'static str)> = None;
    for arr in [adaptive, legacy].into_iter().flatten() {
        for fmt in arr {
            let Some(url) = fmt
                .get("url")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|u| u.starts_with("http"))
            else {
                continue;
            };
            let mime = fmt
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_audio_only = mime.starts_with("audio/");
            if !is_audio_only && adaptive.is_some() {
                continue;
            }
            let bitrate = fmt
                .get("averageBitrate")
                .or_else(|| fmt.get("bitrate"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let is_mp4 = mime.contains("audio/mp4") || mime.contains("mp4a");
            let ext: &'static str = if is_mp4 {
                "m4a"
            } else if mime.contains("webm") {
                "webm"
            } else if mime.contains("ogg") {
                "ogg"
            } else {
                "m4a"
            };
            // Strongly prefer audio-only AAC-in-MP4 (100% native Symphonia decode, instant seek).
            let score = (if is_audio_only { 10_000_000 } else { 0 })
                + (if is_mp4 { 2_000_000 } else { 0 })
                + bitrate;
            if best.as_ref().map_or(true, |(bs, _, _)| score > *bs) {
                best = Some((score, url.to_string(), ext));
            }
        }
    }
    best.map(|(_, u, ext)| (u, ext))
}

/// Pure-Rust native YouTube Music audio stream resolver & downloader (zero `yt-dlp.exe` required!).
/// Queries InnerTube `/youtubei/v1/player` with direct-URL mobile/VR clients (`ANDROID_VR`, `IOS`,
/// `ANDROID_MUSIC`, `ANDROID`) and streams directly into `cache_dir/{safe_id}.{ext}`.
fn download_ytm_innertube_to_cache(
    video_id: &str,
    safe_id: &str,
    cache_dir: &Path,
) -> Result<PathBuf, String> {
    struct ClientSpec {
        name: &'static str,
        version: &'static str,
        ua: &'static str,
        client_id_hdr: &'static str,
        ctx: Value,
    }
    let clients = [
        ClientSpec {
            name: "ANDROID_VR",
            version: "1.60.19",
            ua: "com.google.android.apps.youtube.vr.oculus/1.60.19 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
            client_id_hdr: "28",
            ctx: json!({
                "clientName": "ANDROID_VR",
                "clientVersion": "1.60.19",
                "deviceMake": "Oculus",
                "deviceModel": "Quest 3",
                "osName": "Android",
                "osVersion": "12L",
                "androidSdkVersion": 32,
                "hl": "en",
                "gl": "US"
            }),
        },
        ClientSpec {
            name: "IOS",
            version: "20.10.4",
            ua: "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
            client_id_hdr: "5",
            ctx: json!({
                "clientName": "IOS",
                "clientVersion": "20.10.4",
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82",
                "hl": "en",
                "gl": "US"
            }),
        },
        ClientSpec {
            name: "ANDROID_MUSIC",
            version: "8.10.52",
            ua: "com.google.android.apps.youtube.music/8.10.52 (Linux; U; Android 14; Pixel 8 Pro Build/UQ1A.240205.004) gzip",
            client_id_hdr: "21",
            ctx: json!({
                "clientName": "ANDROID_MUSIC",
                "clientVersion": "8.10.52",
                "deviceMake": "Google",
                "deviceModel": "Pixel 8 Pro",
                "osName": "Android",
                "osVersion": "14",
                "androidSdkVersion": 34,
                "hl": "en",
                "gl": "US"
            }),
        },
        ClientSpec {
            name: "ANDROID",
            version: "20.10.38",
            ua: "com.google.android.youtube/20.10.38 (Linux; U; Android 15; Pixel 9 Pro) gzip",
            client_id_hdr: "3",
            ctx: json!({
                "clientName": "ANDROID",
                "clientVersion": "20.10.38",
                "deviceMake": "Google",
                "deviceModel": "Pixel 9 Pro",
                "osName": "Android",
                "osVersion": "15",
                "androidSdkVersion": 35,
                "hl": "en",
                "gl": "US"
            }),
        },
    ];

    let mut last_err = String::new();
    for cli in &clients {
        let body = json!({
            "context": { "client": cli.ctx },
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true
        });
        let player_resp = ytm_agent()
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .set("User-Agent", cli.ua)
            .set("X-YouTube-Client-Name", cli.client_id_hdr)
            .set("X-YouTube-Client-Version", cli.version)
            .set("Origin", "https://www.youtube.com")
            .send_json(body);
        let Ok(resp) = player_resp else {
            last_err = format!("InnerTube {} request failed", cli.name);
            continue;
        };
        let Ok(val) = resp.into_json::<Value>() else {
            last_err = format!("InnerTube {} invalid JSON", cli.name);
            continue;
        };
        let Some((audio_url, ext_hint)) = select_best_innertube_audio_format(&val) else {
            let reason = val
                .pointer("/playabilityStatus/reason")
                .and_then(Value::as_str)
                .unwrap_or("no direct audio stream");
            last_err = format!("InnerTube {}: {reason}", cli.name);
            continue;
        };

        let part = cache_dir.join(format!("{safe_id}_{}.part", std::process::id()));
        match ytm_agent()
            .get(&audio_url)
            .set("User-Agent", cli.ua)
            .set("Accept", "*/*")
            .call()
        {
            Ok(audio_resp) => {
                let mut reader = audio_resp.into_reader();
                let write_res = std::fs::File::create(&part)
                    .and_then(|mut f| std::io::copy(&mut reader, &mut f));
                match write_res {
                    Ok(n) if n > 4096 => {
                        let mut hdr = [0u8; 16];
                        let n_hdr = std::fs::File::open(&part)
                            .and_then(|mut f| std::io::Read::read(&mut f, &mut hdr))
                            .unwrap_or(0);
                        let true_ext = sniff_audio_ext(&hdr[..n_hdr], ext_hint);
                        let dest = cache_dir.join(format!("{safe_id}.{true_ext}"));
                        let _ = std::fs::remove_file(&dest);
                        if std::fs::rename(&part, &dest).is_ok() {
                            return Ok(dest);
                        }
                        if std::fs::copy(&part, &dest).is_ok() {
                            let _ = std::fs::remove_file(&part);
                            return Ok(dest);
                        }
                        let _ = std::fs::remove_file(&part);
                    }
                    Ok(_) => {
                        let _ = std::fs::remove_file(&part);
                        last_err = format!("InnerTube {} returned truncated audio", cli.name);
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&part);
                        last_err = format!("InnerTube {} write failed: {e}", cli.name);
                    }
                }
            }
            Err(e) => {
                last_err = format!("InnerTube {} stream fetch failed: {e}", cli.name);
            }
        }
    }
    Err(if last_err.is_empty() {
        "Native YouTube InnerTube resolver found no direct audio stream.".into()
    } else {
        last_err
    })
}

pub fn cache_track_audio_locally(video_id: &str, addon_stream_url: Option<&str>) -> Result<PathBuf, String> {
    let cache_dir = data_root_dir().join("cache");
    std::fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;

    // 1. Add-on path/URL fast path:
    //    - If an add-on (TIDAL native/Vercel or Deezer) already materialized a local audio file,
    //      return that file directly instead of attempting an HTTP GET on a local filesystem path!
    //    - If it's an HTTP/HTTPS stream URL (e.g. Qobuz signed FLAC URL), download atomically and
    //      save with the real container extension sniffed from magic bytes.
    if let Some(raw) = addon_stream_url.map(str::trim).filter(|s| !s.is_empty()) {
        if !raw.starts_with("http://") && !raw.starts_with("https://") {
            let local_p = PathBuf::from(raw);
            if local_p.is_file() && local_p.metadata().map(|m| m.len() > 4096).unwrap_or(false) {
                return Ok(local_p);
            }
            return Err(format!("Add-on cached audio file missing or empty: {raw}"));
        }
        let safe_id: String = video_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let stem = if safe_id.is_empty() {
            format!("addon_{:016x}", {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                raw.hash(&mut h);
                h.finish()
            })
        } else {
            safe_id
        };
        for ext in ["flac", "m4a", "mp3", "ogg", "webm"] {
            let existing = cache_dir.join(format!("{stem}.{ext}"));
            if existing.is_file() && existing.metadata().map(|m| m.len() > 4096).unwrap_or(false) {
                return Ok(existing);
            }
        }
        let part = cache_dir.join(format!("{stem}_{}.part", std::process::id()));
        let mut reader = ytm_agent()
            .get(raw)
            .set("User-Agent", "ReChord-PC/1.18")
            .call()
            .map_err(|e| format!("Add-on stream fetch failed: {e}"))?
            .into_reader();
        if let Err(e) = std::fs::File::create(&part).and_then(|mut f| std::io::copy(&mut reader, &mut f)) {
            let _ = std::fs::remove_file(&part);
            return Err(e.to_string());
        }
        let mut hdr = [0u8; 16];
        let n_hdr = std::fs::File::open(&part)
            .and_then(|mut f| std::io::Read::read(&mut f, &mut hdr))
            .unwrap_or(0);
        let true_ext = sniff_audio_ext(&hdr[..n_hdr], "flac");
        let dest = cache_dir.join(format!("{stem}.{true_ext}"));
        let _ = std::fs::remove_file(&dest);
        if std::fs::rename(&part, &dest).is_err() {
            std::fs::copy(&part, &dest).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&part);
        }
        return Ok(dest);
    }

    // 2. YouTube Music audio cache lookup
    let safe_id: String = video_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe_id.is_empty() {
        return Err("Invalid video ID for caching.".into());
    }
    for ext in ["m4a", "mp4", "opus", "webm", "ogg", "mp3", "flac"] {
        let p = cache_dir.join(format!("{safe_id}.{ext}"));
        if p.exists() && p.metadata().map(|m| m.len() > 4096).unwrap_or(false) {
            return Ok(p);
        }
    }

    // 3. Pure-Rust native InnerTube streaming FIRST (zero external yt-dlp.exe required!)
    let native_err = match download_ytm_innertube_to_cache(video_id, &safe_id, &cache_dir) {
        Ok(path) => return Ok(path),
        Err(e) => e,
    };

    // 4. Optional yt-dlp fallback (only if native InnerTube couldn't resolve, e.g. age-restricted)
    let tpl = cache_dir.join(format!("{safe_id}.%(ext)s"));
    let output = hidden_command("yt-dlp")
        .args([
            "-f",
            "bestaudio[ext=m4a]/bestaudio",
            "--concurrent-fragments",
            "4",
            "--http-chunk-size",
            "10M",
            "--no-playlist",
            "--no-warnings",
            "-o",
            tpl.to_str().unwrap_or("cached.%(ext)s"),
            &format!("https://music.youtube.com/watch?v={video_id}"),
        ])
        .output()
        .map_err(|_| {
            format!("YouTube Music stream unavailable ({native_err}). Optional fallback yt-dlp.exe was also not found.")
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("").trim();
        return Err(if detail.is_empty() {
            format!("Stream fetch failed ({native_err}).")
        } else {
            format!("Stream fetch failed ({native_err}; yt-dlp: {detail})")
        });
    }
    for ext in ["m4a", "opus", "webm", "ogg", "mp3", "flac", "mp4"] {
        let p = cache_dir.join(format!("{safe_id}.{ext}"));
        if p.exists() && p.metadata().map(|m| m.len() > 4096).unwrap_or(false) {
            return Ok(p);
        }
    }
    Err("Audio stream finished but cached file was not found.".into())
}
