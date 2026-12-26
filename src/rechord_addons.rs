//! Native Hi-Res Add-ons backend (Qobuz, TIDAL PKCE + auto-refresh, Deezer `BF_CBC_STRIPE`).
//!
//! Uses only crates already locked in BitChord 4.0.0 (`reqwest`, `md-5`, `base64`, `serde_json`),
//! keeping `Cargo.lock` and `--locked` builds completely intact.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use md5::{Digest, Md5};
use serde_json::Value;

use crate::model::{Link, Thumb, Track};
use crate::rechord_phase1::resolve_bundled_tool;
use crate::rechord_phase2::{build_ffmpeg_flac_mux_args, format_streaming_flac_stem};
use crate::stream::{Format, Shared};

pub const ADDON_PREFIX: &str = "addon:";
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const QOBUZ_API_BASE: &str = "https://www.qobuz.com/api.json/0.2";
const DEEZER_GW_URL: &str = "https://www.deezer.com/ajax/gw-light.php?method=deezer.getUserData&input=3&api_version=1.0&api_token=";
const TIDAL_TOKEN_URL: &str = "https://auth.tidal.com/v1/oauth2/token";

static STRICT_LOSSLESS: AtomicBool = AtomicBool::new(false);
static QOBUZ_ON: AtomicBool = AtomicBool::new(true);
static TIDAL_ON: AtomicBool = AtomicBool::new(true);
static DEEZER_ON: AtomicBool = AtomicBool::new(true);

static QOBUZ_BUNDLE_CACHE: LazyLock<Mutex<Option<(String, Vec<String>)>>> =
    LazyLock::new(|| Mutex::new(None));

pub fn set_strict_lossless(on: bool) {
    STRICT_LOSSLESS.store(on, Ordering::Relaxed);
}

pub fn is_strict_lossless() -> bool {
    STRICT_LOSSLESS.load(Ordering::Relaxed)
}

pub fn set_provider_enabled(prov: AddonProvider, on: bool) {
    match prov {
        AddonProvider::Qobuz => QOBUZ_ON.store(on, Ordering::Relaxed),
        AddonProvider::Tidal => TIDAL_ON.store(on, Ordering::Relaxed),
        AddonProvider::Deezer => DEEZER_ON.store(on, Ordering::Relaxed),
    }
}

pub fn is_provider_enabled(prov: AddonProvider) -> bool {
    match prov {
        AddonProvider::Qobuz => QOBUZ_ON.load(Ordering::Relaxed),
        AddonProvider::Tidal => TIDAL_ON.load(Ordering::Relaxed),
        AddonProvider::Deezer => DEEZER_ON.load(Ordering::Relaxed),
    }
}

