use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use serde::{Deserialize, Serialize};
use crate::audio::peq::PeqConfig;
use crate::library::LibrarySortMode;
use crate::storage::secure_vault::SecureSecrets;

pub const PRODUCTION_CLEAN_BUILD: u32 = 103;

/// What auto-fills the Play Queue after a song starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum QueueAutofillSource {
    /// Only songs from the local Media Library.
    #[default]
    LocalFiles,
    /// A mix of YouTube Music and local library songs.
    Streaming,
}

impl QueueAutofillSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalFiles => "Local files",
            Self::Streaming => "Streaming",
        }
    }
}

/// Appearance theme, chosen with the Android-style segmented slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    /// ReChord's default blue palette.
    #[default]
    System,
    /// Light paper palette (white backdrop, dark cards so text stays readable).
    Light,
    /// Tidal-style matte black.
    Dark,
    /// OpenGL Liquid Glass (the live aurora backdrop and frosted surfaces).
    Glass,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 4] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark, ThemeMode::Glass];
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Glass => "Glass",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortableStorageStatus {
    /// Standard OS user profile directory (`%APPDATA%\ReChordPC` on Windows,
    /// `~/Library/Application Support/ReChordPC` on macOS, `~/.config/ReChordPC` on Linux).
    Standard(PathBuf),
    /// Active portable storage (`data/` folder beside `rechord.exe` or `ReChord.app`).
    PortableActive(PathBuf),
    /// `portable.txt` was detected, but macOS Gatekeeper App Translocation launched
    /// `ReChord.app` from a randomized read-only `/AppTranslocation/<UUID>/d/` mount
    /// (typically because the unzipped app was opened directly inside `Downloads`).
    /// Safely falls back to the standard user profile directory until the user moves
    /// `ReChord.app` to another folder.
    TranslocatedFallback {
        fallback_dir: PathBuf,
        translocated_exe: PathBuf,
    },
    /// `portable.txt` was detected, but the surrounding directory/volume is read-only
    /// (for example, launched directly from a mounted `.dmg` under `/Volumes/`).
    /// Safely falls back to the standard user profile directory.
    ReadOnlyFallback {
        fallback_dir: PathBuf,
        attempted_dir: PathBuf,
    },
}

impl PortableStorageStatus {
    pub fn active_dir(&self) -> &Path {
        match self {
            Self::Standard(dir) | Self::PortableActive(dir) => dir.as_path(),
            Self::TranslocatedFallback { fallback_dir, .. }
            | Self::ReadOnlyFallback { fallback_dir, .. } => fallback_dir.as_path(),
        }
    }

    pub fn is_portable_active(&self) -> bool {
        matches!(self, Self::PortableActive(_))
    }

    pub fn is_translocated(&self) -> bool {
        matches!(self, Self::TranslocatedFallback { .. })
    }

