use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::library::{primary_artist_name, MediaLibrary, TrackEntry};

/// How many classified tracks accumulate before flushing an incremental batch
/// to the UI and persisting a checkpoint to disk.
pub const CLASSIFY_BATCH_SIZE: usize = 25;

/// Cap on the online lookup cache so 50,000+ track runs stay memory-bounded.
const MAX_NET_CACHE_ENTRIES: usize = 20_000;

/// Minimum spacing between progress events sent over the UI channel so the
/// egui event loop is never flooded on huge libraries.
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

/// Polite delay between live HTTP requests to avoid HTTP 429 bans from public
/// metadata endpoints during multi-thousand-song batch runs.
const BASE_HTTP_PACING: Duration = Duration::from_millis(220);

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
pub struct GenreBatchUpdate {
    pub patches: Vec<(String, String)>,
    pub done: usize,
    pub total: usize,
    pub mapped_local: usize,
    pub mapped_net: usize,
    pub files_tagged: usize,
    pub files_skipped: usize,
    pub current_track: String,
}

#[derive(Debug, Clone)]
pub struct GenreMapReport {
    pub patches: Vec<(String, String)>,
    pub scanned_tracks: Option<Vec<TrackEntry>>,
    pub newly_discovered: usize,
    pub mapped_local: usize,
    pub mapped_net: usize,
    pub files_tagged: usize,
    pub files_skipped: usize,
    pub untagged_remaining: usize,
    pub cancelled: bool,
}

#[derive(Debug, Clone)]
pub struct ClassifyJobConfig {
    pub watched_folders: Vec<String>,
    pub existing_tracks: Vec<TrackEntry>,
    pub active_playing_path: Option<String>,
    pub allow_network_lookup: bool,
    pub write_file_tags: bool,
    pub batch_size: usize,
}

pub fn normalize_genre_tag(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first_part = trimmed.split([';', '/', '|']).next().unwrap_or(trimmed).trim();
    if first_part.is_empty() {
        return None;
    }
    let code_str = first_part
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(first_part);
    if let Ok(code) = code_str.parse::<u8>() {
        if let Some(name) = id3v1_genre_name(code) {
            return Some(name.to_string());
        }
    }
    let lower = first_part.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "unknown" | "none" | "other" | "n/a" | "null" | "genre" | "music"
    ) {
        return None;
    }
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

fn genre_http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(8))
            .user_agent("ReChord-PC/1.16")
            .build()
    })
}

fn sleep_cancellable(dur: Duration, cancel: &AtomicBool) {
    let end = Instant::now() + dur;
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let rem = end.saturating_duration_since(Instant::now());
        std::thread::sleep(rem.min(Duration::from_millis(50)));
    }
}

/// Cleans common noise from track titles ("(Official Video)", "[Remastered]", etc.)
/// to improve online genre matching accuracy.
pub fn clean_lookup_title(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    for ch in raw.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_brack += 1,
            ']' => depth_brack = depth_brack.saturating_sub(1),
            _ if depth_paren == 0 && depth_brack == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out.split(" - ").next().unwrap_or(&out).trim();
    if cleaned.is_empty() {
        raw.trim().to_string()
    } else {
        cleaned.to_string()
    }
}

/// Returns true if `file_path` lies inside one of the Manage Media Library directories.
/// If `watched_folders` is empty, all local library tracks are eligible.
fn is_in_watched_folders(file_path: Option<&str>, watched_folders: &[String]) -> bool {
    if watched_folders.is_empty() {
        return true;
    }
    let Some(fp) = file_path else {
        return true;
    };
    let norm_fp = fp.replace('\\', "/").to_ascii_lowercase();
    watched_folders.iter().any(|dir| {
        let mut norm_dir = dir.trim().replace('\\', "/").to_ascii_lowercase();
        if !norm_dir.ends_with('/') {
            norm_dir.push('/');
        }
        norm_fp.starts_with(&norm_dir)
    })
}