pub fn is_addon_id(id: &str) -> bool {
    id.starts_with(ADDON_PREFIX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonProvider {
    Qobuz,
    Tidal,
    Deezer,
}

impl AddonProvider {
    pub fn key(self) -> &'static str {
        match self {
            Self::Qobuz => "qobuz",
            Self::Tidal => "tidal",
            Self::Deezer => "deezer",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Qobuz => "Qobuz",
            Self::Tidal => "TIDAL",
            Self::Deezer => "Deezer",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AddonSearchTrack {
    pub provider: AddonProvider,
    pub raw_id: String,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: u32,
    pub explicit: bool,
    pub quality_label: String,
    pub is_hires: bool,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AddonSearchReport {
    pub tracks: Vec<AddonSearchTrack>,
    pub notices: Vec<String>,
}

impl AddonSearchTrack {
    pub fn to_track(&self) -> Track {
        Track {
            id: self.track_id.clone(),
            title: self.title.clone(),
            artists: vec![Link { id: None, name: self.artist.clone() }],
            album: (!self.album.is_empty()).then(|| Link { id: None, name: self.album.clone() }),
            duration: (self.duration_secs > 0).then_some(self.duration_secs),
            thumbs: self
                .artwork_url
                .as_ref()
                .map(|u| vec![Thumb { url: u.clone(), width: 600, height: 600 }])
                .unwrap_or_default(),
            explicit: self.explicit,
            ..Default::default()
        }
    }
}

pub fn md5_hex(input: &[u8]) -> String {
    let digest = Md5::digest(input);
    let mut out = String::with_capacity(32);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_qobuz_vault(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        let tok = v
            .get("token")
            .or_else(|| v.get("user_auth_token"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        let app_id = v.get("app_id").and_then(|x| x.as_str()).unwrap_or("").trim().to_owned();
        if !tok.is_empty() {
            return (tok, app_id);
        }
    }
    (trimmed.trim_matches('"').to_owned(), String::new())
}

#[derive(Debug, Clone, Default)]
struct TidalCreds {
    access_token: String,
    refresh_token: String,
    client_id: String,
    country_code: String,
    expires_at: u64,
}

fn parse_tidal_vault(raw: &str) -> TidalCreds {
    let trimmed = raw.trim();
    let mut c = TidalCreds::default();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        c.client_id = v.get("client_id").and_then(|x| x.as_str()).unwrap_or("").trim().to_owned();
        c.expires_at = v.get("expires_at").and_then(|x| x.as_u64()).unwrap_or(0);
        c.country_code = v
            .get("country_code")
            .or_else(|| v.pointer("/user/countryCode"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        if let Some(body) = v.get("body").and_then(|x| x.as_str())
            && let Ok(inner) = serde_json::from_str::<Value>(body)
        {
            if let Some(at) = inner.get("access_token").and_then(|x| x.as_str()) {
                c.access_token = at.trim().to_owned();
            }
            if let Some(rt) = inner.get("refresh_token").and_then(|x| x.as_str()) {
                c.refresh_token = rt.trim().to_owned();
            }
            if let Some(cc) = inner.pointer("/user/countryCode").and_then(|x| x.as_str())
                && !cc.trim().is_empty()
            {
                c.country_code = cc.trim().to_owned();
            }
            if c.expires_at == 0
                && let Some(ei) = inner.get("expires_in").and_then(|x| x.as_u64())
                && ei > 60
            {
                // If stored without absolute expires_at, let first 401 trigger refresh cleanly
                let _ = ei;
            }
            if !c.access_token.is_empty() {
                return c;
            }
        }
        if let Some(at) = v
            .get("access_token")
            .or_else(|| v.get("token"))
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            c.access_token = at.trim().to_owned();
        }
        if let Some(rt) = v.get("refresh_token").and_then(|x| x.as_str()) {
            c.refresh_token = rt.trim().to_owned();
        }
        return c;
    }
    c.access_token = trimmed.trim_matches('"').to_owned();
    c
}

fn save_tidal_vault(data_dir: &Path, c: &TidalCreds) {
    let payload = serde_json::json!({
        "kind": "tidal_oauth",
        "access_token": c.access_token,
        "refresh_token": c.refresh_token,
        "client_id": c.client_id,
        "country_code": c.country_code,
        "expires_at": c.expires_at,
    });
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = crate::vault::set("rechord_tidal", data_dir, &bytes);
    }
}

fn parse_deezer_vault(raw: &str) -> Option<String> {
    let t = raw.trim().trim_matches('"');
    if t.len() >= 64 { Some(t.to_owned()) } else { None }
}

fn url_encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() * 2);
    for b in q.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

/// Finds the actual `<script src="/resources/...bundle...js">` path on `play.qobuz.com/login`
/// (ignoring stylesheets, favicons, and other `/resources/` assets).
pub fn extract_qobuz_bundle_path(login_html: &str) -> Option<String> {
    let mut scan = login_html;
    let mut fallback: Option<String> = None;
    while let Some(pos) = scan.find("/resources/") {
        let rest = &scan[pos..];
        let end = rest.find(['"', '\'', ' ', '>']).unwrap_or(rest.len());
        let candidate = &rest[..end];
        if candidate.ends_with(".js") {
            if candidate.contains("bundle") {
                return Some(candidate.to_owned());
            }
            if fallback.is_none() {
                fallback = Some(candidate.to_owned());
            }
        }
        scan = &scan[pos + 11..];
    }
    fallback
}

/// Exact Qobuz web-bundle extractor matching v1.18 `src/integrations/qobuz.rs::parse_qobuz_bundle`:
/// matches `initialSeed("<seed>", window.utimezone.<tz>)` with `{name:".../<Tz>",info:"...",extras:"..."}`
/// across the full 3 MB bundle (where seeds and timezone tables sit hundreds of KB apart!).
fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

pub fn parse_qobuz_bundle(bundle_js: &str) -> Option<(String, Vec<String>)> {
    let app_id = bundle_js
        .find("production:{api:{appId:\"")
        .or_else(|| bundle_js.find("appId:\""))
        .or_else(|| bundle_js.find("app_id:\""))
        .and_then(|i| {
            let rest = &bundle_js[i..];
            let q1 = rest.find('"')? + 1;
            let q2 = rest[q1..].find('"')?;
            let id = rest[q1..q1 + q2].trim();
            (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_owned())
        })?;

    // 1. Collect all `initialSeed("<seed>", window.utimezone.<tz>)` entries anywhere in the bundle.
    let mut seeds_by_tz: HashMap<String, String> = HashMap::new();
    let mut scan = bundle_js;
    while let Some(pos) = scan.find("initialSeed(") {
        let rest = &scan[pos + 12..];
        let window = &rest[..rest.len().min(200)];
        if let Some(q_char) = window.chars().next().filter(|&c| c == '"' || c == '\'') {
            let after_q = &window[1..];
            if let Some(end_seed) = after_q.find(q_char) {
                let seed = &after_q[..end_seed];
                let after_seed = &after_q[end_seed + 1..];
                if let Some(tz_pos) = after_seed.find("utimezone.") {
                    let tz_rest = &after_seed[tz_pos + 10..];
                    let tz_end = tz_rest
                        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .unwrap_or(tz_rest.len());
                    let tz = tz_rest[..tz_end].to_ascii_lowercase();
                    if !tz.is_empty() && !seed.is_empty() {
                        seeds_by_tz.insert(tz, seed.to_owned());
                    }
                }
            }
        }
        scan = &scan[pos + 12..];
    }

    // 2. Collect all `{name:".../<tz>",info:"...",extras:"..."}` entries and pair by timezone key.
    let mut secrets: Vec<String> = Vec::new();
    let mut scan2 = bundle_js;
    while let Some(pos) = scan2.find("info:\"") {
        let rest = &scan2[pos + 6..];
        let Some(end_info) = rest.find('"') else { break };
        let info_str = &rest[..end_info];
        let after_end = ceil_char_boundary(rest, rest.len().min(end_info + 220));
        let after = &rest[end_info..after_end];
        if let Some(ep) = after.find("extras:\"") {
            let erest = &after[ep + 8..];
            if let Some(end_ex) = erest.find('"') {
                let extras_str = &erest[..end_ex];
                let back_start = floor_char_boundary(scan2, pos.saturating_sub(140));
                let back = &scan2[back_start..pos];
                let tz_name = back.rfind("name:\"").and_then(|np| {
                    let nr = &back[np + 6..];
                    let ne = nr.find('"')?;
                    let full = &nr[..ne];
                    let tail = full.rsplit('/').next().unwrap_or(full);
                    Some(tail.to_ascii_lowercase())
                });
                let mut try_seed = |seed: &str| {
                    let combined = format!("{seed}{info_str}{extras_str}");
                    if combined.len() > 44 && combined.is_char_boundary(combined.len() - 44) {
                        let trimmed = &combined[..combined.len() - 44];
                        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(trimmed)
                            && let Ok(s) = String::from_utf8(decoded)
                            && s.len() == 32
                            && s.bytes().all(|b| b.is_ascii_hexdigit())
                            && !secrets.contains(&s)
                        {
                            secrets.push(s);
                        }
                    }
                };
                if let Some(tz) = tz_name
                    && let Some(seed) = seeds_by_tz.get(&tz)
                {
                    try_seed(seed);
                } else {
                    for seed in seeds_by_tz.values() {
                        try_seed(seed);
                    }
                }
            }
        }
        scan2 = &scan2[pos + 6..];
    }

    Some((app_id, secrets))
}

async fn fetch_qobuz_bundle_creds(http: &reqwest::Client, force_refresh: bool) -> Result<(String, Vec<String>), String> {
    if !force_refresh
        && let Some(cached) = QOBUZ_BUNDLE_CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone()
        && !cached.1.is_empty()
    {
        return Ok(cached);
    }
    let html = http
        .get("https://play.qobuz.com/login")
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Failed fetching play.qobuz.com/login: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed reading play.qobuz.com/login body: {e}"))?;
    let bpath = extract_qobuz_bundle_path(&html)
        .ok_or_else(|| "Could not find Qobuz bundle.js script on play.qobuz.com/login.".to_owned())?;
    let bundle_url = if bpath.starts_with("http") {
        bpath
    } else {
        format!("https://play.qobuz.com{bpath}")
    };
    let js = http
        .get(&bundle_url)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| format!("Failed downloading Qobuz bundle.js: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed reading Qobuz bundle.js: {e}"))?;
    let (app_id, secrets) = parse_qobuz_bundle(&js)
        .ok_or_else(|| "Could not parse Qobuz app_id from bundle.js.".to_owned())?;
    if secrets.is_empty() {
        return Err("Qobuz bundle.js parsed, but 0 signing secrets were extracted.".to_owned());
    }
    *QOBUZ_BUNDLE_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((app_id.clone(), secrets.clone()));
    Ok((app_id, secrets))
}

/// Refreshes a TIDAL OAuth2 token when `refresh_token` is available, and resolves real `countryCode`
/// via `GET https://api.tidal.com/v1/sessions` (rejecting guest/anonymous tokens with `userId == 0`).
async fn ensure_valid_tidal_session(
    http: &reqwest::Client,
    data_dir: &Path,
    force_refresh: bool,
) -> Result<TidalCreds, String> {
    let raw = crate::vault::get("rechord_tidal", data_dir)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| "TIDAL add-on is not signed in.".to_owned())?;
    let mut creds = parse_tidal_vault(&raw);
    if creds.access_token.is_empty() {
        return Err("TIDAL token is empty — Sign out and Sign in again.".to_owned());
    }

    let now = now_epoch_secs();
    let expired = creds.expires_at > 0 && now + 90 >= creds.expires_at;
    if (force_refresh || expired) && !creds.refresh_token.is_empty() {
        let mut form = vec![
            ("grant_type", "refresh_token".to_owned()),
            ("refresh_token", creds.refresh_token.clone()),
        ];
        if !creds.client_id.is_empty() {
            form.push(("client_id", creds.client_id.clone()));
        }
        if let Ok(resp) = http
            .post(TIDAL_TOKEN_URL)
            .timeout(Duration::from_secs(12))
            .header("User-Agent", BROWSER_UA)
            .form(&form)
            .send()
            .await
            && resp.status().is_success()
            && let Ok(val) = resp.json::<Value>().await
            && let Some(new_at) = val.get("access_token").and_then(|x| x.as_str()).filter(|s| !s.is_empty())
        {
            creds.access_token = new_at.to_owned();
            if let Some(new_rt) = val.get("refresh_token").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                creds.refresh_token = new_rt.to_owned();
            }
            if let Some(ei) = val.get("expires_in").and_then(|x| x.as_u64()) {
                creds.expires_at = now.saturating_add(ei);
            }
            if let Some(cc) = val.pointer("/user/countryCode").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                creds.country_code = cc.to_owned();
            }
            save_tidal_vault(data_dir, &creds);
        }
    }

    // Verify session + resolve actual account countryCode (e.g. PH, US, GB) instead of hardcoding US
    if creds.country_code.is_empty() || force_refresh {
        let sresp = http
            .get("https://api.tidal.com/v1/sessions")
            .timeout(Duration::from_secs(10))
            .header("Authorization", format!("Bearer {}", creds.access_token))
            .header("User-Agent", BROWSER_UA)
            .send()
            .await
            .map_err(|e| format!("TIDAL session check failed: {e}"))?;
        if sresp.status().as_u16() == 401 {
            if !force_refresh && !creds.refresh_token.is_empty() {
                return Box::pin(ensure_valid_tidal_session(http, data_dir, true)).await;
            }
            return Err("TIDAL token expired (HTTP 401) — click Sign out & Sign in again in Settings.".to_owned());
        }
        if sresp.status().is_success()
            && let Ok(sv) = sresp.json::<Value>().await
        {
            let uid = sv.get("userId").and_then(|v| v.as_u64()).unwrap_or(0);
            if uid == 0 {
                return Err("TIDAL captured a guest token (userId=0) — click Sign out & Sign in again in Settings.".to_owned());
            }
            if let Some(cc) = sv.get("countryCode").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                creds.country_code = cc.to_owned();
                save_tidal_vault(data_dir, &creds);
            }
        }
    }
    if creds.country_code.is_empty() {
        creds.country_code = "US".to_owned();
    }
    Ok(creds)
}