    pub fn fallback_warning(&self) -> Option<String> {
        match self {
            Self::TranslocatedFallback { .. } => Some(
                "Portable mode paused by macOS App Translocation: move ReChord.app out of Downloads (for example to Desktop, Applications, or a USB drive) in Finder to enable portable data/ storage beside the app."
                    .into(),
            ),
            Self::ReadOnlyFallback { attempted_dir, .. } => Some(format!(
                "Portable mode paused because \"{}\" is on a read-only volume: move ReChord to a writable folder or drive to enable portable data/ storage.",
                attempted_dir.display()
            )),
            Self::Standard(_) | Self::PortableActive(_) => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPeqPreset { pub name: String, pub path: PathBuf, pub content: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub active_device_id: Option<String>,
    /// Master manual toggle for Windows WASAPI Exclusive Bit-Perfect mode.
    /// When OFF, playback always uses Shared OS Mixer regardless of nested USB DAC options.
    #[serde(default = "default_true")]
    pub wasapi_exclusive_enabled: bool,
    pub prefer_exclusive_usb: bool,
    #[serde(default = "default_true")]
    pub release_exclusive_on_pause: bool,
    /// When true, TIDAL, Qobuz, and Deezer streams stay strictly lossless (16-bit / 24-bit FLAC)
    /// and refuse silent fallback to lossy MP3/AAC renditions.
    #[serde(default)]
    pub strict_lossless_streaming: bool,
    pub per_dac_volume: HashMap<String, f32>,
    pub dac_lead_in_silence_ms: u32,
    #[serde(default)]
    pub dsd_transition_mode: crate::audio::dsd::DsdTransitionMode,
    #[serde(default)]
    pub dsd_lpf_cutoff: crate::audio::dsd::DsdLowPassCutoff,
    #[serde(default)]
    pub dsd_gain_db: crate::audio::dsd::DsdGainDb,
    #[serde(default)]
    pub dsp_intersample_headroom_3db: bool,
    pub vinyl_full_disc_mode: bool,
    pub vinyl_finish_index: usize,
    pub vinyl_color_mode_index: usize,
    pub vinyl_custom_color: [f32; 3],
    pub layout_is_poster: bool,
    #[serde(default)]
    pub layout_is_cassette: bool,
    /// Off by default: uses the unified stylized simplified tonearm and OpenGL
    /// diagonal cassette reels (with matte-black tape) matching the mobile app.
    /// Turning this on in Settings restores `tonearm_flat.png` and `flanges_mechanism.png`.
    #[serde(default)]
    pub photorealistic_playback: bool,
    /// Cassette face mode: `false` (default) = Reel (partial art with magnetic
    /// tape), `true` = Full mode art (continuous 360-degree spun-metal art).
    #[serde(default)]
    pub cassette_full_art: bool,
    /// Tape colour for the tape reel: `false` (default) = black tape,
    /// `true` = brown tape.
    #[serde(default)]
    pub cassette_tape_brown: bool,
    #[serde(default)]
    pub layout_is_speaker: bool,
    #[serde(default)]
    pub speaker_cone_finish_index: usize,
    #[serde(default = "default_speaker_color_mode")]
    pub speaker_color_mode_index: usize,
    #[serde(default = "default_speaker_custom_color")]
    pub speaker_custom_color: [f32; 3],
    #[serde(default = "default_true")]
    pub speaker_whole_view: bool,
    #[serde(default = "default_true")]
    pub speaker_move_with_music: bool,
    #[serde(default)]
    pub speaker_dual_output: bool,
    /// Desktop-only: unfolds a vinyl disc 1/3 out of album and song sleeves on Home,
    /// Library, and Explore. Off (default) renders Android's clean rounded-square cover art.
    #[serde(default)]
    pub unfolding_vinyl_sleeves: bool,
    /// Desktop-only: shows the inline 1-5 star rating row on Vinyl/Cassette Now Playing.
    #[serde(default)]
    pub desktop_star_rating_bar: bool,
    pub lyrics_offset_ms: i32,
    #[serde(default = "default_true")]
    pub romanize_cjk_lyrics: bool,
    #[serde(default)]
    pub library_sort_mode: LibrarySortMode,
    #[serde(default = "default_true")]
    pub listen_together_enabled: bool,
    #[serde(default = "default_listen_port")]
    pub listen_together_port: u16,
    #[serde(default = "default_display_name")]
    pub listen_together_nickname: String,
    #[serde(default = "default_relay_url")]
    pub listen_together_relay_url: String,
    #[serde(default)]
    pub listen_together_device_id: String,
    pub discord_rpc_enabled: bool,
    #[serde(default)]
    pub accounts_v09_reset_done: bool,
    #[serde(default)]
    pub accounts_v093_reset_done: bool,
    #[serde(default)]
    pub prefinal_v096_reset_done: bool,
    #[serde(default)]
    pub prefinal_v097_reset_done: bool,
    #[serde(default)]
    pub clean_state_build: u32,
    #[serde(default)]
    pub downloads_folder: String,
    /// Play Queue auto-fill source: local library only, or a streaming mix.
    #[serde(default)]
    pub queue_autofill_source: QueueAutofillSource,
    /// Video downloads are capped at 720p by default (set false for best available).
    #[serde(default = "default_true")] pub video_quality_cap_720p: bool,
    /// Music video playback is off by default: video results play their audio
    /// track only. Turning this on in Settings restores the video stage.
    #[serde(default)]
    pub video_playback_enabled: bool,
    #[serde(default)]
    pub tidal_manifest_url: String,
    #[serde(default)]
    pub tidal_addon_json: String,
    pub active_peq: PeqConfig,
    #[serde(default)]
    pub smart_shuffle_history: Vec<String>,
    /// v1.04 Appearance settings (Liquid Glass was retired in v1.05.02).
    #[serde(default)]
    pub blur_unfocused_lyrics: bool,
    #[serde(default)]
    pub lyrics_scrolling_karaoke: bool,
    #[serde(default)]
    pub disable_blend_effects: bool,
    #[serde(default = "default_true")]
    pub glass_ui_enabled: bool,
    /// Appearance theme, Android-style segmented choice: System (the default
    /// blue), Light (white paper), Dark (Tidal matte black) or Glass (OpenGL
    /// Liquid Glass). Replaces the old smoked-chrome / liquid-glass toggles.
    #[serde(default)]
    pub theme_mode: ThemeMode,
    /// Off by default: renders a zero-stutter Tidal-style Matte Black glass finish
    /// while keeping Now Playing typography & controls adaptive to the current track's
    /// artwork palette. Users can enable the animated Dual-Kawase backdrop in Settings.
    #[serde(default)]
    pub animated_glass_backdrop: bool,
    #[serde(default = "default_glass_blur")]
    pub glass_blur_intensity: f32,
    /// v1.05.03 A/B UI: Android-style shell (bottom tabs, home shelves, pill tabs).
    #[serde(default)]
    pub android_ui: bool,
    /// v1.05.03 A/B UI: one-time intro so the test build opens in Android mode.
    #[serde(default)]
    pub android_ui_intro: bool,
    #[serde(default, skip_serializing)]
    pub ytm_cookie_header: String,
    #[serde(default, skip_serializing)]
    pub spotify_access_token: String,
    #[serde(default, skip_serializing)]
    pub discord_client_id: String,
}

fn default_relay_url() -> String { crate::integrations::listen_together::DEFAULT_RELAY_URL.to_string() }
fn default_speaker_color_mode() -> usize { 1 }
fn default_speaker_custom_color() -> [f32; 3] { [0.48, 0.52, 0.71] }
fn default_true() -> bool { true }
fn default_glass_blur() -> f32 { 2.15 }
fn default_listen_port() -> u16 { 48731 }
fn default_display_name() -> String { "ReChord Listener".into() }

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_device_id: None, wasapi_exclusive_enabled: true, prefer_exclusive_usb: true, release_exclusive_on_pause: true, strict_lossless_streaming: false,
            per_dac_volume: HashMap::new(), dac_lead_in_silence_ms: 400,
            dsd_transition_mode: crate::audio::dsd::DsdTransitionMode::HybridSmart,
            dsd_lpf_cutoff: crate::audio::dsd::DsdLowPassCutoff::Hz30k,
            dsd_gain_db: crate::audio::dsd::DsdGainDb::Db6,
            dsp_intersample_headroom_3db: false,
            vinyl_full_disc_mode: true,
            vinyl_finish_index: 12, vinyl_color_mode_index: 0, vinyl_custom_color: [0.35, 0.24, 0.72],
            layout_is_poster: false, layout_is_cassette: false, layout_is_speaker: false, speaker_cone_finish_index: 0, speaker_color_mode_index: 1, speaker_custom_color: [0.48, 0.52, 0.71], speaker_whole_view: true, speaker_move_with_music: true, speaker_dual_output: false, photorealistic_playback: false, cassette_full_art: false, cassette_tape_brown: false, unfolding_vinyl_sleeves: false, desktop_star_rating_bar: false, lyrics_offset_ms: 0, romanize_cjk_lyrics: true,
            library_sort_mode: LibrarySortMode::TitleAsc, listen_together_enabled: true,
            accounts_v09_reset_done: false, accounts_v093_reset_done: false, prefinal_v096_reset_done: false,
            prefinal_v097_reset_done: false, clean_state_build: 0, listen_together_port: 48731,
            listen_together_nickname: "ReChord Listener".into(),
            listen_together_relay_url: crate::integrations::listen_together::DEFAULT_RELAY_URL.into(),
            listen_together_device_id: String::new(), discord_rpc_enabled: false, downloads_folder: String::new(), queue_autofill_source: QueueAutofillSource::LocalFiles, video_quality_cap_720p: true,
            video_playback_enabled: false,
            tidal_manifest_url: crate::integrations::streaming::DEFAULT_TIDAL_MANIFEST_URL.into(),
            tidal_addon_json: crate::integrations::streaming::DEFAULT_TIDAL_MANIFEST_JSON.into(),
            active_peq: PeqConfig::peace_10_band_flat(), smart_shuffle_history: Vec::new(),
            blur_unfocused_lyrics: false, lyrics_scrolling_karaoke: false, disable_blend_effects: false, glass_ui_enabled: true, theme_mode: ThemeMode::System, animated_glass_backdrop: false, glass_blur_intensity: 2.15, android_ui: false, android_ui_intro: false,
            ytm_cookie_header: String::new(), spotify_access_token: String::new(), discord_client_id: String::new(),
        }
    }
}

