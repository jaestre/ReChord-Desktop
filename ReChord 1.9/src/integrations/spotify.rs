//! Spotify Playlist & Liked Tracks importer.
//! Extracts track titles & artists from a public Spotify playlist URL or OAuth access token
//! so they can be matched directly against your Local Library, YouTube Music, or Hi-Res Add-ons.

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct SpotifyImportedTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// Extracts the Spotify playlist ID from URLs like `https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=...`
pub fn extract_playlist_id(url_or_id: &str) -> Option<String> {
    let trimmed = url_or_id.trim();
    if let Some(after) = trimmed.split("playlist/").nth(1) {
        let id = after.split(['?', '/', '&']).next().unwrap_or("");
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    if trimmed.len() == 22 && trimmed.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(trimmed.to_string());
    }
    None
}

/// Imports tracks from a Spotify playlist using the Spotify Web API (`access_token`).
pub fn import_spotify_playlist(
    playlist_url_or_id: &str,
    access_token: &str,
) -> Result<(String, Vec<SpotifyImportedTrack>), String> {
    let playlist_id = extract_playlist_id(playlist_url_or_id)
        .ok_or("Invalid Spotify playlist URL or 22-character playlist ID.")?;
    let token = access_token.trim();
    if token.is_empty() {
        return Err(
            "Enter a Spotify Web API Bearer token in Settings -> Integrations -> Spotify first."
                .into(),
        );
    }

    let url = format!("https://api.spotify.com/v1/playlists/{playlist_id}?fields=name,tracks.items(track(name,album(name),artists(name)))");
    let resp = ureq::get(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("Spotify API error: {e}"))?;

    let json: Value = resp
        .into_json()
        .map_err(|e| format!("Spotify JSON parse error: {e}"))?;

    let name = json
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("Spotify Playlist")
        .to_string();

    let mut tracks = Vec::new();
    if let Some(items) = json.pointer("/tracks/items").and_then(|v| v.as_array()) {
        for item in items {
            let Some(t) = item.get("track") else {
                continue;
            };
            let title = t
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let album = t
                .pointer("/album/name")
                .and_then(|v| v.as_str())
                .unwrap_or("Spotify")
                .to_string();
            let artist = t
                .get("artists")
                .and_then(|a| a.as_array())
                .and_then(|arr| arr.first())
                .and_then(|a| a.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("Unknown Artist")
                .to_string();
            if !title.is_empty() {
                tracks.push(SpotifyImportedTrack {
                    title,
                    artist,
                    album,
                });
            }
        }
    }

    Ok((name, tracks))
}

pub fn fetch_spotify_featured(access_token: &str) -> Result<Vec<(String, String, Option<String>)>, String> {
    let tok = access_token.trim(); if tok.is_empty() { return Err("Spotify not linked.".into()); }
    let val: serde_json::Value = ureq::get("https://api.spotify.com/v1/browse/new-releases?limit=12").set("Authorization", &format!("Bearer {tok}")).call().map_err(|e| format!("Spotify request failed: {e}"))?.into_json().map_err(|e| format!("Spotify JSON error: {e}"))?;
    let mut out = Vec::new();
    if let Some(items) = val.pointer("/albums/items").and_then(|v| v.as_array()) {
        for it in items {
            let title = it.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(); if title.is_empty() { continue; }
            let artist = it.get("artists").and_then(|a| a.as_array()).and_then(|arr| arr.first()).and_then(|x| x.get("name")).and_then(|v| v.as_str()).unwrap_or("Spotify").to_string();
            let art = it.get("images").and_then(|a| a.as_array()).and_then(|arr| arr.first()).and_then(|x| x.get("url")).and_then(|v| v.as_str()).map(|s| s.to_string());
            out.push((title, artist, art));
        }
    }
    Ok(out)
}