pub async fn qobuz_search(http: &reqwest::Client, data_dir: &Path, query: &str) -> Result<Vec<AddonSearchTrack>, String> {
    if !is_provider_enabled(AddonProvider::Qobuz) {
        return Ok(Vec::new());
    }
    let Some(raw) = crate::vault::get("rechord_qobuz", data_dir).and_then(|b| String::from_utf8(b).ok()) else {
        return Ok(Vec::new());
    };
    let (tok, mut app_id) = parse_qobuz_vault(&raw);
    if tok.is_empty() {
        return Err("Qobuz token missing — sign in again.".to_owned());
    }
    if app_id.is_empty() {
        app_id = fetch_qobuz_bundle_creds(http, false).await?.0;
    }
    let url = format!("{QOBUZ_API_BASE}/track/search?query={}&limit=16", url_encode_query(query));
    let resp = http
        .get(&url)
        .timeout(Duration::from_secs(10))
        .header("X-App-Id", &app_id)
        .header("X-User-Auth-Token", &tok)
        .header("User-Agent", BROWSER_UA)
        .send()
        .await
        .map_err(|e| format!("Qobuz search error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Qobuz search returned HTTP {} — token may have expired.", resp.status().as_u16()));
    }
    let val: Value = resp.json().await.map_err(|e| format!("Qobuz JSON error: {e}"))?;
    let mut out = Vec::new();
    for item in val.pointer("/tracks/items").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(id_num) = item.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_owned))) else {
            continue;
        };
        let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_owned();
        if title.is_empty() {
            continue;
        }
        let artist = item
            .pointer("/performer/name")
            .or_else(|| item.pointer("/album/artist/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Artist")
            .to_owned();
        let album = item.pointer("/album/title").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let dur = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let bits = item.get("maximum_bit_depth").and_then(|v| v.as_u64()).unwrap_or(16);
        let sr = item.get("maximum_sampling_rate").and_then(|v| v.as_f64()).unwrap_or(44.1);
        let is_hires = bits >= 24 || sr > 48.0;
        let quality_label = format!("{bits}-bit / {sr:.1} kHz FLAC");
        let explicit = item.get("parental_warning").and_then(|v| v.as_bool()).unwrap_or(false);
        let artwork_url = item
            .pointer("/album/image/large")
            .or_else(|| item.pointer("/album/image/small"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        out.push(AddonSearchTrack {
            provider: AddonProvider::Qobuz,
            track_id: format!("{ADDON_PREFIX}qobuz:{id_num}"),
            raw_id: id_num,
            title,
            artist,
            album,
            duration_secs: dur,
            explicit,
            quality_label,
            is_hires,
            artwork_url,
        });
    }
    Ok(out)
}

pub async fn tidal_search(http: &reqwest::Client, data_dir: &Path, query: &str) -> Result<Vec<AddonSearchTrack>, String> {
    if !is_provider_enabled(AddonProvider::Tidal) || crate::vault::get("rechord_tidal", data_dir).is_none() {
        return Ok(Vec::new());
    }
    let mut creds = ensure_valid_tidal_session(http, data_dir, false).await?;
    let mut attempt = 0;
    let val: Value = loop {
        let url = format!(
            "https://api.tidal.com/v1/search/tracks?query={}&limit=16&countryCode={}",
            url_encode_query(query),
            url_encode_query(&creds.country_code)
        );
        let resp = http
            .get(&url)
            .timeout(Duration::from_secs(10))
            .header("Authorization", format!("Bearer {}", creds.access_token))
            .header("User-Agent", BROWSER_UA)
            .send()
            .await
            .map_err(|e| format!("TIDAL search error: {e}"))?;
        if resp.status().as_u16() == 401 && attempt == 0 && !creds.refresh_token.is_empty() {
            attempt += 1;
            creds = ensure_valid_tidal_session(http, data_dir, true).await?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!(
                "TIDAL search returned HTTP {} (region {}) — Sign out & Sign in again in Settings.",
                resp.status().as_u16(),
                creds.country_code
            ));
        }
        break resp.json::<Value>().await.map_err(|e| format!("TIDAL JSON error: {e}"))?;
    };

    let mut out = Vec::new();
    for item in val.get("items").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(id_num) = item.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_owned))) else {
            continue;
        };
        let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_owned();
        if title.is_empty() {
            continue;
        }
        let artist = item
            .pointer("/artist/name")
            .or_else(|| item.pointer("/artists/0/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown Artist")
            .to_owned();
        let album = item.pointer("/album/title").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let dur = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let explicit = item.get("explicit").and_then(|v| v.as_bool()).unwrap_or(false);
        let tags: Vec<&str> = item
            .pointer("/mediaMetadata/tags")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        let is_hires = tags.iter().any(|t| t.eq_ignore_ascii_case("HIRES_LOSSLESS"));
        let quality_label = if is_hires { "24-bit Hi-Res FLAC".into() } else { "16-bit Lossless FLAC".into() };
        let artwork_url = item
            .pointer("/album/cover")
            .and_then(|v| v.as_str())
            .map(|uuid| format!("https://resources.tidal.com/images/{}/640x640.jpg", uuid.replace('-', "/")));
        out.push(AddonSearchTrack {
            provider: AddonProvider::Tidal,
            track_id: format!("{ADDON_PREFIX}tidal:{id_num}"),
            raw_id: id_num,
            title,
            artist,
            album,
            duration_secs: dur,
            explicit,
            quality_label,
            is_hires,
            artwork_url,
        });
    }
    Ok(out)
}

pub async fn deezer_search(http: &reqwest::Client, data_dir: &Path, query: &str) -> Result<Vec<AddonSearchTrack>, String> {
    if !is_provider_enabled(AddonProvider::Deezer) || crate::vault::get("rechord_deezer", data_dir).is_none() {
        return Ok(Vec::new());
    }
    let url = format!("https://api.deezer.com/search/track?q={}&limit=16", url_encode_query(query));
    let resp = http
        .get(&url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", BROWSER_UA)
        .send()
        .await
        .map_err(|e| format!("Deezer search error: {e}"))?;
    let val: Value = resp.json().await.map_err(|e| format!("Deezer JSON error: {e}"))?;
    let mut out = Vec::new();
    for item in val.get("data").and_then(|v| v.as_array()).into_iter().flatten() {
        let Some(id_num) = item.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_owned))) else {
            continue;
        };
        let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_owned();
        if title.is_empty() {
            continue;
        }
        let artist = item.pointer("/artist/name").and_then(|v| v.as_str()).unwrap_or("Unknown Artist").to_owned();
        let album = item.pointer("/album/title").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let dur = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let explicit = item.get("explicit_lyrics").and_then(|v| v.as_bool()).unwrap_or(false);
        let artwork_url = item
            .pointer("/album/cover_big")
            .or_else(|| item.pointer("/album/cover_medium"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        out.push(AddonSearchTrack {
            provider: AddonProvider::Deezer,
            track_id: format!("{ADDON_PREFIX}deezer:{id_num}"),
            raw_id: id_num,
            title,
            artist,
            album,
            duration_secs: dur,
            explicit,
            quality_label: "16-bit / 44.1 kHz FLAC".into(),
            is_hires: false,
            artwork_url,
        });
    }
    Ok(out)
}

/// Searches all signed-in & enabled native Hi-Res add-ons concurrently, returning both results and diagnostics.
pub async fn search_all_signed_in(http: &reqwest::Client, data_dir: &Path, query: &str) -> AddonSearchReport {
    let q = query.trim();
    if q.is_empty() {
        return AddonSearchReport::default();
    }
    let (qobuz, tidal, deezer) = tokio::join!(
        qobuz_search(http, data_dir, q),
        tidal_search(http, data_dir, q),
        deezer_search(http, data_dir, q),
    );
    let mut report = AddonSearchReport::default();
    for res in [qobuz, tidal, deezer] {
        match res {
            Ok(v) => report.tracks.extend(v),
            Err(msg) => report.notices.push(msg),
        }
    }
    report
}

pub fn cached_addon_path(data_dir: &Path, video_id: &str) -> Option<PathBuf> {
    let rest = video_id.strip_prefix(ADDON_PREFIX)?;
    let safe: String = rest.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let dir = data_dir.join("cache").join("addons");
    for ext in ["flac", "m4a", "mp3"] {
        let p = dir.join(format!("{safe}.{ext}"));
        if p.is_file() && p.metadata().map(|m| m.len() > 16_000).unwrap_or(false) {
            return Some(p);
        }
    }
    None
}

async fn fetch_qobuz_audio_bytes(
    http: &reqwest::Client,
    data_dir: &Path,
    track_id: &str,
    strict_lossless: bool,
) -> anyhow::Result<(Vec<u8>, &'static str)> {
    if !is_provider_enabled(AddonProvider::Qobuz) {
        anyhow::bail!("Qobuz add-on is toggled OFF in Settings › Music sources.");
    }
    let raw = crate::vault::get("rechord_qobuz", data_dir)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| anyhow::anyhow!("Qobuz add-on is not signed in."))?;
    let (tok, stored_app_id) = parse_qobuz_vault(&raw);
    let (bundle_id, secrets) = fetch_qobuz_bundle_creds(http, false)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let app_id = if stored_app_id.is_empty() { bundle_id } else { stored_app_id };
    let now_ts = now_epoch_secs();
    let formats: &[u8] = if strict_lossless { &[27, 7, 6] } else { &[27, 7, 6, 5] };

    let mut saw_sample_only = false;
    let mut last_err = String::new();
    for secret in &secrets {
        for &fmt in formats {
            let sig = md5_hex(format!("trackgetFileUrlformat_id{fmt}intentstreamtrack_id{track_id}{now_ts}{secret}").as_bytes());
            let url = format!(
                "{QOBUZ_API_BASE}/track/getFileUrl?track_id={track_id}&format_id={fmt}&intent=stream&request_ts={now_ts}&request_sig={sig}"
            );
            let resp = match http
                .get(&url)
                .timeout(Duration::from_secs(10))
                .header("X-App-Id", &app_id)
                .header("X-User-Auth-Token", &tok)
                .header("User-Agent", BROWSER_UA)
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };
            let status = resp.status().as_u16();
            let Ok(val) = resp.json::<Value>().await else {
                last_err = format!("HTTP {status}");
                continue;
            };
            if status == 401 {
                anyhow::bail!("Qobuz token expired (HTTP 401) — click Sign out & Sign in again in Settings.");
            }
            if status >= 400 {
                let msg = val.get("message").and_then(|v| v.as_str()).unwrap_or("request rejected");
                last_err = format!("HTTP {status}: {msg}");
                continue;
            }
            let is_sample = val.get("sample").and_then(|v| v.as_bool()).unwrap_or(false);
            if is_sample {
                saw_sample_only = true;
                continue;
            }
            if let Some(stream_u) = val.get("url").and_then(|v| v.as_str()).filter(|s| s.starts_with("http")) {
                let bytes = http
                    .get(stream_u)
                    .timeout(Duration::from_secs(60))
                    .header("User-Agent", BROWSER_UA)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?
                    .to_vec();
                let ext = if bytes.starts_with(b"fLaC") { "flac" } else { "mp3" };
                return Ok((bytes, ext));
            }
        }
    }
    if saw_sample_only {
        anyhow::bail!("Qobuz returned only 30s samples for track {track_id} — verify an active Qobuz Studio/Sublime subscription.");
    }
    anyhow::bail!("Qobuz could not resolve track {track_id} ({last_err}).")
}