impl AppConfig {
    /// Returns true only when BOTH the master WASAPI Exclusive toggle is ON and
    /// "Prefer WASAPI Exclusive Bit-Perfect Mode for External USB DACs" is checked.
    pub fn effective_prefer_exclusive_usb(&self) -> bool {
        self.wasapi_exclusive_enabled && self.prefer_exclusive_usb
    }

    pub fn migrate_legacy_secrets_into(&mut self, vault: &mut SecureSecrets) -> bool {
        let mut migrated = false;
        if !self.ytm_cookie_header.trim().is_empty() && vault.ytm_cookie_header.is_empty() { vault.ytm_cookie_header = std::mem::take(&mut self.ytm_cookie_header); migrated = true; }
        if !self.spotify_access_token.trim().is_empty() && vault.spotify_access_token.is_empty() { vault.spotify_access_token = std::mem::take(&mut self.spotify_access_token); migrated = true; }
        if !self.discord_client_id.trim().is_empty() && vault.discord_client_id.is_empty() { vault.discord_client_id = std::mem::take(&mut self.discord_client_id); migrated = true; }
        migrated
    }
    pub fn effective_downloads_dir(&self) -> PathBuf {
        if !self.downloads_folder.trim().is_empty() {
            PathBuf::from(self.downloads_folder.trim())
        } else if is_portable_active() {
            data_root_dir().join("Downloads")
        } else {
            dirs::download_dir().or_else(dirs::audio_dir).unwrap_or_else(data_root_dir).join("Music").join("ReChord")
        }
    }
    pub fn effective_downloads_dir_for(&self, watched_folders: &[String]) -> PathBuf {
        if !self.downloads_folder.trim().is_empty() { return PathBuf::from(self.downloads_folder.trim()); }
        if let Some(folder) = watched_folders.iter().find(|f| !f.trim().is_empty()) { return PathBuf::from(folder); }
        self.effective_downloads_dir()
    }
    pub fn effective_snippets_dir(&self) -> PathBuf {
        self.effective_downloads_dir().join("Snippets")
    }
    pub fn effective_snippets_dir_for(&self, watched_folders: &[String]) -> PathBuf {
        self.effective_downloads_dir_for(watched_folders).join("Snippets")
    }
}

