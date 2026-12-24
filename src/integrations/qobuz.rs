//! Native Qobuz Authentication & Hi-Res FLAC API Client (Android Parity).
//!
//! Ports ReChord Android's `QobuzBundleExtractor.kt` and `QobuzClient.kt`:
//! - Dynamically extracts public web-player `app_id` and `app_secret` from
//!   `https://play.qobuz.com/login` -> `/resources/.../bundle.js` (zero hardcoded secrets).
//! - Supports BOTH native Email + Password login (`/api.json/0.2/user/login`) AND
//!   direct `user_auth_token` verification (`/api.json/0.2/user/get`).
//! - Detects regional geo-blocks (`HTTP 451` / `/unavailable` / country notice) cleanly.
//! - Signs `track/getFileUrl` requests with RFC 1321 MD5 and steps down `27 -> 7 -> 6 -> 5`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

const QOBUZ_LOGIN_URL: &str = "https://play.qobuz.com/login";
const QOBUZ_ORIGIN: &str = "https://play.qobuz.com";
const QOBUZ_API_BASE: &str = "https://www.qobuz.com/api.json/0.2";
const QOBUZ_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct QobuzAppCredentials {
    pub app_id: String,
    pub app_secret: String,
}

#[derive(Debug, Clone)]
pub struct QobuzSession {
    pub user_auth_token: String,
    pub user_id: String,
    pub display_name: String,
    pub subscription_label: String,
    pub can_stream: bool,
    pub app_id: String,
    pub app_secret: String,
}

#[derive(Debug, Clone)]
pub struct QobuzTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub max_bit_depth: u8,
    pub max_sample_rate_hz: u32,
    pub explicit: bool,
    pub artwork_url: Option<String>,
}

/// Sanitizes tokens captured from browser or pasted manually.
pub fn normalize_auth_token(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_string();
    for _ in 0..2 {
        s = s
            .replace("\\\"", "\"")
            .trim_matches('"')
            .trim_matches('\'')
            .trim()
            .to_string();
    }
    if s.is_empty() || s.eq_ignore_ascii_case("null") || s.eq_ignore_ascii_case("undefined") {
        None
    } else {
        Some(s)
    }
}

pub fn sign_get_file_url(track_id: &str, format_id: u8, request_ts: u64, app_secret: &str) -> String {
    let payload = format!("trackgetFileUrlformat_id{format_id}intentstreamtrack_id{track_id}{request_ts}{app_secret}");
    md5_hex(payload.as_bytes())
}

fn is_geo_blocked(code: u16, body: &str) -> bool {
    if code == 451 {
        return true;
    }
    let low = body.to_ascii_lowercase();
    low.contains("not available in your country")
        || low.contains("unavailable in your country")
        || low.contains("not yet available in your country")
        || low.contains("not available in your region")
        || low.contains("country not supported")
        || low.contains("geo-block")
}

/// Parses Qobuz's web-player `bundle.js` to extract `(app_id, candidate_secrets)`.
pub fn parse_qobuz_bundle(bundle_js: &str) -> Option<(String, Vec<String>)> {
    let app_id = extract_between(bundle_js, "production:{api:{appId:\"", "\"")
        .or_else(|| extract_between(bundle_js, "app_id:\"", "\""))?
        .to_string();
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    // Extract initialSeed("<seed>", window.utimezone.<tz>)
    let mut seeds: Vec<(String, String)> = Vec::new();
    let mut rest = bundle_js;
    while let Some(pos) = rest.find(".initialSeed(\"") {
        let after = &rest[pos + 14..];
        let Some(end_seed) = after.find('"') else { break; };
        let seed = after[..end_seed].to_string();
        let after_q = &after[end_seed + 1..];
        if let Some(tz_start) = after_q.strip_prefix(",window.utimezone.") {
            let tz_end = tz_start
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(tz_start.len());
            let tz = tz_start[..tz_end].to_ascii_lowercase();
            if !tz.is_empty() && !seed.is_empty() {
                seeds.push((tz, seed));
            }
        }
        rest = after_q;
    }
    if seeds.is_empty() {
        return None;
    }

    let mut secrets: Vec<String> = Vec::new();
    for (tz, seed) in &seeds {
        let mut cap = String::with_capacity(tz.len());
        let mut chs = tz.chars();
        if let Some(first) = chs.next() {
            cap.extend(first.to_uppercase());
            cap.push_str(chs.as_str());
        }
        let needle = format!("/{cap}");
        let mut scan = bundle_js;
        while let Some(p) = scan.find(&needle) {
            let win_end = (p + 320).min(scan.len());
            let slice = &scan[p..win_end];
            if let (Some(info), Some(extras)) = (
                extract_between(slice, "info:\"", "\""),
                extract_between(slice, "extras:\"", "\""),
            ) {
                let combined = format!("{seed}{info}{extras}");
                if combined.len() > 44 {
                    let trimmed = &combined[..combined.len() - 44];
                    if let Some(decoded) = decode_b64_utf8(trimmed) {
                        if !decoded.trim().is_empty() && !secrets.contains(&decoded) {
                            secrets.push(decoded);
                        }
                    }
                }
            }
            scan = &scan[p + needle.len()..];
        }
    }

    if secrets.is_empty() {
        None
    } else {
        Some((app_id, secrets))
    }
}

