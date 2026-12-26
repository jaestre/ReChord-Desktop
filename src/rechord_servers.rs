//! Native Jellyfin (ported from ReChord Android `JellyfinClient.kt` & `JellyfinConfig.kt`)
//! and Plex Media Server integration for sourcing, searching, and bit-perfect streaming of
//! personal Hi-Res / FLAC / DSD music libraries directly inside ReChord Desktop.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Link, Thumb, Track};
use crate::stream::{Format, Shared};

pub const JELLYFIN_PREFIX: &str = "jellyfin:";
pub const PLEX_PREFIX: &str = "plex:";
const BROWSER_UA: &str = "ReChord-Desktop/4.0.0";
const JELLYFIN_PAGE_SIZE: usize = 500;
const JELLYFIN_MAX_ITEMS: usize = 10_000;

pub fn is_server_id(id: &str) -> bool {
    id.starts_with(JELLYFIN_PREFIX) || id.starts_with(PLEX_PREFIX)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JellyfinVaultSession {
    pub server_url: String,
    pub user_id: String,
    pub access_token: String,
    pub server_name: String,
    pub username: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PlexVaultSession {
    pub server_url: String,
    pub token: String,
    pub server_name: String,
}

#[derive(Debug, Clone)]
pub struct ServerTrack {
    pub track: Track,
    pub codec: String,
    pub bitrate_kbps: u32,
    pub sample_rate_hz: u32,
    pub bit_depth: Option<u8>,
}

/// Normalizes a Jellyfin/Plex server URL (adds `http://` if scheme omitted, trims trailing slashes).
pub fn normalize_server_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    }
}

fn clean_header_val(v: &str) -> String {
    v.replace(['"', '\r', '\n'], "")
}

pub fn jellyfin_auth_header(device_id: &str, token: Option<&str>) -> String {
    let dev = clean_header_val(if device_id.is_empty() { "rechord-desktop" } else { device_id });
    let base = format!(
        "MediaBrowser Client=\"ReChord\", Device=\"Desktop\", DeviceId=\"{dev}\", Version=\"4.0.0\""
    );
    match token.filter(|t| !t.trim().is_empty()) {
        Some(t) => format!("{base}, Token=\"{}\"", clean_header_val(t.trim())),
        None => base,
    }
}

pub fn load_jellyfin_session(data_dir: &Path) -> Option<JellyfinVaultSession> {
    let raw = crate::vault::get("rechord_jellyfin", data_dir)?;
    serde_json::from_slice(&raw).ok()
}

pub fn save_jellyfin_session(data_dir: &Path, s: &JellyfinVaultSession) {
    if let Ok(bytes) = serde_json::to_vec(s) {
        let _ = crate::vault::set("rechord_jellyfin", data_dir, &bytes);
    }
}

pub fn delete_jellyfin_session(data_dir: &Path) {
    crate::vault::delete("rechord_jellyfin", data_dir);
}

pub fn load_plex_session(data_dir: &Path) -> Option<PlexVaultSession> {
    let raw = crate::vault::get("rechord_plex", data_dir)?;
    serde_json::from_slice(&raw).ok()
}

pub fn save_plex_session(data_dir: &Path, s: &PlexVaultSession) {
    if let Ok(bytes) = serde_json::to_vec(s) {
        let _ = crate::vault::set("rechord_plex", data_dir, &bytes);
    }
}

pub fn delete_plex_session(data_dir: &Path) {
    crate::vault::delete("rechord_plex", data_dir);
}

