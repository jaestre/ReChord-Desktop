use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use crate::audio::peq::PeqConfig;
use crate::library::LibrarySortMode;
use crate::storage::secure_vault::SecureSecrets;

pub const PRODUCTION_CLEAN_BUILD: u32 = 103;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPeqPreset { pub name: String, pub path: PathBuf, pub content: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub active_device_id: Option<String>,
    pub prefer_exclusive_usb: bool,
    #[serde(default = "default_true")]
    pub release_exclusive_on_pause: bool,
    pub per_dac_volume: HashMap<String, f32>,
    pub dac_lead_in_silence_ms: u32,
    pub vinyl_full_disc_mode: bool,
    pub vinyl_finish_index: usize,
    pub vinyl_color_mode_index: usize,
    pub vinyl_custom_color: [f32; 3],
    pub layout_is_poster: bool,
    #[serde(default)]
    pub layout_is_cassette: bool,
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
    pub disable_blend_effects: bool,
    #[serde(default = "default_true")]
    pub glass_ui_enabled: bool,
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
fn default_true() -> bool { true }
fn default_glass_blur() -> f32 { 2.15 }
fn default_listen_port() -> u16 { 48731 }
fn default_display_name() -> String { "ReChord Listener".into() }

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_device_id: None, prefer_exclusive_usb: true, release_exclusive_on_pause: true,
            per_dac_volume: HashMap::new(), dac_lead_in_silence_ms: 400, vinyl_full_disc_mode: true,
            vinyl_finish_index: 12, vinyl_color_mode_index: 0, vinyl_custom_color: [0.35, 0.24, 0.72],
            layout_is_poster: false, layout_is_cassette: false, lyrics_offset_ms: 0, romanize_cjk_lyrics: true,
            library_sort_mode: LibrarySortMode::TitleAsc, listen_together_enabled: true,
            accounts_v09_reset_done: false, accounts_v093_reset_done: false, prefinal_v096_reset_done: false,
            prefinal_v097_reset_done: false, clean_state_build: 0, listen_together_port: 48731,
            listen_together_nickname: "ReChord Listener".into(),
            listen_together_relay_url: crate::integrations::listen_together::DEFAULT_RELAY_URL.into(),
            listen_together_device_id: String::new(), discord_rpc_enabled: false, downloads_folder: String::new(), video_quality_cap_720p: true,
            video_playback_enabled: false,
            tidal_manifest_url: crate::integrations::tidal::DEFAULT_TIDAL_MANIFEST_URL.into(),
            tidal_addon_json: crate::integrations::tidal::DEFAULT_TIDAL_MANIFEST_JSON.into(),
            active_peq: PeqConfig::peace_10_band_flat(), smart_shuffle_history: Vec::new(),
            blur_unfocused_lyrics: false, disable_blend_effects: false, glass_ui_enabled: true, glass_blur_intensity: 2.15, android_ui: false, android_ui_intro: false,
            ytm_cookie_header: String::new(), spotify_access_token: String::new(), discord_client_id: String::new(),
        }
    }
}

impl AppConfig {
    pub fn migrate_legacy_secrets_into(&mut self, vault: &mut SecureSecrets) -> bool {
        let mut migrated = false;
        if !self.ytm_cookie_header.trim().is_empty() && vault.ytm_cookie_header.is_empty() { vault.ytm_cookie_header = std::mem::take(&mut self.ytm_cookie_header); migrated = true; }
        if !self.spotify_access_token.trim().is_empty() && vault.spotify_access_token.is_empty() { vault.spotify_access_token = std::mem::take(&mut self.spotify_access_token); migrated = true; }
        if !self.discord_client_id.trim().is_empty() && vault.discord_client_id.is_empty() { vault.discord_client_id = std::mem::take(&mut self.discord_client_id); migrated = true; }
        migrated
    }
    pub fn effective_downloads_dir(&self) -> PathBuf {
        if !self.downloads_folder.trim().is_empty() { PathBuf::from(self.downloads_folder.trim()) }
        else { dirs::download_dir().or_else(dirs::audio_dir).unwrap_or_else(data_root_dir).join("Music").join("ReChord") }
    }
    pub fn effective_downloads_dir_for(&self, watched_folders: &[String]) -> PathBuf {
        if !self.downloads_folder.trim().is_empty() { return PathBuf::from(self.downloads_folder.trim()); }
        if let Some(folder) = watched_folders.iter().find(|f| !f.trim().is_empty()) { return PathBuf::from(folder); }
        self.effective_downloads_dir()
    }
}

pub fn data_root_dir() -> PathBuf {
    let root = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("ReChordPC");
    let _ = fs::create_dir_all(root.join("peq_presets"));
    let _ = fs::create_dir_all(root.join("cache"));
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
        cfg.tidal_manifest_url = crate::integrations::tidal::DEFAULT_TIDAL_MANIFEST_URL.into();
        cfg.tidal_addon_json = crate::integrations::tidal::DEFAULT_TIDAL_MANIFEST_JSON.into();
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