pub fn extract_bundle_script_path(login_html: &str) -> Option<String> {
    let mut scan = login_html;
    while let Some(pos) = scan.find("/resources/") {
        let sub = &scan[pos..];
        if let Some(end) = sub.find(|c| c == '"' || c == '\'') {
            let candidate = &sub[..end];
            if candidate.ends_with("/bundle.js") {
                return Some(candidate.to_string());
            }
        }
        scan = &scan[pos + 11..];
    }
    None
}

pub fn extract_app_credentials(user_auth_token: Option<&str>) -> Result<QobuzAppCredentials, String> {
    let html_resp = ureq::get(QOBUZ_LOGIN_URL)
        .timeout(Duration::from_secs(10))
        .set("User-Agent", QOBUZ_UA)
        .call();
    let html = match html_resp {
        Ok(r) => {
            let url_final = r.get_url().to_string();
            let code = r.status();
            let body = r.into_string().unwrap_or_default();
            if url_final.contains("/unavailable") || is_geo_blocked(code, &body) {
                return Err("Qobuz is geo-blocked in this region. Connect a VPN to a Qobuz-supported country for initial sign-in.".into());
            }
            body
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            if is_geo_blocked(code, &body) {
                return Err("Qobuz is geo-blocked in this region (HTTP 451/403). Enable a VPN for initial sign-in.".into());
            }
            return Err(format!("Qobuz login page returned HTTP {code}"));
        }
        Err(e) => return Err(format!("Cannot reach play.qobuz.com: {e}")),
    };

    let bundle_path = extract_bundle_script_path(&html)
        .ok_or_else(|| "Could not find Qobuz web-player bundle.js — try pasting your User Auth Token.".to_string())?;
    let bundle_url = format!("{QOBUZ_ORIGIN}{bundle_path}");
    let bundle_js = ureq::get(&bundle_url)
        .timeout(Duration::from_secs(15))
        .set("User-Agent", QOBUZ_UA)
        .call()
        .map_err(|e| format!("Failed downloading Qobuz bundle.js: {e}"))?
        .into_string()
        .map_err(|e| format!("Failed reading Qobuz bundle.js: {e}"))?;

    let (app_id, candidates) = parse_qobuz_bundle(&bundle_js)
        .ok_or_else(|| "Could not parse Qobuz app_id/app_secret from bundle.js.".to_string())?;

    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for secret in &candidates {
        let sig = sign_get_file_url("5966783", 5, now_ts, secret);
        let url = format!("{QOBUZ_API_BASE}/track/getFileUrl?track_id=5966783&format_id=5&intent=stream&request_ts={now_ts}&request_sig={sig}");
        let mut req = ureq::get(&url)
            .timeout(Duration::from_secs(6))
            .set("X-App-Id", &app_id)
            .set("User-Agent", QOBUZ_UA);
        if let Some(tok) = user_auth_token.filter(|t| !t.trim().is_empty()) {
            req = req.set("X-User-Auth-Token", tok);
        }
        let ok = match req.call() {
            Ok(_) => true,
            Err(ureq::Error::Status(code, _)) => code != 400,
            Err(_) => false,
        };
        if ok {
            return Ok(QobuzAppCredentials { app_id, app_secret: secret.clone() });
        }
    }
    Ok(QobuzAppCredentials {
        app_id,
        app_secret: candidates.into_iter().next().unwrap_or_default(),
    })
}