async fn fetch_tidal_audio_bytes(
    http: &reqwest::Client,
    data_dir: &Path,
    track_id: &str,
    strict_lossless: bool,
) -> anyhow::Result<(Vec<u8>, &'static str)> {
    if !is_provider_enabled(AddonProvider::Tidal) {
        anyhow::bail!("TIDAL add-on is toggled OFF in Settings › Music sources.");
    }
    let mut creds = ensure_valid_tidal_session(http, data_dir, false)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let qualities: &[&str] = if strict_lossless {
        &["HI_RES_LOSSLESS", "LOSSLESS"]
    } else {
        &["HI_RES_LOSSLESS", "LOSSLESS", "HIGH", "LOW"]
    };

    let mut last_status = 0u16;
    for &q in qualities {
        let mut attempt = 0;
        let resp = loop {
            let url = format!(
                "https://api.tidal.com/v1/tracks/{track_id}/playbackinfopostpaywall?audioquality={q}&playbackmode=STREAM&assetpresentation=FULL&countryCode={}",
                url_encode_query(&creds.country_code)
            );
            let r = http
                .get(&url)
                .timeout(Duration::from_secs(12))
                .header("Authorization", format!("Bearer {}", creds.access_token))
                .header("User-Agent", BROWSER_UA)
                .send()
                .await?;
            if r.status().as_u16() == 401 && attempt == 0 && !creds.refresh_token.is_empty() {
                attempt += 1;
                creds = ensure_valid_tidal_session(http, data_dir, true)
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?;
                continue;
            }
            break r;
        };
        last_status = resp.status().as_u16();
        if !resp.status().is_success() {
            continue;
        }
        let Ok(val) = resp.json::<Value>().await else { continue };
        let mime = val.get("manifestMimeType").and_then(|v| v.as_str()).unwrap_or("");
        let Some(b64) = val.get("manifest").and_then(|v| v.as_str()) else { continue };
        let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64) else { continue };
        let text = String::from_utf8_lossy(&decoded);

        if mime.contains("bts")
            && let Ok(bts) = serde_json::from_str::<Value>(&text)
            && let Some(u) = bts.pointer("/urls/0").and_then(|v| v.as_str()).filter(|s| s.starts_with("http"))
        {
            let bytes = http
                .get(u)
                .timeout(Duration::from_secs(60))
                .header("User-Agent", BROWSER_UA)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?
                .to_vec();
            let ext = if bytes.starts_with(b"fLaC") { "flac" } else { "m4a" };
            return Ok((bytes, ext));
        }

        if mime.contains("dash")
            && let Some(ffmpeg) = resolve_bundled_tool("ffmpeg", data_dir)
        {
            let tmp_dir = data_dir.join("cache").join("addons");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let mpd_path = tmp_dir.join(format!("tidal_{track_id}.mpd"));
            let out_flac = tmp_dir.join(format!("tidal_{track_id}_unwrap.flac"));
            if std::fs::write(&mpd_path, text.as_bytes()).is_ok() {
                let mut cmd = std::process::Command::new(&ffmpeg);
                cmd.args([
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-protocol_whitelist",
                    "file,http,https,tcp,tls,crypto",
                    "-i",
                    &mpd_path.to_string_lossy(),
                    "-c:a",
                    "copy",
                    "-f",
                    "flac",
                    &out_flac.to_string_lossy(),
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000);
                }
                let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
                let _ = std::fs::remove_file(&mpd_path);
                if ok
                    && let Ok(bytes) = std::fs::read(&out_flac)
                    && bytes.len() > 16_000
                {
                    let _ = std::fs::remove_file(&out_flac);
                    return Ok((bytes, "flac"));
                }
                let _ = std::fs::remove_file(&out_flac);
            }
        }
    }
    anyhow::bail!(
        "No playable TIDAL stream resolved for track {track_id} (last HTTP {last_status}, region {}).",
        creds.country_code
    )
}

async fn fetch_deezer_audio_bytes(
    http: &reqwest::Client,
    data_dir: &Path,
    track_id: &str,
    strict_lossless: bool,
) -> anyhow::Result<(Vec<u8>, &'static str)> {
    if !is_provider_enabled(AddonProvider::Deezer) {
        anyhow::bail!("Deezer add-on is toggled OFF in Settings › Music sources.");
    }
    let raw = crate::vault::get("rechord_deezer", data_dir)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| anyhow::anyhow!("Deezer add-on is not signed in."))?;
    let arl = parse_deezer_vault(&raw).ok_or_else(|| anyhow::anyhow!("Deezer ARL token invalid."))?;

    let ud_resp = http
        .post(DEEZER_GW_URL)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", BROWSER_UA)
        .header("Cookie", format!("arl={arl}"))
        .body("{}")
        .send()
        .await?;
    let mut sid_cookie = String::new();
    for val in ud_resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str()
            && let Some(first) = s.split(';').next()
            && first.trim_start().starts_with("sid=")
        {
            sid_cookie = first.trim().to_owned();
        }
    }
    let ud_val: Value = ud_resp.json().await?;
    let user_id = ud_val
        .pointer("/results/USER/USER_ID")
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);
    if user_id == 0 {
        anyhow::bail!("Deezer ARL cookie expired or logged out (USER_ID=0) — Sign out & Sign in again in Settings.");
    }
    let api_token = ud_val
        .pointer("/results/checkForm")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Deezer session checkForm missing — sign in again."))?;
    let license_token = ud_val
        .pointer("/results/USER/OPTIONS/license_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Deezer license token missing (check active subscription)."))?;
    let web_lossless = ud_val
        .pointer("/results/USER/OPTIONS/web_lossless")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cookie_hdr = if sid_cookie.is_empty() {
        format!("arl={arl}")
    } else {
        format!("arl={arl}; {sid_cookie}")
    };

    let song_url = format!(
        "https://www.deezer.com/ajax/gw-light.php?method=song.getListData&input=3&api_version=1.0&api_token={api_token}"
    );
    let s_val: Value = http
        .post(&song_url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", BROWSER_UA)
        .header("Cookie", &cookie_hdr)
        .json(&serde_json::json!({ "sng_ids": [track_id] }))
        .send()
        .await?
        .json()
        .await?;
    let Some(sng) = s_val.pointer("/results/data/0") else {
        anyhow::bail!("Deezer track metadata not found.");
    };
    let mut candidates: Vec<(String, String)> = Vec::new();
    if let Some(tt) = sng.get("TRACK_TOKEN").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        let id = sng
            .get("SNG_ID")
            .and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_i64().map(|n| n.to_string())))
            .unwrap_or_else(|| track_id.to_owned());
        candidates.push((tt.to_owned(), id));
    }
    if let Some(fb) = sng.get("FALLBACK")
        && let Some(tt) = fb.get("TRACK_TOKEN").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    {
        let id = fb
            .get("SNG_ID")
            .and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_i64().map(|n| n.to_string())))
            .unwrap_or_else(|| track_id.to_owned());
        candidates.push((tt.to_owned(), id));
    }

    let formats = if strict_lossless {
        serde_json::json!([{ "cipher": "BF_CBC_STRIPE", "format": "FLAC" }])
    } else {
        serde_json::json!([
            { "cipher": "BF_CBC_STRIPE", "format": "FLAC" },
            { "cipher": "BF_CBC_STRIPE", "format": "MP3_320" },
            { "cipher": "BF_CBC_STRIPE", "format": "MP3_128" }
        ])
    };

    let mut dz_err = String::new();
    for (tt, eff_id) in candidates {
        let mval: Value = http
            .post("https://media.deezer.com/v1/get_url")
            .timeout(Duration::from_secs(10))
            .header("User-Agent", BROWSER_UA)
            .json(&serde_json::json!({
                "license_token": license_token,
                "media": [{ "type": "FULL", "formats": formats }],
                "track_tokens": [tt]
            }))
            .send()
            .await?
            .json()
            .await?;
        if let Some(err_msg) = mval.pointer("/data/0/errors/0/message").and_then(|v| v.as_str()) {
            dz_err = err_msg.to_owned();
        }
        for m in mval.pointer("/data/0/media").and_then(|v| v.as_array()).into_iter().flatten() {
            let fmt = m.get("format").and_then(|v| v.as_str()).unwrap_or("");
            let cipher = m.pointer("/cipher/type").and_then(|v| v.as_str()).unwrap_or("BF_CBC_STRIPE");
            if let Some(u) = m.pointer("/sources/0/url").and_then(|v| v.as_str()).filter(|s| s.starts_with("http")) {
                let mut bytes = http
                    .get(u)
                    .timeout(Duration::from_secs(60))
                    .header("User-Agent", BROWSER_UA)
                    .send()
                    .await?
                    .error_for_status()?
                    .bytes()
                    .await?
                    .to_vec();
                if cipher.eq_ignore_ascii_case("BF_CBC_STRIPE") {
                    decrypt_deezer_bf_cbc_stripe(&mut bytes, &eff_id);
                }
                let ext = if fmt.eq_ignore_ascii_case("FLAC") || bytes.starts_with(b"fLaC") {
                    "flac"
                } else {
                    "mp3"
                };
                return Ok((bytes, ext));
            }
        }
    }
    if strict_lossless && !web_lossless {
        anyhow::bail!("Deezer account is not HiFi-enabled while Strict Lossless is ON (disable Strict Lossless or use a HiFi account).");
    }
    if !dz_err.is_empty() {
        anyhow::bail!("Deezer rejected track {track_id}: {dz_err}");
    }
    anyhow::bail!("No playable Deezer stream resolved for track {track_id}.")
}

