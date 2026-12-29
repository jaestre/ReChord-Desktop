//! Live ReChord UI layer inside BitChord 4.0.0's Liquid Glass (`egui 0.37` + `egui-prismglass 0.5.0`).
//!
//! Renders all 17 ReChord features natively inside BitChord 4.0.0's pages, Now Playing overlay,
//! sidebar, and Settings sheet:
//! - 4 Now Playing faces (`Poster`, `Vinyl`, `TapeReel`, `Speaker`) + Photorealistic option + quick cycler
//! - Vinyl (16 finishes + colors), Tape Reel, and Speaker customization modal
//! - Unfolding vinyl sleeves on album cards
//! - 11-category Local Music library with recursive subfolder scanning & DSD/Hi-Res/Lossless/Lossy stickers
//! - My Listening Experience & ReChord Recap page
//! - Native WebView2 sign-in & management for Qobuz, TIDAL (PKCE), and Deezer
//! - 64-bit Parametric EQ (Peace / AutoEQ) controls
//! - 15-second Share Clip exporter preserving the active player face

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, ColorImage, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};

use crate::model::Track;
use crate::rechord_phase1::{AudioFormatSticker, LocalLibrarySection, PhotorealisticFaceConfig, PlaybackFace, resolve_bundled_tool, sleeve_slide_fraction};
use crate::rechord_phase2::StreamingAddonProvider;
use crate::rechord_phase3::{DsdPlaybackMode, ParametricEqBand, ParametricEqConfig, ParametricFilterType, QueueAutofillSource, parse_peace_eq_lines};

use crate::theme;

use super::{Action, App, Page, glass, pages, widgets};

const DSD_BADGE_PNG: &[u8] = include_bytes!("../../assets/dsd_audio.png");
const HIRES_BADGE_PNG: &[u8] = include_bytes!("../../assets/hires_audio.png");
const LOSSLESS_BADGE_PNG: &[u8] = include_bytes!("../../assets/quality/lossless.png");
const LOADING_GIF: &[u8] = include_bytes!("../Loading.gif");

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySourceTab {
    #[default]
    YouTube,
    Local,
    Jellyfin,
    Plex,
}

pub const VINYL_FINISH_NAMES: [&str; 16] = [
    "Plain", "Translucent", "Smoked", "Marbled",
    "Swirl", "Galaxy", "Splatter", "Split",
    "Color-in-color", "Shimmer", "Metallic", "Glitter",
    "Picture disc", "Pinwheel", "Tri-Color", "Gold Record",
];

pub const SPEAKER_FINISH_NAMES: [&str; 3] = ["Paper", "Woven", "Aluminum"];

#[derive(Clone, Debug, Default)]
pub struct LocalEditForm {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: String,
    pub track_nr: String,
    pub disc_nr: String,
}

#[derive(Clone, Debug, Default)]
pub struct LocalAlbumEditForm {
    pub track_ids: Vec<String>,
    pub album: String,
    pub artist: String,
    pub album_artist: String,
    pub genre: String,
    pub year: String,
    pub disc_nr: String,
}

pub const ALPHA_BUCKETS: [&str; 31] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M",
    "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
    "É", "あ", "漢", "한", "#",
];

fn alpha_bucket_rank(name: &str) -> usize {
    let ch = match name.trim().chars().next() {
        Some(c) => c,
        None => return 30,
    };
    if ch.is_ascii_alphabetic() {
        return ((ch.to_ascii_uppercase() as u8 - b'A') as usize).min(25);
    }
    let cp = ch as u32;
    if (0x3040..=0x30FF).contains(&cp) {
        27 // あ
    } else if (0x4E00..=0x9FFF).contains(&cp) || (0x3400..=0x4DBF).contains(&cp) {
        28 // 漢
    } else if (0xAC00..=0xD7AF).contains(&cp) || (0x1100..=0x11FF).contains(&cp) {
        29 // 한
    } else if ch.is_alphabetic() {
        26 // É
    } else {
        30 // #
    }
}

fn alpha_bucket_of(name: &str) -> &'static str {
    ALPHA_BUCKETS[alpha_bucket_rank(name)]
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum RecapPeriod {
    #[default]
    AllTime,
    ThisMonth,
    ThisWeek,
}

impl RecapPeriod {
    pub const ALL: [Self; 3] = [Self::AllTime, Self::ThisMonth, Self::ThisWeek];
    pub fn label(self) -> &'static str {
        match self {
            Self::AllTime => "All Time",
            Self::ThisMonth => "This Month",
            Self::ThisWeek => "This Week",
        }
    }
    pub fn cutoff_epoch(self, now_secs: u64) -> u64 {
        match self {
            Self::AllTime => 0,
            Self::ThisMonth => now_secs.saturating_sub(30 * 86_400),
            Self::ThisWeek => now_secs.saturating_sub(7 * 86_400),
        }
    }
}

pub struct ReChordState {
    pub active_face: PlaybackFace,
    pub face_config: PhotorealisticFaceConfig,
    pub vinyl_color_mode: usize, // 0 = Black, 1 = Match album art, 2 = Custom
    pub vinyl_custom_rgb: [u8; 3],
    pub cassette_full_art: bool,
    pub cassette_brown_tape: bool,
    pub speaker_dual_output: bool,
    pub speaker_color_mode: usize,
    pub speaker_custom_rgb: [u8; 3],
    pub speaker_whole_view: bool,
    pub speaker_move_with_music: bool,
    pub speaker_center_album_art: bool,
    pub speaker_phys: super::rechord_faces::SpeakerPhysicsState,
    pub speaker_listening: Option<crate::audio::spectrum::Listening>,
    pub vinyl_tonearm_deg: f32,
    pub customize_tab: PlaybackFace,
    pub karaoke_stage_mode: bool,
    pub show_customize_modal: bool,
    pub show_share_clip_modal: bool,
    pub show_audio_pipeline: bool,
    pub share_start_secs: f32,
    pub share_status: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    pub share_busy: bool,
    pub library_source: LibrarySourceTab,
    pub local_section: LocalLibrarySection,
    pub local_search: String,
    pub local_selected_group: Option<String>,
    pub cached_local_rev: u64,
    pub cached_local_meta: Vec<crate::local::LocalMeta>,
    pub recap_period: RecapPeriod,
    pub queue_autofill: QueueAutofillSource,
    pub dsd_mode: DsdPlaybackMode,
    pub dsd_lpf_khz: u32,
    pub dsd_gain_db: i32,
    pub wasapi_auto_shared_idle: bool,
    pub wasapi_idle_released: bool,
    pub strict_lossless: bool,
    pub peq_mode: bool,
    pub peq_cfg: ParametricEqConfig,
    pub qobuz_enabled: bool,
    pub tidal_enabled: bool,
    pub deezer_enabled: bool,
    pub addon_login_busy: Option<StreamingAddonProvider>,
    pub addon_login_result: Arc<Mutex<Option<(StreamingAddonProvider, crate::login::Outcome)>>>,
    pub addon_notice: String,
    pub reel_angle: f64,
    // Wave 3: Replay Story Mode + Search by Add-on state
    pub replay_story_open: bool,
    pub replay_slide: usize,
    pub replay_slide_started: f64,
    pub replay_paused: bool,
    pub replay_year: i32,
    pub replay_share_msg: String,
    pub search_mode: super::rechord_replay::SearchModeTab,
    pub addon_search_busy: bool,
    pub addon_search_last_q: String,
    pub addon_search_results: Vec<crate::rechord_addons::AddonSearchTrack>,
    pub addon_search_notices: Vec<String>,
    pub addon_search_rx: Arc<Mutex<Option<(String, crate::rechord_addons::AddonSearchReport)>>>,
    pub addon_dl_busy: Option<String>,
    pub addon_dl_rx: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    // Wave 5: Native Jellyfin & Plex Media Server state
    pub jf_url_input: String,
    pub jf_user_input: String,
    pub jf_pass_input: String,
    pub jf_busy: bool,
    pub jf_lib_busy: bool,
    pub jf_notice: String,
    pub jf_auth_rx: Arc<Mutex<Option<Result<crate::rechord_servers::JellyfinVaultSession, String>>>>,
    pub jf_login_rx: Arc<Mutex<Option<crate::login::Outcome>>>,
    pub jf_tracks: Vec<crate::rechord_servers::ServerTrack>,
    pub jf_loaded: bool,
    pub jf_tracks_rx: Arc<Mutex<Option<Result<Vec<crate::rechord_servers::ServerTrack>, String>>>>,
    pub plex_busy: bool,
    pub plex_lib_busy: bool,
    pub plex_notice: String,
    pub plex_auth_rx: Arc<Mutex<Option<Result<crate::rechord_servers::PlexVaultSession, String>>>>,
    pub plex_login_rx: Arc<Mutex<Option<crate::login::Outcome>>>,
    pub plex_tracks: Vec<crate::rechord_servers::ServerTrack>,
    pub plex_loaded: bool,
    pub plex_tracks_rx: Arc<Mutex<Option<Result<Vec<crate::rechord_servers::ServerTrack>, String>>>>,
    pub server_filter: String,
    pub server_search_last_q: String,
    pub server_search_busy: bool,
    pub server_search_results: Vec<crate::rechord_servers::ServerTrack>,
    pub server_search_rx: Arc<Mutex<Option<(String, Vec<crate::rechord_servers::ServerTrack>)>>>,
    // Wave 7: Local Music right-click Edit/Properties modals + A-Z letter guide scroll jump
    pub local_edit_modal: Option<LocalEditForm>,
    pub local_props_modal: Option<crate::local::LocalMeta>,
    pub local_scroll_to_row: Option<usize>,
    pub local_active_bucket: Option<&'static str>,
    pub local_bucket_locked: bool,
    pub local_last_row_start: usize,
    pub diag_export_rx: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    pub playlist_add_pending: Vec<u64>,
    pub local_album_edit_modal: Option<LocalAlbumEditForm>,
    pub song_info_modal: Option<Track>,
    pub local_delete_confirm_modal: Option<Track>,
    pub local_playlist_picker_modal: Option<(Vec<Track>, String)>,
    pub artwork_rx: Arc<Mutex<Option<Result<(Vec<String>, crate::model::Thumb), String>>>>,
    pub lyrics_save_rx: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    pub dsd_unsupported_modal: Option<Track>,
    pub dsd_prompt_from_advance: bool,
}

impl Default for ReChordState {
    fn default() -> Self {
        Self {
            active_face: PlaybackFace::Poster,
            face_config: PhotorealisticFaceConfig::default(),
            vinyl_color_mode: 1,
            vinyl_custom_rgb: [92, 168, 240],
            cassette_full_art: true,
            cassette_brown_tape: false,
            speaker_dual_output: false,
            speaker_color_mode: 1,
            speaker_custom_rgb: [122, 134, 180],
            speaker_whole_view: true,
            speaker_move_with_music: true,
            speaker_center_album_art: true,
            speaker_phys: super::rechord_faces::SpeakerPhysicsState::default(),
            speaker_listening: None,
            vinyl_tonearm_deg: 83.0,
            customize_tab: PlaybackFace::Vinyl,
            karaoke_stage_mode: false,
            show_customize_modal: false,
            show_share_clip_modal: false,
            show_audio_pipeline: false,
            share_start_secs: 30.0,
            share_status: Arc::new(Mutex::new(None)),
            share_busy: false,
            library_source: LibrarySourceTab::YouTube,
            local_section: LocalLibrarySection::Songs,
            local_search: String::new(),
            local_selected_group: None,
            cached_local_rev: u64::MAX,
            cached_local_meta: Vec::new(),
            recap_period: RecapPeriod::AllTime,
            queue_autofill: QueueAutofillSource::Streaming,
            dsd_mode: DsdPlaybackMode::NativeDoP,
            dsd_lpf_khz: 30,
            dsd_gain_db: 6,
            wasapi_auto_shared_idle: false,
            wasapi_idle_released: false,
            strict_lossless: false,
            peq_mode: false,
            peq_cfg: ParametricEqConfig::default(),
            qobuz_enabled: false,
            tidal_enabled: false,
            deezer_enabled: false,
            addon_login_busy: None,
            addon_login_result: Arc::new(Mutex::new(None)),
            addon_notice: String::new(),
            reel_angle: 0.0,
            replay_story_open: false,
            replay_slide: 0,
            replay_slide_started: 0.0,
            replay_paused: false,
            replay_year: super::rechord_replay::active_replay_year(),
            replay_share_msg: String::new(),
            search_mode: super::rechord_replay::SearchModeTab::YouTube,
            addon_search_busy: false,
            addon_search_last_q: String::new(),
            addon_search_results: Vec::new(),
            addon_search_notices: Vec::new(),
            addon_search_rx: Arc::new(Mutex::new(None)),
            addon_dl_busy: None,
            addon_dl_rx: Arc::new(Mutex::new(None)),
            jf_url_input: String::new(),
            jf_user_input: String::new(),
            jf_pass_input: String::new(),
            jf_busy: false,
            jf_lib_busy: false,
            jf_notice: String::new(),
            jf_auth_rx: Arc::new(Mutex::new(None)),
            jf_login_rx: Arc::new(Mutex::new(None)),
            jf_tracks: Vec::new(),
            jf_loaded: false,
            jf_tracks_rx: Arc::new(Mutex::new(None)),
            plex_busy: false,
            plex_lib_busy: false,
            plex_notice: String::new(),
            plex_auth_rx: Arc::new(Mutex::new(None)),
            plex_login_rx: Arc::new(Mutex::new(None)),
            plex_tracks: Vec::new(),
            plex_loaded: false,
            plex_tracks_rx: Arc::new(Mutex::new(None)),
            server_filter: String::new(),
            server_search_last_q: String::new(),
            server_search_busy: false,
            server_search_results: Vec::new(),
            server_search_rx: Arc::new(Mutex::new(None)),
            local_edit_modal: None,
            local_props_modal: None,
            local_scroll_to_row: None,
            local_active_bucket: None,
            local_bucket_locked: false,
            local_last_row_start: 0,
            diag_export_rx: Arc::new(Mutex::new(None)),
            playlist_add_pending: Vec::new(),
            local_album_edit_modal: None,
            song_info_modal: None,
            local_delete_confirm_modal: None,
            local_playlist_picker_modal: None,
            artwork_rx: Arc::new(Mutex::new(None)),
            lyrics_save_rx: Arc::new(Mutex::new(None)),
            dsd_unsupported_modal: None,
            dsd_prompt_from_advance: false,
        }
    }
}

