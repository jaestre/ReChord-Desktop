//! Local music: songs from this computer, played straight from their files — nothing
//! is uploaded, and a FLAC plays as the FLAC it is (Library › Uploads › Local music).
//!
//! `local.json` in the data dir lists them in the order they were added. A file that
//! was moved or deleted keeps its place: like a download on a drive that's away, it
//! comes back when the file does, and until then playing it just fails.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha1::Digest;

use crate::model::Thumb;
use crate::model::Track;
use crate::stream::{Format, Shared};

/// The id every local song plays under, with the file's digest after it.
pub const PREFIX: &str = "local:";

/// The URI scheme a local song's cover loads by (the image loaders in `images.rs` read
/// it): the rest is a file name in the data dir's `local-covers`, written when the
/// cover was found.
pub const COVER: &str = "local-cover:";

/// What rodio opens with a hint (see `Format::File`): the extensions local music takes.
/// WMA is missing on purpose — YouTube Music takes it for upload, nothing here decodes it.
const EXTS: &[&str] = &[
    "mp3", "m4a", "mp4", "m4b", "aac", "flac", "ogg", "oga", "wav", "webm", "mka", "mkv",
    "dsf", "dff", "aiff", "aif", "alac", "wv", "ape",
];

#[derive(Clone, Serialize, Deserialize)]
pub struct LocalMeta {
    pub path: PathBuf,
    pub track: Track,
    pub album_artist: String,
    pub genre: String,
    pub year: String,
    pub format_ext: String,
    pub sample_rate: u32,
    pub bit_depth: Option<u8>,
    pub added_epoch: u64,
    pub play_count: u64,
    pub last_played_epoch: u64,
    #[serde(default)]
    pub disc_nr: Option<u16>,
    #[serde(default)]
    pub liked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalPlaylist {
    pub name: String,
    pub track_ids: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    /// The song as its tags told it, for lists and the player.
    track: Track,
    /// A look for a cover found none, so later launches don't look again. Removing the
    /// song and adding it back is the way to look once more.
    #[serde(default)]
    no_cover: bool,
    #[serde(default)]
    album_artist: String,
    #[serde(default)]
    genre: String,
    #[serde(default)]
    year: String,
    #[serde(default)]
    format_ext: String,
    #[serde(default)]
    sample_rate: u32,
    #[serde(default)]
    bit_depth: Option<u8>,
    #[serde(default)]
    added_epoch: u64,
    #[serde(default)]
    play_count: u64,
    #[serde(default)]
    last_played_epoch: u64,
    #[serde(default)]
    disc_nr: Option<u16>,
    #[serde(default)]
    liked: bool,
}

struct State {
    /// The songs in the order they were added, the way the page lists them.
    index: Vec<Entry>,
    /// Watched folders remembered for one-click recursive rescanning.
    folders: Vec<PathBuf>,
    /// Where the index is saved (the data dir's local.json).
    file: PathBuf,
    /// User-created local playlists saved in local-playlists.json.
    playlists: Vec<LocalPlaylist>,
    /// Where watched folders are saved (local-folders.json).
    folders_file: PathBuf,
    /// Where local playlists are saved (local-playlists.json).
    playlists_file: PathBuf,
    /// Where the covers found are kept (the data dir's local-covers).
    covers: PathBuf,
    /// O(1) track-ID -> format sticker index so row rendering never scans `index`.
    stickers: HashMap<String, crate::rechord_phase1::AudioFormatSticker>,
    dsd_mode: crate::rechord_phase3::DsdPlaybackMode,
    dsd_cutoff: crate::audio::dsd::DsdLowPassCutoff,
    dsd_gain: crate::audio::dsd::DsdGainDb,
    preferred_pcm_hz: u32,
    active_dac_key: String,
    dsd_declined_by_dac: HashMap<String, HashSet<String>>,
    dsd_pcm_approved_by_dac: HashMap<String, HashSet<String>>,
}

#[derive(Debug, Clone, Default)]
pub struct LocalScanSnapshot {
    pub active: bool,
    pub label: String,
    pub done: usize,
    pub total: usize,
    pub cancelled: bool,
}

static SCAN_STATE: LazyLock<Mutex<LocalScanSnapshot>> = LazyLock::new(|| Mutex::new(LocalScanSnapshot::default()));
static SCAN_CANCEL: AtomicBool = AtomicBool::new(false);

pub fn scan_snapshot() -> LocalScanSnapshot {
    SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn begin_scan_notice(label: &str) {
    SCAN_CANCEL.store(false, Ordering::Relaxed);
    let mut s = SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.active = true;
    s.label = label.to_owned();
    s.done = 0;
    s.total = 0;
    s.cancelled = false;
}

pub fn end_scan_notice() {
    let mut s = SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.active = false;
}

pub fn cancel_scan() {
    SCAN_CANCEL.store(true, Ordering::Relaxed);
    let mut s = SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.cancelled = true;
}

fn entry_sticker(e: &Entry) -> crate::rechord_phase1::AudioFormatSticker {
    let ext = if !e.format_ext.is_empty() {
        e.format_ext.as_str()
    } else {
        e.path.extension().and_then(|s| s.to_str()).unwrap_or("")
    };
    crate::rechord_phase1::classify_format_sticker(ext, e.sample_rate, e.bit_depth)
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    RwLock::new(State {
        index: Vec::new(),
        folders: Vec::new(),
        playlists: Vec::new(),
        file: PathBuf::new(),
        folders_file: PathBuf::new(),
        playlists_file: PathBuf::new(),
        covers: PathBuf::new(),
        stickers: HashMap::new(),
        dsd_mode: crate::rechord_phase3::DsdPlaybackMode::NativeDoP,
        dsd_cutoff: crate::audio::dsd::DsdLowPassCutoff::Hz30k,
        dsd_gain: crate::audio::dsd::DsdGainDb::Db6,
        preferred_pcm_hz: 0,
        active_dac_key: "default".to_owned(),
        dsd_declined_by_dac: HashMap::new(),
        dsd_pcm_approved_by_dac: HashMap::new(),
    })
});

pub fn set_dsd_prefs(cutoff: crate::audio::dsd::DsdLowPassCutoff, gain: crate::audio::dsd::DsdGainDb) {
    let mut st = STATE.write().unwrap();
    st.dsd_cutoff = cutoff;
    st.dsd_gain = gain;
}

pub fn set_dsd_mode_pref(mode: crate::rechord_phase3::DsdPlaybackMode, preferred_pcm_hz: u32) {
    let mut st = STATE.write().unwrap();
    st.dsd_mode = mode;
    st.preferred_pcm_hz = preferred_pcm_hz;
}

pub fn set_active_dac_key(dac_key: &str) {
    let fast_same = STATE.read().unwrap().active_dac_key == dac_key;
    if fast_same {
        return;
    }
    let mut st = STATE.write().unwrap();
    if st.active_dac_key != dac_key {
        st.active_dac_key = dac_key.to_owned();
        REVISED.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn decline_dsd_for_dac(dac_key: &str, track_id: &str) {
    let mut st = STATE.write().unwrap();
    if let Some(approved) = st.dsd_pcm_approved_by_dac.get_mut(dac_key) {
        approved.remove(track_id);
    }
    st.dsd_declined_by_dac
        .entry(dac_key.to_owned())
        .or_default()
        .insert(track_id.to_owned());
    REVISED.fetch_add(1, Ordering::Relaxed);
}

pub fn decline_dsd_for_active_device(track_id: &str) {
    let key = STATE.read().unwrap().active_dac_key.clone();
    decline_dsd_for_dac(&key, track_id);
}

pub fn approve_dsd_pcm_for_dac(dac_key: &str, track_id: &str) {
    let mut st = STATE.write().unwrap();
    if let Some(declined) = st.dsd_declined_by_dac.get_mut(dac_key) {
        declined.remove(track_id);
    }
    st.dsd_pcm_approved_by_dac
        .entry(dac_key.to_owned())
        .or_default()
        .insert(track_id.to_owned());
    REVISED.fetch_add(1, Ordering::Relaxed);
}

pub fn approve_dsd_pcm_for_active_device(track_id: &str) {
    let key = STATE.read().unwrap().active_dac_key.clone();
    approve_dsd_pcm_for_dac(&key, track_id);
}

pub fn is_dsd_declined_for_dac(dac_key: &str, track_id: &str) -> bool {
    if !is_local(track_id) {
        return false;
    }
    let st = STATE.read().unwrap();
    st.dsd_declined_by_dac.get(dac_key).is_some_and(|s| s.contains(track_id))
}

pub fn is_dsd_declined(track_id: &str) -> bool {
    if !is_local(track_id) {
        return false;
    }
    let st = STATE.read().unwrap();
    st.dsd_declined_by_dac
        .get(&st.active_dac_key)
        .is_some_and(|s| s.contains(track_id))
}

pub fn is_dsd_pcm_approved(track_id: &str) -> bool {
    if !is_local(track_id) {
        return false;
    }
    let st = STATE.read().unwrap();
    st.dsd_pcm_approved_by_dac
        .get(&st.active_dac_key)
        .is_some_and(|s| s.contains(track_id))
}

/// Recursively collects every supported audio file (including `.dsf`/`.dff` DSD files)
/// inside `root` and all nested subdirectories without following symlink cycles.
pub fn collect_audio_files_recursive(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        let mut files = Vec::new();
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                subdirs.push(p);
            } else if ft.is_file() {
                let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
                if EXTS.contains(&ext.as_str()) {
                    files.push(p);
                }
            }
        }
        files.sort();
        subdirs.sort();
        out.extend(files);
        for s in subdirs.into_iter().rev() {
            stack.push(s);
        }
    }
    out
}

