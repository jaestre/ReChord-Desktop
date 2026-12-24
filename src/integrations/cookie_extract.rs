use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn build_cookie_header(rows: &[(String, String, String)]) -> String {
    let (mut map, mut order): (HashMap<String, String>, Vec<String>) = (HashMap::new(), Vec::new());
    for (_host, name, val) in rows {
        let (n, v) = (name.trim(), val.trim());
        if n.is_empty() || v.is_empty() { continue; }
        if !map.contains_key(n) { order.push(n.to_string()); }
        map.insert(n.to_string(), v.to_string());
    }
    order.into_iter().filter_map(|k| map.get(&k).map(|v| format!("{k}={v}"))).collect::<Vec<_>>().join("; ")
}
#[cfg(target_os = "macos")]
pub fn extract_youtube_cookie_header() -> Result<String, String> {
    let mut errors = Vec::new();
    match try_macos_firefox_cookies() {
        Ok(h) if has_auth_cookies_any(&h) => return Ok(h),
        Ok(_) => errors.push("Firefox: not signed in".into()),
        Err(e) => errors.push(format!("Firefox: {e}")),
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let app_sup = home.join("Library").join("Application Support");
    for (name, user_data) in [
        ("Chrome", app_sup.join("Google").join("Chrome")),
        ("Brave", app_sup.join("BraveSoftware").join("Brave-Browser")),
        ("Edge", app_sup.join("Microsoft Edge")),
        ("Arc", app_sup.join("Arc").join("User Data")),
    ] {
        if !user_data.exists() { continue; }
        match try_macos_chromium_cookies(&user_data) {
            Ok(h) if has_auth_cookies_any(&h) => return Ok(h),
            Ok(_) => errors.push(format!("{name}: not signed in")),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    Err(format!("Could not find an active YouTube Music login ({}). Use Paste Cookie in Settings if Keychain prompt is denied.", errors.join("; ")))
}

#[cfg(target_os = "macos")]
fn has_auth_cookies_any(header: &str) -> bool {
    header.contains("SAPISID=") || header.contains("__Secure-3PAPISID=") || header.contains("__Secure-1PAPISID=") || header.contains("SID=")
}

#[cfg(target_os = "macos")]
fn try_macos_firefox_cookies() -> Result<String, String> {
    let home = dirs::home_dir().ok_or("No home dir")?;
    let profiles_dir = home.join("Library").join("Application Support").join("Firefox").join("Profiles");
    if !profiles_dir.exists() { return Err("no Firefox profiles".into()); }
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(&profiles_dir).map_err(|e| e.to_string())?.flatten() {
        let db = entry.path().join("cookies.sqlite");
        if !db.exists() { continue; }
        let tmp = std::env::temp_dir().join(format!("rechord_mac_ff_{}.sqlite", std::process::id()));
        if std::fs::copy(&db, &tmp).is_err() { continue; }
        if let Ok(conn) = rusqlite::Connection::open(&tmp) {
            if let Ok(mut stmt) = conn.prepare("SELECT host, name, value FROM moz_cookies WHERE host LIKE '%youtube.com' OR host LIKE '%google.com'") {
                if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
                    for row in iter.flatten() { rows.push(row); }
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);
        let h = build_cookie_header(&rows);
        if has_auth_cookies_any(&h) { return Ok(h); }
    }
    Ok(build_cookie_header(&rows))
}

#[cfg(target_os = "macos")]
fn try_macos_chromium_cookies(user_data: &Path) -> Result<String, String> {
    let mut profiles = vec![user_data.join("Default")];
    if let Ok(rd) = std::fs::read_dir(user_data) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("Profile ") {
                profiles.push(e.path());
            }
        }
    }
    for prof in profiles {
        let db = prof.join("Network").join("Cookies");
        let db = if db.exists() { db } else { prof.join("Cookies") };
        if !db.exists() { continue; }
        let tmp = std::env::temp_dir().join(format!("rechord_mac_cr_{}.sqlite", std::process::id()));
        if std::fs::copy(&db, &tmp).is_err() { continue; }
        let mut rows = Vec::new();
        if let Ok(conn) = rusqlite::Connection::open(&tmp) {
            if let Ok(mut stmt) = conn.prepare("SELECT host_key, name, value FROM cookies WHERE (host_key LIKE '%youtube.com' OR host_key LIKE '%google.com') AND value != ''") {
                if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
                    for row in iter.flatten() { rows.push(row); }
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);
        let h = build_cookie_header(&rows);
        if has_auth_cookies_any(&h) { return Ok(h); }
    }
    Err("no readable unencrypted cookies".into())
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn extract_youtube_cookie_header() -> Result<String, String> { Err("Automatic browser cookie import is supported on Windows and macOS.".into()) }
#[cfg(windows)]
fn copy_file_shared_win(src: &Path, dst: &Path) -> bool {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(mut inf) = std::fs::OpenOptions::new().read(true).share_mode(0x7).open(src) else {
        return std::fs::copy(src, dst).is_ok();
    };
    let Ok(mut outf) = std::fs::File::create(dst) else {
        return false;
    };
    let mut buf = [0u8; 65536];
    loop {
        match inf.read(&mut buf) {
            Ok(0) => return outf.flush().is_ok(),
            Ok(n) => {
                if outf.write_all(&buf[..n]).is_err() {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
}

#[cfg(windows)]
fn copy_sqlite_with_sidecars(db: &Path, tmp: &Path) -> bool {
    if !copy_file_shared_win(db, tmp) {
        return false;
    }
    for suffix in ["-wal", "-shm"] {
        let mut s_os = db.as_os_str().to_os_string();
        s_os.push(suffix);
        let src_side = PathBuf::from(s_os);
        if src_side.exists() {
            let mut d_os = tmp.as_os_str().to_os_string();
            d_os.push(suffix);
            let _ = copy_file_shared_win(&src_side, &PathBuf::from(d_os));
        }
    }
    true
}

#[cfg(windows)]
fn remove_sqlite_with_sidecars(tmp: &Path) {
    let _ = std::fs::remove_file(tmp);
    for suffix in ["-wal", "-shm"] {
        let mut d_os = tmp.as_os_str().to_os_string();
        d_os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(d_os));
    }
}

#[cfg(windows)]
pub fn extract_youtube_cookie_header() -> Result<String, String> {
    let mut errors = Vec::new();
    match try_firefox_cookies() {
        Ok(h) if has_auth_cookies(&h) => return Ok(h),
        Ok(_) => errors.push("Firefox: not signed in".into()),
        Err(e) => errors.push(format!("Firefox: {e}")),
    }
    let local_app = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    for (name, user_data) in [
        ("Edge", local_app.join("Microsoft").join("Edge").join("User Data")),
        ("Chrome", local_app.join("Google").join("Chrome").join("User Data")),
        ("Brave", local_app.join("BraveSoftware").join("Brave-Browser").join("User Data")),
    ] {
        if !user_data.exists() { continue; }
        match try_chromium_cookies(&user_data) {
            Ok(h) if has_auth_cookies(&h) => return Ok(h),
            Ok(_) => errors.push(format!("{name}: not signed in")),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    Err(format!("Could not find an active YouTube Music login ({}).", errors.join("; ")))
}

#[cfg(windows)]
fn has_auth_cookies(header: &str) -> bool {
    header.contains("SAPISID=") || header.contains("__Secure-3PAPISID=") || header.contains("SID=")
}

#[cfg(windows)]
fn try_firefox_cookies() -> Result<String, String> {
    let profiles_dir = dirs::config_dir().ok_or("No AppData")?.join("Mozilla").join("Firefox").join("Profiles");
    if !profiles_dir.exists() { return Err("no Firefox profiles".into()); }
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(&profiles_dir).map_err(|e| e.to_string())?.flatten() {
        let db = entry.path().join("cookies.sqlite");
        if !db.exists() { continue; }
        let tmp = std::env::temp_dir().join(format!("rechord_ff_{}.sqlite", std::process::id()));
        if !copy_sqlite_with_sidecars(&db, &tmp) { continue; }
        if let Ok(conn) = rusqlite::Connection::open(&tmp) {
            if let Ok(mut stmt) = conn.prepare("SELECT host, name, value FROM moz_cookies WHERE host LIKE '%youtube.com' OR host LIKE '%google.com'") {
                if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
                    for row in iter.flatten() { rows.push(row); }
                }
            }
        }
        remove_sqlite_with_sidecars(&tmp);
        let h = build_cookie_header(&rows);
        if has_auth_cookies(&h) { return Ok(h); }
    }
    Ok(build_cookie_header(&rows))
}

#[cfg(windows)]
fn try_chromium_cookies(user_data: &Path) -> Result<String, String> {
    let master_key = chromium_master_key(user_data)?;
    let mut saw_v20 = false;
    for prof in chromium_profiles(user_data) {
        let (h, prof_v20) = profile_cookie_header(&prof, &master_key);
        if prof_v20 { saw_v20 = true; }
        if has_auth_cookies(&h) { return Ok(h); }
    }
    if saw_v20 {
        return Err("v20 App-Bound Encryption blocks direct cookie decryption".into());
    }
    Err("no signed-in profile found".into())
}

#[cfg(windows)]
fn chromium_master_key(user_data: &Path) -> Result<Vec<u8>, String> {
    let val: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(user_data.join("Local State")).map_err(|_| "Local State missing".to_string())?,
    )
    .map_err(|e| format!("Local State JSON: {e}"))?;
    let enc_raw = decode_b64(val.pointer("/os_crypt/encrypted_key").and_then(|v| v.as_str()).ok_or("no key")?).ok_or("bad b64")?;
    crate::storage::secure_vault::unprotect_bytes(enc_raw.strip_prefix(b"DPAPI").ok_or("no DPAPI prefix")?)
}

#[cfg(windows)]
fn chromium_profiles(user_data: &Path) -> Vec<PathBuf> {
    let last_used = std::fs::read_to_string(user_data.join("Local State"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.pointer("/profile/last_used").and_then(|l| l.as_str()).map(str::to_string));
    let mut profiles = Vec::new();
    if let Some(p) = last_used { profiles.push(user_data.join(p)); }
    profiles.push(user_data.join("Default"));
    if let Ok(rd) = std::fs::read_dir(user_data) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("Profile ") {
                profiles.push(e.path());
            }
        }
    }
    profiles.dedup();
    profiles
}

#[cfg(windows)]
fn profile_cookie_header(prof: &Path, master_key: &[u8]) -> (String, bool) {
    let db = prof.join("Network").join("Cookies");
    let db = if db.exists() { db } else { prof.join("Cookies") };
    if !db.exists() { return (String::new(), false); }
    let tmp = std::env::temp_dir().join(format!("rechord_cr_{}.sqlite", std::process::id()));
    if !copy_sqlite_with_sidecars(&db, &tmp) { return (String::new(), false); }
    let mut rows = Vec::new();
    let mut saw_v20 = false;
    if let Ok(conn) = rusqlite::Connection::open(&tmp) {
        if let Ok(mut stmt) = conn.prepare("SELECT host_key, name, value, encrypted_value FROM cookies WHERE host_key LIKE '%youtube.com' OR host_key LIKE '%google.com'") {
            if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Vec<u8>>(3)?))) {
                for (host, name, plain, enc) in iter.flatten() {
                    if enc.len() > 3 && &enc[..3] == b"v20" {
                        saw_v20 = true;
                    }
                    let v = if !plain.is_empty() { plain } else { decrypt_chromium_cookie(&enc, master_key).unwrap_or_default() };
                    if !v.is_empty() { rows.push((host, name, v)); }
                }
            }
        }
    }
    remove_sqlite_with_sidecars(&tmp);
    (build_cookie_header(&rows), saw_v20)
}

#[cfg(windows)]
fn decrypt_chromium_cookie(enc: &[u8], master_key: &[u8]) -> Option<String> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Nonce};
    if enc.len() > 15 && (&enc[..3] == b"v10" || &enc[..3] == b"v11") {
        return String::from_utf8(
            Aes256Gcm::new_from_slice(master_key)
                .ok()?
                .decrypt(Nonce::from_slice(&enc[3..15]), &enc[15..])
                .ok()?,
        )
        .ok();
    }
    if enc.len() > 3 && &enc[..3] == b"v20" {
        return None;
    }
    String::from_utf8(crate::storage::secure_vault::unprotect_bytes(enc).ok()?).ok()
}

/// v1.08b: the signed-in browser account's profile picture as raw image
/// bytes. Used when YouTube itself cannot be queried (expired session) - the
/// picture is already on disk next to the browser profile. Placeholder
/// avatars are tiny, so anything under 20 KB is ignored; the last-used
/// profile wins, otherwise the largest picture. Never consulted when a
/// picture is already linked.
#[cfg(windows)]
pub fn browser_profile_picture() -> Option<Vec<u8>> {
    let local_app = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    for user_data in [
        local_app.join("Google").join("Chrome").join("User Data"),
        local_app.join("Microsoft").join("Edge").join("User Data"),
        local_app.join("BraveSoftware").join("Brave-Browser").join("User Data"),
    ] {
        if !user_data.exists() { continue; }
        let last_used = std::fs::read_to_string(user_data.join("Local State"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.pointer("/profile/last_used").and_then(|l| l.as_str()).map(str::to_string));
        let mut best: Option<Vec<u8>> = None;
        let mut profiles = Vec::new();
        if let Some(p) = &last_used { profiles.push(user_data.join(p)); }
        profiles.push(user_data.join("Default"));
        if let Ok(rd) = std::fs::read_dir(&user_data) { for e in rd.flatten() { if e.file_name().to_string_lossy().starts_with("Profile ") { profiles.push(e.path()); } } }
        for prof in profiles {
            for name in ["Google Profile Picture.png", "Google Profile Picture.jpg"] {
                if let Ok(bytes) = std::fs::read(prof.join(name)) {
                    if bytes.len() > 20_000 && best.as_ref().map_or(true, |b| bytes.len() > b.len()) { best = Some(bytes); }
                }
            }
        }
        if best.is_some() { return best; }
    }
    None
}
#[cfg(not(windows))]
pub fn browser_profile_picture() -> Option<Vec<u8>> { None }
#[cfg(windows)]
fn decode_b64(input: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (Vec::with_capacity((input.len() * 3) / 4), 0u32, 0u8);
    for b in input.bytes() {
        if b.is_ascii_whitespace() || b == b'=' { continue; }
        let v = match b { b'A'..=b'Z' => b - b'A', b'a'..=b'z' => b - b'a' + 26, b'0'..=b'9' => b - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, _ => return None };
        buf = (buf << 6) | v as u32; bits += 6; if bits >= 8 { bits -= 8; out.push(((buf >> bits) & 0xFF) as u8); }
    }
    Some(out)
}


/// Generic browser cookie extractor for native streaming sign-on (Deezer, TIDAL, Spotify).
pub fn extract_domain_cookie_header(domain_suffixes: &[&str]) -> Result<String, String> {
    if domain_suffixes.is_empty() {
        return Err("No cookie domains specified.".into());
    }
    #[cfg(windows)]
    {
        let mut rows: Vec<(String, String, String)> = Vec::new();
        if let Some(profiles_dir) = dirs::config_dir().map(|d| d.join("Mozilla").join("Firefox").join("Profiles")) {
            if let Ok(rd) = std::fs::read_dir(&profiles_dir) {
                for entry in rd.flatten() {
                    let db = entry.path().join("cookies.sqlite");
                    if !db.exists() { continue; }
                    let tmp = std::env::temp_dir().join(format!("rechord_dom_ff_{}.sqlite", std::process::id()));
                    if !copy_sqlite_with_sidecars(&db, &tmp) { continue; }
                    if let Ok(conn) = rusqlite::Connection::open(&tmp) {
                        if let Ok(mut stmt) = conn.prepare("SELECT host, name, value FROM moz_cookies") {
                            if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
                                for (h, k, v) in iter.flatten() {
                                    let hl = h.to_ascii_lowercase();
                                    if domain_suffixes.iter().any(|s| hl.contains(s)) && !v.is_empty() {
                                        rows.push((h, k, v));
                                    }
                                }
                            }
                        }
                    }
                    remove_sqlite_with_sidecars(&tmp);
                    if !rows.is_empty() {
                        return Ok(build_cookie_header(&rows));
                    }
                }
            }
        }
        let local = dirs::data_local_dir().unwrap_or_default();
        let candidates = [
            local.join("Microsoft").join("Edge").join("User Data"),
            local.join("Google").join("Chrome").join("User Data"),
            local.join("BraveSoftware").join("Brave-Browser").join("User Data"),
        ];
        for ud in candidates {
            let Ok(master_key) = chromium_master_key(&ud) else { continue; };
            for prof in chromium_profiles(&ud) {
                let db = prof.join("Network").join("Cookies");
                let db = if db.exists() { db } else { prof.join("Cookies") };
                if !db.exists() { continue; }
                let tmp = std::env::temp_dir().join(format!("rechord_dom_cr_{}.sqlite", std::process::id()));
                if !copy_sqlite_with_sidecars(&db, &tmp) { continue; }
                if let Ok(conn) = rusqlite::Connection::open(&tmp) {
                    if let Ok(mut stmt) = conn.prepare("SELECT host_key, name, value, encrypted_value FROM cookies") {
                        if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Vec<u8>>(3)?))) {
                            for (h, k, plain, enc) in iter.flatten() {
                                let hl = h.to_ascii_lowercase();
                                if !domain_suffixes.iter().any(|s| hl.contains(s)) { continue; }
                                let v = if !plain.is_empty() { plain } else { decrypt_chromium_cookie(&enc, &master_key).unwrap_or_default() };
                                if !v.is_empty() { rows.push((h, k, v)); }
                            }
                        }
                    }
                }
                remove_sqlite_with_sidecars(&tmp);
                if !rows.is_empty() {
                    return Ok(build_cookie_header(&rows));
                }
            }
        }
        Err("No active browser session found yet. Complete sign-in in your browser and click Finish sign-in.".into())
    }
    #[cfg(not(windows))]
    {
        let _ = domain_suffixes;
        Err("Automatic browser session import is supported on Windows desktop.".into())
    }
}