impl ReChordState {
    pub fn load_from(get: &impl Fn(&str) -> Option<String>, data_dir: &std::path::Path) -> Self {
        let mut s = Self::default();
        if let Some(f) = get("rechord_face") {
            s.active_face = match f.as_str() {
                "vinyl" => PlaybackFace::Vinyl,
                "tape" => PlaybackFace::TapeReel,
                "speaker" => PlaybackFace::Speaker,
                _ => PlaybackFace::Poster,
            };
        }
        if let Some(v) = get("rechord_photorealistic") {
            s.face_config.enabled = v == "1";
        }
        if let Some(v) = get("rechord_unfolding_sleeves") {
            s.face_config.unfolding_vinyl_sleeves = v == "1";
        }
        if let Some(v) = get("rechord_vinyl_finish").and_then(|x| x.parse::<usize>().ok()) {
            s.face_config.vinyl_finish_index = v % VINYL_FINISH_NAMES.len();
        }
        if let Some(v) = get("rechord_vinyl_color_mode").and_then(|x| x.parse::<usize>().ok()) {
            s.vinyl_color_mode = v.min(2);
        }
        if let Some(v) = get("rechord_speaker_finish").and_then(|x| x.parse::<usize>().ok()) {
            s.face_config.speaker_cone_finish_index = v % SPEAKER_FINISH_NAMES.len();
        }
        if let Some(v) = get("rechord_cassette_full_art") {
            s.cassette_full_art = v == "1";
        }
        if let Some(v) = get("rechord_cassette_brown") {
            s.cassette_brown_tape = v == "1";
        }
        if let Some(v) = get("rechord_speaker_dual") {
            s.speaker_dual_output = v == "1";
        }
        if let Some(v) = get("rechord_speaker_color_mode").and_then(|x| x.parse::<usize>().ok()) {
            s.speaker_color_mode = v.min(2);
        }
        if let Some(v) = get("rechord_speaker_whole") {
            s.speaker_whole_view = v == "1";
        }
        if let Some(v) = get("rechord_speaker_move") {
            s.speaker_move_with_music = v == "1";
        }
        if let Some(v) = get("rechord_speaker_center_album_art") {
            s.speaker_center_album_art = v == "1";
        }
        if let Some(v) = get("rechord_karaoke_stage") {
            s.karaoke_stage_mode = v == "1";
        }
        if let Some(v) = get("rechord_queue_autofill") {
            s.queue_autofill = match v.as_str() {
                "local" => QueueAutofillSource::LocalLibrary,
                "mixed" => QueueAutofillSource::Mixed,
                _ => QueueAutofillSource::Streaming,
            };
        }
        if let Some(v) = get("rechord_strict_lossless") {
            s.strict_lossless = v == "1";
        }
        crate::rechord_addons::set_strict_lossless(s.strict_lossless);
        if let Some(v) = get("rechord_peq_mode") {
            s.peq_mode = v == "1";
        }
        if let Some(v) = get("rechord_peq_cfg").and_then(|raw| crate::rechord_phase3::decode_peq_config(&raw)) {
            s.peq_cfg = v;
        }
        if let Some(v) = get("rechord_dsd_mode_v2") {
            s.dsd_mode = if v == "pcm" { DsdPlaybackMode::PcmFir } else { DsdPlaybackMode::NativeDoP };
        }
        if let Some(v) = get("rechord_dsd_lpf_khz").and_then(|x| x.parse::<u32>().ok())
            && matches!(v, 24 | 30 | 40 | 50)
        {
            s.dsd_lpf_khz = v;
        }
        if let Some(v) = get("rechord_dsd_gain_db").and_then(|x| x.parse::<i32>().ok())
            && matches!(v, 0 | 3 | 6)
        {
            s.dsd_gain_db = v;
        }
        {
            let cutoff = crate::audio::dsd::DsdLowPassCutoff::from_khz(s.dsd_lpf_khz);
            let gain = match s.dsd_gain_db { 0 => crate::audio::dsd::DsdGainDb::Db0, 3 => crate::audio::dsd::DsdGainDb::Db3, _ => crate::audio::dsd::DsdGainDb::Db6 };
            crate::local::set_dsd_prefs(cutoff, gain);
            crate::local::set_dsd_mode_pref(s.dsd_mode, 0);
        }
        if let Some(rgb) = get("rechord_vinyl_custom_rgb").and_then(|r| {
            let mut it = r.split(',').filter_map(|p| p.parse::<u8>().ok());
            Some([it.next()?, it.next()?, it.next()?])
        }) {
            s.vinyl_custom_rgb = rgb;
        }
        if let Some(rgb) = get("rechord_speaker_custom_rgb").and_then(|r| {
            let mut it = r.split(',').filter_map(|p| p.parse::<u8>().ok());
            Some([it.next()?, it.next()?, it.next()?])
        }) {
            s.speaker_custom_rgb = rgb;
        }
        if let Some(u) = get("rechord_jf_url") {
            s.jf_url_input = u;
        }
        if let Some(v) = get("rechord_wasapi_auto_shared_idle") {
            s.wasapi_auto_shared_idle = v == "1";
        }
        let q_signed = crate::vault::get("rechord_qobuz", data_dir).is_some();
        let t_signed = crate::vault::get("rechord_tidal", data_dir).is_some();
        let d_signed = crate::vault::get("rechord_deezer", data_dir).is_some();
        s.qobuz_enabled = q_signed && get("rechord_qobuz_enabled").is_none_or(|v| v == "1");
        s.tidal_enabled = t_signed && get("rechord_tidal_enabled").is_none_or(|v| v == "1");
        s.deezer_enabled = d_signed && get("rechord_deezer_enabled").is_none_or(|v| v == "1");
        crate::rechord_addons::set_provider_enabled(crate::rechord_addons::AddonProvider::Qobuz, s.qobuz_enabled);
        crate::rechord_addons::set_provider_enabled(crate::rechord_addons::AddonProvider::Tidal, s.tidal_enabled);
        crate::rechord_addons::set_provider_enabled(crate::rechord_addons::AddonProvider::Deezer, s.deezer_enabled);
        s
    }

    pub fn save_to(&self, storage: &mut dyn eframe::Storage) {
        let b = |v: bool| if v { "1" } else { "0" }.to_owned();
        let face = match self.active_face {
            PlaybackFace::Poster => "poster",
            PlaybackFace::Vinyl => "vinyl",
            PlaybackFace::TapeReel => "tape",
            PlaybackFace::Speaker => "speaker",
        };
        storage.set_string("rechord_face", face.to_owned());
        storage.set_string("rechord_photorealistic", b(self.face_config.enabled));
        storage.set_string("rechord_unfolding_sleeves", b(self.face_config.unfolding_vinyl_sleeves));
        storage.set_string("rechord_vinyl_finish", self.face_config.vinyl_finish_index.to_string());
        storage.set_string("rechord_vinyl_color_mode", self.vinyl_color_mode.to_string());
        storage.set_string("rechord_speaker_finish", self.face_config.speaker_cone_finish_index.to_string());
        storage.set_string("rechord_cassette_full_art", b(self.cassette_full_art));
        storage.set_string("rechord_cassette_brown", b(self.cassette_brown_tape));
        storage.set_string("rechord_speaker_dual", b(self.speaker_dual_output));
        storage.set_string("rechord_speaker_color_mode", self.speaker_color_mode.to_string());
        storage.set_string("rechord_speaker_whole", b(self.speaker_whole_view));
        storage.set_string("rechord_speaker_move", b(self.speaker_move_with_music));
        storage.set_string("rechord_speaker_center_album_art", b(self.speaker_center_album_art));
        storage.set_string("rechord_karaoke_stage", b(self.karaoke_stage_mode));
        let af = match self.queue_autofill {
            QueueAutofillSource::Streaming => "streaming",
            QueueAutofillSource::LocalLibrary => "local",
            QueueAutofillSource::Mixed => "mixed",
        };
        storage.set_string("rechord_queue_autofill", af.to_owned());
        storage.set_string("rechord_strict_lossless", b(self.strict_lossless));
        storage.set_string("rechord_peq_mode", b(self.peq_mode));
        storage.set_string("rechord_peq_cfg", crate::rechord_phase3::encode_peq_config(&self.peq_cfg));
        storage.set_string("rechord_dsd_mode_v2", if self.dsd_mode == DsdPlaybackMode::NativeDoP { "dop" } else { "pcm" }.to_owned());
        storage.set_string("rechord_dsd_lpf_khz", self.dsd_lpf_khz.to_string());
        storage.set_string("rechord_dsd_gain_db", self.dsd_gain_db.to_string());
        storage.set_string("rechord_vinyl_custom_rgb", format!("{},{},{}", self.vinyl_custom_rgb[0], self.vinyl_custom_rgb[1], self.vinyl_custom_rgb[2]));
        storage.set_string("rechord_speaker_custom_rgb", format!("{},{},{}", self.speaker_custom_rgb[0], self.speaker_custom_rgb[1], self.speaker_custom_rgb[2]));
        storage.set_string("rechord_jf_url", self.jf_url_input.clone());
        storage.set_string("rechord_wasapi_auto_shared_idle", b(self.wasapi_auto_shared_idle));
        storage.set_string("rechord_qobuz_enabled", b(self.qobuz_enabled));
        storage.set_string("rechord_tidal_enabled", b(self.tidal_enabled));
        storage.set_string("rechord_deezer_enabled", b(self.deezer_enabled));
    }
}

/// Loads & caches an embedded PNG texture inside egui's context data (works on both OpenGL and wgpu).
pub fn embedded_tex(ctx: &egui::Context, key: &'static str, bytes: &[u8]) -> Option<TextureHandle> {
    let id = egui::Id::new(("rechord-emb-tex", key));
    if let Some(h) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(h);
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let handle = ctx.load_texture(key, color, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    Some(handle)
}

/// Fits a texture with natural aspect ratio `tex_size` inside `slot`, centered with zero stretching.
fn fit_rect_aspect(slot: Rect, tex_size: Vec2) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || slot.width() <= 0.0 || slot.height() <= 0.0 {
        return slot;
    }
    let scale = (slot.width() / tex_size.x).min(slot.height() / tex_size.y);
    Rect::from_center_size(slot.center(), tex_size * scale)
}

/// Draws a DSD / Hi-Res / Lossless / Lossy format sticker inside `rect` preserving native aspect ratio.
pub fn paint_format_sticker(ui: &Ui, rect: Rect, sticker: AudioFormatSticker) {
    let p = ui.painter();
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    match sticker {
        AudioFormatSticker::Dsd => {
            if let Some(tex) = embedded_tex(ui.ctx(), "dsd_badge", DSD_BADGE_PNG) {
                let fitted = fit_rect_aspect(rect, tex.size_vec2());
                p.image(tex.id(), fitted, uv, Color32::WHITE);
                return;
            }
            let sq = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
            paint_badge_pill(p, sq, "DSD", Color32::from_rgb(235, 192, 66), Color32::BLACK);
        }
        AudioFormatSticker::HiRes => {
            if let Some(tex) = embedded_tex(ui.ctx(), "hires_badge", HIRES_BADGE_PNG) {
                let fitted = fit_rect_aspect(rect, tex.size_vec2());
                p.image(tex.id(), fitted, uv, Color32::WHITE);
                return;
            }
            let sq = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
            paint_badge_pill(p, sq, "HR", Color32::from_rgb(245, 200, 62), Color32::BLACK);
        }
        AudioFormatSticker::Lossless => {
            if let Some(tex) = embedded_tex(ui.ctx(), "lossless_badge", LOSSLESS_BADGE_PNG) {
                let fitted = fit_rect_aspect(rect, tex.size_vec2());
                p.image(tex.id(), fitted, uv, Color32::WHITE);
                return;
            }
            let pill_r = Rect::from_center_size(rect.center(), vec2(rect.width().min(36.0), rect.height().min(16.0)));
            paint_badge_pill(p, pill_r, "FLAC", Color32::from_rgb(76, 200, 240), Color32::BLACK);
        }
        AudioFormatSticker::Lossy => {
            let pill_r = Rect::from_center_size(rect.center(), vec2(rect.width().min(38.0), rect.height().min(16.0)));
            paint_badge_pill(p, pill_r, "LOSSY", Color32::from_rgba_unmultiplied(140, 150, 168, 70), theme::text_dim());
        }
    }
}

fn paint_badge_pill(p: &egui::Painter, rect: Rect, text: &str, fill: Color32, fg: Color32) {
    p.rect_filled(rect, CornerRadius::same(4), fill);
    p.text(rect.center(), Align2::CENTER_CENTER, text, theme::semibold(9.5), fg);
}

/// Unfolding vinyl sleeve rendered behind an album jacket on hover when enabled (#9).
pub fn paint_unfolding_vinyl_sleeve(ui: &Ui, cover_rect: Rect, hover_t: f32, enabled: bool) {
    let frac = sleeve_slide_fraction(enabled, hover_t > 0.02) * hover_t.clamp(0.0, 1.0);
    if frac <= 0.005 {
        return;
    }
    let r = cover_rect.height() * 0.46;
    let cx = cover_rect.right() - r * 0.55 + cover_rect.width() * frac * 0.65;
    let cy = cover_rect.center().y;
    let p = ui.painter();
    p.circle_filled(pos2(cx, cy), r, Color32::from_rgb(18, 19, 24));
    p.circle_stroke(pos2(cx, cy), r, Stroke::new(1.0, Color32::from_white_alpha(38)));
    for ring in [0.85, 0.72, 0.58] {
        p.circle_stroke(pos2(cx, cy), r * ring, Stroke::new(0.8, Color32::from_white_alpha(20)));
    }
    p.circle_filled(pos2(cx, cy), r * 0.30, Color32::from_rgb(208, 68, 76));
    p.circle_filled(pos2(cx, cy), r * 0.07, Color32::from_rgb(12, 12, 15));
}

/// 12-Category Local Music Library page (also embedded inside Library › Local Music).
pub fn local_music_page(app: &mut App, ui: &mut Ui) {
    pages::page_title(ui, "Local Music");
    local_music_body(app, ui);
}