/// Binds a Jellyfin account directly from the JSON payload captured by the native WebView2 login window.
pub async fn jellyfin_bind_from_capture(
    http: &reqwest::Client,
    payload_json: &str,
    fallback_url: &str,
) -> Result<JellyfinVaultSession, String> {
    let val: Value = serde_json::from_str(payload_json)
        .map_err(|e| format!("Invalid Jellyfin web login capture: {e}"))?;
    let token = val
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Captured Jellyfin session missing AccessToken.".to_owned())?
        .trim()
        .to_owned();
    let user_id = val
        .get("userId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Captured Jellyfin session missing UserId.".to_owned())?
        .trim()
        .to_owned();
    let raw_url = val
        .get("url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_url);
    let base = normalize_server_url(raw_url);
    if base.is_empty() {
        return Err("Jellyfin server URL is missing.".to_owned());
    }
    let device_id = format!("rechord-pc-{:x}", std::process::id());
    let auth_hdr = jellyfin_auth_header(&device_id, Some(&token));
    let mut server_name = val
        .get("serverName")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    if server_name.is_empty() {
        server_name = match http
            .get(format!("{base}/System/Info/Public"))
            .timeout(Duration::from_secs(6))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("ServerName").and_then(|s| s.as_str()).map(str::to_owned))
                .unwrap_or_else(|| "Jellyfin Server".to_owned()),
            _ => "Jellyfin Server".to_owned(),
        };
    }
    let mut username = val
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    if username.is_empty() {
        username = match http
            .get(format!("{base}/Users/{user_id}"))
            .timeout(Duration::from_secs(6))
            .header("User-Agent", BROWSER_UA)
            .header("Authorization", &auth_hdr)
            .header("X-Emby-Token", &token)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("Name").and_then(|s| s.as_str()).map(str::to_owned))
                .unwrap_or_else(|| "Jellyfin User".to_owned()),
            _ => "Jellyfin User".to_owned(),
        };
    }
    Ok(JellyfinVaultSession {
        server_url: base,
        user_id,
        access_token: token,
        server_name,
        username,
        device_id,
    })
}

pub const PLEX_CLIENT_ID: &str = "rechord-desktop-v4";

#[derive(Clone, Debug)]
pub struct PlexPin {
    pub id: u64,
    pub code: String,
    pub auth_url: String,
}

/// Starts Plex's official first-party OAuth PIN flow (`POST https://plex.tv/api/v2/pins?strong=true`).
pub async fn plex_start_pin(http: &reqwest::Client) -> Result<PlexPin, String> {
    let resp = http
        .post("https://plex.tv/api/v2/pins?strong=true")
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("X-Plex-Product", "ReChord")
        .header("X-Plex-Version", "1.20.0")
        .header("X-Plex-Client-Identifier", PLEX_CLIENT_ID)
        .header("X-Plex-Platform", "Windows")
        .header("X-Plex-Device", "PC")
        .header("X-Plex-Device-Name", "ReChord Desktop")
        .send()
        .await
        .map_err(|e| format!("Could not reach plex.tv to start sign-in: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Plex OAuth PIN request failed (HTTP {}).", resp.status().as_u16()));
    }
    let val: Value = resp.json().await.map_err(|e| format!("Invalid Plex PIN JSON: {e}"))?;
    let id = val.get("id").and_then(|v| v.as_u64()).ok_or_else(|| "Plex PIN response missing id.".to_owned())?;
    let code = val
        .get("code")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Plex PIN response missing code.".to_owned())?
        .to_owned();
    let auth_url = format!(
        "https://app.plex.tv/auth#?clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D=ReChord",
        encode_q(PLEX_CLIENT_ID),
        encode_q(&code),
    );
    Ok(PlexPin { id, code, auth_url })
}

/// Polls Plex's OAuth PIN endpoint (`GET https://plex.tv/api/v2/pins/{id}?code={code}`).
pub async fn plex_poll_pin(http: &reqwest::Client, pin_id: u64, pin_code: &str) -> Result<Option<String>, String> {
    let url = format!("https://plex.tv/api/v2/pins/{pin_id}?code={}", encode_q(pin_code));
    let resp = http
        .get(&url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("X-Plex-Product", "ReChord")
        .header("X-Plex-Client-Identifier", PLEX_CLIENT_ID)
        .send()
        .await
        .map_err(|e| format!("Plex PIN poll error: {e}"))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let val: Value = resp.json().await.map_err(|e| format!("Invalid Plex PIN poll JSON: {e}"))?;
    let tok = val
        .get("authToken")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok(tok)
}

#[cfg(windows)]
fn read_windows_local_plex_token() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Plex, Inc.\Plex Media Server"),
            w!("PlexOnlineToken"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if ok.is_err() || len < 4 {
        return None;
    }
    let words = (len as usize / 2).saturating_sub(1).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..words]).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

#[cfg(not(windows))]
fn read_windows_local_plex_token() -> Option<String> {
    None
}

fn xml_attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