/// Extracts a signed-in Deezer `arl` session cookie directly from the user's browser (no manual paste!).
pub fn extract_deezer_arl_from_browser() -> Result<String, String> {
    let hdr = extract_domain_cookie_header(&["deezer.com"])?;
    for part in hdr.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k.trim().eq_ignore_ascii_case("arl") && v.trim().len() >= 32 {
                return Ok(v.trim().to_string());
            }
        }
    }
    Err("Deezer sign-in cookie not detected yet — sign in at deezer.com in your browser and click Finish sign-in.".into())
}


/// Pure scanner extracting a `user_auth_token` / `qobuz_token` value from raw browser
/// LocalStorage LevelDB or JSON bytes (used for Chromium/Firefox web sign-in detection).
pub fn scan_bytes_for_qobuz_token(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    for key in ["user_auth_token", "qobuz_token"] {
        let mut scan = text.as_ref();
        while let Some(pos) = scan.find(key) {
            let after = &scan[pos + key.len()..];
            // Skip delimiters (`"`, `'`, `:`, `=`, whitespace, LevelDB control bytes)
            let mut idx = 0usize;
            let b = after.as_bytes();
            while idx < b.len() && idx < 16 {
                let c = b[idx];
                if c.is_ascii_alphanumeric() || c == b'-' || c == b'_' {
                    break;
                }
                idx += 1;
            }
            let start = idx;
            while idx < b.len() && (idx - start) < 256 {
                let c = b[idx];
                if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'+' | b'/' | b'=') {
                    idx += 1;
                } else {
                    break;
                }
            }
            let cand = &after[start..idx];
            if cand.len() >= 24 && !cand.eq_ignore_ascii_case("undefined") && !cand.eq_ignore_ascii_case("user_auth_token") {
                return Some(cand.to_string());
            }
            scan = after;
        }
    }
    None
}

