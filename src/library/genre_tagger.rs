use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::library::{primary_artist_name, MediaLibrary};

#[derive(Debug, Clone)]
pub struct GenreMapInputTrack {
    pub id: String,
    pub file_path: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
}

#[derive(Debug, Clone)]
pub struct GenreMapReport {
    pub patches: Vec<(String, String)>,
    pub mapped_local: usize,
    pub mapped_net: usize,
    pub cancelled: bool,
}

pub fn normalize_genre_tag(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { return None; }
    let first_part = trimmed.split([';', '/', '|']).next().unwrap_or(trimmed).trim();
    if first_part.is_empty() { return None; }
    let code_str = first_part.strip_prefix('(').and_then(|s| s.strip_suffix(')')).unwrap_or(first_part);
    if let Ok(code) = code_str.parse::<u8>() {
        if let Some(name) = id3v1_genre_name(code) { return Some(name.to_string()); }
    }
    let lower = first_part.to_ascii_lowercase();
    if matches!(lower.as_str(), "unknown" | "none" | "other" | "n/a" | "null") { return None; }
    Some(first_part.to_string())
}

fn id3v1_genre_name(code: u8) -> Option<&'static str> {
    match code {
        0 => Some("Blues"), 1 => Some("Classic Rock"), 2 => Some("Country"), 3 => Some("Dance"),
        4 => Some("Disco"), 5 => Some("Funk"), 6 => Some("Grunge"), 7 => Some("Hip-Hop"),
        8 => Some("Jazz"), 9 => Some("Metal"), 10 => Some("New Age"), 12 => Some("Oldies"),
        13 => Some("Pop"), 14 => Some("R&B"), 15 => Some("Rap"), 16 => Some("Reggae"),
        17 => Some("Rock"), 18 => Some("Techno"), 20 => Some("Alternative"), 21 => Some("Ska"),
        22 => Some("Death Metal"), 23 => Some("Pranks"), 24 => Some("Soundtrack"), 32 => Some("Classical"),
        37 => Some("Sound Clip"), 40 => Some("Alternative Rock"), 43 => Some("Punk"), 52 => Some("Electronic"),
        77 => Some("Musical"), 79 => Some("Hard Rock"), 80 => Some("Folk"), 101 => Some("Anime"),
        107 => Some("J-Pop"), 125 => Some("Indie"), 126 => Some("Dancehall"),
        _ => None,
    }
}

pub fn infer_and_fill_library_genres(library: &mut MediaLibrary, allow_network_lookup: bool) -> (usize, usize) {
    let snapshot: Vec<GenreMapInputTrack> = library.tracks.iter().map(|t| GenreMapInputTrack {
        id: t.id.clone(),
        file_path: t.file_path.clone(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        genre: t.genre.clone(),
    }).collect();
    let cancel = Arc::new(AtomicBool::new(false));
    let report = run_genre_map_worker(snapshot, allow_network_lookup, cancel, |_, _| {});
    let patch_map: HashMap<String, String> = report.patches.into_iter().collect();
    for t in &mut library.tracks {
        if let Some(g) = patch_map.get(&t.id) {
            t.genre = g.clone();
        }
    }
    (report.mapped_local, report.mapped_net)
}

pub fn run_genre_map_worker<F>(
    tracks: Vec<GenreMapInputTrack>,
    allow_network_lookup: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> GenreMapReport
where
    F: FnMut(usize, usize),
{
    let total = tracks.len();
    let mut album_genres: HashMap<String, String> = HashMap::new();
    let mut artist_genres: HashMap<String, String> = HashMap::new();
    for t in &tracks {
        if let Some(g) = normalize_genre_tag(&t.genre) {
            let alb_k = format!("{}|{}", t.album.trim().to_ascii_lowercase(), primary_artist_name(&t.artist).to_ascii_lowercase());
            album_genres.entry(alb_k).or_insert_with(|| g.clone());
            artist_genres.entry(primary_artist_name(&t.artist).to_ascii_lowercase()).or_insert(g);
        }
    }
    let mut net_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut patches = Vec::new();
    let (mut mapped_local, mut mapped_net) = (0usize, 0usize);
    let mut cancelled = false;

    for (idx, t) in tracks.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if idx % 16 == 0 {
            on_progress(idx, total);
        }
        if let Some(norm) = normalize_genre_tag(&t.genre) {
            if norm != t.genre {
                patches.push((t.id, norm));
            }
            continue;
        }
        if let Some(p) = t.file_path.as_deref() {
            let probed = crate::library::probe_audio_file(Path::new(p), &t.id);
            if let Some(g) = normalize_genre_tag(&probed.genre) {
                mapped_local += 1;
                patches.push((t.id, g));
                continue;
            }
        }
        let art_clean = primary_artist_name(&t.artist).to_string();
        let alb_k = format!("{}|{}", t.album.trim().to_ascii_lowercase(), art_clean.to_ascii_lowercase());
        let art_k = art_clean.to_ascii_lowercase();
        if let Some(g) = album_genres.get(&alb_k).or_else(|| artist_genres.get(&art_k)) {
            mapped_local += 1;
            patches.push((t.id, g.clone()));
            continue;
        }
        if allow_network_lookup && net_cache.len() < 120 && !art_clean.is_empty() && !art_clean.eq_ignore_ascii_case("Unknown Artist") {
            let key = format!("{}|{}", art_k, t.title.trim().to_ascii_lowercase());
            let lookup = if let Some(cached) = net_cache.get(&key) {
                cached.clone()
            } else {
                let found = lookup_itunes_genre(&art_clean, &t.title);
                net_cache.insert(key, found.clone());
                found
            };
            if let Some(g) = lookup.and_then(|s| normalize_genre_tag(&s)) {
                album_genres.entry(alb_k).or_insert_with(|| g.clone());
                artist_genres.entry(art_k).or_insert(g.clone());
                mapped_net += 1;
                patches.push((t.id, g));
            }
        }
    }
    on_progress(total, total);
    GenreMapReport { patches, mapped_local, mapped_net, cancelled }
}

fn lookup_itunes_genre(artist: &str, title: &str) -> Option<String> {
    let term = crate::addons::url_encode_simple(&format!("{artist} {title}"));
    let url = format!("https://itunes.apple.com/search?term={term}&media=music&entity=song&limit=1");
    let resp = ureq::get(&url).timeout(std::time::Duration::from_secs(4)).set("User-Agent", "ReChord-PC/1.16").call().ok()?;
    let val: serde_json::Value = resp.into_json().ok()?;
    val.pointer("/results/0/primaryGenreName").and_then(|v| v.as_str()).and_then(normalize_genre_tag)
}

pub fn write_genre_tag_lossless(path: &Path, genre: &str) -> Result<(), String> {
    let Some(clean_genre) = normalize_genre_tag(genre) else { return Err("Empty or invalid genre".into()); };
    if !path.is_file() { return Err("Audio file not found".into()); }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let tmp_path = path.with_extension(format!("rechord_tag_tmp.{ext}"));
    let status = crate::platform::process_utils::hidden_command("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i", &path.to_string_lossy(), "-map", "0", "-c", "copy", "-map_metadata", "0", "-metadata", &format!("genre={clean_genre}"), &tmp_path.to_string_lossy()])
        .status().map_err(|e| format!("ffmpeg unavailable: {e}"))?;
    if !status.success() || !tmp_path.is_file() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("ffmpeg metadata copy failed".into());
    }
    std::fs::rename(&tmp_path, path).map_err(|e| { let _ = std::fs::remove_file(&tmp_path); format!("replace file failed: {e}") })
}
