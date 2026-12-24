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