pub fn remember_watched_folder(dir: &Path) {
    let changed = {
        let mut st = STATE.write().unwrap();
        if st.folders.iter().any(|f| f == dir) {
            false
        } else {
            st.folders.push(dir.to_path_buf());
            true
        }
    };
    if changed {
        let (json, file) = {
            let st = STATE.read().unwrap();
            (serde_json::to_vec(&st.folders), st.folders_file.clone())
        };
        if let Ok(bytes) = json
            && !file.as_os_str().is_empty()
        {
            let _ = std::fs::write(file, bytes);
        }
    }
}

pub fn watched_folders() -> Vec<PathBuf> {
    STATE.read().unwrap().folders.clone()
}

pub fn rescan_watched_folders() -> usize {
    rescan_watched_folders_with_progress(None)
}

pub fn rescan_watched_folders_with_progress(ctx: Option<egui::Context>) -> usize {
    begin_scan_notice("Scanning watched music folders…");
    if let Some(c) = &ctx {
        c.request_repaint();
    }
    let folders = watched_folders();
    let mut all = Vec::new();
    for f in folders {
        if SCAN_CANCEL.load(Ordering::Relaxed) {
            end_scan_notice();
            return 0;
        }
        if f.is_dir() {
            all.extend(collect_audio_files_recursive(&f));
        }
    }
    add_with_progress("Rescanning Local Music Library…", all, ctx)
}

pub fn entries_meta() -> Vec<LocalMeta> {
    STATE
        .read()
        .unwrap()
        .index
        .iter()
        .map(|e| LocalMeta {
            path: e.path.clone(),
            track: e.track.clone(),
            album_artist: if e.album_artist.is_empty() {
                e.track.artist_line()
            } else {
                e.album_artist.clone()
            },
            genre: if e.genre.is_empty() { "Unknown Genre".into() } else { e.genre.clone() },
            year: e.year.clone(),
            format_ext: if e.format_ext.is_empty() {
                e.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_uppercase()
            } else {
                e.format_ext.clone()
            },
            sample_rate: e.sample_rate,
            bit_depth: e.bit_depth,
            added_epoch: e.added_epoch,
            play_count: e.play_count,
            last_played_epoch: e.last_played_epoch,
            disc_nr: e.disc_nr,
            liked: e.liked,
        })
        .collect()
}