/// Renders all 12 Local Music categories (including Hi-Res 24-bit+ & DSD), recursive folder import,
/// and sleeved vinyl albums using a revision-cached snapshot so the UI stays 60 fps even with 20,000+ songs.
pub fn local_music_body(app: &mut App, ui: &mut Ui) {
    let rev = crate::local::revision();
    if app.rechord.cached_local_rev != rev {
        app.rechord.cached_local_meta = crate::local::entries_meta();
        app.rechord.cached_local_rev = rev;
    }
    let entries = app.rechord.cached_local_meta.clone();
    let folders = crate::local::watched_folders();
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!(
            "{} local tracks · {} watched folder{} · Recursive subfolder scan active (FLAC, DSD64–DSD1024, ALAC, WAV, MP3, M4A)",
            entries.len(),
            folders.len(),
            if folders.len() == 1 { "" } else { "s" }
        ))
        .font(theme::regular(13.0))
        .color(theme::text_dim()),
    );
    ui.add_space(10.0);

    // Action row
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if widgets::pill(ui, "Add folder", Some(theme::icon::FOLDER_OPEN), true).clicked() {
            app.pick_local_folder(ui.ctx());
        }
        if widgets::pill(ui, "Add files", Some(theme::icon::MUSIC), false).clicked() {
            app.pick_local(ui.ctx());
        }
        if !folders.is_empty() && widgets::pill(ui, "Rescan folders", None, false).clicked() {
            let ctx = ui.ctx().clone();
            let added = app.local_added.clone();
            std::thread::spawn(move || {
                *added.lock().unwrap() = Some(crate::local::rescan_watched_folders_with_progress(Some(ctx.clone())));
                ctx.request_repaint();
            });
        }
        if !entries.is_empty() {
            if widgets::pill(ui, "Play all", Some(theme::icon::PLAY), false).clicked() {
                let tracks: Vec<Track> = entries.iter().map(|e| e.track.clone()).collect();
                app.actions.push(Action::Play(tracks, 0));
            }
            if widgets::pill(ui, "Shuffle", Some(theme::icon::SHUFFLE), false).clicked() {
                let mut tracks: Vec<Track> = entries.iter().map(|e| e.track.clone()).collect();
                super::shuffle(&mut tracks);
                app.actions.push(Action::Play(tracks, 0));
            }
        }
    });

    ui.add_space(10.0);
    // All 12 category pill tabs (including Hi-Res 24-bit+ & DSD)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for sec in LocalLibrarySection::ALL {
            let active = app.rechord.local_section == sec;
            if widgets::pill(ui, sec.label(), None, active).clicked() {
                app.rechord.local_section = sec;
                app.rechord.local_selected_group = None;
            }
        }
    });

    ui.add_space(10.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new("Filter:").color(theme::text_dim()));
        ui.add(egui::TextEdit::singleline(&mut app.rechord.local_search).hint_text("Search local songs, artists, albums, genres, folders...").desired_width(320.0));
        if app.rechord.local_selected_group.is_some() && widgets::pill(ui, "← All groups", None, false).clicked() {
            app.rechord.local_selected_group = None;
        }
    });

    ui.add_space(12.0);
    if entries.is_empty() {
        ui.label(RichText::new("No local music imported yet. Click \"Add folder\" to import an entire music folder and all of its subfolders.").color(theme::text_dim()));
        return;
    }

    let q = app.rechord.local_search.trim().to_ascii_lowercase();
    let filtered: Vec<&crate::local::LocalMeta> = entries
        .iter()
        .filter(|e| {
            if q.is_empty() {
                return true;
            }
            e.track.title.to_ascii_lowercase().contains(&q)
                || e.track.artist_line().to_ascii_lowercase().contains(&q)
                || e.album_artist.to_ascii_lowercase().contains(&q)
                || e.track.album.as_ref().is_some_and(|a| a.name.to_ascii_lowercase().contains(&q))
                || e.genre.to_ascii_lowercase().contains(&q)
                || e.year.to_ascii_lowercase().contains(&q)
                || e.path.to_string_lossy().to_ascii_lowercase().contains(&q)
        })
        .collect();

    let sec = app.rechord.local_section;
    match sec {
        LocalLibrarySection::Songs
        | LocalLibrarySection::HiRes
        | LocalLibrarySection::RecentlyAdded
        | LocalLibrarySection::RecentlyPlayed
        | LocalLibrarySection::MostPlayed => {
            let mut list: Vec<&crate::local::LocalMeta> = filtered;
            let show_alpha = matches!(sec, LocalLibrarySection::Songs | LocalLibrarySection::HiRes);
            match sec {
                LocalLibrarySection::Songs => {
                    list.sort_by(|a, b| {
                        alpha_bucket_rank(&a.track.title)
                            .cmp(&alpha_bucket_rank(&b.track.title))
                            .then_with(|| a.track.title.to_ascii_lowercase().cmp(&b.track.title.to_ascii_lowercase()))
                    });
                }
                LocalLibrarySection::HiRes => {
                    list.retain(|e| {
                        matches!(
                            crate::rechord_phase1::classify_format_sticker(&e.format_ext, e.sample_rate, e.bit_depth),
                            AudioFormatSticker::HiRes | AudioFormatSticker::Dsd
                        )
                    });
                    list.sort_by(|a, b| {
                        alpha_bucket_rank(&a.track.title)
                            .cmp(&alpha_bucket_rank(&b.track.title))
                            .then_with(|| a.track.title.to_ascii_lowercase().cmp(&b.track.title.to_ascii_lowercase()))
                    });
                }
                LocalLibrarySection::RecentlyAdded => list.sort_by(|a, b| b.added_epoch.cmp(&a.added_epoch)),
                LocalLibrarySection::RecentlyPlayed => {
                    list.retain(|e| e.last_played_epoch > 0);
                    list.sort_by(|a, b| b.last_played_epoch.cmp(&a.last_played_epoch));
                }
                LocalLibrarySection::MostPlayed => {
                    list.retain(|e| e.play_count > 0);
                    list.sort_by(|a, b| b.play_count.cmp(&a.play_count));
                }
                _ => {}
            }
            render_local_track_rows(app, ui, &list, show_alpha);
        }
        _ => {
            // Grouped category views: Artists, Albums (with sleeved vinyl option!), Album Artists, Genres, Years, Folders, Playlists
            let mut groups: BTreeMap<String, Vec<&crate::local::LocalMeta>> = BTreeMap::new();
            for e in &filtered {
                let key = match sec {
                    LocalLibrarySection::Artists => {
                        let a = e.track.artist_line();
                        if a.is_empty() { "Unknown Artist".into() } else { a }
                    }
                    LocalLibrarySection::Albums => e
                        .track
                        .album
                        .as_ref()
                        .map(|a| a.name.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "Unknown Album".into()),
                    LocalLibrarySection::AlbumArtists => {
                        if e.album_artist.is_empty() { "Unknown Album Artist".into() } else { e.album_artist.clone() }
                    }
                    LocalLibrarySection::Genres => e.genre.clone(),
                    LocalLibrarySection::Years => {
                        if e.year.is_empty() { "Unknown Year".into() } else { e.year.clone() }
                    }
                    LocalLibrarySection::Folders => e
                        .path
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Root".into()),
                    LocalLibrarySection::Playlists => {
                        format!("{} Mix", e.genre)
                    }
                    _ => "All".into(),
                };
                groups.entry(key).or_default().push(*e);
            }
            if sec == LocalLibrarySection::Playlists {
                let by_id: HashMap<&str, &crate::local::LocalMeta> = filtered.iter().map(|e| (e.track.id.as_str(), *e)).collect();
                for pl in crate::local::local_playlists() {
                    let pl_items: Vec<&crate::local::LocalMeta> = pl.track_ids.iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect();
                    groups.insert(pl.name, pl_items);
                }
            }

            if let Some(selected) = app.rechord.local_selected_group.clone()
                && let Some(items) = groups.get(&selected)
            {
                ui.label(RichText::new(format!("{selected} ({} tracks)", items.len())).font(theme::bold(16.0)).color(theme::text()));
                ui.add_space(6.0);
                render_local_track_rows(app, ui, items, false);
                return;
            }

            let grp_h = (ui.available_height() - 6.0).max(200.0);
            egui::ScrollArea::vertical()
                .id_salt(("rechord-local-groups-scroll", sec as u8))
                .max_height(grp_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
            if sec == LocalLibrarySection::Albums {
                // Album grid with Sleeved Vinyl Record option (#9)!
                let sleeve_on = app.rechord.face_config.unfolding_vinyl_sleeves;
                let cols = ((ui.available_width() / 195.0).floor() as usize).max(2);
                let items: Vec<(String, Vec<&crate::local::LocalMeta>)> = groups.into_iter().collect();
                for chunk in items.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 18.0;
                        for (album_name, tracks) in chunk {
                            let (rect, resp) = ui.allocate_exact_size(vec2(172.0, 210.0), Sense::click());
                            let h = theme::anim_bool(ui.ctx(), resp.id.with("sl"), resp.hovered(), 0.20);
                            let cover_r = Rect::from_min_size(rect.min, vec2(150.0, 150.0));
                            paint_unfolding_vinyl_sleeve(ui, cover_r, h, sleeve_on);
                            if let Some(first) = tracks.first() {
                                widgets::paint_cover(ui, cover_r, &first.track.thumbs, 10.0, 1.0);
                            } else {
                                ui.painter().rect_filled(cover_r, CornerRadius::same(10), theme::glass(0.12));
                            }
                            ui.painter().text(
                                pos2(rect.left(), cover_r.bottom() + 8.0),
                                Align2::LEFT_TOP,
                                album_name,
                                theme::semibold(13.5),
                                theme::text(),
                            );
                            ui.painter().text(
                                pos2(rect.left(), cover_r.bottom() + 26.0),
                                Align2::LEFT_TOP,
                                format!("{} tracks", tracks.len()),
                                theme::regular(11.5),
                                theme::text_dim(),
                            );
                            let all_declined = !tracks.is_empty() && tracks.iter().all(|m| crate::local::is_dsd_declined(&m.track.id));
                            if all_declined {
                                ui.painter().rect_filled(rect, CornerRadius::same(10), theme::shade(0.55));
                            }
                            let grp_tracks: Vec<Track> = tracks.iter().map(|m| m.track.clone()).collect();
                            glass::popup(widgets::right_click_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| {
                                local_group_short_menu(ui, sec, album_name, &grp_tracks, &mut app.actions);
                            });
                            if resp.clicked() {
                                app.rechord.local_selected_group = Some(album_name.clone());
                            }
                        }
                    });
                    ui.add_space(12.0);
                }
            } else {
                for (name, items) in groups {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                    let bg = if resp.hovered() { theme::glass(0.12) } else { theme::glass(0.05) };
                    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
                    ui.painter().text(
                        pos2(rect.left() + 14.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        theme::semibold(14.0),
                        theme::text(),
                    );
                    ui.painter().text(
                        pos2(rect.right() - 14.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{} tracks", items.len()),
                        theme::regular(12.5),
                        theme::text_dim(),
                    );
                    let all_declined = !items.is_empty() && items.iter().all(|m| crate::local::is_dsd_declined(&m.track.id));
                    if all_declined {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), theme::shade(0.55));
                    }
                    let grp_tracks: Vec<Track> = items.iter().map(|m| m.track.clone()).collect();
                    let grp_name = name.clone();
                    glass::popup(widgets::right_click_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| {
                        local_group_short_menu(ui, sec, &grp_name, &grp_tracks, &mut app.actions);
                    });
                    if resp.clicked() {
                        app.rechord.local_selected_group = Some(name);
                    }
                    ui.add_space(4.0);
                }
            }
            });
        }
    }
}

/// Virtualized Local Music track list with full right-click file menu (`Edit information`,
/// `Properties`, `See Artist`, `Go to file`, `Play next`, `Add to queue`) AND v1.18's right-edge
/// vertical alphabet letter guide (`A–Z É あ 漢 한 #`)!
fn render_local_track_rows(app: &mut App, ui: &mut Ui, list: &[&crate::local::LocalMeta], show_alpha: bool) {
    if list.is_empty() {
        ui.label(RichText::new("No matching local tracks.").color(theme::text_dim()));
        return;
    }

    let mut bucket_first: HashMap<&'static str, usize> = HashMap::new();
    if show_alpha {
        for (i, m) in list.iter().enumerate() {
            bucket_first.entry(alpha_bucket_of(&m.track.title)).or_insert(i);
        }
    }

    let rail_w = if show_alpha { 26.0 } else { 0.0 };
    let avail = ui.available_rect_before_wrap();
    let list_h = (avail.height() - 6.0).max(200.0);
    let list_w = (avail.width() - rail_w - if show_alpha { 6.0 } else { 0.0 }).max(240.0);
    let (stage_rect, _) = ui.allocate_exact_size(vec2(avail.width(), list_h), Sense::hover());

    // 1. Right-side interactive vertical alphabet letter guide (`A..Z É あ 漢 한 #`) —
    //    scales smoothly to fit ALL 31 characters inside `list_h` at any window size!
    if show_alpha {
        let rail_r = Rect::from_min_size(pos2(stage_rect.right() - rail_w, stage_rect.top()), vec2(rail_w, list_h));
        let rail_resp = ui
            .interact(rail_r, egui::Id::new("rechord-local-alpha-rail"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let step_h = (list_h / ALPHA_BUCKETS.len() as f32).max(6.5);
        let accent = app.accent_color();
        if (rail_resp.clicked() || rail_resp.dragged())
            && let Some(ptr) = rail_resp.interact_pointer_pos()
        {
            let bidx = (((ptr.y - rail_r.top()) / step_h).floor() as usize).min(ALPHA_BUCKETS.len() - 1);
            let target_bucket = ALPHA_BUCKETS[bidx];
            app.rechord.local_active_bucket = Some(target_bucket);
            app.rechord.local_bucket_locked = true;
            if let Some(&row_i) = bucket_first.get(target_bucket) {
                app.rechord.local_scroll_to_row = Some(row_i);
            } else {
                for next_b in &ALPHA_BUCKETS[bidx..] {
                    if let Some(&row_i) = bucket_first.get(next_b) {
                        app.rechord.local_scroll_to_row = Some(row_i);
                        break;
                    }
                }
            }
        }
        let p = ui.painter();
        for (i, &lbl) in ALPHA_BUCKETS.iter().enumerate() {
            let cy = rail_r.top() + (i as f32 + 0.5) * step_h;
            let has_items = bucket_first.contains_key(lbl);
            let is_active = app.rechord.local_active_bucket == Some(lbl);
            let col = if is_active {
                accent
            } else if has_items {
                theme::text_dim()
            } else {
                theme::with_alpha(theme::text_dim(), 0.28)
            };
            p.text(
                pos2(rail_r.center().x, cy),
                Align2::CENTER_CENTER,
                lbl,
                theme::semibold((step_h * 0.72).clamp(7.5, 12.0)),
                col,
            );
        }
    }

    // 2. Virtualized 60fps ScrollArea for all 5,500+ tracks (zero 400-track cap!)
    let row_h = 55.0f32;
    let list_rect = Rect::from_min_size(stage_rect.min, vec2(list_w, list_h));
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    lui.set_clip_rect(list_rect);

    let mut sa = egui::ScrollArea::vertical()
        .id_salt(("rechord-local-tracks-virt", app.rechord.local_section as u8, app.rechord.local_selected_group.as_deref().unwrap_or("")))
        .auto_shrink([false, false]);
    let did_jump = app.rechord.local_scroll_to_row.is_some();
    if let Some(target_row) = app.rechord.local_scroll_to_row.take() {
        sa = sa.vertical_scroll_offset(target_row as f32 * row_h);
    }

    // Zero item_spacing.y inside show_rows so `idx * row_h` matches the EXACT pixel offset across 5,500+ rows!
    lui.spacing_mut().item_spacing.y = 0.0;
    sa.show_rows(&mut lui, row_h, list.len(), |ui, row_range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if show_alpha
            && let Some(first) = list.get(row_range.start)
        {
            if did_jump {
                app.rechord.local_last_row_start = row_range.start;
                app.rechord.local_bucket_locked = true;
            } else if row_range.start != app.rechord.local_last_row_start {
                app.rechord.local_last_row_start = row_range.start;
                app.rechord.local_bucket_locked = false;
                app.rechord.local_active_bucket = Some(alpha_bucket_of(&first.track.title));
            } else if !app.rechord.local_bucket_locked {
                app.rechord.local_active_bucket = Some(alpha_bucket_of(&first.track.title));
            }
        }
        for idx in row_range {
            let meta = list[idx];
            let dsd_declined = crate::local::is_dsd_declined(&meta.track.id);
            let (outer, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            let resp = if dsd_declined {
                resp.on_hover_cursor(egui::CursorIcon::NotAllowed)
                    .on_hover_text("DSD playback is unsupported by the active DAC (PCM fallback declined).")
            } else {
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            };
            let rect = Rect::from_min_size(outer.min, vec2(outer.width(), row_h - 3.0));
            let bg = if !dsd_declined && resp.hovered() { theme::glass(0.11) } else { theme::glass(0.03) };
            ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
            let art = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(40.0, 40.0));
            widgets::paint_cover(ui, art, &meta.track.thumbs, 6.0, 1.0);
            let text_max_w = (rect.width() - 180.0).max(80.0);
            widgets::text_at(
                ui,
                pos2(art.right() + 12.0, rect.top() + 10.0),
                &meta.track.title,
                theme::semibold(13.5),
                theme::text(),
                text_max_w,
            );
            let sub = format!(
                "{} · {} · {}{}",
                meta.track.artist_line(),
                meta.format_ext,
                if meta.sample_rate > 0 { format!("{:.1} kHz", meta.sample_rate as f32 / 1000.0) } else { String::new() },
                meta.bit_depth.map(|b| format!(" / {b}-bit")).unwrap_or_default()
            );
            widgets::text_at(
                ui,
                pos2(art.right() + 12.0, rect.top() + 29.0),
                &sub,
                theme::regular(11.5),
                theme::text_dim(),
                text_max_w,
            );

            let sticker = crate::rechord_phase1::classify_format_sticker(&meta.format_ext, meta.sample_rate, meta.bit_depth);
            let badge_rect = Rect::from_center_size(pos2(rect.right() - 82.0, rect.center().y), vec2(36.0, 24.0));
            paint_format_sticker(ui, badge_rect, sticker);

            if let Some(d) = meta.track.duration {
                ui.painter().text(
                    pos2(rect.right() - 14.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{}:{:02}", d / 60, d % 60),
                    theme::regular(12.0),
                    theme::text_dim(),
                );
            }

            if dsd_declined {
                ui.painter().rect_filled(rect, CornerRadius::same(8), theme::shade(0.58));
            } else if resp.clicked() {
                let tracks_all: Vec<Track> = list.iter().map(|e| e.track.clone()).collect();
                app.actions.push(Action::Play(tracks_all, idx));
            }

            glass::popup(widgets::right_click_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| {
                widgets::song_menu(ui, &meta.track, None, meta.liked, None, None, &mut app.actions);
            });
        }
    });
}

/// Short 8-item right-click menu for Local Music Albums, Artists, Album Artists, and Playlists.
pub fn local_group_short_menu(
    ui: &mut Ui,
    section: LocalLibrarySection,
    group_name: &str,
    group_tracks: &[Track],
    acts: &mut Vec<Action>,
) {
    widgets::menu_body(ui, 248.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.add_space(4.0);
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::PlayOutline, "Play") && !group_tracks.is_empty() {
        acts.push(Action::Play(group_tracks.to_vec(), 0));
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::Shuffle, "Shuffle") && !group_tracks.is_empty() {
        let mut shuf = group_tracks.to_vec();
        super::shuffle(&mut shuf);
        acts.push(Action::Play(shuf, 0));
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::AddToPlaylist, "Add to playlist") {
        acts.push(Action::OpenLocalPlaylistPicker(group_tracks.to_vec()));
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::PlayNext, "Play next") {
        acts.push(Action::PlayNextMany(group_tracks.to_vec()));
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::AddToQueue, "Add to queue") {
        acts.push(Action::EnqueueMany(group_tracks.to_vec()));
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::ChevronRight, "Open album") {
        acts.push(Action::LocalOpenGroup { section, group: group_name.to_owned() });
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::Artwork, "Change album art") {
        let ids: Vec<String> = group_tracks.iter().map(|t| t.id.clone()).collect();
        acts.push(Action::LocalChangeArtwork(ids));
    }
    if widgets::ctx_menu_row(ui, widgets::CtxIcon::EditPencil, "Edit album tags") {
        let ids: Vec<String> = group_tracks.iter().map(|t| t.id.clone()).collect();
        acts.push(Action::LocalEditAlbumTags { group_label: group_name.to_owned(), track_ids: ids });
    }
    ui.add_space(4.0);
}

/// Saves synced `.lrc` (or plain `.txt`) lyrics next to a local audio file.
pub fn save_local_track_lyrics(app: &mut App, track: Track) {
    let Some(audio_path) = crate::local::path(&track.id) else {
        app.toast("Local file path not found.");
        return;
    };
    if let Some((lid, set)) = &app.lyrics
        && lid == &track.id
        && let Some(lyr) = app.lyric_prefs.choose(lid, set).and_then(|p| set.get(p)).or_else(|| set.sources.first())
    {
        let mut out = String::new();
        let synced = !matches!(lyr.sync, crate::lyrics::Sync::None);
        for line in lyr.lines.iter().filter(|l| !l.instrumental) {
            let words = crate::lyrics::line_words(line);
            if synced {
                let total_cs = (line.start / 10) as u64;
                let mins = total_cs / 6000;
                let secs = (total_cs % 6000) / 100;
                let cs = total_cs % 100;
                out.push_str(&format!("[{mins:02}:{secs:02}.{cs:02}]{words}\n"));
            } else {
                out.push_str(&format!("{words}\n"));
            }
        }
        let dest = audio_path.with_extension(if synced { "lrc" } else { "txt" });
        match std::fs::write(&dest, out) {
            Ok(()) => app.toast(format!("Saved lyrics: {}", dest.file_name().and_then(|s| s.to_str()).unwrap_or("lyrics.lrc"))),
            Err(e) => app.toast(format!("Could not save lyrics: {e}")),
        }
        return;
    }

    let http = app.backend.http();
    let slot = app.rechord.lyrics_save_rx.clone();
    app.toast(format!("Fetching & saving lyrics for \"{}\"…", track.title));
    app.backend.spawn(async move {
        let url = format!(
            "https://lrclib.net/api/search?track_name={}&artist_name={}",
            url::form_urlencoded::byte_serialize(track.title.as_bytes()).collect::<String>(),
            url::form_urlencoded::byte_serialize(track.artist_line().as_bytes()).collect::<String>(),
        );
        let res: Result<PathBuf, String> = async {
            let resp = http.get(&url).timeout(std::time::Duration::from_secs(12)).send().await.map_err(|e| e.to_string())?;
            let arr: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let items = arr.as_array().ok_or_else(|| "No lyrics found.".to_owned())?;
            if let Some(synced) = items.iter().find_map(|x| x.get("syncedLyrics").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty())) {
                let dest = audio_path.with_extension("lrc");
                std::fs::write(&dest, synced).map_err(|e| e.to_string())?;
                Ok(dest)
            } else if let Some(plain) = items.iter().find_map(|x| x.get("plainLyrics").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty())) {
                let dest = audio_path.with_extension("txt");
                std::fs::write(&dest, plain).map_err(|e| e.to_string())?;
                Ok(dest)
            } else {
                Err("No lyrics found for this track.".to_owned())
            }
        }
        .await;
        *slot.lock().unwrap() = Some(res);
    });
}