fn parse_user_profile(user_obj: &Value) -> (String, String, String, bool) {
    let user_id = user_obj
        .get("id")
        .and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string)))
        .unwrap_or_default();
    let display_name = user_obj
        .get("display_name")
        .or_else(|| user_obj.get("email"))
        .or_else(|| user_obj.get("login"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Qobuz")
        .to_string();
    let sub_label = user_obj
        .pointer("/subscription/offer")
        .or_else(|| user_obj.pointer("/credential/label"))
        .or_else(|| user_obj.pointer("/credential/description"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Qobuz Hi-Res")
        .to_string();
    let can_stream = user_obj
        .pointer("/credential/parameters")
        .map(|p| {
            p.get("hires_streaming").and_then(|v| v.as_bool()).unwrap_or(false)
                || p.get("lossless_streaming").and_then(|v| v.as_bool()).unwrap_or(false)
                || p.get("mobile_streaming").and_then(|v| v.as_bool()).unwrap_or(false)
                || p.get("offline_streaming").and_then(|v| v.as_bool()).unwrap_or(false)
        })
        .unwrap_or(true);
    (user_id, display_name, sub_label, can_stream)
}

/// Native Qobuz Email + Password login (`/api.json/0.2/user/login` with MD5 password hash).
pub fn login_with_email_password(email: &str, password: &str) -> Result<QobuzSession, String> {
    let email = email.trim();
    if email.is_empty() || password.is_empty() {
        return Err("Enter your Qobuz email/username and password.".into());
    }
    let creds = extract_app_credentials(None)?;
    let pw_md5 = md5_hex(password.as_bytes());
    let resp = ureq::get(&format!("{QOBUZ_API_BASE}/user/login"))
        .timeout(Duration::from_secs(10))
        .set("X-App-Id", &creds.app_id)
        .set("User-Agent", QOBUZ_UA)
        .query("email", email)
        .query("password", &pw_md5)
        .query("app_id", &creds.app_id)
        .call();
    let val: Value = match resp {
        Ok(r) => r.into_json().map_err(|e| format!("Invalid Qobuz login JSON: {e}"))?,
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            if is_geo_blocked(code, &body) {
                return Err("Qobuz blocked sign-in in this region. Turn on a VPN to a Qobuz-supported country.".into());
            }
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string))
                .unwrap_or_else(|| format!("Qobuz login failed (HTTP {code})"));
            return Err(msg);
        }
        Err(e) => return Err(format!("Qobuz login network error: {e}")),
    };
    let raw_tok = val
        .get("user_auth_token")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let token = normalize_auth_token(raw_tok)
        .ok_or_else(|| "Qobuz login succeeded but returned no user_auth_token.".to_string())?;
    let user_obj = val.get("user").unwrap_or(&val);
    let (user_id, display_name, subscription_label, can_stream) = parse_user_profile(user_obj);
    Ok(QobuzSession {
        user_auth_token: token,
        user_id,
        display_name,
        subscription_label,
        can_stream,
        app_id: creds.app_id,
        app_secret: creds.app_secret,
    })
}

