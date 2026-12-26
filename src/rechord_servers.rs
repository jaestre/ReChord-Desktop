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

/// Discovers and binds the user's reachable Plex Media Server automatically using the account token
/// captured by the native Plex WebView2 login (`https://app.plex.tv`).
pub async fn plex_discover_and_bind(
    http: &reqwest::Client,
    account_token: &str,
) -> Result<PlexVaultSession, String> {
    let tok = account_token.trim();
    if tok.is_empty() {
        return Err("Captured Plex token is empty.".to_owned());
    }
    let resp = http
        .get("https://plex.tv/api/v2/resources?includeHttps=1&includeRelay=1")
        .timeout(Duration::from_secs(14))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("X-Plex-Token", tok)
        .header("X-Plex-Client-Identifier", "rechord-desktop-v4")
        .header("X-Plex-Product", "ReChord")
        .header("X-Plex-Version", "4.0.0")
        .send()
        .await
        .map_err(|e| format!("Failed querying Plex servers: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Plex account token rejected (HTTP {}).", resp.status().as_u16()));
    }
    let resources: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid Plex resources JSON: {e}"))?;
    let mut candidates: Vec<(bool, bool, String, String, String)> = Vec::new();
    for res in resources.as_array().into_iter().flatten() {
        let provides = res.get("provides").and_then(|v| v.as_str()).unwrap_or("");
        if !provides.contains("server") {
            continue;
        }
        let srv_name = res.get("name").and_then(|v| v.as_str()).unwrap_or("Plex Media Server").to_owned();
        let srv_tok = res.get("accessToken").and_then(|v| v.as_str()).unwrap_or(tok).to_owned();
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
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, _, uri, srv_tok, srv_name) in &candidates {
        if let Ok(r) = http
            .get(format!("{uri}/library/sections"))
            .timeout(Duration::from_secs(5))
            .header("Accept", "application/json")
            .header("X-Plex-Token", srv_tok)
            .send()
            .await
            && r.status().is_success()
        {
            return Ok(PlexVaultSession {
                server_url: uri.clone(),
                token: srv_tok.clone(),
                server_name: srv_name.clone(),
            });
        }
    }
    if let Some((_, _, uri, srv_tok, srv_name)) = candidates.into_iter().next() {
        return Ok(PlexVaultSession {
            server_url: uri,
            token: srv_tok,
            server_name: srv_name,
        });
    }
    Err("Signed into Plex, but no Plex Media Server was found on this account.".to_owned())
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
    let sec_resp = http
        .get(format!("{}/library/sections", session.server_url))
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("X-Plex-Token", &session.token)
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
        let mut url = format!("{}/library/sections/{key}/all?type=10", session.server_url);
        if let Some(q) = search_term.filter(|s| !s.trim().is_empty()) {
            url.push_str("&title=");
            url.push_str(&encode_q(q.trim()));
        }
        let Ok(resp) = http
            .get(&url)
            .timeout(Duration::from_secs(20))
            .header("User-Agent", BROWSER_UA)
            .header("Accept", "application/json")
            .header("X-Plex-Token", &session.token)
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
            let thumb = item
                .get("thumb")
                .or_else(|| item.get("parentThumb"))
                .and_then(|v| v.as_str())
                .map(|t| format!("{}{t}?X-Plex-Token={}", session.server_url, encode_q(&session.token)));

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
                sample_rate_hz: 0,
                bit_depth: None,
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
            let mval: Value = http
                .get(format!("{}/library/metadata/{rest}", session.server_url))
                .timeout(Duration::from_secs(12))
                .header("Accept", "application/json")
                .header("X-Plex-Token", &session.token)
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
        let url = format!("{}{part_key}?X-Plex-Token={}", session.server_url, encode_q(&session.token));
        let resp = http
            .get(&url)
            .timeout(Duration::from_secs(90))
            .header("User-Agent", BROWSER_UA)
            .header("X-Plex-Token", &session.token)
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
