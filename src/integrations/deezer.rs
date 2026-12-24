//! Native Deezer Account Session (ARL Cookie Verification via Deezer GW API).

use std::time::Duration;
use serde_json::Value;

const DEEZER_GW_URL: &str = "https://www.deezer.com/ajax/gw-light.php?method=deezer.getUserData&input=3&api_version=1.0&api_token=";
const DEEZER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct DeezerSession {
    pub arl: String,
    pub user_id: String,
    pub display_name: String,
    pub tier_label: String,
    pub can_stream_lossless: bool,
    pub api_token: String,
}

pub fn normalize_arl(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .strip_prefix("arl=")
        .unwrap_or(raw.trim())
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string();
    if cleaned.len() < 32 {
        None
    } else {
        Some(cleaned)
    }
}

/// Verifies a Deezer ARL session cookie live against `deezer.getUserData`.
pub fn verify_deezer_arl(raw_arl: &str) -> Result<DeezerSession, String> {
    let arl = normalize_arl(raw_arl)
        .ok_or_else(|| "Invalid Deezer ARL cookie (expected the full arl token from deezer.com).".to_string())?;
    let resp = ureq::post(DEEZER_GW_URL)
        .timeout(Duration::from_secs(10))
        .set("User-Agent", DEEZER_UA)
        .set("Cookie", &format!("arl={arl}"))
        .send_string("{}")
        .map_err(|e| format!("Cannot reach Deezer authentication endpoint: {e}"))?;
    let val: Value = resp
        .into_json()
        .map_err(|e| format!("Invalid Deezer response JSON: {e}"))?;
    let results = val
        .get("results")
        .ok_or_else(|| "Unexpected Deezer response (missing results).".to_string())?;
    let uid = results
        .pointer("/USER/USER_ID")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    if uid <= 0 {
        return Err("Deezer ARL cookie is invalid or expired (signed in as guest).".into());
    }
    let display_name = results
        .pointer("/USER/BLOG_NAME")
        .or_else(|| results.pointer("/USER/FIRSTNAME"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Deezer User")
        .to_string();
    let lossless = results
        .pointer("/USER/OPTIONS/web_lossless")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || results
            .pointer("/USER/OPTIONS/mobile_lossless")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let hq = results
        .pointer("/USER/OPTIONS/web_hq")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tier_label = if lossless {
        "Deezer HiFi (FLAC 16-bit/44.1kHz)".to_string()
    } else if hq {
        "Deezer Premium (320 kbps)".to_string()
    } else {
        "Deezer Free".to_string()
    };
    let api_token = results
        .get("checkForm")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(DeezerSession {
        arl,
        user_id: uid.to_string(),
        display_name,
        tier_label,
        can_stream_lossless: lossless,
        api_token,
    })
}


#[derive(Debug, Clone)]
pub struct DeezerTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub explicit: bool,
    pub artwork_url: Option<String>,
    pub preview_url: Option<String>,
}

/// Searches Deezer's catalog (`api.deezer.com/search`) for the signed-in Deezer Add-on.
pub fn search_tracks(query: &str, limit: usize) -> Result<Vec<DeezerTrack>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let resp = ureq::get("https://api.deezer.com/search")
        .timeout(Duration::from_secs(8))
        .set("User-Agent", DEEZER_UA)
        .query("q", q)
        .query("limit", &limit.clamp(1, 25).to_string())
        .call()
        .map_err(|e| format!("Deezer search failed: {e}"))?;
    let val: Value = resp.into_json().map_err(|e| format!("Deezer search JSON error: {e}"))?;
    let arr = val.get("data").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut out = Vec::with_capacity(arr.len());
    for it in arr {
        let id = it.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string))).unwrap_or_default();
        let title = it.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if id.is_empty() || title.is_empty() { continue; }
        let artist = it.pointer("/artist/name").and_then(|v| v.as_str()).unwrap_or("Unknown Artist").trim().to_string();
        let album = it.pointer("/album/title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let duration_secs = it.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let explicit = it.get("explicit_lyrics").and_then(|v| v.as_bool()).unwrap_or(false);
        let artwork_url = it.pointer("/album/cover_xl")
            .or_else(|| it.pointer("/album/cover_big"))
            .or_else(|| it.pointer("/album/cover_medium"))
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http"))
            .map(str::to_string);
        let preview_url = it.get("preview").and_then(|v| v.as_str()).filter(|s| s.starts_with("http")).map(str::to_string);
        out.push(DeezerTrack { id, title, artist, album, duration_secs, explicit, artwork_url, preview_url });
    }
    Ok(out)
}