/// Your Listening Experience & ReChord Recap page (#4, #13, #17).
pub fn recap_page(app: &mut App, ui: &mut Ui) {
    super::rechord_replay::your_listening_experience_page(app, ui);
}

/// Animated `Loading.gif` texture frame loader (cached in egui context memory).
fn loading_gif_frame(ctx: &egui::Context) -> Option<TextureHandle> {
    let id = egui::Id::new("rechord_loading_gif_frames");
    let frames: Arc<Vec<(TextureHandle, f64)>> = if let Some(cached) = ctx.data(|d| d.get_temp::<Arc<Vec<(TextureHandle, f64)>>>(id)) {
        cached
    } else {
        let mut decoded = Vec::new();
        if let Ok(dec) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(LOADING_GIF)) {
            use image::AnimationDecoder;
            if let Ok(raw_frames) = dec.into_frames().collect_frames() {
                for (i, fr) in raw_frames.into_iter().enumerate() {
                    let (num, den) = fr.delay().numer_denom_ms();
                    let delay_secs = (num as f64 / den.max(1) as f64 / 1000.0).clamp(0.03, 0.5);
                    let rgba = fr.into_buffer();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let ci = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    let h = ctx.load_texture(format!("loading_gif_{i}"), ci, TextureOptions::LINEAR);
                    decoded.push((h, delay_secs));
                }
            }
        }
        if decoded.is_empty()
            && let Some(h) = embedded_tex(ctx, "loading_gif_fallback", LOADING_GIF)
        {
            decoded.push((h, 0.1));
        }
        let arc = Arc::new(decoded);
        ctx.data_mut(|d| d.insert_temp(id, arc.clone()));
        arc
    };
    if frames.is_empty() {
        return None;
    }
    let total: f64 = frames.iter().map(|(_, d)| *d).sum::<f64>().max(0.1);
    let mut t = ctx.input(|i| i.time) % total;
    for (tex, dur) in frames.iter() {
        if t <= *dur {
            return Some(tex.clone());
        }
        t -= *dur;
    }
    frames.first().map(|(tex, _)| tex.clone())
}