fn is_path_currently_playing(path: &Path, active_playing_path: Option<&str>) -> bool {
    let Some(active) = active_playing_path else {
        return false;
    };
    path.to_string_lossy()
        .replace('\\', "/")
        .eq_ignore_ascii_case(&active.replace('\\', "/"))
}

/// Checks once whether `ffmpeg` is available on the system before trying
/// thousands of per-file property writes.
fn is_ffmpeg_available() -> bool {
    crate::platform::process_utils::hidden_command("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn infer_and_fill_library_genres(library: &mut MediaLibrary, allow_network_lookup: bool) -> (usize, usize) {
    let snapshot: Vec<GenreMapInputTrack> = library
        .tracks
        .iter()
        .map(|t| GenreMapInputTrack {
            id: t.id.clone(),
            file_path: t.file_path.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            genre: t.genre.clone(),
        })
        .collect();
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

/// Backwards-compatible worker entrypoint (in-memory classification).
pub fn run_genre_map_worker<F>(
    tracks: Vec<GenreMapInputTrack>,
    allow_network_lookup: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> GenreMapReport
where
    F: FnMut(usize, usize),
{
    let synthetic_tracks: Vec<TrackEntry> = tracks
        .into_iter()
        .map(|t| {
            let mut e = TrackEntry::stream_stub(t.id, &t.title, &t.artist, &t.album, "FLAC", "Local");
            e.file_path = t.file_path;
            e.genre = t.genre;
            e
        })
        .collect();
    let cfg = ClassifyJobConfig {
        watched_folders: Vec::new(),
        existing_tracks: synthetic_tracks,
        active_playing_path: None,
        allow_network_lookup,
        write_file_tags: false,
        batch_size: CLASSIFY_BATCH_SIZE,
    };
    run_genre_classify_pipeline(
        cfg,
        cancel,
        |_phase, done, total| on_progress(done, total),
        |_batch| {},
    )
}

/// Full crash-safe, freeze-proof Genre classification pipeline:
/// 1. Scans Manage Media Library `watched_folders` (if configured) to include all files on disk.
/// 2. Finds every track lacking a valid genre tag.
/// 3. Resolves genres via embedded tags -> album/artist inference -> rate-limited online lookup (iTunes + Deezer).
/// 4. Persists the genre tag directly into the audio file's properties via Windows-safe atomic rewrite.
/// 5. Flushes incremental `GenreBatchUpdate` chunks so the UI and `library.json` stay updated in batches.
pub fn run_genre_classify_pipeline<P, B>(
    cfg: ClassifyJobConfig,
    cancel: Arc<AtomicBool>,
    mut on_progress: P,
    mut on_batch: B,
) -> GenreMapReport
where
    P: FnMut(String, usize, usize),
    B: FnMut(GenreBatchUpdate),
{
    let batch_size = cfg.batch_size.max(1);

    // Step 1: Sync Manage Media Library directories off the UI thread.
    let (mut all_tracks, newly_discovered) = if !cfg.watched_folders.is_empty() {
        on_progress("Checking Manage Media Library folders...".to_string(), 0, 0);
        if cancel.load(Ordering::Relaxed) {
            return GenreMapReport {
                patches: Vec::new(),
                scanned_tracks: None,
                newly_discovered: 0,
                mapped_local: 0,
                mapped_net: 0,
                files_tagged: 0,
                files_skipped: 0,
                untagged_remaining: 0,
                cancelled: true,
            };
        }
        MediaLibrary::scan_folders(&cfg.watched_folders, &cfg.existing_tracks)
    } else {
        (cfg.existing_tracks, 0)
    };

    // Build initial album & artist genre dictionaries from already-tagged tracks.
    let mut album_genres: HashMap<String, String> = HashMap::new();
    let mut artist_genres: HashMap<String, String> = HashMap::new();
    let mut pending_indices: Vec<usize> = Vec::new();
    let mut all_patches: Vec<(String, String)> = Vec::new();
    let mut batch_patches: Vec<(String, String)> = Vec::with_capacity(batch_size);

    for (i, t) in all_tracks.iter_mut().enumerate() {
        if let Some(norm) = normalize_genre_tag(&t.genre) {
            let art_clean = primary_artist_name(&t.artist).to_ascii_lowercase();
            let alb_k = format!("{}|{}", t.album.trim().to_ascii_lowercase(), art_clean);
            if !t.album.trim().is_empty() {
                album_genres.entry(alb_k).or_insert_with(|| norm.clone());
            }
            if !art_clean.is_empty() && art_clean != "unknown artist" {
                artist_genres.entry(art_clean).or_insert_with(|| norm.clone());
            }
            if norm != t.genre {
                t.genre = norm.clone();
                all_patches.push((t.id.clone(), norm.clone()));
                batch_patches.push((t.id.clone(), norm));
            }
        } else if !t.is_video() && is_in_watched_folders(t.file_path.as_deref(), &cfg.watched_folders) {
            pending_indices.push(i);
        }
    }

    let total = pending_indices.len();
    on_progress(
        format!("Found {total} untagged song{} to classify...", if total == 1 { "" } else { "s" }),
        0,
        total,
    );

    if total == 0 {
        if !batch_patches.is_empty() {
            on_batch(GenreBatchUpdate {
                patches: std::mem::take(&mut batch_patches),
                done: 0,
                total: 0,
                mapped_local: 0,
                mapped_net: 0,
                files_tagged: 0,
                files_skipped: 0,
                current_track: String::new(),
            });
        }
        return GenreMapReport {
            patches: all_patches,
            scanned_tracks: if !cfg.watched_folders.is_empty() { Some(all_tracks) } else { None },
            newly_discovered,
            mapped_local: 0,
            mapped_net: 0,
            files_tagged: 0,
            files_skipped: 0,
            untagged_remaining: 0,
            cancelled: false,
        };
    }

    let ffmpeg_ready = cfg.write_file_tags && is_ffmpeg_available();
    let mut net_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut artist_net_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut seen_failed_dirs: HashSet<PathBuf> = HashSet::new();

    let (mut mapped_local, mut mapped_net) = (0usize, 0usize);
    let (mut files_tagged, mut files_skipped) = (0usize, 0usize);
    let mut untagged_remaining = 0usize;
    let mut cancelled = false;
    let mut consecutive_rate_limits = 0u32;
    let mut last_http_at: Option<Instant> = None;
    let mut last_progress_emit = Instant::now() - PROGRESS_EMIT_INTERVAL;

    for (done_idx, track_idx) in pending_indices.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        let (id, file_path, title, artist, album) = {
            let t = &all_tracks[track_idx];
            (
                t.id.clone(),
                t.file_path.clone(),
                t.title.clone(),
                t.artist.clone(),
                t.album.clone(),
            )
        };

        if last_progress_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
            let phase = format!(
                "Classifying genres ({}/{total}) · {}...",
                done_idx + 1,
                truncate_label(&title, 34)
            );
            on_progress(phase, done_idx, total);
            last_progress_emit = Instant::now();
        }

        let art_clean = primary_artist_name(&artist).to_string();
        let art_k = art_clean.to_ascii_lowercase();
        let alb_k = format!("{}|{}", album.trim().to_ascii_lowercase(), art_k);
        let mut resolved_genre: Option<(String, bool)> = None;
        let mut already_embedded_in_file = false;

        if let Some(ref p) = file_path {
            let path = Path::new(p);
            if path.is_file() {
                let probed = crate::library::probe_audio_file(path, &id);
                if let Some(g) = normalize_genre_tag(&probed.genre) {
                    already_embedded_in_file = true;
                    resolved_genre = Some((g, false));
                }
            }
        }

        if resolved_genre.is_none() {
            if let Some(g) = album_genres
                .get(&alb_k)
                .filter(|_| !album.trim().is_empty())
                .or_else(|| artist_genres.get(&art_k))
            {
                resolved_genre = Some((g.clone(), false));
            }
        }

        if resolved_genre.is_none()
            && cfg.allow_network_lookup
            && !art_clean.is_empty()
            && !art_clean.eq_ignore_ascii_case("Unknown Artist")
        {
            let clean_title = clean_lookup_title(&title);
            let track_key = format!("{}|{}", art_k, clean_title.to_ascii_lowercase());

            let lookup = if let Some(cached) = net_cache.get(&track_key) {
                cached.clone()
            } else {
                if let Some(prev) = last_http_at {
                    let backoff_mult = 1u32.checked_shl(consecutive_rate_limits.min(4)).unwrap_or(16);
                    let wait = BASE_HTTP_PACING.saturating_mul(backoff_mult);
                    if let Some(rem) = wait.checked_sub(prev.elapsed()) {
                        sleep_cancellable(rem, &cancel);
                        if cancel.load(Ordering::Relaxed) {
                            cancelled = true;
                            break;
                        }
                    }
                }
                last_http_at = Some(Instant::now());

                let (found, rate_limited) = lookup_online_genre(&art_clean, &clean_title, &artist_net_cache);
                if rate_limited {
                    consecutive_rate_limits = (consecutive_rate_limits + 1).min(5);
                } else {
                    consecutive_rate_limits = 0;
                }

                if net_cache.len() >= MAX_NET_CACHE_ENTRIES {
                    net_cache.clear();
                }
                net_cache.insert(track_key, found.clone());
                if let Some(ref g) = found {
                    if artist_net_cache.len() >= MAX_NET_CACHE_ENTRIES / 2 {
                        artist_net_cache.clear();
                    }
                    artist_net_cache.entry(art_k.clone()).or_insert_with(|| Some(g.clone()));
                }
                found
            };

            if let Some(g) = lookup.and_then(|s| normalize_genre_tag(&s)) {
                resolved_genre = Some((g, true));
            }
        }

        if let Some((genre, from_net)) = resolved_genre {
            if !album.trim().is_empty() {
                album_genres.entry(alb_k).or_insert_with(|| genre.clone());
            }
            if !art_k.is_empty() && art_k != "unknown artist" {
                artist_genres.entry(art_k).or_insert_with(|| genre.clone());
            }
            if from_net {
                mapped_net += 1;
            } else {
                mapped_local += 1;
            }

            if ffmpeg_ready && !already_embedded_in_file {
                if let Some(ref p) = file_path {
                    let path = Path::new(p);
                    let parent_unwritable = path
                        .parent()
                        .map(|dir| seen_failed_dirs.contains(dir))
                        .unwrap_or(false);
                    if !parent_unwritable
                        && !is_path_currently_playing(path, cfg.active_playing_path.as_deref())
                    {
                        match write_genre_tag_lossless(path, &genre) {
                            Ok(()) => files_tagged += 1,
                            Err(err) => {
                                files_skipped += 1;
                                if err.contains("Permission denied") || err.contains("Access is denied") {
                                    if let Some(dir) = path.parent() {
                                        seen_failed_dirs.insert(dir.to_path_buf());
                                    }
                                }
                            }
                        }
                    } else {
                        files_skipped += 1;
                    }
                }
            }

            all_tracks[track_idx].genre = genre.clone();
            all_patches.push((id.clone(), genre.clone()));
            batch_patches.push((id, genre));

            if batch_patches.len() >= batch_size {
                on_batch(GenreBatchUpdate {
                    patches: std::mem::take(&mut batch_patches),
                    done: done_idx + 1,
                    total,
                    mapped_local,
                    mapped_net,
                    files_tagged,
                    files_skipped,
                    current_track: title,
                });
            }
        } else {
            untagged_remaining += 1;
        }
    }

    if !batch_patches.is_empty() {
        on_batch(GenreBatchUpdate {
            patches: std::mem::take(&mut batch_patches),
            done: if cancelled { mapped_local + mapped_net } else { total },
            total,
            mapped_local,
            mapped_net,
            files_tagged,
            files_skipped,
            current_track: String::new(),
        });
    }

    on_progress(
        if cancelled {
            "Classification cancelled — saving progress...".to_string()
        } else {
            "Finishing genre classification...".to_string()
        },
        if cancelled { mapped_local + mapped_net } else { total },
        total,
    );

    GenreMapReport {
        patches: all_patches,
        scanned_tracks: if !cfg.watched_folders.is_empty() { Some(all_tracks) } else { None },
        newly_discovered,
        mapped_local,
        mapped_net,
        files_tagged,
        files_skipped,
        untagged_remaining,
        cancelled,
    }
}

fn lookup_online_genre(
    artist: &str,
    title: &str,
    artist_cache: &HashMap<String, Option<String>>,
) -> (Option<String>, bool) {
    let mut rate_limited = false;
    match lookup_itunes_song_genre(artist, title) {
        LookupOutcome::Found(g) => return (Some(g), false),
        LookupOutcome::RateLimited => rate_limited = true,
        LookupOutcome::Miss => {}
    }

    match lookup_deezer_genre(artist, title) {
        LookupOutcome::Found(g) => return (Some(g), rate_limited),
        LookupOutcome::RateLimited => rate_limited = true,
        LookupOutcome::Miss => {}
    }

    let art_k = artist.to_ascii_lowercase();
    if let Some(cached) = artist_cache.get(&art_k) {
        return (cached.clone(), rate_limited);
    }

    if !rate_limited {
        if let LookupOutcome::Found(g) = lookup_itunes_artist_genre(artist) {
            return (Some(g), false);
        }
    }

    (None, rate_limited)
}

enum LookupOutcome {
    Found(String),
    Miss,
    RateLimited,
}

fn lookup_itunes_song_genre(artist: &str, title: &str) -> LookupOutcome {
    let term = crate::addons::url_encode_simple(&format!("{artist} {title}"));
    let url = format!("https://itunes.apple.com/search?term={term}&media=music&entity=song&limit=3");
    let resp = match genre_http_agent().get(&url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429 | 403, _)) => return LookupOutcome::RateLimited,
        Err(_) => return LookupOutcome::Miss,
    };
    let Ok(val) = resp.into_json::<serde_json::Value>() else {
        return LookupOutcome::Miss;
    };
    let Some(results) = val.get("results").and_then(|v| v.as_array()) else {
        return LookupOutcome::Miss;
    };
    let art_lower = artist.to_ascii_lowercase();
    for item in results {
        let cand_art = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if cand_art.contains(&art_lower) || art_lower.contains(&cand_art) {
            if let Some(g) = item
                .get("primaryGenreName")
                .and_then(|v| v.as_str())
                .and_then(normalize_genre_tag)
            {
                return LookupOutcome::Found(g);
            }
        }
    }
    if let Some(g) = results
        .first()
        .and_then(|r| r.get("primaryGenreName"))
        .and_then(|v| v.as_str())
        .and_then(normalize_genre_tag)
    {
        return LookupOutcome::Found(g);
    }
    LookupOutcome::Miss
}