/// Returns true if `path` lies inside a macOS Gatekeeper App Translocation mount
/// (e.g. `/private/var/folders/.../T/AppTranslocation/<UUID>/d/ReChord.app/...`).
pub fn is_macos_app_translocated_path(path: &Path) -> bool {
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            if seg.to_string_lossy().eq_ignore_ascii_case("AppTranslocation") {
                return true;
            }
        }
    }
    let normalized = path.to_string_lossy().replace('\\', "/");
    normalized
        .split('/')
        .any(|seg| seg.eq_ignore_ascii_case("AppTranslocation"))
}

/// If `exe_path` points to a binary inside a macOS `.app` bundle
/// (`<Parent>/<Name>.app/Contents/MacOS/<exe>`), returns `<Parent>/<Name>.app`.
pub fn locate_macos_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let macos_dir = exe_path.parent()?;
    if !macos_dir.file_name()?.to_string_lossy().eq_ignore_ascii_case("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if !contents_dir.file_name()?.to_string_lossy().eq_ignore_ascii_case("Contents") {
        return None;
    }
    let app_bundle = contents_dir.parent()?;
    let is_app = app_bundle
        .extension()
        .map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("app"))
        .unwrap_or(false);
    if is_app {
        Some(app_bundle.to_path_buf())
    } else {
        None
    }
}