/// Floating Liquid Glass modals for Local Library Loading Screen (#1), Face Customization, and 15s Share Clip.
pub fn modals(app: &mut App, ctx: &egui::Context) {
    // Non-blocking Local Library Scan / Import Loading Overlay (#1)
    let scan = crate::local::scan_snapshot();
    if scan.active {
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
        egui::Area::new(egui::Id::new("rechord_loading_overlay"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let frame = egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(18, 20, 26, 238))
                    .stroke(Stroke::new(1.0, theme::glass(0.22)))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(22));
                frame.show(ui, |ui| {
                    ui.set_min_width(340.0);
                    ui.vertical_centered(|ui| {
                        if let Some(tex) = loading_gif_frame(ctx) {
                            let sz = fit_rect_aspect(Rect::from_min_size(Pos2::ZERO, vec2(64.0, 64.0)), tex.size_vec2()).size();
                            ui.image((tex.id(), sz));
                        } else {
                            ui.spinner();
                        }
                        ui.add_space(10.0);
                        ui.label(RichText::new(&scan.label).font(theme::semibold(15.0)).color(Color32::WHITE));
                        ui.add_space(6.0);
                        if scan.total > 0 {
                            let frac = (scan.done as f32 / scan.total as f32).clamp(0.0, 1.0);
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(280.0)
                                    .text(format!("{} / {} tracks", scan.done, scan.total)),
                            );
                        } else {
                            ui.label(RichText::new("Discovering audio files across subfolders…").color(theme::text_dim()));
                        }
                        ui.add_space(12.0);
                        let cancel_lbl = if scan.cancelled { "Cancelling…" } else { "Cancel" };
                        if ui.add_enabled(!scan.cancelled, egui::Button::new(cancel_lbl)).clicked() {
                            crate::local::cancel_scan();
                        }
                    });
                });
            });
    }
    // Poll completed WebView2 sign-ins for Qobuz / TIDAL / Deezer
    let login_res = app.rechord.addon_login_result.lock().unwrap().take();
    if let Some((prov, outcome)) = login_res {
        app.rechord.addon_login_busy = None;
        match outcome {
            crate::login::Outcome::Cookie(val) | crate::login::Outcome::Token(val) if !val.trim().is_empty() => {
                let key = format!("rechord_{}", prov.id());
                let _ = crate::vault::set(&key, app.backend.data_dir(), val.as_bytes());
                match prov {
                    StreamingAddonProvider::Qobuz => {
                        app.rechord.qobuz_enabled = true;
                        crate::rechord_addons::set_provider_enabled(crate::rechord_addons::AddonProvider::Qobuz, true);
                    }
                    StreamingAddonProvider::Tidal => {
                        app.rechord.tidal_enabled = true;
                        crate::rechord_addons::set_provider_enabled(crate::rechord_addons::AddonProvider::Tidal, true);
                    }
                    StreamingAddonProvider::Deezer => {
                        app.rechord.deezer_enabled = true;
                        crate::rechord_addons::set_provider_enabled(crate::rechord_addons::AddonProvider::Deezer, true);
                    }
                }
                app.rechord.addon_search_last_q.clear();
                let msg = format!("{} add-on signed in & enabled (FLAC streaming + downloads unlocked).", prov.label());
                app.rechord.addon_notice = msg.clone();
                app.toast(msg);
            }
            crate::login::Outcome::Cancelled => {
                let msg = format!("{} sign-in cancelled.", prov.label());
                app.rechord.addon_notice = msg.clone();
                app.toast(msg);
            }
            crate::login::Outcome::Failed(e) => {
                let msg = format!("{} sign-in failed: {e}", prov.label());
                app.rechord.addon_notice = msg.clone();
                app.toast(msg);
            }
            _ => {
                let msg = format!("{} sign-in returned no session token.", prov.label());
                app.rechord.addon_notice = msg.clone();
                app.toast(msg);
            }
        }
    }

    // Poll completed 15s Share Clip export
    let share_res = app.rechord.share_status.lock().unwrap().take();
    if let Some(res) = share_res {
        app.rechord.share_busy = false;
        match res {
            Ok(path) => {
                app.toast(format!("Exported 15s clip: {}", path.file_name().and_then(|s| s.to_str()).unwrap_or("clip.mp4")));
                crate::downloads::show_file(&path);
            }
            Err(e) => app.toast(format!("15s clip export failed: {e}")),
        }
    }

    let diag_res = app.rechord.diag_export_rx.lock().unwrap().take();
    if let Some(res) = diag_res {
        match res {
            Ok(path) => {
                app.toast(format!("Exported diagnostic logs: {}", path.file_name().and_then(|s| s.to_str()).unwrap_or("rechord-diagnostics.txt")));
                crate::downloads::show_file(&path);
            }
            Err(e) => app.toast(format!("Diagnostic export failed: {e}")),
        }
    }
    poll_media_server_auth(app, ctx);
    super::rechord_faces::show_appearance_modal(app, ctx);
    super::rechord_replay::show_replay_story_modal(app, ctx);
    show_audio_pipeline_modal(app, ctx);

    // Unified Foreground Share Clip modal — NEVER drops behind Now Playing (`Order::Middle`) and
    // NEVER gets stuck open hiding the 8-button side rail!
    if app.rechord.show_share_clip_modal {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.show_share_clip_modal = false;
        } else {
            let current = app.current().cloned();
            let area_id = egui::Id::new("rechord_share_clip_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_w = 440.0_f32.min(screen.width() - 32.0);
                    let card_h = 264.0_f32;
                    let card_rect = Rect::from_center_size(screen.center(), vec2(card_w, card_h));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        app.rechord.show_share_clip_modal = false;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let inner = card_rect.shrink(18.0);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.horizontal(|ui| {
                        ui.label(RichText::new("Share 15-Second Story Clip").font(theme::semibold(18.0)).color(Color32::WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::pill(ui, "Close", None, false).clicked() {
                                app.rechord.show_share_clip_modal = false;
                            }
                        });
                    });
                    cui.add_space(10.0);
                    let Some(track) = current else {
                        cui.label("Play a song first to clip 15 seconds.");
                        return;
                    };
                    let face = app.rechord.active_face;
                    cui.label(RichText::new(format!("{} — {}", track.title, track.artist_line())).strong().color(Color32::WHITE));
                    cui.add_space(4.0);
                    cui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Active Face: {}", face.label())).color(theme::text_dim()));
                        if face.supports_photorealistic() {
                            ui.add_space(10.0);
                            ui.checkbox(&mut app.rechord.face_config.enabled, "Photorealistic assets");
                        }
                    });
                    let photo = app.rechord.face_config.enabled && face.supports_photorealistic();
                    cui.add_space(10.0);
                    let max_start = track.duration.unwrap_or(180).saturating_sub(15) as f32;
                    app.rechord.share_start_secs = app.rechord.share_start_secs.clamp(0.0, max_start);
                    cui.horizontal(|ui| {
                        ui.label("Clip start (s):");
                        ui.add(egui::Slider::new(&mut app.rechord.share_start_secs, 0.0..=max_start.max(1.0)));
                    });
                    cui.add_space(14.0);
                    let busy = app.rechord.share_busy;
                    if cui.add_enabled(!busy, egui::Button::new(if busy { "Rendering 1080×1920 15s MP4…" } else { "Export 15s 9:16 Story Clip (MP4)" })).clicked() {
                        let src_audio = crate::local::path(&track.id)
                            .or_else(|| crate::downloads::file_for(&track))
                            .or_else(|| crate::rechord_addons::cached_addon_path(app.backend.data_dir(), &track.id));
                        if let Some(src_path) = src_audio {
                            if let Some(ffmpeg) = resolve_bundled_tool("ffmpeg", app.backend.data_dir()) {
                                let accent = app.accent_color();
                                let vinyl_base = super::rechord_faces::resolve_vinyl_base_rgb(
                                    app.rechord.vinyl_color_mode,
                                    accent,
                                    app.rechord.vinyl_custom_rgb,
                                );
                                let speaker_base = super::rechord_faces::resolve_speaker_base_rgb(
                                    app.rechord.speaker_color_mode,
                                    app.rechord.face_config.speaker_cone_finish_index,
                                    accent,
                                    app.rechord.speaker_custom_rgb,
                                );
                                let source_label = if crate::local::is_local(&track.id) {
                                    "Playing from Local Music".to_owned()
                                } else if track.id.starts_with("addon:qobuz:") {
                                    "Playing from Qobuz".to_owned()
                                } else if track.id.starts_with("addon:tidal:") {
                                    "Playing from TIDAL".to_owned()
                                } else if track.id.starts_with("addon:deezer:") {
                                    "Playing from Deezer".to_owned()
                                } else if track.id.starts_with(crate::rechord_servers::JELLYFIN_PREFIX) {
                                    "Playing from Jellyfin".to_owned()
                                } else if track.id.starts_with(crate::rechord_servers::PLEX_PREFIX) {
                                    "Playing from Plex".to_owned()
                                } else {
                                    "Playing from YouTube Music".to_owned()
                                };
                                let clip_start = app.rechord.share_start_secs as f64;
                                let clip_end = clip_start + 15.5;
                                let mut timed_lyrics = Vec::new();
                                if let Some((lid, set)) = &app.lyrics
                                    && lid == &track.id
                                    && let Some(lyr) = app.lyric_prefs.choose(lid, set).and_then(|p| set.get(p))
                                {
                                    let (roman, _trans) = super::nowplaying::decorations(
                                        app.show_roman,
                                        false,
                                        &app.lyric_prefs.target,
                                        app.lyrics_extras.as_deref(),
                                        lid,
                                        lyr,
                                    );
                                    for (i, line) in lyr.lines.iter().enumerate() {
                                        if line.instrumental || matches!(line.agent.as_deref(), Some("v2" | "v3")) {
                                            continue;
                                        }
                                        let ls = line.start as f64 / 1000.0;
                                        if ls > clip_end || ls + 8.0 < clip_start {
                                            continue;
                                        }
                                        let txt = match roman.get(i) {
                                            Some(Some(super::karaoke::Roman::Text(r) | super::karaoke::Roman::Timed(_, r))) => (*r).to_owned(),
                                            _ => crate::lyrics::line_words(line),
                                        };
                                        let clean = txt.trim();
                                        if clean.is_empty() {
                                            continue;
                                        }
                                        let display = format!("{clean}  ›");
                                        if let Some(spr) = crate::video_clip::rasterize_text_sprite(
                                            cui.ctx(),
                                            &display,
                                            theme::regular(25.0),
                                            830.0,
                                            Color32::from_white_alpha(232),
                                        ) {
                                            timed_lyrics.push(crate::video_clip::TimedLyricSprite { start_secs: ls, sprite: spr });
                                        }
                                    }
                                }
                                let text_sprites = crate::video_clip::PreRenderedTextSprites {
                                    title_img: crate::video_clip::rasterize_text_sprite(cui.ctx(), &track.title, theme::bold(48.0), 840.0, Color32::WHITE),
                                    artist_img: crate::video_clip::rasterize_text_sprite(cui.ctx(), &track.artist_line(), theme::regular(32.0), 840.0, Color32::from_white_alpha(215)),
                                    source_img: crate::video_clip::rasterize_text_sprite(cui.ctx(), &source_label, theme::regular(23.0), 840.0, Color32::from_white_alpha(158)),
                                    brand_img: crate::video_clip::rasterize_text_sprite(cui.ctx(), "ReChord", theme::semibold(30.0), 220.0, Color32::from_white_alpha(225)),
                                    timed_lyrics,
                                };
                                let spec = crate::video_clip::StoryClipSpec {
                                    source_audio: src_path,
                                    cover_path: crate::local::cover_file(&track.id),
                                    cover_url: track.thumbs.last().map(|t| t.url.clone()),
                                    output_dir: crate::downloads::folder(),
                                    start_secs: clip_start,
                                    face,
                                    photorealistic: photo,
                                    vinyl_finish: app.rechord.face_config.vinyl_finish_index,
                                    vinyl_base_rgb: vinyl_base,
                                    cassette_full_art: app.rechord.cassette_full_art,
                                    cassette_brown_tape: app.rechord.cassette_brown_tape,
                                    speaker_finish: app.rechord.face_config.speaker_cone_finish_index,
                                    speaker_base_rgb: speaker_base,
                                    speaker_color_mode: app.rechord.speaker_color_mode,
                                    speaker_whole_view: app.rechord.speaker_whole_view,
                                    speaker_center_album_art: app.rechord.speaker_center_album_art,
                                    liked: app.song_is_liked(&track.id),
                                    title: track.title.clone(),
                                    artist: track.artist_line(),
                                    source_label,
                                    accent_rgb: [accent.r(), accent.g(), accent.b()],
                                    text_sprites,
                                };
                                app.rechord.share_busy = true;
                                app.rechord.show_share_clip_modal = false;
                                app.toast("Rendering 15s 9:16 Story Clip in background…".to_owned());
                                let slot = app.rechord.share_status.clone();
                                let ctx_c = cui.ctx().clone();
                                std::thread::spawn(move || {
                                    let out = crate::video_clip::export_story_snippet_mp4(&spec, &ffmpeg);
                                    *slot.lock().unwrap() = Some(out);
                                    ctx_c.request_repaint();
                                });
                            } else {
                                app.toast("FFmpeg not found in bin\\ or PATH — required for 15s 9:16 MP4 export.".to_owned());
                            }
                        } else {
                            app.toast("Play a Local, Downloaded, or Add-on track to export its 15s 9:16 Story Clip.".to_owned());
                        }
                    }
                });
        }
    }

    // Foreground Right-Click Modal 1: Edit information (local track tags)
    if app.rechord.local_edit_modal.is_some() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.local_edit_modal = None;
        } else {
            let area_id = egui::Id::new("rechord_local_edit_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            let mut close = false;
            let mut save = false;
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(440.0_f32.min(screen.width() - 32.0), 424.0));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        close = true;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let inner = card_rect.shrink(18.0);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.label(RichText::new("Edit tags").font(theme::semibold(18.0)).color(Color32::WHITE));
                    cui.add_space(10.0);
                    if let Some(form) = &mut app.rechord.local_edit_modal {
                        for (lbl, val) in [
                            ("Title", &mut form.title),
                            ("Artist", &mut form.artist),
                            ("Album", &mut form.album),
                            ("Album Artist", &mut form.album_artist),
                            ("Genre", &mut form.genre),
                            ("Year", &mut form.year),
                            ("Track #", &mut form.track_nr),
                            ("Disc #", &mut form.disc_nr),
                        ] {
                            cui.horizontal(|ui| {
                                ui.add_sized(vec2(96.0, 24.0), egui::Label::new(RichText::new(lbl).color(theme::text_dim())));
                                ui.add(egui::TextEdit::singleline(val).desired_width(290.0));
                            });
                            cui.add_space(6.0);
                        }
                    }
                    cui.add_space(10.0);
                    cui.horizontal(|ui| {
                        if widgets::pill(ui, "Save", None, true).clicked() {
                            save = true;
                        }
                        if widgets::pill(ui, "Cancel", None, false).clicked() {
                            close = true;
                        }
                    });
                });
            if save
                && let Some(f) = app.rechord.local_edit_modal.take()
            {
                let t_nr = f.track_nr.trim().parse::<u16>().ok();
                let d_nr = f.disc_nr.trim().parse::<u16>().ok();
                crate::local::update_metadata(&f.id, f.title.clone(), f.artist.clone(), f.album.clone(), f.album_artist, f.genre, f.year, t_nr, d_nr);
                let new_title = f.title.trim().to_owned();
                let new_artist = f.artist.trim().to_owned();
                let new_album = f.album.trim().to_owned();
                for tr in &mut app.queue.tracks {
                    if tr.id == f.id {
                        if !new_title.is_empty() {
                            tr.title = new_title.clone();
                        }
                        tr.artists = if new_artist.is_empty() {
                            Vec::new()
                        } else {
                            vec![crate::model::Link { id: None, name: new_artist.clone() }]
                        };
                        tr.album = (!new_album.is_empty()).then(|| crate::model::Link { id: None, name: new_album.clone() });
                        tr.track_nr = t_nr;
                    }
                }
                app.read_local();
                app.toast("Tags updated.".to_owned());
            } else if close {
                app.rechord.local_edit_modal = None;
            }
        }
    }

    // Foreground Right-Click Modal 2: File Properties
    if let Some(meta) = app.rechord.local_props_modal.clone() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.local_props_modal = None;
        } else {
            let area_id = egui::Id::new("rechord_local_props_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            let mut close = false;
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(480.0_f32.min(screen.width() - 32.0), 340.0));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        close = true;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let inner = card_rect.shrink(18.0);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.horizontal(|ui| {
                        ui.label(RichText::new("Properties").font(theme::semibold(18.0)).color(Color32::WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::pill(ui, "Close", None, false).clicked() {
                                close = true;
                            }
                        });
                    });
                    cui.add_space(10.0);
                    let size_str = std::fs::metadata(&meta.path)
                        .map(|m| format!("{:.2} MB ({} bytes)", m.len() as f64 / (1024.0 * 1024.0), m.len()))
                        .unwrap_or_else(|_| "Unavailable".into());
                    let dur_str = meta.track.duration.map(|d| format!("{}:{:02}", d / 60, d % 60)).unwrap_or_else(|| "—".into());
                    let rate_str = if meta.sample_rate > 0 { format!("{:.1} kHz", meta.sample_rate as f64 / 1000.0) } else { "—".into() };
                    let depth_str = meta.bit_depth.map(|b| format!("{b}-bit")).unwrap_or_else(|| "—".into());
                    let rows = [
                        ("Title", meta.track.title.clone()),
                        ("Artist", meta.track.artist_line()),
                        ("Album", meta.track.album.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "—".into())),
                        ("Format", format!("{} · {} / {}", meta.format_ext, rate_str, depth_str)),
                        ("Duration", dur_str),
                        ("File size", size_str),
                        ("Plays", meta.play_count.to_string()),
                        ("Location", meta.path.display().to_string()),
                    ];
                    for (k, v) in rows {
                        cui.horizontal(|ui| {
                            ui.add_sized(vec2(88.0, 20.0), egui::Label::new(RichText::new(k).color(theme::text_dim())));
                            ui.add(egui::Label::new(RichText::new(v).color(Color32::WHITE)).wrap());
                        });
                        cui.add_space(3.0);
                    }
                    cui.add_space(10.0);
                    if widgets::pill(ui, "Go to file", Some(theme::icon::FOLDER_OPEN), false).clicked() {
                        crate::downloads::show_file(&meta.path);
                    }
                });
            if close {
                app.rechord.local_props_modal = None;
            }
        }
    }

    let artwork_res = app.rechord.artwork_rx.lock().unwrap().take();
    if let Some(res) = artwork_res {
        match res {
            Ok((ids, thumb)) => {
                ctx.forget_image(&thumb.url);
                for qtr in &mut app.queue.tracks {
                    if ids.contains(&qtr.id) {
                        qtr.thumbs = vec![thumb.clone()];
                    }
                }
                app.read_local();
                app.toast("Artwork updated.".to_owned());
            }
            Err(e) => app.toast(e),
        }
    }
    let lyrics_res = app.rechord.lyrics_save_rx.lock().unwrap().take();
    if let Some(res) = lyrics_res {
        match res {
            Ok(dest) => app.toast(format!("Saved lyrics: {}", dest.file_name().and_then(|s| s.to_str()).unwrap_or("lyrics.lrc"))),
            Err(e) => app.toast(format!("Save lyrics failed: {e}")),
        }
    }

    // Modal: Edit album tags (Album name, Artist, Album Artist, Genre, Year, Disc #)
    if app.rechord.local_album_edit_modal.is_some() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.local_album_edit_modal = None;
        } else {
            let area_id = egui::Id::new("rechord_local_album_edit_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            let mut close = false;
            let mut save = false;
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(448.0_f32.min(screen.width() - 32.0), 366.0));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        close = true;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect.shrink(18.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.label(RichText::new("Edit album tags").font(theme::semibold(18.0)).color(Color32::WHITE));
                    cui.add_space(10.0);
                    if let Some(form) = &mut app.rechord.local_album_edit_modal {
                        for (lbl, val) in [
                            ("Album name", &mut form.album),
                            ("Artist", &mut form.artist),
                            ("Album Artist", &mut form.album_artist),
                            ("Genre", &mut form.genre),
                            ("Year", &mut form.year),
                            ("Disc #", &mut form.disc_nr),
                        ] {
                            cui.horizontal(|ui| {
                                ui.add_sized(vec2(104.0, 24.0), egui::Label::new(RichText::new(lbl).color(theme::text_dim())));
                                ui.add(egui::TextEdit::singleline(val).desired_width(286.0));
                            });
                            cui.add_space(6.0);
                        }
                    }
                    cui.add_space(10.0);
                    cui.horizontal(|ui| {
                        if widgets::pill(ui, "Save", None, true).clicked() {
                            save = true;
                        }
                        if widgets::pill(ui, "Cancel", None, false).clicked() {
                            close = true;
                        }
                    });
                });
            if save
                && let Some(f) = app.rechord.local_album_edit_modal.take()
            {
                let disc = f.disc_nr.trim().parse::<u16>().ok();
                let n = crate::local::update_group_album_tags(&f.track_ids, f.album.clone(), f.artist.clone(), f.album_artist, f.genre, f.year, disc);
                app.read_local();
                app.toast(format!("Updated album tags across {n} track{}.", if n == 1 { "" } else { "s" }));
            } else if close {
                app.rechord.local_album_edit_modal = None;
            }
        }
    }

    // Modal: Song Info (both Local and Streaming tracks)
    if let Some(track) = app.rechord.song_info_modal.clone() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.song_info_modal = None;
        } else {
            let area_id = egui::Id::new("rechord_song_info_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            let mut close = false;
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(488.0_f32.min(screen.width() - 32.0), 388.0));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        close = true;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect.shrink(18.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.horizontal(|ui| {
                        ui.label(RichText::new("Song Info").font(theme::semibold(18.0)).color(Color32::WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::pill(ui, "Close", None, false).clicked() {
                                close = true;
                            }
                        });
                    });
                    cui.add_space(10.0);
                    let dur_str = track.duration.map(|d| format!("{}:{:02}", d / 60, d % 60)).unwrap_or_else(|| "—".into());
                    if let Some(meta) = crate::local::meta_for(&track.id) {
                        let size_str = std::fs::metadata(&meta.path)
                            .map(|m| format!("{:.2} MB ({} bytes)", m.len() as f64 / (1024.0 * 1024.0), m.len()))
                            .unwrap_or_else(|_| "Unavailable".into());
                        let rate_str = if meta.sample_rate > 0 { format!("{:.1} kHz", meta.sample_rate as f64 / 1000.0) } else { "—".into() };
                        let depth_str = meta.bit_depth.map(|b| format!("{b}-bit")).unwrap_or_else(|| "—".into());
                        for (k, v) in [
                            ("Title", meta.track.title.clone()),
                            ("Artist", meta.track.artist_line()),
                            ("Album", meta.track.album.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "—".into())),
                            ("Album Artist", meta.album_artist.clone()),
                            ("Genre / Year", format!("{} · {}", meta.genre, if meta.year.is_empty() { "—" } else { &meta.year })),
                            ("Disc / Track", format!("Disc {} · Track {}", meta.disc_nr.map(|n| n.to_string()).unwrap_or_else(|| "—".into()), meta.track.track_nr.map(|n| n.to_string()).unwrap_or_else(|| "—".into()))),
                            ("Format", format!("{} · {} / {}", meta.format_ext, rate_str, depth_str)),
                            ("Duration / Size", format!("{dur_str} · {size_str}")),
                            ("Location", meta.path.display().to_string()),
                        ] {
                            cui.horizontal(|ui| {
                                ui.add_sized(vec2(104.0, 20.0), egui::Label::new(RichText::new(k).color(theme::text_dim())));
                                ui.add(egui::Label::new(RichText::new(v).color(Color32::WHITE)).wrap());
                            });
                            cui.add_space(3.0);
                        }
                        cui.add_space(8.0);
                        if widgets::pill(&mut cui, "Open folder", Some(theme::icon::FOLDER_OPEN), false).clicked() {
                            crate::downloads::show_file(&meta.path);
                        }
                    } else {
                        let src = if track.id.starts_with("addon:qobuz:") {
                            "Qobuz"
                        } else if track.id.starts_with("addon:tidal:") {
                            "TIDAL"
                        } else if track.id.starts_with("addon:deezer:") {
                            "Deezer"
                        } else if track.id.starts_with(crate::rechord_servers::JELLYFIN_PREFIX) {
                            "Jellyfin"
                        } else if track.id.starts_with(crate::rechord_servers::PLEX_PREFIX) {
                            "Plex"
                        } else {
                            "YouTube Music"
                        };
                        for (k, v) in [
                            ("Title", track.title.clone()),
                            ("Artist", track.artist_line()),
                            ("Album", track.album.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "—".into())),
                            ("Duration", dur_str),
                            ("Source", src.to_owned()),
                            ("Track ID", track.id.clone()),
                        ] {
                            cui.horizontal(|ui| {
                                ui.add_sized(vec2(104.0, 20.0), egui::Label::new(RichText::new(k).color(theme::text_dim())));
                                ui.add(egui::Label::new(RichText::new(v).color(Color32::WHITE)).wrap());
                            });
                            cui.add_space(4.0);
                        }
                        cui.add_space(8.0);
                        if widgets::pill(&mut cui, "Copy link", Some(theme::icon::LINK), false).clicked() {
                            app.actions.push(Action::Share(crate::model::Target::Song(track)));
                            close = true;
                        }
                    }
                });
            if close {
                app.rechord.song_info_modal = None;
            }
        }
    }

    // Modal: Confirm Delete from device
    if let Some(track) = app.rechord.local_delete_confirm_modal.clone() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.local_delete_confirm_modal = None;
        } else {
            let area_id = egui::Id::new("rechord_delete_device_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            let mut cancel = false;
            let mut confirm = false;
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(436.0_f32.min(screen.width() - 32.0), 196.0));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        cancel = true;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect.shrink(18.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.label(RichText::new("Delete from device?").font(theme::semibold(18.0)).color(Color32::WHITE));
                    cui.add_space(8.0);
                    let p_str = crate::local::path(&track.id).map(|p| p.display().to_string()).unwrap_or_else(|| track.title.clone());
                    cui.add(egui::Label::new(RichText::new(format!("Permanently delete \"{}\" from disk?\n{}", track.title, p_str)).color(theme::text_dim())).wrap());
                    cui.add_space(14.0);
                    cui.horizontal(|ui| {
                        if widgets::pill(ui, "Delete from device", Some(theme::icon::TRASH_2), true).clicked() {
                            confirm = true;
                        }
                        if widgets::pill(ui, "Cancel", None, false).clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                app.rechord.local_delete_confirm_modal = None;
                match crate::local::delete_from_device(&track.id) {
                    Ok(_) => {
                        app.read_local();
                        app.toast("Deleted file from device.".to_owned());
                    }
                    Err(e) => app.toast(e),
                }
            } else if cancel {
                app.rechord.local_delete_confirm_modal = None;
            }
        }
    }

    // Modal: Local Add to playlist picker
    if app.rechord.local_playlist_picker_modal.is_some() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rechord.local_playlist_picker_modal = None;
        } else {
            let area_id = egui::Id::new("rechord_local_pl_picker_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            let mut close = false;
            let mut chosen_pl: Option<String> = None;
            let playlists = crate::local::local_playlists();
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(404.0_f32.min(screen.width() - 32.0), 310.0));
                    let scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                    if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                        close = true;
                        return;
                    }
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(44)), egui::StrokeKind::Inside);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect.shrink(18.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.horizontal(|ui| {
                        ui.label(RichText::new("Add to playlist").font(theme::semibold(18.0)).color(Color32::WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::pill(ui, "Close", None, false).clicked() {
                                close = true;
                            }
                        });
                    });
                    cui.add_space(10.0);
                    if let Some((_, new_name)) = &mut app.rechord.local_playlist_picker_modal {
                        cui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(new_name).hint_text("New local playlist name…").desired_width(240.0));
                            if widgets::pill(ui, "Create & Add", None, true).clicked() && !new_name.trim().is_empty() {
                                chosen_pl = Some(new_name.trim().to_owned());
                            }
                        });
                    }
                    cui.add_space(10.0);
                    egui::ScrollArea::vertical().max_height(180.0).show(&mut cui, |ui| {
                        for pl in &playlists {
                            if ui.button(format!("{} ({} tracks)", pl.name, pl.track_ids.len())).clicked() {
                                chosen_pl = Some(pl.name.clone());
                            }
                        }
                    });
                });
            if let Some(pl_name) = chosen_pl
                && let Some((tracks, _)) = app.rechord.local_playlist_picker_modal.take()
            {
                let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
                let n = crate::local::add_to_local_playlist(&pl_name, &ids);
                app.toast(format!("Added {n} track{} to \"{pl_name}\".", if n == 1 { "" } else { "s" }));
            } else if close {
                app.rechord.local_playlist_picker_modal = None;
            }
        }
    }

    // Modal: Unsupported-DAC DSD Prompt (Yes -> streaming PCM fallback; No -> close & grey out across every view)
    if let Some(track) = app.rechord.dsd_unsupported_modal.clone() {
        let mut pick_yes = false;
        let mut pick_no = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !pick_no {
            let area_id = egui::Id::new("rechord_dsd_unsupported_fg");
            ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
            egui::Area::new(area_id)
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ctx, |ui| {
                    let screen = ctx.viewport_rect();
                    let card_rect = Rect::from_center_size(screen.center(), vec2(468.0_f32.min(screen.width() - 32.0), 192.0));
                    let _scrim = ui.allocate_rect(screen, Sense::click());
                    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(165));
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(22, 25, 34, 252));
                    ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(48)), egui::StrokeKind::Inside);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect.shrink(20.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    cui.label(RichText::new("Unsupported DSD Output").font(theme::semibold(18.0)).color(Color32::WHITE));
                    cui.add_space(10.0);
                    cui.add(
                        egui::Label::new(
                            RichText::new("DSD playback is unsupported by the active DAC. Would you like to use PCM decoding for this file instead?")
                                .font(theme::regular(14.0))
                                .color(Color32::from_white_alpha(232)),
                        )
                        .wrap(),
                    );
                    cui.add_space(18.0);
                    cui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if widgets::pill(ui, "Yes", None, true).clicked() {
                            pick_yes = true;
                        }
                        if widgets::pill(ui, "No", None, false).clicked() {
                            pick_no = true;
                        }
                    });
                });
        }
        if pick_yes {
            app.rechord.dsd_unsupported_modal = None;
            crate::local::approve_dsd_pcm_for_active_device(&track.id);
            app.read_local();
            app.play_current();
        } else if pick_no {
            let from_advance = app.rechord.dsd_prompt_from_advance;
            app.rechord.dsd_unsupported_modal = None;
            crate::local::decline_dsd_for_active_device(&track.id);
            app.read_local();
            app.audio.send(crate::audio::AudioCmd::Stop);
            app.buffering = false;
            if from_advance && app.queue.tracks.iter().any(|t| !crate::local::is_dsd_declined(&t.id)) {
                app.next();
            }
        }
    }
}