/// Resolves an `addon:<provider>:<raw_id>` track into a complete playback buffer (with disk cache).
pub async fn open_addon_stream(
    http: &reqwest::Client,
    data_dir: &Path,
    video_id: &str,
    track: Option<&Track>,
    strict_lossless: bool,
) -> anyhow::Result<Option<Arc<Shared>>> {
    let Some(rest) = video_id.strip_prefix(ADDON_PREFIX) else {
        return Ok(None);
    };
    let dur_ms = track.and_then(|t| t.duration).map(|s| s as u64 * 1000).unwrap_or(0);
    if let Some(cached) = cached_addon_path(data_dir, video_id)
        && let Ok(bytes) = std::fs::read(&cached)
    {
        let ext = cached.extension().and_then(|s| s.to_str()).unwrap_or("flac");
        let hint: &'static str = match ext {
            "mp3" => "mp3",
            "m4a" => "m4a",
            _ => "flac",
        };
        return Ok(Some(Shared::from_bytes_with_format(
            bytes,
            dur_ms,
            None,
            Format::File { hint, mime: None },
            None,
        )));
    }

    let (prov, raw_id) = rest
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("Malformed addon track id: {video_id}"))?;
    let (bytes, ext) = match prov {
        "qobuz" => fetch_qobuz_audio_bytes(http, data_dir, raw_id, strict_lossless).await?,
        "tidal" => fetch_tidal_audio_bytes(http, data_dir, raw_id, strict_lossless).await?,
        "deezer" => fetch_deezer_audio_bytes(http, data_dir, raw_id, strict_lossless).await?,
        other => anyhow::bail!("Unknown addon provider: {other}"),
    };

    let cache_dir = data_dir.join("cache").join("addons");
    let _ = std::fs::create_dir_all(&cache_dir);
    let safe: String = rest.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let _ = std::fs::write(cache_dir.join(format!("{safe}.{ext}")), &bytes);

    Ok(Some(Shared::from_bytes_with_format(
        bytes,
        dur_ms,
        None,
        Format::File { hint: ext, mime: None },
        None,
    )))
}

/// Downloads an Add-on search result directly to standardized `{artist} - {title}{explicit}.flac`
/// via bundled FFmpeg with embedded album art, and adds it to the Local Music Library.
pub async fn download_addon_to_flac(
    http: &reqwest::Client,
    data_dir: &Path,
    item: &AddonSearchTrack,
    dest_dir: &Path,
    strict_lossless: bool,
) -> anyhow::Result<PathBuf> {
    let (bytes, raw_ext) = match item.provider {
        AddonProvider::Qobuz => fetch_qobuz_audio_bytes(http, data_dir, &item.raw_id, strict_lossless).await?,
        AddonProvider::Tidal => fetch_tidal_audio_bytes(http, data_dir, &item.raw_id, strict_lossless).await?,
        AddonProvider::Deezer => fetch_deezer_audio_bytes(http, data_dir, &item.raw_id, strict_lossless).await?,
    };

    std::fs::create_dir_all(dest_dir)?;
    let stem = format_streaming_flac_stem(&item.artist, &item.title, item.explicit);
    let final_path = dest_dir.join(format!("{stem}.flac"));
    let cover = if let Some(u) = &item.artwork_url {
        match http
            .get(u)
            .timeout(Duration::from_secs(12))
            .header("User-Agent", BROWSER_UA)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r.bytes().await.ok().map(|b| b.to_vec()),
            _ => None,
        }
    } else {
        None
    };

    if let Some(ffmpeg) = resolve_bundled_tool("ffmpeg", data_dir) {
        let raw_in = dest_dir.join(format!(".addon_raw_{}_{}.{raw_ext}", item.raw_id, std::process::id()));
        let part = dest_dir.join(format!(".addon_out_{}_{}.flac", item.raw_id, std::process::id()));
        std::fs::write(&raw_in, &bytes)?;
        let cover_tmp = cover.as_deref().and_then(|cb| {
            let cp = dest_dir.join(format!(".addon_cov_{}_{}.jpg", item.raw_id, std::process::id()));
            std::fs::write(&cp, cb).ok().map(|_| cp)
        });
        let args = build_ffmpeg_flac_mux_args(
            &raw_in,
            &part,
            cover_tmp.as_deref(),
            None,
            raw_ext == "flac",
            &item.artist,
            &item.title,
            &item.album,
        );
        let mut cmd = std::process::Command::new(&ffmpeg);
        cmd.args(&args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
        let _ = std::fs::remove_file(&raw_in);
        if let Some(cp) = cover_tmp {
            let _ = std::fs::remove_file(cp);
        }
        if ok && part.is_file() {
            let _ = std::fs::remove_file(&final_path);
            std::fs::rename(&part, &final_path)?;
            crate::downloads::register_external(item.to_track(), final_path.clone(), item.duration_secs as u64 * 1000);
            crate::local::add(vec![final_path.clone()]);
            return Ok(final_path);
        }
        let _ = std::fs::remove_file(&part);
    }

    let fallback_path = dest_dir.join(format!("{stem}.{raw_ext}"));
    std::fs::write(&fallback_path, &bytes)?;
    crate::downloads::register_external(item.to_track(), fallback_path.clone(), item.duration_secs as u64 * 1000);
    crate::local::add(vec![fallback_path.clone()]);
    Ok(fallback_path)
}

/// Derives Deezer's 16-byte Blowfish key for `sng_id`:
/// `key[i] = md5_hex[i] ^ md5_hex[i + 16] ^ b"g4el58wc0zvf9na1"[i]`.
pub fn derive_deezer_bf_key(sng_id: &str) -> [u8; 16] {
    let md5 = md5_hex(sng_id.as_bytes());
    let mb = md5.as_bytes();
    const SECRET: &[u8; 16] = b"g4el58wc0zvf9na1";
    let mut key = [0u8; 16];
    for i in 0..16 {
        key[i] = mb[i] ^ mb[i + 16] ^ SECRET[i];
    }
    key
}

pub struct BlowfishCipher {
    p: [u32; 18],
    s: [[u32; 256]; 4],
}

impl BlowfishCipher {
    pub fn new(key: &[u8]) -> Self {
        let mut bf = Self { p: BF_P_INIT, s: BF_S_INIT };
        let klen = key.len().max(1);
        let mut j = 0usize;
        for i in 0..18 {
            let mut data = 0u32;
            for _ in 0..4 {
                data = (data << 8) | (key[j] as u32);
                j = (j + 1) % klen;
            }
            bf.p[i] ^= data;
        }
        let (mut l, mut r) = (0u32, 0u32);
        for i in (0..18).step_by(2) {
            (l, r) = bf.encrypt_block(l, r);
            bf.p[i] = l;
            bf.p[i + 1] = r;
        }
        for bi in 0..4 {
            for i in (0..256).step_by(2) {
                (l, r) = bf.encrypt_block(l, r);
                bf.s[bi][i] = l;
                bf.s[bi][i + 1] = r;
            }
        }
        bf
    }

    #[inline]
    fn f(&self, x: u32) -> u32 {
        let a = ((x >> 24) & 0xff) as usize;
        let b = ((x >> 16) & 0xff) as usize;
        let c = ((x >> 8) & 0xff) as usize;
        let d = (x & 0xff) as usize;
        (self.s[0][a].wrapping_add(self.s[1][b]) ^ self.s[2][c]).wrapping_add(self.s[3][d])
    }

    pub fn encrypt_block(&self, mut l: u32, mut r: u32) -> (u32, u32) {
        for i in 0..16 {
            l ^= self.p[i];
            r ^= self.f(l);
            std::mem::swap(&mut l, &mut r);
        }
        std::mem::swap(&mut l, &mut r);
        r ^= self.p[16];
        l ^= self.p[17];
        (l, r)
    }

    pub fn decrypt_block(&self, mut l: u32, mut r: u32) -> (u32, u32) {
        for i in (2..18).rev() {
            l ^= self.p[i];
            r ^= self.f(l);
            std::mem::swap(&mut l, &mut r);
        }
        std::mem::swap(&mut l, &mut r);
        r ^= self.p[1];
        l ^= self.p[0];
        (l, r)
    }

    pub fn encrypt_cbc_in_place(&self, chunk: &mut [u8], iv: [u8; 8]) {
        let mut prev_l = u32::from_be_bytes([iv[0], iv[1], iv[2], iv[3]]);
        let mut prev_r = u32::from_be_bytes([iv[4], iv[5], iv[6], iv[7]]);
        for blk in chunk.chunks_exact_mut(8) {
            let l = u32::from_be_bytes([blk[0], blk[1], blk[2], blk[3]]) ^ prev_l;
            let r = u32::from_be_bytes([blk[4], blk[5], blk[6], blk[7]]) ^ prev_r;
            let (cl, cr) = self.encrypt_block(l, r);
            blk[0..4].copy_from_slice(&cl.to_be_bytes());
            blk[4..8].copy_from_slice(&cr.to_be_bytes());
            prev_l = cl;
            prev_r = cr;
        }
    }