fn parse_plex_xml_resources(xml: &str, fallback_tok: &str) -> Vec<(bool, bool, String, String, String)> {
    let mut out = Vec::new();
    for dev in xml.split("<Device ").skip(1) {
        let Some(dev_end) = dev.find("</Device>").or_else(|| dev.find("/>")) else {
            continue;
        };
        let block = &dev[..dev_end];
        let head = &block[..block.find('>').unwrap_or(block.len())];
        if !xml_attr(head, "provides").unwrap_or("").contains("server") {
            continue;
        }
        let srv_name = xml_attr(head, "name").unwrap_or("Plex Media Server").to_owned();
        let srv_tok = xml_attr(head, "accessToken").filter(|s| !s.is_empty()).unwrap_or(fallback_tok).to_owned();
        let owned = xml_attr(head, "owned").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        for conn in block.split("<Connection ").skip(1) {
            let ctag = &conn[..conn.find("/>").or_else(|| conn.find('>')).unwrap_or(conn.len())];
            let Some(uri) = xml_attr(ctag, "uri").filter(|s| !s.is_empty()) else {
                continue;
            };
            let local = xml_attr(ctag, "local").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let relay = xml_attr(ctag, "relay").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            out.push((owned, local && !relay, uri.trim_end_matches('/').to_owned(), srv_tok.clone(), srv_name.clone()));
        }
    }
    out
}

fn append_plex_token(url: &str, token: &str) -> String {
    let tok = token.trim();
    if tok.is_empty() {
        return url.to_owned();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}X-Plex-Token={}", encode_q(tok))
}

async fn probe_plex_direct(http: &reqwest::Client, base: &str, tokens: &[String]) -> Result<Option<PlexVaultSession>, Option<u16>> {
    let mut last_status = None;
    for t in tokens {
        let mut req = http
            .get(format!("{base}/library/sections"))
            .timeout(Duration::from_secs(4))
            .header("User-Agent", BROWSER_UA)
            .header("Accept", "application/json");
        if !t.is_empty() {
            req = req.header("X-Plex-Token", t.as_str());
        }
        match req.send().await {
            Ok(r) if r.status().is_success() => {
                let mut name_req = http
                    .get(format!("{base}/"))
                    .timeout(Duration::from_secs(4))
                    .header("User-Agent", BROWSER_UA)
                    .header("Accept", "application/json");
                if !t.is_empty() {
                    name_req = name_req.header("X-Plex-Token", t.as_str());
                }
                let srv_name = match name_req.send().await {
                    Ok(nr) if nr.status().is_success() => nr
                        .json::<Value>()
                        .await
                        .ok()
                        .and_then(|v| v.pointer("/MediaContainer/friendlyName").and_then(|s| s.as_str()).map(str::to_owned))
                        .unwrap_or_else(|| "Local Plex Server".to_owned()),
                    _ => "Local Plex Server".to_owned(),
                };
                return Ok(Some(PlexVaultSession {
                    server_url: base.to_owned(),
                    token: t.clone(),
                    server_name: srv_name,
                }));
            }
            Ok(r) => last_status = Some(r.status().as_u16()),
            Err(_) => {}
        }
    }
    Err(last_status)
}