/// Native Qobuz, TIDAL (PKCE), and Deezer sign-in rows rendered inside Settings › Music sources (#6).
pub fn native_addons_settings(app: &mut App, ui: &mut Ui) {
    pages::settings_section(ui, "Native Hi-Res Add-ons", None, Some("Sign in directly to Qobuz, TIDAL (PKCE), or Deezer via WebView2 to unlock lossless/24-bit streaming and standardized FFmpeg FLAC downloads ({artist} - {title}{explicit}.flac)."), |ui| {
            pages::setting_row(
                ui,
                "Strict Lossless / 24-bit Hi-Res Only",
                Some("Never fall back to lossy MP3/AAC when streaming or downloading from Qobuz, TIDAL, or Deezer."),
                |ui| {
                    if pages::toggle(ui, &mut app.rechord.strict_lossless, "Strict Lossless").changed() {
                        crate::rechord_addons::set_strict_lossless(app.rechord.strict_lossless);
                    }
                },
            );
            for prov in StreamingAddonProvider::ALL {
                pages::divider(ui);
                let key = format!("rechord_{}", prov.id());
                let signed = crate::vault::get(&key, app.backend.data_dir()).is_some();
                let busy = app.rechord.addon_login_busy == Some(prov);
                let sub = if signed {
                    format!("Signed in · {} · Streaming + FLAC Downloads", if prov.supports_24bit_hires() { "Up to 24-bit/192 kHz" } else { "16-bit/44.1 kHz FLAC" })
                } else {
                    "Not signed in · Click Sign in to open WebView2 login".to_owned()
                };
                pages::setting_row(ui, prov.label(), Some(&sub), |ui| {
                    if signed {
                        let on_ref = match prov {
                            StreamingAddonProvider::Qobuz => &mut app.rechord.qobuz_enabled,
                            StreamingAddonProvider::Tidal => &mut app.rechord.tidal_enabled,
                            StreamingAddonProvider::Deezer => &mut app.rechord.deezer_enabled,
                        };
                        let ap = match prov {
                            StreamingAddonProvider::Qobuz => crate::rechord_addons::AddonProvider::Qobuz,
                            StreamingAddonProvider::Tidal => crate::rechord_addons::AddonProvider::Tidal,
                            StreamingAddonProvider::Deezer => crate::rechord_addons::AddonProvider::Deezer,
                        };
                        if pages::toggle(ui, on_ref, prov.label()).changed() {
                            crate::rechord_addons::set_provider_enabled(ap, *on_ref);
                            app.rechord.addon_search_last_q.clear();
                        }
                        ui.add_space(6.0);
                        if widgets::pill(ui, "Sign out", None, false).clicked() {
                            crate::vault::delete(&key, app.backend.data_dir());
                            *on_ref = false;
                            crate::rechord_addons::set_provider_enabled(ap, false);
                            app.rechord.addon_search_last_q.clear();
                            let msg = format!("{} signed out.", prov.label());
                            app.rechord.addon_notice = msg.clone();
                            app.toast(msg);
                        }
                    } else if busy {
                        ui.spinner();
                    } else if widgets::pill(ui, "Sign in", None, true).clicked() {
                        app.rechord.addon_login_busy = Some(prov);
                        let site = match prov {
                            StreamingAddonProvider::Qobuz => crate::login::Site::Qobuz,
                            StreamingAddonProvider::Tidal => crate::login::Site::Tidal,
                            StreamingAddonProvider::Deezer => crate::login::Site::Deezer,
                        };
                        let prof = app.backend.data_dir().join("login-profiles").join(prov.id());
                        let slot = app.rechord.addon_login_result.clone();
                        let ctx = ui.ctx().clone();
                        crate::login::spawn(site, prof, move |outcome| {
                            *slot.lock().unwrap() = Some((prov, outcome));
                            ctx.request_repaint();
                        });
                    }
                });
            }
            // Sign-in/out notifications are delivered via auto-dismissing toasts (never lingering in Settings!).
        },
    );
}

fn poll_media_server_auth(app: &mut App, ctx: &egui::Context) {
    let jf_outcome = app.rechord.jf_login_rx.lock().unwrap().take();
    if let Some(outcome) = jf_outcome {
        match outcome {
            crate::login::Outcome::Token(payload) => {
                let http = app.backend.http();
                let fallback = app.rechord.jf_url_input.clone();
                let slot = app.rechord.jf_auth_rx.clone();
                let ctx_c = ctx.clone();
                app.backend.spawn(async move {
                    let res = crate::rechord_servers::jellyfin_bind_from_capture(&http, &payload, &fallback).await;
                    *slot.lock().unwrap() = Some(res);
                    ctx_c.request_repaint();
                });
            }
            crate::login::Outcome::Cancelled => app.rechord.jf_busy = false,
            crate::login::Outcome::Failed(e) => {
                app.rechord.jf_busy = false;
                app.toast(format!("Jellyfin sign-in failed: {e}"));
            }
            crate::login::Outcome::Cookie(_) => app.rechord.jf_busy = false,
        }
    }
    let plex_outcome = app.rechord.plex_login_rx.lock().unwrap().take();
    if let Some(outcome) = plex_outcome {
        match outcome {
            crate::login::Outcome::Token(token) => {
                let http = app.backend.http();
                let slot = app.rechord.plex_auth_rx.clone();
                let ctx_c = ctx.clone();
                app.backend.spawn(async move {
                    let res = crate::rechord_servers::plex_discover_and_bind(&http, &token).await;
                    *slot.lock().unwrap() = Some(res);
                    ctx_c.request_repaint();
                });
            }
            crate::login::Outcome::Cancelled => app.rechord.plex_busy = false,
            crate::login::Outcome::Failed(e) => {
                app.rechord.plex_busy = false;
                app.toast(format!("Plex sign-in failed: {e}"));
            }
            crate::login::Outcome::Cookie(_) => app.rechord.plex_busy = false,
        }
    }
    let jf_res = app.rechord.jf_auth_rx.lock().unwrap().take();
    if let Some(res) = jf_res {
        app.rechord.jf_busy = false;
        let msg = match res {
            Ok(sess) => {
                crate::rechord_servers::save_jellyfin_session(app.backend.data_dir(), &sess);
                app.rechord.jf_pass_input.clear();
                app.rechord.jf_loaded = false;
                format!("Connected to {} as {}.", sess.server_name, sess.username)
            }
            Err(e) => e,
        };
        app.rechord.jf_notice = msg.clone();
        app.toast(msg);
    }
    let plex_res = app.rechord.plex_auth_rx.lock().unwrap().take();
    if let Some(res) = plex_res {
        app.rechord.plex_busy = false;
        let msg = match res {
            Ok(sess) => {
                crate::rechord_servers::save_plex_session(app.backend.data_dir(), &sess);
                app.rechord.plex_loaded = false;
                format!("Connected to Plex server {}.", sess.server_name)
            }
            Err(e) => e,
        };
        app.rechord.plex_notice = msg.clone();
        app.toast(msg);
    }
}

/// Settings › Music sources: Native WebView2 Jellyfin & Official Plex OAuth PIN Sign-In.
pub fn media_servers_settings(app: &mut App, ui: &mut Ui) {

    pages::settings_section(
        ui,
        "Media Servers (Jellyfin & Plex)",
        None,
        Some("Sign in natively via WebView2 to bind your Jellyfin or Plex account and stream lossless/Hi-Res music directly through ReChord's Shared, WASAPI Exclusive, and ASIO Bit-Perfect pipeline."),
        |ui| {
            let jf_sess = crate::rechord_servers::load_jellyfin_session(app.backend.data_dir());
            let jf_sub = jf_sess
                .as_ref()
                .map(|s| format!("Signed in to {} ({}) as {}", s.server_name, s.server_url, s.username))
                .unwrap_or_else(|| "Not signed in · Enter your Jellyfin server URL and click Sign in to open WebView2 login".to_owned());
            pages::setting_row(ui, "Jellyfin", Some(&jf_sub), |ui| {
                if jf_sess.is_some() {
                    if widgets::pill(ui, "Sign out", None, false).clicked() {
                        crate::rechord_servers::delete_jellyfin_session(app.backend.data_dir());
                        app.rechord.jf_tracks.clear();
                        app.rechord.jf_loaded = false;
                        app.toast("Jellyfin signed out.".to_owned());
                    }
                } else if app.rechord.jf_busy {
                    ui.spinner();
                } else if widgets::pill(ui, "Sign in", None, true).clicked() {
                    let norm = crate::rechord_servers::normalize_server_url(&app.rechord.jf_url_input);
                    if norm.is_empty() {
                        app.toast("Enter your Jellyfin server URL first (e.g. http://192.168.1.10:8096).".to_owned());
                    } else {
                        app.rechord.jf_busy = true;
                        app.rechord.jf_notice.clear();
                        let prof = app.backend.data_dir().join("login-profiles").join("jellyfin");
                        let slot = app.rechord.jf_login_rx.clone();
                        let ctx = ui.ctx().clone();
                        crate::login::spawn_with_url(crate::login::Site::Jellyfin, prof, Some(norm), move |outcome| {
                            *slot.lock().unwrap() = Some(outcome);
                            ctx.request_repaint();
                        });
                    }
                }
            });
            if jf_sess.is_none() && !pages::filtering() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Server URL:").size(12.5).color(theme::text_dim()));
                    ui.add(egui::TextEdit::singleline(&mut app.rechord.jf_url_input).hint_text("http://192.168.1.10:8096").desired_width(260.0));
                });
                ui.add_space(4.0);
                egui::CollapsingHeader::new(RichText::new("Manual username & password fallback").size(12.0).color(theme::text_dim()))
                    .id_salt("jf-manual-login")
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut app.rechord.jf_user_input).hint_text("Username").desired_width(130.0));
                            ui.add(egui::TextEdit::singleline(&mut app.rechord.jf_pass_input).password(true).hint_text("Password").desired_width(130.0));
                            if !app.rechord.jf_busy && widgets::pill(ui, "Connect directly", None, false).clicked() {
                                app.rechord.jf_busy = true;
                                let http = app.backend.http();
                                let url = app.rechord.jf_url_input.clone();
                                let user = app.rechord.jf_user_input.clone();
                                let pass = app.rechord.jf_pass_input.clone();
                                let slot = app.rechord.jf_auth_rx.clone();
                                let ctx = ui.ctx().clone();
                                app.backend.spawn(async move {
                                    let res = crate::rechord_servers::jellyfin_sign_in(&http, &url, &user, &pass).await;
                                    *slot.lock().unwrap() = Some(res);
                                    ctx.request_repaint();
                                });
                            }
                        });
                    });
                ui.add_space(6.0);
            }

            pages::divider(ui);

            let plex_sess = crate::rechord_servers::load_plex_session(app.backend.data_dir());
            let plex_sub = plex_sess
                .as_ref()
                .map(|s| format!("Signed in to {} ({})", s.server_name, s.server_url))
                .unwrap_or_else(|| "Not signed in · Click Sign in to open native Plex WebView2 login & bind your server".to_owned());
            pages::setting_row(ui, "Plex Media Server", Some(&plex_sub), |ui| {
                if plex_sess.is_some() {
                    if widgets::pill(ui, "Sign out", None, false).clicked() {
                        crate::rechord_servers::delete_plex_session(app.backend.data_dir());
                        app.rechord.plex_tracks.clear();
                        app.rechord.plex_loaded = false;
                        app.toast("Plex signed out.".to_owned());
                    }
                } else if app.rechord.plex_busy {
                    ui.spinner();
                } else if widgets::pill(ui, "Sign in", None, true).clicked() {
                    app.rechord.plex_busy = true;
                    app.rechord.plex_notice.clear();
                    let http = app.backend.http();
                    let prof = app.backend.data_dir().join("login-profiles").join("plex");
                    let slot = app.rechord.plex_login_rx.clone();
                    let ctx = ui.ctx().clone();
                    app.backend.spawn(async move {
                        match crate::rechord_servers::plex_start_pin(&http).await {
                            Ok(pin) => {
                                let http_poll = http.clone();
                                let slot_c = slot.clone();
                                let ctx_c = ctx.clone();
                                crate::login::spawn_plex_pin(http_poll, prof, pin.auth_url, pin.id, pin.code, move |outcome| {
                                    *slot_c.lock().unwrap() = Some(outcome);
                                    ctx_c.request_repaint();
                                });
                            }
                            Err(e) => {
                                *slot.lock().unwrap() = Some(crate::login::Outcome::Failed(e));
                                ctx.request_repaint();
                            }
                        }
                    });
                }
            });
            // Plex uses official first-party OAuth PIN sign-in only (manual X-Plex-Token bypass removed).
        },
    );
}