    pub fn decrypt_cbc_in_place(&self, chunk: &mut [u8], iv: [u8; 8]) {
        let mut prev_l = u32::from_be_bytes([iv[0], iv[1], iv[2], iv[3]]);
        let mut prev_r = u32::from_be_bytes([iv[4], iv[5], iv[6], iv[7]]);
        for blk in chunk.chunks_exact_mut(8) {
            let cl = u32::from_be_bytes([blk[0], blk[1], blk[2], blk[3]]);
            let cr = u32::from_be_bytes([blk[4], blk[5], blk[6], blk[7]]);
            let (dl, dr) = self.decrypt_block(cl, cr);
            let pl = dl ^ prev_l;
            let pr = dr ^ prev_r;
            blk[0..4].copy_from_slice(&pl.to_be_bytes());
            blk[4..8].copy_from_slice(&pr.to_be_bytes());
            prev_l = cl;
            prev_r = cr;
        }
    }
}

/// Decrypts Deezer's `BF_CBC_STRIPE` audio buffer in-place (every 3rd full 2048-byte chunk
/// encrypted with Blowfish-CBC, IV `[0, 1, 2, 3, 4, 5, 6, 7]` reset per chunk).
pub fn decrypt_deezer_bf_cbc_stripe(buf: &mut [u8], sng_id: &str) {
    let key = derive_deezer_bf_key(sng_id);
    let bf = BlowfishCipher::new(&key);
    const IV: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    for (idx, chunk) in buf.chunks_mut(2048).enumerate() {
        if idx.is_multiple_of(3) && chunk.len() == 2048 {
            bf.decrypt_cbc_in_place(chunk, IV);
        }
    }
}