/// Checks whether a `portable.txt` marker is active for `exe_path` and returns
/// the target portable `data/` directory if found:
/// - macOS `.app` bundle (`ReChord.app/Contents/MacOS/rechord`): checks both
///   `ReChord.app/Contents/Resources/portable.txt` (sealed by `macos/bundle.sh`)
///   and `<bundle_parent>/portable.txt` (external toggle beside `ReChord.app`),
///   returning `<bundle_parent>/data`.
/// - Standalone binary (`rechord.exe` / `rechord`): checks `<exe_dir>/portable.txt`,
///   returning `<exe_dir>/data`.
pub fn detect_portable_data_candidate(exe_path: &Path) -> Option<PathBuf> {
    if let Some(app_bundle) = locate_macos_app_bundle(exe_path) {
        let bundle_parent = app_bundle.parent()?;
        let bundled_marker = app_bundle.join("Contents").join("Resources").join("portable.txt");
        let sibling_marker = bundle_parent.join("portable.txt");
        if bundled_marker.is_file() || sibling_marker.is_file() {
            return Some(bundle_parent.join("data"));
        }
    }
    let exe_dir = exe_path.parent()?;
    if exe_dir.join("portable.txt").is_file() {
        return Some(exe_dir.join("data"));
    }
    None
}

fn ensure_data_subdirs(root: &Path) {
    let _ = fs::create_dir_all(root.join("peq_presets"));
    let _ = fs::create_dir_all(root.join("cache"));
}

fn probe_portable_dir_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir.join("peq_presets")).is_err() {
        return false;
    }
    if fs::create_dir_all(dir.join("cache")).is_err() {
        return false;
    }
    let probe = dir.join(format!(".rechord_write_probe_{}", std::process::id()));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Resolves the active storage directory and `PortableStorageStatus` for a given
/// executable path and standard OS profile fallback root.
pub fn resolve_storage_for_exe(
    exe_path: &Path,
    raw_exe_path: Option<&Path>,
    standard_root: &Path,
) -> PortableStorageStatus {
    let candidate = detect_portable_data_candidate(exe_path)
        .or_else(|| raw_exe_path.and_then(detect_portable_data_candidate));

    if let Some(portable_dir) = candidate {
        let translocated = is_macos_app_translocated_path(exe_path)
            || raw_exe_path.map_or(false, is_macos_app_translocated_path);
        if translocated {
            ensure_data_subdirs(standard_root);
            return PortableStorageStatus::TranslocatedFallback {
                fallback_dir: standard_root.to_path_buf(),
                translocated_exe: raw_exe_path.unwrap_or(exe_path).to_path_buf(),
            };
        }

        if probe_portable_dir_writable(&portable_dir) {
            return PortableStorageStatus::PortableActive(portable_dir);
        }

        ensure_data_subdirs(standard_root);
        return PortableStorageStatus::ReadOnlyFallback {
            fallback_dir: standard_root.to_path_buf(),
            attempted_dir: portable_dir,
        };
    }

    ensure_data_subdirs(standard_root);
    PortableStorageStatus::Standard(standard_root.to_path_buf())
}

