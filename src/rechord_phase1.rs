//! ReChord-on-BitChord 4.0.0 Phase 1 Foundation Module.
//!
//! Provides the core types and pure helpers for merging ReChord's audiophile
//! features into BitChord 4.0.0's Liquid Glass UI (`egui 0.37` / `egui-prismglass 0.5.0`):
//! - 4-layout Now Playing faces (`Poster`, `Vinyl`, `TapeReel`, `Speaker`) + quick cycler
//! - Photorealistic playback flags for Vinyl, Tape Reel, and Speaker (Poster stays native)
//! - 11-category Local Music Library model + DSD / Hi-Res / Lossless / Lossy format stickers
//! - Unfolding vinyl album sleeve geometry
//! - UAC-free bundled tool discovery (`data/bin` -> `exe_dir/bin` -> `C:\ffmpeg` -> `PATH`)

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackFace {
    #[default]
    Poster,
    Vinyl,
    TapeReel,
    Speaker,
}

impl PlaybackFace {
    pub const ALL: [Self; 4] = [Self::Poster, Self::Vinyl, Self::TapeReel, Self::Speaker];

    pub fn label(self) -> &'static str {
        match self {
            Self::Poster => "Poster",
            Self::Vinyl => "Vinyl",
            Self::TapeReel => "Tape Deck",
            Self::Speaker => "Speaker",
        }
    }

    pub fn cycle_next(self) -> Self {
        match self {
            Self::Poster => Self::Vinyl,
            Self::Vinyl => Self::TapeReel,
            Self::TapeReel => Self::Speaker,
            Self::Speaker => Self::Poster,
        }
    }

    pub fn supports_photorealistic(self) -> bool {
        matches!(self, Self::Vinyl | Self::TapeReel | Self::Speaker)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalLibrarySection {
    Songs,
    HiRes,
    Artists,
    Albums,
    AlbumArtists,
    Genres,
    Years,
    Folders,
    Playlists,
    RecentlyAdded,
    RecentlyPlayed,
    MostPlayed,
}

impl LocalLibrarySection {
    pub const ALL: [Self; 12] = [
        Self::Songs,
        Self::HiRes,
        Self::Artists,
        Self::Albums,
        Self::AlbumArtists,
        Self::Genres,
        Self::Years,
        Self::Folders,
        Self::Playlists,
        Self::RecentlyAdded,
        Self::RecentlyPlayed,
        Self::MostPlayed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Songs => "Songs",
            Self::HiRes => "Hi-Res",
            Self::Artists => "Artists",
            Self::Albums => "Albums",
            Self::AlbumArtists => "Album Artists",
            Self::Genres => "Genres",
            Self::Years => "Years",
            Self::Folders => "Folders",
            Self::Playlists => "Playlists",
            Self::RecentlyAdded => "Recently Added",
            Self::RecentlyPlayed => "Recently Played",
            Self::MostPlayed => "Most Played",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormatSticker {
    Dsd,
    HiRes,
    Lossless,
    Lossy,
}

impl AudioFormatSticker {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dsd => "DSD",
            Self::HiRes => "Hi-Res",
            Self::Lossless => "Lossless",
            Self::Lossy => "Lossy",
        }
    }
}

/// Classifies a track into a DSD / Hi-Res / Lossless / Lossy format sticker.
pub fn classify_format_sticker(
    ext_or_format: &str,
    sample_rate_hz: u32,
    bit_depth: Option<u8>,
) -> AudioFormatSticker {
    let lower = ext_or_format.trim().to_ascii_lowercase();
    if lower.starts_with("dsd") || matches!(lower.as_str(), "dsf" | "dff" | "dsdiff") {
        return AudioFormatSticker::Dsd;
    }
    let is_lossless = matches!(
        lower.as_str(),
        "flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv"
    ) || lower.contains("flac")
        || lower.contains("lossless");
    if is_lossless {
        return if bit_depth.unwrap_or(16) >= 24 || sample_rate_hz > 48_000 {
            AudioFormatSticker::HiRes
        } else {
            AudioFormatSticker::Lossless
        };
    }
    AudioFormatSticker::Lossy
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhotorealisticFaceConfig {
    pub enabled: bool,
    pub unfolding_vinyl_sleeves: bool,
    pub vinyl_finish_index: usize,
    pub speaker_cone_finish_index: usize,
}

impl Default for PhotorealisticFaceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            unfolding_vinyl_sleeves: true,
            vinyl_finish_index: 0,
            speaker_cone_finish_index: 0,
        }
    }
}

/// Computes how far a vinyl disc slides out of its album sleeve (`0.0` = tucked, `1.0/3.0` = unfolded).
pub fn sleeve_slide_fraction(unfolding_enabled: bool, active_or_hovered: bool) -> f32 {
    if unfolding_enabled && active_or_hovered {
        1.0 / 3.0
    } else {
        0.0
    }
}

/// Resolves a bundled binary (`ffmpeg`, `ffprobe`, `yt-dlp`, `deno`) with UAC-free precedence:
/// 1. `<data_root>/bin/<tool>`
/// 2. `<exe_dir>/bin/<tool>` or `Contents/Resources/bin/<tool>`
/// 3. `C:\ffmpeg\<tool>` (Windows)
/// 4. System `PATH`
pub fn resolve_bundled_tool(program: &str, data_root: &Path) -> Option<PathBuf> {
    let fname = if cfg!(windows) && !program.to_ascii_lowercase().ends_with(".exe") {
        format!("{program}.exe")
    } else {
        program.to_string()
    };

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        if let Some(contents) = dir.parent() {
            if let Some(bundle) = contents.parent()
                && bundle.extension().is_some_and(|x| x == "app")
                && let Some(portable_root) = bundle.parent()
            {
                let beside_direct = portable_root.join(&fname);
                if beside_direct.is_file() {
                    return Some(beside_direct);
                }
                let beside_bin = portable_root.join("bin").join(&fname);
                if beside_bin.is_file() {
                    return Some(beside_bin);
                }
            }
            let res_bin = contents.join("Resources").join("bin").join(&fname);
            if res_bin.is_file() {
                return Some(res_bin);
            }
        }

        let sibling = dir.join(&fname);
        if sibling.is_file() {
            return Some(sibling);
        }
        let sub_bin = dir.join("bin").join(&fname);
        if sub_bin.is_file() {
            return Some(sub_bin);
        }
    }

    let data_bin = data_root.join("bin").join(&fname);
    if data_bin.is_file() {
        return Some(data_bin);
    }

    #[cfg(target_os = "macos")]
    {
        for brew_dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let cand = Path::new(brew_dir).join(&fname);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    #[cfg(windows)]
    {
        let lower = program.to_ascii_lowercase();
        if lower == "ffmpeg" || lower == "ffprobe" {
            let c_path = Path::new(r"C:\ffmpeg").join(&fname);
            if c_path.is_file() {
                return Some(c_path);
            }
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(&fname);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Required Phase 1 Settings section titles for `palette.rs` discovery parity.
pub const PHASE1_SETTINGS_SECTIONS: [&str; 4] = [
    "Player Faces",
    "Local Music Library",
    "DSD Playback",
    "Bundled Tools",
];