const BF_P_INIT: [u32; 18] = [
    0x243f6a88, 0x85a308d3, 0x13198a2e, 0x03707344, 0xa4093822, 0x299f31d0,
    0x082efa98, 0xec4e6c89, 0x452821e6, 0x38d01377, 0xbe5466cf, 0x34e90c6c,
    0xc0ac29b7, 0xc97c50dd, 0x3f84d5b5, 0xb5470917, 0x9216d5d9, 0x8979fb1b,
];
const BF_S_INIT: [[u32; 256]; 4] = [
    [
        0xd1310ba6, 0x98dfb5ac, 0x2ffd72db, 0xd01adfb7, 0xb8e1afed, 0x6a267e96, 0xba7c9045, 0xf12c7f99,
        0x24a19947, 0xb3916cf7, 0x0801f2e2, 0x858efc16, 0x636920d8, 0x71574e69, 0xa458fea3, 0xf4933d7e,
        0x0d95748f, 0x728eb658, 0x718bcd58, 0x82154aee, 0x7b54a41d, 0xc25a59b5, 0x9c30d539, 0x2af26013,
        0xc5d1b023, 0x286085f0, 0xca417918, 0xb8db38ef, 0x8e79dcb0, 0x603a180e, 0x6c9e0e8b, 0xb01e8a3e,
        0xd71577c1, 0xbd314b27, 0x78af2fda, 0x55605c60, 0xe65525f3, 0xaa55ab94, 0x57489862, 0x63e81440,
        0x55ca396a, 0x2aab10b6, 0xb4cc5c34, 0x1141e8ce, 0xa15486af, 0x7c72e993, 0xb3ee1411, 0x636fbc2a,
        0x2ba9c55d, 0x741831f6, 0xce5c3e16, 0x9b87931e, 0xafd6ba33, 0x6c24cf5c, 0x7a325381, 0x28958677,
        0x3b8f4898, 0x6b4bb9af, 0xc4bfe81b, 0x66282193, 0x61d809cc, 0xfb21a991, 0x487cac60, 0x5dec8032,
        0xef845d5d, 0xe98575b1, 0xdc262302, 0xeb651b88, 0x23893e81, 0xd396acc5, 0x0f6d6ff3, 0x83f44239,
        0x2e0b4482, 0xa4842004, 0x69c8f04a, 0x9e1f9b5e, 0x21c66842, 0xf6e96c9a, 0x670c9c61, 0xabd388f0,
        0x6a51a0d2, 0xd8542f68, 0x960fa728, 0xab5133a3, 0x6eef0b6c, 0x137a3be4, 0xba3bf050, 0x7efb2a98,
        0xa1f1651d, 0x39af0176, 0x66ca593e, 0x82430e88, 0x8cee8619, 0x456f9fb4, 0x7d84a5c3, 0x3b8b5ebe,
        0xe06f75d8, 0x85c12073, 0x401a449f, 0x56c16aa6, 0x4ed3aa62, 0x363f7706, 0x1bfedf72, 0x429b023d,
        0x37d0d724, 0xd00a1248, 0xdb0fead3, 0x49f1c09b, 0x075372c9, 0x80991b7b, 0x25d479d8, 0xf6e8def7,
        0xe3fe501a, 0xb6794c3b, 0x976ce0bd, 0x04c006ba, 0xc1a94fb6, 0x409f60c4, 0x5e5c9ec2, 0x196a2463,
        0x68fb6faf, 0x3e6c53b5, 0x1339b2eb, 0x3b52ec6f, 0x6dfc511f, 0x9b30952c, 0xcc814544, 0xaf5ebd09,
        0xbee3d004, 0xde334afd, 0x660f2807, 0x192e4bb3, 0xc0cba857, 0x45c8740f, 0xd20b5f39, 0xb9d3fbdb,
        0x5579c0bd, 0x1a60320a, 0xd6a100c6, 0x402c7279, 0x679f25fe, 0xfb1fa3cc, 0x8ea5e9f8, 0xdb3222f8,
        0x3c7516df, 0xfd616b15, 0x2f501ec8, 0xad0552ab, 0x323db5fa, 0xfd238760, 0x53317b48, 0x3e00df82,
        0x9e5c57bb, 0xca6f8ca0, 0x1a87562e, 0xdf1769db, 0xd542a8f6, 0x287effc3, 0xac6732c6, 0x8c4f5573,
        0x695b27b0, 0xbbca58c8, 0xe1ffa35d, 0xb8f011a0, 0x10fa3d98, 0xfd2183b8, 0x4afcb56c, 0x2dd1d35b,
        0x9a53e479, 0xb6f84565, 0xd28e49bc, 0x4bfb9790, 0xe1ddf2da, 0xa4cb7e33, 0x62fb1341, 0xcee4c6e8,
        0xef20cada, 0x36774c01, 0xd07e9efe, 0x2bf11fb4, 0x95dbda4d, 0xae909198, 0xeaad8e71, 0x6b93d5a0,
        0xd08ed1d0, 0xafc725e0, 0x8e3c5b2f, 0x8e7594b7, 0x8ff6e2fb, 0xf2122b64, 0x8888b812, 0x900df01c,
        0x4fad5ea0, 0x688fc31c, 0xd1cff191, 0xb3a8c1ad, 0x2f2f2218, 0xbe0e1777, 0xea752dfe, 0x8b021fa1,
        0xe5a0cc0f, 0xb56f74e8, 0x18acf3d6, 0xce89e299, 0xb4a84fe0, 0xfd13e0b7, 0x7cc43b81, 0xd2ada8d9,
        0x165fa266, 0x80957705, 0x93cc7314, 0x211a1477, 0xe6ad2065, 0x77b5fa86, 0xc75442f5, 0xfb9d35cf,
        0xebcdaf0c, 0x7b3e89a0, 0xd6411bd3, 0xae1e7e49, 0x00250e2d, 0x2071b35e, 0x226800bb, 0x57b8e0af,
        0x2464369b, 0xf009b91e, 0x5563911d, 0x59dfa6aa, 0x78c14389, 0xd95a537f, 0x207d5ba2, 0x02e5b9c5,
        0x83260376, 0x6295cfa9, 0x11c81968, 0x4e734a41, 0xb3472dca, 0x7b14a94a, 0x1b510052, 0x9a532915,
        0xd60f573f, 0xbc9bc6e4, 0x2b60a476, 0x81e67400, 0x08ba6fb5, 0x571be91f, 0xf296ec6b, 0x2a0dd915,
        0xb6636521, 0xe7b9f9b6, 0xff34052e, 0xc5855664, 0x53b02d5d, 0xa99f8fa1, 0x08ba4799, 0x6e85076a,
    ],
    [
        0x4b7a70e9, 0xb5b32944, 0xdb75092e, 0xc4192623, 0xad6ea6b0, 0x49a7df7d, 0x9cee60b8, 0x8fedb266,
        0xecaa8c71, 0x699a17ff, 0x5664526c, 0xc2b19ee1, 0x193602a5, 0x75094c29, 0xa0591340, 0xe4183a3e,
        0x3f54989a, 0x5b429d65, 0x6b8fe4d6, 0x99f73fd6, 0xa1d29c07, 0xefe830f5, 0x4d2d38e6, 0xf0255dc1,
        0x4cdd2086, 0x8470eb26, 0x6382e9c6, 0x021ecc5e, 0x09686b3f, 0x3ebaefc9, 0x3c971814, 0x6b6a70a1,
        0x687f3584, 0x52a0e286, 0xb79c5305, 0xaa500737, 0x3e07841c, 0x7fdeae5c, 0x8e7d44ec, 0x5716f2b8,
        0xb03ada37, 0xf0500c0d, 0xf01c1f04, 0x0200b3ff, 0xae0cf51a, 0x3cb574b2, 0x25837a58, 0xdc0921bd,
        0xd19113f9, 0x7ca92ff6, 0x94324773, 0x22f54701, 0x3ae5e581, 0x37c2dadc, 0xc8b57634, 0x9af3dda7,
        0xa9446146, 0x0fd0030e, 0xecc8c73e, 0xa4751e41, 0xe238cd99, 0x3bea0e2f, 0x3280bba1, 0x183eb331,
        0x4e548b38, 0x4f6db908, 0x6f420d03, 0xf60a04bf, 0x2cb81290, 0x24977c79, 0x5679b072, 0xbcaf89af,
        0xde9a771f, 0xd9930810, 0xb38bae12, 0xdccf3f2e, 0x5512721f, 0x2e6b7124, 0x501adde6, 0x9f84cd87,
        0x7a584718, 0x7408da17, 0xbc9f9abc, 0xe94b7d8c, 0xec7aec3a, 0xdb851dfa, 0x63094366, 0xc464c3d2,
        0xef1c1847, 0x3215d908, 0xdd433b37, 0x24c2ba16, 0x12a14d43, 0x2a65c451, 0x50940002, 0x133ae4dd,
        0x71dff89e, 0x10314e55, 0x81ac77d6, 0x5f11199b, 0x043556f1, 0xd7a3c76b, 0x3c11183b, 0x5924a509,
        0xf28fe6ed, 0x97f1fbfa, 0x9ebabf2c, 0x1e153c6e, 0x86e34570, 0xeae96fb1, 0x860e5e0a, 0x5a3e2ab3,
        0x771fe71c, 0x4e3d06fa, 0x2965dcb9, 0x99e71d0f, 0x803e89d6, 0x5266c825, 0x2e4cc978, 0x9c10b36a,
        0xc6150eba, 0x94e2ea78, 0xa5fc3c53, 0x1e0a2df4, 0xf2f74ea7, 0x361d2b3d, 0x1939260f, 0x19c27960,
        0x5223a708, 0xf71312b6, 0xebadfe6e, 0xeac31f66, 0xe3bc4595, 0xa67bc883, 0xb17f37d1, 0x018cff28,
        0xc332ddef, 0xbe6c5aa5, 0x65582185, 0x68ab9802, 0xeecea50f, 0xdb2f953b, 0x2aef7dad, 0x5b6e2f84,
        0x1521b628, 0x29076170, 0xecdd4775, 0x619f1510, 0x13cca830, 0xeb61bd96, 0x0334fe1e, 0xaa0363cf,
        0xb5735c90, 0x4c70a239, 0xd59e9e0b, 0xcbaade14, 0xeecc86bc, 0x60622ca7, 0x9cab5cab, 0xb2f3846e,
        0x648b1eaf, 0x19bdf0ca, 0xa02369b9, 0x655abb50, 0x40685a32, 0x3c2ab4b3, 0x319ee9d5, 0xc021b8f7,
        0x9b540b19, 0x875fa099, 0x95f7997e, 0x623d7da8, 0xf837889a, 0x97e32d77, 0x11ed935f, 0x16681281,
        0x0e358829, 0xc7e61fd6, 0x96dedfa1, 0x7858ba99, 0x57f584a5, 0x1b227263, 0x9b83c3ff, 0x1ac24696,
        0xcdb30aeb, 0x532e3054, 0x8fd948e4, 0x6dbc3128, 0x58ebf2ef, 0x34c6ffea, 0xfe28ed61, 0xee7c3c73,
        0x5d4a14d9, 0xe864b7e3, 0x42105d14, 0x203e13e0, 0x45eee2b6, 0xa3aaabea, 0xdb6c4f15, 0xfacb4fd0,
        0xc742f442, 0xef6abbb5, 0x654f3b1d, 0x41cd2105, 0xd81e799e, 0x86854dc7, 0xe44b476a, 0x3d816250,
        0xcf62a1f2, 0x5b8d2646, 0xfc8883a0, 0xc1c7b6a3, 0x7f1524c3, 0x69cb7492, 0x47848a0b, 0x5692b285,
        0x095bbf00, 0xad19489d, 0x1462b174, 0x23820e00, 0x58428d2a, 0x0c55f5ea, 0x1dadf43e, 0x233f7061,
        0x3372f092, 0x8d937e41, 0xd65fecf1, 0x6c223bdb, 0x7cde3759, 0xcbee7460, 0x4085f2a7, 0xce77326e,
        0xa6078084, 0x19f8509e, 0xe8efd855, 0x61d99735, 0xa969a7aa, 0xc50c06c2, 0x5a04abfc, 0x800bcadc,
        0x9e447a2e, 0xc3453484, 0xfdd56705, 0x0e1e9ec9, 0xdb73dbd3, 0x105588cd, 0x675fda79, 0xe3674340,
        0xc5c43465, 0x713e38d8, 0x3d28f89e, 0xf16dff20, 0x153e21e7, 0x8fb03d4a, 0xe6e39f2b, 0xdb83adf7,
    ],
    [
        0xe93d5a68, 0x948140f7, 0xf64c261c, 0x94692934, 0x411520f7, 0x7602d4f7, 0xbcf46b2e, 0xd4a20068,
        0xd4082471, 0x3320f46a, 0x43b7d4b7, 0x500061af, 0x1e39f62e, 0x97244546, 0x14214f74, 0xbf8b8840,
        0x4d95fc1d, 0x96b591af, 0x70f4ddd3, 0x66a02f45, 0xbfbc09ec, 0x03bd9785, 0x7fac6dd0, 0x31cb8504,
        0x96eb27b3, 0x55fd3941, 0xda2547e6, 0xabca0a9a, 0x28507825, 0x530429f4, 0x0a2c86da, 0xe9b66dfb,
        0x68dc1462, 0xd7486900, 0x680ec0a4, 0x27a18dee, 0x4f3ffea2, 0xe887ad8c, 0xb58ce006, 0x7af4d6b6,
        0xaace1e7c, 0xd3375fec, 0xce78a399, 0x406b2a42, 0x20fe9e35, 0xd9f385b9, 0xee39d7ab, 0x3b124e8b,
        0x1dc9faf7, 0x4b6d1856, 0x26a36631, 0xeae397b2, 0x3a6efa74, 0xdd5b4332, 0x6841e7f7, 0xca7820fb,
        0xfb0af54e, 0xd8feb397, 0x454056ac, 0xba489527, 0x55533a3a, 0x20838d87, 0xfe6ba9b7, 0xd096954b,
        0x55a867bc, 0xa1159a58, 0xcca92963, 0x99e1db33, 0xa62a4a56, 0x3f3125f9, 0x5ef47e1c, 0x9029317c,
        0xfdf8e802, 0x04272f70, 0x80bb155c, 0x05282ce3, 0x95c11548, 0xe4c66d22, 0x48c1133f, 0xc70f86dc,
        0x07f9c9ee, 0x41041f0f, 0x404779a4, 0x5d886e17, 0x325f51eb, 0xd59bc0d1, 0xf2bcc18f, 0x41113564,
        0x257b7834, 0x602a9c60, 0xdff8e8a3, 0x1f636c1b, 0x0e12b4c2, 0x02e1329e, 0xaf664fd1, 0xcad18115,
        0x6b2395e0, 0x333e92e1, 0x3b240b62, 0xeebeb922, 0x85b2a20e, 0xe6ba0d99, 0xde720c8c, 0x2da2f728,
        0xd0127845, 0x95b794fd, 0x647d0862, 0xe7ccf5f0, 0x5449a36f, 0x877d48fa, 0xc39dfd27, 0xf33e8d1e,
        0x0a476341, 0x992eff74, 0x3a6f6eab, 0xf4f8fd37, 0xa812dc60, 0xa1ebddf8, 0x991be14c, 0xdb6e6b0d,
        0xc67b5510, 0x6d672c37, 0x2765d43b, 0xdcd0e804, 0xf1290dc7, 0xcc00ffa3, 0xb5390f92, 0x690fed0b,
        0x667b9ffb, 0xcedb7d9c, 0xa091cf0b, 0xd9155ea3, 0xbb132f88, 0x515bad24, 0x7b9479bf, 0x763bd6eb,
        0x37392eb3, 0xcc115979, 0x8026e297, 0xf42e312d, 0x6842ada7, 0xc66a2b3b, 0x12754ccc, 0x782ef11c,
        0x6a124237, 0xb79251e7, 0x06a1bbe6, 0x4bfb6350, 0x1a6b1018, 0x11caedfa, 0x3d25bdd8, 0xe2e1c3c9,
        0x44421659, 0x0a121386, 0xd90cec6e, 0xd5abea2a, 0x64af674e, 0xda86a85f, 0xbebfe988, 0x64e4c3fe,
        0x9dbc8057, 0xf0f7c086, 0x60787bf8, 0x6003604d, 0xd1fd8346, 0xf6381fb0, 0x7745ae04, 0xd736fccc,
        0x83426b33, 0xf01eab71, 0xb0804187, 0x3c005e5f, 0x77a057be, 0xbde8ae24, 0x55464299, 0xbf582e61,
        0x4e58f48f, 0xf2ddfda2, 0xf474ef38, 0x8789bdc2, 0x5366f9c3, 0xc8b38e74, 0xb475f255, 0x46fcd9b9,
        0x7aeb2661, 0x8b1ddf84, 0x846a0e79, 0x915f95e2, 0x466e598e, 0x20b45770, 0x8cd55591, 0xc902de4c,
        0xb90bace1, 0xbb8205d0, 0x11a86248, 0x7574a99e, 0xb77f19b6, 0xe0a9dc09, 0x662d09a1, 0xc4324633,
        0xe85a1f02, 0x09f0be8c, 0x4a99a025, 0x1d6efe10, 0x1ab93d1d, 0x0ba5a4df, 0xa186f20f, 0x2868f169,
        0xdcb7da83, 0x573906fe, 0xa1e2ce9b, 0x4fcd7f52, 0x50115e01, 0xa70683fa, 0xa002b5c4, 0x0de6d027,
        0x9af88c27, 0x773f8641, 0xc3604c06, 0x61a806b5, 0xf0177a28, 0xc0f586e0, 0x006058aa, 0x30dc7d62,
        0x11e69ed7, 0x2338ea63, 0x53c2dd94, 0xc2c21634, 0xbbcbee56, 0x90bcb6de, 0xebfc7da1, 0xce591d76,
        0x6f05e409, 0x4b7c0188, 0x39720a3d, 0x7c927c24, 0x86e3725f, 0x724d9db9, 0x1ac15bb4, 0xd39eb8fc,
        0xed545578, 0x08fca5b5, 0xd83d7cd3, 0x4dad0fc4, 0x1e50ef5e, 0xb161e6f8, 0xa28514d9, 0x6c51133c,
        0x6fd5c7e7, 0x56e14ec4, 0x362abfce, 0xddc6c837, 0xd79a3234, 0x92638212, 0x670efa8e, 0x406000e0,
    ],
    [
        0x3a39ce37, 0xd3faf5cf, 0xabc27737, 0x5ac52d1b, 0x5cb0679e, 0x4fa33742, 0xd3822740, 0x99bc9bbe,
        0xd5118e9d, 0xbf0f7315, 0xd62d1c7e, 0xc700c47b, 0xb78c1b6b, 0x21a19045, 0xb26eb1be, 0x6a366eb4,
        0x5748ab2f, 0xbc946e79, 0xc6a376d2, 0x6549c2c8, 0x530ff8ee, 0x468dde7d, 0xd5730a1d, 0x4cd04dc6,
        0x2939bbdb, 0xa9ba4650, 0xac9526e8, 0xbe5ee304, 0xa1fad5f0, 0x6a2d519a, 0x63ef8ce2, 0x9a86ee22,
        0xc089c2b8, 0x43242ef6, 0xa51e03aa, 0x9cf2d0a4, 0x83c061ba, 0x9be96a4d, 0x8fe51550, 0xba645bd6,
        0x2826a2f9, 0xa73a3ae1, 0x4ba99586, 0xef5562e9, 0xc72fefd3, 0xf752f7da, 0x3f046f69, 0x77fa0a59,
        0x80e4a915, 0x87b08601, 0x9b09e6ad, 0x3b3ee593, 0xe990fd5a, 0x9e34d797, 0x2cf0b7d9, 0x022b8b51,
        0x96d5ac3a, 0x017da67d, 0xd1cf3ed6, 0x7c7d2d28, 0x1f9f25cf, 0xadf2b89b, 0x5ad6b472, 0x5a88f54c,
        0xe029ac71, 0xe019a5e6, 0x47b0acfd, 0xed93fa9b, 0xe8d3c48d, 0x283b57cc, 0xf8d56629, 0x79132e28,
        0x785f0191, 0xed756055, 0xf7960e44, 0xe3d35e8c, 0x15056dd4, 0x88f46dba, 0x03a16125, 0x0564f0bd,
        0xc3eb9e15, 0x3c9057a2, 0x97271aec, 0xa93a072a, 0x1b3f6d9b, 0x1e6321f5, 0xf59c66fb, 0x26dcf319,
        0x7533d928, 0xb155fdf5, 0x03563482, 0x8aba3cbb, 0x28517711, 0xc20ad9f8, 0xabcc5167, 0xccad925f,
        0x4de81751, 0x3830dc8e, 0x379d5862, 0x9320f991, 0xea7a90c2, 0xfb3e7bce, 0x5121ce64, 0x774fbe32,
        0xa8b6e37e, 0xc3293d46, 0x48de5369, 0x6413e680, 0xa2ae0810, 0xdd6db224, 0x69852dfd, 0x09072166,
        0xb39a460a, 0x6445c0dd, 0x586cdecf, 0x1c20c8ae, 0x5bbef7dd, 0x1b588d40, 0xccd2017f, 0x6bb4e3bb,
        0xdda26a7e, 0x3a59ff45, 0x3e350a44, 0xbcb4cdd5, 0x72eacea8, 0xfa6484bb, 0x8d6612ae, 0xbf3c6f47,
        0xd29be463, 0x542f5d9e, 0xaec2771b, 0xf64e6370, 0x740e0d8d, 0xe75b1357, 0xf8721671, 0xaf537d5d,
        0x4040cb08, 0x4eb4e2cc, 0x34d2466a, 0x0115af84, 0xe1b00428, 0x95983a1d, 0x06b89fb4, 0xce6ea048,
        0x6f3f3b82, 0x3520ab82, 0x011a1d4b, 0x277227f8, 0x611560b1, 0xe7933fdc, 0xbb3a792b, 0x344525bd,
        0xa08839e1, 0x51ce794b, 0x2f32c9b7, 0xa01fbac9, 0xe01cc87e, 0xbcc7d1f6, 0xcf0111c3, 0xa1e8aac7,
        0x1a908749, 0xd44fbd9a, 0xd0dadecb, 0xd50ada38, 0x0339c32a, 0xc6913667, 0x8df9317c, 0xe0b12b4f,
        0xf79e59b7, 0x43f5bb3a, 0xf2d519ff, 0x27d9459c, 0xbf97222c, 0x15e6fc2a, 0x0f91fc71, 0x9b941525,
        0xfae59361, 0xceb69ceb, 0xc2a86459, 0x12baa8d1, 0xb6c1075e, 0xe3056a0c, 0x10d25065, 0xcb03a442,
        0xe0ec6e0e, 0x1698db3b, 0x4c98a0be, 0x3278e964, 0x9f1f9532, 0xe0d392df, 0xd3a0342b, 0x8971f21e,
        0x1b0a7441, 0x4ba3348c, 0xc5be7120, 0xc37632d8, 0xdf359f8d, 0x9b992f2e, 0xe60b6f47, 0x0fe3f11d,
        0xe54cda54, 0x1edad891, 0xce6279cf, 0xcd3e7e6f, 0x1618b166, 0xfd2c1d05, 0x848fd2c5, 0xf6fb2299,
        0xf523f357, 0xa6327623, 0x93a83531, 0x56cccd02, 0xacf08162, 0x5a75ebb5, 0x6e163697, 0x88d273cc,
        0xde966292, 0x81b949d0, 0x4c50901b, 0x71c65614, 0xe6c6c7bd, 0x327a140a, 0x45e1d006, 0xc3f27b9a,
        0xc9aa53fd, 0x62a80f00, 0xbb25bfe2, 0x35bdd2f6, 0x71126905, 0xb2040222, 0xb6cbcf7c, 0xcd769c2b,
        0x53113ec0, 0x1640e3d3, 0x38abbd60, 0x2547adf0, 0xba38209c, 0xf746ce76, 0x77afa1c5, 0x20756060,
        0x85cbfe4e, 0x8ae88dd8, 0x7aaaf9b0, 0x4cf9aa7e, 0x1948c25c, 0x02fb8a8c, 0x01c36ae4, 0xd6ebe1f9,
        0x90d4f869, 0xa65cdea0, 0x3f09252d, 0xc208e69f, 0xb74e6132, 0xce77e25b, 0x578fdfe3, 0x3ac372e6,
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qobuz_bundle_extracts_script_and_distant_timezone_secret() {
        let html = r#"<link rel="icon" href="/resources/1.0/favicon.ico"><script src="/resources/7.1.0-b011/bundle.js"></script>"#;
        assert_eq!(extract_qobuz_bundle_path(html).as_deref(), Some("/resources/7.1.0-b011/bundle.js"));

        // Construct a valid 32-hex secret base64-encoded + 44 trailing junk bytes split across seed, info, extras
        let secret_hex = "0123456789abcdef0123456789abcdef";
        let b64 = base64::engine::general_purpose::STANDARD.encode(secret_hex);
        let full = format!("{b64}{}", "X".repeat(44));
        let (seed, rest) = full.split_at(12);
        let (info, extras) = rest.split_at(20);
        let filler = "a".repeat(20_000);
        let bundle = format!(
            r#"production:{{api:{{appId:"950096963"}}}},initialSeed("{seed}",window.utimezone.berlin){filler}{{name:"Europe/Berlin",info:"{info}",extras:"{extras}"}}"#
        );
        let (app_id, secrets) = parse_qobuz_bundle(&bundle).expect("parsed");
        assert_eq!(app_id, "950096963");
        assert_eq!(secrets, vec![secret_hex.to_owned()]);
    }

    #[test]
    fn deezer_blowfish_stripe_roundtrip() {
        let sng_id = "3135556";
        let key = derive_deezer_bf_key(sng_id);
        let bf = BlowfishCipher::new(&key);
        let orig = vec![0xABu8; 2048 * 4];
        let mut buf = orig.clone();
        bf.encrypt_cbc_in_place(&mut buf[0..2048], [0, 1, 2, 3, 4, 5, 6, 7]);
        bf.encrypt_cbc_in_place(&mut buf[6144..8192], [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_ne!(buf, orig);
        decrypt_deezer_bf_cbc_stripe(&mut buf, sng_id);
        assert_eq!(buf, orig);
    }
}