/// Resolves an authenticated Deezer media URL (FLAC / MP3_320 / MP3_128) using the signed-in ARL session.
pub fn resolve_track_stream_url(track_id: &str, arl: &str, api_token: &str) -> Result<(String, bool), String> {
    let sess = if api_token.trim().is_empty() {
        verify_deezer_arl(arl)?
    } else {
        DeezerSession {
            arl: arl.trim().to_string(),
            user_id: String::new(),
            display_name: String::new(),
            tier_label: String::new(),
            can_stream_lossless: true,
            api_token: api_token.trim().to_string(),
        }
    };
    let cookie = format!("arl={}", sess.arl);
    // 1. Fetch user license_token + track TRACK_TOKEN via gw-light
    let ud: Value = ureq::post(DEEZER_GW_URL)
        .timeout(Duration::from_secs(8))
        .set("User-Agent", DEEZER_UA)
        .set("Cookie", &cookie)
        .send_string("{}")
        .map_err(|e| format!("Deezer session check failed: {e}"))?
        .into_json()
        .map_err(|e| format!("Deezer session JSON error: {e}"))?;
    let license_token = ud
        .pointer("/results/USER/OPTIONS/license_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Deezer account missing streaming license_token.".to_string())?
        .to_string();
    let check_form = ud
        .pointer("/results/checkForm")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&sess.api_token)
        .to_string();

    let song_url = format!(
        "https://www.deezer.com/ajax/gw-light.php?method=song.getData&input=3&api_version=1.0&api_token={}",
        crate::addons::url_encode_simple(&check_form)
    );
    let song_val: Value = ureq::post(&song_url)
        .timeout(Duration::from_secs(8))
        .set("User-Agent", DEEZER_UA)
        .set("Cookie", &cookie)
        .send_json(serde_json::json!({ "sng_id": track_id }))
        .map_err(|e| format!("Deezer song.getData failed: {e}"))?
        .into_json()
        .map_err(|e| format!("Deezer song JSON error: {e}"))?;
    let track_token = song_val
        .pointer("/results/TRACK_TOKEN")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Deezer track token unavailable for this account/region.".to_string())?;

    let media_req = serde_json::json!({
        "license_token": license_token,
        "media": [{
            "type": "FULL",
            "formats": [
                { "cipher": "BF_CBC_STRIPE", "format": "FLAC" },
                { "cipher": "BF_CBC_STRIPE", "format": "MP3_320" },
                { "cipher": "BF_CBC_STRIPE", "format": "MP3_128" }
            ]
        }],
        "track_tokens": [track_token]
    });
    let mval: Value = ureq::post("https://media.deezer.com/v1/get_url")
        .timeout(Duration::from_secs(10))
        .set("User-Agent", DEEZER_UA)
        .send_json(media_req)
        .map_err(|e| format!("Deezer media URL lookup failed: {e}"))?
        .into_json()
        .map_err(|e| format!("Deezer media JSON error: {e}"))?;
    let media_arr = mval.pointer("/data/0/media").and_then(|v| v.as_array());
    if let Some(arr) = media_arr {
        for m in arr {
            let fmt = m.get("format").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(u) = m.pointer("/sources/0/url").and_then(|v| v.as_str()).filter(|s| s.starts_with("http")) {
                return Ok((u.to_string(), fmt.eq_ignore_ascii_case("FLAC")));
            }
        }
    }
    Err("Deezer returned no playable stream URL (check active HiFi/Premium subscription).".into())
}

/// Downloads a Deezer track via the signed-in Deezer Add-on and finalizes it to a tagged `.flac`
/// file using `streaming::finalize_streaming_download_to_flac`.
pub fn download_track_to_flac(
    item: &DeezerTrack,
    arl: &str,
    api_token: &str,
    dest_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let (url, _is_lossless) = resolve_track_stream_url(&item.id, arl, api_token)?;
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("Cannot create downloads folder: {e}"))?;
    let tmp = dest_dir.join(format!(".deezer_dl_{}_{}.bin", item.id, std::process::id()));
    let mut reader = ureq::get(&url)
        .timeout(Duration::from_secs(45))
        .set("User-Agent", DEEZER_UA)
        .call()
        .map_err(|e| format!("Deezer audio fetch failed: {e}"))?
        .into_reader();
    if let Err(e) = std::fs::File::create(&tmp).and_then(|mut f| std::io::copy(&mut reader, &mut f)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Deezer temp write failed: {e}"));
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