pub fn standard_profile_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        dirs::data_dir()
            .or_else(dirs::config_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("ReChordPC")
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("ReChordPC")
    }
}

static STORAGE_STATUS: OnceLock<PortableStorageStatus> = OnceLock::new();

pub fn portable_storage_status() -> &'static PortableStorageStatus {
    STORAGE_STATUS.get_or_init(|| {
        let standard = standard_profile_dir();
        match std::env::current_exe() {
            Ok(raw_exe) => {
                let canon_exe = fs::canonicalize(&raw_exe).unwrap_or_else(|_| raw_exe.clone());
                resolve_storage_for_exe(&canon_exe, Some(&raw_exe), &standard)
            }
            Err(_) => {
                ensure_data_subdirs(&standard);
                PortableStorageStatus::Standard(standard)
            }
        }
    })
}

pub fn is_portable_active() -> bool {
    portable_storage_status().is_portable_active()
}

pub fn is_portable_translocated() -> bool {
    portable_storage_status().is_translocated()
}

pub fn data_root_dir() -> PathBuf {
    let root = portable_storage_status().active_dir().to_path_buf();
    ensure_data_subdirs(&root);
    root
}

pub fn config_file_path() -> PathBuf { data_root_dir().join("config.json") }
pub fn library_file_path() -> PathBuf { data_root_dir().join("library.json") }
pub fn addons_file_path() -> PathBuf { data_root_dir().join("addons.json") }
pub fn lyrics_cache_file_path() -> PathBuf { data_root_dir().join("lyrics_cache.json") }
pub fn peq_presets_dir() -> PathBuf { let d = data_root_dir().join("peq_presets"); let _ = fs::create_dir_all(&d); d }
pub fn load_config() -> AppConfig { load_config_from(&config_file_path()) }
pub fn load_config_from(path: &Path) -> AppConfig {
    let Ok(raw) = fs::read_to_string(path) else { return AppConfig::default(); };
    let mut cfg: AppConfig = serde_json::from_str(&raw).unwrap_or_default();
    if cfg.tidal_manifest_url.trim().is_empty() && cfg.tidal_addon_json.trim().is_empty() {
        cfg.tidal_manifest_url = crate::integrations::streaming::DEFAULT_TIDAL_MANIFEST_URL.into();
        cfg.tidal_addon_json = crate::integrations::streaming::DEFAULT_TIDAL_MANIFEST_JSON.into();
    }
    cfg
}
pub fn save_config(cfg: &AppConfig) -> Result<(), String> { save_config_to(&config_file_path(), cfg) }
pub fn save_config_to(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    fs::write(path, serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
pub fn sanitize_preset_filename(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).collect();
    let t = cleaned.trim();
    format!("{}.txt", if t.is_empty() { "custom_peq" } else { t })
}
pub fn save_peq_preset_to_dir(dir: &Path, name: &str, content: &str) -> Result<SavedPeqPreset, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(sanitize_preset_filename(name));
    fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(SavedPeqPreset { name: name.trim().to_string(), path, content: content.to_string() })
}
pub fn save_peq_preset(name: &str, content: &str) -> Result<SavedPeqPreset, String> { save_peq_preset_to_dir(&peq_presets_dir(), name, content) }
pub fn load_saved_peq_presets_from_dir(dir: &Path) -> Vec<SavedPeqPreset> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new(); };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("txt")) == Some(true) {
            if let Ok(content) = fs::read_to_string(&path) {
                let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported EQ").to_string();
                out.push(SavedPeqPreset { name, path, content });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}
pub fn load_saved_peq_presets() -> Vec<SavedPeqPreset> { load_saved_peq_presets_from_dir(&peq_presets_dir()) }
pub fn delete_peq_preset(path: &Path) -> Result<(), String> { fs::remove_file(path).map_err(|e| e.to_string()) }