/// Validates a pasted Qobuz `user_auth_token` against `/api.json/0.2/user/get`.
pub fn verify_user_auth_token(raw_token: &str, existing_app_id: &str, existing_app_secret: &str) -> Result<QobuzSession, String> {
    let token = normalize_auth_token(raw_token)
        .ok_or_else(|| "Invalid or empty Qobuz user_auth_token.".to_string())?;
    let creds = if !existing_app_id.trim().is_empty() && !existing_app_secret.trim().is_empty() {
        QobuzAppCredentials {
            app_id: existing_app_id.trim().to_string(),
            app_secret: existing_app_secret.trim().to_string(),
        }
    } else {
        extract_app_credentials(Some(&token))?
    };

    let resp = ureq::get(&format!("{QOBUZ_API_BASE}/user/get"))
        .timeout(Duration::from_secs(10))
        .set("X-App-Id", &creds.app_id)
        .set("X-User-Auth-Token", &token)
        .set("User-Agent", QOBUZ_UA)
        .query("app_id", &creds.app_id)
        .query("user_auth_token", &token)
        .call();
    let val: Value = match resp {
        Ok(r) => r.into_json().map_err(|e| format!("Invalid Qobuz user/get JSON: {e}"))?,
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            if is_geo_blocked(code, &body) {
                return Err("Qobuz is geo-blocked in this region. Use a VPN to a supported country.".into());
            }
            return Err(format!("Qobuz token rejected (HTTP {code})"));
        }
        Err(e) => return Err(format!("Cannot verify Qobuz token: {e}")),
    };
    let (user_id, display_name, subscription_label, can_stream) = parse_user_profile(&val);
    Ok(QobuzSession {
        user_auth_token: token,
        user_id,
        display_name,
        subscription_label,
        can_stream,
        app_id: creds.app_id,
        app_secret: creds.app_secret,
    })
}

/// Returns the Qobuz `format_id` ladder:
/// - Strict lossless (`true`): `[27, 7, 6]` (24-bit/192kHz -> 24-bit/96kHz -> 16-bit/44.1kHz FLAC only).
/// - Standard (`false`): `[27, 7, 6, 5]` (adds MP3 320 fallback if FLAC is unavailable).
pub fn format_id_ladder(strict_lossless: bool) -> &'static [u8] {
    if strict_lossless { &[27, 7, 6] } else { &[27, 7, 6, 5] }
}

/// Resolves highest non-preview Qobuz FLAC stream URL (`27 -> 7 -> 6 -> 5` ladder).
pub fn get_track_stream_url(
    track_id: &str,
    user_auth_token: &str,
    app_id: &str,
    app_secret: &str,
) -> Result<String, String> {
    get_track_stream_url_with_policy(track_id, user_auth_token, app_id, app_secret, false)
}

/// Resolves Qobuz stream URL honoring `strict_lossless` (24-bit/192k -> 24-bit/96k -> 16-bit/44.1k FLAC only when true).
pub fn get_track_stream_url_with_policy(
    track_id: &str,
    user_auth_token: &str,
    app_id: &str,
    app_secret: &str,
    strict_lossless: bool,
) -> Result<String, String> {
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for &format_id in format_id_ladder(strict_lossless) {
        let sig = sign_get_file_url(track_id, format_id, now_ts, app_secret);
        let url = format!(
            "{QOBUZ_API_BASE}/track/getFileUrl?track_id={track_id}&format_id={format_id}&intent=stream&request_ts={now_ts}&request_sig={sig}"
        );
        let Ok(resp) = ureq::get(&url)
            .timeout(Duration::from_secs(8))
            .set("X-App-Id", app_id)
            .set("X-User-Auth-Token", user_auth_token)
            .set("User-Agent", QOBUZ_UA)
            .call()
        else {
            continue;
        };
        let Ok(val) = resp.into_json::<Value>() else { continue; };
        let is_sample = val.get("sample").and_then(|v| v.as_bool()).unwrap_or(false);
        if !is_sample {
            if let Some(stream_u) = val.get("url").and_then(|v| v.as_str()).filter(|s| s.starts_with("http")) {
                return Ok(stream_u.to_string());
            }
        }
    }
    Err("No full-length Qobuz stream available for this track.".into())
}

fn extract_between<'a>(haystack: &'a str, start_pat: &str, end_pat: &str) -> Option<&'a str> {
    let s = haystack.find(start_pat)? + start_pat.len();
    let rest = &haystack[s..];
    let e = rest.find(end_pat)?;
    Some(&rest[..e])
}

fn decode_b64_utf8(input: &str) -> Option<String> {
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

/// Pure-Rust RFC 1321 MD5 hex digest (zero external crates).
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5,  9, 14, 20, 5,  9, 14, 20, 5,  9, 14, 20, 5,  9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}