fn lookup_itunes_artist_genre(artist: &str) -> LookupOutcome {
    let term = crate::addons::url_encode_simple(artist);
    let url = format!("https://itunes.apple.com/search?term={term}&media=music&entity=musicArtist&limit=1");
    let resp = match genre_http_agent().get(&url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429 | 403, _)) => return LookupOutcome::RateLimited,
        Err(_) => return LookupOutcome::Miss,
    };
    let Ok(val) = resp.into_json::<serde_json::Value>() else {
        return LookupOutcome::Miss;
    };
    if let Some(g) = val
        .pointer("/results/0/primaryGenreName")
        .and_then(|v| v.as_str())
        .and_then(normalize_genre_tag)
    {
        LookupOutcome::Found(g)
    } else {
        LookupOutcome::Miss
    }
}

fn lookup_deezer_genre(artist: &str, title: &str) -> LookupOutcome {
    let q = crate::addons::url_encode_simple(&format!("artist:\"{artist}\" track:\"{title}\""));
    let search_url = format!("https://api.deezer.com/search/track?q={q}&limit=1");
    let resp = match genre_http_agent().get(&search_url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429, _)) => return LookupOutcome::RateLimited,
        Err(_) => return LookupOutcome::Miss,
    };
    let Ok(val) = resp.into_json::<serde_json::Value>() else {
        return LookupOutcome::Miss;
    };
    let Some(album_id) = val.pointer("/data/0/album/id").and_then(|v| v.as_u64()) else {
        return LookupOutcome::Miss;
    };
    let album_url = format!("https://api.deezer.com/album/{album_id}");
    let album_resp = match genre_http_agent().get(&album_url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429, _)) => return LookupOutcome::RateLimited,
        Err(_) => return LookupOutcome::Miss,
    };
    let Ok(album_val) = album_resp.into_json::<serde_json::Value>() else {
        return LookupOutcome::Miss;
    };
    if let Some(g) = album_val
        .pointer("/genres/data/0/name")
        .and_then(|v| v.as_str())
        .and_then(normalize_genre_tag)
    {
        LookupOutcome::Found(g)
    } else {
        LookupOutcome::Miss
    }
}

