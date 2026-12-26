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

use crate::model::{Link, Track};
use crate::rechord_phase1::{AudioFormatSticker, LocalLibrarySection, PhotorealisticFaceConfig, PlaybackFace, resolve_bundled_tool, sleeve_slide_fraction};
use crate::rechord_phase2::StreamingAddonProvider;
use crate::rechord_phase3::{DsdPlaybackMode, ParametricEqBand, ParametricEqConfig, ParametricFilterType, QueueAutofillSource, parse_peace_eq_lines};
use crate::rechord_phase5::{SnippetExportRequest, build_recap_summary};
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
const TONEARM_PNG: &[u8] = include_bytes!("../../assets/quality/tonearm_flat.png");
const FLANGES_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");
const SPEAKER_PAPER_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_paper.png");
const SPEAKER_WOVEN_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_woven.png");
const SPEAKER_ALU_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_aluminum.png");

pub const VINYL_FINISH_NAMES: [&str; 16] = [
    "Plain", "Translucent", "Smoked", "Marbled",
    "Swirl", "Galaxy", "Splatter", "Color-in-Color",
    "Picture Disc", "Glow", "Metallic", "Gold",
    "Platinum", "Split", "Tri-Color", "Rainbow",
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
    pub jf_notice: String,
    pub jf_auth_rx: Arc<Mutex<Option<Result<crate::rechord_servers::JellyfinVaultSession, String>>>>,
    pub jf_login_rx: Arc<Mutex<Option<crate::login::Outcome>>>,
    pub jf_tracks: Vec<crate::rechord_servers::ServerTrack>,
    pub jf_loaded: bool,
    pub jf_tracks_rx: Arc<Mutex<Option<Result<Vec<crate::rechord_servers::ServerTrack>, String>>>>,
    pub plex_url_input: String,
    pub plex_token_input: String,
    pub plex_busy: bool,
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
            dsd_mode: DsdPlaybackMode::PcmFir,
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
            jf_notice: String::new(),
            jf_auth_rx: Arc::new(Mutex::new(None)),
            jf_login_rx: Arc::new(Mutex::new(None)),
            jf_tracks: Vec::new(),
            jf_loaded: false,
            jf_tracks_rx: Arc::new(Mutex::new(None)),
            plex_url_input: String::new(),
            plex_token_input: String::new(),
            plex_busy: false,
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

/// Renders Vinyl / Tape Reel / Speaker Now Playing face inside `drawn` rect (#2, #10, #14).
/// Returns `true` if a custom face was painted, or `false` when `PlaybackFace::Poster` should
/// fall through to BitChord 4.0.0's native cover/motion-sleeve stage.
pub fn paint_now_playing_face(
    app: &mut App,
    ui: &mut Ui,
    drawn: Rect,
    track: &Track,
    is_playing: bool,
    px: u32,
) -> bool {
    let face = app.rechord.active_face;
    if face == PlaybackFace::Poster {
        return false;
    }

    let dt = ui.input(|i| i.stable_dt).min(0.1) as f64;
    if is_playing && !app.reduce_motion {
        app.rechord.reel_angle = (app.rechord.reel_angle + dt * 1.45) % std::f64::consts::TAU;
        ui.ctx().request_repaint();
    }
    let angle = app.rechord.reel_angle as f32;
    let photo = app.rechord.face_config.enabled;
    let accent = app.accent_color();
    let p = ui.painter();

    match face {
        PlaybackFace::Poster => return false,
        PlaybackFace::Vinyl => {
            let center = drawn.center();
            let radius = drawn.width().min(drawn.height()) * 0.48;
            let disc_col = match app.rechord.vinyl_color_mode {
                0 => Color32::from_rgb(18, 18, 22),
                1 => Color32::from_rgb(
                    (accent.r() as u16 * 3 / 5).min(255) as u8,
                    (accent.g() as u16 * 3 / 5).min(255) as u8,
                    (accent.b() as u16 * 3 / 5).min(255) as u8,
                ),
                _ => {
                    let c = app.rechord.vinyl_custom_rgb;
                    Color32::from_rgb(c[0], c[1], c[2])
                }
            };
            let finish = app.rechord.face_config.vinyl_finish_index;
            let fill = match finish {
                1 => Color32::from_rgba_unmultiplied(disc_col.r(), disc_col.g(), disc_col.b(), 195),
                11 => Color32::from_rgb(198, 158, 58), // Gold
                12 => Color32::from_rgb(178, 186, 198), // Platinum
                _ => disc_col,
            };
            p.circle_filled(center, radius, fill);
            // Finish-specific surface texture accents
            if matches!(finish, 2 | 3 | 4 | 5 | 6 | 14 | 15) {
                for k in 0..6 {
                    let a = angle + k as f32 * (std::f32::consts::TAU / 6.0);
                    let pt = center + vec2(a.cos(), a.sin()) * (radius * 0.62);
                    let tint = if finish == 15 {
                        Color32::from_rgba_unmultiplied(
                            ((k * 53 + 80) % 255) as u8,
                            ((k * 97 + 120) % 255) as u8,
                            ((k * 131 + 160) % 255) as u8,
                            68,
                        )
                    } else {
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 52)
                    };
                    p.circle_filled(pt, radius * 0.28, tint);
                }
            }
            // Grooves & sheen
            for i in 1..9 {
                let rr = radius * (0.36 + i as f32 * 0.072);
                p.circle_stroke(center, rr, Stroke::new(1.0, Color32::from_white_alpha(20)));
            }
            p.circle_stroke(center, radius, Stroke::new(2.0, Color32::from_white_alpha(46)));
            // Spinning album art label (larger in Picture Disc finish #8)
            let label_r = if finish == 8 { radius * 0.88 } else { radius * 0.36 };
            widgets::paint_disc(ui, egui::Id::unique("rechord-vinyl-lbl"), center, label_r, &track.thumbs, angle, Color32::WHITE, px);
            p.circle_filled(center, radius * 0.045, Color32::from_rgb(14, 14, 18));
            p.circle_stroke(center, radius * 0.045, Stroke::new(1.2, Color32::from_white_alpha(90)));

            // Tonearm: photographic `tonearm_flat.png` when Photorealistic is ON, stylized vector otherwise
            let arm_rect = Rect::from_min_max(
                pos2(center.x + radius * 0.25, center.y - radius * 1.02),
                pos2(center.x + radius * 1.18, center.y + radius * 0.72),
            );
            if photo {
                if let Some(tex) = embedded_tex(ui.ctx(), "tonearm_flat", TONEARM_PNG) {
                    p.image(tex.id(), arm_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            } else {
                let pivot = pos2(center.x + radius * 0.88, center.y - radius * 0.76);
                let tip = if is_playing {
                    pos2(center.x + radius * 0.52, center.y + radius * 0.32)
                } else {
                    pos2(center.x + radius * 0.92, center.y + radius * 0.42)
                };
                p.circle_filled(pivot, 16.0, Color32::from_rgb(175, 182, 194));
                p.circle_filled(pivot, 7.0, Color32::from_rgb(48, 52, 60));
                p.line_segment([pivot, tip], Stroke::new(4.5, Color32::from_rgb(206, 212, 222)));
                p.rect_filled(Rect::from_center_size(tip, vec2(12.0, 20.0)), CornerRadius::same(3), Color32::from_rgb(36, 40, 48));
            }
        }
        PlaybackFace::TapeReel => {
            let deck = Rect::from_center_size(drawn.center(), vec2(drawn.width(), drawn.height() * 0.68));
            p.rect_filled(deck, CornerRadius::same(16), Color32::from_rgb(22, 24, 30));
            p.rect_stroke(deck, CornerRadius::same(16), Stroke::new(1.5, Color32::from_white_alpha(45)), egui::StrokeKind::Inside);

            if app.rechord.cassette_full_art {
                let art_r = deck.shrink(8.0);
                widgets::paint_cover_xfade_px(ui, egui::Id::unique("rechord-tape-art"), art_r, &track.thumbs, 10.0, 0.38, px);
            }
            if photo {
                if let Some(tex) = embedded_tex(ui.ctx(), "flanges_mechanism", FLANGES_PNG) {
                    p.image(tex.id(), deck.shrink(6.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(230));
                }
            }
            // Dual rotating reels
            let spool_r = deck.height() * 0.24;
            let left_c = pos2(deck.left() + deck.width() * 0.28, deck.center().y);
            let right_c = pos2(deck.left() + deck.width() * 0.72, deck.center().y);
            let tape_col = if app.rechord.cassette_brown_tape {
                Color32::from_rgb(92, 54, 34)
            } else {
                Color32::from_rgb(24, 24, 28)
            };
            for c in [left_c, right_c] {
                p.circle_filled(c, spool_r * 1.28, tape_col);
                p.circle_filled(c, spool_r * 0.72, Color32::from_rgb(220, 224, 232));
                p.circle_filled(c, spool_r * 0.24, Color32::from_rgb(20, 22, 28));
                for spoke in 0..3 {
                    let a = angle + spoke as f32 * (std::f32::consts::TAU / 3.0);
                    let end = c + vec2(a.cos(), a.sin()) * (spool_r * 0.68);
                    p.line_segment([c, end], Stroke::new(3.0, Color32::from_rgb(38, 42, 50)));
                }
            }
            // Label strip
            let lbl = Rect::from_min_max(
                pos2(deck.left() + 18.0, deck.bottom() - 34.0),
                pos2(deck.right() - 18.0, deck.bottom() - 10.0),
            );
            p.rect_filled(lbl, CornerRadius::same(6), Color32::from_rgba_unmultiplied(12, 14, 18, 185));
            p.text(
                lbl.center(),
                Align2::CENTER_CENTER,
                format!("{} · {}", track.title, if photo { "Photorealistic Tape Deck" } else { "Tape Deck" }),
                theme::semibold(11.5),
                Color32::WHITE,
            );
        }
        PlaybackFace::Speaker => {
            let pulse = if is_playing && !app.reduce_motion {
                ((angle * 4.5).sin().abs() * 0.055) + ((angle * 9.0).cos().abs() * 0.025)
            } else {
                0.0
            };
            let finish_idx = app.rechord.face_config.speaker_cone_finish_index % 3;
            let count = if app.rechord.speaker_dual_output { 2 } else { 1 };
            for i in 0..count {
                let (center, base_r) = if count == 2 {
                    let cx = if i == 0 { drawn.left() + drawn.width() * 0.27 } else { drawn.left() + drawn.width() * 0.73 };
                    (pos2(cx, drawn.center().y), drawn.width().min(drawn.height()) * 0.24)
                } else {
                    (drawn.center(), drawn.width().min(drawn.height()) * 0.46)
                };
                let r = base_r * (1.0 + pulse);
                if photo {
                    let (key, bytes) = match finish_idx {
                        1 => ("speaker_woven", SPEAKER_WOVEN_PNG),
                        2 => ("speaker_alu", SPEAKER_ALU_PNG),
                        _ => ("speaker_paper", SPEAKER_PAPER_PNG),
                    };
                    if let Some(tex) = embedded_tex(ui.ctx(), key, bytes) {
                        let srect = Rect::from_center_size(center, Vec2::splat(r * 2.0));
                        p.image(tex.id(), srect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        continue;
                    }
                }
                let cone_col = match finish_idx {
                    1 => Color32::from_rgb(56, 62, 74),
                    2 => Color32::from_rgb(142, 152, 166),
                    _ => Color32::from_rgb(38, 40, 46),
                };
                p.circle_filled(center, base_r, Color32::from_rgb(20, 22, 26));
                p.circle_stroke(center, base_r, Stroke::new(8.0, Color32::from_rgb(34, 38, 46)));
                p.circle_filled(center, r * 0.84, cone_col);
                p.circle_stroke(center, r * 0.62, Stroke::new(1.5, Color32::from_white_alpha(28)));
                p.circle_filled(center, r * 0.28, Color32::from_rgb(16, 18, 22));
                p.circle_stroke(center, r * 0.28, Stroke::new(1.5, theme::with_alpha(accent, 0.75)));
            }
        }
    }
    true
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
    ui.horizontal(|ui| {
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

            if let Some(selected) = app.rechord.local_selected_group.clone()
                && let Some(items) = groups.get(&selected)
            {
                ui.label(RichText::new(format!("{selected} ({} tracks)", items.len())).font(theme::bold(16.0)).color(theme::text()));
                ui.add_space(6.0);
                render_local_track_rows(app, ui, items, false);
                return;
            }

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
                    if resp.clicked() {
                        app.rechord.local_selected_group = Some(name);
                    }
                    ui.add_space(4.0);
                }
            }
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
    let list_h = avail.height().max(420.0);
    let list_w = (avail.width() - rail_w - if show_alpha { 6.0 } else { 0.0 }).max(240.0);
    let (stage_rect, _) = ui.allocate_exact_size(vec2(avail.width(), list_h), Sense::hover());

    // 1. Right-side v1.18 interactive vertical alphabet letter guide (`A..Z É あ 漢 한 #`)
    if show_alpha {
        let rail_r = Rect::from_min_size(pos2(stage_rect.right() - rail_w, stage_rect.top()), vec2(rail_w, list_h));
        let rail_resp = ui
            .interact(rail_r, egui::Id::new("rechord-local-alpha-rail"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let step_h = (list_h / ALPHA_BUCKETS.len() as f32).max(12.0);
        let accent = app.accent_color();
        if (rail_resp.clicked() || rail_resp.dragged())
            && let Some(ptr) = rail_resp.interact_pointer_pos()
        {
            let bidx = (((ptr.y - rail_r.top()) / step_h).floor() as usize).min(ALPHA_BUCKETS.len() - 1);
            let target_bucket = ALPHA_BUCKETS[bidx];
            app.rechord.local_active_bucket = Some(target_bucket);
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
                theme::semibold((step_h * 0.62).clamp(9.5, 12.5)),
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
            app.rechord.local_active_bucket = Some(alpha_bucket_of(&first.track.title));
        }
        for idx in row_range {
            let meta = list[idx];
            let (outer, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
            let rect = Rect::from_min_size(outer.min, vec2(outer.width(), row_h - 3.0));
            let bg = if resp.hovered() { theme::glass(0.11) } else { theme::glass(0.03) };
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

            if resp.clicked() {
                let tracks_all: Vec<Track> = list.iter().map(|e| e.track.clone()).collect();
                app.actions.push(Action::Play(tracks_all, idx));
            }

            // Full v1.18 right-click file context menu (`Edit information`, `Properties`, `See Artist`, `Go to file`)!
            glass::popup(widgets::right_click_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| {
                ui.set_min_width(196.0);
                if widgets::menu_action(ui, Some(theme::icon::SPARKLES), "Edit information") {
                    app.rechord.local_edit_modal = Some(LocalEditForm {
                        id: meta.track.id.clone(),
                        path: meta.path.clone(),
                        title: meta.track.title.clone(),
                        artist: meta.track.artist_line(),
                        album: meta.track.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
                        album_artist: meta.album_artist.clone(),
                        genre: meta.genre.clone(),
                        year: meta.year.clone(),
                    });
                    ui.close();
                }
                if widgets::menu_action(ui, Some(theme::icon::MUSIC), "Properties") {
                    app.rechord.local_props_modal = Some(meta.clone());
                    ui.close();
                }
                if widgets::menu_action(ui, Some(theme::icon::CIRCLE_USER), "See Artist") {
                    let artist = meta.track.artist_line();
                    app.rechord.local_section = LocalLibrarySection::Artists;
                    app.rechord.local_selected_group = Some(if artist.is_empty() { "Unknown Artist".into() } else { artist });
                    ui.close();
                }
                if widgets::menu_action(ui, Some(theme::icon::FOLDER_OPEN), "Go to file") {
                    crate::downloads::show_file(&meta.path);
                    ui.close();
                }
                ui.separator();
                if widgets::menu_action(ui, Some(theme::icon::SKIP_FORWARD), "Play next") {
                    app.actions.push(Action::PlayNext(meta.track.clone()));
                    ui.close();
                }
                if widgets::menu_action(ui, Some(theme::icon::LIST_PLUS), "Add to queue") {
                    app.actions.push(Action::Enqueue(meta.track.clone()));
                    ui.close();
                }
            });
        }
    });
}

/// Your Listening Experience & ReChord Recap page (#4, #13, #17).
pub fn recap_page(app: &mut App, ui: &mut Ui) {
    super::rechord_replay::your_listening_experience_page(app, ui);
}

#[allow(dead_code)]
fn _recap_page_legacy_unused(app: &mut App, ui: &mut Ui) {
    pages::page_title(ui, "Your Listening Experience");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for per in RecapPeriod::ALL {
            if widgets::pill(ui, per.label(), None, app.rechord.recap_period == per).clicked() {
                app.rechord.recap_period = per;
            }
        }
    });
    ui.add_space(14.0);

    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cutoff = app.rechord.recap_period.cutoff_epoch(now_secs);

    let stream_events: Vec<(String, String, String, u64)> = app
        .listening
        .events
        .iter()
        .filter(|e| e.at >= cutoff)
        .map(|e| (e.track.id.clone(), e.track.title.clone(), e.track.artist_line(), e.played as u64))
        .collect();
    let local_counts: Vec<(String, String, String, u64)> = crate::local::entries_meta()
        .into_iter()
        .filter(|e| e.last_played_epoch >= cutoff && e.play_count > 0)
        .map(|e| (e.track.id, e.track.title, e.album_artist, e.play_count))
        .collect();

    let summary = build_recap_summary(app.rechord.recap_period.label(), &stream_events, &local_counts);
    let mins = summary.total_listened_secs / 60;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for (title, val) in [
            ("Total Plays", summary.total_plays.to_string()),
            ("Listening Time", format!("{mins} min")),
            ("Unique Artists", summary.unique_artists.to_string()),
            ("Local Library", crate::local::tracks().len().to_string()),
        ] {
            let (r, _) = ui.allocate_exact_size(vec2(180.0, 82.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(12), theme::glass(0.08));
            ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, theme::glass(0.14)), egui::StrokeKind::Inside);
            ui.painter().text(pos2(r.left() + 14.0, r.top() + 14.0), Align2::LEFT_TOP, title, theme::regular(12.0), theme::text_dim());
            ui.painter().text(pos2(r.left() + 14.0, r.top() + 36.0), Align2::LEFT_TOP, val, theme::bold(24.0), theme::text());
        }
    });

    ui.add_space(18.0);
    ui.label(RichText::new("Top Tracks").font(theme::bold(17.0)).color(theme::text()));
    ui.add_space(8.0);
    if summary.top_tracks.is_empty() {
        ui.label(RichText::new("Play songs from Streaming or Local Music to build your ReChord Recap.").color(theme::text_dim()));
        return;
    }
    for (idx, t) in summary.top_tracks.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::same(8), if resp.hovered() { theme::glass(0.10) } else { theme::glass(0.04) });
        ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, format!("#{}", idx + 1), theme::bold(14.0), app.accent_color());
        ui.painter().text(pos2(r.left() + 50.0, r.top() + 8.0), Align2::LEFT_TOP, &t.title, theme::semibold(13.5), theme::text());
        ui.painter().text(pos2(r.left() + 50.0, r.top() + 26.0), Align2::LEFT_TOP, &t.artist, theme::regular(11.5), theme::text_dim());
        ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, format!("{} plays", t.play_count), theme::regular(12.0), theme::text_dim());
        if resp.clicked() {
            let tr = Track {
                id: t.track_id.clone(),
                title: t.title.clone(),
                artists: vec![Link { id: None, name: t.artist.clone() }],
                ..Default::default()
            };
            app.actions.push(Action::Play(vec![tr], 0));
        }
        ui.add_space(4.0);
    }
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
                app.rechord.addon_notice = format!("{} sign-in cancelled.", prov.label());
            }
            crate::login::Outcome::Failed(e) => {
                app.rechord.addon_notice = format!("{} sign-in failed: {e}", prov.label());
            }
            _ => {
                app.rechord.addon_notice = format!("{} sign-in returned no session token.", prov.label());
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

    super::rechord_faces::show_appearance_modal(app, ctx);
    super::rechord_replay::show_replay_story_modal(app, ctx);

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
                                        if line.instrumental {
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
                    let card_rect = Rect::from_center_size(screen.center(), vec2(440.0_f32.min(screen.width() - 32.0), 360.0));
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
                    cui.label(RichText::new("Edit information").font(theme::semibold(18.0)).color(Color32::WHITE));
                    cui.add_space(10.0);
                    if let Some(form) = &mut app.rechord.local_edit_modal {
                        for (lbl, val) in [
                            ("Title", &mut form.title),
                            ("Artist", &mut form.artist),
                            ("Album", &mut form.album),
                            ("Album Artist", &mut form.album_artist),
                            ("Genre", &mut form.genre),
                            ("Year", &mut form.year),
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
                crate::local::update_metadata(&f.id, f.title, f.artist, f.album, f.album_artist, f.genre, f.year);
                app.read_local();
                app.toast("Track information updated.".to_owned());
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
                            app.rechord.addon_notice = format!("{} signed out.", prov.label());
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

/// Settings › Music sources: Native WebView2 Jellyfin & Plex Media Server Sign-In (matching Qobuz/TIDAL/Deezer!).
pub fn media_servers_settings(app: &mut App, ui: &mut Ui) {
    let jf_outcome = app.rechord.jf_login_rx.lock().unwrap().take();
    if let Some(outcome) = jf_outcome {
        match outcome {
            crate::login::Outcome::Token(payload) => {
                let http = app.backend.http();
                let fallback = app.rechord.jf_url_input.clone();
                let slot = app.rechord.jf_auth_rx.clone();
                let ctx = ui.ctx().clone();
                app.backend.spawn(async move {
                    let res = crate::rechord_servers::jellyfin_bind_from_capture(&http, &payload, &fallback).await;
                    *slot.lock().unwrap() = Some(res);
                    ctx.request_repaint();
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
                let ctx = ui.ctx().clone();
                app.backend.spawn(async move {
                    let res = crate::rechord_servers::plex_discover_and_bind(&http, &token).await;
                    *slot.lock().unwrap() = Some(res);
                    ctx.request_repaint();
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
                app.rechord.plex_token_input.clear();
                app.rechord.plex_loaded = false;
                format!("Connected to Plex server {}.", sess.server_name)
            }
            Err(e) => e,
        };
        app.rechord.plex_notice = msg.clone();
        app.toast(msg);
    }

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
                    let prof = app.backend.data_dir().join("login-profiles").join("plex");
                    let slot = app.rechord.plex_login_rx.clone();
                    let ctx = ui.ctx().clone();
                    crate::login::spawn(crate::login::Site::Plex, prof, move |outcome| {
                        *slot.lock().unwrap() = Some(outcome);
                        ctx.request_repaint();
                    });
                }
            });
            if plex_sess.is_none() && !pages::filtering() {
                ui.add_space(4.0);
                egui::CollapsingHeader::new(RichText::new("Manual server URL & X-Plex-Token fallback").size(12.0).color(theme::text_dim()))
                    .id_salt("plex-manual-login")
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut app.rechord.plex_url_input).hint_text("http://192.168.1.10:32400").desired_width(210.0));
                            ui.add(egui::TextEdit::singleline(&mut app.rechord.plex_token_input).password(true).hint_text("X-Plex-Token").desired_width(180.0));
                            if !app.rechord.plex_busy && widgets::pill(ui, "Connect directly", None, false).clicked() {
                                app.rechord.plex_busy = true;
                                let http = app.backend.http();
                                let url = app.rechord.plex_url_input.clone();
                                let tok = app.rechord.plex_token_input.clone();
                                let slot = app.rechord.plex_auth_rx.clone();
                                let ctx = ui.ctx().clone();
                                app.backend.spawn(async move {
                                    let res = crate::rechord_servers::plex_connect(&http, &url, &tok).await;
                                    *slot.lock().unwrap() = Some(res);
                                    ctx.request_repaint();
                                });
                            }
                        });
                    });
                ui.add_space(6.0);
            }
        },
    );
}