/// Renders the Jellyfin or Plex track library browser directly inside Library!
pub fn server_library_body(app: &mut App, ui: &mut Ui, is_jellyfin: bool) {
    let jf_res = app.rechord.jf_tracks_rx.lock().unwrap().take();
    if let Some(res) = jf_res {
        app.rechord.jf_lib_busy = false;
        app.rechord.jf_loaded = true;
        match res {
            Ok(v) => {
                app.rechord.jf_tracks = v;
                app.rechord.jf_notice.clear();
            }
            Err(e) => {
                app.rechord.jf_notice = e.clone();
                app.toast(format!("Jellyfin library error: {e}"));
            }
        }
    }
    let plex_res = app.rechord.plex_tracks_rx.lock().unwrap().take();
    if let Some(res) = plex_res {
        app.rechord.plex_lib_busy = false;
        app.rechord.plex_loaded = true;
        match res {
            Ok(v) => {
                app.rechord.plex_tracks = v;
                app.rechord.plex_notice.clear();
            }
            Err(e) => {
                app.rechord.plex_notice = e.clone();
                app.toast(format!("Plex library error: {e}"));
            }
        }
    }

    let name = if is_jellyfin { "Jellyfin" } else { "Plex" };
    let connected = if is_jellyfin {
        crate::rechord_servers::load_jellyfin_session(app.backend.data_dir()).is_some()
    } else {
        crate::rechord_servers::load_plex_session(app.backend.data_dir()).is_some()
    };

    if !connected {
        ui.label(RichText::new(format!("{name} is not connected yet.")).font(theme::semibold(15.0)).color(theme::text()));
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Connect your {name} server under Settings › Music sources to browse and stream your personal music library.")).color(theme::text_dim()));
        ui.add_space(10.0);
        if widgets::pill(ui, &format!("Configure {name} in Settings"), Some(theme::icon::SETTINGS), true).clicked() {
            app.settings_open = true;
            pages::settings_open(app, pages::SettingsTab::Sources);
        }
        return;
    }

    let need_load = if is_jellyfin {
        !app.rechord.jf_loaded && !app.rechord.jf_lib_busy
    } else {
        !app.rechord.plex_loaded && !app.rechord.plex_lib_busy
    };
    if need_load {
        trigger_server_library_refresh(app, ui.ctx(), is_jellyfin);
    }

    let busy = if is_jellyfin { app.rechord.jf_lib_busy } else { app.rechord.plex_lib_busy };
    let count = if is_jellyfin { app.rechord.jf_tracks.len() } else { app.rechord.plex_tracks.len() };
    let err_note = if is_jellyfin { app.rechord.jf_notice.clone() } else { app.rechord.plex_notice.clone() };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(RichText::new(format!("{name} Library ({count} tracks)")).font(theme::bold(16.0)).color(theme::text()));
        if busy {
            ui.spinner();
        } else if widgets::pill(ui, "Refresh", None, false).clicked() {
            trigger_server_library_refresh(app, ui.ctx(), is_jellyfin);
        }
    });
    ui.add_space(8.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new("Filter:").color(theme::text_dim()));
        ui.add(egui::TextEdit::singleline(&mut app.rechord.server_filter).hint_text("Filter tracks, artists, albums…").desired_width(280.0));
    });
    ui.add_space(8.0);

    let fl = app.rechord.server_filter.trim().to_ascii_lowercase();
    let list: Vec<crate::rechord_servers::ServerTrack> = if is_jellyfin { &app.rechord.jf_tracks } else { &app.rechord.plex_tracks }
        .iter()
        .filter(|st| {
            fl.is_empty()
                || st.track.title.to_ascii_lowercase().contains(&fl)
                || st.track.artist_line().to_ascii_lowercase().contains(&fl)
                || st.track.album.as_ref().is_some_and(|a| a.name.to_ascii_lowercase().contains(&fl))
        })
        .cloned()
        .collect();
    if list.is_empty() && !busy && !err_note.is_empty() {
        ui.label(RichText::new(format!("Could not load {name} library: {err_note}")).color(Color32::from_rgb(245, 118, 108)));
        ui.add_space(6.0);
        if widgets::pill(ui, "Retry", None, true).clicked() {
            trigger_server_library_refresh(app, ui.ctx(), is_jellyfin);
        }
        return;
    }
    render_server_track_rows(app, ui, &list);
}

fn trigger_server_library_refresh(app: &mut App, ctx: &egui::Context, is_jellyfin: bool) {
    let http = app.backend.http();
    let data_dir = app.backend.data_dir().to_path_buf();
    let ctx_c = ctx.clone();
    if is_jellyfin {
        app.rechord.jf_lib_busy = true;
        let slot = app.rechord.jf_tracks_rx.clone();
        app.backend.spawn(async move {
            let res = match crate::rechord_servers::load_jellyfin_session(&data_dir) {
                Some(s) => crate::rechord_servers::jellyfin_list_tracks(&http, &s, None).await,
                None => Err("Jellyfin not connected.".into()),
            };
            *slot.lock().unwrap() = Some(res);
            ctx_c.request_repaint();
        });
    } else {
        app.rechord.plex_lib_busy = true;
        let slot = app.rechord.plex_tracks_rx.clone();
        app.backend.spawn(async move {
            let res = match crate::rechord_servers::load_plex_session(&data_dir) {
                Some(s) => crate::rechord_servers::plex_list_tracks(&http, &s, None).await,
                None => Err("Plex not connected.".into()),
            };
            *slot.lock().unwrap() = Some(res);
            ctx_c.request_repaint();
        });
    }
}

/// Renders Jellyfin & Plex Search tab results inside `pages::search()`.
pub fn server_search_body(app: &mut App, ui: &mut Ui, query: &str) {
    let srv_res = app.rechord.server_search_rx.lock().unwrap().take();
    if let Some((sq, items)) = srv_res {
        app.rechord.server_search_busy = false;
        app.rechord.server_search_last_q = sq;
        app.rechord.server_search_results = items;
    }
    let jf = crate::rechord_servers::load_jellyfin_session(app.backend.data_dir());
    let pl = crate::rechord_servers::load_plex_session(app.backend.data_dir());
    if jf.is_none() && pl.is_none() {
        ui.add_space(12.0);
        ui.label(RichText::new("Connect Jellyfin or Plex under Settings › Music sources to search your personal media servers.").color(theme::text_dim()));
        return;
    }
    if app.rechord.server_search_last_q != query && !app.rechord.server_search_busy {
        app.rechord.server_search_busy = true;
        app.rechord.server_search_last_q = query.to_owned();
        let http = app.backend.http();
        let q_owned = query.to_owned();
        let slot = app.rechord.server_search_rx.clone();
        let ctx = ui.ctx().clone();
        app.backend.spawn(async move {
            let mut all = Vec::new();
            if let Some(s) = jf
                && let Ok(v) = crate::rechord_servers::jellyfin_list_tracks(&http, &s, Some(&q_owned)).await
            {
                all.extend(v);
            }
            if let Some(s) = pl
                && let Ok(v) = crate::rechord_servers::plex_list_tracks(&http, &s, Some(&q_owned)).await
            {
                all.extend(v);
            }
            *slot.lock().unwrap() = Some((q_owned, all));
            ctx.request_repaint();
        });
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Media Servers ({} matches)", app.rechord.server_search_results.len())).font(theme::bold(16.0)).color(theme::text()));
        if app.rechord.server_search_busy {
            ui.add_space(8.0);
            ui.spinner();
        }
    });
    ui.add_space(8.0);
    let results = app.rechord.server_search_results.clone();
    render_server_track_rows(app, ui, &results);
}

fn render_server_track_rows(app: &mut App, ui: &mut Ui, list: &[crate::rechord_servers::ServerTrack]) {
    if list.is_empty() {
        ui.label(RichText::new("No matching tracks found.").color(theme::text_dim()));
        return;
    }
    let row_h = 55.0f32;
    let avail = ui.available_rect_before_wrap();
    let list_h = avail.height().max(320.0);
    let sa = egui::ScrollArea::vertical()
        .id_salt(("rechord-server-tracks-virt", list.len()))
        .max_height(list_h)
        .auto_shrink([false, false]);
    ui.spacing_mut().item_spacing.y = 0.0;
    sa.show_rows(ui, row_h, list.len(), |ui, row_range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for idx in row_range {
            let st = &list[idx];
            let (outer, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            let rect = Rect::from_min_size(outer.min, vec2(outer.width(), row_h - 3.0));
            ui.painter().rect_filled(rect, CornerRadius::same(8), if resp.hovered() { theme::glass(0.11) } else { theme::glass(0.03) });
            let art = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(40.0, 40.0));
            widgets::paint_cover(ui, art, &st.track.thumbs, 6.0, 1.0);
            let text_max_w = (rect.width() - 180.0).max(80.0);
            widgets::text_at(ui, pos2(art.right() + 12.0, rect.top() + 10.0), &st.track.title, theme::semibold(13.5), theme::text(), text_max_w);
            let src_tag = if st.track.id.starts_with(crate::rechord_servers::JELLYFIN_PREFIX) { "Jellyfin" } else { "Plex" };
            let sub = format!("{} · {} · {}", st.track.artist_line(), src_tag, st.codec);
            widgets::text_at(ui, pos2(art.right() + 12.0, rect.top() + 29.0), &sub, theme::regular(11.5), theme::text_dim(), text_max_w);
            let stkr = crate::rechord_phase1::classify_format_sticker(&st.codec, st.sample_rate_hz, st.bit_depth);
            paint_format_sticker(ui, Rect::from_center_size(pos2(rect.right() - 82.0, rect.center().y), vec2(36.0, 24.0)), stkr);
            if let Some(d) = st.track.duration {
                ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, format!("{}:{:02}", d / 60, d % 60), theme::regular(12.0), theme::text_dim());
            }
            glass::popup(widgets::right_click_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| {
                widgets::song_menu(ui, &st.track, None, false, None, None, &mut app.actions);
            });
            let srv_declined = crate::local::is_dsd_declined(&st.track.id);
            if srv_declined {
                ui.painter().rect_filled(rect, CornerRadius::same(8), theme::shade(0.58));
            } else if resp.clicked() {
                let all_tracks: Vec<Track> = list.iter().map(|s| s.track.clone()).collect();
                app.actions.push(Action::Play(all_tracks, idx));
            }
        }
    });
}

/// Parametric EQ UI rendered inside Settings › Playback › Equalizer (preserves BitChord's 10-band EQ!).
pub fn parametric_eq_settings_inner(app: &mut App, ui: &mut Ui) {
    pages::divider(ui);
    pages::setting_row(
        ui,
        "Parametric EQ (64-bit Peace / AutoEQ)",
        Some("Run arbitrary peaking/shelf/pass biquad bands in 64-bit floating-point precision alongside or instead of the 10-band graphic EQ. Automatically bypassed in Bit-Perfect mode."),
        |ui| {
            if pages::toggle(ui, &mut app.rechord.peq_cfg.enabled, "Parametric EQ").changed() {
                app.rechord.peq_mode = app.rechord.peq_cfg.enabled;
                app.audio.set_parametric_eq(app.rechord.peq_cfg.clone());
            }
        },
    );
    if !app.rechord.peq_cfg.enabled {
        return;
    }
    ui.add_space(6.0);
    let mut dirty = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Preamp (dB):");
        if ui.add(egui::Slider::new(&mut app.rechord.peq_cfg.preamp_db, -18.0..=12.0)).changed() {
            dirty = true;
        }
        if ui.checkbox(&mut app.rechord.peq_cfg.intersample_headroom_3db, "-3 dB headroom").changed() {
            dirty = true;
        }
        if widgets::pill(ui, "+ Band", None, false).clicked() {
            app.rechord.peq_cfg.bands.push(ParametricEqBand {
                enabled: true,
                filter: ParametricFilterType::Peaking,
                frequency_hz: 1000.0,
                gain_db: 0.0,
                q: 1.41,
            });
            dirty = true;
        }
        if widgets::pill(ui, "Import Peace .txt", None, false).clicked()
            && let Some(p) = rfd::FileDialog::new().add_filter("Peace / APO EQ", &["txt"]).pick_file()
            && let Ok(txt) = std::fs::read_to_string(&p)
        {
            let parsed = parse_peace_eq_lines(&txt);
            if !parsed.is_empty() {
                app.rechord.peq_cfg.bands = parsed;
                dirty = true;
                app.toast(format!("Imported {} Parametric EQ bands.", app.rechord.peq_cfg.bands.len()));
            }
        }
    });
    let mut remove_idx = None;
    for (idx, b) in app.rechord.peq_cfg.bands.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if ui.checkbox(&mut b.enabled, format!("#{}", idx + 1)).changed() {
                dirty = true;
            }
            if ui.add(egui::DragValue::new(&mut b.frequency_hz).range(20.0..=20000.0).speed(5.0).suffix(" Hz")).changed() {
                dirty = true;
            }
            if ui.add(egui::DragValue::new(&mut b.gain_db).range(-18.0..=18.0).speed(0.1).suffix(" dB")).changed() {
                dirty = true;
            }
            if ui.add(egui::DragValue::new(&mut b.q).range(0.1..=12.0).speed(0.05).prefix("Q ")).changed() {
                dirty = true;
            }
            if ui.small_button("×").clicked() {
                remove_idx = Some(idx);
            }
        });
    }
    if let Some(i) = remove_idx {
        app.rechord.peq_cfg.bands.remove(i);
        dirty = true;
    }
    if dirty {
        app.audio.set_parametric_eq(app.rechord.peq_cfg.clone());
    }
}


/// Computes the live 5-tier Android 1.32.5 ReChord Audio Fidelity assessment for the active playback chain.
pub fn assess_current_fidelity(app: &App) -> crate::rechord_fidelity::FidelityAssessment {
    use crate::rechord_fidelity::{FidelityInputs, assess};

    let live = app.audio.active_output();
    let stats = app.stream_stats.as_ref().filter(|(g, _)| *g == app.generation).map(|(_, s)| s);
    let local_meta = app.current().and_then(|t| crate::local::meta_for(&t.id));
    let is_dsd = local_meta.as_ref().is_some_and(|m| matches!(m.format_ext.as_str(), "DSF" | "DFF" | "DSD"));
    let src_rate = stats
        .map(|s| s.sample_rate)
        .filter(|&r| r > 0)
        .or_else(|| local_meta.as_ref().map(|m| m.sample_rate).filter(|&r| r > 0));
    let src_bits = stats
        .and_then(|s| s.bit_depth)
        .or_else(|| local_meta.as_ref().and_then(|m| m.bit_depth.map(u32::from)));
    let out_rate = (live.sample_rate > 0).then_some(live.sample_rate);
    let out_bits = crate::rechord_fidelity::parse_bits_from_format_label(&live.format_label);

    let eq_active = app.eq_on && app.eq_gains.iter().any(|g| g.abs() > 0.05);
    let peq_active = app.rechord.peq_cfg.enabled && app.rechord.peq_cfg.bands.iter().any(|b| b.enabled);
    let norm_active = app.normalize != crate::audio::Normalize::Off;
    let tempo_active = app.tempo_on && (app.speed - 1.0).abs() > 0.01;
    let reverb_active = app.reverb > 0;
    let vol_now = super::shell::volume_now(app);

    let inputs = FidelityInputs {
        output_mode: live.mode,
        device_name: if live.device_name.is_empty() {
            app.destination_name.clone()
        } else {
            live.device_name.clone()
        },
        remote: live.remote || app.destination.is_remote(),
        bit_perfect_requested: app.bit_perfect,
        bit_perfect_active: app.audio.status.bit_perfect() || live.bit_perfect,
        bit_perfect_block: live.bit_perfect_block.clone(),
        fallback_reason: live.fallback_reason.clone(),
        lock_volume_100: app.lock_volume,
        volume_01: vol_now,
        source_rate_hz: src_rate,
        output_rate_hz: out_rate,
        source_bits: src_bits,
        output_bits: out_bits,
        is_dsd,
        dsd_mode: app.rechord.dsd_mode,
        transport: live.transport,
        eq_active,
        peq_active,
        normalize_active: norm_active,
        tempo_active,
        reverb_active,
        format_label: live.format_label.clone(),
    };
    assess(&inputs)
}

fn paint_fidelity_ring(p: &egui::Painter, center: Pos2, radius: f32, score: u32, ring_col: Color32) {
    let start_deg = 135.0_f32;
    let sweep_deg = 270.0_f32;
    let steps = 48usize;
    let stroke_w = (radius * 0.14).clamp(4.0, 7.0);

    let mut bg_pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = (start_deg + sweep_deg * (i as f32 / steps as f32)).to_radians();
        bg_pts.push(center + vec2(a.cos(), a.sin()) * radius);
    }
    p.add(egui::Shape::line(bg_pts, Stroke::new(stroke_w, Color32::from_white_alpha(28))));

    let frac = (score.min(100) as f32) / 100.0;
    let active_steps = ((steps as f32 * frac).round() as usize).max(1);
    let mut fg_pts = Vec::with_capacity(active_steps + 1);
    for i in 0..=active_steps {
        let a = (start_deg + sweep_deg * frac * (i as f32 / active_steps as f32)).to_radians();
        fg_pts.push(center + vec2(a.cos(), a.sin()) * radius);
    }
    p.add(egui::Shape::line(fg_pts, Stroke::new(stroke_w, ring_col)));

    p.text(
        pos2(center.x, center.y - 5.0),
        Align2::CENTER_CENTER,
        score.to_string(),
        theme::bold((radius * 0.62).clamp(18.0, 26.0)),
        Color32::WHITE,
    );
    p.text(
        pos2(center.x, center.y + radius * 0.36),
        Align2::CENTER_CENTER,
        "/ 100",
        theme::regular((radius * 0.28).clamp(9.5, 12.0)),
        theme::text_dim(),
    );
}