/// Discovers and binds the user's reachable Plex Media Server automatically using the account token
/// captured by WebView2 (`plex.tv` v2 JSON -> legacy v1 XML -> local `127.0.0.1:32400` / `localhost:32400` fallback).
pub async fn plex_discover_and_bind(
    http: &reqwest::Client,
    account_token: &str,
) -> Result<PlexVaultSession, String> {
    let tok = account_token.trim().trim_matches('"');
    if tok.is_empty() {
        return Err("Captured Plex token is empty.".to_owned());
    }
    let mut candidates: Vec<(bool, bool, String, String, String)> = Vec::new();
    let mut cloud_note = String::new();

    match http
        .get("https://plex.tv/api/v2/resources?includeHttps=1&includeRelay=1&includeIPv6=1")
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("X-Plex-Token", tok)
        .header("X-Plex-Client-Identifier", "rechord-desktop-v4")
        .header("X-Plex-Product", "ReChord")
        .header("X-Plex-Version", "1.20.0")
        .header("X-Plex-Platform", "Windows")
        .header("X-Plex-Device-Name", "ReChord Desktop")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(resources) = resp.json::<Value>().await {
                for res in resources.as_array().into_iter().flatten() {
                    if !res.get("provides").and_then(|v| v.as_str()).unwrap_or("").contains("server") {
                        continue;
                    }
                    let srv_name = res.get("name").and_then(|v| v.as_str()).unwrap_or("Plex Media Server").to_owned();
                    let srv_tok = res.get("accessToken").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(tok).to_owned();
                    let owned = res.get("owned").and_then(|v| v.as_bool()).unwrap_or(false);
                    for conn in res.get("connections").and_then(|v| v.as_array()).into_iter().flatten() {
                        let Some(uri) = conn.get("uri").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
                            continue;
                        };
                        let local = conn.get("local").and_then(|v| v.as_bool()).unwrap_or(false);
                        let relay = conn.get("relay").and_then(|v| v.as_bool()).unwrap_or(false);
                        candidates.push((owned, local && !relay, uri.trim_end_matches('/').to_owned(), srv_tok.clone(), srv_name.clone()));
                    }
                }
            }
        }
        Ok(resp) => cloud_note = format!("plex.tv v2 returned HTTP {}", resp.status().as_u16()),
        Err(e) => cloud_note = format!("plex.tv v2 unreachable ({e})"),
    }

    if candidates.is_empty()
        && let Ok(resp) = http
            .get("https://plex.tv/api/resources?includeHttps=1&includeRelay=1")
            .timeout(Duration::from_secs(12))
            .header("User-Agent", BROWSER_UA)
            .header("X-Plex-Token", tok)
            .header("X-Plex-Client-Identifier", "rechord-desktop-v4")
            .header("X-Plex-Product", "ReChord")
            .send()
            .await
        && resp.status().is_success()
        && let Ok(xml) = resp.text().await
    {
        candidates.extend(parse_plex_xml_resources(&xml, tok));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, _, uri, srv_tok, srv_name) in &candidates {
        let mut req = http
            .get(format!("{uri}/library/sections"))
            .timeout(Duration::from_secs(5))
            .header("Accept", "application/json");
        if !srv_tok.is_empty() {
            req = req.header("X-Plex-Token", srv_tok);
        }
        if let Ok(r) = req.send().await && r.status().is_success() {
            return Ok(PlexVaultSession {
                server_url: uri.clone(),
                token: srv_tok.clone(),
                server_name: srv_name.clone(),
            });
        }
    }

    let mut local_tokens: Vec<String> = vec![tok.to_owned()];
    if let Some(reg_tok) = read_windows_local_plex_token()
        && !local_tokens.contains(&reg_tok)
    {
        local_tokens.push(reg_tok);
    }
    local_tokens.push(String::new());
    let mut local_status = None;
    for local_url in ["http://127.0.0.1:32400", "http://localhost:32400"] {
        match probe_plex_direct(http, local_url, &local_tokens).await {
            Ok(Some(sess)) => return Ok(sess),
            Err(st) if st.is_some() => local_status = st,
            _ => {}
        }
    }

    if let Some((_, _, uri, srv_tok, srv_name)) = candidates.into_iter().next() {
        return Ok(PlexVaultSession {
            server_url: uri,
            token: srv_tok,
            server_name: srv_name,
        });
    }

    let detail = if let Some(st) = local_status {
        format!("Local server at 127.0.0.1:32400 answered HTTP {st} — sign in/claim it in Plex Settings › General or use Manual fallback.")
    } else if !cloud_note.is_empty() {
        format!("{cloud_note}; no local server reachable at 127.0.0.1:32400.")
    } else {
        "No server linked to this plex.tv account and none reachable at 127.0.0.1:32400. Claim your server in Plex Settings › General or use Manual fallback.".to_owned()
    };
    Err(format!("Signed into Plex, but no Plex Media Server was found ({detail})"))
}