/// Renders the Jellyfin or Plex track library browser directly inside Library!
pub fn server_library_body(app: &mut App, ui: &mut Ui, is_jellyfin: bool) {
    if let Some(res) = app.rechord.jf_tracks_rx.lock().unwrap().take() {
        app.rechord.jf_busy = false;
        app.rechord.jf_loaded = true;
        match res {
            Ok(v) => app.rechord.jf_tracks = v,
            Err(e) => app.rechord.jf_notice = e,
        }
    }
    if let Some(res) = app.rechord.plex_tracks_rx.lock().unwrap().take() {
        app.rechord.plex_busy = false;
        app.rechord.plex_loaded = true;
        match res {
            Ok(v) => app.rechord.plex_tracks = v,
            Err(e) => app.rechord.plex_notice = e,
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
        !app.rechord.jf_loaded && !app.rechord.jf_busy
    } else {
        !app.rechord.plex_loaded && !app.rechord.plex_busy
    };
    if need_load {
        trigger_server_library_refresh(app, ui.ctx(), is_jellyfin);
    }

    let busy = if is_jellyfin { app.rechord.jf_busy } else { app.rechord.plex_busy };
    let count = if is_jellyfin { app.rechord.jf_tracks.len() } else { app.rechord.plex_tracks.len() };
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{name} Library ({count} tracks)")).font(theme::bold(16.0)).color(theme::text()));
        if busy {
            ui.add_space(8.0);
            ui.spinner();
        } else if widgets::pill(ui, "Refresh", None, false).clicked() {
            trigger_server_library_refresh(app, ui.ctx(), is_jellyfin);
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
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
    render_server_track_rows(app, ui, &list);
}

fn trigger_server_library_refresh(app: &mut App, ctx: &egui::Context, is_jellyfin: bool) {
    let http = app.backend.http();
    let data_dir = app.backend.data_dir().to_path_buf();
    let ctx_c = ctx.clone();
    if is_jellyfin {
        app.rechord.jf_busy = true;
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
        app.rechord.plex_busy = true;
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
    if let Some((sq, items)) = app.rechord.server_search_rx.lock().unwrap().take() {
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
    let all_tracks: Vec<Track> = list.iter().map(|s| s.track.clone()).collect();
    for (idx, st) in list.iter().enumerate().take(400) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
        ui.painter().rect_filled(rect, CornerRadius::same(8), if resp.hovered() { theme::glass(0.11) } else { theme::glass(0.03) });
        let art = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(40.0, 40.0));
        widgets::paint_cover(ui, art, &st.track.thumbs, 6.0, 1.0);
        ui.painter().text(pos2(art.right() + 12.0, rect.top() + 10.0), Align2::LEFT_TOP, &st.track.title, theme::semibold(13.5), theme::text());
        let src_tag = if st.track.id.starts_with(crate::rechord_servers::JELLYFIN_PREFIX) { "Jellyfin" } else { "Plex" };
        let sub = format!("{} · {} · {}", st.track.artist_line(), src_tag, st.codec);
        ui.painter().text(pos2(art.right() + 12.0, rect.top() + 29.0), Align2::LEFT_TOP, sub, theme::regular(11.5), theme::text_dim());
        let stkr = crate::rechord_phase1::classify_format_sticker(&st.codec, st.sample_rate_hz, st.bit_depth);
        paint_format_sticker(ui, Rect::from_center_size(pos2(rect.right() - 82.0, rect.center().y), vec2(36.0, 24.0)), stkr);
        if let Some(d) = st.track.duration {
            ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, format!("{}:{:02}", d / 60, d % 60), theme::regular(12.0), theme::text_dim());
        }
        if resp.clicked() {
            app.actions.push(Action::Play(all_tracks.clone(), idx));
        }
        ui.add_space(3.0);
    }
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
