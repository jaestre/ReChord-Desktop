use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;
use walkdir::WalkDir;

pub mod genre_tagger;
use crate::storage::persistence::library_file_path;
use crate::video::{is_video_extension, probe_video_file};

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "wav", "mp3", "m4a", "alac", "aac", "ogg", "opus", "aiff", "aif", "dsf", "dff",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Audio,
    Video,
}

/// Badge shown for a track's origin/state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackTag {
    Stream,
    YouTube,
    Spotify,
}

/// The 5 dynamic Smart Mixes shown in the Media Library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartPlaylistKind {
    HeavyRotation,
    FavoritesFourStarPlus,
    DominantGenreMix,
    UnheardGemsForYou,
    HiResAudiophileShowcase,
}

impl SmartPlaylistKind {
    pub const ALL: [SmartPlaylistKind; 5] = [
        Self::HeavyRotation,
        Self::FavoritesFourStarPlus,
        Self::DominantGenreMix,
        Self::UnheardGemsForYou,
        Self::HiResAudiophileShowcase,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::HeavyRotation => "Heavy Rotation",
            Self::FavoritesFourStarPlus => "Favorites & 4\u{2605}+",
            Self::DominantGenreMix => "Genre Affinity Mix",
            Self::UnheardGemsForYou => "Likely Interests (New)",
            Self::HiResAudiophileShowcase => "Hi-Res Masters",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SmartPlaylist {
    pub title: String,
    pub tracks: Vec<TrackEntry>,
}

impl Default for MediaKind {
    fn default() -> Self {
        Self::Audio
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibrarySortMode {
    TitleAsc,
    TitleDesc,
    ArtistAsc,
    AlbumAsc,
    MostPlayed,
    HighestRated,
    RecentlyAdded,
    AudioQuality,
}

impl Default for LibrarySortMode {
    fn default() -> Self {
        Self::TitleAsc
    }
}

impl LibrarySortMode {
    pub const ALL: [LibrarySortMode; 8] = [
        LibrarySortMode::TitleAsc,
        LibrarySortMode::TitleDesc,
        LibrarySortMode::ArtistAsc,
        LibrarySortMode::AlbumAsc,
        LibrarySortMode::MostPlayed,
        LibrarySortMode::HighestRated,
        LibrarySortMode::RecentlyAdded,
        LibrarySortMode::AudioQuality,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TitleAsc => "Alphabetical (A → Z)",
            Self::TitleDesc => "Alphabetical (Z → A)",
            Self::ArtistAsc => "Artist (A → Z)",
            Self::AlbumAsc => "Album (A → Z)",
            Self::MostPlayed => "Most Played",
            Self::HighestRated => "Highest Rated (★)",
            Self::RecentlyAdded => "Recently Added",
            Self::AudioQuality => "Quality (Hi-Res First)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackEntry {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: Option<String>,
    pub track_number: Option<u32>,
    pub duration_secs: f64,
    pub format: String,
    pub sample_rate: u32,
    pub bit_depth: Option<u8>,
    pub bitrate_kbps: u32,
    pub channels: u8,
    #[serde(default)]
    pub media_kind: MediaKind,
    #[serde(default)]
    pub video_width: u32,
    #[serde(default)]
    pub video_height: u32,
    #[serde(default)]
    pub video_fps: f32,
    #[serde(default)]
    pub video_is_hdr: bool,
    pub file_path: Option<String>,
    pub stream_url: Option<String>,
    pub youtube_video_id: Option<String>,
    pub source_label: String,
    pub favorite: bool,
    pub star_rating: u8,
    pub play_count: u32,
    #[serde(default)]
    pub added_epoch_secs: u64,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub last_played_epoch_secs: u64,
    pub cover_url: Option<String>,
}

impl TrackEntry {
    /// Metadata-only entry for a stream that is saved to the library before
    /// it is downloaded (no local file yet).
    pub fn stream_stub(id: String, title: &str, artist: &str, album: &str, format: &str, source_label: &str) -> Self {
        Self {
            id, title: title.into(), artist: artist.into(), album: album.into(),
            genre: String::new(), year: None, track_number: None, duration_secs: 0.0,
            format: format.into(), sample_rate: 0, bit_depth: None, bitrate_kbps: 0, channels: 2,
            media_kind: MediaKind::Audio, video_width: 0, video_height: 0, video_fps: 0.0, video_is_hdr: false,
            file_path: None, stream_url: None, youtube_video_id: None, source_label: source_label.into(),
            favorite: false, star_rating: 0, play_count: 0, last_played_epoch_secs: 0,
            added_epoch_secs: 0, cover_url: None,
        }
    }

    pub fn is_video(&self) -> bool {
        self.media_kind == MediaKind::Video
    }

    /// Direct Stream Digital (DSD64–DSD1024 / .dsf / .dff) audio indicator.
    pub fn is_dsd(&self) -> bool {
        if self.is_video() {
            return false;
        }
        let f = self.format.trim().to_ascii_uppercase();
        f.starts_with("DSD")
            || matches!(f.as_str(), "DSF" | "DFF")
            || self.bit_depth == Some(1)
            || self.sample_rate >= 2_700_000
    }

    /// Official Hi-Res AUDIO criteria: DSD OR lossless format + (>= 24-bit OR > 48 kHz).
    pub fn is_hi_res_audio(&self) -> bool {
        if self.is_video() {
            return false;
        }
        if self.is_dsd() {
            return true;
        }
        let lossless = matches!(
            self.format.as_str(),
            "FLAC" | "WAV" | "ALAC" | "AIFF" | "AIF" | "DSD" | "PCM"
        );
        // 24-bit always qualifies (local file or stream); lossless above 48 kHz too.
        self.bit_depth.unwrap_or(0) >= 24 || (lossless && self.sample_rate > 48_000)
    }

    /// Official Hi-Res VIDEO criteria: >= 1080p HD/4K/8K OR HDR OR >= 59 fps.
    pub fn is_hi_res_video(&self) -> bool {
        self.is_video() && (self.video_height >= 1080 || self.video_is_hdr || self.video_fps >= 59.0)
    }

    pub fn is_hi_res(&self) -> bool {
        self.is_hi_res_audio() || self.is_hi_res_video()
    }

    pub fn quality_rank(&self) -> u64 {
        if self.is_video() {
            let hires_bonus = if self.is_hi_res_video() { 1_000_000_000 } else { 0 };
            return hires_bonus + (self.video_width as u64 * self.video_height as u64);
        }
        let lossless_bonus: u64 = if matches!(
            self.format.as_str(),
            "FLAC" | "WAV" | "ALAC" | "AIFF" | "AIF"
        ) {
            1_000_000_000
        } else {
            0
        };
        let bits = self.bit_depth.unwrap_or(16) as u64;
        lossless_bonus + (self.sample_rate as u64 * bits)
    }

    pub fn duration_mm_ss(&self) -> String {
        let total = self.duration_secs.max(0.0).round() as u64;
        format!("{}:{:02}", total / 60, total % 60)
    }

    pub fn quality_short(&self) -> String {
        if self.is_video() {
            if self.video_height > 0 {
                format!("{} {}p", self.format, self.video_height)
            } else {
                format!("VIDEO \u{00b7} {}", self.format)
            }
        } else if self.is_stream() {
            "STREAM".to_string()
        } else if self.sample_rate == 0 {
            self.format.clone()
        } else {
            match self.bit_depth {
                Some(b) => format!("{} {}/{:.1}k", self.format, b, self.sample_rate as f32 / 1000.0),
                None => format!("{} {:.1}k", self.format, self.sample_rate as f32 / 1000.0),
            }
        }
    }

    /// A song is a stream until it is *downloaded*: playback-cache files are
    /// local but temporary, so they do not count as a download.
    pub fn is_stream(&self) -> bool {
        let cached_only = self
            .file_path
            .as_deref()
            .map(|path| {
                std::path::Path::new(path)
                    .starts_with(crate::storage::persistence::data_root_dir().join("cache"))
            })
            .unwrap_or(false);
        self.file_path.is_none()
            || cached_only
            || self.stream_url.is_some()
            || self.format.eq_ignore_ascii_case("STREAM")
    }

    /// Origin/status tag shown next to the quality info.
    pub fn source_tag(&self) -> Option<TrackTag> {
        if self.is_stream() {
            return Some(TrackTag::Stream);
        }
        let src = self.source_label.to_lowercase();
        if src.contains("spotify") {
            Some(TrackTag::Spotify)
        } else if src.contains("youtube") || src.contains("ytm") {
            Some(TrackTag::YouTube)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPlaylist {
    pub name: String,
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaLibrary {
    pub watched_folders: Vec<String>,
    pub tracks: Vec<TrackEntry>,
    pub playlists: Vec<UserPlaylist>,
}

/// Upgrades a cover-art URL to the largest rendition the host serves.
pub fn upgrade_artwork_url(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() { return String::new(); }
    if u.contains("ytimg.com/") || u.contains("youtube.com/") {
        let base = u.split('?').next().unwrap_or(u);
        if let Some(pos) = base.rfind('/') {
            let (head, _) = base.split_at(pos + 1);
            return format!("{head}maxresdefault.jpg");
        }
    }
    if u.contains("googleusercontent.com") {
        if let Some(eq) = u.rfind('=') {
            let (head, tail) = u.split_at(eq + 1);
            if tail.contains('w') || tail.contains('h') || tail.starts_with('s') {
                return format!("{head}w1440-h1440-l90-rj");
            }
        }
    }
    if u.contains("resources.tidal.com/images/") {
        if let Some(pos) = u.rfind('/') {
            let (head, tail) = u.split_at(pos + 1);
            let ext = tail.rsplit('.').next().unwrap_or("jpg");
            return format!("{head}1280x1280.{ext}");
        }
    }
    u.to_string()
}

pub fn clean_tag_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('\0').trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("(null)")
        || trimmed.eq_ignore_ascii_case("null")
        || trimmed.eq_ignore_ascii_case("none")
    {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl MediaLibrary {
    pub fn load() -> Self {
        Self::load_from(&library_file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut lib: Self = serde_json::from_str(&raw).unwrap_or_default();
        for t in &mut lib.tracks {
            if clean_tag_string(&t.title).is_none() {
                t.title = t
                    .file_path
                    .as_deref()
                    .and_then(|p| Path::new(p).file_stem().and_then(|s| s.to_str()))
                    .unwrap_or("Untitled Track")
                    .to_string();
            }
            if clean_tag_string(&t.artist).is_none() {
                t.artist = "Unknown Artist".into();
            }
            if clean_tag_string(&t.album).is_none() {
                t.album = "Local Media".into();
            }
        }
        lib
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&library_file_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension(format!("tmp_{}", std::process::id()));
        let bak = path.with_extension(format!("bak_{}", std::process::id()));
        fs::write(&tmp, json).map_err(|e| e.to_string())?;
        if path.exists() {
            crate::library::genre_tagger::replace_file_safely(&tmp, path, &bak)
        } else {
            fs::rename(&tmp, path).map_err(|e| {
                let _ = fs::remove_file(&tmp);
                e.to_string()
            })
        }
    }

    pub fn add_folder_and_scan(&mut self, folder: &Path) -> usize {
        let norm = folder.to_string_lossy().to_string();
        if !self.watched_folders.iter().any(|f| f.eq_ignore_ascii_case(&norm)) {
            self.watched_folders.push(norm);
        }
        self.rescan_all_folders()
    }

    pub fn remove_folder(&mut self, folder: &str) {
        self.watched_folders
            .retain(|f| !f.eq_ignore_ascii_case(folder));
        let prefix = folder.to_ascii_lowercase();
        self.tracks.retain(|t| {
            t.file_path
                .as_ref()
                .map(|p| !p.to_ascii_lowercase().starts_with(&prefix))
                .unwrap_or(true)
        });
    }

    /// Scans both Audio (FLAC, WAV, ALAC, MP3...) AND Video (H.266, H.265, H.264, MP4, AVI, MKV, WebM...)!
    pub fn rescan_all_folders(&mut self) -> usize {
        let (tracks, added) = Self::scan_folders(&self.watched_folders, &self.tracks);
        self.tracks = tracks;
        added
    }

    /// Pure folder scan (no `&mut self`) so the UI can run it on a worker thread.
    pub fn scan_folders(
        watched_folders: &[String],
        existing_tracks: &[TrackEntry],
    ) -> (Vec<TrackEntry>, usize) {
        let existing_meta: HashMap<String, (bool, u8, u32, u64, u64, String)> = existing_tracks
            .iter()
            .map(|t| {
                (
                    t.id.clone(),
                    (
                        t.favorite,
                        t.star_rating,
                        t.play_count,
                        t.last_played_epoch_secs,
                        t.added_epoch_secs,
                        t.genre.clone(),
                    ),
                )
            })
            .collect();

        let mut new_tracks: Vec<TrackEntry> = existing_tracks
            .iter()
            .filter(|t| t.file_path.is_none())
            .cloned()
            .collect();

        let mut seen_ids: HashMap<String, bool> = new_tracks
            .iter()
            .map(|t| (t.id.clone(), true))
            .collect();

        let now = now_epoch_secs();
        let mut added = 0;

        for folder in watched_folders {
            let root = Path::new(folder);
            if !root.exists() {
                continue;
            }
            for entry in WalkDir::new(root).follow_links(true).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path();
                if path.ancestors().skip(1).any(|anc| {
                    anc.file_name()
                        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("Snippets"))
                        .unwrap_or(false)
                }) {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let is_aud = AUDIO_EXTENSIONS.contains(&ext.as_str());
                let is_vid = is_video_extension(&ext);
                if !is_aud && !is_vid {
                    continue;
                }

                let id = format!("local::{}", path.to_string_lossy());
                if seen_ids.contains_key(&id) {
                    continue;
                }
                seen_ids.insert(id.clone(), true);

                let mut track = if is_vid {
                    probe_local_video_entry(path, &id)
                } else {
                    probe_audio_file(path, &id)
                };

                if let Some((fav, stars, plays, last_played, added_ts, prev_genre)) = existing_meta.get(&id) {
                    track.favorite = *fav;
                    track.star_rating = *stars;
                    track.play_count = *plays;
                    track.last_played_epoch_secs = *last_played;
                    track.added_epoch_secs = if *added_ts > 0 { *added_ts } else { now };
                    if track.genre.trim().is_empty() && !prev_genre.trim().is_empty() {
                        track.genre = prev_genre.clone();
                    }
                } else {
                    track.added_epoch_secs = now;
                    added += 1;
                }
                new_tracks.push(track);
            }
        }

        (new_tracks, added)
        }

    pub fn contains_track(&self, track: &TrackEntry) -> bool {
        self.tracks.iter().any(|t| {
            t.id == track.id
                || (t.title.eq_ignore_ascii_case(&track.title)
                    && t.artist.eq_ignore_ascii_case(&track.artist))
        })
    }

    pub fn build_smart_playlist(&self, kind: SmartPlaylistKind) -> SmartPlaylist {
        let mut tracks = self.tracks.clone();
        let title = match kind {
            SmartPlaylistKind::HeavyRotation => {
                // Needs real usage: a song enters after repeated plays.
                tracks.retain(|t| t.play_count >= 3);
                tracks.sort_by(|a, b| b.play_count.cmp(&a.play_count).then(b.star_rating.cmp(&a.star_rating)));
                "Heavy Rotation".to_string()
            }
            SmartPlaylistKind::FavoritesFourStarPlus => {
                tracks.retain(|t| t.favorite && t.star_rating >= 4);
                tracks.sort_by(|a, b| b.play_count.cmp(&a.play_count));
                "Favorites & 4\u{2605}+".to_string()
            }
            SmartPlaylistKind::DominantGenreMix => {
                // Affinity comes from listening history, not the catalogue.
                let played: Vec<&TrackEntry> = tracks.iter().filter(|t| t.play_count > 0).collect();
                let mut counts: HashMap<String, usize> = HashMap::new();
                for t in &played {
                    let g = t.genre.trim();
                    if !g.is_empty() { *counts.entry(g.to_string()).or_insert(0) += 1; }
                }
                let dominant = counts.into_iter().max_by_key(|(_, n)| *n).map(|(g, _)| g).unwrap_or_default();
                tracks.retain(|t| t.play_count > 0 && t.genre.eq_ignore_ascii_case(&dominant));
                tracks.sort_by(|a, b| b.play_count.cmp(&a.play_count));
                if dominant.is_empty() { "Genre Affinity Mix".to_string() } else { format!("{dominant} Mix") }
            }
            SmartPlaylistKind::UnheardGemsForYou => {
                // Only after some listening exists can "new interests" be inferred.
                if self.tracks.iter().any(|t| t.play_count > 0) {
                    tracks.retain(|t| t.play_count == 0 && !t.favorite);
                    tracks.sort_by(|a, b| b.is_hi_res_audio().cmp(&a.is_hi_res_audio()));
                } else {
                    tracks.clear();
                }
                "Likely Interests (New)".to_string()
            }
            SmartPlaylistKind::HiResAudiophileShowcase => {
                tracks.retain(|t| t.is_hi_res_audio());
                tracks.sort_by(|a, b| b.bit_depth.cmp(&a.bit_depth).then(b.sample_rate.cmp(&a.sample_rate)));
                "Hi-Res Masters".to_string()
            }
        };
        tracks.truncate(100);
        SmartPlaylist { title, tracks }
    }

    pub fn toggle_favorite(&mut self, track_id: &str) -> bool {
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == track_id) {
            t.favorite = !t.favorite;
            return t.favorite;
        }
        false
    }

    pub fn set_star_rating(&mut self, track_id: &str, stars: u8) {
        let clamped = stars.min(5);
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == track_id) {
            t.star_rating = clamped;
        }
    }

    pub fn increment_play_count(&mut self, track_id: &str) {
        let now = now_epoch_secs();
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == track_id) {
            t.play_count = t.play_count.saturating_add(1);
            t.last_played_epoch_secs = now;
            return;
        }
        // Fallback: match by normalized local file path when played via drop:: or alternate path casing
        let raw_path = track_id
            .strip_prefix("local::")
            .or_else(|| track_id.strip_prefix("drop::"))
            .unwrap_or(track_id)
            .replace('\\', "/")
            .to_ascii_lowercase();
        if !raw_path.is_empty() {
            if let Some(t) = self.tracks.iter_mut().find(|t| {
                t.file_path
                    .as_deref()
                    .map(|p| p.replace('\\', "/").eq_ignore_ascii_case(&raw_path))
                    .unwrap_or(false)
            }) {
                t.play_count = t.play_count.saturating_add(1);
                t.last_played_epoch_secs = now;
            }
        }
    }

    pub fn upsert_track(&mut self, mut track: TrackEntry) {
        if track.added_epoch_secs == 0 {
            track.added_epoch_secs = now_epoch_secs();
        }
        if let Some(existing) = self.tracks.iter_mut().find(|t| t.id == track.id) {
            existing.title = track.title; existing.artist = track.artist; existing.album = track.album;
            if !track.format.is_empty() { existing.format = track.format; }
            if track.sample_rate > 0 { existing.sample_rate = track.sample_rate; }
            if track.bit_depth.is_some() { existing.bit_depth = track.bit_depth; }
            if track.bitrate_kbps > 0 { existing.bitrate_kbps = track.bitrate_kbps; }
            if track.duration_secs > 0.0 { existing.duration_secs = track.duration_secs; }
            if track.channels > 0 { existing.channels = track.channels; }
            if track.cover_url.is_some() { existing.cover_url = track.cover_url; }
            if track.file_path.is_some() { existing.file_path = track.file_path; }
            if track.stream_url.is_some() { existing.stream_url = track.stream_url; }
        } else {
            self.tracks.push(track);
        }
    }

    pub fn create_playlist(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self.playlists.iter().any(|p| p.name.eq_ignore_ascii_case(trimmed)) {
            self.playlists.push(UserPlaylist {
                name: trimmed.to_string(),
                track_ids: Vec::new(),
            });
        }
    }

    pub fn add_to_playlist(&mut self, playlist_name: &str, track_id: &str) {
        if let Some(pl) = self
            .playlists
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(playlist_name))
        {
            if !pl.track_ids.iter().any(|id| id == track_id) {
                pl.track_ids.push(track_id.to_string());
            }
        }
    }

    pub fn remove_from_playlist(&mut self, playlist_name: &str, track_id: &str) {
        if let Some(pl) = self.playlists.iter_mut().find(|p| p.name.eq_ignore_ascii_case(playlist_name)) { pl.track_ids.retain(|id| id != track_id); }
    }
    pub fn rename_playlist(&mut self, old_name: &str, new_name: &str) -> bool {
        let trimmed = new_name.trim(); if trimmed.is_empty() { return false; }
        let idx = match self.playlists.iter().position(|p| p.name.eq_ignore_ascii_case(old_name)) { Some(i) => i, None => return false };
        if self.playlists.iter().enumerate().any(|(i, p)| i != idx && p.name.eq_ignore_ascii_case(trimmed)) { return false; }
        self.playlists[idx].name = trimmed.to_string(); true
    }
    pub fn delete_playlist(&mut self, playlist_name: &str) -> bool {
        let before = self.playlists.len(); self.playlists.retain(|p| !p.name.eq_ignore_ascii_case(playlist_name)); self.playlists.len() != before
    }
    pub fn playlist_tracks(&self, playlist_name: &str) -> Vec<TrackEntry> {
        let Some(pl) = self.playlists.iter().find(|p| p.name.eq_ignore_ascii_case(playlist_name)) else { return Vec::new(); };
        pl.track_ids.iter().filter_map(|id| self.tracks.iter().find(|t| &t.id == id)).cloned().collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn filter_and_sort_tracks(
        &self,
        query: &str,
        favorites_only: bool,
        hi_res_only: bool,
        videos_only: bool,
        min_stars: u8,
        playlist_filter: Option<&str>,
        sort_mode: LibrarySortMode,
    ) -> Vec<TrackEntry> {
        let q = query.trim().to_ascii_lowercase();
        let pl_ids: Option<&Vec<String>> = playlist_filter.and_then(|name| {
            self.playlists
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .map(|p| &p.track_ids)
        });
        // Smart Mixes are virtual playlists: filter the track list by their ids.
        let smart_ids: Option<std::collections::HashSet<String>> = if pl_ids.is_none() {
            playlist_filter.and_then(|name| {
                SmartPlaylistKind::ALL
                    .iter()
                    .copied()
                    .find(|k| {
                        let mix = self.build_smart_playlist(*k);
                        mix.title.eq_ignore_ascii_case(name)
                    })
                    .map(|k| {
                        self.build_smart_playlist(k)
                            .tracks
                            .into_iter()
                            .map(|t| t.id)
                            .collect()
                    })
            })
        } else {
            None
        };

        let mut list: Vec<TrackEntry> = self
            .tracks
            .iter()
            .filter(|t| {
                if favorites_only && !t.favorite {
                    return false;
                }
                if hi_res_only && !t.is_hi_res() {
                    return false;
                }
                if videos_only && !t.is_video() {
                    return false;
                }
                if min_stars > 0 && t.star_rating < min_stars {
                    return false;
                }
                if let Some(ids) = pl_ids {
                    if !ids.iter().any(|id| id == &t.id) {
                        return false;
                    }
                }
                if let Some(ids) = &smart_ids {
                    if !ids.contains(&t.id) {
                        return false;
                    }
                }
                if !q.is_empty() {
                    let hay = format!("{} {} {} {}", t.title, t.artist, t.album, t.format)
                        .to_ascii_lowercase();
                    if !hay.contains(&q) {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();

        match sort_mode {
            LibrarySortMode::TitleAsc => {
                list.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
            }
            LibrarySortMode::TitleDesc => {
                list.sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase()));
            }
            LibrarySortMode::ArtistAsc => {
                list.sort_by(|a, b| {
                    a.artist
                        .to_lowercase()
                        .cmp(&b.artist.to_lowercase())
                        .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                        .then_with(|| a.track_number.cmp(&b.track_number))
                        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
            }
            LibrarySortMode::AlbumAsc => {
                list.sort_by(|a, b| {
                    a.album
                        .to_lowercase()
                        .cmp(&b.album.to_lowercase())
                        .then_with(|| a.track_number.cmp(&b.track_number))
                        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
            }
            LibrarySortMode::MostPlayed => {
                list.sort_by(|a, b| {
                    b.play_count
                        .cmp(&a.play_count)
                        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
            }
            LibrarySortMode::HighestRated => {
                list.sort_by(|a, b| {
                    b.star_rating
                        .cmp(&a.star_rating)
                        .then_with(|| b.play_count.cmp(&a.play_count))
                        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
            }
            LibrarySortMode::RecentlyAdded => {
                list.sort_by(|a, b| {
                    b.added_epoch_secs
                        .cmp(&a.added_epoch_secs)
                        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
            }
            LibrarySortMode::AudioQuality => {
                list.sort_by(|a, b| {
                    b.quality_rank()
                        .cmp(&a.quality_rank())
                        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                });
            }
        }

        list
    }
}

pub fn probe_local_video_entry(path: &Path, id: &str) -> TrackEntry {
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(clean_tag_string)
        .unwrap_or_else(|| "Untitled Video".into());
    let folder = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .and_then(clean_tag_string)
        .unwrap_or_else(|| "Local Videos".into());

    let vm = probe_video_file(path);
    TrackEntry { genre: String::new(), last_played_epoch_secs: 0,
        id: id.to_string(),
        title,
        artist: folder,
        album: vm.resolution_label(),
        year: None,
        track_number: None,
        duration_secs: vm.duration_secs,
        format: vm.codec,
        sample_rate: vm.audio_sample_rate,
        bit_depth: None,
        bitrate_kbps: 0,
        channels: 2,
        media_kind: MediaKind::Video,
        video_width: vm.width,
        video_height: vm.height,
        video_fps: vm.fps,
        video_is_hdr: vm.is_hdr,
        file_path: Some(path.to_string_lossy().to_string()),
        stream_url: None,
        youtube_video_id: None,
        source_label: "Playing Local Video".into(),
        favorite: false,
        star_rating: 0,
        play_count: 0,
        added_epoch_secs: now_epoch_secs(),
        cover_url: None,
    }
}

pub fn probe_audio_file(path: &Path, id: &str) -> TrackEntry {
    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(clean_tag_string)
        .unwrap_or_else(|| "Unknown Track".into());
    let ext_upper = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("PCM")
        .to_uppercase();

    let mut entry = TrackEntry { genre: String::new(), last_played_epoch_secs: 0,
        id: id.to_string(),
        title: fallback_title,
        artist: "Unknown Artist".into(),
        album: path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .and_then(clean_tag_string)
            .unwrap_or_else(|| "Local Music".into()),
        year: None,
        track_number: None,
        duration_secs: 0.0,
        format: ext_upper,
        sample_rate: 44_100,
        bit_depth: None,
        bitrate_kbps: 0,
        channels: 2,
        media_kind: MediaKind::Audio,
        video_width: 0,
        video_height: 0,
        video_fps: 0.0,
        video_is_hdr: false,
        file_path: Some(path.to_string_lossy().to_string()),
        stream_url: None,
        youtube_video_id: None,
        source_label: "Playing from Local Music".into(),
        favorite: false,
        star_rating: 0,
        play_count: 0,
        added_epoch_secs: now_epoch_secs(),
        cover_url: None,
    };

    if crate::audio::dsd::is_dsd_path(path) {
        entry.bit_depth = Some(1);
        entry.sample_rate = 2_822_400;
        if let Ok(info) = crate::audio::dsd::probe_dsd_file(path) {
            entry.format = info.rate.label().to_string();
            entry.sample_rate = info.bit_rate_hz;
            entry.channels = info.channels as u8;
            entry.duration_secs = info.duration_secs;
            entry.bitrate_kbps = ((info.bit_rate_hz as u64 * info.channels as u64) / 1000) as u32;
            if let Some(t) = info.metadata.title.as_deref().and_then(clean_tag_string) { entry.title = t; }
            if let Some(a) = info.metadata.artist.as_deref().and_then(clean_tag_string) { entry.artist = a; }
            if let Some(al) = info.metadata.album.as_deref().and_then(clean_tag_string) { entry.album = al; }
            if let Some(y) = info.metadata.year { entry.year = Some(y); }
            if let Some(tn) = info.metadata.track_number { entry.track_number = Some(tn); }
            if let Some(g) = info.metadata.genre { entry.genre = g; }
        }
        return entry;
    }

    let Ok(file) = File::open(path) else {
        return entry;
    };
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let Ok(mut probed) = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) else {
        return entry;
    };

    if let Some(track) = probed.format.default_track() {
        let p = &track.codec_params;
        if let Some(sr) = p.sample_rate {
            entry.sample_rate = sr;
            if let Some(frames) = p.n_frames {
                entry.duration_secs = frames as f64 / sr as f64;
                if entry.duration_secs > 1.0 && file_size > 0 {
                    entry.bitrate_kbps =
                        ((file_size as f64 * 8.0) / (entry.duration_secs * 1000.0)) as u32;
                }
            }
        }
        entry.bit_depth = p.bits_per_sample.map(|b| b as u8);
        if let Some(ch) = p.channels {
            entry.channels = ch.count() as u8;
        }
    }

    let mut apply_rev = |rev: &symphonia::core::meta::MetadataRevision| {
        for tag in rev.tags() {
            let val_str = tag.value.to_string();
            let Some(cleaned) = clean_tag_string(&val_str) else {
                continue;
            };
            match tag.std_key {
                Some(StandardTagKey::TrackTitle) => entry.title = cleaned,
                Some(StandardTagKey::Artist) | Some(StandardTagKey::AlbumArtist) => {
                    if entry.artist == "Unknown Artist" || tag.std_key == Some(StandardTagKey::Artist) {
                        entry.artist = cleaned;
                    }
                }
                Some(StandardTagKey::Album) => entry.album = cleaned,
                Some(StandardTagKey::Date) => {
                    entry.year = Some(cleaned.chars().take(4).collect());
                }
                Some(StandardTagKey::TrackNumber) => { if let Some(num) = cleaned.split('/').next().and_then(|n| n.parse::<u32>().ok()) { entry.track_number = Some(num); } } Some(StandardTagKey::Genre) => { if let Some(g) = crate::library::genre_tagger::normalize_genre_tag(&cleaned) { entry.genre = g; } } _ => { let k = tag.key.to_ascii_lowercase(); if k == "genre" || k == "tcon" || k == "©gen" || k == "style" { if let Some(g) = crate::library::genre_tagger::normalize_genre_tag(&cleaned) { if entry.genre.is_empty() { entry.genre = g; } } } }
            }
        }
    };

    if let Some(rev) = probed.format.metadata().current() {
        apply_rev(rev);
    }
    if let Some(mut meta_ref) = probed.metadata.get() {
        if let Some(rev) = meta_ref.current() {
            apply_rev(rev);
        }
    }

    entry
}

/// Embedded cover art only (DSD, FLAC PICTURE/Vorbis, MP4 covr, MP3 APIC, ...).
/// Never falls back to sibling image files.
pub fn extract_embedded_cover_art_bytes(path: &Path) -> Option<Vec<u8>> {
    if crate::audio::dsd::is_dsd_path(path) {
        if let Ok(info) = crate::audio::dsd::probe_dsd_file(path) {
            if let Some(art) = info.metadata.cover_bytes {
                return Some(art);
            }
        }
    }
    if let Ok(file) = File::open(path) {
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        if let Ok(mut probed) = symphonia::default::get_probe().format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        ) {
            if let Some(rev) = probed.format.metadata().current() {
                if let Some(v) = rev.visuals().first() {
                    return Some(v.data.to_vec());
                }
            }
            if let Some(mut m) = probed.metadata.get() {
                if let Some(rev) = m.current() {
                    if let Some(v) = rev.visuals().first() {
                        return Some(v.data.to_vec());
                    }
                }
            }
        }
    }
    None
}

/// Folder-level artwork fallback (`cover.jpg`, `folder.jpg`, ...). Lowest
/// priority: a track's embedded art and its TIDAL/YouTube `cover_url` win.
pub fn extract_folder_cover_art_bytes(path: &Path) -> Option<Vec<u8>> {
    if let Some(dir) = path.parent() {
        for candidate in ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg"] {
            let p: PathBuf = dir.join(candidate);
            if p.exists() {
                if let Ok(bytes) = fs::read(p) {
                    return Some(bytes);
                }
            }
        }
    }
    None
}

pub fn extract_cover_art_bytes(path: &Path) -> Option<Vec<u8>> {
    extract_embedded_cover_art_bytes(path).or_else(|| extract_folder_cover_art_bytes(path))
}

// ===========================================================================
// v1.05 rebuild: album / artist grouping for the Media Library album grid,
// album page and "See Artist" page.
// ===========================================================================

#[derive(Debug, Clone, Default)]
pub struct AlbumGroup {
    pub name: String,
    pub artist: String,
    pub year: Option<String>,
    pub tracks: Vec<TrackEntry>,
}

impl AlbumGroup {
    /// Stable cache/display key for the album cover (name + artist + year).
    pub fn cover_key(&self) -> String {
        format!("{}|{}|{}", self.name.trim().to_lowercase(), self.artist.trim().to_lowercase(), self.year.clone().unwrap_or_default())
    }
    pub fn total_duration_secs(&self) -> f64 { self.tracks.iter().map(|t| t.duration_secs).sum() }
    pub fn cover_track(&self) -> Option<&TrackEntry> {
        self.tracks.iter().find(|t| t.cover_url.is_some() || t.file_path.is_some()).or_else(|| self.tracks.first())
    }
}

/// Primary artist of a credit string ("IVE, Seo Dong" -> "IVE").
pub fn primary_artist_name(artist: &str) -> &str {
    artist
        .split(|c| c == ',' || c == '&' || c == '/')
        .next()
        .unwrap_or(artist)
        .split(" feat")
        .next()
        .unwrap_or(artist)
        .trim()
}

/// True when `track_artist` belongs to the requested artist credit.
pub fn artist_matches(track_artist: &str, target: &str) -> bool {
    let a = primary_artist_name(track_artist).trim().to_lowercase();
    let b = primary_artist_name(target).trim().to_lowercase();
    if a.is_empty() || b.is_empty() { return false; }
    if a == b { return true; }
    let (at, bt): (std::collections::HashSet<String>, std::collections::HashSet<String>) =
        (a.split_whitespace().map(str::to_string).collect(), b.split_whitespace().map(str::to_string).collect());
    bt.is_subset(&at) || at.is_subset(&bt)
}

impl MediaLibrary {
    /// Groups tracks into albums (album name, primary artist, cover key).
    ///
    /// Tracks are bucketed by album name, then clustered by release year inside
    /// each bucket: one album release keeps all its tracks together even when
    /// every track credits a different artist (compilations, soundtracks), while
    /// same-named albums from different eras stay apart. Tracks without a year
    /// attach to the bucket's dominant year. Everything is ordered with
    /// BTreeMap and explicit tie-breaks, so group counts never flicker.
    pub fn group_albums(tracks: &[TrackEntry]) -> Vec<AlbumGroup> {
        let mut buckets: std::collections::BTreeMap<String, Vec<&TrackEntry>> = std::collections::BTreeMap::new();
        for t in tracks.iter().filter(|t| t.media_kind == MediaKind::Audio) {
            let album = t.album.trim();
            let key = if album.is_empty() { format!("single::{}", t.title.trim().to_lowercase()) } else { album.to_lowercase() };
            buckets.entry(key).or_default().push(t);
        }
        let mut map: std::collections::BTreeMap<String, AlbumGroup> = std::collections::BTreeMap::new();
        for (_, bucket) in buckets {
            let mut year_counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
            for t in &bucket {
                if let Some(y) = t.year.as_deref().map(str::trim).filter(|y| !y.is_empty()) {
                    *year_counts.entry(y.to_string()).or_insert(0) += 1;
                }
            }
            // Highest count wins; ties resolve to the lexicographically smallest year.
            let dominant_year = year_counts
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(y, _)| y.clone());
            for t in bucket {
                let year = t.year.as_deref().map(str::trim).filter(|y| !y.is_empty()).map(str::to_string)
                    .unwrap_or_else(|| dominant_year.clone().unwrap_or_default());
                let album = t.album.trim();
                let disp = if album.is_empty() { t.title.clone() } else { album.to_string() };
                let key = format!("{}|{}", disp.to_lowercase(), year);
                let g = map.entry(key).or_insert_with(|| AlbumGroup {
                    name: disp.clone(),
                    artist: primary_artist_name(&t.artist).to_string(),
                    year: if year.is_empty() { None } else { Some(year.clone()) },
                    tracks: Vec::new(),
                });
                g.tracks.push(t.clone());
            }
        }
        let mut out: Vec<AlbumGroup> = map.into_values().collect();
        for g in &mut out {
            // Dominant artist for display; deterministic tie-break by name.
            let mut counts: std::collections::BTreeMap<String, (usize, String)> = std::collections::BTreeMap::new();
            for t in &g.tracks {
                let name = primary_artist_name(&t.artist).trim();
                let e = counts.entry(name.to_lowercase()).or_insert((0, name.to_string()));
                e.0 += 1;
            }
            if let Some((_, (_, name))) = counts.iter().max_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| b.0.cmp(a.0))) {
                g.artist = name.clone();
            }
            g.tracks.sort_by(|a, b| a.track_number.cmp(&b.track_number).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.artist.to_lowercase().cmp(&b.artist.to_lowercase())).then_with(|| a.year.cmp(&b.year)));
        out
    }

    pub fn album_groups(&self) -> Vec<AlbumGroup> { Self::group_albums(&self.tracks) }

    /// v1.08b: the last folder(s) added to the library. When several folders
    /// were added, every one of them must fall inside the same 24-hour span.
    pub fn recently_added_tracks(&self) -> Vec<TrackEntry> {
        let folder_of = |t: &TrackEntry| {
            t.file_path.as_deref()
                .and_then(|p| Path::new(p).parent())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| t.album.clone())
        };
        let mut per_folder: HashMap<String, u64> = HashMap::new();
        for t in &self.tracks {
            let folder = folder_of(t);
            let e = per_folder.entry(folder).or_insert(0);
            if t.added_epoch_secs > *e { *e = t.added_epoch_secs; }
        }
        let newest = per_folder.values().copied().max().unwrap_or(0);
        if newest == 0 { return Vec::new(); }
        let folders: std::collections::HashSet<String> = per_folder
            .into_iter()
            .filter(|(_, ts)| *ts > 0 && newest.saturating_sub(*ts) <= 86_400)
            .map(|(f, _)| f)
            .collect();
        self.tracks.iter().filter(|t| folders.contains(&folder_of(t))).cloned().collect()
    }

    /// v1.08b: the last 10 songs that were played.
    pub fn recently_played_tracks(&self) -> Vec<TrackEntry> {
        let mut v: Vec<TrackEntry> = self.tracks.iter().filter(|t| t.last_played_epoch_secs > 0).cloned().collect();
        v.sort_by(|a, b| b.last_played_epoch_secs.cmp(&a.last_played_epoch_secs));
        v.truncate(10);
        v
    }

    /// v1.08b: top 10% by play count; ties go to the more recently played song.
    pub fn most_played_tracks(&self) -> Vec<TrackEntry> {
        let mut v: Vec<TrackEntry> = self.tracks.clone();
        v.sort_by(|a, b| b.play_count.cmp(&a.play_count)
            .then_with(|| b.last_played_epoch_secs.cmp(&a.last_played_epoch_secs))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
        let n = (self.tracks.len() + 9) / 10;
        v.truncate(n);
        v
    }

    /// All albums (with their songs) that belong to `artist` in this library.
    pub fn artist_album_groups(&self, artist: &str) -> Vec<AlbumGroup> {
        let matching: Vec<TrackEntry> = self.tracks.iter().filter(|t| artist_page_matches(&t.artist, artist)).cloned().collect();
        Self::group_albums(&matching)
    }
}

impl MediaLibrary {
    /// v1.06.02: drops tracks whose file no longer exists (and their playlist
    /// entries) so a permanently deleted file never shows up in any category.
    /// A track whose parent folder is gone too is kept - that is an unmounted
    /// drive or a temporarily moved library, not a deletion.
    pub fn prune_missing_files(&mut self) -> usize {
        let before = self.tracks.len();
        let keep: Vec<bool> = self.tracks.iter().map(|t| match &t.file_path {
            Some(p) => {
                let path = std::path::Path::new(p);
                match path.parent() {
                    Some(dir) => !dir.exists() || path.exists(),
                    None => true,
                }
            }
            None => true,
        }).collect();
        if keep.iter().all(|k| *k) { return 0; }
        let removed: std::collections::HashSet<String> = self.tracks.iter().zip(keep.iter()).filter(|(_, k)| !**k).map(|(t, _)| t.id.clone()).collect();
        self.tracks = self.tracks.drain(..).zip(keep).filter(|(_, k)| *k).map(|(t, _)| t).collect();
        for pl in &mut self.playlists { pl.track_ids.retain(|id| !removed.contains(id)); }
        let _ = self.save();
        before - self.tracks.len()
    }
}

/// Case/punctuation/order-insensitive identity for a full artist credit, so
/// "CHEMISTRY" and "Chemistry" (or "Chemistry, Crystal Kay" and "Crystal Kay,
/// Chemistry") resolve to one artist page - while a genuinely different artist
/// such as "Lisa & Ace" does not collapse into "LiSA".
pub fn artist_key(name: &str) -> String {
    let mut toks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            cur.push(ch);
        } else if !cur.is_empty() {
            toks.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() { toks.push(cur); }
    toks.sort();
    toks.dedup();
    toks.join(" ")
}

/// True when a track credit belongs on the page of `target`: the whole credit
/// matches, or one comma-separated collaborator does (so "Crystal Kay,
/// Chemistry" appears under CHEMISTRY, but "Lisa & Ace" stays out of LiSA).
pub fn artist_page_matches(track_artist: &str, target: &str) -> bool {
    let target_key = artist_key(target);
    if target_key.is_empty() { return false; }
    if artist_key(track_artist) == target_key { return true; }
    track_artist
        .split(',')
        .any(|part| !part.trim().is_empty() && artist_key(part) == target_key)
}

#[derive(Debug, Clone, Default)]
pub struct ArtistSummary {
    pub name: String,
    pub albums: usize,
    pub songs: usize,
    pub duration_secs: f64,
    pub cover_key: String,
}

impl MediaLibrary {
    /// One entry per artist identity (`artist_key`), with the most common
    /// spelling as the display name. Albums stay separate inside the page.
    pub fn artist_summaries(&self) -> Vec<ArtistSummary> {
        let groups = self.album_groups();
        let mut map: std::collections::BTreeMap<String, (std::collections::BTreeMap<String, usize>, usize, usize, f64, String)> =
            std::collections::BTreeMap::new();
        for g in &groups {
            let key = artist_key(&g.artist);
            let e = map.entry(key).or_insert_with(|| (std::collections::BTreeMap::new(), 0, 0, 0.0, g.cover_key()));
            *e.0.entry(g.artist.clone()).or_insert(0) += g.tracks.len();
            e.1 += 1;
            e.2 += g.tracks.len();
            e.3 += g.total_duration_secs();
        }
        let mut out: Vec<ArtistSummary> = map
            .into_values()
            .map(|(names, albums, songs, secs, cover)| {
                // Most common spelling wins; ties resolve to the smallest name.
                let name = names
                    .iter()
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                    .map(|(n, _)| n.clone())
                    .unwrap_or_default();
                ArtistSummary { name, albums, songs, duration_secs: secs, cover_key: cover }
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }
}