/// Signs in to a Jellyfin server (`POST /Users/AuthenticateByName`) matching ReChord Android `JellyfinClient.kt`.
pub async fn jellyfin_sign_in(
    http: &reqwest::Client,
    raw_url: &str,
    username: &str,
    password: &str,
) -> Result<JellyfinVaultSession, String> {
    let base = normalize_server_url(raw_url);
    if base.is_empty() {
        return Err("Enter your Jellyfin server URL (e.g. http://192.168.1.10:8096).".to_owned());
    }
    if username.trim().is_empty() {
        return Err("Enter your Jellyfin username.".to_owned());
    }
    let device_id = format!("rechord-pc-{:x}", std::process::id());
    let auth_hdr = jellyfin_auth_header(&device_id, None);
    let url = format!("{base}/Users/AuthenticateByName");
    let resp = http
        .post(&url)
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSER_UA)
        .header("Authorization", &auth_hdr)
        .header("X-Emby-Authorization", &auth_hdr)
        .json(&serde_json::json!({
            "Username": username.trim(),
            "Pw": password,
        }))
        .send()
        .await
        .map_err(|e| format!("Could not connect to Jellyfin server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Jellyfin sign-in failed (HTTP {}). Check username/password.", resp.status().as_u16()));
    }
    let val: Value = resp.json().await.map_err(|e| format!("Invalid Jellyfin auth JSON: {e}"))?;
    let token = val
        .get("AccessToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Jellyfin did not return an AccessToken.".to_owned())?
        .to_owned();
    let user_id = val
        .pointer("/User/Id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Jellyfin did not return a User Id.".to_owned())?
        .to_owned();
    let user_name = val
        .pointer("/User/Name")
        .and_then(|v| v.as_str())
        .unwrap_or(username.trim())
        .to_owned();

    // Fetch public server name if available
    let server_name = match http
        .get(format!("{base}/System/Info/Public"))
        .timeout(Duration::from_secs(6))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v.get("ServerName").and_then(|s| s.as_str()).map(str::to_owned))
            .unwrap_or_else(|| "Jellyfin Server".to_owned()),
        _ => "Jellyfin Server".to_owned(),
    };

    Ok(JellyfinVaultSession {
        server_url: base,
        user_id,
        access_token: token,
        server_name,
        username: user_name,
        device_id,
    })
}

/// Lists audio tracks from a signed-in Jellyfin server (`GET /Users/{userId}/Items?IncludeItemTypes=Audio`).
pub async fn jellyfin_list_tracks(
    http: &reqwest::Client,
    session: &JellyfinVaultSession,
    search_term: Option<&str>,
) -> Result<Vec<ServerTrack>, String> {
    let auth_hdr = jellyfin_auth_header(&session.device_id, Some(&session.access_token));
    let mut out = Vec::new();
    let mut start_idx = 0usize;
    let limit = if search_term.is_some() { 80 } else { JELLYFIN_PAGE_SIZE };
    let max_items = if search_term.is_some() { 80 } else { JELLYFIN_MAX_ITEMS };

    loop {
        let mut url = format!(
            "{}/Users/{}/Items?IncludeItemTypes=Audio&Recursive=true&Fields=MediaSources,MediaStreams,AlbumId,AlbumArtist,Artists,RunTimeTicks&SortBy=AlbumArtist,Album,IndexNumber&SortOrder=Ascending&StartIndex={start_idx}&Limit={limit}",
            session.server_url, session.user_id
        );
        if let Some(q) = search_term.filter(|s| !s.trim().is_empty()) {
            url.push_str("&SearchTerm=");
            url.push_str(&encode_q(q.trim()));
        }
        let resp = http
            .get(&url)
            .timeout(Duration::from_secs(20))
            .header("User-Agent", BROWSER_UA)
            .header("Authorization", &auth_hdr)
            .header("X-Emby-Token", &session.access_token)
            .send()
            .await
            .map_err(|e| format!("Jellyfin request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Jellyfin library returned HTTP {}.", resp.status().as_u16()));
        }
        let val: Value = resp.json().await.map_err(|e| format!("Jellyfin JSON parse error: {e}"))?;
        let items = val.get("Items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let batch_len = items.len();
        for item in items {
            let Some(item_id) = item.get("Id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
                continue;
            };
            let title = item.get("Name").and_then(|v| v.as_str()).unwrap_or("Unknown Track").trim().to_owned();
            let artists_arr: Vec<String> = item
                .get("Artists")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            let artist_name = if !artists_arr.is_empty() {
                artists_arr.join(", ")
            } else {
                item.get("AlbumArtist").and_then(|v| v.as_str()).unwrap_or("Unknown Artist").to_owned()
            };
            let album_name = item.get("Album").and_then(|v| v.as_str()).unwrap_or("").to_owned();
            let dur_secs = item
                .get("RunTimeTicks")
                .and_then(|v| v.as_u64())
                .map(|t| (t / 10_000_000) as u32);
            let container = item
                .pointer("/MediaSources/0/Container")
                .and_then(|v| v.as_str())
                .unwrap_or("flac")
                .to_ascii_lowercase();
            let audio_stream = item
                .pointer("/MediaSources/0/MediaStreams")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.iter().find(|s| s.get("Type").and_then(|t| t.as_str()) == Some("Audio")));
            let codec = audio_stream
                .and_then(|s| s.get("Codec").and_then(|v| v.as_str()))
                .unwrap_or(&container)
                .to_ascii_uppercase();
            let sample_rate_hz = audio_stream
                .and_then(|s| s.get("SampleRate").and_then(|v| v.as_u64()))
                .unwrap_or(0) as u32;
            let bit_depth = audio_stream
                .and_then(|s| s.get("BitDepth").and_then(|v| v.as_u64()))
                .map(|b| b as u8);
            let bitrate_kbps = audio_stream
                .and_then(|s| s.get("BitRate").and_then(|v| v.as_u64()))
                .map(|b| (b / 1000) as u32)
                .unwrap_or(0);

            let img_id = item
                .get("AlbumId")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(item_id);
            let thumb_url = format!(
                "{}/Items/{img_id}/Images/Primary?fillHeight=512&fillWidth=512&quality=90&api_key={}",
                session.server_url,
                encode_q(&session.access_token)
            );
            let track = Track {
                id: format!("{JELLYFIN_PREFIX}{item_id}"),
                title,
                artists: vec![Link { id: None, name: artist_name }],
                album: (!album_name.is_empty()).then(|| Link { id: None, name: album_name }),
                duration: dur_secs.filter(|&d| d > 0),
                thumbs: vec![Thumb { url: thumb_url, width: 512, height: 512 }],
                ..Default::default()
            };
            out.push(ServerTrack {
                track,
                codec,
                bitrate_kbps,
                sample_rate_hz,
                bit_depth,
            });
            if out.len() >= max_items {
                return Ok(out);
            }
        }
        let total = val.get("TotalRecordCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        start_idx += batch_len;
        if batch_len == 0 || start_idx >= total || search_term.is_some() {
            break;
        }
    }
    Ok(out)
}