/// Returns the DSD / Hi-Res / Lossless / Lossy format sticker for a local track ID in O(1).
pub fn format_sticker(id: &str) -> Option<crate::rechord_phase1::AudioFormatSticker> {
    if !is_local(id) {
        return None;
    }
    let st = STATE.read().unwrap();
    st.stickers.get(id).copied()
}

/// Returns the cached `LocalMeta` for a single local track ID (for Now Playing specs & stickers).
/// Updates editable display metadata for a local track and persists `local.json`.
#[allow(clippy::too_many_arguments)]
pub fn update_metadata(
    id: &str,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    genre: String,
    year: String,
    track_nr: Option<u16>,
    disc_nr: Option<u16>,
) -> bool {
    let mut updated = false;
    {
        let mut st = STATE.write().unwrap();
        if let Some(e) = st.index.iter_mut().find(|e| e.track.id == id) {
            let t = title.trim();
            if !t.is_empty() {
                e.track.title = t.to_owned();
            }
            let a = artist.trim();
            e.track.artists = if a.is_empty() {
                Vec::new()
            } else {
                vec![crate::model::Link { id: None, name: a.to_owned() }]
            };
            let al = album.trim();
            e.track.album = (!al.is_empty()).then(|| crate::model::Link { id: None, name: al.to_owned() });
            e.album_artist = album_artist.trim().to_owned();
            e.genre = genre.trim().to_owned();
            e.year = year.trim().to_owned();
            e.track.track_nr = track_nr;
            e.disc_nr = disc_nr;
            updated = true;
        }
    }
    if updated {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
    updated
}

pub fn is_liked(id: &str) -> bool {
    if !is_local(id) {
        return false;
    }
    STATE.read().unwrap().index.iter().find(|e| e.track.id == id).is_some_and(|e| e.liked)
}

pub fn set_liked(id: &str, liked: bool) -> bool {
    let mut changed = false;
    {
        let mut st = STATE.write().unwrap();
        if let Some(e) = st.index.iter_mut().find(|e| e.track.id == id)
            && e.liked != liked
        {
            e.liked = liked;
            changed = true;
        }
    }
    if changed {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
    changed
}

pub fn local_playlists() -> Vec<LocalPlaylist> {
    STATE.read().unwrap().playlists.clone()
}

pub fn add_to_local_playlist(playlist_name: &str, ids: &[String]) -> usize {
    let trimmed = playlist_name.trim();
    if trimmed.is_empty() || ids.is_empty() {
        return 0;
    }
    let mut added = 0usize;
    let (bytes, file) = {
        let mut st = STATE.write().unwrap();
        let pl = if let Some(existing) = st.playlists.iter_mut().find(|p| p.name.eq_ignore_ascii_case(trimmed)) {
            existing
        } else {
            st.playlists.push(LocalPlaylist { name: trimmed.to_owned(), track_ids: Vec::new() });
            st.playlists.last_mut().unwrap()
        };
        for id in ids {
            if !pl.track_ids.contains(id) {
                pl.track_ids.push(id.clone());
                added += 1;
            }
        }
        (serde_json::to_vec(&st.playlists).ok(), st.playlists_file.clone())
    };
    if let Some(b) = bytes
        && !file.as_os_str().is_empty()
    {
        let _ = std::fs::write(file, b);
    }
    if added > 0 {
        REVISED.fetch_add(1, Ordering::Relaxed);
    }
    added
}

pub fn update_group_album_tags(
    track_ids: &[String],
    album: String,
    artist: String,
    album_artist: String,
    genre: String,
    year: String,
    disc_nr: Option<u16>,
) -> usize {
    let id_set: HashSet<&str> = track_ids.iter().map(String::as_str).collect();
    let mut count = 0usize;
    {
        let mut st = STATE.write().unwrap();
        for e in &mut st.index {
            if !id_set.contains(e.track.id.as_str()) {
                continue;
            }
            let al = album.trim();
            e.track.album = (!al.is_empty()).then(|| crate::model::Link { id: None, name: al.to_owned() });
            let ar = artist.trim();
            if !ar.is_empty() {
                e.track.artists = vec![crate::model::Link { id: None, name: ar.to_owned() }];
            }
            e.album_artist = album_artist.trim().to_owned();
            e.genre = genre.trim().to_owned();
            e.year = year.trim().to_owned();
            if disc_nr.is_some() {
                e.disc_nr = disc_nr;
            }
            count += 1;
        }
    }
    if count > 0 {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
    count
}

pub fn set_artwork_for_tracks(track_ids: &[String], image_file: &Path) -> Result<Thumb, String> {
    let bytes = std::fs::read(image_file).map_err(|e| format!("Could not read image: {e}"))?;
    let pic = picture(&bytes).ok_or_else(|| "Unsupported image format (use PNG, JPG, or WebP).".to_owned())?;
    let covers = STATE.read().unwrap().covers.clone();
    let name = save_cover(&covers, &pic.bytes).ok_or_else(|| "Could not save cover art.".to_owned())?;
    let thumb = Thumb { url: format!("{COVER}{name}"), width: pic.width, height: pic.height };
    let id_set: HashSet<&str> = track_ids.iter().map(String::as_str).collect();
    let mut changed = false;
    {
        let mut st = STATE.write().unwrap();
        for e in &mut st.index {
            if id_set.contains(e.track.id.as_str()) {
                e.track.thumbs = vec![thumb.clone()];
                e.no_cover = false;
                changed = true;
            }
        }
    }
    if changed {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
    Ok(thumb)
}

pub fn delete_from_device(id: &str) -> Result<PathBuf, String> {
    let file_path = path(id).ok_or_else(|| "Track file path not found.".to_owned())?;
    if file_path.is_file() {
        std::fs::remove_file(&file_path).map_err(|e| format!("Could not delete file: {e}"))?;
    }
    remove(id);
    Ok(file_path)
}

pub fn meta_for(id: &str) -> Option<LocalMeta> {
    if !is_local(id) {
        return None;
    }
    let st = STATE.read().unwrap();
    let e = st.index.iter().find(|e| e.track.id == id)?;
    Some(LocalMeta {
        path: e.path.clone(),
        track: e.track.clone(),
        album_artist: if e.album_artist.is_empty() { e.track.artist_line() } else { e.album_artist.clone() },
        genre: if e.genre.is_empty() { "Unknown Genre".into() } else { e.genre.clone() },
        year: e.year.clone(),
        format_ext: if e.format_ext.is_empty() {
            e.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_uppercase()
        } else {
            e.format_ext.clone()
        },
        sample_rate: e.sample_rate,
        bit_depth: e.bit_depth,
        added_epoch: e.added_epoch,
        play_count: e.play_count,
        last_played_epoch: e.last_played_epoch,
        disc_nr: e.disc_nr,
        liked: e.liked,
    })
}

/// Records a local track play for Recently Played / Most Played / Recap stats.
pub fn record_play(id: &str) {
    if !is_local(id) {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let changed = {
        let mut st = STATE.write().unwrap();
        if let Some(e) = st.index.iter_mut().find(|e| e.track.id == id) {
            e.play_count = e.play_count.saturating_add(1);
            e.last_played_epoch = now;
            true
        } else {
            false
        }
    };
    if changed {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
}

/// Bumped whenever the index changes, so the page can pick up files added on the
/// picker's thread without reading them every frame.
static REVISED: AtomicU64 = AtomicU64::new(0);

/// How many changes the index has had: a number the page hasn't seen means new files.
pub fn revision() -> u64 {
    REVISED.load(Ordering::Relaxed)
}

/// Load the index.
pub fn init(data_dir: &Path) {
    let file = data_dir.join("local.json");
    let folders_file = data_dir.join("local-folders.json");
    let playlists_file = data_dir.join("local-playlists.json");
    let index: Vec<Entry> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let folders: Vec<PathBuf> = std::fs::read(&folders_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let playlists: Vec<LocalPlaylist> = std::fs::read(&playlists_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let stickers: HashMap<String, crate::rechord_phase1::AudioFormatSticker> =
        index.iter().map(|e| (e.track.id.clone(), entry_sticker(e))).collect();
    let mut st = STATE.write().unwrap();
    st.index = index;
    st.stickers = stickers;
    st.folders = folders;
    st.playlists = playlists;
    st.file = file;
    st.folders_file = folders_file;
    st.playlists_file = playlists_file;
    st.covers = data_dir.join("local-covers");
    // Backfill covers AND missing audio format metadata (`sample_rate`, `bit_depth`, `format_ext`)
    // for songs imported by older builds so Hi-Res / Lossless / DSD stickers appear immediately!
    if st.index.iter().any(|e| (e.track.thumbs.is_empty() && !e.no_cover) || e.sample_rate == 0 || e.format_ext.is_empty()) {
        std::thread::Builder::new().name("local-backfill".into()).spawn(backfill).ok();
    }
}

/// Backfills missing covers and audio header specs (`sample_rate`, `bit_depth`, `format_ext`,
/// and O(1) sticker map) off the UI thread without holding the write lock during disk I/O.
fn backfill() {
    let todo: Vec<(String, PathBuf, bool, bool)> = {
        let st = STATE.read().unwrap();
        st.index
            .iter()
            .filter(|e| (e.track.thumbs.is_empty() && !e.no_cover) || e.sample_rate == 0 || e.format_ext.is_empty())
            .map(|e| {
                (
                    e.track.id.clone(),
                    e.path.clone(),
                    e.track.thumbs.is_empty() && !e.no_cover,
                    e.sample_rate == 0 || e.format_ext.is_empty(),
                )
            })
            .collect()
    };
    let mut changed = false;
    let mut batch_updates = 0usize;
    for (id, path, need_cover, need_specs) in todo {
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
        let (_track, _dur, raw_cover, extra) = read_tags(&path, &ext);
        let cover_thumb = if need_cover {
            raw_cover.and_then(|p| {
                let covers = STATE.read().unwrap().covers.clone();
                save_cover(&covers, &p.bytes).map(|name| Thumb { url: format!("{COVER}{name}"), width: p.width, height: p.height })
            })
        } else {
            None
        };
        let mut st = STATE.write().unwrap();
        let mut updated_sticker = None;
        if let Some(e) = st.index.iter_mut().find(|e| e.track.id == id) {
            if need_cover && e.track.thumbs.is_empty() {
                match cover_thumb {
                    Some(thumb) => {
                        e.track.thumbs.push(thumb);
                        changed = true;
                    }
                    None => e.no_cover = true,
                }
            }
            if need_specs {
                if e.format_ext.is_empty() && !ext.is_empty() {
                    e.format_ext = ext.to_ascii_uppercase();
                    changed = true;
                }
                if e.sample_rate == 0 && extra.sample_rate > 0 {
                    e.sample_rate = extra.sample_rate;
                    changed = true;
                }
                if e.bit_depth.is_none() && extra.bit_depth.is_some() {
                    e.bit_depth = extra.bit_depth;
                    changed = true;
                }
                if e.album_artist.is_empty() && !extra.album_artist.is_empty() {
                    e.album_artist = extra.album_artist;
                }
                if e.genre.is_empty() && !extra.genre.is_empty() {
                    e.genre = extra.genre;
                }
                if e.year.is_empty() && !extra.year.is_empty() {
                    e.year = extra.year;
                }
                updated_sticker = Some(entry_sticker(e));
            }
        }
        if let Some(stkr) = updated_sticker {
            st.stickers.insert(id, stkr);
        }
        drop(st);
        batch_updates += 1;
        if changed && batch_updates.is_multiple_of(64) {
            REVISED.fetch_add(1, Ordering::Relaxed);
        }
    }
    if changed {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
}

/// Save the index whole or not at all: a crash mid-write doesn't lose it. Called after
/// a change, with `STATE` let go, so the file is written without holding anyone up.
fn write_index() {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (json, file) = {
        let st = STATE.read().unwrap();
        (serde_json::to_vec(&st.index), st.file.clone())
    };
    let Ok(json) = json else { return };
    let tmp = file.with_extension("json.tmp");
    if let Err(e) = std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &file)) {
        log::warn!("couldn't save the local music index: {e}");
    }
}

/// Whether `id` is one of this computer's songs (anything after the prefix is opaque).
pub fn is_local(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// The songs as the page lists them, in the order they were added.
pub fn tracks() -> Vec<Track> {
    STATE.read().unwrap().index.iter().map(|e| e.track.clone()).collect()
}

/// One song's file, for Show in folder.
pub fn path(id: &str) -> Option<PathBuf> {
    STATE.read().unwrap().index.iter().find(|e| e.track.id == id).map(|e| e.path.clone())
}

/// A song's audio, as a complete stream buffer for playback. Nothing is transcoded:
/// the bytes go in as they are on disk, and the decoder reads the format from them.
pub fn open(id: &str) -> Option<Arc<Shared>> {
    let (entry, dsd_mode, dsd_cutoff, dsd_gain, preferred_pcm_hz, pcm_approved) = {
        let st = STATE.read().unwrap();
        let entry = st.index.iter().find(|e| e.track.id == id).cloned()?;
        let approved = st
            .dsd_pcm_approved_by_dac
            .get(&st.active_dac_key)
            .is_some_and(|s| s.contains(id));
        (entry, st.dsd_mode, st.dsd_cutoff, st.dsd_gain, st.preferred_pcm_hz, approved)
    };
    let ext = entry.path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    log::info!("local {}: playing {}", entry.track.title, entry.path.display());
    if matches!(ext.as_str(), "dsf" | "dff") {
        let info = match crate::audio::dsd::probe_dsd_file(&entry.path) {
            Ok(i) => i,
            Err(e) => {
                log::warn!("DSD probe failed for {}: {e}", entry.path.display());
                return None;
            }
        };
        let dur_ms = (info.duration_secs * 1000.0).round().max(0.0) as u64;
        let channels = info.channels.max(1) as u16;
        let use_pcm = pcm_approved || dsd_mode == crate::rechord_phase3::DsdPlaybackMode::PcmFir;
        let fmt = if use_pcm {
            Format::DsdPcm {
                path: entry.path.clone(),
                bit_rate_hz: info.bit_rate_hz,
                preferred_pcm_hz,
                channels,
                container: info.container,
                cutoff: dsd_cutoff,
                gain: dsd_gain,
            }
        } else {
            Format::DsdDirect {
                path: entry.path.clone(),
                bit_rate_hz: info.bit_rate_hz,
                channels,
                container: info.container,
            }
        };
        return Some(Shared::from_bytes_with_format(Vec::new(), dur_ms, None, fmt, None));
    }
    let data = std::fs::read(&entry.path).ok()?;
    let duration_ms = entry.track.duration.map(|s| s as u64 * 1000).unwrap_or(0);
    Some(Shared::from_bytes_with_format(data, duration_ms, None, Format::File { hint: hint(&ext), mime: None }, None))
}

/// Take files in without holding `STATE.write()` during disk I/O (prevents UI freezes on
/// large 20,000-file folder imports).
pub fn add(paths: Vec<PathBuf>) -> usize {
    add_with_progress("Importing local music…", paths, None)
}

/// Resolves dropped files/folders into playable `Track`s: imports any new audio files AND
/// returns existing `Track`s for files already in the library so drag-and-drop ALWAYS plays!
pub fn resolve_or_add_for_play(paths: Vec<PathBuf>, ctx: Option<egui::Context>) -> Vec<Track> {
    let mut audio_files = Vec::new();
    for p in paths {
        if p.is_dir() {
            audio_files.extend(collect_audio_files_recursive(&p));
        } else if p.is_file() {
            let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            if EXTS.contains(&ext.as_str()) {
                audio_files.push(p);
            }
        }
    }
    if audio_files.is_empty() {
        return Vec::new();
    }
    let _ = add_with_progress("Loading dropped music…", audio_files.clone(), ctx);
    // Pre-index existing paths once so matching is O(N+M) instead of O(N*M) canonicalize syscalls.
    let by_path: std::collections::HashMap<PathBuf, Track> = {
        let st = STATE.read().unwrap();
        let mut map = std::collections::HashMap::with_capacity(st.index.len() * 2);
        for e in &st.index {
            map.insert(e.path.clone(), e.track.clone());
            if let Ok(c) = std::fs::canonicalize(&e.path) {
                map.entry(c).or_insert_with(|| e.track.clone());
            }
        }
        map
    };
    let mut out = Vec::with_capacity(audio_files.len());
    for p in audio_files {
        if let Some(tr) = by_path.get(&p) {
            out.push(tr.clone());
        } else if let Ok(canon) = std::fs::canonicalize(&p)
            && let Some(tr) = by_path.get(&canon)
        {
            out.push(tr.clone());
        }
    }
    out
}

pub fn add_with_progress(label: &str, paths: Vec<PathBuf>, ctx: Option<egui::Context>) -> usize {
    let (mut existing, covers) = {
        let st = STATE.read().unwrap();
        let set: HashSet<PathBuf> = st.index.iter().map(|e| e.path.clone()).collect();
        (set, st.covers.clone())
    };
    let mut todo: Vec<(PathBuf, String)> = Vec::new();
    for path in paths {
        let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
        if !EXTS.contains(&ext.as_str()) || !path.is_file() {
            continue;
        }
        if existing.insert(path.clone()) {
            todo.push((path, ext));
        }
    }
    let total = todo.len();
    let show_progress = ctx.is_some() && total > 0;
    if show_progress {
        SCAN_CANCEL.store(false, Ordering::Relaxed);
        let mut s = SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.active = true;
        s.label = label.to_owned();
        s.done = 0;
        s.total = total;
        s.cancelled = false;
        if let Some(c) = &ctx {
            c.request_repaint();
        }
    }

    let mut added = 0usize;
    let mut batch: Vec<Entry> = Vec::with_capacity(32);
    let flush_batch = |batch: &mut Vec<Entry>| -> usize {
        if batch.is_empty() {
            return 0;
        }
        let mut pushed = 0usize;
        let mut st = STATE.write().unwrap();
        for entry in batch.drain(..) {
            if st.index.iter().any(|e| e.path == entry.path) {
                continue;
            }
            let stkr = entry_sticker(&entry);
            st.stickers.insert(entry.track.id.clone(), stkr);
            st.index.push(entry);
            pushed += 1;
        }
        drop(st);
        if pushed > 0 {
            REVISED.fetch_add(1, Ordering::Relaxed);
        }
        pushed
    };

    for (idx, (path, ext)) in todo.into_iter().enumerate() {
        if SCAN_CANCEL.load(Ordering::Relaxed) {
            break;
        }
        let (mut track, duration, cover, extra) = read_tags(&path, &ext);
        track.id = format!("{PREFIX}{:x}", sha1::Sha1::digest(path.to_string_lossy().as_bytes()));
        track.duration = duration;
        let no_cover = match cover.and_then(|p| save_cover(&covers, &p.bytes).map(|name| (name, p))) {
            Some((name, p)) => {
                track.thumbs.push(Thumb { url: format!("{COVER}{name}"), width: p.width, height: p.height });
                false
            }
            None => true,
        };
        let now_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        batch.push(Entry {
            path,
            track,
            no_cover,
            album_artist: extra.album_artist,
            genre: extra.genre,
            year: extra.year,
            format_ext: ext.to_ascii_uppercase(),
            sample_rate: extra.sample_rate,
            bit_depth: extra.bit_depth,
            added_epoch: now_epoch,
            play_count: 0,
            last_played_epoch: 0,
            disc_nr: extra.disc_nr,
            liked: false,
        });
        if batch.len() >= 32 {
            added += flush_batch(&mut batch);
        }
        if show_progress && (idx.is_multiple_of(8) || idx + 1 == total) {
            {
                let mut s = SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner());
                s.done = idx + 1;
            }
            if let Some(c) = &ctx {
                c.request_repaint();
            }
        }
    }
    added += flush_batch(&mut batch);
    if show_progress || SCAN_STATE.lock().unwrap_or_else(|e| e.into_inner()).active {
        end_scan_notice();
        if let Some(c) = &ctx {
            c.request_repaint();
        }
    }
    if added > 0 {
        write_index();
    }
    added
}

/// Take a song out of the list. Its file is left alone.
pub fn remove(id: &str) {
    let changed = {
        let mut st = STATE.write().unwrap();
        let before = st.index.len();
        st.index.retain(|e| e.track.id != id);
        st.stickers.remove(id);
        before != st.index.len()
    };
    if changed {
        REVISED.fetch_add(1, Ordering::Relaxed);
        write_index();
    }
}

/// A cover picture found for a song: its bytes, and the size its header tells.
struct Picture {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

/// One file's song: its tags where they say something, the file's name where they
/// don't, its length in seconds (unknown when the header doesn't tell), and its cover
/// picture — the one in its tags, else the folder's own.
#[derive(Default)]
struct ExtraTags {
    album_artist: String,
    genre: String,
    year: String,
    disc_nr: Option<u16>,
    sample_rate: u32,
    bit_depth: Option<u8>,
}

fn read_tags(path: &Path, ext: &str) -> (Track, Option<u32>, Option<Picture>, ExtraTags) {
    let mut track = Track::default();
    let mut duration = None;
    let mut embedded = None;
    let mut extra = ExtraTags::default();

    if matches!(ext, "dsf" | "dff") {
        match crate::audio::dsd::probe_dsd_file(path) {
            Ok(info) => {
                duration = Some(info.duration_secs.round().max(0.0) as u32);
                extra.sample_rate = info.bit_rate_hz;
                extra.bit_depth = Some(1);
                if let Some(t) = info.metadata.title {
                    track.title = t;
                }
                if let Some(a) = info.metadata.artist {
                    track.artists.push(crate::model::Link { id: None, name: a });
                }
                if let Some(aa) = info.metadata.album_artist {
                    extra.album_artist = aa;
                }
                if let Some(al) = info.metadata.album {
                    track.album = Some(crate::model::Link { id: None, name: al });
                }
                if let Some(tn) = info.metadata.track_number.and_then(|n| u16::try_from(n).ok()) {
                    track.track_nr = Some(tn);
                }
                extra.disc_nr = info.metadata.disc_number;
                if let Some(g) = info.metadata.genre {
                    extra.genre = g;
                }
                if let Some(y) = info.metadata.year {
                    extra.year = y.chars().take(4).collect();
                }
                if let Some(cb) = info.metadata.cover_bytes.as_deref() {
                    embedded = picture(cb);
                }
            }
            Err(e) => log::warn!("local {}: couldn't probe DSD header: {e}", path.display()),
        }
    } else {
        match std::fs::File::open(path) {
            Ok(file) => {
                let mss = symphonia::core::io::MediaSourceStream::new(Box::new(file), Default::default());
                let mut hint = symphonia::core::probe::Hint::new();
                hint.with_extension(ext);
                match symphonia::default::get_probe().format(&hint, mss, &Default::default(), &Default::default()) {
                    Ok(mut probed) => {
                        let params = probed.format.tracks().iter().find(|t| t.codec_params.sample_rate.is_some()).map(|t| t.codec_params.clone());
                        if let Some(p) = params {
                            extra.sample_rate = p.sample_rate.unwrap_or(0);
                            extra.bit_depth = p.bits_per_sample.or(p.bits_per_coded_sample).map(|b| b as u8);
                            if let (Some(frames), Some(base)) = (p.n_frames, p.time_base) {
                                let t = base.calc_time(frames);
                                duration = Some(t.seconds.min(u32::MAX as u64) as u32);
                            }
                        }
                        let tags = probed.format.metadata().current().map(|m| m.tags().to_vec());
                        let tags = tags.or_else(|| probed.metadata.get().and_then(|m| m.current().map(|r| r.tags().to_vec())));
                        let visuals = probed.format.metadata().current().map(|m| m.visuals().to_vec());
                        let visuals = visuals.or_else(|| probed.metadata.get().and_then(|m| m.current().map(|r| r.visuals().to_vec())));
                        embedded = visuals.as_deref().and_then(|v| {
                            v.iter().find(|i| i.usage == Some(symphonia::core::meta::StandardVisualKey::FrontCover)).or_else(|| v.first()).and_then(|i| picture(&i.data))
                        });
                        if let Some(tags) = tags {
                            let tag = |key: symphonia::core::meta::StandardTagKey| {
                                tags.iter().find_map(|t| match (t.std_key == Some(key), &t.value) {
                                    (true, symphonia::core::meta::Value::String(v)) => Some(v.trim_matches(|c: char| c.is_whitespace() || c == '\0')).filter(|v| !v.is_empty()).map(str::to_owned),
                                    (true, symphonia::core::meta::Value::UnsignedInt(n)) => Some(n.to_string()),
                                    _ => None,
                                })
                            };
                            track.title = tag(symphonia::core::meta::StandardTagKey::TrackTitle).unwrap_or_default();
                            if let Some(artist) = tag(symphonia::core::meta::StandardTagKey::Artist) {
                                track.artists.push(crate::model::Link { id: None, name: artist });
                            }
                            track.album = tag(symphonia::core::meta::StandardTagKey::Album).map(|name| crate::model::Link { id: None, name });
                            extra.album_artist = tag(symphonia::core::meta::StandardTagKey::AlbumArtist).unwrap_or_default();
                            extra.genre = tag(symphonia::core::meta::StandardTagKey::Genre).unwrap_or_default();
                            extra.year = tag(symphonia::core::meta::StandardTagKey::Date)
                                .map(|d| d.chars().take(4).collect())
                                .unwrap_or_default();
                            track.track_nr = tag(symphonia::core::meta::StandardTagKey::TrackNumber)
                                .and_then(|s| s.split('/').next()?.trim().parse::<u16>().ok());
                            extra.disc_nr = tag(symphonia::core::meta::StandardTagKey::DiscNumber)
                                .and_then(|s| s.split('/').next()?.trim().parse::<u16>().ok());
                        }
                    }
                    Err(e) => log::warn!("local {}: couldn't read the header: {e}", path.display()),
                }
            }
            Err(e) => log::warn!("local {}: couldn't open: {e}", path.display()),
        }
    }
    if track.title.is_empty() {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().trim();
        match stem.split_once(" - ") {
            Some((artist, title)) if !title.trim().is_empty() => {
                track.artists.push(crate::model::Link { id: None, name: artist.trim().to_owned() });
                track.title = title.trim().to_owned();
            }
            _ => track.title = stem.to_owned(),
        }
    }
    if track.title.is_empty() {
        track.title = path.file_name().and_then(|s| s.to_str()).unwrap_or(tr!("lyrics-source-local-file")).to_owned();
    }
    if track.album.is_none()
        && let Some(folder_name) = path.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()).filter(|s| !s.trim().is_empty())
    {
        track.album = Some(crate::model::Link { id: None, name: folder_name.to_owned() });
    }
    let picture = embedded.or_else(|| sibling_picture(path));
    (track, duration, picture, extra)
}

/// The names a folder's cover goes by, best known first.
const FOLDER_COVERS: [&str; 6] = ["cover.jpg", "cover.jpeg", "cover.png", "folder.jpg", "folder.png", "front.jpg"];

fn sibling_picture(song: &Path) -> Option<Picture> {
    let dir = song.parent()?;
    FOLDER_COVERS.iter().find_map(|name| std::fs::read(dir.join(name)).ok().and_then(|b| picture(&b)))
}

/// Which of the image formats this app carries the bytes are ("jpg", "png", "webp"),
/// or `None` for anything else.
fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.len() > 12 && bytes[..4] == *b"RIFF" && bytes[8..12] == *b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// A picture this app can show, with the size its header tells. Anything the image
/// decoders don't carry isn't a cover it can use.
fn picture(bytes: &[u8]) -> Option<Picture> {
    image_kind(bytes)?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()?;
    Some(Picture { bytes: bytes.to_vec(), width, height })
}

/// Write the picture under a digest of its bytes, so one image shared by an album's
/// files is stored once. The name is what a [`COVER`] URI carries.
fn save_cover(covers: &Path, bytes: &[u8]) -> Option<String> {
    let name = format!("{:x}.{}", sha1::Sha1::digest(bytes), image_kind(bytes)?);
    let file = covers.join(&name);
    if !file.is_file() && std::fs::create_dir_all(covers).and_then(|_| std::fs::write(&file, bytes)).is_err() {
        log::warn!("couldn't save a local cover to {}", file.display());
        return None;
    }
    Some(name)
}

/// The file a cover name names, inside `covers`. Names come from [`save_cover`] (a
/// digest); one that isn't a plain file name is refused, so a hand-edited index can't
/// point anywhere outside that directory.
pub fn cover_in(covers: &Path, name: &str) -> Option<PathBuf> {
    let plain = (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    plain.then(|| covers.join(name))
}

/// A local song's cover file, for the places that read a file rather than load a
/// texture: the media controls and the OS notification.
pub fn cover_file(id: &str) -> Option<PathBuf> {
    let st = STATE.read().unwrap();
    let name = st.index.iter().find(|e| e.track.id == id)?.track.thumbs.iter().find_map(|t| t.url.strip_prefix(COVER))?;
    cover_in(&st.covers, name)
}

/// A local song's cover as bytes and the mime to serve it with, for a paired
/// phone that streams this computer's files (Mochy Link's `/art`).
pub fn cover_bytes(id: &str) -> Option<(Vec<u8>, &'static str)> {
    let path = cover_file(id)?;
    let bytes = std::fs::read(&path).ok().filter(|b| !b.is_empty())?;
    let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some((bytes, mime))
}

/// The extension as rodio's hint wants it (a file name's worth of format names).
fn hint(ext: &str) -> &'static str {
    match ext {
        "m4a" | "m4b" | "mp4" => "m4a",
        "oga" => "ogg",
        "mka" | "mkv" => "webm",
        other => EXTS.iter().find(|e| **e == other).copied().unwrap_or("mp3"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_ids_are_marked() {
        assert!(is_local("local:1234"));
        assert!(!is_local("dQw4w9WgXcQ"));
    }

    #[test]
    fn hints_match_the_extensions_taken() {
        for ext in EXTS {
            assert!(EXTS.contains(&hint(ext)), "{ext} has a hint");
        }
        assert_eq!(hint("m4b"), "m4a");
        assert_eq!(hint("oga"), "ogg");
    }

    #[test]
    fn cover_names_stay_inside_the_covers_dir() {
        let covers = Path::new("/data/local-covers");
        assert_eq!(cover_in(covers, "e5321c.jpg"), Some(covers.join("e5321c.jpg")));
        assert_eq!(cover_in(covers, ""), None);
        assert_eq!(cover_in(covers, "../local.json"), None);
        assert_eq!(cover_in(covers, "sub/dir.jpg"), None);
        assert_eq!(cover_in(covers, &"x".repeat(65)), None);
    }

    #[test]
    fn pictures_are_sniffed_and_sized_by_their_header() {
        let mut png = Vec::new();
        image::RgbImage::from_pixel(3, 2, image::Rgb([12, 34, 56])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let p = picture(&png).expect("a PNG decodes");
        assert_eq!((p.width, p.height), (3, 2));
        assert_eq!(image_kind(&png), Some("png"));
        assert!(picture(b"neither jpg nor png nor webp").is_none());
    }

    /// A tiny MP3: one MPEG-1 Layer III frame of nothing, with an ID3v2.3 tag in front
    /// carrying a front-cover picture when there is one. Enough for the header read
    /// that `add` does; nothing plays it.
    fn mp3(cover: Option<&[u8]>) -> Vec<u8> {
        let mut tag = b"ID3".to_vec();
        tag.extend_from_slice(&[3, 0, 0]);
        let mut frames = Vec::new();
        if let Some(png) = cover {
            let mut apic = vec![0x00];
            apic.extend_from_slice(b"image/png\0");
            apic.push(0x03);
            apic.push(0x00);
            apic.extend_from_slice(png);
            frames.extend_from_slice(b"APIC");
            frames.extend_from_slice(&(apic.len() as u32).to_be_bytes());
            frames.extend_from_slice(&[0, 0]);
            frames.extend_from_slice(&apic);
        }
        let len = frames.len();
        // The tag's size is syncsafe: seven bits a byte, most significant first.
        tag.extend_from_slice(&[(len >> 21) as u8 & 0x7f, (len >> 14) as u8 & 0x7f, (len >> 7) as u8 & 0x7f, len as u8 & 0x7f]);
        tag.extend_from_slice(&frames);
        // 128 kbps at 44100 Hz makes a 417-byte frame.
        tag.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        tag.extend(std::iter::repeat_n(0, 413));
        tag
    }

    #[test]
    fn an_added_song_carries_its_cover() {
        // The whole sequence runs under the tests' shared store lock: the startup
        // fixture's App::new re-inits this store, and without the lock it can land
        // In v4.0.0 tests run without testlock.rs.
        let mut png = Vec::new();
        image::RgbImage::from_pixel(5, 4, image::Rgb([200, 40, 90])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let dir = std::env::temp_dir().join("bitchord-local-covers");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.mp3"), mp3(Some(&png))).unwrap();
        // The folder's own picture, for the song whose tags carry none.
        let mut jpg = Vec::new();
        image::RgbImage::from_pixel(6, 6, image::Rgb([90, 200, 40])).write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
        std::fs::write(dir.join("cover.jpg"), &jpg).unwrap();
        std::fs::write(dir.join("plain.mp3"), mp3(None)).unwrap();
        init(&dir);
        assert_eq!(add(vec![dir.join("song.mp3"), dir.join("plain.mp3")]), 2);
        let added = tracks();
        let embedded = added.iter().find(|t| t.title == "song").expect("the titled one");
        assert_eq!(embedded.thumbs.len(), 1);
        assert_eq!((embedded.thumbs[0].width, embedded.thumbs[0].height), (5, 4));
        assert_eq!(std::fs::read(cover_file(&embedded.id).unwrap()).unwrap(), png, "the picture from the tags");
        let sibling = added.iter().find(|t| t.title == "plain").expect("the untitled one");
        assert_eq!(std::fs::read(cover_file(&sibling.id).unwrap()).unwrap(), jpg, "the folder's own picture");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recursive_folder_scan_finds_nested_subfolders_and_dsd() {
        let dir = std::env::temp_dir().join("rechord-local-recursive-test");
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("ArtistA").join("AlbumB");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("top.flac"), b"fLaC").unwrap();
        std::fs::write(sub.join("nested.mp3"), b"ID3").unwrap();
        std::fs::write(sub.join("hires.dsf"), b"DSD ").unwrap();
        std::fs::write(sub.join("readme.txt"), b"ignore").unwrap();
        let found = collect_audio_files_recursive(&dir);
        assert_eq!(found.len(), 3, "must find top-level + nested subfolder audio + dsf");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn declined_dsd_state_is_isolated_per_dac_and_ungreys_on_dac_switch() {
        let track_id = "local:dsd_test_track";
        decline_dsd_for_dac("exclusive:local:Realtek", track_id);
        assert!(is_dsd_declined_for_dac("exclusive:local:Realtek", track_id));
        assert!(!is_dsd_declined_for_dac("exclusive:local:iBasso_USB_DAC", track_id));

        approve_dsd_pcm_for_dac("exclusive:local:Realtek", track_id);
        assert!(!is_dsd_declined_for_dac("exclusive:local:Realtek", track_id));
    }
}