/// Extracts a signed-in Qobuz `user_auth_token` directly from the user's web browser
/// after signing in at `https://play.qobuz.com/login` (checks both browser cookies
/// and LocalStorage for Chromium & Firefox — zero manual token paste or in-app password!).
pub fn extract_qobuz_auth_token_from_browser() -> Result<String, String> {
    // 1. Check standard browser cookies for qobuz.com
    if let Ok(hdr) = extract_domain_cookie_header(&["qobuz.com"]) {
        for part in hdr.split(';') {
            if let Some((k, v)) = part.trim().split_once('=') {
                let kl = k.trim().to_ascii_lowercase();
                let vt = v.trim();
                if matches!(kl.as_str(), "user_auth_token" | "qobuz_token" | "auth_token") && vt.len() >= 24 {
                    return Ok(vt.to_string());
                }
            }
        }
    }

    #[cfg(windows)]
    {
        // 2. Check Chromium Local Storage leveldb (Edge, Chrome, Brave) for play.qobuz.com
        let local = dirs::data_local_dir().unwrap_or_default();
        let roots = [
            local.join("Microsoft").join("Edge").join("User Data"),
            local.join("Google").join("Chrome").join("User Data"),
            local.join("BraveSoftware").join("Brave-Browser").join("User Data"),
        ];
        for ud in roots {
            for prof in chromium_profiles(&ud) {
                let ldb_dir = prof.join("Local Storage").join("leveldb");
                let Ok(rd) = std::fs::read_dir(&ldb_dir) else { continue; };
                let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
                    .flatten()
                    .filter_map(|e| {
                        let p = e.path();
                        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                        if matches!(ext, "ldb" | "log") {
                            let mt = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                            Some((mt, p))
                        } else {
                            None
                        }
                    })
                    .collect();
                files.sort_by(|a, b| b.0.cmp(&a.0));
                for (_, p) in files.into_iter().take(12) {
                    let tmp = std::env::temp_dir().join(format!("rechord_qb_ls_{}.tmp", std::process::id()));
                    let bytes = if copy_file_shared_win(&p, &tmp) {
                        let data = std::fs::read(&tmp).ok();
                        let _ = std::fs::remove_file(&tmp);
                        data
                    } else {
                        std::fs::read(&p).ok()
                    };
                    if let Some(raw) = bytes {
                        if let Some(tok) = scan_bytes_for_qobuz_token(&raw) {
                            return Ok(tok);
                        }
                    }
                }
            }
        }

        // 3. Check Firefox LocalStorage (`storage/default/https+++play.qobuz.com/ls/data.sqlite`)
        if let Some(profiles_dir) = dirs::config_dir().map(|d| d.join("Mozilla").join("Firefox").join("Profiles")) {
            if let Ok(rd) = std::fs::read_dir(&profiles_dir) {
                for entry in rd.flatten() {
                    let ls_db = entry.path().join("storage").join("default").join("https+++play.qobuz.com").join("ls").join("data.sqlite");
                    if !ls_db.exists() { continue; }
                    let tmp = std::env::temp_dir().join(format!("rechord_qb_ffls_{}.sqlite", std::process::id()));
                    if !copy_sqlite_with_sidecars(&ls_db, &tmp) { continue; }
                    let mut found_tok = None;
                    if let Ok(conn) = rusqlite::Connection::open(&tmp) {
                        if let Ok(mut stmt) = conn.prepare("SELECT key, value FROM data") {
                            if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))) {
                                for (k, v) in iter.flatten() {
                                    let kl = k.to_ascii_lowercase();
                                    if kl.contains("user_auth_token") || kl.contains("qobuz_token") {
                                        let s = String::from_utf8_lossy(&v).trim().trim_matches('"').to_string();
                                        if s.len() >= 24 {
                                            found_tok = Some(s);
                                            break;
                                        }
                                    } else if let Some(tok) = scan_bytes_for_qobuz_token(&v) {
                                        found_tok = Some(tok);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    remove_sqlite_with_sidecars(&tmp);
                    if let Some(tok) = found_tok {
                        return Ok(tok);
                    }
                }
            }
        }
    }

    Err("Qobuz web session not detected yet — sign in at play.qobuz.com in your browser and click Finish sign-in.".into())
}