/// Connects and validates a Plex Media Server using Server URL + `X-Plex-Token`.
pub async fn plex_connect(
    http: &reqwest::Client,
    raw_url: &str,
    token: &str,
) -> Result<PlexVaultSession, String> {
    let base = normalize_server_url(raw_url);
    if base.is_empty() {
        return Err("Enter your Plex server URL (e.g. http://192.168.1.10:32400).".to_owned());
    }
    let tok = token.trim();
    if tok.is_empty() {
        return Err("Enter your X-Plex-Token.".to_owned());
    }
    let resp = http
        .get(format!("{base}/"))
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("X-Plex-Token", tok)
        .send()
        .await
        .map_err(|e| format!("Could not connect to Plex server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Plex server rejected connection (HTTP {}). Check X-Plex-Token.", resp.status().as_u16()));
    }
    let val: Value = resp.json().await.map_err(|e| format!("Invalid Plex JSON: {e}"))?;
    let name = val
        .pointer("/MediaContainer/friendlyName")
        .and_then(|v| v.as_str())
        .unwrap_or("Plex Media Server")
        .to_owned();
    Ok(PlexVaultSession {
        server_url: base,
        token: tok.to_owned(),
        server_name: name,
    })
}

/// Lists audio tracks from all Music library sections (`type == "artist"`) on a Plex Media Server.
pub async fn plex_list_tracks(
    http: &reqwest::Client,
    session: &PlexVaultSession,
    search_term: Option<&str>,
) -> Result<Vec<ServerTrack>, String> {
    let mut sec_req = http
        .get(format!("{}/library/sections", session.server_url))
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json");
    if !session.token.trim().is_empty() {
        sec_req = sec_req.header("X-Plex-Token", &session.token);
    }
    let sec_resp = sec_req
        .send()
        .await
        .map_err(|e| format!("Plex sections request failed: {e}"))?;
    if !sec_resp.status().is_success() {
        return Err(format!("Plex sections returned HTTP {}.", sec_resp.status().as_u16()));
    }
    let sec_val: Value = sec_resp.json().await.map_err(|e| format!("Plex JSON error: {e}"))?;
    let music_keys: Vec<String> = sec_val
        .pointer("/MediaContainer/Directory")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter(|d| d.get("type").and_then(|t| t.as_str()) == Some("artist"))
        .filter_map(|d| d.get("key").and_then(|k| k.as_str()).map(str::to_owned))
        .collect();

    let mut out = Vec::new();
    let q_lower = search_term.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());

    for key in music_keys {
        // Fetch all music tracks in the section and filter client-side across title/artist/album.
        let url = format!("{}/library/sections/{key}/all?type=10", session.server_url);
        let mut list_req = http
            .get(&url)
            .timeout(Duration::from_secs(20))
            .header("User-Agent", BROWSER_UA)
            .header("Accept", "application/json");
        if !session.token.trim().is_empty() {
            list_req = list_req.header("X-Plex-Token", &session.token);
        }
        let Ok(resp) = list_req
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(val) = resp.json::<Value>().await else { continue };
        for item in val.pointer("/MediaContainer/Metadata").and_then(|v| v.as_array()).into_iter().flatten() {
            let Some(rk) = item.get("ratingKey").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
                continue;
            };
            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("Unknown Track").to_owned();
            let artist = item
                .get("originalTitle")
                .or_else(|| item.get("grandparentTitle"))
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown Artist")
                .to_owned();
            let album = item.get("parentTitle").and_then(|v| v.as_str()).unwrap_or("").to_owned();
            if let Some(ql) = &q_lower
                && !title.to_ascii_lowercase().contains(ql)
                && !artist.to_ascii_lowercase().contains(ql)
                && !album.to_ascii_lowercase().contains(ql)
            {
                continue;
            }
            let dur_secs = item.get("duration").and_then(|v| v.as_u64()).map(|ms| (ms / 1000) as u32);
            let media = item.pointer("/Media/0");
            let codec = media
                .and_then(|m| m.get("audioCodec").and_then(|v| v.as_str()))
                .unwrap_or("flac")
                .to_ascii_uppercase();
            let bitrate_kbps = media
                .and_then(|m| m.get("bitrate").and_then(|v| v.as_u64()))
                .unwrap_or(0) as u32;
            let part_key = media
                .and_then(|m| m.pointer("/Part/0/key").and_then(|v| v.as_str()))
                .unwrap_or("")
                .to_owned();
            let stream0 = media.and_then(|m| m.pointer("/Part/0/Stream/0"));
            let sample_rate_hz = stream0
                .and_then(|s| s.get("samplingRate").and_then(|v| v.as_u64()))
                .unwrap_or(0) as u32;
            let bit_depth = stream0
                .and_then(|s| s.get("bitDepth").and_then(|v| v.as_u64()))
                .map(|b| b as u8);
            let thumb = item
                .get("thumb")
                .or_else(|| item.get("parentThumb"))
                .and_then(|v| v.as_str())
                .map(|t| append_plex_token(&format!("{}{t}", session.server_url), &session.token));

            // Encode part_key into the plex track ID (`plex:<ratingKey>|<partKey>`) so streaming works directly!
            let full_id = if part_key.is_empty() {
                format!("{PLEX_PREFIX}{rk}")
            } else {
                format!("{PLEX_PREFIX}{rk}|{part_key}")
            };
            let track = Track {
                id: full_id,
                title,
                artists: vec![Link { id: None, name: artist }],
                album: (!album.is_empty()).then(|| Link { id: None, name: album }),
                duration: dur_secs.filter(|&d| d > 0),
                thumbs: thumb
                    .map(|u| vec![Thumb { url: u, width: 512, height: 512 }])
                    .unwrap_or_default(),
                ..Default::default()
            };
            out.push(ServerTrack {
                track,
                codec,
                bitrate_kbps,
                sample_rate_hz,
                bit_depth,
            });
            if out.len() >= JELLYFIN_MAX_ITEMS {
                return Ok(out);
            }
        }
    }
    Ok(out)
}

