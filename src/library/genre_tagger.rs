use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::library::{primary_artist_name, MediaLibrary, TrackEntry};

/// How many classified tracks accumulate before flushing an incremental batch
/// to the UI and persisting a checkpoint to disk.
pub const CLASSIFY_BATCH_SIZE: usize = 64;

/// Cap on the online lookup cache so 50,000+ track runs stay memory-bounded.
const MAX_NET_CACHE_ENTRIES: usize = 30_000;

/// Minimum spacing between progress events sent over the UI channel so the
/// egui event loop is never flooded on huge libraries.
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

/// Per-host polite pacing (iTunes & Deezer each get their own limiter instead of
/// blocking all hosts globally on one 220 ms sleep).
const ITUNES_PACING: Duration = Duration::from_millis(95);
const DEEZER_PACING: Duration = Duration::from_millis(110);
const MUSICBRAINZ_PACING: Duration = Duration::from_millis(1050);

/// Number of concurrent HTTP workers for deduplicated artist/album lookups.
const NET_WORKERS: usize = 4;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum GenreTier {
    /// Umbrella / regional / non-musical buckets (e.g. "Asian Music", "OPM", "Worldwide").
    Umbrella = 0,
    /// Broad parent genre (e.g. "Pop", "Rock", "Electronic").
    Broad = 1,
    /// Specific genre (e.g. "K-Pop", "Alternative Rock", "J-Rock", "City Pop").
    Specific = 2,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedGenreCache {
    /// Keyed by `"artist_lower|album_lower"` -> `Some("K-Pop")` or `Some("")` (negative cache).
    album_genres: HashMap<String, String>,
    /// Keyed by `"artist_lower"` -> `Some("Alternative Rock")` or `Some("")` (negative cache).
    artist_genres: HashMap<String, String>,
}

fn persistent_cache_path() -> PathBuf {
    crate::storage::persistence::data_root_dir().join("genre_lookup_cache.json")
}

fn load_persistent_cache() -> PersistedGenreCache {
    let p = persistent_cache_path();
    let Ok(raw) = fs::read_to_string(&p) else {
        return PersistedGenreCache::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_persistent_cache(cache: &PersistedGenreCache) {
    let p = persistent_cache_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut trimmed = PersistedGenreCache::default();
    for (k, v) in cache.album_genres.iter().take(MAX_NET_CACHE_ENTRIES) {
        trimmed.album_genres.insert(k.clone(), v.clone());
    }
    for (k, v) in cache.artist_genres.iter().take(MAX_NET_CACHE_ENTRIES / 2) {
        trimmed.artist_genres.insert(k.clone(), v.clone());
    }
    if let Ok(json) = serde_json::to_string(&trimmed) {
        let _ = fs::write(&p, json);
    }
}

fn is_umbrella_or_noise_token(lower: &str) -> bool {
    matches!(
        lower,
        ""
            | "unknown"
            | "none"
            | "other"
            | "n/a"
            | "null"
            | "genre"
            | "music"
            | "asian music"
            | "asian"
            | "asia"
            | "opm"
            | "original pilipino music"
            | "pinoy"
            | "pinoy pop"
            | "pinoy rock"
            | "world"
            | "worldwide"
            | "international"
            | "regional"
            | "foreign"
            | "vocal"
            | "general"
            | "miscellaneous"
            | "misc"
            | "hits"
            | "top 40"
            | "seen live"
            | "favorites"
            | "favourites"
            | "korean"
            | "japanese"
            | "filipino"
            | "philippines"
    )
}

fn canonicalize_single_genre(raw: &str) -> Option<(String, GenreTier)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let code_str = trimmed
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(trimmed);
    let candidate = if let Ok(code) = code_str.parse::<u8>() {
        id3v1_genre_name(code)?
    } else {
        trimmed
    };

    let lower = candidate.to_ascii_lowercase();
    if is_umbrella_or_noise_token(&lower) {
        return None;
    }

    // Canonicalize common synonyms and casing inconsistencies.
    let (canon, tier) = match lower.as_str() {
        "k-pop" | "kpop" | "k pop" | "korean pop" => ("K-Pop", GenreTier::Specific),
        "j-pop" | "jpop" | "j pop" | "japanese pop" => ("J-Pop", GenreTier::Specific),
        "j-rock" | "jrock" | "japanese rock" => ("J-Rock", GenreTier::Specific),
        "city pop" => ("City Pop", GenreTier::Specific),
        "c-pop" | "cpop" => ("C-Pop", GenreTier::Specific),
        "alt-rock" | "alt rock" | "alternative rock" => ("Alternative Rock", GenreTier::Specific),
        "pop rock" | "pop-rock" => ("Pop Rock", GenreTier::Specific),
        "indie rock" | "indie-rock" => ("Indie Rock", GenreTier::Specific),
        "indie pop" | "indie-pop" => ("Indie Pop", GenreTier::Specific),
        "synth-pop" | "synthpop" | "synth pop" => ("Synth-Pop", GenreTier::Specific),
        "hip hop" | "hip-hop" | "rap/hip hop" => ("Hip-Hop", GenreTier::Specific),
        "r&b" | "r&b/soul" | "rnb" | "contemporary r&b" => ("R&B", GenreTier::Specific),
        "dnb" | "drum and bass" | "drum & bass" => ("Drum & Bass", GenreTier::Specific),
        "edm" | "dance/electronic" => ("Electronic", GenreTier::Broad),
        "pop" => ("Pop", GenreTier::Broad),
        "rock" => ("Rock", GenreTier::Broad),
        "alternative" => ("Alternative", GenreTier::Broad),
        "electronic" => ("Electronic", GenreTier::Broad),
        "indie" => ("Indie", GenreTier::Broad),
        "dance" => ("Dance", GenreTier::Broad),
        "jazz" => ("Jazz", GenreTier::Broad),
        "classical" => ("Classical", GenreTier::Broad),
        "metal" => ("Metal", GenreTier::Broad),
        "folk" => ("Folk", GenreTier::Broad),
        "soundtrack" | "anime" | "shoegaze" | "synthwave" | "lo-fi" | "ambient" | "punk"
        | "grunge" | "blues" | "soul" | "funk" | "disco" | "reggae" | "country" | "ska"
        | "house" | "techno" | "trance" | "progressive rock" | "post-rock" | "chamber pop"
        | "acoustic" | "instrumental" | "musical" => (candidate, GenreTier::Specific),
        _ => (candidate, GenreTier::Specific),
    };

    Some((canon.to_string(), tier))
}

/// Evaluates all delimited genre tokens (`;`, `/`, `|`) and returns the most specific
/// non-umbrella genre. Umbrella-only tags (e.g. `"Asian Music"`, `"OPM"`, `"Worldwide"`)
/// return `None` so callers can escalate to verified lookups instead of settling for umbrellas.
pub fn normalize_genre_tag(raw: &str) -> Option<String> {
    pick_best_genre_candidate(raw.split([';', '|'])).map(|(g, _)| g)
}

fn pick_best_genre_candidate<'a, I>(candidates: I) -> Option<(String, GenreTier)>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut best: Option<(String, GenreTier)> = None;
    for item in candidates {
        // Also inspect slash-separated pieces unless the whole phrase is a known slash genre.
        let whole_trim = item.trim();
        let pieces: Vec<&str> = if whole_trim.contains('/')
            && !whole_trim.eq_ignore_ascii_case("r&b/soul")
            && !whole_trim.eq_ignore_ascii_case("dance/electronic")
            && !whole_trim.eq_ignore_ascii_case("rap/hip hop")
        {
            whole_trim.split('/').collect()
        } else {
            vec![whole_trim]
        };
        for piece in pieces {
            if let Some((canon, tier)) = canonicalize_single_genre(piece) {
                let replace = match &best {
                    None => true,
                    Some((_, cur_tier)) => tier > *cur_tier,
                };
                if replace {
                    best = Some((canon, tier));
                    if tier == GenreTier::Specific {
                        return best;
                    }
                }
            }
        }
    }
    best
}

pub fn is_umbrella_genre_tag(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    if normalize_genre_tag(trimmed).is_some() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    is_umbrella_or_noise_token(&lower)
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
            .timeout_connect(Duration::from_secs(4))
            .timeout_read(Duration::from_secs(6))
            .user_agent("ReChord-PC/1.17 (genre-classifier)")
            .build()
    })
}