/// Losslessly writes the normalized `genre` metadata tag into an audio file's
/// container properties using `ffmpeg -c copy` and a Windows-safe atomic swap.
pub fn write_genre_tag_lossless(path: &Path, genre: &str) -> Result<(), String> {
    let Some(clean_genre) = normalize_genre_tag(genre) else {
        return Err("Empty or invalid genre".into());
    };
    if !path.is_file() {
        return Err("Audio file not found".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext.is_empty() {
        return Err("Unsupported file without extension".into());
    }

    let parent = path.parent().ok_or_else(|| "Invalid file path".to_string())?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("track");
    let pid = std::process::id();
    let tmp_path = parent.join(format!(".{stem}.rechord_tmp_{pid}.{ext}"));
    let bak_path = parent.join(format!(".{stem}.rechord_bak_{pid}.{ext}"));

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        path.to_string_lossy().to_string(),
        "-map".into(),
        "0".into(),
        "-c".into(),
        "copy".into(),
        "-map_metadata".into(),
        "0".into(),
        "-metadata".into(),
        format!("genre={clean_genre}"),
    ];
    if ext == "mp3" {
        args.push("-id3v2_version".into());
        args.push("3".into());
    } else if matches!(ext.as_str(), "m4a" | "mp4" | "alac") {
        args.push("-movflags".into());
        args.push("+faststart".into());
    }
    args.push(tmp_path.to_string_lossy().to_string());

    let status = crate::platform::process_utils::hidden_command("ffmpeg")
        .args(&args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("ffmpeg unavailable: {e}"))?;

    let tmp_ok = status.success()
        && tmp_path
            .metadata()
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);
    if !tmp_ok {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("ffmpeg metadata copy failed".into());
    }

    replace_file_safely(&tmp_path, path, &bak_path)
}

/// Cross-platform safe replace: handles Windows where `fs::rename` fails when
/// `dest` already exists, rolling back `bak -> dest` if the final move fails.
pub fn replace_file_safely(tmp: &Path, dest: &Path, bak: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(bak);
    if let Err(e) = std::fs::rename(dest, bak) {
        let _ = std::fs::remove_file(tmp);
        return Err(format!("could not lock target file for tagging: {e}"));
    }
    match std::fs::rename(tmp, dest) {
        Ok(()) => {
            let _ = std::fs::remove_file(bak);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::rename(bak, dest);
            let _ = std::fs::remove_file(tmp);
            Err(format!("replace file failed: {e}"))
        }
    }
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