fn show_audio_pipeline_modal(app: &mut App, ctx: &egui::Context) {
    if !app.rechord.show_audio_pipeline {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.rechord.show_audio_pipeline = false;
        return;
    }

    let assess = assess_current_fidelity(app);
    let ring_col = assess.tier.ring_color();
    let live = app.audio.active_output();
    let stats = app.stream_stats.as_ref().filter(|(g, _)| *g == app.generation).map(|(_, s)| s.clone());
    let cur_track = app.current().cloned();
    let local_meta = cur_track.as_ref().and_then(|t| crate::local::meta_for(&t.id));

    let source_name = cur_track
        .as_ref()
        .map(|t| {
            if crate::local::is_local(&t.id) {
                "Playing from Local Music"
            } else if t.id.starts_with("addon:qobuz:") {
                "Playing from Qobuz"
            } else if t.id.starts_with("addon:tidal:") {
                "Playing from TIDAL"
            } else if t.id.starts_with("addon:deezer:") {
                "Playing from Deezer"
            } else if t.id.starts_with(crate::rechord_servers::JELLYFIN_PREFIX) {
                "Playing from Jellyfin"
            } else if t.id.starts_with(crate::rechord_servers::PLEX_PREFIX) {
                "Playing from Plex"
            } else {
                "Playing from YouTube Music"
            }
        })
        .unwrap_or("No active track");

    let fmt_str = stats
        .as_ref()
        .map(|s| s.codec.clone())
        .or_else(|| local_meta.as_ref().map(|m| m.format_ext.clone()))
        .unwrap_or_else(|| "—".to_owned());
    let src_bits = stats
        .as_ref()
        .and_then(|s| s.bit_depth)
        .or_else(|| local_meta.as_ref().and_then(|m| m.bit_depth.map(u32::from)));
    let src_rate = stats
        .as_ref()
        .map(|s| s.sample_rate)
        .filter(|&r| r > 0)
        .or_else(|| local_meta.as_ref().map(|m| m.sample_rate).filter(|&r| r > 0))
        .unwrap_or(0);
    let channels = stats.as_ref().map(|s| s.channels).filter(|&c| c > 0).unwrap_or(live.channels.max(2));
    let ch_label = match channels {
        1 => "Mono".to_owned(),
        2 => "Stereo".to_owned(),
        n => format!("{n} ch"),
    };
    let is_dsd_track = local_meta.as_ref().is_some_and(|m| matches!(m.format_ext.as_str(), "DSF" | "DFF" | "DSD"))
        || live.transport.is_raw_dsd()
        || live.transport == crate::audio::AudioTransport::DsdPcmFir;
    let true_src_rate = if is_dsd_track && live.source_dsd_bit_rate > 0 {
        live.source_dsd_bit_rate
    } else if is_dsd_track && let Some(m) = &local_meta && m.sample_rate > 0 {
        m.sample_rate
    } else {
        src_rate
    };
    let true_src_bits = if is_dsd_track { Some(1) } else { src_bits };
    let data_rate_label = if is_dsd_track { "DSD Bitstream Rate" } else { "PCM Data Rate" };
    let pcm_kbps = if let Some(b) = true_src_bits
        && true_src_rate > 0
    {
        format!("{} kbps", (true_src_rate as u64 * b as u64 * channels as u64) / 1000)
    } else if let Some(br) = stats.as_ref().and_then(|s| s.bitrate_kbps) {
        format!("{br} kbps")
    } else {
        "—".to_owned()
    };

    let area_id = egui::Id::new("rechord_audio_pipeline_fg");
    ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
    let mut close = false;
    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::ZERO)
        .constrain(false)
        .show(ctx, |ui| {
            let screen = ctx.viewport_rect();
            let card_w = 480.0_f32.min(screen.width() - 32.0);
            let card_h = 640.0_f32.min(screen.height() - 40.0);
            let card_rect = Rect::from_center_size(screen.center(), vec2(card_w, card_h));
            let scrim = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(168));
            if scrim.clicked() && scrim.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p)) {
                close = true;
                return;
            }
            ui.painter().rect_filled(card_rect, CornerRadius::same(22), Color32::from_rgba_unmultiplied(22, 25, 34, 250));
            ui.painter().rect_stroke(card_rect, CornerRadius::same(22), Stroke::new(1.1, Color32::from_white_alpha(46)), egui::StrokeKind::Inside);

            let inner = card_rect.shrink(22.0);
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));

            cui.vertical_centered(|ui| {
                ui.label(RichText::new("Audio Pipeline").font(theme::semibold(21.0)).color(Color32::WHITE));
                ui.add_space(2.0);
                ui.label(RichText::new("Live signal path, decoder to output").font(theme::regular(12.5)).color(theme::text_dim()));
            });
            cui.add_space(14.0);

            let (fcard_r, _) = cui.allocate_exact_size(vec2(cui.available_width(), 126.0), Sense::hover());
            cui.painter().rect_filled(fcard_r, CornerRadius::same(16), Color32::from_rgba_unmultiplied(32, 36, 48, 220));
            cui.painter().rect_stroke(fcard_r, CornerRadius::same(16), Stroke::new(1.0, Color32::from_white_alpha(32)), egui::StrokeKind::Inside);

            let ring_c = pos2(fcard_r.left() + 56.0, fcard_r.top() + 54.0);
            paint_fidelity_ring(cui.painter(), ring_c, 36.0, assess.score, ring_col);

            let tx = fcard_r.left() + 114.0;
            cui.painter().text(pos2(tx, fcard_r.top() + 16.0), Align2::LEFT_TOP, "FIDELITY", theme::semibold(10.5), theme::text_dim());
            cui.painter().text(pos2(tx, fcard_r.top() + 33.0), Align2::LEFT_TOP, assess.grade, theme::semibold(19.0), Color32::WHITE);

            let bg_g = widgets::galley(&cui, &assess.badge, theme::semibold(11.5), ring_col, 240.0);
            let pill_r = Rect::from_min_size(pos2(tx, fcard_r.top() + 62.0), vec2(bg_g.size().x + 20.0, 22.0));
            cui.painter().rect_filled(pill_r, CornerRadius::same(11), assess.tier.badge_bg());
            cui.painter().rect_stroke(pill_r, CornerRadius::same(11), Stroke::new(1.0, theme::with_alpha(ring_col, 0.55)), egui::StrokeKind::Inside);
            cui.painter().galley(pos2(pill_r.left() + 10.0, pill_r.center().y - bg_g.size().y * 0.5), bg_g, ring_col);

            widgets::text_at(
                &cui,
                pos2(fcard_r.left() + 16.0, fcard_r.bottom() - 24.0),
                &assess.detail,
                theme::regular(11.5),
                theme::with_alpha(Color32::WHITE, 0.78),
                fcard_r.width() - 32.0,
            );

            cui.add_space(12.0);

            let scroll_h = (cui.available_height() - 48.0).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("rechord-pipeline-scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(&mut cui, |ui| {
                    let draw_stage = |ui: &mut Ui, heading: &str, dot_col: Color32, rows: &[(&str, String)]| {
                        let start_y = ui.cursor().top();
                        let line_x = ui.cursor().left() + 12.0;
                        ui.horizontal(|ui| {
                            let (dr, _) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::hover());
                            ui.painter().circle_stroke(dr.center(), 8.0, Stroke::new(1.8, dot_col));
                            ui.painter().circle_filled(dr.center(), 3.8, dot_col);
                            ui.add_space(4.0);
                            ui.label(RichText::new(heading).font(theme::semibold(11.0)).color(theme::text_dim()));
                        });
                        ui.indent(egui::Id::new(("pipe-stage", heading)), |ui| {
                            for (k, v) in rows {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(format!("{k}:")).font(theme::semibold(12.5)).color(Color32::from_white_alpha(232)));
                                    ui.label(RichText::new(v).font(theme::regular(12.5)).color(theme::text_dim()));
                                });
                            }
                            ui.add_space(8.0);
                        });
                        let end_y = ui.cursor().top();
                        ui.painter().line_segment(
                            [pos2(line_x, start_y + 20.0), pos2(line_x, end_y - 2.0)],
                            Stroke::new(1.4, Color32::from_white_alpha(28)),
                        );
                    };

                    let rate_display = if is_dsd_track && true_src_rate >= 1_000_000 {
                        let mhz = true_src_rate as f64 / 1_000_000.0;
                        match crate::audio::dsd::DsdRate::from_bit_rate(true_src_rate) {
                            Some(dr) => format!("{} ({mhz:.4} MHz)", dr.label()),
                            None => format!("{mhz:.4} MHz"),
                        }
                    } else {
                        crate::rechord_fidelity::format_rate_short(true_src_rate)
                    };
                    draw_stage(
                        ui,
                        "TRACK INFO",
                        Color32::from_white_alpha(225),
                        &[
                            ("Source", source_name.to_owned()),
                            ("Format", fmt_str.clone()),
                            ("Bit Depth", true_src_bits.map(|b| format!("{b}-bit")).unwrap_or_else(|| "—".into())),
                            ("Sample Rate", rate_display),
                            (data_rate_label, pcm_kbps.clone()),
                            ("Channels", ch_label.clone()),
                        ],
                    );

                    let (dec_name, dec_fmt) = match live.transport {
                        crate::audio::AudioTransport::WasapiDop => (
                            "Direct Bitstream Pass-Through (Hardware DAC Decoded)".to_owned(),
                            format!("DoP v1.1 ({}) · Zero PCM Conversion", crate::rechord_fidelity::format_rate_short(live.sample_rate)),
                        ),
                        crate::audio::AudioTransport::AsioNativeDsd => (
                            "Direct Bitstream Pass-Through (Hardware DAC Decoded)".to_owned(),
                            "Native ASIO 1-bit DSD · Zero PCM Conversion".to_owned(),
                        ),
                        crate::audio::AudioTransport::AsioDop => (
                            "Direct Bitstream Pass-Through (Hardware DAC Decoded)".to_owned(),
                            format!("ASIO DoP v1.1 ({}) · Zero PCM Conversion", crate::rechord_fidelity::format_rate_short(live.sample_rate)),
                        ),
                        crate::audio::AudioTransport::DsdPcmFir => (
                            "Streaming DSD→PCM Polyphase FIR Decimator (User Approved)".to_owned(),
                            format!("32-bit Float PCM @ {} ({} kHz LPF)", crate::rechord_fidelity::format_rate_short(live.sample_rate), app.rechord.dsd_lpf_khz),
                        ),
                        crate::audio::AudioTransport::Pcm => {
                            if is_dsd_track {
                                (
                                    "Hardware DSD Transport (Awaiting Output)".to_owned(),
                                    "1-bit DSD".to_owned(),
                                )
                            } else {
                                (
                                    format!("Symphonia ({fmt_str})"),
                                    true_src_bits.map(|b| format!("{b}-bit PCM")).unwrap_or_else(|| "32-bit Float PCM".to_owned()),
                                )
                            }
                        }
                    };
                    draw_stage(
                        ui,
                        "DECODER",
                        Color32::from_white_alpha(225),
                        &[("Decoder Name", dec_name), ("Format", dec_fmt)],
                    );

                    let dsp_mode = if assess.dsp_bypassed {
                        "Bypassed (100% Bit-Perfect Pass-Through)".to_owned()
                    } else if assess.active_effects.is_empty() {
                        "Flat / Effects Off".to_owned()
                    } else {
                        assess.active_effects.join(", ")
                    };
                    let headroom = if app.rechord.peq_cfg.enabled && !assess.dsp_bypassed {
                        let hr = if app.rechord.peq_cfg.intersample_headroom_3db { -3.0 } else { 0.0 };
                        format!("{:+.1} dB", app.rechord.peq_cfg.preamp_db + hr)
                    } else {
                        "+0.0 dB".to_owned()
                    };
                    let dsp_col = if assess.dsp_bypassed || assess.active_effects.is_empty() {
                        ring_col
                    } else {
                        crate::rechord_fidelity::FidelityRingTier::Amber.ring_color()
                    };
                    draw_stage(
                        ui,
                        "PARAMETRIC EQ & DSP",
                        dsp_col,
                        &[("Mode", dsp_mode), ("Headroom", headroom)],
                    );

                    let out_dev = if live.device_name.is_empty() {
                        if app.destination_name.is_empty() { "System Default".to_owned() } else { app.destination_name.clone() }
                    } else {
                        live.device_name.clone()
                    };
                    let out_fmt = if live.sample_rate > 0 {
                        format!(
                            "{} · {}",
                            crate::rechord_fidelity::format_rate_short(live.sample_rate),
                            if live.format_label.is_empty() { "PCM" } else { &live.format_label }
                        )
                    } else {
                        "Opens on playback".to_owned()
                    };
                    let vol_txt = if app.lock_volume && live.mode.is_exclusive() {
                        "Locked at 100% (0 dB Unity Gain)".to_owned()
                    } else {
                        format!("{}%", (super::shell::volume_now(app) * 100.0).round() as u32)
                    };
                    let mut out_rows = vec![
                        ("Transport", live.mode.label().to_owned()),
                        ("Device", out_dev),
                        ("Hardware Format", out_fmt),
                        ("Volume", vol_txt),
                    ];
                    if !assess.deductions.is_empty() {
                        let ded = assess
                            .deductions
                            .iter()
                            .map(|d| format!("{} (-{})", d.label, d.points))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        out_rows.push(("Deductions", ded));
                    }
                    draw_stage(ui, "AUDIO OUTPUT", ring_col, &out_rows);
                });

            cui.add_space(10.0);
            cui.vertical_centered(|ui| {
                if widgets::pill(ui, "Done", None, false).clicked() {
                    close = true;
                }
            });
        });
    if close {
        app.rechord.show_audio_pipeline = false;
    }
}


/// Builds a concise, secret-free runtime summary for the diagnostic log export bundle.
pub fn build_diagnostics_summary(app: &App) -> String {
    use std::fmt::Write as FmtWrite;
    let mut s = String::new();
    let live = app.audio.active_output();
    let fid = assess_current_fidelity(app);
    let _ = writeln!(s, "Audio Output Mode: {:?}", live.mode);
    let _ = writeln!(s, "Audio Device: {}", if live.device_name.is_empty() { "System Default" } else { &live.device_name });
    let _ = writeln!(s, "Audio Format: {} Hz · {} ch · {}", live.sample_rate, live.channels, live.format_label);
    let _ = writeln!(s, "Audio Fidelity: {}/100 ({}) [{}] — {}", fid.score, fid.grade, fid.badge, fid.detail);
    if let Some(fb) = &live.fallback_reason {
        let _ = writeln!(s, "Shared Fallback Reason: {fb}");
    }
    let _ = writeln!(s, "Active Player Face: {} (Photorealistic: {})", app.rechord.active_face.label(), app.rechord.face_config.enabled);
    let _ = writeln!(s, "Lyrics: Simplified={} · Romanization={} · Translation={}", app.rechord.karaoke_stage_mode, app.show_roman, app.show_trans);
    let _ = writeln!(s, "DSD: {:?} · LPF={} kHz · Gain=+{} dB", app.rechord.dsd_mode, app.rechord.dsd_lpf_khz, app.rechord.dsd_gain_db);
    let _ = writeln!(s, "Parametric EQ: enabled={} · bands={}", app.rechord.peq_cfg.enabled, app.rechord.peq_cfg.bands.len());
    let data_dir = app.backend.data_dir();
    let _ = writeln!(s, "Media Servers: Jellyfin={} · Plex={}",
        crate::rechord_servers::load_jellyfin_session(data_dir).is_some(),
        crate::rechord_servers::load_plex_session(data_dir).is_some(),
    );
    let _ = writeln!(s, "Native Add-ons: Qobuz={} · TIDAL={} · Deezer={}", app.rechord.qobuz_enabled, app.rechord.tidal_enabled, app.rechord.deezer_enabled);
    for bin in ["ffmpeg", "ffprobe", "yt-dlp"] {
        let status = resolve_bundled_tool(bin, data_dir).map(|p| p.display().to_string()).unwrap_or_else(|| "Missing".into());
        let _ = writeln!(s, "Tool {bin}: {status}");
    }
    s
}