struct HostPacer {
    last_call: Instant,
    backoff_shift: u32,
}

fn pace_host(lock: &Mutex<HostPacer>, base_pacing: Duration, cancel: &AtomicBool) -> bool {
    let wait_until = {
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mult = 1u32.checked_shl(guard.backoff_shift.min(4)).unwrap_or(16);
        let spacing = base_pacing.saturating_mul(mult);
        let target = guard.last_call + spacing;
        let now = Instant::now();
        let next = if target > now { target } else { now };
        guard.last_call = next;
        next
    };
    while Instant::now() < wait_until {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let rem = wait_until.saturating_duration_since(Instant::now());
        std::thread::sleep(rem.min(Duration::from_millis(40)));
    }
    !cancel.load(Ordering::Relaxed)
}

fn record_host_outcome(lock: &Mutex<HostPacer>, rate_limited: bool) {
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    if rate_limited {
        guard.backoff_shift = (guard.backoff_shift + 1).min(5);
    } else {
        guard.backoff_shift = 0;
    }
}

fn itunes_pacer() -> &'static Mutex<HostPacer> {
    static P: OnceLock<Mutex<HostPacer>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HostPacer { last_call: Instant::now() - ITUNES_PACING, backoff_shift: 0 }))
}

fn deezer_pacer() -> &'static Mutex<HostPacer> {
    static P: OnceLock<Mutex<HostPacer>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HostPacer { last_call: Instant::now() - DEEZER_PACING, backoff_shift: 0 }))
}