/// Searches Qobuz's Hi-Res FLAC catalog using the signed-in user's native session (stream-only).
pub fn search_tracks(
    query: &str,
    user_auth_token: &str,
    app_id: &str,
    limit: usize,
) -> Result<Vec<QobuzTrack>, String> {
    let q = query.trim();
    if q.is_empty() || user_auth_token.trim().is_empty() || app_id.trim().is_empty() {
        return Ok(Vec::new());
    }
    let resp = ureq::get(&format!("{QOBUZ_API_BASE}/track/search"))
        .timeout(Duration::from_secs(8))
        .set("X-App-Id", app_id.trim())
        .set("X-User-Auth-Token", user_auth_token.trim())
        .set("User-Agent", QOBUZ_UA)
        .query("query", q)
        .query("limit", &limit.clamp(1, 30).to_string())
        .call()
        .map_err(|e| format!("Qobuz search failed: {e}"))?;
    let val: Value = resp.into_json().map_err(|e| format!("Qobuz search JSON error: {e}"))?;
    let items = val.pointer("/tracks/items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let id = it.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string))).unwrap_or_default();
        let title = it.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if id.is_empty() || title.is_empty() { continue; }
        let artist = it.pointer("/performer/name").or_else(|| it.pointer("/album/artist/name")).and_then(|v| v.as_str()).unwrap_or("Unknown Artist").trim().to_string();
        let album = it.pointer("/album/title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let duration_secs = it.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let max_bit_depth = it.get("maximum_bit_depth").and_then(|v| v.as_u64()).unwrap_or(16) as u8;
        let sr_khz = it.get("maximum_sampling_rate").and_then(|v| v.as_f64()).unwrap_or(44.1);
        let explicit = it.get("parental_warning").and_then(|v| v.as_bool()).unwrap_or(false);
        let artwork_url = it.pointer("/album/image/large")
            .or_else(|| it.pointer("/album/image/small"))
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http"))
            .map(str::to_string);
        out.push(QobuzTrack { id, title, artist, album, duration_secs, max_bit_depth, max_sample_rate_hz: (sr_khz * 1000.0).round() as u32, explicit, artwork_url });
    }
    Ok(out)
}


/// Downloads a Qobuz Hi-Res FLAC stream via the signed-in Qobuz Add-on and finalizes it
/// through `streaming::finalize_streaming_download_to_flac` (`{artist_name} - {track_title}{track_explicit}.flac`
/// with album art and embedded synced lyrics).
pub fn download_track_to_flac(
    item: &QobuzTrack,
    user_auth_token: &str,
    app_id: &str,
    app_secret: &str,
    dest_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    download_track_to_flac_with_policy(item, user_auth_token, app_id, app_secret, dest_dir, false)
}

pub fn download_track_to_flac_with_policy(
    item: &QobuzTrack,
    user_auth_token: &str,
    app_id: &str,
    app_secret: &str,
    dest_dir: &std::path::Path,
    strict_lossless: bool,
) -> Result<std::path::PathBuf, String> {
    let url = get_track_stream_url_with_policy(&item.id, user_auth_token, app_id, app_secret, strict_lossless)?;
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("Cannot create downloads folder: {e}"))?;
    let tmp = dest_dir.join(format!(".qobuz_dl_{}_{}.flac", item.id, std::process::id()));
    let mut reader = ureq::get(&url)
        .timeout(Duration::from_secs(45))
        .set("User-Agent", QOBUZ_UA)
        .call()
        .map_err(|e| format!("Qobuz audio fetch failed: {e}"))?
        .into_reader();
    if let Err(e) = std::fs::File::create(&tmp).and_then(|mut f| std::io::copy(&mut reader, &mut f)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Qobuz temp write failed: {e}"));
    }
    let spec = crate::integrations::streaming::StreamingDownloadSpec {
        artist: item.artist.clone(),
        title: item.title.clone(),
        album: item.album.clone(),
        explicit: item.explicit,
        duration_secs: item.duration_secs,
        cover_url: item.artwork_url.clone(),
        lyrics_lrc: None,
        year: None,
        track_number: None,
        source_url: None,
    };
    let final_path = crate::integrations::streaming::finalize_streaming_download_to_flac(&tmp, dest_dir, &spec);
    let _ = std::fs::remove_file(&tmp);
    final_path
}