/// Streams a `jellyfin:<itemId>` or `plex:<ratingKey>|<partKey>` track directly into BitChord's audio engine.
pub async fn open_server_stream(
    http: &reqwest::Client,
    data_dir: &Path,
    video_id: &str,
    track: Option<&Track>,
) -> anyhow::Result<Option<Arc<Shared>>> {
    let dur_ms = track.and_then(|t| t.duration).map(|s| s as u64 * 1000).unwrap_or(0);

    if let Some(item_id) = video_id.strip_prefix(JELLYFIN_PREFIX) {
        let session = load_jellyfin_session(data_dir)
            .ok_or_else(|| anyhow::anyhow!("Jellyfin server is not signed in."))?;
        let auth_hdr = jellyfin_auth_header(&session.device_id, Some(&session.access_token));
        let url = format!(
            "{}/Audio/{item_id}/stream?static=true&api_key={}",
            session.server_url,
            encode_q(&session.access_token)
        );
        let resp = http
            .get(&url)
            .timeout(Duration::from_secs(90))
            .header("User-Agent", BROWSER_UA)
            .header("Authorization", &auth_hdr)
            .header("X-Emby-Token", &session.access_token)
            .send()
            .await?
            .error_for_status()?;
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = resp.bytes().await?.to_vec();
        let hint = detect_audio_hint(&bytes, &ct);
        return Ok(Some(Shared::from_bytes_with_format(
            bytes,
            dur_ms,
            None,
            Format::File { hint, mime: None },
            None,
        )));
    }

    if let Some(rest) = video_id.strip_prefix(PLEX_PREFIX) {
        let session = load_plex_session(data_dir)
            .ok_or_else(|| anyhow::anyhow!("Plex server is not connected."))?;
        let part_key = if let Some((_, pk)) = rest.split_once('|') {
            pk.to_owned()
        } else {
            // Resolve part key on demand from `/library/metadata/{ratingKey}`
            let mut mreq = http
                .get(format!("{}/library/metadata/{rest}", session.server_url))
                .timeout(Duration::from_secs(12))
                .header("Accept", "application/json");
            if !session.token.trim().is_empty() {
                mreq = mreq.header("X-Plex-Token", &session.token);
            }
            let mval: Value = mreq
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            mval.pointer("/MediaContainer/Metadata/0/Media/0/Part/0/key")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("Plex track part key missing."))?
                .to_owned()
        };
        let url = append_plex_token(&format!("{}{part_key}", session.server_url), &session.token);
        let mut sreq = http
            .get(&url)
            .timeout(Duration::from_secs(90))
            .header("User-Agent", BROWSER_UA);
        if !session.token.trim().is_empty() {
            sreq = sreq.header("X-Plex-Token", &session.token);
        }
        let resp = sreq
            .send()
            .await?
            .error_for_status()?;
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let bytes = resp.bytes().await?.to_vec();
        let hint = detect_audio_hint(&bytes, &ct);
        return Ok(Some(Shared::from_bytes_with_format(
            bytes,
            dur_ms,
            None,
            Format::File { hint, mime: None },
            None,
        )));
    }

    Ok(None)
}

fn detect_audio_hint(bytes: &[u8], content_type: &str) -> &'static str {
    if bytes.starts_with(b"fLaC") || content_type.contains("flac") {
        "flac"
    } else if bytes.starts_with(b"RIFF") || content_type.contains("wav") {
        "wav"
    } else if bytes.starts_with(b"OggS") || content_type.contains("ogg") {
        "ogg"
    } else if bytes.len() > 8 && &bytes[4..8] == b"ftyp" || content_type.contains("mp4") || content_type.contains("aac") {
        "m4a"
    } else {
        "mp3"
    }
}

fn encode_q(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_url_normalization_and_auth_header() {
        assert_eq!(normalize_server_url("192.168.1.50:8096/"), "http://192.168.1.50:8096");
        assert_eq!(normalize_server_url("https://music.example.com///"), "https://music.example.com");
        let hdr = jellyfin_auth_header("dev1", Some("tok123"));
        assert!(hdr.contains("Client=\"ReChord\""));
        assert!(hdr.contains("Token=\"tok123\""));
        assert!(is_server_id("jellyfin:abc"));
        assert!(is_server_id("plex:123|/library/parts/1/file.flac"));
        assert!(!is_server_id("local:123"));
    }
}