fn musicbrainz_pacer() -> &'static Mutex<HostPacer> {
    static P: OnceLock<Mutex<HostPacer>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HostPacer { last_call: Instant::now() - MUSICBRAINZ_PACING, backoff_shift: 0 }))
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

fn strip_win_verbatim_prefix(p: &str) -> &str {
    p.strip_prefix("\\\\?\\")
        .or_else(|| p.strip_prefix("//?/"))
        .unwrap_or(p)
}

fn is_in_watched_folders(file_path: Option<&str>, watched_folders: &[String]) -> bool {
    if watched_folders.is_empty() {
        return true;
    }
    let Some(fp) = file_path else {
        return true;
    };
    let norm_fp = strip_win_verbatim_prefix(fp).replace('\\', "/").to_ascii_lowercase();
    watched_folders.iter().any(|dir| {
        let mut norm_dir = strip_win_verbatim_prefix(dir.trim()).replace('\\', "/").to_ascii_lowercase();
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

#[derive(Debug, Clone)]
struct LookupKey {
    artist: String,
    artist_k: String,
    album: String,
    album_k: String,
    sample_title: String,
}

/// Fast 3-stage, umbrella-verified Genre classification pipeline:
/// - Stage 1 (instant, local): normalize tags, propagate album/artist genres, and
///   re-verify umbrella/regional tags (like `"Asian Music"` or `"OPM"`) in memory.
/// - Stage 2 (parallel, deduplicated): group remaining untagged/umbrella tracks by
///   `(artist, album)` and query iTunes + Deezer across 4 workers with per-host pacing,
///   automatically escalating umbrella results to MusicBrainz weighted tags.
/// - Stage 3 (batched): flush patches to the UI/disk and optionally write tags via `ffmpeg`.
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

    // Optional folder scan only when no existing library snapshot was pre-loaded,
    // or when explicitly requested with empty existing_tracks.
    let (mut all_tracks, newly_discovered) = if !cfg.watched_folders.is_empty() && cfg.existing_tracks.is_empty() {
        on_progress("Scanning Media Library folders...".to_string(), 0, 0);
        if cancel.load(Ordering::Relaxed) {
            return empty_report(true);
        }
        MediaLibrary::scan_folders(&cfg.watched_folders, &cfg.existing_tracks)
    } else {
        (cfg.existing_tracks, 0)
    };

    // Stage 1A: Seed dictionaries from tracks that already have specific/broad genres.
    let mut album_genres: HashMap<String, (String, GenreTier)> = HashMap::new();
    let mut artist_genres: HashMap<String, (String, GenreTier)> = HashMap::new();
    let mut all_patches: Vec<(String, String)> = Vec::new();
    let mut batch_patches: Vec<(String, String)> = Vec::with_capacity(batch_size);

    for t in &mut all_tracks {
        if t.is_video() {
            continue;
        }
        let art_clean = primary_artist_name(&t.artist);
        let art_k = art_clean.to_ascii_lowercase();
        let alb_k = format!("{}|{}", t.album.trim().to_ascii_lowercase(), art_k);
        if let Some((canon, tier)) = pick_best_genre_candidate(t.genre.split([';', '|'])) {
            if !t.album.trim().is_empty() {
                let replace = album_genres.get(&alb_k).map(|(_, cur)| tier > *cur).unwrap_or(true);
                if replace {
                    album_genres.insert(alb_k, (canon.clone(), tier));
                }
            }
            if !art_k.is_empty() && art_k != "unknown artist" {
                let replace = artist_genres.get(&art_k).map(|(_, cur)| tier > *cur).unwrap_or(true);
                if replace {
                    artist_genres.insert(art_k, (canon.clone(), tier));
                }
            }
            if canon != t.genre {
                t.genre = canon.clone();
                all_patches.push((t.id.clone(), canon.clone()));
                batch_patches.push((t.id.clone(), canon));
            }
        }
    }

    // Stage 1B: Propagate local album/artist genres to missing or umbrella-tagged tracks.
    let mut pending_indices: Vec<usize> = Vec::new();
    let mut mapped_local = 0usize;
    let total_tracks = all_tracks.len();
    for (i, t) in all_tracks.iter_mut().enumerate() {
        if t.is_video() || !is_in_watched_folders(t.file_path.as_deref(), &cfg.watched_folders) {
            continue;
        }
        let cur_best = pick_best_genre_candidate(t.genre.split([';', '|']));
        let needs_upgrade = match &cur_best {
            None => true,
            Some((_, tier)) => *tier == GenreTier::Umbrella,
        };
        if !needs_upgrade {
            continue;
        }
        let art_k = primary_artist_name(&t.artist).to_ascii_lowercase();
        let alb_k = format!("{}|{}", t.album.trim().to_ascii_lowercase(), art_k);
        let propagated = album_genres
            .get(&alb_k)
            .filter(|_| !t.album.trim().is_empty())
            .or_else(|| artist_genres.get(&art_k))
            .cloned();

        if let Some((g, _)) = propagated {
            if t.genre != g {
                t.genre = g.clone();
                mapped_local += 1;
                all_patches.push((t.id.clone(), g.clone()));
                batch_patches.push((t.id.clone(), g));
                // Same 25-track checkpointing as stage 2C: flush as batches
                // grow so the UI and library.json update progressively.
                if batch_patches.len() >= batch_size {
                    on_batch(GenreBatchUpdate {
                        patches: std::mem::take(&mut batch_patches),
                        done: mapped_local,
                        total: total_tracks,
                        mapped_local,
                        mapped_net: 0,
                        files_tagged: 0,
                        files_skipped: 0,
                        current_track: String::new(),
                    });
                }
            }
        } else {
            pending_indices.push(i);
        }
    }

    if !batch_patches.is_empty() {
        on_batch(GenreBatchUpdate {
            patches: std::mem::take(&mut batch_patches),
            done: mapped_local,
            total: mapped_local + pending_indices.len(),
            mapped_local,
            mapped_net: 0,
            files_tagged: 0,
            files_skipped: 0,
            current_track: "Local & album genre propagation".into(),
        });
    }

    let total_net = pending_indices.len();
    if total_net == 0 || !cfg.allow_network_lookup || cancel.load(Ordering::Relaxed) {
        let cancelled = cancel.load(Ordering::Relaxed);
        return GenreMapReport {
            patches: all_patches,
            scanned_tracks: if newly_discovered > 0 { Some(all_tracks) } else { None },
            newly_discovered,
            mapped_local,
            mapped_net: 0,
            files_tagged: 0,
            files_skipped: 0,
            untagged_remaining: total_net,
            cancelled,
        };
    }

    // Stage 2A: Deduplicate remaining tracks by (artist, album) and consult persistent cache.
    let mut persisted = load_persistent_cache();
    let mut album_resolved: HashMap<String, Option<String>> = HashMap::new();
    let mut artist_resolved: HashMap<String, Option<String>> = HashMap::new();
    let mut keys_to_query: Vec<LookupKey> = Vec::new();
    let mut seen_query_keys: HashSet<String> = HashSet::new();

    for &idx in &pending_indices {
        let t = &all_tracks[idx];
        let raw_art = primary_artist_name(&t.artist);
        let art_is_unknown = raw_art.is_empty() || raw_art.eq_ignore_ascii_case("unknown artist");
        let art_clean = if art_is_unknown { "" } else { raw_art };
        let art_k = art_clean.to_ascii_lowercase();
        let sample_t = clean_lookup_title(&t.title);
        if art_is_unknown && sample_t.is_empty() {
            continue;
        }
        let alb_k = if art_is_unknown {
            format!("title|{}", sample_t.to_ascii_lowercase())
        } else {
            format!("{}|{}", t.album.trim().to_ascii_lowercase(), art_k)
        };
        // Ignore legacy empty "" negative cache entries so prior rate-limits or album-only misses retry cleanly!
        if let Some(cached_g) = persisted.album_genres.get(&alb_k).filter(|g| !g.trim().is_empty()) {
            album_resolved.insert(alb_k.clone(), Some(cached_g.clone()));
            continue;
        }
        if !art_is_unknown {
            if let Some(cached_g) = persisted.artist_genres.get(&art_k).filter(|g| !g.trim().is_empty()) {
                artist_resolved.insert(art_k.clone(), Some(cached_g.clone()));
                continue;
            }
        }
        let dedup_k = if art_is_unknown || !t.album.trim().is_empty() {
            alb_k.clone()
        } else {
            art_k.clone()
        };
        if seen_query_keys.insert(dedup_k) {
            keys_to_query.push(LookupKey {
                artist: art_clean.to_string(),
                artist_k: art_k,
                album: t.album.trim().to_string(),
                album_k: alb_k,
                sample_title: sample_t,
            });
        }
    }

    // Stage 2B: Parallel worker pool with per-host pacing & umbrella escalation.
    let key_count = keys_to_query.len();
    let next_idx = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let keys_arc = Arc::new(keys_to_query);
    let results_mutex = Arc::new(Mutex::new(Vec::<(LookupKey, Option<String>)>::with_capacity(key_count)));
    let completed_keys = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut last_emit = Instant::now() - PROGRESS_EMIT_INTERVAL;

    std::thread::scope(|scope| {
        let worker_n = NET_WORKERS.min(key_count.max(1));
        for _ in 0..worker_n {
            let next_idx = Arc::clone(&next_idx);
            let keys_arc = Arc::clone(&keys_arc);
            let results_mutex = Arc::clone(&results_mutex);
            let completed_keys = Arc::clone(&completed_keys);
            let cancel = Arc::clone(&cancel);
            scope.spawn(move || {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let i = next_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= keys_arc.len() {
                        break;
                    }
                    let key = &keys_arc[i];
                    let found = lookup_verified_genre(key, &cancel);
                    {
                        let mut guard = results_mutex.lock().unwrap_or_else(|e| e.into_inner());
                        guard.push((key.clone(), found));
                    }
                    completed_keys.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        while completed_keys.load(Ordering::Relaxed) < key_count {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
                let done_k = completed_keys.load(Ordering::Relaxed);
                on_progress(
                    format!("Verifying genres ({done_k}/{key_count} artists/albums)..."),
                    done_k,
                    key_count,
                );
                last_emit = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    });

    let mut cache_dirty = false;
    {
        let guard = results_mutex.lock().unwrap_or_else(|e| e.into_inner());
        for (k, found) in guard.iter() {
            if let Some(ref g) = found {
                if !k.album_k.is_empty() {
                    persisted.album_genres.insert(k.album_k.clone(), g.clone());
                    album_resolved.insert(k.album_k.clone(), Some(g.clone()));
                }
                if !k.artist_k.is_empty() {
                    persisted.artist_genres.insert(k.artist_k.clone(), g.clone());
                    artist_resolved.insert(k.artist_k.clone(), Some(g.clone()));
                }
                cache_dirty = true;
            }
        }
    }
    if cache_dirty {
        save_persistent_cache(&persisted);
    }

    // Stage 2C: Apply resolved genres to all pending tracks in batches.
    let mut mapped_net = 0usize;
    let mut untagged_remaining = 0usize;
    let mut files_to_tag: Vec<(PathBuf, String)> = Vec::new();
    let mut seen_failed_dirs: HashSet<PathBuf> = HashSet::new();
    let ffmpeg_ready = cfg.write_file_tags && is_ffmpeg_available();

    for (done_i, &idx) in pending_indices.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let raw_art = primary_artist_name(&all_tracks[idx].artist);
        let art_is_unknown = raw_art.is_empty() || raw_art.eq_ignore_ascii_case("unknown artist");
        let art_k = if art_is_unknown { String::new() } else { raw_art.to_ascii_lowercase() };
        let alb_k = if art_is_unknown {
            format!("title|{}", clean_lookup_title(&all_tracks[idx].title).to_ascii_lowercase())
        } else {
            format!("{}|{}", all_tracks[idx].album.trim().to_ascii_lowercase(), art_k)
        };
        let resolved = album_resolved
            .get(&alb_k)
            .and_then(|o| o.clone())
            .or_else(|| if art_k.is_empty() { None } else { artist_resolved.get(&art_k).and_then(|o| o.clone()) });

        if let Some(g) = resolved {
            let id = all_tracks[idx].id.clone();
            let fp = all_tracks[idx].file_path.clone();
            let title = all_tracks[idx].title.clone();
            all_tracks[idx].genre = g.clone();
            mapped_net += 1;
            all_patches.push((id.clone(), g.clone()));
            batch_patches.push((id, g.clone()));

            if ffmpeg_ready {
                if let Some(ref p_str) = fp {
                    let path = Path::new(p_str);
                    let blocked = path
                        .parent()
                        .map(|d| seen_failed_dirs.contains(d))
                        .unwrap_or(false)
                        || is_path_currently_playing(path, cfg.active_playing_path.as_deref());
                    if !blocked && path.is_file() {
                        files_to_tag.push((path.to_path_buf(), g));
                    }
                }
            }

            if batch_patches.len() >= batch_size {
                on_batch(GenreBatchUpdate {
                    patches: std::mem::take(&mut batch_patches),
                    done: done_i + 1,
                    total: total_net,
                    mapped_local,
                    mapped_net,
                    files_tagged: 0,
                    files_skipped: 0,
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
            done: total_net,
            total: total_net,
            mapped_local,
            mapped_net,
            files_tagged: 0,
            files_skipped: 0,
            current_track: String::new(),
        });
    }

    // Stage 3: Optional disk tag writing (runs after classification finishes so
    // the Genres view updates immediately).
    let (mut files_tagged, mut files_skipped) = (0usize, 0usize);
    if ffmpeg_ready && !files_to_tag.is_empty() {
        let f_total = files_to_tag.len();
        for (i, (path, genre)) in files_to_tag.into_iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if i % 16 == 0 {
                on_progress(format!("Writing file tags ({}/{f_total})...", i + 1), i, f_total);
            }
            match write_genre_tag_lossless(&path, &genre) {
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
        }
    }

    let cancelled = cancel.load(Ordering::Relaxed);
    GenreMapReport {
        patches: all_patches,
        scanned_tracks: if newly_discovered > 0 { Some(all_tracks) } else { None },
        newly_discovered,
        mapped_local,
        mapped_net,
        files_tagged,
        files_skipped,
        untagged_remaining,
        cancelled,
    }
}

fn empty_report(cancelled: bool) -> GenreMapReport {
    GenreMapReport {
        patches: Vec::new(),
        scanned_tracks: None,
        newly_discovered: 0,
        mapped_local: 0,
        mapped_net: 0,
        files_tagged: 0,
        files_skipped: 0,
        untagged_remaining: 0,
        cancelled,
    }
}

/// Fast verified lookup with automatic umbrella escalation:
/// 1. iTunes song/album search -> accept immediately if Specific (`K-Pop`, `J-Rock`, etc.).
/// 2. Deezer search + full `genres.data[]` scan -> upgrade if more specific.
/// 3. MusicBrainz weighted artist tags -> triggered ONLY when prior results are missing
///    or umbrella-only (`Asian Music`, `OPM`, `Worldwide`), filtering out regional tags.
fn lookup_verified_genre(key: &LookupKey, cancel: &AtomicBool) -> Option<String> {
    let mut best: Option<(String, GenreTier)> = None;

    if pace_host(itunes_pacer(), ITUNES_PACING, cancel) {
        if let Some(cand) = lookup_itunes_genre(&key.artist, &key.album, &key.sample_title) {
            best = Some(cand);
        }
    }

    if best.as_ref().map(|(_, t)| *t) != Some(GenreTier::Specific)
        && pace_host(deezer_pacer(), DEEZER_PACING, cancel)
    {
        if let Some(cand) = lookup_deezer_genre(&key.artist, &key.sample_title) {
            best = match best {
                None => Some(cand),
                Some(cur) => Some(if cand.1 > cur.1 { cand } else { cur }),
            };
        }
    }

    if best.as_ref().map(|(_, t)| *t) != Some(GenreTier::Specific)
        && pace_host(musicbrainz_pacer(), MUSICBRAINZ_PACING, cancel)
    {
        if let Some(cand) = lookup_musicbrainz_artist_genre(&key.artist) {
            best = match best {
                None => Some(cand),
                Some(cur) => Some(if cand.1 > cur.1 { cand } else { cur }),
            };
        }
    }

    best.map(|(g, _)| g)
}

fn query_itunes_entity(query: &str, entity: &str, artist: &str) -> Option<(String, GenreTier)> {
    let q_trim = query.trim();
    if q_trim.is_empty() {
        return None;
    }
    let term = crate::addons::url_encode_simple(q_trim);
    let url = format!("https://itunes.apple.com/search?term={term}&media=music&entity={entity}&limit=5");
    let resp = match genre_http_agent().get(&url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429 | 403, _)) => {
            record_host_outcome(itunes_pacer(), true);
            return None;
        }
        Err(_) => return None,
    };
    record_host_outcome(itunes_pacer(), false);
    let val = resp.into_json::<serde_json::Value>().ok()?;
    let results = val.get("results")?.as_array()?;
    let art_lower = artist.trim().to_ascii_lowercase();
    if !art_lower.is_empty() {
        for item in results {
            let cand_art = item
                .get("artistName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !cand_art.is_empty() && (cand_art.contains(&art_lower) || art_lower.contains(&cand_art)) {
                if let Some(raw_g) = item.get("primaryGenreName").and_then(|v| v.as_str()) {
                    if let Some(found) = canonicalize_single_genre(raw_g) {
                        return Some(found);
                    }
                }
            }
        }
    }
    results
        .first()
        .and_then(|r| r.get("primaryGenreName"))
        .and_then(|v| v.as_str())
        .and_then(canonicalize_single_genre)
}

fn lookup_itunes_genre(artist: &str, album: &str, title: &str) -> Option<(String, GenreTier)> {
    let art_ok = !artist.trim().is_empty();
    let alb_ok = !album.trim().is_empty() && !album.eq_ignore_ascii_case("local music");
    if art_ok && alb_ok {
        if let Some(hit) = query_itunes_entity(&format!("{artist} {album}"), "album", artist) {
            return Some(hit);
        }
    }
    // Fallback to song entity (handles singles, anime/tokusatsu, folder-named albums & Unknown Artist!)
    let song_q = if art_ok { format!("{artist} {title}") } else { title.to_string() };
    query_itunes_entity(&song_q, "song", artist)
}

fn lookup_deezer_genre(artist: &str, title: &str) -> Option<(String, GenreTier)> {
    let raw_q = if artist.trim().is_empty() {
        if title.trim().is_empty() { return None; }
        format!("track:\"{title}\"")
    } else {
        format!("artist:\"{artist}\" track:\"{title}\"")
    };
    let q = crate::addons::url_encode_simple(&raw_q);
    let search_url = format!("https://api.deezer.com/search/track?q={q}&limit=1");
    let resp = match genre_http_agent().get(&search_url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429, _)) => {
            record_host_outcome(deezer_pacer(), true);
            return None;
        }
        Err(_) => return None,
    };
    record_host_outcome(deezer_pacer(), false);
    let val = resp.into_json::<serde_json::Value>().ok()?;
    let album_id = val.pointer("/data/0/album/id")?.as_u64()?;
    let album_url = format!("https://api.deezer.com/album/{album_id}");
    let album_resp = match genre_http_agent().get(&album_url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(429, _)) => {
            record_host_outcome(deezer_pacer(), true);
            return None;
        }
        Err(_) => return None,
    };
    let album_val = album_resp.into_json::<serde_json::Value>().ok()?;
    let genres = album_val.pointer("/genres/data")?.as_array()?;
    let names = genres
        .iter()
        .filter_map(|g| g.get("name").and_then(|v| v.as_str()));
    pick_best_genre_candidate(names)
}

fn lookup_musicbrainz_artist_genre(artist: &str) -> Option<(String, GenreTier)> {
    if artist.trim().is_empty() || artist.eq_ignore_ascii_case("unknown artist") {
        return None;
    }
    let q = crate::addons::url_encode_simple(&format!("artist:\"{artist}\""));
    let url = format!("https://musicbrainz.org/ws/2/artist?query={q}&fmt=json&limit=1");
    let resp = match genre_http_agent().get(&url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(503 | 429, _)) => {
            record_host_outcome(musicbrainz_pacer(), true);
            return None;
        }
        Err(_) => return None,
    };
    record_host_outcome(musicbrainz_pacer(), false);
    let val = resp.into_json::<serde_json::Value>().ok()?;
    let tags = val.pointer("/artists/0/tags")?.as_array()?;
    let mut ranked: Vec<(u64, String, GenreTier)> = Vec::new();
    for tag in tags {
        let count = tag.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
        let Some(name) = tag.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some((canon, tier)) = canonicalize_single_genre(name) {
            ranked.push((count, canon, tier));
        }
    }
    ranked.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.0.cmp(&a.0)));
    ranked.into_iter().next().map(|(_, g, t)| (g, t))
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
