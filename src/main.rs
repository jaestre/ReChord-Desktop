#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui;
use eframe::glow;

use rechord_pc::addons::AddonRegistry;
use rechord_pc::audio::dac_detector::{
 enumerate_output_devices, AudioOutputDevice, ExclusiveTimingPreference,
};
use rechord_pc::audio::peq::SharedPeqConfig;
use rechord_pc::audio::player_controller::{PlaybackEvent, PlayerController, RepeatMode};
use rechord_pc::audio::telemetry::{OutputBackend, PeqDspMode, PipelineSnapshot};
use rechord_pc::integrations::discord_rpc::DiscordRpcManager;
use rechord_pc::integrations::listen_together::{ListenRole, ListenTogetherManager};
use rechord_pc::integrations::spotify::import_spotify_playlist;
use rechord_pc::integrations::streaming::{
 tidal_base_url, tidal_download_to, tidal_download_to_policy, tidal_search, tidal_search_interactive, TidalSearchItem,
};
use rechord_pc::integrations::youtube_music::{
 cache_track_audio_locally, download_video_mp4, fetch_image_bytes, fetch_ytm_avatar_url, fetch_recommendation_items, fetch_video_recommendation_items, fetch_ytm_home_sections, prebuffer_video_stream, resolve_video_stream_url, resolve_ytm_collection_tracks, search_youtube_music_artist_photo, search_youtube_music_songs, search_youtube_music_videos,
 YtmHomeSection, YtmSearchItem, YtmShelfLayout,
};
use rechord_pc::library::{artist_key, extract_embedded_cover_art_bytes, extract_folder_cover_art_bytes, primary_artist_name, upgrade_artwork_url, MediaKind, MediaLibrary, TrackEntry};
use rechord_pc::lyrics::{resolve_lyrics, LyricsTimingCache, SyncedLyrics};
use rechord_pc::storage::persistence::{load_config, save_config, AppConfig, data_root_dir};
use rechord_pc::storage::secure_vault::{load_vault, save_vault, SecureSecrets};
use rechord_pc::ui::addons_view::{show_addons_view, AddonsUiState};
use rechord_pc::ui::audio_output_sheet::show_audio_output_sheet;
use rechord_pc::ui::audio_pipeline_modal::show_audio_pipeline_modal;
use rechord_pc::ui::badges::{paint_source_quality, HiResBadges};
use rechord_pc::ui::bottom_bar::show_persistent_bottom_bar;
use rechord_pc::ui::glass_renderer::{GlassRenderer, GlassTier};
use rechord_pc::ui::glass_shell::{install_glass_renderer_with_backdrop, paint_circular_texture, paint_glass_card, paint_glass_circle, paint_glass_painter, paint_gradient_cover, paint_radial_wash, paint_sleeve, paint_vinyl, paint_wave_mark, truncate_to_width};
use rechord_pc::ui::explore_view::{show_explore_view, ExploreUiState};
use rechord_pc::ui::icons::{draw_icon, IconKind};
use rechord_pc::ui::library_view::{show_library_view, LibrarySection, LibraryUiState};
use rechord_pc::ui::listen_together_modal::{
 show_listen_together_modal, ListenTogetherUiState,
};
use rechord_pc::ui::overflow_menu::show_overflow_menu;
use rechord_pc::ui::peq_panel::{show_peq_full_view, PeqUiState};
use rechord_pc::ui::poster_layout::show_poster_now_playing;
use rechord_pc::ui::right_drawer::{show_fullscreen_lyrics_stage, show_lyrics_panel, show_lyrics_provider_picker_modal, show_lyrics_settings_modal, show_queue_panel, RightDrawerActions};
use rechord_pc::ui::search_view::{show_search_view, SearchUiState};
use rechord_pc::ui::settings_view::{show_settings_view, SettingsUiState};
use rechord_pc::ui::setup_view::{show_setup_page, SetupUiState};
use rechord_pc::ui::theme::{apply_rechord_theme, install_multiscript_fonts, mix_color, paint_tidal_matte_backdrop, paint_vertical_backdrop, AdaptivePalette, OBSIDIAN_BORDER, OBSIDIAN_CANVAS, OBSIDIAN_CARD, OBSIDIAN_CARD_ALT, OBSIDIAN_MEDIABAR, OBSIDIAN_RAIL, RECHORD_ORANGE};
use rechord_pc::ui::video_player_view::show_video_player_stage;
use rechord_pc::ui::vinyl_appearance_view::{show_tape_appearance_modal, show_vinyl_appearance_modal};
use rechord_pc::ui::vinyl_now_playing::{show_vinyl_now_playing, TrackDisplayMeta};
use rechord_pc::ui::speaker_appearance_view::show_speaker_appearance_modal;
use rechord_pc::ui::speaker_now_playing::show_speaker_now_playing;
use rechord_pc::ui::speaker_renderer::{SpeakerColorMode, SpeakerConeFinish, SpeakerEngine};
use rechord_pc::ui::vinyl_renderer::{
 upload_rgba_to_gl_texture, VinylColorMode, VinylEngine, VinylFinish,
};
use rechord_pc::ui::{AppTab, NavHeader, PlayerLayout};
use rechord_pc::video::VideoPlaybackEngine;

/// v1.08b nav artwork: the official crate glyph sheet extracted to
/// `glyphs/library_crate_{64,32}.png`. The side rail
/// uses the 64px UI-button glyph and the mobile tab bar the 32px toolbar glyph;
/// both carry their own alpha so the loader keeps the crate intact and tints it
/// with the active/inactive nav colour.
#[allow(dead_code)]
const LIBRARY_NAV_PNG: &[u8] = include_bytes!("../assets/icon/glyphs/library_crate_64.png");
#[allow(dead_code)]
const LIBRARY_TOOLBAR_PNG: &[u8] = include_bytes!("../assets/icon/glyphs/library_crate_32.png");
#[allow(dead_code)]
const EXPLORE_NAV_PNG: &[u8] = include_bytes!("../assets/icon/explorer.png");

fn load_window_icon() -> std::sync::Arc<egui::IconData> {
 match image::load_from_memory(include_bytes!("../assets/rechord_icon.png")) {
 Ok(img) => {
 let img = img.to_rgba8();
 let (w, h) = (img.width(), img.height());
 std::sync::Arc::new(egui::IconData {
 rgba: img.into_raw(),
 width: w,
 height: h,
 })
 }
 Err(_) => std::sync::Arc::new(egui::IconData {
 rgba: vec![0, 0, 0, 255],
 width: 1,
 height: 1,
 }),
 }
}

#[cfg(feature = "tts")]
const BUILD_TITLE: &str = "ReChord PC v1.18";
#[cfg(not(feature = "tts"))]
const BUILD_TITLE: &str = "ReChord PC v1.18";

fn install_gl_debug_guard(gl: &glow::Context) {
    use eframe::glow::HasContext;
    if std::env::var_os("RECHORD_GL_DEBUG").is_none() && !cfg!(debug_assertions) {
        return;
    }
    unsafe {
        if gl.supported_extensions().contains("GL_KHR_debug") {
            gl.enable(glow::DEBUG_OUTPUT);
            // glow 0.16's debug_message_callback needs `&mut Context`, which the
            // eframe creation context does not hand out; GL debug output stays
            // enabled for external tools (RenderDoc, apitrace) instead.
        }
    }
}

fn main() -> eframe::Result<()> {
 let options = eframe::NativeOptions {
 viewport: egui::ViewportBuilder::default()
 .with_title(BUILD_TITLE)
 .with_icon(load_window_icon())
 .with_inner_size([1440.0 + 10.0 * 3.78, 900.0])
 .with_min_inner_size([1024.0, 720.0]),
 renderer: eframe::Renderer::Glow,
        hardware_acceleration: eframe::HardwareAcceleration::Preferred,
 vsync: true,
 multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
 ..Default::default()
 };

 eframe::run_native(
 "ReChord PC",
 options,
 Box::new(|cc| {
 apply_rechord_theme(&cc.egui_ctx, false);
 install_multiscript_fonts(&cc.egui_ctx);
 let gl = cc
 .gl
 .as_ref()
 .expect("ReChord PC requires the eframe `glow` OpenGL renderer");
 let badges = HiResBadges::load(&cc.egui_ctx);
 Ok(Box::new(ReChordApp::new(gl, badges)))
 }),
 )
}

#[derive(Debug, Clone)]
struct AlbumPageState {
 title: String,
 artist: String,
 subtitle: String,
 cover_url: Option<String>,
 tracks: Vec<YtmSearchItem>,
 loading: bool,
 error: String,
 note: String,
 query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchTarget {
 Album,
 SearchTab,
 ExploreTab,
}

enum BgTaskResult {
 LyricsLoaded {
 track_id: String,
 lyrics: SyncedLyrics,
 active_provider: Option<rechord_pc::lyrics::LyricsProviderId>,
 providers: Vec<rechord_pc::lyrics::ProviderFetchEntry>,
 },
 SingleLyricsProviderDone {
 track_id: String,
 provider: rechord_pc::lyrics::LyricsProviderId,
 lyrics: Option<SyncedLyrics>,
 },
 CoverArtLoaded {
 track_id: String,
 width: u32,
 height: u32,
 rgba: Vec<u8>,
 palette: AdaptivePalette,
 },
 BeatTrackReady {
 track_id: String,
 profile: rechord_pc::audio::beat_tracker::BeatTrackProfile,
 },
 YtmSearchDone {
 target: SearchTarget,
 label: String,
 res: Result<Vec<YtmSearchItem>, String>,
 },
 YtmTrackCached {
 item: YtmSearchItem,
 source_label: String,
 result: Result<PathBuf, String>,
 },
 SpotifyImported(Result<(String, Vec<(String, String, String)>), String>),
 ExploreFeaturedLoaded(Result<Vec<YtmSearchItem>, String>),
 /// Home: the user's YouTube Music home feed shelves.
 YtmHomeSectionsLoaded(Result<Vec<YtmHomeSection>, String>),
 CoverDownloaded {
 key: String,
 result: Result<(u32, u32, Vec<u8>), String>,
 },
 TidalSearchDone(Result<Vec<TidalSearchItem>, String>),
 TidalFileReady {
 item: TidalSearchItem,
 download_only: bool,
 queue_next: bool,
 result: Result<PathBuf, String>,
 codec: String,
 sample_rate: u32,
 bit_depth: Option<u8>,
 bitrate_kbps: u32,
 },
 CookieExtractDone(Result<String, String>),
 QobuzAuthDone(Result<rechord_pc::integrations::qobuz::QobuzSession, String>),
 TidalAuthDone(Result<rechord_pc::integrations::streaming::TidalNativeSession, String>),
 DeezerAuthDone(Result<rechord_pc::integrations::deezer::DeezerSession, String>),
 SpotifyAuthDone(Result<String, String>),
 ToolsUpdateDone(Result<String, String>),
 QobuzSearchDone(Result<Vec<rechord_pc::integrations::qobuz::QobuzTrack>, String>),
 QobuzStreamReady {
 item: rechord_pc::integrations::qobuz::QobuzTrack,
 download_only: bool,
 result: Result<PathBuf, String>,
 },
 DeezerSearchDone(Result<Vec<rechord_pc::integrations::deezer::DeezerTrack>, String>),
 DeezerFileReady {
 item: rechord_pc::integrations::deezer::DeezerTrack,
 download_only: bool,
 result: Result<PathBuf, String>,
 },
 /// v1.08b: YouTube Music profile picture bytes (or none when unavailable).
 YtmAvatar(Option<Vec<u8>>),
 TrackCachedNoPlay {
 item: YtmSearchItem,
 source_label: String,
 result: Result<PathBuf, String>,
 },
 AlbumPlayAllCached {
 shuffle: bool,
 result: Result<Vec<TrackEntry>, String>,
 },
 GuestResolved(Option<YtmSearchItem>),
 LoadingProgress { kind_label: String, done: usize, total: usize },

 GenreMapDone(rechord_pc::library::genre_tagger::GenreMapReport),
 /// Incremental batch from the genre classifier (patches + progress).
 GenreBatchProgress(rechord_pc::library::genre_tagger::GenreBatchUpdate),

 HostTrackResolved {
 track_id: String,
 video_id: Option<String>,
 },
 /// First cached recommendation after a search track ended (plays now
 /// if the ended seed is still the current track).
 RecommendationsLoaded {
 seed_id: String,
 entries: Vec<TrackEntry>,
 },
 /// Further cached recommendations, appended to the queue as they land.
 RecommendationsAppended {
 seed_id: String,
 entries: Vec<TrackEntry>,
 },
 /// Recommendation fetch/cache failed — surface it instead of silently
 /// doing nothing (the previous no-event-on-failure made this feature
 /// look like it never triggered).
 RecommendationsFailed {
 seed_id: String,
 msg: String,
 },
 QueuedTrackResolved {
 queue_index: usize,
 requested_id: String,
 result: Result<TrackEntry, String>,
 },
 StreamDownloadDone {
 result: Result<TrackEntry, String>,
 },
 LibraryScanDone {
 tracks: Vec<TrackEntry>,
 added: usize,
 label: String,
 },
 YtmVideoPlayReady {
 item: YtmSearchItem,
 result: Result<PathBuf, String>,
 },
 VideoQueueLoaded {
 seed_video_id: String,
 items: Vec<YtmSearchItem>,
 },
 YtmVideoStreamReady {
 item: YtmSearchItem,
 video_url: String,
 audio_path: PathBuf,
 },
 StreamedTrackReady(Result<TrackEntry, String>),
 RelayHealthChecked(String),
 VideoAudioReady {
 track: TrackEntry,
 video_path: PathBuf,
 result: Result<PathBuf, String>,
 },
 /// Video playback is disabled: a video item's audio track finished caching.
 YtmAudioOnlyReady {
        item: YtmSearchItem,
        result: Result<PathBuf, String>,
    },
    SnippetExportDone(Result<rechord_pc::video::snippet_exporter::SnippetExportResult, String>),
}

struct ReChordApp {
 config: AppConfig,
 vault: SecureSecrets,
 badges: HiResBadges,
 speaker: SpeakerEngine,
 show_tape_appearance: bool,
 show_speaker_appearance: bool,

 active_tab: AppTab,
 nav_back: Vec<AppTab>,
 nav_forward: Vec<AppTab>,
 layout: PlayerLayout,

 show_lyrics_drawer: bool,
 show_lyrics_settings: bool,
 show_fullscreen_lyrics: bool,
 show_lyrics_provider_picker: bool,
 active_lyrics_provider: Option<rechord_pc::lyrics::LyricsProviderId>,
 lyrics_providers: Vec<rechord_pc::lyrics::ProviderFetchEntry>,
 show_queue_drawer: bool,
 /// v1.08b redesign: the permanent Classic Now Playing column.
 narrow_drawer_prefer_queue: bool,
 prev_dual_drawers: bool,
 applied_min_inner_w: f32,

 library: MediaLibrary,
 library_ui: LibraryUiState,
 search_ui: SearchUiState,
 explore_ui: ExploreUiState,
 addons: AddonRegistry,
 addons_ui: AddonsUiState,
 settings_ui: SettingsUiState,
 setup_ui: SetupUiState,
 setup_gate_active: bool,
 /// True while the background sign-in watcher polls the browser cookie
 /// store (the setup page links the account automatically).
 ytm_autodetect: std::sync::Arc<std::sync::atomic::AtomicBool>,
 library_scanning: bool,
 scan_elapsed: f32,
 loading_job_label: Option<String>,
 loading_job_progress: Option<(usize, usize)>,
 loading_job_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
 peq_ui: PeqUiState,
 /// Home: first visible card of the Recommended strip (Explore-style arrows).
 home_rec_offset: usize,
 /// Home: the user's YouTube Music home feed (1:1 contents), with per-shelf
 /// carousel offsets, loading state and status text.
 home_ytm_sections: Vec<YtmHomeSection>,
 home_ytm_offsets: Vec<usize>,
 home_ytm_loading: bool,
 home_ytm_loaded: bool,
 home_ytm_status: String,
 /// Last theme applied to egui chrome (light vs dark), reapplied on change.
 applied_light: Option<bool>,
 listening_history: rechord_pc::ui::replay_experience::ListeningHistoryStore,
 replay_modal: rechord_pc::ui::replay_experience::ReplayModalState,

 shared_peq: SharedPeqConfig,
 player: PlayerController,
 video_engine: VideoPlaybackEngine,
 video_frame_tex: Option<(egui::TextureHandle, usize, usize, u64)>,

 devices: Vec<AudioOutputDevice>,
 discord: DiscordRpcManager,
 listen_together: ListenTogetherManager,
 listen_ui: ListenTogetherUiState,
 last_listen_poll: Instant,

 vinyl: VinylEngine,
 glass: GlassRenderer,
 ambient_fallback_gl_tex: Option<glow::Texture>,
 palette: AdaptivePalette,
 base_palette: AdaptivePalette,
 album_gl_tex: Option<glow::Texture>,
 album_egui_tex: Option<egui::TextureHandle>,
    current_cover_rgba: Option<(u32, u32, Vec<u8>)>,
 /// v1.08b: signed-in YouTube Music profile picture for the header chip.
 ytm_avatar_tex: Option<egui::TextureHandle>,
 /// The cached profile photo is loaded once per launch.
 avatar_cache_tried: bool,
 loaded_art_track_id: Option<String>,
 loaded_beat_track_id: Option<String>,
 active_beat_profile: Option<rechord_pc::audio::beat_tracker::BeatTrackProfile>,

 lyrics: SyncedLyrics,
 lyrics_loading: bool,
 loaded_lyrics_track_id: Option<String>,

 spatial_audio: bool,
 elapsed_anim_secs: f32,

 show_overflow: bool,
 /// Screen position of the More Options button that opened the dialog.
 overflow_anchor: Option<egui::Pos2>,
 show_audio_output: bool,
 show_pipeline: bool,
 show_vinyl_appearance: bool,
 show_listen_together: bool,
 show_spotify_import: bool,

 // Album detail page + cover art pipeline
 album_page: Option<AlbumPageState>,
 album_cover_tex: Option<egui::TextureHandle>,
 library_cover_tex: std::collections::HashMap<String, egui::TextureHandle>,
 artist_photo_tex: std::collections::HashMap<String, egui::TextureHandle>,
 /// FIFO insertion order for the two texture maps above (deterministic,
 /// least-recently-loaded first), plus the album keys on screen last frame
 /// so a visible cover is never evicted (no flicker loop).
 library_cover_order: std::collections::VecDeque<String>,
 artist_photo_order: std::collections::VecDeque<String>,
 cover_pinned: std::collections::HashSet<String>,
 album_cover_key: String,
 cover_pending: std::collections::HashSet<String>,
 cover_failed: std::collections::HashSet<String>,
 pending_cover_uploads: std::collections::VecDeque<(String, u32, u32, Vec<u8>)>,
 /// Keys already waiting in `pending_cover_uploads` (never queue a cover twice).
 pending_cover_keys: std::collections::HashSet<String>,
 last_host_publish_check: Instant,
 last_guest_seek: Instant,
 pending_play_all_tail: Vec<YtmSearchItem>,
 video_audio_active: bool,
 video_last_resync: Instant,
 video_was_both_playing: bool,
 space_down: bool,
 last_space_toggle: Instant,
 guest_resolve_key: String,
 /// Host-side crossplay: YouTube videoIds resolved for the host's own
 /// local tracks (keyed by library track id), so phone/BitChord guests —
 /// who stream by videoId and receive nothing when it is empty (the
 /// relay drops vid-less tracks) — can hear what the PC host is playing.
 host_resolved_vids: std::collections::HashMap<String, String>,
 host_resolve_tried: std::collections::HashSet<String>,
 video_queue: Vec<YtmSearchItem>,
 video_queue_seed: Option<YtmSearchItem>,
 video_title: String,
 rechord_icon_tex: Option<egui::TextureHandle>,
 /// Seed track ids (library ids) for which recommendation auto-fill has
 /// already been attempted, so queue-end refills fire at most once each.
 rec_chain_seed_id: String,
 rec_chain_added: usize,
 rec_chain_in_flight: bool,
 rec_chain_failed: bool,

 bg_tx: Sender<BgTaskResult>,
 bg_rx: Receiver<BgTaskResult>,
}

impl ReChordApp {
 fn new(gl: &Arc<glow::Context>, badges: HiResBadges) -> Self {
 let mut config = load_config();
 // Theme is the single appearance switch: the glass stage only runs in the
 // Glass theme, and 720p is now a fixed rule for video downloads.
 config.glass_ui_enabled = matches!(config.theme_mode, rechord_pc::storage::persistence::ThemeMode::Glass);
 config.video_quality_cap_720p = true;
 let mut vault = load_vault();
 // v1.05.03 is the A/B UI test build: open in Android mode once; the
 // Appearance toggle keeps both shells available afterwards.
 let force_android_ui = !config.android_ui_intro;
 if force_android_ui {
 config.android_ui_intro = true;
 config.android_ui = true;
 }

 // One-time automatic migration of any legacy plaintext credentials into encrypted DPAPI vault!
 if config.migrate_legacy_secrets_into(&mut vault) {
 let _ = save_vault(&vault);
 let _ = save_config(&config);
 }

 let mut library = MediaLibrary::load();
 // A permanently deleted file must not linger in any category.
 let _ = library.prune_missing_files();
 let mut addons = AddonRegistry::load();
 addons.ensure_builtin_streaming_addons(&vault);

 let shared_peq = Arc::new(RwLock::new(config.active_peq.clone()));
 let mut player = PlayerController::new(Arc::clone(&shared_peq));
 player.prefer_exclusive = config.effective_prefer_exclusive_usb();
 player.release_exclusive_on_pause = config.release_exclusive_on_pause;
 player.lead_in_silence_ms = config.dac_lead_in_silence_ms;
    player.dsd_transition_mode = config.dsd_transition_mode;
    player.dsd_lpf_cutoff = config.dsd_lpf_cutoff;
    player.dsd_gain_db = config.dsd_gain_db;
    player.dsp_intersample_headroom_3db = config.dsp_intersample_headroom_3db;

 let devices = enumerate_output_devices();
 let chosen_dev = config
 .active_device_id
 .as_ref()
 .and_then(|saved| devices.iter().find(|d| &d.id == saved))
 .or_else(|| devices.first())
 .cloned()
 .unwrap_or_else(|| AudioOutputDevice {
 id: "default".into(),
 friendly_name: "This PC".into(),
 adapter_name: "This PC".into(),
 brand: "System Audio".into(),
 model: "This PC".into(),
 display_label: "This PC".into(),
 is_external_usb_dac: false,
 is_default: true,
 supported_rates_hz: vec![44_100, 48_000],
 max_bit_depth: 24,
 timing_preference: ExclusiveTimingPreference::EventsExclusive,
 hardware_profile: rechord_pc::audio::dac_detector::DacHardwareProfile::from_brand_and_model("System Audio", "This PC", false),
        });

 player.active_device_id = Some(chosen_dev.id.clone());
 if let Some(&saved_vol) = config.per_dac_volume.get(&chosen_dev.id) {
 player.set_volume(saved_vol);
 } else {
 player.set_volume(if chosen_dev.is_external_usb_dac { 1.0 } else { 0.72 });
 }

 if let Ok(mut snap) = player.telemetry.write() {
 snap.device_brand = chosen_dev.brand.clone();
 snap.device_name = chosen_dev.display_label.clone();
 snap.is_external_usb_dac = chosen_dev.is_external_usb_dac;
 snap.backend = if chosen_dev.is_external_usb_dac && config.effective_prefer_exclusive_usb() {
 OutputBackend::WasapiExclusivePolled
 } else {
 OutputBackend::SharedOsMixer
 };
 snap.exclusive_lock_held = false;
 snap.output_valid_bits = chosen_dev.max_bit_depth.min(24);
 }

 let mut vinyl = VinylEngine::new(gl);
 let mut speaker = SpeakerEngine::new(gl);
 let glass = GlassRenderer::new(gl);
 vinyl.finish = VinylFinish::from_index(config.vinyl_finish_index);
 vinyl.color_mode = VinylColorMode::from_index(config.vinyl_color_mode_index);
 vinyl.custom_color = config.vinyl_custom_color;
 vinyl.photorealistic = config.photorealistic_playback;
 vinyl.cassette_full_art = config.cassette_full_art;
 vinyl.cassette_tape_brown = config.cassette_tape_brown;

 speaker.cone_finish = SpeakerConeFinish::from_index(config.speaker_cone_finish_index);
 speaker.color_mode = SpeakerColorMode::from_index(config.speaker_color_mode_index);
 speaker.custom_color = config.speaker_custom_color;
 speaker.whole_view = config.speaker_whole_view;
 speaker.move_with_music = config.speaker_move_with_music;
    speaker.dual_output = config.speaker_dual_output;
 speaker.photorealistic = config.photorealistic_playback;
 let layout = if config.layout_is_speaker { PlayerLayout::Speaker } else if config.layout_is_cassette { PlayerLayout::Cassette } else if config.layout_is_poster { PlayerLayout::Poster } else { PlayerLayout::Vinyl };

 let discord = DiscordRpcManager::new(
 config.discord_rpc_enabled,
 vault.effective_discord_id().to_string(),
 );

 if config.listen_together_device_id.trim().is_empty() {
 config.listen_together_device_id =
 rechord_pc::integrations::listen_together::generate_persistent_device_id();
 let _ = save_config(&config);
 }
 let listen_together = ListenTogetherManager::new_with_device(
 config.listen_together_enabled,
 &config.listen_together_relay_url,
 &config.listen_together_nickname,
 &config.listen_together_device_id,
 );

 let listening_history = rechord_pc::ui::replay_experience::ListeningHistoryStore::load_or_seed(&library);
 let mut library_ui = LibraryUiState::default();
 library_ui.sort_mode = config.library_sort_mode;

 let (bg_tx, bg_rx) = unbounded();
 // v1.08b redesign: both shells open on Home, matching the glass concepts.
 let initial_tab = AppTab::Home;

 let mut app = Self {
 config,
 vault,
 badges,
 speaker,
 show_tape_appearance: false,
 show_speaker_appearance: false,
 active_tab: initial_tab,
 nav_back: Vec::new(),
 nav_forward: Vec::new(),
 layout,
 show_lyrics_drawer: false,
 show_lyrics_settings: false,
 show_fullscreen_lyrics: false,
 show_lyrics_provider_picker: false,
 active_lyrics_provider: None,
 lyrics_providers: Vec::new(),
 show_queue_drawer: false,
 narrow_drawer_prefer_queue: false,
 prev_dual_drawers: false,
 applied_min_inner_w: 0.0,
 library,
 library_ui,
 search_ui: SearchUiState::default(),
 explore_ui: ExploreUiState::default(),
 addons,
 addons_ui: AddonsUiState::default(),
 settings_ui: SettingsUiState::default(),
 setup_ui: SetupUiState::default(),
 setup_gate_active: false,
 ytm_autodetect: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
 library_scanning: false,
 scan_elapsed: 0.0,
 loading_job_label: None,
 loading_job_progress: None,
 loading_job_cancel: None,
 peq_ui: PeqUiState::default(),
 home_rec_offset: 0,
 home_ytm_sections: Vec::new(),
 home_ytm_offsets: Vec::new(),
 home_ytm_loading: false,
 home_ytm_loaded: false,
 home_ytm_status: String::new(),
 applied_light: None,
 listening_history,
 replay_modal: rechord_pc::ui::replay_experience::ReplayModalState::default(),
 shared_peq,
 player,
 video_engine: VideoPlaybackEngine::new(),
 video_frame_tex: None,
 devices,
 discord,
 listen_together,
 listen_ui: ListenTogetherUiState::default(),
 last_listen_poll: Instant::now(),
 vinyl,
 glass,
 ambient_fallback_gl_tex: None,
 palette: AdaptivePalette::cyan_ocean(),
 base_palette: AdaptivePalette::cyan_ocean(),
 album_gl_tex: None,
 album_egui_tex: None,
        current_cover_rgba: None,
 ytm_avatar_tex: None,
 avatar_cache_tried: false,
 loaded_art_track_id: None,
 loaded_beat_track_id: None,
 active_beat_profile: None,
 lyrics: SyncedLyrics::default(),
 lyrics_loading: false,
 loaded_lyrics_track_id: None,
 spatial_audio: false,
 elapsed_anim_secs: 0.0,
 show_overflow: false,
 overflow_anchor: None,
 show_audio_output: false,
 show_pipeline: false,
 show_vinyl_appearance: false,
 show_listen_together: false,
 show_spotify_import: false,
 album_page: None,
 album_cover_tex: None,
 library_cover_tex: std::collections::HashMap::new(),
 artist_photo_tex: std::collections::HashMap::new(),
 library_cover_order: std::collections::VecDeque::new(),
 artist_photo_order: std::collections::VecDeque::new(),
 cover_pinned: std::collections::HashSet::new(),
 album_cover_key: String::new(),
 cover_pending: std::collections::HashSet::new(),
 cover_failed: std::collections::HashSet::new(),
 pending_cover_uploads: std::collections::VecDeque::new(),
 pending_cover_keys: std::collections::HashSet::new(),
 last_host_publish_check: Instant::now(),
 last_guest_seek: Instant::now(),
 pending_play_all_tail: Vec::new(),
 video_audio_active: false,
 video_last_resync: Instant::now(),
 video_was_both_playing: false,
 space_down: false,
 last_space_toggle: Instant::now(),
 guest_resolve_key: String::new(),
 host_resolved_vids: std::collections::HashMap::new(),
 host_resolve_tried: std::collections::HashSet::new(),
 video_queue: Vec::new(),
 video_queue_seed: None,
 video_title: String::new(),
 rechord_icon_tex: None,
 rec_chain_seed_id: String::new(),
 rec_chain_added: 0,
 rec_chain_in_flight: false,
 rec_chain_failed: false,
 bg_tx,
 bg_rx,
 };

 if !app.library.tracks.is_empty() {
 app.player.queue = app.library.tracks.iter().take(200).cloned().collect();
 }
 if force_android_ui {
 app.persist_config();
 }
 // v0.09 account policy: no build ships logged in. One-time migration
 // clears pre-existing links (vault + config) and disables Discord RPC;
 // afterwards links persist in the DPAPI vault until explicit Logout.
 if !app.config.accounts_v09_reset_done {
 app.config.accounts_v09_reset_done = true;
 app.config.discord_rpc_enabled = false;
 app.config.ytm_cookie_header.clear();
 app.config.spotify_access_token.clear();
 app.vault.ytm_cookie_header.clear();
 app.vault.spotify_access_token.clear();
 let _ = rechord_pc::storage::secure_vault::save_vault(&app.vault);
 app.persist_config();
 app.discord.enabled = false;
 }

 // v0.93: force manual login for Discord/YouTube Music/Spotify on builds moving forward.
 // Clears stored login/link data so no stale auto-link survives.
 if !app.config.accounts_v093_reset_done {
 app.config.accounts_v093_reset_done = true;
 app.config.discord_rpc_enabled = false;
 app.config.ytm_cookie_header.clear();
 app.config.spotify_access_token.clear();
 app.config.discord_client_id.clear();
 app.vault.ytm_cookie_header.clear();
 app.vault.spotify_access_token.clear();
 app.vault.discord_client_id.clear();
 let _ = rechord_pc::storage::secure_vault::save_vault(&app.vault);
 app.persist_config();
 app.discord.enabled = false;
 let _ = app.discord.disconnect();
 }

 // v0.096 pre-final: ship with no add-ons and no linked accounts. One-time
 // reset; later launches keep whatever the user links through the setup page.
 if !app.config.prefinal_v096_reset_done {
 app.config.prefinal_v096_reset_done = true;
 app.config.discord_rpc_enabled = false;
 app.config.ytm_cookie_header.clear();
 app.config.spotify_access_token.clear();
 app.config.discord_client_id.clear();
 app.config.tidal_manifest_url.clear();
 app.config.tidal_addon_json.clear();
 app.vault.ytm_cookie_header.clear();
 app.vault.spotify_access_token.clear();
 app.vault.discord_client_id.clear();
 app.vault.addon_secrets.clear();
 app.addons = rechord_pc::addons::AddonRegistry::default_with_lrclib();
 app.addons.ensure_builtin_streaming_addons(&app.vault);
 let _ = app.addons.save();
 let _ = rechord_pc::storage::secure_vault::save_vault(&app.vault);
 app.persist_config();
 app.discord.enabled = false;
 let _ = app.discord.disconnect();
 }

 // v0.097 pre-final: empty Media Library, no Saved PEQ files, PEQ off by default.
 if !app.config.prefinal_v097_reset_done {
 app.config.prefinal_v097_reset_done = true;
 app.library.watched_folders.clear();
 app.library.tracks.clear();
 app.library.playlists.clear();
 let _ = app.library.save();
 app.player.stop_playback();
 app.player.queue.clear();
 app.player.current_index = None;
 app.library_ui.selected_playlist = None;
 app.library_ui.editing_playlist = None;
 app.library_ui.renaming_playlist = None;
 app.library_ui.pending_delete_playlist = None;
 let clean_peq = rechord_pc::audio::peq::PeqConfig::peace_10_band_flat();
 app.config.active_peq = clean_peq.clone();
 if let Ok(mut shared) = app.shared_peq.write() { *shared = clean_peq; }
 if let Ok(entries) = std::fs::read_dir(rechord_pc::storage::persistence::peq_presets_dir()) {
 for entry in entries.flatten() {
 let path = entry.path();
 if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("txt")).unwrap_or(false) {
 let _ = std::fs::remove_file(path);
 }
 }
 }
 app.persist_config();
 }

 // Production-shaped clean build for every pre-1.0 build. Bumping
 // PRODUCTION_CLEAN_BUILD clears accounts/add-ons/PEQ/library once per build,
 // which is what makes the first-run setup page appear after an update.
 if app.config.clean_state_build < rechord_pc::storage::persistence::PRODUCTION_CLEAN_BUILD {
 app.config.clean_state_build = rechord_pc::storage::persistence::PRODUCTION_CLEAN_BUILD;
 app.config.discord_rpc_enabled = false;
 app.config.ytm_cookie_header.clear();
 app.config.spotify_access_token.clear();
 app.config.discord_client_id.clear();
 app.config.tidal_manifest_url.clear();
 app.config.tidal_addon_json.clear();
 app.vault.ytm_cookie_header.clear();
 app.vault.spotify_access_token.clear();
 app.vault.discord_client_id.clear();
 app.vault.addon_secrets.clear();
 app.addons = rechord_pc::addons::AddonRegistry::default_with_lrclib();
 app.addons.ensure_builtin_streaming_addons(&app.vault);
 let _ = app.addons.save();
 let _ = rechord_pc::storage::secure_vault::save_vault(&app.vault);
 app.library.watched_folders.clear();
 app.library.tracks.clear();
 app.library.playlists.clear();
 let _ = app.library.save();
 app.player.stop_playback();
 app.player.queue.clear();
 app.player.current_index = None;
 app.library_ui.selected_playlist = None;
 app.library_ui.editing_playlist = None;
 app.library_ui.renaming_playlist = None;
 app.library_ui.pending_delete_playlist = None;
 let clean_peq = rechord_pc::audio::peq::PeqConfig::peace_10_band_flat();
 app.config.active_peq = clean_peq.clone();
 if let Ok(mut shared) = app.shared_peq.write() { *shared = clean_peq; }
 if let Ok(entries) = std::fs::read_dir(rechord_pc::storage::persistence::peq_presets_dir()) {
 for entry in entries.flatten() {
 let path = entry.path();
 if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("txt")).unwrap_or(false) {
 let _ = std::fs::remove_file(path);
 }
 }
 }
 app.settings_ui.pending_ytm_link = false;
 app.discord.enabled = false;
 let _ = app.discord.disconnect();
 app.persist_config();
 }

 // No linked YouTube Music or Spotify account -> mandatory setup prompt.
 app.setup_gate_active = !app.vault.has_ytm() && !app.vault.has_spotify();
 // Profile picture: reuse the cached photo once it exists - a linked picture
 // is never re-synced. Only a missing cache triggers a fetch.
 let avatar_cache = data_root_dir().join("cache").join("account_avatar.png");
 if !avatar_cache.exists() {
 let tx = app.bg_tx.clone();
 let cookie = app.vault.ytm_cookie_header.clone();
 thread::spawn(move || {
 // YouTube first; the browser's stored account picture is the fallback
 // when the YouTube session is expired.
 let bytes = fetch_ytm_avatar_url(&cookie)
 .and_then(|url| fetch_image_bytes(&url))
 .or_else(|| rechord_pc::integrations::cookie_extract::browser_profile_picture());
 let _ = tx.send(BgTaskResult::YtmAvatar(bytes));
 });
 }

 app.refresh_palette();
 app
 }

 /// v1.05 rebuild: Media Library submenu in the nav rail
 /// (Music > Songs/Albums/Artists/Playlists, then Videos).
 fn show_library_submenu(&mut self, ui: &mut egui::Ui) {
 let pal = self.palette;
 let header_row = |ui: &mut egui::Ui, label: &str| {
 let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 22.0), egui::Sense::hover());
 ui.painter().text(egui::Pos2::new(rect.left() + 12.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.0), egui::Color32::from_gray(200));
 };
 let item_row = |ui: &mut egui::Ui, icon: IconKind, label: &str, indent: f32, selected: bool| -> bool {
 let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 24.0), egui::Sense::click());
 if selected || resp.hovered() {
 ui.painter().rect_filled(rect, egui::CornerRadius::same(7), if selected { pal.accent.gamma_multiply(0.20) } else { egui::Color32::from_white_alpha(8) });
 }
 draw_icon(ui.painter(), icon, egui::Pos2::new(rect.left() + indent - 14.0, rect.center().y), 6.5, if selected { pal.accent } else { egui::Color32::from_gray(150) });
 ui.painter().text(egui::Pos2::new(rect.left() + indent, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(11.8), if selected { egui::Color32::WHITE } else { egui::Color32::from_gray(175) });
 resp.clicked()
 };
 let sec_icon = |s: LibrarySection| match s {
 LibrarySection::Songs => IconKind::Play,
 LibrarySection::Albums => IconKind::LibraryGrid,
 LibrarySection::Artists => IconKind::PeopleGroup,
 LibrarySection::Playlists => IconKind::QueueList,
 LibrarySection::Videos => IconKind::LayoutSwitch,
 _ => IconKind::LibraryGrid,
 };
 let mut clicked: Option<LibrarySection> = None;
 header_row(ui, "Music");
 for sec in [LibrarySection::Songs, LibrarySection::Albums, LibrarySection::Artists, LibrarySection::Playlists] {
 let sel = self.library_ui.section == sec
 && self.library_ui.open_album.is_none()
 && self.library_ui.open_artist.is_none()
 && (sec != LibrarySection::Playlists || self.library_ui.selected_playlist.is_none());
 if item_row(ui, sec_icon(sec), sec.label(), 30.0, sel) { clicked = Some(sec); }
 }
 ui.add_space(2.0);
 if item_row(ui, IconKind::LayoutSwitch, "Videos", 14.0, self.library_ui.section == LibrarySection::Videos) { clicked = Some(LibrarySection::Videos); }
 if let Some(sec) = clicked { self.library_ui.open_section(sec); }
 ui.add_space(4.0);
 }

 /// v1.9 Classic rail: obsidian card, orange active bar, playlist dots and
 /// the Listening Room card (matches Screenshots/sandbox_classic_*).
 fn show_classic_rail(&mut self, ctx: &egui::Context) {
 let playlists: Vec<String> = self.library.playlists.iter().take(4).map(|p| p.name.clone()).collect();
 let lt_live = self.listen_together.role == ListenRole::Hosting;
 let mut clicked: Option<AppTab> = None;
 egui::SidePanel::left("rechord_nav_rail")
 .resizable(false)
 .exact_width(240.0)
 .show_separator_line(false)
 .frame(egui::Frame::new())
 .show(ctx, |ui| {
 // egui sizes panel content as width - inner_margin, ignoring outer margin
 // and stroke, so the obsidian card is painted by hand instead.
 let card = egui::Rect::from_min_max(
 egui::Pos2::new(12.0, 9.0),
 egui::Pos2::new(ui.max_rect().right(), ui.max_rect().bottom() - 11.0),
 );
 let unclipped_rail = ui.painter().with_clip_rect(ctx.screen_rect());
 paint_glass_painter(&unclipped_rail, card, 12.0, GlassTier::ShellPanel, false);
 let mut inner_ui = ui.new_child(
 egui::UiBuilder::new()
 .max_rect(egui::Rect::from_min_max(card.min + egui::vec2(10.0, 10.0), card.max - egui::vec2(10.0, 10.0)))
 .layout(egui::Layout::top_down(egui::Align::Min)),
 );
 let ui = &mut inner_ui;
 ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
 let (row, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 40.0), egui::Sense::hover());
 let tex = self.rechord_icon_texture(ui.ctx());
 let mark = egui::Rect::from_min_size(row.left_top() + egui::vec2(4.0, 5.0), egui::Vec2::splat(30.0));
 ui.put(mark, egui::Image::new((tex.id(), mark.size())).corner_radius(egui::CornerRadius::same(8)));
 ui.painter().text(
 egui::Pos2::new(row.left() + 45.0, row.center().y),
 egui::Align2::LEFT_CENTER,
 "ReChord",
 egui::FontId::proportional(19.0),
 rechord_pc::ui::theme::theme_tokens(ctx).text_primary,
 );
 ui.add_space(17.0);

 let items = [
 (AppTab::Home, IconKind::Home, "Home"),
 (AppTab::NowPlaying, IconKind::Disc, "Now Playing"),
 (AppTab::Library, IconKind::LibraryGrid, "Library"),
 (AppTab::ParametricEq, IconKind::SlidersEq, "Equalizer"),
 (AppTab::Explore, IconKind::ExploreGrid, "Explore"),
 (AppTab::Settings, IconKind::SettingsGear, "Settings"),
 ];
 for (tab, icon, label) in items {
 let sel = self.active_tab == tab;
 let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 44.0), egui::Sense::click());
 let pill = rect.shrink2(egui::vec2(0.0, 3.0));
 if sel {
 paint_glass_painter(ui.painter(), pill, 10.0, GlassTier::AccentPill, true);
 let bar = egui::Rect::from_min_size(pill.left_top() + egui::vec2(0.0, 8.0), egui::Vec2::new(4.0, pill.height() - 16.0));
 ui.painter().rect_filled(bar, egui::CornerRadius::same(2), rechord_pc::ui::theme::theme_tokens(ctx).accent);
 } else if resp.hovered() {
 ui.painter().rect_filled(pill, egui::CornerRadius::same(10), rechord_pc::ui::theme::theme_tokens(ctx).control_hover);
 }
 let rail_tokens = rechord_pc::ui::theme::theme_tokens(ctx);
 let fg = if sel { rail_tokens.accent_ink } else { rail_tokens.text_secondary };
 let icon_pos = egui::Pos2::new(rect.left() + 20.0, rect.center().y);
 draw_icon(ui.painter(), icon, icon_pos, 10.5, fg);
 ui.painter().text(egui::Pos2::new(rect.left() + 43.0, rect.center().y), egui::Align2::LEFT_CENTER, label,
 egui::FontId::proportional(15.5), fg);
 if resp.clicked() { clicked = Some(tab); }
 }

 ui.add_space(25.0);
 ui.horizontal(|ui| {
 ui.add_space(7.0);
 ui.label(egui::RichText::new("PLAYLISTS").size(11.0).strong().color(rechord_pc::ui::theme::theme_tokens(ctx).text_muted));
 });
 ui.add_space(8.0);
 let dot_colors = [
 egui::Color32::from_rgb(235, 94, 64),
 egui::Color32::from_rgb(82, 130, 255),
 egui::Color32::from_rgb(46, 213, 182),
 egui::Color32::from_rgb(245, 158, 42),
 ];
 for (i, name) in playlists.iter().enumerate() {
 let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 28.0), egui::Sense::click());
 let dot = egui::Rect::from_center_size(egui::Pos2::new(rect.left() + 14.0, rect.center().y), egui::Vec2::splat(17.0));
 ui.painter().rect_filled(dot, egui::CornerRadius::same(5), dot_colors[i % dot_colors.len()]);
 ui.painter().text(egui::Pos2::new(rect.left() + 33.0, rect.center().y), egui::Align2::LEFT_CENTER,
 truncate_dock(name, 24), egui::FontId::proportional(13.5),
 { let rt = rechord_pc::ui::theme::theme_tokens(ctx); if resp.hovered() { rt.text_primary } else { rt.text_secondary } });
 if resp.clicked() {
 self.library_ui.browse_landing = false;
 self.library_ui.section = LibrarySection::Playlists;
 self.library_ui.selected_playlist = Some(name.clone());
 self.navigate_to(AppTab::Library);
 }
 }

 ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
 ui.add_space(2.0);
 let (card, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 107.0), egui::Sense::hover());
 paint_glass_painter(ui.painter(), card, 10.0, GlassTier::Card, false);
 ui.painter().circle_filled(card.left_top() + egui::Vec2::new(14.0, 19.0), 4.5, egui::Color32::from_rgb(46, 204, 113));
 ui.painter().text(card.left_top() + egui::Vec2::new(25.0, 19.0), egui::Align2::LEFT_CENTER, "Listening Room", egui::FontId::proportional(13.0), egui::Color32::from_rgb(244, 247, 255));
 let status = if lt_live { format!("LIVE · Room {} · {} peers", self.listen_together.room_code, self.listen_together.members().len().max(1)) } else { "Start a synced room".to_string() };
 ui.painter().text(card.left_top() + egui::Vec2::new(11.0, 33.0), egui::Align2::LEFT_TOP, truncate_dock(&status, 30), egui::FontId::proportional(10.5), egui::Color32::from_rgb(148, 163, 196));
 let btn = egui::Rect::from_min_size(card.left_top() + egui::Vec2::new(10.0, 56.0), egui::Vec2::new(card.width() - 20.0, 31.0));
 let resp = ui.interact(btn, ui.id().with("lt_rail_start"), egui::Sense::click());
 ui.painter().rect_filled(btn, egui::CornerRadius::same(9), if resp.hovered() { egui::Color32::from_gray(225) } else { egui::Color32::from_rgb(235, 240, 252) });
 ui.painter().text(btn.center(), egui::Align2::CENTER_CENTER, "Open Listening Room", egui::FontId::proportional(11.5), egui::Color32::from_rgb(14, 20, 36));
 if resp.clicked() { self.show_listen_together = true; }
 });
 });

 if let Some(t) = clicked {
 if t == AppTab::Library {
 self.library_ui.browse_landing = true;
 self.library_ui.browse_genres = false;
 self.library_ui.browse_years = false;
 self.library_ui.browse_folders = false;
 self.library_ui.genre_filter = None;
 self.library_ui.year_filter = None;
 self.library_ui.folder_filter = None;
 self.library_ui.smart_filter = None;
 self.library_ui.open_section(LibrarySection::Songs);
 }
 self.navigate_to(t);
 }
 }

 /// v1.05.03 A/B: Android-style chrome - top header, media dock and the
 /// bottom tab bar, replacing the desktop chrome while the mode is on.
 fn show_android_chrome(&mut self, ctx: &egui::Context) {
 egui::TopBottomPanel::bottom("android_tab_bar")
 .exact_height(56.0)
 .show_separator_line(false)
 .frame(egui::Frame::new().fill(egui::Color32::TRANSPARENT).inner_margin(egui::Margin::ZERO))
 .show(ctx, |ui| {
 let full = ui.max_rect();
 paint_glass_painter(&ui.painter().with_clip_rect(ctx.screen_rect()), full, 0.0, GlassTier::FloatingChrome, false);
 ui.painter().line_segment([full.left_top(), full.right_top()], egui::Stroke::new(1.0, rechord_pc::ui::theme::theme_tokens(ctx).border));
 let tabs = [
 (AppTab::Home, IconKind::Home, "Home"),
 (AppTab::Library, IconKind::LibraryGrid, "Library"),
 (AppTab::ParametricEq, IconKind::SlidersEq, "Equalizer"),
 (AppTab::Explore, IconKind::ExploreGrid, "Explore"),
 (AppTab::Settings, IconKind::SettingsGear, "Settings"),
 ];
 let w = ui.available_width() / tabs.len() as f32;
 let mut clicked: Option<AppTab> = None;
 ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
 ui.horizontal(|ui| {
 for (tab, icon, label) in tabs {
 let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(w, 56.0), egui::Sense::click());
 let sel = self.active_tab == tab;
 if sel {
 ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, rechord_pc::ui::theme::theme_tokens(ctx).accent);
 } else if resp.hovered() {
 ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, rechord_pc::ui::theme::theme_tokens(ctx).control_hover);
 }
 let tab_tokens = rechord_pc::ui::theme::theme_tokens(ctx);
 let fg = if sel { tab_tokens.accent_ink } else { tab_tokens.text_secondary };
 let icon_pos = egui::Pos2::new(rect.center().x, rect.center().y - 9.0);
 draw_icon(ui.painter(), icon, icon_pos, 11.0, fg);
 ui.painter().text(egui::Pos2::new(rect.center().x, rect.center().y + 9.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(10.5), fg);
 if resp.clicked() { clicked = Some(tab); }
 }
 });
 if let Some(t) = clicked { self.navigate_to(t); }
 });

 self.show_mobile_header(ctx);
 }

 /// v1.9 Mobile header: brand mark, centred search pill and the account
 /// avatar (matches Screenshots/sandbox_mobile_*). The section name is not
 /// repeated here - the tab bar already shows where you are.
 fn show_mobile_header(&mut self, ctx: &egui::Context) {
 let mut go_search = false;
 egui::TopBottomPanel::top("rechord_mobile_header")
 .exact_height(56.0)
 .show_separator_line(false)
 .frame(egui::Frame::new().fill(egui::Color32::TRANSPARENT).inner_margin(egui::Margin::ZERO))
 .show(ctx, |ui| {
 let full = ui.max_rect();
 paint_glass_painter(&ui.painter().with_clip_rect(ctx.screen_rect()), full, 0.0, GlassTier::FloatingChrome, false);
 let p = ui.painter().clone();
 p.line_segment(
 [egui::Pos2::new(full.left(), full.bottom() - 1.0), egui::Pos2::new(full.right(), full.bottom() - 1.0)],
 egui::Stroke::new(1.0, rechord_pc::ui::theme::theme_tokens(ctx).border),
 );
 let tex = self.rechord_icon_texture(ui.ctx());
 let mark = egui::Rect::from_center_size(egui::Pos2::new(36.0, full.center().y), egui::Vec2::splat(28.0));
 ui.put(mark, egui::Image::new((tex.id(), mark.size())).corner_radius(egui::CornerRadius::same(7)));
 p.text(
 egui::Pos2::new(61.0, full.center().y),
 egui::Align2::LEFT_CENTER,
 "ReChord",
 egui::FontId::proportional(18.5),
 rechord_pc::ui::theme::theme_tokens(ctx).text_primary,
 );
 {
 let title_right = 61.0 + p.layout_no_wrap("ReChord".to_string(), egui::FontId::proportional(18.5), egui::Color32::WHITE).size().x;
 let avatar_left = full.right() - 41.0 - 17.0;
 let min_left = title_right + 16.0;
 let max_right = avatar_left - 12.0;
 let target_pill_w = (full.width() * 0.36).clamp(380.0, 820.0);
 let pill_w = target_pill_w.min((max_right - min_left).max(120.0));
 let pill_left = (full.center().x - pill_w * 0.5).clamp(min_left, (max_right - pill_w).max(min_left));
 let pill = egui::Rect::from_min_size(
 egui::Pos2::new(pill_left, full.center().y - 17.5),
 egui::Vec2::new(pill_w, 35.0),
 );
 let resp = ui.interact(pill, ui.id().with("mobile_hdr_search"), egui::Sense::click());
 paint_glass_painter(&p, pill, 17.5, GlassTier::FloatingChrome, resp.hovered());
 { let ht = rechord_pc::ui::theme::theme_tokens(ctx);
 draw_icon(&p, IconKind::SearchGlass, egui::Pos2::new(pill.left() + 18.0, pill.center().y), 7.5, ht.text_secondary);
 p.text(egui::Pos2::new(pill.left() + 32.0, pill.center().y), egui::Align2::LEFT_CENTER, "Search songs, artists, albums…", egui::FontId::proportional(12.5), ht.text_muted); }
 if resp.clicked() { go_search = true; }
 }
 let av_c = egui::Pos2::new(full.right() - 41.0, full.center().y);
 if let Some(tex) = self.ytm_avatar_tex.as_ref().map(|t| t.id()) {
 paint_circular_texture(&p, av_c, 17.0, tex, egui::Color32::WHITE);
 } else {
 p.circle_filled(av_c, 17.0, egui::Color32::from_rgb(60, 76, 104));
 draw_icon(&p, IconKind::Person, av_c, 6.5, egui::Color32::WHITE);
 }
 p.circle_stroke(av_c, 17.0, egui::Stroke::new(1.0, rechord_pc::ui::theme::theme_tokens(ctx).border));
 p.circle_filled(av_c + egui::vec2(12.5, 12.5), 3.5, egui::Color32::from_rgb(46, 204, 113));
 });
 if go_search { self.navigate_to(AppTab::Search); }
 }

 /// v1.9 shared page header: title, centred search pill and profile avatar.
 fn page_header(&mut self, ui: &mut egui::Ui, title: &str, with_search: bool) {
    let theme_t = rechord_pc::ui::theme::theme_tokens(ui.ctx());
 if self.config.android_ui {
 return;
 }
 let mut go_search = false;
 let (row, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 35.0), egui::Sense::hover());
 let p = ui.painter().clone();
 let title_galley = p.layout_no_wrap(
 title.to_string(),
 egui::FontId::proportional(26.0),
 theme_t.text_primary,
 );
 let title_right = row.left() + title_galley.size().x;
 p.galley(
 egui::Pos2::new(row.left(), row.center().y - title_galley.size().y * 0.5),
 title_galley,
 theme_t.text_primary,
 );
 if with_search {
 // Keep the pill centred like the sandbox renders, but never let it
 // collide with the title or the avatar on narrow windows.
 let avatar_left = row.right() - 34.0;
 let min_left = title_right + 24.0;
 let max_right = avatar_left - 16.0;
 let target_pill_w = (row.width() * 0.36).clamp(380.0, 820.0);
 let pill_w = target_pill_w.min((max_right - min_left).max(120.0));
 let pill_left = (row.center().x - pill_w * 0.5).clamp(min_left, (max_right - pill_w).max(min_left));
 let pill = egui::Rect::from_min_size(
 egui::Pos2::new(pill_left, row.center().y - 17.5),
 egui::Vec2::new(pill_w, 35.0),
 );
 let resp = ui.interact(pill, ui.id().with("page_header_search"), egui::Sense::click());
 paint_glass_painter(&p, pill, 17.5, GlassTier::FloatingChrome, resp.hovered());
 draw_icon(&p, IconKind::SearchGlass, egui::Pos2::new(pill.left() + 18.0, pill.center().y), 7.5, theme_t.text_secondary);
 p.text(egui::Pos2::new(pill.left() + 32.0, pill.center().y), egui::Align2::LEFT_CENTER, "Search songs, albums, artists…", egui::FontId::proportional(12.5), theme_t.text_secondary);
 p.text(egui::Pos2::new(pill.right() - 12.0, pill.center().y), egui::Align2::RIGHT_CENTER, "Ctrl K", egui::FontId::proportional(10.5), theme_t.text_muted);
 if resp.clicked() { go_search = true; }
 }
 let av_c = egui::Pos2::new(row.right() - 17.0, row.center().y);
 if let Some(tex) = self.ytm_avatar_tex.as_ref().map(|t| t.id()) {
 paint_circular_texture(&p, av_c, 17.0, tex, egui::Color32::WHITE);
 } else {
 p.circle_filled(av_c, 17.0, egui::Color32::from_rgb(60, 76, 104));
 draw_icon(&p, IconKind::Person, av_c, 6.5, theme_t.text_primary);
 }
 p.circle_stroke(av_c, 17.0, egui::Stroke::new(1.0, theme_t.border));
 p.circle_filled(av_c + egui::vec2(12.5, 12.5), 3.5, egui::Color32::from_rgb(46, 204, 113));
 if go_search { self.navigate_to(AppTab::Search); }
 ui.add_space(6.0);
 }

 /// Android 1:1 Home: Your Listening Experience wallet cards + REPLAY'26 pill,
 /// Taste-Ranked Top Picks for You, full multi-page YouTube Music Home shelves
 /// (Forgotten favorites, Song mixes 3x4 grid, Listen together, Music videos,
 /// New releases), and Recently Played.
 fn show_home_tab(&mut self, ui: &mut egui::Ui, nav: &mut NavHeader) {
    let theme_t = rechord_pc::ui::theme::theme_tokens(ui.ctx());
 let _ = nav;
 let albums = rechord_pc::ui::library_view::cached_album_groups(ui.ctx(), &self.library);
 let replay_summary = rechord_pc::ui::replay_experience::cached_replay_summary(
 ui.ctx(),
 &self.library,
 &self.listening_history,
 &self.config.listen_together_nickname,
 );
 let recent_sig = (self.library.tracks.len(), self.listening_history.events.len(), replay_summary.total_plays);
 let recent_cache_id = egui::Id::new("rechord_home_cached_recents");
 let recent_arc: std::sync::Arc<Vec<TrackEntry>> = if let Some((sig, arc)) = ui
 .ctx()
 .data(|d| d.get_temp::<((usize, usize, u32), std::sync::Arc<Vec<TrackEntry>>)>(recent_cache_id))
 .filter(|(sig, _)| *sig == recent_sig)
 {
 arc
 } else {
 let mut v: Vec<TrackEntry> = self
 .library
 .tracks
 .iter()
 .filter(|t| t.last_played_epoch_secs > 0)
 .cloned()
 .collect();
 v.sort_by(|a, b| b.last_played_epoch_secs.cmp(&a.last_played_epoch_secs));
 v.truncate(12);
 let arc = std::sync::Arc::new(v);
 ui.ctx().data_mut(|d| d.insert_temp(recent_cache_id, (recent_sig, std::sync::Arc::clone(&arc))));
 arc
 };
 let recent: &[TrackEntry] = &recent_arc;
 let favorites: Vec<TrackEntry> = Vec::new();

 let (mut cover_req, open_album, mut play_list, mut queue_tracks): (Vec<(String, TrackEntry)>, Option<String>, Option<(Vec<TrackEntry>, bool)>, Option<Vec<TrackEntry>>) = (Vec::new(), None, None, None);
 let mut ytm_cover_req: Vec<(String, String)> = Vec::new();
 let mut home_play: Option<YtmSearchItem> = None;
 let mut home_play_all: Option<Vec<YtmSearchItem>> = None;

 if !self.home_ytm_loaded && !self.home_ytm_loading {
 self.spawn_home_ytm_feed();
 }

 self.page_header(ui, "Home", true);

 let sb_edge = egui::Rect::from_min_max(
 egui::Pos2::new(ui.max_rect().right() - 10.0, ui.max_rect().top()),
 egui::Pos2::new(ui.max_rect().right(), ui.max_rect().bottom()),
 );
 egui::ScrollArea::vertical().id_salt("v19_home_scroll").auto_shrink([false, false]).scroll_bar_rect(sb_edge).show(ui, |ui| {
 let covers = &self.library_cover_tex;

 // 1. YOUR LISTENING EXPERIENCE (4 Wallet-Proportioned Cards + REPLAY'26 ▶ Pill)
 if let Some(slide) = rechord_pc::ui::replay_experience::show_listening_experience_shelf(
 ui,
 &replay_summary,
 &self.palette,
 true,
 ) {
 self.replay_modal.open = true;
 self.replay_modal.active_slide = slide;
 }
 ui.add_space(16.0);

 // 2. TOP PICKS FOR YOU (Taste-Ranked Local & Hybrid Affinity Engine)
 let top_picks = rechord_pc::ui::replay_experience::compute_top_picks(&self.library, &albums, &replay_summary);
 if !top_picks.is_empty() {
 let mut rp_act = rechord_pc::ui::replay_experience::ReplayUiActions::default();
 rechord_pc::ui::replay_experience::show_top_picks_shelf(
 ui,
 &top_picks,
 &mut self.home_rec_offset,
 covers,
 &self.palette,
 &mut rp_act,
 );
 for req in rp_act.cover_requests {
 if cover_req.len() < 12 && !cover_req.iter().any(|(k, _)| k == &req.0) {
 cover_req.push(req);
 }
 }
 if let Some(pl) = rp_act.play_tracks { play_list = Some(pl); }
 if let Some(qt) = rp_act.queue_tracks { queue_tracks = Some(qt); }
 ui.add_space(18.0);
 }

 // 3. YOUTUBE MUSIC HOME FEED (Forgotten favorites, Song mixes 3x4 grid,
 //    Listen together, Music videos for you, New releases, Listen again...)
 if self.home_ytm_loading || !self.home_ytm_status.is_empty() {
 ui.horizontal(|ui| {
 ui.label(egui::RichText::new(&self.home_ytm_status).size(12.0).color(theme_t.text_secondary));
 if !self.home_ytm_loading && ui.small_button("Refresh feed").clicked() {
 self.home_ytm_loaded = false;
 self.home_ytm_status.clear();
 }
 });
 ui.add_space(10.0);
 }

 for si in 0..self.home_ytm_sections.len() {
 let layout = self.home_ytm_sections[si].layout;
 let total = self.home_ytm_sections[si].items.len();
 if total == 0 { continue; }
 if self.home_ytm_offsets.len() <= si { self.home_ytm_offsets.push(0); }

 let avail_w = (ui.available_width() - rechord_pc::ui::SCROLLBAR_GUTTER).max(320.0);
 let step_items = match layout {
 YtmShelfLayout::List4Row => {
 let cols = ((avail_w / 320.0).floor() as usize).clamp(1, 3);
 cols * 4
 }
 YtmShelfLayout::VideoWide => (((avail_w + 14.0) / (248.0 + 14.0)).floor() as usize).max(1),
 YtmShelfLayout::Card => (((avail_w + 14.0) / (156.0 + 14.0)).floor() as usize).max(1),
 };
 let max_off = total.saturating_sub(step_items);
 let off = self.home_ytm_offsets[si].min(max_off);
 self.home_ytm_offsets[si] = off;

 if !self.home_ytm_sections[si].strapline.is_empty() {
 ui.label(
 egui::RichText::new(self.home_ytm_sections[si].strapline.to_uppercase())
 .size(10.0)
 .strong()
 .color(theme_t.text_muted),
 );
 }
 ui.horizontal(|ui| {
 ui.label(
 egui::RichText::new(&self.home_ytm_sections[si].title)
 .size(20.0)
 .strong()
 .color(theme_t.text_primary),
 );
 ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
 ui.add_space(rechord_pc::ui::SCROLLBAR_GUTTER);
                    if max_off > 0 {
 if rec_nav_btn(ui, "›") {
 self.home_ytm_offsets[si] = if off + 1 <= max_off { (off + step_items.max(1)).min(max_off) } else { 0 };
 }
 ui.add_space(4.0);
 if rec_nav_btn(ui, "‹") {
 self.home_ytm_offsets[si] = if off > 0 { off.saturating_sub(step_items.max(1)) } else { max_off };
 }
 ui.add_space(6.0);
 }
 if matches!(layout, YtmShelfLayout::List4Row | YtmShelfLayout::VideoWide) {
                        if rechord_pc::ui::play_all_pill_button(ui, &format!("home_play_all_{si}"), "Play all") {
                            home_play_all = Some(self.home_ytm_sections[si].items.clone());
                        }
                    }
 });
 });
 ui.add_space(8.0);

 match layout {
 YtmShelfLayout::List4Row => {
 // 3-column × 4-row Song mixes grid matching YouTube Music & ReChord Android!
 let cols = ((avail_w / 320.0).floor() as usize).clamp(1, 3);
 let col_gap = 16.0;
 let col_w = ((avail_w - col_gap * (cols as f32 - 1.0)) / cols as f32).max(200.0);
 let slice: Vec<YtmSearchItem> = self.home_ytm_sections[si]
 .items
 .iter()
 .skip(off)
 .take(cols * 4)
 .cloned()
 .collect();
 ui.horizontal(|ui| {
 ui.spacing_mut().item_spacing.x = col_gap;
 for col_idx in 0..cols {
 ui.vertical(|ui| {
 ui.spacing_mut().item_spacing.y = 8.0;
 for row_idx in 0..4 {
 let item_idx = col_idx * 4 + row_idx;
 let Some(it) = slice.get(item_idx) else { break };
 let (r_rect, r_resp) = ui.allocate_exact_size(egui::Vec2::new(col_w, 50.0), egui::Sense::click());
 let p = ui.painter();
 if r_resp.hovered() {
 p.rect_filled(r_rect, egui::CornerRadius::same(8), theme_t.control_hover);
 }
 let th = egui::Rect::from_min_size(r_rect.min + egui::vec2(2.0, 2.0), egui::Vec2::splat(46.0));
 if let Some(tex) = self.explore_ui.card_textures.get(&it.video_id) {
 p.image(tex.id(), th, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
 } else {
 p.rect_filled(th, egui::CornerRadius::same(6), theme_t.surface_card_hover);
 draw_icon(p, IconKind::MusicNote, th.center(), 8.0, egui::Color32::from_white_alpha(140));
 if let Some(url) = &it.thumbnail_url {
 let key = format!("feat:{}", it.video_id);
 if ytm_cover_req.len() < 16 && !ytm_cover_req.iter().any(|(k, _)| k == &key) {
 ytm_cover_req.push((key, url.clone()));
 }
 }
 }
 let tx = th.right() + 10.0;
 let tw = (r_rect.right() - 6.0 - tx).max(32.0);
 p.text(
 egui::Pos2::new(tx, r_rect.top() + 7.0),
 egui::Align2::LEFT_TOP,
 truncate_to_width(p, &it.title, egui::FontId::proportional(13.0), tw),
 egui::FontId::proportional(13.0),
 theme_t.text_primary,
 );
 p.text(
 egui::Pos2::new(tx, r_rect.top() + 26.0),
 egui::Align2::LEFT_TOP,
 truncate_to_width(p, &it.artist, egui::FontId::proportional(11.0), tw),
 egui::FontId::proportional(11.0),
 theme_t.text_muted,
 );
 if r_resp.clicked() {
 home_play = Some(it.clone());
 }
 }
 });
 }
 });
 }
 YtmShelfLayout::VideoWide => {
 // 16:9 widescreen cards (Listen together stations & Music videos for you)
 let (cw, ch) = (248.0_f32, 140.0_f32);
 let is_station_shelf = self.home_ytm_sections[si].strapline.to_ascii_lowercase().contains("station")
 || self.home_ytm_sections[si].title.to_ascii_lowercase().contains("listen together");
 ui.horizontal(|ui| {
 ui.spacing_mut().item_spacing.x = 14.0;
 for it in self.home_ytm_sections[si].items.iter().skip(off).take(step_items) {
 let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(cw, ch + 46.0), egui::Sense::click());
 let thumb = egui::Rect::from_min_size(rect.min, egui::Vec2::new(cw, ch));
 let p = ui.painter();
 if let Some(tex) = self.explore_ui.card_textures.get(&it.video_id) {
 p.image(tex.id(), thumb, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
 } else {
 p.rect_filled(thumb, egui::CornerRadius::same(10), theme_t.surface_card_hover);
 if let Some(url) = &it.thumbnail_url {
 let key = format!("feat:{}", it.video_id);
 if ytm_cover_req.len() < 16 && !ytm_cover_req.iter().any(|(k, _)| k == &key) {
 ytm_cover_req.push((key, url.clone()));
 }
 }
 }
 // Centered play overlay glyph like YouTube Music video/station cards
 p.circle_filled(thumb.center(), 18.0, egui::Color32::from_black_alpha(120));
 draw_icon(p, IconKind::Play, thumb.center(), 8.0, theme_t.text_primary);
 if resp.hovered() {
 p.rect_stroke(thumb, egui::CornerRadius::same(10), egui::Stroke::new(1.5, self.palette.accent), egui::StrokeKind::Inside);
 }
 p.text(
 egui::Pos2::new(rect.left(), thumb.bottom() + 6.0),
 egui::Align2::LEFT_TOP,
 truncate_to_width(p, &it.title, egui::FontId::proportional(12.5), cw - 2.0),
 egui::FontId::proportional(12.5),
 theme_t.text_primary,
 );
 let mut sub_x = rect.left();
 if is_station_shelf {
 let badge_r = egui::Rect::from_min_size(egui::Pos2::new(sub_x, thumb.bottom() + 25.0), egui::Vec2::new(46.0, 14.0));
 p.rect_filled(badge_r, egui::CornerRadius::same(3), egui::Color32::from_rgb(218, 28, 36));
 p.text(badge_r.center(), egui::Align2::CENTER_CENTER, "STATION", egui::FontId::proportional(8.5), theme_t.text_primary);
 sub_x += 52.0;
 }
 p.text(
 egui::Pos2::new(sub_x, thumb.bottom() + 25.0),
 egui::Align2::LEFT_TOP,
 truncate_to_width(p, &it.artist, egui::FontId::proportional(11.0), (rect.right() - sub_x).max(24.0)),
 egui::FontId::proportional(11.0),
 theme_t.text_muted,
 );
 if resp.clicked() {
 home_play = Some(it.clone());
 }
 }
 });
 }
 YtmShelfLayout::Card => {
 // Square rounded cards (Forgotten favorites, New releases, Mixed for you, Albums)
 let side = 156.0_f32;
 ui.horizontal(|ui| {
 ui.spacing_mut().item_spacing.x = 14.0;
 for it in self.home_ytm_sections[si].items.iter().skip(off).take(step_items) {
 let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(side, side + 44.0), egui::Sense::click());
 let thumb = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(side));
 let p = ui.painter();
 if let Some(tex) = self.explore_ui.card_textures.get(&it.video_id) {
 p.image(tex.id(), thumb, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
 } else {
 p.rect_filled(thumb, egui::CornerRadius::same(10), theme_t.surface_card_hover);
 draw_icon(p, IconKind::Disc, thumb.center(), 14.0, egui::Color32::from_white_alpha(115));
 if let Some(url) = &it.thumbnail_url {
 let key = format!("feat:{}", it.video_id);
 if ytm_cover_req.len() < 16 && !ytm_cover_req.iter().any(|(k, _)| k == &key) {
 ytm_cover_req.push((key, url.clone()));
 }
 }
 }
 p.rect_stroke(
 thumb,
 egui::CornerRadius::same(10),
 egui::Stroke::new(if resp.hovered() { 1.5 } else { 1.0 }, if resp.hovered() { self.palette.accent } else { theme_t.border }),
 egui::StrokeKind::Inside,
 );
 p.text(
 egui::Pos2::new(rect.left(), thumb.bottom() + 6.0),
 egui::Align2::LEFT_TOP,
 truncate_to_width(p, &it.title, egui::FontId::proportional(12.5), side - 2.0),
 egui::FontId::proportional(12.5),
 theme_t.text_primary,
 );
 p.text(
 egui::Pos2::new(rect.left(), thumb.bottom() + 24.0),
 egui::Align2::LEFT_TOP,
 truncate_to_width(p, &it.artist, egui::FontId::proportional(11.0), side - 2.0),
 egui::FontId::proportional(11.0),
 theme_t.text_muted,
 );
 if resp.clicked() {
 home_play = Some(it.clone());
 }
 }
 });
 }
 }
 ui.add_space(20.0);
 }

 ui.label(egui::RichText::new("RECENTLY PLAYED").size(11.5).strong().color(theme_t.text_muted));
 ui.add_space(6.0);
 if recent.is_empty() {
 ui.label(egui::RichText::new("Nothing played yet - songs you play will appear here.").size(12.5).color(theme_t.text_muted));
 } else {
 // Exactly the Albums-view tile: 168px card, 108px sleeve, title + artist.
 let (card_w, gap) = (168.0_f32, 12.0_f32);
 let cols = (((ui.available_width() + gap) / (card_w + gap)).floor() as usize).max(1);
 let mut shelf_clicked: Option<TrackEntry> = None;
 for chunk in recent.chunks(cols) {
 ui.horizontal(|ui| {
 ui.spacing_mut().item_spacing.x = gap;
 for tr in chunk {
 let sleeve_side = if self.config.unfolding_vinyl_sleeves { ((card_w - 24.0) * 3.0 / 4.0).max(60.0) } else { (card_w - 24.0).max(60.0) };
 let (card, resp) = ui.allocate_exact_size(egui::Vec2::new(card_w, sleeve_side + 60.0), egui::Sense::click());
 let p = ui.painter();
 paint_glass_painter(p, card, 10.0, GlassTier::Card, resp.hovered());
 let sleeve = egui::Rect::from_min_size(card.min + egui::Vec2::new(12.0, 12.0), egui::Vec2::splat(sleeve_side));
 let key = format!("{}|{}|{}", tr.album.trim().to_lowercase(), primary_artist_name(&tr.artist).trim().to_lowercase(), tr.year.clone().unwrap_or_default());
 let cover_id = covers.get(&key).map(|t| t.id());
 if cover_id.is_none() && cover_req.len() < 12 && !cover_req.iter().any(|(k, _)| k == &key) {
 cover_req.push((key.clone(), tr.clone()));
 }
 paint_sleeve(p, sleeve, cover_id, &tr.title.chars().next().unwrap_or('R').to_string(), RECHORD_ORANGE.gamma_multiply(0.8), egui::Color32::from_rgb(70, 40, 130), &self.palette);
 // Names stop at the record's right edge: the ellipsis ends exactly
 // where the vinyl sticking out of the sleeve ends.
 let name_max_w = (sleeve.right() + sleeve_side / 3.0 - (card.left() + 12.0)).max(30.0);
 p.text(egui::Pos2::new(card.left() + 12.0, sleeve.bottom() + 8.0), egui::Align2::LEFT_TOP, truncate_to_width(p, &tr.title, egui::FontId::proportional(12.5), name_max_w), egui::FontId::proportional(12.5), theme_t.text_primary);
 p.text(egui::Pos2::new(card.left() + 12.0, sleeve.bottom() + 25.0), egui::Align2::LEFT_TOP, truncate_to_width(p, &primary_artist_name(&tr.artist), egui::FontId::proportional(10.5), name_max_w), egui::FontId::proportional(10.5), theme_t.text_muted);
 if resp.clicked() { shelf_clicked = Some(tr.clone()); }
 }
 });
 ui.add_space(8.0);
 }
 if let Some(tr) = shelf_clicked { play_list = Some((vec![tr], false)); }
 // Quality badge drawn after the loop so the painter borrow is over.
 }
 });
 for (key, track) in cover_req { self.spawn_library_cover_load(key, &track); }
 for (key, url) in ytm_cover_req { self.spawn_cover_download(key, url); }
 if let Some(batch) = home_play_all {
 if let Some(first) = batch.first().cloned() {
 self.pending_play_all_tail = batch
 .into_iter()
 .skip(1)
 .filter(|i| !i.video_id.starts_with("browse:") && !i.video_id.starts_with("playlist:"))
 .take(24)
 .collect();
 self.spawn_play_ytm_item(first);
 }
 }
 if let Some(item) = home_play { self.spawn_play_ytm_item(item); }
 if let Some(k) = open_album { self.library_ui.open_section(LibrarySection::Albums); self.library_ui.open_album_page(k); self.navigate_to(AppTab::Library); }
 if let Some(tracks) = queue_tracks { for tr in tracks { self.player.enqueue_back(tr); } }
 if let Some((tracks, shuffle)) = play_list {
 if !tracks.is_empty() {
 self.video_engine.stop();
 self.player.play_queue(tracks, 0);
 if shuffle { self.player.enable_smart_shuffle_sync(); }
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 let _ = favorites;
 }

 /// v1.9 Now Playing: the album art as the record, tonearm parked when
 /// paused, and a single transport row (matches sandbox_classic_02).
 fn show_now_playing_v19(&mut self, ui: &mut egui::Ui, snap: &PipelineSnapshot, progress_01: f32, elapsed_str: &str, duration_str: &str) -> rechord_pc::ui::vinyl_now_playing::NowPlayingActions {
 use rechord_pc::ui::vinyl_now_playing::NowPlayingActions;
 let mut act = NowPlayingActions::default();
 let cur = self.player.current_track().cloned();
 let title = cur.as_ref().map(|t| t.title.clone()).unwrap_or_else(|| "Nothing playing".into());
 let artist = cur.as_ref().map(|t| t.artist.clone()).unwrap_or_default();
 let album = cur.as_ref().map(|t| t.album.clone()).unwrap_or_default();
 let cover = self.album_egui_tex.as_ref().map(|t| t.id());
 let is_playing = self.player.is_playing;
 let shuffle = self.player.shuffle;
 let repeat = self.player.repeat;
 let volume = self.player.volume_01;
 let orange = RECHORD_ORANGE;

 self.page_header(ui, "Now Playing", false);
 ui.add_space(6.0);

 let disc_side = ((ui.available_height() - 250.0).min(ui.available_width() - 140.0)).clamp(180.0, 440.0);
 let (row, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), disc_side), egui::Sense::hover());
 let center = row.center();
 let radius = disc_side * 0.5 - 10.0;
 {
 let p = ui.painter();
 p.circle_filled(center, radius, egui::Color32::from_rgb(22, 20, 32));
 if let Some(tex) = cover { paint_circular_texture(p, center, radius * 0.97, tex, egui::Color32::WHITE); }
 for i in 1..=10 {
 p.circle_stroke(center, radius * (0.45 + i as f32 * 0.052), egui::Stroke::new(1.0, egui::Color32::from_white_alpha(if i % 2 == 0 { 9 } else { 5 })));
 }
 p.circle_stroke(center, radius, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(20)));
 p.circle_filled(center, radius * 0.13, egui::Color32::from_rgb(14, 12, 20));
 p.circle_stroke(center, radius * 0.13, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(40)));
 p.circle_filled(center, radius * 0.035, egui::Color32::from_rgb(8, 6, 14));
 // Tonearm: rests on the record while playing, parked outside when paused.
 let pivot = center + egui::vec2(radius * 0.74, -radius * 0.76);
 let needle = if is_playing { center + egui::vec2(radius * 0.28, -radius * 0.16) } else { center + egui::vec2(radius * 1.02, radius * 0.12) };
 p.line_segment([pivot, needle], egui::Stroke::new(4.0, egui::Color32::from_gray(150)));
 p.line_segment([pivot, needle], egui::Stroke::new(1.2, egui::Color32::from_white_alpha(160)));
 p.circle_filled(pivot, radius * 0.05, egui::Color32::from_gray(190));
 p.circle_filled(pivot, radius * 0.025, egui::Color32::from_gray(110));
 }

 ui.add_space(8.0);
 ui.vertical_centered(|ui| {
 ui.label(egui::RichText::new(&title).size(24.0).strong().color(egui::Color32::WHITE));
 if !artist.is_empty() {
 ui.label(egui::RichText::new(format!("{artist} · {album}")).size(13.5).color(egui::Color32::from_gray(175)));
 }
 ui.add_space(6.0);

 // Format line: quality sticker, technical summary, output chip.
 ui.horizontal(|ui| {
 let total = 560.0_f32.min(ui.available_width() - 30.0);
 ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
 let badge = egui::Rect::from_center_size(ui.cursor().min + egui::vec2(12.0, 11.0), egui::Vec2::splat(24.0));
 paint_source_quality(ui, badge, &snap.container_format, snap.source_bit_depth, snap.source_sample_rate, &self.badges);
 ui.add_space(30.0);
 let fmt = if snap.source_sample_rate > 0 {
 format!("{} · {}-bit · {:.1} kHz · Bit-Perfect",
 snap.container_format.to_uppercase(),
 snap.source_bit_depth.unwrap_or(24),
 snap.source_sample_rate as f32 / 1000.0)
 } else { snap.container_format.to_uppercase() };
 ui.label(egui::RichText::new(fmt).size(11.5).color(egui::Color32::from_gray(170)));
 ui.add_space(6.0);
 if cur.is_some() {
 let backend = match snap.backend {
 rechord_pc::audio::telemetry::OutputBackend::WasapiExclusivePolled
 | rechord_pc::audio::telemetry::OutputBackend::WasapiExclusiveEvents => "WASAPI Exclusive",
 rechord_pc::audio::telemetry::OutputBackend::CoreAudioHog => "CoreAudio Hog",
 rechord_pc::audio::telemetry::OutputBackend::AlsaDirect => "ALSA Direct",
 rechord_pc::audio::telemetry::OutputBackend::SharedOsMixer => "WASAPI Shared",
 };
 let chip = egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::new(112.0, 22.0));
 ui.painter().rect_filled(chip, egui::CornerRadius::same(11), egui::Color32::from_rgba_unmultiplied(30, 48, 76, 120));
 ui.painter().rect_stroke(chip, egui::CornerRadius::same(11), egui::Stroke::new(1.0, egui::Color32::from_rgb(64, 96, 140)), egui::StrokeKind::Inside);
 ui.painter().text(chip.center(), egui::Align2::CENTER_CENTER, backend, egui::FontId::proportional(10.0), egui::Color32::from_rgb(190, 220, 245));
 ui.allocate_exact_size(egui::Vec2::new(112.0, 22.0), egui::Sense::hover());
 }
 });
 ui.add_space(10.0);

 // Transport.
 ui.horizontal(|ui| {
 let slots = 5;
 let span = 60.0;
 let total = span * slots as f32;
 ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
 let mut small = |ui: &mut egui::Ui, salt: u8, kind: IconKind, active: bool, tip: &str| -> bool {
 let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(span), egui::Sense::click());
 let resp = resp.on_hover_text(tip);
 if resp.hovered() { ui.painter().circle_filled(r.center(), 15.0, egui::Color32::from_white_alpha(12)); }
 draw_icon(ui.painter(), kind, r.center(), 9.0, if active { orange } else { egui::Color32::from_gray(200) });
 let _ = salt;
 resp.clicked()
 };
 if small(ui, 0, IconKind::Shuffle, shuffle, "Shuffle") { act.toggle_shuffle = true; }
 if small(ui, 1, IconKind::PrevTrack, false, "Previous track") { act.prev_track = true; }
 let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(span), egui::Sense::click());
 let resp = resp.on_hover_text("Play / Pause");
 ui.painter().circle_filled(r.center(), 23.0, egui::Color32::WHITE);
 draw_icon(ui.painter(), if is_playing { IconKind::Pause } else { IconKind::Play }, r.center(), if is_playing { 10.0 } else { 11.5 }, egui::Color32::from_rgb(14, 18, 30));
 if resp.clicked() { act.toggle_play = true; }
 if small(ui, 3, IconKind::NextTrack, false, "Next track") { act.next_track = true; }
 if small(ui, 4, IconKind::from_repeat_mode(repeat), repeat != RepeatMode::Off, repeat.label()) { act.cycle_repeat = true; }
 });
 ui.add_space(6.0);

 // Secondary controls: output, lyrics, room, queue, volume.
 ui.horizontal(|ui| {
 let span = 40.0;
 let total = span * 5.0 + 120.0;
 ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
 let mut btn = |ui: &mut egui::Ui, salt: u8, kind: IconKind, active: bool, tip: &str| -> bool {
 let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(span), egui::Sense::click());
 let resp = resp.on_hover_text(tip);
 if resp.hovered() { ui.painter().circle_filled(r.center(), 13.0, egui::Color32::from_white_alpha(10)); }
 draw_icon(ui.painter(), kind, r.center(), 8.0, if active { orange } else { egui::Color32::from_gray(170) });
 let _ = salt;
 resp.clicked()
 };
 if btn(ui, 0, IconKind::Headphones, true, "Audio Output") { act.open_audio_output = true; }
 if btn(ui, 1, IconKind::LyricsBubble, false, "See Lyrics") { act.toggle_lyrics_drawer = true; }
 if btn(ui, 2, IconKind::PeopleGroup, false, "Listening Room") { act.open_listen_together = true; }
 if btn(ui, 3, IconKind::QueueList, false, "Play Queue") { act.toggle_queue_drawer = true; }
 ui.add_space(10.0);
 let (vol, vresp) = ui.allocate_exact_size(egui::Vec2::new(110.0, 14.0), egui::Sense::click_and_drag());
 let line = egui::Rect::from_center_size(vol.center(), egui::Vec2::new(vol.width(), 4.0));
 ui.painter().rect_filled(line, egui::CornerRadius::same(2), egui::Color32::from_rgb(40, 56, 88));
 ui.painter().rect_filled(egui::Rect::from_min_size(line.min, egui::Vec2::new(line.width() * volume.clamp(0.0, 1.0), line.height())), egui::CornerRadius::same(2), orange);
 if (vresp.clicked() || vresp.dragged()) && vresp.interact_pointer_pos().is_some() {
 act.volume_changed = Some(((vresp.interact_pointer_pos().unwrap().x - line.left()) / line.width()).clamp(0.0, 1.0));
 }
 });
 });
 act
 }

 fn start_spotify_import(&mut self, url: String) {
 self.settings_ui.spotify_status = "Importing Spotify playlist...".into();
 let tx = self.bg_tx.clone();
 let token = self.vault.spotify_access_token.clone();
 thread::spawn(move || {
 let res = import_spotify_playlist(&url, &token).map(|(n, list)| {
 (n, list.into_iter().map(|t| (t.title, t.artist, t.album)).collect())
 });
 let _ = tx.send(BgTaskResult::SpotifyImported(res));
 });
 }

 fn rechord_icon_texture(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
 if let Some(tex) = &self.rechord_icon_tex { return tex.clone(); }
 let tex = match image::load_from_memory(include_bytes!("../assets/rechord_icon.png")) {
 Ok(img) => {
 let rgba = img.to_rgba8();
 ctx.load_texture("rechord_app_icon", egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()), egui::TextureOptions::LINEAR)
 }
 Err(_) => ctx.load_texture("rechord_app_icon", egui::ColorImage::from_rgba_unmultiplied([1, 1], &[0, 0, 0, 0]), egui::TextureOptions::LINEAR),
 };
 self.rechord_icon_tex = Some(tex.clone());
 tex
 }

 fn navigate_to(&mut self, tab: AppTab) {
 if self.active_tab != tab {
 self.show_audio_output = false;
 self.nav_back.push(self.active_tab);
 if self.nav_back.len() > 32 {
 self.nav_back.remove(0);
 }
 self.nav_forward.clear();
 self.active_tab = tab;
 }
 }

 /// v1.05 rebuild: Back/Forward first walk the Media Library sub-menu
 /// history; only when it is empty do they fall back to tab history.
 fn go_back(&mut self) {
 // Sub-menus always unwind first (album/artist page -> category -> Browse),
 // and only then does Back walk the main tabs.
 if self.active_tab == AppTab::Library {
 if self.library_ui.sub_back() { return; }
 if !self.library_ui.browse_landing {
 self.library_ui.browse_landing = true;
 self.library_ui.browse_genres = false;
 self.library_ui.browse_years = false;
 self.library_ui.browse_folders = false;
 return;
 }
 }
 self.navigate_back();
 }
 fn go_forward(&mut self) {
 if self.active_tab == AppTab::Library && self.library_ui.sub_forward() { return; }
 self.navigate_forward();
 }

 fn navigate_back(&mut self) {
 if let Some(prev) = self.nav_back.pop() {
 self.nav_forward.push(self.active_tab);
 self.active_tab = prev;
 }
 }

 fn navigate_forward(&mut self) {
 if let Some(next) = self.nav_forward.pop() {
 self.nav_back.push(self.active_tab);
 self.active_tab = next;
 }
 }

 /// v1.06 rebuild: persistent artist-photo cache path. Hashing the name keeps
 /// it collision-free on disk while the readable slug keeps it debuggable.
 fn artist_photo_cache_path(name: &str) -> PathBuf {
 use std::hash::{Hash, Hasher};
 let mut h = std::collections::hash_map::DefaultHasher::new();
 name.trim().to_lowercase().hash(&mut h);
 let slug: String = name.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(40).collect();
 data_root_dir().join("cache").join("artists").join(format!("{slug}_{:08x}.img", h.finish() as u32))
 }

 /// Persistent art cache, one file per entity, sorted by image kind:
 /// `cache/art/<kind>/<slug>_<hash>.img`.
 /// Kinds follow the 12 library categories and are shared where the intent is
 /// the same: `album` serves Albums / Songs / Videos / Recently Added /
 /// Recently Played / Most Played (a song's image IS its album art), `artist`
 /// serves Artists and Album Artists (one photo per artist, reused by every
 /// album), `playlist` serves Playlists. Genres / Years / Folders draw
 /// generated tiles and need no art.
 ///
 /// IMMUTABLE RULE: once an entry exists it is the source of truth. It is
 /// never re-synced or replaced - a cache entry is only ever created when it
 /// does not exist yet, even if two providers would disagree about the photo.
 fn art_cache_path(kind: &str, key: &str) -> PathBuf {
 use std::hash::{Hash, Hasher};
 let mut h = std::collections::hash_map::DefaultHasher::new();
 key.trim().to_lowercase().hash(&mut h);
 let slug: String = key.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(40).collect();
 data_root_dir().join("cache").join("art").join(kind).join(format!("{slug}_{:08x}.img", h.finish() as u32))
 }

 /// v1.06.02: pulls an artist's YouTube Music photo and caches it as a texture.
 /// Identity is `artist_key`, so spelling variants share one photo; a photo
 /// that is already cached is never queried or replaced again.
 fn spawn_artist_photo_load(&mut self, artist: &str) {
 if self.cover_pending.len() >= 24 { return; }
 let name = artist.trim().to_string();
 let photo_key = artist_key(&name);
 if name.is_empty() || self.artist_photo_tex.contains_key(&photo_key) { return; }
 let key = format!("artistphoto:{photo_key}");
 if self.cover_pending.contains(&key) || self.cover_failed.contains(&key) { return; }
 self.cover_pending.insert(key.clone());
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 thread::spawn(move || {
 let cache_file = Self::artist_photo_cache_path(&photo_key);
 let result = (|| -> Result<(u32, u32, Vec<u8>), String> {
 // Disk cache first: an artist image is pulled once, not every launch.
 let bytes = match std::fs::read(&cache_file) {
 Ok(b) if !b.is_empty() => b,
 _ => {
 let url = search_youtube_music_artist_photo(&name, &cookie).ok_or("no YouTube Music artist photo")?;
 let resp = ureq::get(&url).call().map_err(|e| e.to_string())?;
 let mut bytes = Vec::new();
 std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| e.to_string())?;
 // Persist immediately so a newly discovered artist never lags again.
 if let Some(dir) = cache_file.parent() { let _ = std::fs::create_dir_all(dir); }
 let _ = std::fs::write(&cache_file, &bytes);
 bytes
 }
 };
 let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.thumbnail(160, 160);
 let rgba = img.to_rgba8();
 Ok((rgba.width(), rgba.height(), rgba.into_raw()))
 })();
 let _ = tx.send(BgTaskResult::CoverDownloaded { key, result });
 });
 }

 /// Pre-loads every album cover and artist photo into memory with bounded
 /// concurrency: the art cache is complete before the UI needs it and nothing
 /// is offloaded until the app closes.

    fn spawn_story_snippet_export(&mut self) {
        if self.library_scanning || self.loading_job_label.is_some() {
            self.search_ui.status_text = "Another background job is already running.".into();
            return;
        }
        let Some(track) = self.player.current_track().cloned() else {
            self.search_ui.status_text = "Play a song first to share a 9:16 Story snippet.".into();
            return;
        };
        let snippets_dir = self.config.effective_snippets_dir_for(&self.library.watched_folders);
        let pos_ms = self.player.position_ms();
        let dur_ms = self.player.duration_ms();
        let start_secs = pos_ms as f64 / 1000.0;
        let frame_style = match self.layout {
            PlayerLayout::Cassette => rechord_pc::video::snippet_exporter::SnippetFrameStyle::Cassette,
            PlayerLayout::Poster => rechord_pc::video::snippet_exporter::SnippetFrameStyle::Poster,
            PlayerLayout::Speaker => rechord_pc::video::snippet_exporter::SnippetFrameStyle::Speaker,
            PlayerLayout::Vinyl => rechord_pc::video::snippet_exporter::SnippetFrameStyle::Vinyl,
        };
        let snap = self
            .player
            .telemetry
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let source_label = if track.source_label.trim().is_empty() {
            snap.source_label.clone()
        } else {
            track.source_label.clone()
        };
        let lyric_line = if self.lyrics.lines.is_empty() {
            String::new()
        } else {
            let (lead, rest) = self.lyrics.active_preview_split(
                pos_ms,
                self.config.lyrics_offset_ms,
                self.config.romanize_cjk_lyrics,
            );
            format!("{} {}", lead.trim(), rest.trim()).trim().to_string()
        };
        let fmt_mm_ss = |ms: u64| -> String {
            let s = ms / 1000;
            format!("{}:{:02}", s / 60, s % 60)
        };
        let req = rechord_pc::video::snippet_exporter::SnippetExportRequest {
            track: track.clone(),
            start_secs,
            duration_secs: 15,
            output_dir: snippets_dir,
            cover_rgba: self.current_cover_rgba.clone(),
            frame_style,
            source_label,
            tech_line: snap.tech_strip_line(),
            quality_label: snap.quality_tier_label().to_string(),
            lyric_line,
            elapsed_str: fmt_mm_ss(pos_ms),
            duration_str: fmt_mm_ss(dur_ms),
            progress_01: self.player.progress_01(),
            volume_01: self.player.volume_01,
            vinyl_full_art: self.vinyl.finish == VinylFinish::PictureDisc,
            cassette_full_art: self.vinyl.cassette_full_art,
            cassette_tape_brown: self.vinyl.cassette_tape_brown,
            photorealistic_tonearm: self.vinyl.photorealistic,
            speaker_cone_finish: self.speaker.cone_finish as usize,
            speaker_color_mode: self.speaker.color_mode as usize,
            speaker_custom_color: self.speaker.custom_color,
            speaker_whole_view: self.speaker.whole_view,
            beat_profile: self.active_beat_profile.clone(),
            is_playing: self.player.is_playing,
            is_liked: track.favorite,
            accent_rgb: [
                self.palette.accent.r(),
                self.palette.accent.g(),
                self.palette.accent.b(),
            ],
            bg_top_rgb: [
                self.palette.bg_top.r(),
                self.palette.bg_top.g(),
                self.palette.bg_top.b(),
            ],
        };
        let tx = self.bg_tx.clone();
        self.loading_job_label = Some(format!("Exporting 9:16 Story snippet for \"{}\"...", track.title));
        self.loading_job_progress = None;
        self.loading_job_cancel = None;
        std::thread::spawn(move || {
            let res = rechord_pc::video::snippet_exporter::export_story_snippet_mp4(req);
            let _ = tx.send(BgTaskResult::SnippetExportDone(res));
        });
    }

    fn spawn_genre_automap_job(&mut self) {
        if self.loading_job_label.is_some() || self.library_scanning {
            self.library_ui.status_message = "Another background library job is already running.".into();
            return;
        }
        if self.library.tracks.is_empty() {
            self.library_ui.status_message = "No tracks in library to map.".into();
            return;
        }
        // Classify workflow: scan watched folders, resolve genres (tags ->
        // inference -> rate-limited online), write file tags safely and stream
        // batched patch updates back to the UI.
        let cfg = rechord_pc::library::genre_tagger::ClassifyJobConfig {
            watched_folders: self.library.watched_folders.clone(),
            existing_tracks: self.library.tracks.clone(),
            active_playing_path: self.player.current_track().and_then(|t| t.file_path.clone()),
            allow_network_lookup: true,
            write_file_tags: true,
            batch_size: 25,
        };
        let total = cfg.existing_tracks.len();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_worker = std::sync::Arc::clone(&cancel);
        let tx = self.bg_tx.clone();
        let label = "Classifying untagged songs...".to_string();
        self.loading_job_label = Some(label.clone());
        self.loading_job_progress = Some((0, total));
        self.loading_job_cancel = Some(cancel);
        self.library_ui.status_message = label.clone();
        std::thread::spawn(move || {
            let tx_p = tx.clone();
            let lbl = label;
            let report = rechord_pc::library::genre_tagger::run_genre_classify_pipeline(
                cfg,
                cancel_worker,
                |msg, done, total| {
                    let _ = tx_p.send(BgTaskResult::LoadingProgress {
                        kind_label: if msg.trim().is_empty() { lbl.clone() } else { msg },
                        done,
                        total,
                    });
                },
                |update| {
                    let _ = tx.send(BgTaskResult::GenreBatchProgress(update));
                },
            );
            let _ = tx.send(BgTaskResult::GenreMapDone(report));
        });
    }


 fn warm_art_cache(&mut self, ctx: &egui::Context) {
 if self.cover_pending.len() >= 24 { return; }
 let albums = rechord_pc::ui::library_view::cached_album_groups(ctx, &self.library);
 for g in albums.iter() {
 if self.cover_pending.len() >= 24 { return; }
 if !self.library_cover_tex.contains_key(&g.cover_key()) {
 if let Some(tr) = g.cover_track() { self.spawn_library_cover_load(g.cover_key(), &tr); }
 }
 }
 let artists = rechord_pc::ui::library_view::cached_artist_summaries(ctx, &self.library);
 for a in artists.iter() {
 if self.cover_pending.len() >= 24 { return; }
 self.spawn_artist_photo_load(&a.name);
 }
 }

 /// v1.05: loads an album-grid/page cover off-thread - embedded art first,
 /// then the TIDAL/YouTube artwork URL, then a sibling folder image - keyed
 /// "libcover:<album key>".
 fn spawn_library_cover_load(&mut self, album_key: String, track: &TrackEntry) {
 // Bounded concurrency: the warm-up trickles the rest in later frames.
 if self.cover_pending.len() >= 24 { return; }
 let key = format!("libcover:{album_key}");
 if self.library_cover_tex.contains_key(&album_key) || self.cover_pending.contains(&key) || self.cover_failed.contains(&key) {
 return;
 }
 let cache_file = Self::art_cache_path("album", &album_key);
 let path_opt = track.file_path.as_ref().map(PathBuf::from);
 let url_opt = track.cover_url.clone().map(|u| upgrade_artwork_url(&u)).filter(|u| !u.is_empty());
 if path_opt.is_none() && url_opt.is_none() && !cache_file.exists() {
 return;
 }
 self.cover_pending.insert(key.clone());
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 // Priority: embedded art > TIDAL/YouTube artwork URL > sibling folder
 // image. A cached thumbnail older than the audio file is re-derived, so a
 // freshly tagged download replaces a stale folder-fallback thumbnail (and
 // never the reverse).
 let cache_mtime = std::fs::metadata(&cache_file).and_then(|m| m.modified()).ok();
 let cache_stale = match (&path_opt, cache_mtime) {
 (Some(p), Some(cm)) => std::fs::metadata(p).and_then(|m| m.modified()).map(|fm| fm > cm).unwrap_or(false),
 _ => false,
 };
 let resolve_raw = || {
 path_opt
 .as_deref()
 .and_then(extract_embedded_cover_art_bytes)
 .or_else(|| url_opt.as_deref().and_then(fetch_image_bytes))
 .or_else(|| path_opt.as_deref().and_then(extract_folder_cover_art_bytes))
 };
 let cached = std::fs::read(&cache_file).ok().filter(|b| !b.is_empty());
 let fresh = if cache_stale || cached.is_none() { resolve_raw() } else { None };
 let rewrite_cache = fresh.is_some();
 let raw = fresh.or(cached);
 let result = (|| -> Result<(u32, u32, Vec<u8>), String> {
 let bytes = raw.ok_or("no cover art")?;
 let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.thumbnail(192, 192);
 let rgba = img.to_rgba8();
 // Persist the compact 192px PNG (not the multi-MB original) so this
 // entity is never fetched again and the cache stays small.
 if rewrite_cache || !cache_file.exists() {
 if let Some(dir) = cache_file.parent() { let _ = std::fs::create_dir_all(dir); }
 let mut png: Vec<u8> = Vec::new();
 if image::DynamicImage::ImageRgba8(rgba.clone())
 .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
 .is_ok()
 {
 let _ = std::fs::write(&cache_file, &png);
 }
 }
 Ok((rgba.width(), rgba.height(), rgba.into_raw()))
 })();
 let _ = tx.send(BgTaskResult::CoverDownloaded { key, result });
 });
 }

 /// Resets cached YouTube Music Home state & InnerTube `visitorData` whenever the
 /// linked Google/YTM cookie changes so Home immediately syncs the personal feed.
 fn invalidate_home_ytm_feed(&mut self) {
 rechord_pc::integrations::youtube_music::reset_ytm_visitor_data();
 self.home_ytm_loaded = false;
 self.home_ytm_sections.clear();
 self.home_ytm_offsets.clear();
 self.home_ytm_status.clear();
 }

 /// Pulls the user's YouTube Music home feed (the same shelves the YTM home
 /// page shows) so Home can mirror its contents 1:1.
 fn spawn_home_ytm_feed(&mut self) {
 if self.home_ytm_loading { return; }
 self.home_ytm_loading = true;
 self.home_ytm_status = "Loading your YouTube Music home\u{2026}".into();
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 thread::spawn(move || {
 let res = fetch_ytm_home_sections(&cookie);
 let _ = tx.send(BgTaskResult::YtmHomeSectionsLoaded(res));
 });
 }

 /// Watches the browser cookie store after the user opens the YouTube sign-in /// page: the account is linked the moment the login lands (there is no
 /// "Finish linking" button any more). `CookieExtractDone` then closes the
 /// setup gate and opens Settings to set up the Media Library. Gives up after
 /// ten minutes; only one watcher runs at a time.
 fn spawn_youtube_link_autodetect(&mut self) {
 use std::sync::atomic::Ordering;
 if self.ytm_autodetect.swap(true, Ordering::SeqCst) {
 return;
 }
 let tx = self.bg_tx.clone();
 let flag = self.ytm_autodetect.clone();
 thread::spawn(move || {
 let deadline = Instant::now() + Duration::from_secs(600);
            let mut v20_hits = 0u32;
            let result = loop {
                match rechord_pc::integrations::cookie_extract::extract_youtube_cookie_header() {
                    Ok(header) if !header.trim().is_empty() => break Ok(header),
                    Ok(_) => {}
                    Err(e) => {
                        if e.contains("v20 App-Bound Encryption") {
                            v20_hits += 1;
                            if v20_hits >= 2 {
                                break Err(
                                    "Chrome/Edge v20 App-Bound Encryption blocks automatic cookie import. Sign in via Firefox, or open Settings -> Linked Accounts -> Paste Cookie."
                                        .to_string(),
                                );
                            }
                        }
                    }
                }
                if Instant::now() >= deadline {
                    break Err("Timed out waiting for the YouTube Music sign-in. Click Sign in with Google again.".to_string());
                }
                thread::sleep(Duration::from_secs(3));
            };
 flag.store(false, Ordering::SeqCst);
 let _ = tx.send(BgTaskResult::CookieExtractDone(result));
 });
 }

 /// Downloads cover art off-thread (key "album:<url>") and delivers
 /// decoded RGBA via `CoverDownloaded`.
 fn spawn_cover_download(&mut self, key: String, url: String) {
 let url = upgrade_artwork_url(&url);
 if url.is_empty() {
 return;
 }
 if let Some(u) = key.strip_prefix("album:") {
 if self.album_cover_key == u {
 return;
 }
 self.album_cover_key = u.to_string();
 self.album_cover_tex = None;
 }
 if self.cover_pending.contains(&key) || self.cover_failed.contains(&key) {
 return;
 }
 if !key.starts_with("album:") && self.cover_pending.len() >= 8 {
 return;
 }
 self.cover_pending.insert(key.clone());
 let is_card_thumb = key.starts_with("feat:");
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 static COVER_AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
 let agent = COVER_AGENT.get_or_init(|| {
 ureq::AgentBuilder::new()
 .timeout_connect(Duration::from_secs(6))
 .timeout_read(Duration::from_secs(10))
 .build()
 });
 let result = (|| -> Result<(u32, u32, Vec<u8>), String> {
 let resp = agent
 .get(&url)
 .set("User-Agent", "ReChord-PC/1.0.0")
 .call()
 .map_err(|e| e.to_string())?;
 let mut reader = resp.into_reader();
 let mut bytes = Vec::new();
 std::io::Read::read_to_end(&mut reader, &mut bytes).map_err(|e| e.to_string())?;
 let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
 let processed = if is_card_thumb && (img.width() > 192 || img.height() > 192) {
 img.thumbnail(192, 192)
 } else if img.width() > 640 || img.height() > 640 {
 img.thumbnail(640, 640)
 } else {
 img
 };
 let rgba = processed.to_rgba8();
 Ok((rgba.width(), rgba.height(), rgba.into_raw()))
 })();
 let _ = tx.send(BgTaskResult::CoverDownloaded { key, result });
 });
 }

 fn persist_config(&mut self) {
 if let Ok(peq) = self.shared_peq.read() {
 self.config.active_peq = peq.clone();
 }
 self.config.active_device_id = self.player.active_device_id.clone();
 self.config.vinyl_finish_index = self.vinyl.finish as usize;
 self.config.vinyl_color_mode_index = self.vinyl.color_mode as usize;
 self.config.vinyl_custom_color = self.vinyl.custom_color;
 self.config.photorealistic_playback = self.vinyl.photorealistic;
 self.config.cassette_full_art = self.vinyl.cassette_full_art;
 self.config.cassette_tape_brown = self.vinyl.cassette_tape_brown;
 self.config.layout_is_poster = self.layout == PlayerLayout::Poster;
 self.config.layout_is_cassette = self.layout == PlayerLayout::Cassette;
 self.config.layout_is_speaker = self.layout == PlayerLayout::Speaker;
 self.config.speaker_cone_finish_index = self.speaker.cone_finish as usize;
 self.config.speaker_color_mode_index = self.speaker.color_mode as usize;
 self.config.speaker_custom_color = self.speaker.custom_color;
 self.config.speaker_whole_view = self.speaker.whole_view;
 self.config.speaker_move_with_music = self.speaker.move_with_music;
 self.config.speaker_dual_output = self.speaker.dual_output;
 self.config.library_sort_mode = self.library_ui.sort_mode;
 let _ = save_config(&self.config);
 }

 fn play_track_or_video(&mut self, track: TrackEntry) {
 if track.is_video() {
 self.player.stop_playback();
 self.video_audio_active = false;
 if let Some(ref path_str) = track.file_path {
 let video_path = PathBuf::from(path_str);
 let tx = self.bg_tx.clone();
 let cache_dir = data_root_dir().join("cache").join("video_audio");
 let track_for_audio = track.clone();
 let vp = video_path.clone();
 thread::spawn(move || {
 let res = rechord_pc::video::extract_audio_to_cache(&vp, &cache_dir);
 let _ = tx.send(BgTaskResult::VideoAudioReady {
 track: track_for_audio,
 video_path: vp,
 result: res,
 });
 });
 self.navigate_to(AppTab::NowPlaying);
 }
 } else {
 self.video_engine.stop();
 self.video_audio_active = false;
 self.player.play_queue(vec![track], 0);
 self.navigate_to(AppTab::NowPlaying);
 }
 }

 fn select_device(&mut self, id: &str) {
 if let Some(dev) = self.devices.iter().find(|d| d.id == id).cloned() {
 if let Some(prev_id) = self.player.active_device_id.clone() {
 self.config
 .per_dac_volume
 .insert(prev_id, self.player.volume_01);
 }

 let target_vol = self
 .config
 .per_dac_volume
 .get(&dev.id)
 .copied()
 .unwrap_or(if dev.is_external_usb_dac { 1.0 } else { 0.72 });
 self.player.set_volume(target_vol);

 let use_exclusive = dev.is_external_usb_dac && self.config.effective_prefer_exclusive_usb();
 if let Ok(mut snap) = self.player.telemetry.write() {
 snap.device_brand = dev.brand.clone();
 snap.device_name = dev.display_label.clone();
 snap.is_external_usb_dac = dev.is_external_usb_dac;
 snap.backend = if use_exclusive {
 OutputBackend::WasapiExclusivePolled
 } else {
 OutputBackend::SharedOsMixer
 };
 snap.output_valid_bits = dev.max_bit_depth.min(24);
 }
 if dev.is_external_usb_dac {
 self.spatial_audio = false;
 }
 self.player
 .switch_output_device(Some(dev.id), use_exclusive);
 self.persist_config();
 }
 }

 fn sync_discord_presence(&mut self) {
 if let Some(track) = self.player.current_track().cloned() {
 if track.is_video() {
 self.discord.clear();
 return;
 }
 let quality = if let Ok(snap) = self.player.telemetry.read() {
 snap.quality_tier_label().to_string()
 } else {
 track.quality_short()
 };
 self.discord.update_now_playing(
 &track.title,
 &track.artist,
 &quality,
 self.player.is_playing,
 );
 } else {
 self.discord.clear();
 }
 }

 fn sync_listen_together(&mut self) {
 // If the relay worker died (room purged / terminal relay error),
 // stop advertising its room code before mirroring anything.
 self.listen_together.reconcile_worker_exit();
 self.listen_together.sync_active_relay();
 // Mirror relay-driven room code/status (updated on the relay thread)
 // into the UI-facing fields read by the modal/sidebar/settings.
 if let Ok(st) = self.listen_together.shared_state.read() {
 if !st.room_code.is_empty() && self.listen_together.room_code != st.room_code {
 self.listen_together.room_code = st.room_code.clone();
 }
 }
 self.listen_together.status_text = self.listen_together.status_shared_string();
 // Retire stale transient feedback ("Creating your room…", "Joining
 // room…") once the relay reports Connected — otherwise the modal
 // kept showing the red "Creating…" warning forever next to a live
 // room code, making a working room look broken.
 if self.listen_together.status_text.starts_with("Connected to room")
 && (self.listen_ui.feedback.starts_with("Creating your room")
 || self.listen_ui.feedback.starts_with("Joining room"))
 {
 self.listen_ui.feedback.clear();
 }
 // Terminal relay errors must clear optimistic feedback too —
 // otherwise "Joining room …" hides "No party with that code" in
 // the modal and the join looks like a hang instead of a rejection.
 let relay_status = &self.listen_together.status_text;
 if (self.listen_together.status_is_terminal_error() || relay_status.starts_with("No party")
 || relay_status.starts_with("That party")
 || relay_status.contains("denied"))
 && !self.listen_ui.feedback.is_empty()
 {
 self.listen_ui.feedback.clear();
 }

 if self.listen_together.role == ListenRole::Hosting {
 if self.last_host_publish_check.elapsed() >= Duration::from_millis(200) {
 self.last_host_publish_check = Instant::now();
 if let Some(idx) = self.player.current_index {
 let pos = self.player.position_ms();
 let playing = self.player.is_playing;
 // Update resolved YouTube videoId in-place ONCE — zero 200ms full-queue deep clones!
 let need_resolve = self.player.queue.get(idx).and_then(|track| {
 let has_vid = track
 .youtube_video_id
 .as_deref()
 .map(|v| !v.is_empty())
 .unwrap_or(false);
 if has_vid {
 None
 } else {
 Some((track.id.clone(), track.artist.clone(), track.title.clone()))
 }
 });
 if let Some((track_id, artist, title)) = need_resolve {
 if let Some(vid) = self.host_resolved_vids.get(&track_id).cloned() {
 if let Some(slot) = self.player.queue.get_mut(idx) {
 slot.youtube_video_id = Some(vid);
 }
 } else if !self.host_resolve_tried.contains(&track_id) {
 self.host_resolve_tried.insert(track_id.clone());
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 let q = format!("{artist} {title}");
 thread::spawn(move || {
 let mut res = search_youtube_music_songs(&q, &cookie)
 .ok()
 .and_then(|mut v| if v.is_empty() { None } else { Some(v.swap_remove(0).video_id) });
 if res.is_none() {
 res = search_youtube_music_videos(&q, &cookie)
 .ok()
 .and_then(|mut v| if v.is_empty() { None } else { Some(v.swap_remove(0).video_id) });
 }
 let _ = tx.send(
BgTaskResult::HostTrackResolved {
 track_id,
 video_id: res,
 });
 });
 }
 }
 self.listen_together
 .publish_host_playback(&self.player.queue, idx, playing, pos);
 }
 }
 } else if matches!(self.listen_together.role, ListenRole::Joined { .. })
 && self.last_listen_poll.elapsed() >= Duration::from_secs(1)
 {
 self.last_listen_poll = Instant::now();
 if let Some(Ok(remote)) = self.listen_together.poll_joined_room() {
 let cur = self.player.current_track().cloned();
 let same_track = cur
 .as_ref()
 .map(|t| {
 t.title.eq_ignore_ascii_case(&remote.track_title)
 && t.artist.eq_ignore_ascii_case(&remote.track_artist)
 })
 .unwrap_or(false);
 let remote_key = format!(
 "{}|{}",
 remote.track_title.to_lowercase(),
 remote.track_artist.to_lowercase()
 );
 if !remote.track_title.is_empty()
 && !same_track
 && self.guest_resolve_key != remote_key
 {
 self.guest_resolve_key = remote_key.clone();
 if let Some(local) = self
 .library
 .tracks
 .iter()
 .find(|t| {
 t.title.eq_ignore_ascii_case(&remote.track_title)
 && t.artist.eq_ignore_ascii_case(&remote.track_artist)
 })
 .cloned()
 {
 self.player.play_queue(vec![local], 0);
 } else if let Some(vid) = remote
 .youtube_video_id
 .clone()
 .filter(|v| !v.is_empty())
 {
 let item = YtmSearchItem { is_video: false,
 video_id: vid,
 title: remote.track_title.clone(),
 artist: remote.track_artist.clone(),
 album: remote.track_album.clone(),
 duration_str: String::new(),
 duration_secs: remote.duration_ms as f64 / 1000.0,
 thumbnail_url: None,
 };
 self.spawn_play_ytm_item(item);
 } else {
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 let q = format!("{} {}", remote.track_artist, remote.track_title);
 thread::spawn(move || {
 let res = search_youtube_music_songs(&q, &cookie)
 .ok()
 .and_then(|mut v| {
 if v.is_empty() {
 None
 } else {
 Some(v.swap_remove(0))
 }
 });
 let _ = tx.send(BgTaskResult::GuestResolved(res));
 });
 }
 }
 if !same_track {
 self.last_guest_seek = Instant::now();
 } else {
 if remote.is_playing != self.player.is_playing
 && self.player.current_track().is_some()
 {
 self.player.toggle_play_pause();
 }
 let local_ms = self.player.position_ms();
 let drift = local_ms.abs_diff(remote.position_ms);
 if drift > 1500
 && remote.duration_ms > 0
 && self.last_guest_seek.elapsed() >= Duration::from_millis(2500)
 {
 self.last_guest_seek = Instant::now();
 self.player.seek_to_ms(remote.position_ms);
 }
 }
 }
 }
 }

 /// Auto-fill on queue end for search-originated tracks: when a YouTube
 /// Music search play ends with the queue exhausted (QueueEnded only
 /// fires under sequential + RepeatOff — repeat/shuffle never end the
 /// queue), fetch related songs (other artists first), cache the first
 /// in the background and start it, then keep appending more as they
 /// download. Recommended tracks are themselves ytm:: entries, so their
 /// own endings refill again (radio-style chaining); each seed is
 /// attempted once. Manual Stop never emits QueueEnded, so stopping
 /// playback always stops the chain.
 fn is_stream_seed_eligible(seed: &TrackEntry) -> bool {
 seed.id.starts_with("ytm::")
 || seed.id.starts_with("tidal::")
 || seed
 .youtube_video_id
 .as_deref()
 .map(|v| !v.is_empty())
 .unwrap_or(false)
 || seed.source_label.contains("Add-on")
 || seed.source_label.contains("YouTube")
 || seed.source_label.contains("Recommended")
 || seed.source_label.starts_with("Spotify")
 }

 fn maybe_start_recommendations(&mut self, start_immediately_if_stopped: bool) {
 self.maybe_start_recommendations_ex(start_immediately_if_stopped, false);
 }

 /// Auto-fills the Play Queue from the local Media Library as a taste chain:
 /// the seed's album/artist first, then other artists in the same genre, then
 /// other genres - round-robin between artists and never repeating a song.
 fn fill_queue_from_local_library(&mut self, seed: &TrackEntry) {
 use std::collections::{BTreeMap, HashSet};
 let seed_artist = primary_artist_name(&seed.artist).to_lowercase();
 let seed_genre = seed.genre.trim().to_lowercase();
 let seed_album = seed.album.trim().to_lowercase();
 let song_key = |t: &TrackEntry| (t.title.trim().to_lowercase(), primary_artist_name(&t.artist).to_lowercase());
 // The same song can be queued under different ids (stream stub vs local file),
 // so dedupe on the song identity, not only the id.
 let seen_ids: HashSet<String> = self.player.queue.iter().map(|q| q.id.clone()).chain(std::iter::once(seed.id.clone())).collect();
 let seen_songs: HashSet<(String, String)> = self.player.queue.iter().map(song_key).chain(std::iter::once(song_key(seed))).collect();
 let mut by_artist: BTreeMap<String, Vec<TrackEntry>> = BTreeMap::new();
 for t in self.library.tracks.iter().filter(|t| {
 t.file_path.is_some()
 && t.media_kind == rechord_pc::library::MediaKind::Audio
 && !seen_ids.contains(&t.id)
 && !seen_songs.contains(&song_key(t))
 }) {
 let list = by_artist.entry(primary_artist_name(&t.artist).to_lowercase()).or_default();
 if !list.iter().any(|q| song_key(q) == song_key(t)) { list.push(t.clone()); }
 }
 for list in by_artist.values_mut() {
 list.sort_by(|a, b| {
 (!a.album.trim().eq_ignore_ascii_case(&seed_album), a.title.to_lowercase())
 .cmp(&(!b.album.trim().eq_ignore_ascii_case(&seed_album), b.title.to_lowercase()))
 });
 }
 let mut out: Vec<TrackEntry> = Vec::new();
 // 1. The seed's own artist, album-mates first - at most 3 so the chain moves on.
 if let Some(list) = by_artist.remove(&seed_artist) {
 out.extend(list.into_iter().take(3));
 }
 // Split the rest: artists sharing the seed's genre, then everyone else.
 let (mut genre_pools, mut other_pools): (Vec<Vec<TrackEntry>>, Vec<Vec<TrackEntry>>) = by_artist
 .into_values()
 .partition(|list| !seed_genre.is_empty() && list.iter().any(|t| t.genre.trim().to_lowercase() == seed_genre));
 // 2+3. Round-robin one song per artist: same genre first, then other genres.
 for (pools, rounds) in [(&mut genre_pools, 2usize), (&mut other_pools, 2)] {
 for _ in 0..rounds {
 if out.len() >= 49 { break; }
 let mut any = false;
 for pool in pools.iter_mut() {
 if out.len() >= 49 { break; }
 if !pool.is_empty() { out.push(pool.remove(0)); any = true; }
 }
 if !any { break; }
 }
 }
 // 4. Leftovers only if the library is smaller than the queue target.
 for pool in genre_pools.iter_mut().chain(other_pools.iter_mut()) {
 for t in pool.drain(..) {
 if out.len() >= 49 { break; }
 out.push(t);
 }
 }
 let mut added = 0usize;
 for t in out {
 self.player.enqueue_back(t);
 added += 1;
 }
 self.rec_chain_seed_id = seed.id.clone();
 self.rec_chain_added += added;
 }

 /// Prefer the local library copy of a recommended song over its internet
 /// stream: matching by title + primary artist, a stream entry is replaced
 /// with the local file entry when the library owns it.
 fn prefer_local_recommendation(&self, e: TrackEntry) -> TrackEntry {
 if e.file_path.is_some() {
 return e;
 }
 let title = e.title.trim().to_lowercase();
 if title.is_empty() {
 return e;
 }
 let artist = primary_artist_name(&e.artist).trim().to_lowercase();
 self.library
 .tracks
 .iter()
 .find(|t| {
 t.file_path.is_some()
 && t.title.trim().to_lowercase() == title
 && primary_artist_name(&t.artist).trim().to_lowercase() == artist
 })
 .cloned()
 .unwrap_or(e)
 }

 /// `force` lets a search-started song chain even when its seed is a local
 /// file: the recommendation fetch resolves it by artist + title.
 fn maybe_start_recommendations_ex(&mut self, start_immediately_if_stopped: bool, force: bool) {
 if self.video_engine.is_active() {
 return;
 }
 // Anchor the chain to the track the queue started from, not to whatever
 // is playing now: otherwise every track becomes a new seed and the
 // queue grows without bound.
 let Some(seed) = self.player.queue.first().cloned() else {
 return;
 };
 // User-selected auto-fill source: local-only avoids any streaming entry.
 if self.config.queue_autofill_source == rechord_pc::storage::persistence::QueueAutofillSource::LocalFiles {
 // Fire at most once per seed (prevents 60 FPS full-library clone/sort storms
 // when the library is already queued, and avoids hijacking short local albums).
 if self.rec_chain_seed_id == seed.id && !force {
 return;
 }
 if !force && self.player.queue.len() > 1 && self.rec_chain_added == 0 {
 self.rec_chain_seed_id = seed.id.clone();
 return;
 }
 self.fill_queue_from_local_library(&seed);
 return;
 }
 if !force && !Self::is_stream_seed_eligible(&seed) {
 return;
 }
 if self.rec_chain_seed_id != seed.id {
 self.rec_chain_seed_id = seed.id.clone();
 self.rec_chain_added = 0;
 self.rec_chain_in_flight = false;
 self.rec_chain_failed = false;
 }
 if self.rec_chain_in_flight || self.rec_chain_failed {
 return;
 }
 // Rule: searched song as track 1 + 49 recommendations, then 50 more
 // whenever 5 or fewer songs remain.
 let batch = if self.rec_chain_added == 0 { 49 } else { 50 };
 let seed_vid = seed
 .youtube_video_id
 .clone()
 .filter(|v| !v.is_empty())
 .or_else(|| seed.id.strip_prefix("ytm::").map(|s| s.to_string()))
 .filter(|v| !v.is_empty())
 .unwrap_or_default();
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 let tidal_base = rechord_pc::integrations::streaming::tidal_base_url(
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 let seed_id = seed.id.clone();
 let seed_artist = seed.artist.clone();
 let seed_title = seed.title.clone();
 self.rec_chain_in_flight = true;

 thread::spawn(move || {
 let items = fetch_recommendation_items(&seed_vid, &seed_artist, &seed_title, &cookie);
 if items.is_empty() {
 let _ = tx.send(BgTaskResult::RecommendationsFailed {
 seed_id,
 msg: "No related songs found for this track.".to_string(),
 });
 return;
 }
 let cache_dir = rechord_pc::storage::persistence::data_root_dir().join("cache");
 let make_tidal_stub = |it: &YtmSearchItem| -> TrackEntry {
 if !tidal_base.trim().is_empty() {
 if let Ok(hits) = rechord_pc::integrations::streaming::tidal_search_exact(&tidal_base, &it.title, &it.artist, &it.album, it.duration_secs) {
 if let Some(t) = hits.into_iter().next() {
 let is_hires = rechord_pc::integrations::streaming::is_hires_quality(&t.audio_quality);
 let is_flac = t.format.eq_ignore_ascii_case("flac") || is_hires || t.audio_quality.eq_ignore_ascii_case("LOSSLESS");
 return TrackEntry {
 id: format!("tidal::{}", t.opaque_id),
 title: if t.title.is_empty() { it.title.clone() } else { t.title },
 artist: if t.artist.is_empty() { it.artist.clone() } else { t.artist },
 album: if t.album.is_empty() { it.album.clone() } else { t.album },
 genre: String::new(), year: None, track_number: None,
 duration_secs: if t.duration_secs > 0.0 { t.duration_secs } else { it.duration_secs },
 format: if is_flac { "FLAC".into() } else { t.format.to_uppercase() },
 sample_rate: if is_hires { 96_000 } else { 44_100 },
 bit_depth: if is_flac { Some(if is_hires { 24 } else { 16 }) } else { None },
 bitrate_kbps: if is_hires { 4608 } else if is_flac { 1411 } else { 320 },
 channels: 2, media_kind: rechord_pc::library::MediaKind::Audio,
 video_width: 0, video_height: 0, video_fps: 0.0, video_is_hdr: false,
 file_path: None, stream_url: None,
 youtube_video_id: Some(it.video_id.clone()),
 source_label: "Recommended \u{00b7} Add-on".into(),
 favorite: false, star_rating: 0, play_count: 0, last_played_epoch_secs: 0, added_epoch_secs: 0,
 cover_url: t.artwork_url.or_else(|| it.thumbnail_url.clone()),
 };
 }
 }
 }
 it.to_track_entry(None, "Recommended (Add-on / YTM)")
 };

 if start_immediately_if_stopped {
 let mut first_ready: Option<TrackEntry> = None;
 let mut rest_entries = Vec::new();
 let mut last_err = String::new();
 for item in items.into_iter().take(batch) {
 if first_ready.is_none() {
 match resolve_recommendation_audio(
 &item.title, &item.artist, &item.album, &item.video_id,
 item.duration_secs, item.thumbnail_url.clone(),
 &tidal_base, &addons_snap, &vault_snap, &cache_dir,
 ) {
 Ok(entry) => first_ready = Some(entry),
 Err(e) => last_err = e,
 }
 } else {
 rest_entries.push(make_tidal_stub(&item));
 }
 }
 if let Some(first) = first_ready {
 let mut all = vec![first];
 all.extend(rest_entries);
 let _ = tx.send(BgTaskResult::RecommendationsLoaded { seed_id, entries: all });
 } else {
 let _ = tx.send(BgTaskResult::RecommendationsFailed {
 seed_id,
 msg: format!("Could not stream recommended songs: {last_err}"),
 });
 }
 } else {
 let top_items: Vec<YtmSearchItem> = items.into_iter().take(batch).collect();
 let mut queued_entries = Vec::with_capacity(top_items.len());
 if let Some(first) = top_items.first() {
 if let Ok(ready) = resolve_recommendation_audio(
 &first.title, &first.artist, &first.album, &first.video_id,
 first.duration_secs, first.thumbnail_url.clone(),
 &tidal_base, &addons_snap, &vault_snap, &cache_dir,
 ) {
 queued_entries.push(ready);
 } else {
 queued_entries.push(make_tidal_stub(first));
 }
 }
 for chunk in top_items.iter().skip(1).collect::<Vec<_>>().chunks(5) {
 let resolved_chunk: Vec<TrackEntry> = std::thread::scope(|s| {
 let handles: Vec<_> = chunk
 .iter()
 .map(|&it| s.spawn(|| make_tidal_stub(it)))
 .collect();
 handles
 .into_iter()
 .filter_map(|h| h.join().ok())
 .collect()
 });
 queued_entries.extend(resolved_chunk);
 }
 let _ = tx.send(BgTaskResult::RecommendationsAppended { seed_id, entries: queued_entries });
 }
 });
 }

 fn spawn_resolve_queued_track(&mut self, queue_index: usize, track: TrackEntry) {
 let tidal_base = self.addons.effective_audio_addon_base_url(
 &self.vault,
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 self.search_ui.caching_video_id = track.youtube_video_id.clone();
 self.search_ui.status_text = if tidal_base.trim().is_empty() {
 format!("Buffering \"{}\" from YouTube Music\u{2026}", track.title)
 } else {
 format!("Resolving \"{}\" via Add-on (16/24-bit FLAC)\u{2026}", track.title)
 };
 let tx = self.bg_tx.clone();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 let cache_dir = rechord_pc::storage::persistence::data_root_dir().join("cache");
 let vid = track
 .youtube_video_id
 .clone()
 .or_else(|| track.id.strip_prefix("ytm::").map(|s| s.to_string()))
 .unwrap_or_default();
 let requested_id = track.id.clone();

 thread::spawn(move || {
 let res = resolve_recommendation_audio(
 &track.title,
 &track.artist,
 &track.album,
 &vid,
 track.duration_secs,
 track.cover_url.clone(),
 &tidal_base,
 &addons_snap,
 &vault_snap,
 &cache_dir,
 );
 let _ = tx.send(BgTaskResult::QueuedTrackResolved {
 queue_index,
 requested_id,
 result: res,
 });
 });
 }

 fn start_library_scan(&mut self, label: String) {
 if self.library_scanning || self.loading_job_label.is_some() {
 return;
 }
 self.library_scanning = true;
 let tx = self.bg_tx.clone();
 let folders = self.library.watched_folders.clone();
 let tracks = self.library.tracks.clone();
 thread::spawn(move || {
 // Pure scan off the UI thread: the window keeps painting (and the
 // Loading.gif spinner keeps spinning) instead of "Not Responding".
 let (tracks, added) = MediaLibrary::scan_folders(&folders, &tracks);
 let _ = tx.send(BgTaskResult::LibraryScanDone { tracks, added, label });
 });
 }

 fn spawn_stream_download(&mut self, track: TrackEntry) {
 if !self.addons.any_downloads_enabled() {
 self.search_ui.status_text = "Downloads are disabled until a download-capable add-on is loaded in Add-ons.".into();
 return;
 }
 let Some(vid) = track
 .youtube_video_id
 .clone()
 .filter(|v| !v.is_empty())
 .or_else(|| track.id.strip_prefix("ytm::").map(|s| s.to_string()))
 else {
 self.search_ui.status_text = format!("Cannot download \"{}\": no YouTube id.", track.title);
 return;
 };
 let dest_dir = self.config.effective_downloads_dir_for(&self.library.watched_folders);
 let cap_720p = self.config.video_quality_cap_720p;
 let cache_dir = data_root_dir().join("cache");
 let tx = self.bg_tx.clone();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 self.search_ui.status_text =
 format!("Downloading \"{}\" to {}...", track.title, dest_dir.display());
 thread::spawn(move || {
 let res = (|| -> Result<TrackEntry, String> {
 std::fs::create_dir_all(&dest_dir)
 .map_err(|e| format!("Cannot create downloads folder: {e}"))?;
 let artist = rechord_pc::integrations::streaming::sanitize_filename(&track.artist);
 let title = rechord_pc::integrations::streaming::sanitize_filename(&track.title);
 if track.is_video() {
 let cached = download_video_mp4(&vid, &cache_dir.join("videos"), cap_720p)?;
 let dest = dest_dir.join(format!("{artist} - {title}.mp4"));
 if cached != dest {
 std::fs::copy(&cached, &dest)
 .map_err(|e| format!("Could not copy video download: {e}"))?;
 }
 let mut entry = rechord_pc::library::probe_local_video_entry(&dest, &track.id);
 entry.title = track.title.clone();
 entry.artist = track.artist.clone();
 entry.album = track.album.clone();
 entry.cover_url = track.cover_url.clone();
 entry.youtube_video_id = Some(vid);
 entry.source_label = "Downloaded \u{00b7} YouTube".into();
 return Ok(entry);
 }
 let addon_hit = addons_snap.resolve_hires_stream(
 &vault_snap,
 &track.title,
 &track.artist,
 &track.album,
 &vid,
 );
 let url = addon_hit.as_ref().map(|(_, u)| u.as_str());
 let cached = cache_track_audio_locally(&vid, url)?;
 let _ = (&artist, &title);
 let explicit = track.title.contains("(Explicit)") || track.title.contains("[E]");
 let spec = rechord_pc::integrations::streaming::StreamingDownloadSpec {
 artist: track.artist.clone(),
 title: track.title.clone(),
 album: track.album.clone(),
 explicit,
 duration_secs: track.duration_secs,
 cover_url: track.cover_url.clone(),
 lyrics_lrc: None,
 year: track.year.clone(),
 track_number: track.track_number,
 source_url: None,
 };
 let dest = rechord_pc::integrations::streaming::finalize_streaming_download_to_flac(&cached, &dest_dir, &spec)?;
 let mut entry = rechord_pc::library::probe_audio_file(&dest, &track.id);
 entry.title = track.title.clone();
 entry.artist = track.artist.clone();
 entry.album = track.album.clone();
 entry.cover_url = track.cover_url.clone();
 entry.youtube_video_id = Some(vid);
 entry.source_label = "Downloaded \u{00b7} Add-on (FLAC)".into();
 Ok(entry)
 })();
 let _ = tx.send(BgTaskResult::StreamDownloadDone { result: res });
 });
 }

 /// Video playback disabled: cache the item's audio and play it like a song.
 fn spawn_ytm_audio_only(&mut self, item: YtmSearchItem) {
 self.search_ui.caching_video_id = Some(item.video_id.clone());
 self.search_ui.status_text = format!("Buffering \"{}\" (audio only)\u{2026}", item.title);
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let audio = cache_track_audio_locally(&item.video_id, None)
 .or_else(|_| { std::thread::sleep(std::time::Duration::from_millis(500)); cache_track_audio_locally(&item.video_id, None) });
 let _ = tx.send(BgTaskResult::YtmAudioOnlyReady { item, result: audio });
 });
 }

 fn precache_next_video(&mut self, current_video_id: &str) {
 // Warm the cache for the next video result so its Play starts instantly
 // (download_video_mp4 returns the cached MP4 when it already exists).
 // v1.04: the visible Video Radio chain is the authority on what plays next.
 let next = self
 .video_queue
 .first()
 .cloned()
 .or_else(|| {
 self.search_ui
 .remote_results
 .iter()
 .skip_while(|it| it.video_id != current_video_id)
 .skip(1)
 .find(|it| it.is_video)
 .cloned()
 });
 let Some(item) = next else { return };
 let cache_dir = data_root_dir().join("cache").join("videos");
 let cap_720p = self.config.video_quality_cap_720p;
 thread::spawn(move || {
 let _ = download_video_mp4(&item.video_id, &cache_dir, cap_720p);
 });
 }

 fn on_track_started(&mut self, track: TrackEntry) {
 self.library.increment_play_count(&track.id);
 self.listening_history.record_play(&track);
 let _ = self.library.save();
 self.sync_discord_presence();

 if track.is_video() {
 if self.config.video_playback_enabled {
 self.video_title = track.title.clone();
 if let Some(ref p) = track.file_path {
 self.video_engine.play_video(&PathBuf::from(p), 0.0);
 }
 } else if !self.video_audio_active {
 self.video_engine.stop();
 }
 } else if !self.video_audio_active {
 // Stop the video stage for normal audio tracks — but NOT when this
 // track change IS the video's own extracted audio (that stop killed
 // the video right after it started, leaving the vinyl UI up).
 self.video_engine.stop();
 }

 if self.loaded_lyrics_track_id.as_deref() != Some(track.id.as_str()) {
 self.spawn_lyrics_fetch(&track);
 }
 if self.loaded_art_track_id.as_deref() != Some(track.id.as_str()) {
 self.spawn_cover_art_load(&track);
 }
 if self.loaded_beat_track_id.as_deref() != Some(track.id.as_str()) {
 self.spawn_beat_analysis(&track);
 }
 let remaining = self
 .player
 .current_index
 .map(|cur| self.player.queue.len().saturating_sub(cur + 1))
 .unwrap_or(0);
 // Only chain from a track that can actually play; a queued placeholder
 // still being resolved must not trigger a recommendation takeover.
 let playable = track.file_path.is_some() || track.stream_url.is_some();
 if playable && remaining <= 5 {
 self.maybe_start_recommendations(false);
 }
 }

 fn spawn_lyrics_fetch(&mut self, track: &TrackEntry) {
 self.loaded_lyrics_track_id = Some(track.id.clone());
 self.lyrics_loading = true;
 self.lyrics = SyncedLyrics::default();
 self.active_lyrics_provider = None;
 self.lyrics_providers.clear();

 let tx = self.bg_tx.clone();
 let tid = track.id.clone();
 let path_opt = track.file_path.as_ref().map(PathBuf::from);
 let title = track.title.clone();
 let artist = track.artist.clone();
 let album = track.album.clone();
 let dur = track.duration_secs;
 let vid = track.youtube_video_id.clone().unwrap_or_default();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 let cache_p = rechord_pc::storage::persistence::lyrics_cache_file_path();

 thread::spawn(move || {
 let bundle = rechord_pc::lyrics::resolve_lyrics_multi_provider(
 &cache_p,
 path_opt.as_deref(),
 &title,
 &artist,
 &album,
 dur,
 &vid,
 Some(&addons_snap),
 Some(&vault_snap),
 );
 if bundle.selected.validated_online && !bundle.selected.lines.is_empty() {
 if let Some(ref fp) = path_opt {
 if fp.is_file() && rechord_pc::lyrics::read_embedded_lyrics(fp).is_none() {
 let raw_lrc = bundle.selected.to_lrc_string();
 let _ = rechord_pc::lyrics::embed_lyrics_in_audio_file(fp, &raw_lrc);
 }
 }
 }
 let _ = tx.send(BgTaskResult::LyricsLoaded {
 track_id: tid,
 lyrics: bundle.selected,
 active_provider: bundle.active_provider,
 providers: bundle.providers,
 });
 });
 }

 fn spawn_single_lyrics_provider_fetch(&mut self, track: &TrackEntry, provider: rechord_pc::lyrics::LyricsProviderId) {
 for e in &mut self.lyrics_providers {
 if e.id == provider {
 e.status = rechord_pc::lyrics::ProviderFetchStatus::Fetching;
 }
 }
 let tx = self.bg_tx.clone();
 let tid = track.id.clone();
 let path_opt = track.file_path.as_ref().map(PathBuf::from);
 let title = track.title.clone();
 let artist = track.artist.clone();
 let album = track.album.clone();
 let dur = track.duration_secs;
 let vid = track.youtube_video_id.clone().unwrap_or_default();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 thread::spawn(move || {
 let res = rechord_pc::lyrics::fetch_single_provider(
 provider,
 path_opt.as_deref(),
 &title,
 &artist,
 &album,
 dur,
 &vid,
 Some(&addons_snap),
 Some(&vault_snap),
 );
 let _ = tx.send(BgTaskResult::SingleLyricsProviderDone {
 track_id: tid,
 provider,
 lyrics: res,
 });
 });
 }

 fn spawn_beat_analysis(&mut self, track: &TrackEntry) {
 self.loaded_beat_track_id = Some(track.id.clone());
 self.active_beat_profile = None;
 let local_path = track
 .file_path
 .as_deref()
 .map(PathBuf::from)
 .filter(|p| p.is_file())
 .or_else(|| {
 track
 .stream_url
 .as_deref()
 .map(PathBuf::from)
 .filter(|p| p.is_file())
 });
 let Some(path) = local_path else { return; };
 let tx = self.bg_tx.clone();
 let tid = track.id.clone();
 thread::spawn(move || {
 if let Some(profile) = rechord_pc::audio::beat_tracker::analyze_track_beats(tid.clone(), &path) {
 let _ = tx.send(BgTaskResult::BeatTrackReady { track_id: tid, profile });
 }
 });
 }

 fn spawn_cover_art_load(&mut self, track: &TrackEntry) {
 self.loaded_art_track_id = Some(track.id.clone());
        self.current_cover_rgba = None;
 let tx = self.bg_tx.clone();
 let tid = track.id.clone();
 let path_opt = track.file_path.as_ref().map(PathBuf::from);
 let url_opt = track
 .cover_url
 .clone()
 .map(|u| upgrade_artwork_url(&u))
 .filter(|u| !u.is_empty());

 thread::spawn(move || {
 let raw_bytes = path_opt
 .as_deref()
 .and_then(extract_embedded_cover_art_bytes)
 .or_else(|| url_opt.as_deref().and_then(fetch_image_bytes))
 .or_else(|| path_opt.as_deref().and_then(extract_folder_cover_art_bytes));

 if let Some(bytes) = raw_bytes {
 if let Ok(img) = image::load_from_memory(&bytes) {
 // Crop centred square and cap to 1024x1024 (4 MB vs 16 MB at 2048px — 4x less
 // RAM & VRAM while staying crisp up to 4K TVs). Compute palette on worker thread
 // from a tiny 64x64 sample so zero extra multi-megabyte RGB buffer crosses channels.
 let img = center_square(img);
 let pal_rgb = img.thumbnail(64, 64).to_rgb8();
 let palette = AdaptivePalette::from_rgb_pixels(pal_rgb.as_raw());
 let resized = img.thumbnail(1024, 1024);
 let rgba_img = resized.to_rgba8();
 let (w, h) = rgba_img.dimensions();
 let _ = tx.send(BgTaskResult::CoverArtLoaded {
 track_id: tid,
 width: w,
 height: h,
 rgba: rgba_img.into_raw(),
 palette,
 });
 }
 }
 });
 }

 fn spawn_remote_search(&mut self, target: SearchTarget, label: String, query: String) {
 match target {
 SearchTarget::SearchTab => {
 self.search_ui.searching_remote = true;
 self.search_ui.status_text = format!("Searching for \"{query}\"...");
 }
 SearchTarget::Album => {}
 SearchTarget::ExploreTab => {
 self.explore_ui.searching = true;
 self.explore_ui.active_curated_label = label.clone();
 self.explore_ui.mixes_page = 0;
 self.explore_ui.status_text = format!("Loading \"{label}\" from YouTube Music & Add-ons...");
 }
 }
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 thread::spawn(move || {
 let mut items = search_youtube_music_songs(&query, &cookie).unwrap_or_default();
 if target == SearchTarget::SearchTab {
 if let Ok(mut videos) = search_youtube_music_videos(&query, &cookie) {
 items.append(&mut videos);
 }
 }
 let res = if items.is_empty() { Err("No results from YouTube Music.".to_string()) } else { Ok(items) };
 let _ = tx.send(BgTaskResult::YtmSearchDone { target, label, res });
 });
 }

 fn spawn_play_ytm_item(&mut self, item: YtmSearchItem) {
 self.explore_ui.caching_video_id = Some(item.video_id.clone());
 self.search_ui.caching_video_id = Some(item.video_id.clone());
 let tidal_base = self.addons.effective_audio_addon_base_url(
 &self.vault,
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 self.explore_ui.status_text = if tidal_base.trim().is_empty() {
 format!("Buffering \"{}\" from YouTube Music\u{2026}", item.title)
 } else {
 format!("Resolving \"{}\" via Add-on (16/24-bit FLAC)\u{2026}", item.title)
 };
 self.search_ui.status_text = self.explore_ui.status_text.clone();

 let tx = self.bg_tx.clone();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 let cookie_snap = self.vault.ytm_cookie_header.clone();
 let cache_dir = data_root_dir().join("cache");
 thread::spawn(move || {
 // Resolve playlist / mix / station / album cards (e.g. Archive Mix, New Release Mix, MGA STATION)
 let mut item = item;
 if item.video_id.starts_with("playlist:") || item.video_id.starts_with("browse:") {
 let tracks = resolve_ytm_collection_tracks(&item.video_id, &item.title, &item.artist, &cookie_snap);
 if let Some(first) = tracks.first().cloned() {
 item = first;
 } else {
 let _ = tx.send(BgTaskResult::StreamedTrackReady(Err(format!("Could not resolve tracks for \"{}\".", item.title))));
 return;
 }
 }
 // Task 3 Fix: Always prefer TIDAL 16-bit/24-bit FLAC add-on before falling back to YTM/yt-dlp!
 if let Some(opaque_id) = item.video_id.strip_prefix("tidal:") {
 // The Add-on queue label carries the real TIDAL quality ("Add-on · HI_RES_LOSSLESS").
 // Use those attributes instead of hardcoding, so the request and labels match the item.
 let declared_quality = item.album.split('\u{00b7}').nth(1).map(|q| q.trim().to_string()).filter(|q| !q.is_empty()).unwrap_or_else(|| "HI_RES_LOSSLESS".into());
 let declared_format = if declared_quality.to_ascii_uppercase().contains("LOSSLESS") || declared_quality.to_ascii_uppercase().starts_with("HI_RES") { "flac".to_string() } else { String::new() };
 let t_item = rechord_pc::integrations::streaming::TidalSearchItem {
 opaque_id: opaque_id.to_string(),
 title: item.title.clone(),
 artist: item.artist.clone(),
 album: item.album.clone(),
 duration_secs: item.duration_secs,
 artwork_url: item.thumbnail_url.clone(),
 format: declared_format,
 audio_quality: declared_quality,
 explicit: false,
 isrc: String::new(),
 album_artist: item.artist.clone(),
 track_number: 1,
 track_total: 1,
 disc_number: 1,
 disc_total: 1,
 release_date: String::new(),
 copyright: String::new(),
 share_url: String::new(),
 };
 let tidal_dl = if !tidal_base.trim().is_empty() {
 rechord_pc::integrations::streaming::tidal_download_to(&tidal_base, &t_item, &cache_dir)
 } else if addons_snap.is_account_addon_active(rechord_pc::addons::AccountProvider::Tidal, &vault_snap) {
 rechord_pc::integrations::streaming::tidal_native_download_to(
 &t_item,
 &vault_snap.tidal_access_token,
 &vault_snap.tidal_refresh_token,
 &vault_snap.tidal_client_id,
 &vault_snap.tidal_country_code,
 &cache_dir,
 true,
 false,
 )
 } else {
 Err("No active TIDAL source".into())
 };
 if let Ok(dl) = tidal_dl {
 let probed = rechord_pc::library::probe_audio_file(&dl.path, &format!("tidal::{opaque_id}"));
 let entry = TrackEntry {
 id: format!("tidal::{opaque_id}"),
 title: item.title, artist: item.artist, album: item.album, genre: probed.genre.clone(), year: probed.year.clone(), track_number: probed.track_number,
 duration_secs: if item.duration_secs > 0.0 { item.duration_secs } else { probed.duration_secs },
 format: rechord_pc::integrations::streaming::tidal_format_label(&dl.codec).unwrap_or_else(|| probed.format.clone()),
 sample_rate: if dl.sample_rate > 0 { dl.sample_rate } else { probed.sample_rate },
 bit_depth: if rechord_pc::integrations::streaming::is_lossy_codec(&dl.codec) { None } else { dl.bit_depth.or(probed.bit_depth) },
 bitrate_kbps: if dl.bitrate_kbps > 0 { dl.bitrate_kbps } else { probed.bitrate_kbps },
 channels: if probed.channels > 0 { probed.channels } else { 2 },
 media_kind: rechord_pc::library::MediaKind::Audio, video_width: 0, video_height: 0, video_fps: 0.0, video_is_hdr: false,
 file_path: Some(dl.path.to_string_lossy().to_string()), stream_url: None, youtube_video_id: None,
 source_label: "Add-on".into(), favorite: false, star_rating: 0, play_count: 0,
 last_played_epoch_secs: 0, added_epoch_secs: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
 cover_url: item.thumbnail_url,
 };
 let _ = tx.send(BgTaskResult::StreamedTrackReady(Ok(entry)));
 return;
 }
 }
 let res = resolve_recommendation_audio(
 &item.title,
 &item.artist,
 &item.album,
 &item.video_id,
 item.duration_secs,
 item.thumbnail_url,
 &tidal_base,
 &addons_snap,
 &vault_snap,
 &cache_dir,
 );
 let _ = tx.send(BgTaskResult::StreamedTrackReady(res));
 });
 }

 fn refill_video_queue(&mut self) {
 // Rule: the played video + 50 recommended videos, refilled by 50 when
 // 5 or fewer remain. Fetch runs off the UI thread.
 if self.video_queue.len() > 5 {
 return;
 }
 let Some(seed) = self.video_queue_seed.clone() else { return };
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 thread::spawn(move || {
 let items = fetch_video_recommendation_items(&seed.video_id, &seed.artist, &seed.title, &cookie);
 let _ = tx.send(BgTaskResult::VideoQueueLoaded { seed_video_id: seed.video_id, items });
 });
 }

 fn spawn_play_ytm_video(&mut self, item: YtmSearchItem) {
 // Music videos are off by default: video results play their audio only
 // until video playback is enabled in Settings.
 if !self.config.video_playback_enabled {
 self.spawn_ytm_audio_only(item);
 return;
 }
 self.search_ui.caching_video_id = Some(item.video_id.clone());
 self.search_ui.status_text = format!("Buffering video \"{}\" from YouTube\u{2026}", item.title);
 let tx = self.bg_tx.clone();
 let cap_720p = self.config.video_quality_cap_720p;
 let cache_dir = data_root_dir().join("cache").join("videos");
 let next_video_id = self.video_queue.first().map(|v| v.video_id.clone());
 thread::spawn(move || {
 // Small audio track first, then start the video from a seekable URL so
 // FFmpeg buffers progressively instead of waiting for the whole MP4.
 let audio = cache_track_audio_locally(&item.video_id, None)
 .or_else(|_| { std::thread::sleep(std::time::Duration::from_millis(500)); cache_track_audio_locally(&item.video_id, None) });
 match audio {
 Ok(audio_path) => match resolve_video_stream_url(&item.video_id, cap_720p) {
 Ok(video_url) => {
 // v1.04: pre-buffer ~40% of the MP4 before playback starts, and keep
 // downloading the rest; when fully buffered, the next video is warmed.
 let play_url = match prebuffer_video_stream(&item.video_id, &video_url, &cache_dir, 0.40, std::time::Duration::from_secs(6), next_video_id.as_deref(), cap_720p) {
 Ok(p) => p.to_string_lossy().to_string(),
 Err(_) => video_url,
 };
 let _ = tx.send(BgTaskResult::YtmVideoStreamReady { item, video_url: play_url, audio_path });
 }
 Err(_) => {
 // URL streaming unavailable: download the MP4 and play it locally.
 let res = download_video_mp4(&item.video_id, &cache_dir, cap_720p);
 let _ = tx.send(BgTaskResult::YtmVideoPlayReady { item, result: res });
 }
 },
 Err(e) => {
 // Audio fetch failed (often a transient 403): fall back to the full MP4,
 // which carries its own audio.
 let res = download_video_mp4(&item.video_id, &cache_dir, cap_720p)
 .map_err(|e2| format!("{e}; fallback failed: {e2}"));
 let _ = tx.send(BgTaskResult::YtmVideoPlayReady { item, result: res });
 }
 }
 });
 }

 fn drain_background_events(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
 let mut playback_events = Vec::new();
 while let Ok(ev) = self.player.events_rx.try_recv() {
 playback_events.push(ev);
 }
 for ev in playback_events {
 match ev {
 PlaybackEvent::TrackChanged(t) => self.on_track_started(t),
 PlaybackEvent::NeedsStreamResolve { queue_index, track } => {
 self.spawn_resolve_queued_track(queue_index, track);
 }
 PlaybackEvent::PlaybackError(err) => {
 // v0.094: surface decode/device errors instead of silently
 // advancing to a track that looks like it is playing.
 self.player.last_error = Some(err.clone());
                    if let Ok(mut snap) = self.player.telemetry.write() {
                        snap.exclusive_lock_held = false;
                        snap.decoder_name = "Playback Failed".into();
                        snap.source_sample_rate = 0;
                        snap.output_sample_rate = 0;
                        snap.decoded_bit_depth = 0;
                        snap.output_valid_bits = 0;
                        snap.compressed_bitrate_kbps = 0;
                    }
 self.player.is_playing = false;
 self.search_ui.status_text = format!("Playback error: {err}");
 self.explore_ui.status_text = format!("Playback error: {err}");
 }
 PlaybackEvent::QueueEnded => {
 self.discord.clear();
 self.maybe_start_recommendations(true);
 }
 }
 }

 // Upload newest decoded video frame into egui texture when playing video.
 // Clone the frame under the read lock, then release it BEFORE the
 // ColorImage conversion + GPU texture upload: holding the lock across
 // the upload stalled the decoder thread's writes (and delayed its
 // pause/stop acknowledgements) for the whole upload.
 if self.video_engine.is_active() {
 let last_seq = self.video_frame_tex.as_ref().map(|(_, _, _, seq)| *seq);
 let new_frame = self
 .video_engine
 .latest_frame
 .read()
 .ok()
 .and_then(|slot| {
 slot.as_ref()
 .filter(|f| Some(f.frame_seq) != last_seq)
 .cloned()
 });
 if let Some(f) = new_frame {
 let color_img =
 egui::ColorImage::from_rgba_unmultiplied([f.width, f.height], &f.rgba);
 match &mut self.video_frame_tex {
 Some((handle, w, h, seq)) if *w == f.width && *h == f.height => {
 handle.set(color_img, egui::TextureOptions::LINEAR);
 *seq = f.frame_seq;
 }
 _ => {
 let handle = ctx.load_texture(
 "rechord_live_video_frame",
 color_img,
 egui::TextureOptions::LINEAR,
 );
 self.video_frame_tex = Some((handle, f.width, f.height, f.frame_seq));
 }
 }
 }
 }

 // Load the cached profile photo once (no re-sync once linked).
 if !self.avatar_cache_tried {
 self.avatar_cache_tried = true;
 if self.ytm_avatar_tex.is_none() {
 if let Ok(bytes) = std::fs::read(data_root_dir().join("cache").join("account_avatar.png")) {
 if let Ok(img) = image::load_from_memory(&bytes) {
 let rgba = img.to_rgba8();
 self.ytm_avatar_tex = Some(ctx.load_texture(
 "ytm_profile_avatar",
 egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()),
 egui::TextureOptions::LINEAR,
 ));
 }
 }
 }
 }

 while let Ok(res) = self.bg_rx.try_recv() {
 match res {
 BgTaskResult::LoadingProgress { kind_label, done, total } => { self.loading_job_label = Some(kind_label); self.loading_job_progress = Some((done, total)); }
 BgTaskResult::GenreBatchProgress(u) => {
 // Incremental checkpoint from the classifier: patch the library, save,
 // and keep the progress modal live.
 self.loading_job_progress = Some((u.done, u.total));
 if !u.current_track.trim().is_empty() {
 self.loading_job_label = Some(format!("Classifying genres - {}", u.current_track));
 }
 let patch_map: std::collections::HashMap<String, String> = u.patches.into_iter().collect();
 if !patch_map.is_empty() {
 for t in &mut self.library.tracks {
 if let Some(g) = patch_map.get(&t.id) { t.genre = g.clone(); }
 }
 let _ = self.library.save();
 }
 }
 BgTaskResult::QobuzAuthDone(res) => {
 self.addons_ui.auth_busy_label = None;
 match res {
 Ok(sess) => {
 self.addons_ui.auth_error = None;
 self.vault.qobuz_user_auth_token = sess.user_auth_token;
 self.vault.qobuz_user_id = sess.user_id;
 self.vault.qobuz_display_name = sess.display_name.clone();
 self.vault.qobuz_subscription = sess.subscription_label.clone();
 self.vault.qobuz_app_id = sess.app_id;
 self.vault.qobuz_app_secret = sess.app_secret;
 let _ = save_vault(&self.vault);
 self.addons.on_account_auth_changed(rechord_pc::addons::AccountProvider::Qobuz, true, &self.vault);
 self.search_ui.addon_error = None;
 self.addons_ui.active_auth_modal = None;
 let msg = if sess.can_stream {
 format!("Qobuz Add-on active: {} ({}) — Streaming & FLAC Downloads enabled.", sess.display_name, sess.subscription_label)
 } else {
 format!("Qobuz signed in ({}) — no active streaming subscription (30s previews only).", sess.display_name)
 };
 self.addons_ui.banner = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 Err(e) => {
 let msg = format!("Qobuz sign-in failed: {e}");
 self.addons_ui.auth_error = Some(msg.clone());
 self.addons_ui.banner = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 }
 }
 BgTaskResult::TidalAuthDone(res) => {
 self.addons_ui.auth_busy_label = None;
 match res {
 Ok(sess) => {
 self.addons_ui.auth_error = None;
 self.vault.tidal_access_token = sess.access_token;
 if !sess.refresh_token.is_empty() {
 self.vault.tidal_refresh_token = sess.refresh_token;
 }
 if sess.expires_epoch > 0 {
 self.vault.tidal_expires_epoch = sess.expires_epoch;
 }
 if !sess.country_code.is_empty() {
 self.vault.tidal_country_code = sess.country_code;
 }
 self.vault.tidal_user_label = sess.user_label.clone();
 let _ = save_vault(&self.vault);
 self.addons.on_account_auth_changed(rechord_pc::addons::AccountProvider::Tidal, true, &self.vault);
 self.search_ui.addon_error = None;
 self.addons_ui.active_auth_modal = None;
 let msg = format!("TIDAL PKCE Add-on active: {} — Streaming & FLAC Downloads enabled.", sess.user_label);
 self.addons_ui.banner = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 Err(e) => {
 let msg = format!("TIDAL sign-in failed: {e}");
 self.addons_ui.auth_error = Some(msg.clone());
 self.addons_ui.banner = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 }
 }
 BgTaskResult::DeezerAuthDone(res) => {
 self.addons_ui.auth_busy_label = None;
 match res {
 Ok(sess) => {
 self.addons_ui.auth_error = None;
 self.vault.deezer_arl = sess.arl;
 self.vault.deezer_api_token = sess.api_token;
 self.vault.deezer_user_label = sess.display_name.clone();
 self.vault.deezer_tier = sess.tier_label.clone();
 let _ = save_vault(&self.vault);
 self.addons.on_account_auth_changed(rechord_pc::addons::AccountProvider::Deezer, true, &self.vault);
 self.search_ui.addon_error = None;
 self.addons_ui.active_auth_modal = None;
 let msg = format!("Deezer Add-on active: {} ({}) — Streaming & FLAC Downloads enabled.", sess.display_name, sess.tier_label);
 self.addons_ui.banner = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 Err(e) => {
 let msg = format!("Deezer sign-in failed: {e}");
 self.addons_ui.auth_error = Some(msg.clone());
 self.addons_ui.banner = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 }
 }
 BgTaskResult::SpotifyAuthDone(res) => {
 self.settings_ui.pending_spotify_link = false;
 match res {
 Ok(cookie) => {
 self.vault.spotify_access_token = cookie;
 let _ = save_vault(&self.vault);
 self.settings_ui.status_notice = "Spotify linked via browser session (Stream-only).".into();
 }
 Err(e) => {
 self.settings_ui.status_notice = format!("Spotify sign-in: {e}");
 }
 }
 }
 BgTaskResult::QobuzSearchDone(res) => {
 match res {
 Ok(tracks) => { self.search_ui.qobuz_results = tracks; }
 Err(e) => { self.search_ui.status_text = format!("Qobuz search: {e}"); }
 }
 }
 BgTaskResult::QobuzStreamReady { item, download_only, result } => {
 self.search_ui.tidal_busy_item = None;
 match result {
 Ok(path) => {
 let mut entry = rechord_pc::library::probe_audio_file(&path, &format!("qobuz::{}", item.id));
 entry.title = item.title;
 entry.artist = item.artist;
 entry.album = item.album;
 entry.cover_url = item.artwork_url;
 entry.source_label = if download_only { "Downloaded · Qobuz (FLAC)".into() } else { "Stream · Qobuz".into() };
 if download_only {
 self.library.upsert_track(entry);
 let _ = self.library.save();
 self.search_ui.status_text = format!("Downloaded FLAC: {}", path.display());
 } else {
 self.video_engine.stop();
 self.player.play_queue(vec![entry], 0);
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 Err(e) => {
 let msg = format!("Qobuz error: {e}");
 self.search_ui.status_text = msg.clone();
 self.player.last_error = Some(msg);
 }
 }
 }
 BgTaskResult::ToolsUpdateDone(res) => {
 self.settings_ui.updating_tools = false;
 self.settings_ui.tools_status = Some(rechord_pc::platform::process_utils::detect_bundled_tools());
 match res {
 Ok(msg) => {
 self.settings_ui.tools_update_notice = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 Err(e) => {
 let msg = format!("Tool update failed: {e}");
 self.settings_ui.tools_update_notice = msg.clone();
 self.settings_ui.status_notice = msg;
 }
 }
 }
 BgTaskResult::DeezerSearchDone(res) => {
 match res {
 Ok(tracks) => { self.search_ui.deezer_results = tracks; }
 Err(e) => { self.search_ui.status_text = format!("Deezer search: {e}"); }
 }
 }
 BgTaskResult::DeezerFileReady { item, download_only, result } => {
 self.search_ui.tidal_busy_item = None;
 match result {
 Ok(path) => {
 let mut entry = rechord_pc::library::probe_audio_file(&path, &format!("deezer::{}", item.id));
 entry.title = item.title;
 entry.artist = item.artist;
 entry.album = item.album;
 entry.cover_url = item.artwork_url;
 entry.source_label = if download_only { "Downloaded · Deezer (FLAC)".into() } else { "Stream · Deezer".into() };
 if download_only {
 self.library.upsert_track(entry);
 let _ = self.library.save();
 self.search_ui.status_text = format!("Downloaded FLAC: {}", path.display());
 } else {
 self.video_engine.stop();
 self.player.play_queue(vec![entry], 0);
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 Err(e) => {
 let msg = format!("Deezer error: {e}");
 self.search_ui.status_text = msg.clone();
 self.player.last_error = Some(msg);
 }
 }
 }
 BgTaskResult::GenreMapDone(report) => { self.loading_job_label = None; self.loading_job_progress = None; self.loading_job_cancel = None; if let Some(scanned) = report.scanned_tracks { if !scanned.is_empty() { self.library.tracks = scanned; } } let patch_map: std::collections::HashMap<String, String> = report.patches.into_iter().collect(); for t in &mut self.library.tracks { if let Some(g) = patch_map.get(&t.id) { t.genre = g.clone(); } } let _ = self.library.save(); self.library_ui.status_message = if report.cancelled { format!("Genre mapping cancelled ({} local, {} online saved).", report.mapped_local, report.mapped_net) } else { format!("Mapped {} local & {} online genres.", report.mapped_local, report.mapped_net) }; }
 BgTaskResult::LyricsLoaded { track_id, lyrics, active_provider, providers } => {
 if self.loaded_lyrics_track_id.as_deref() == Some(track_id.as_str()) {
 self.lyrics = lyrics;
 self.active_lyrics_provider = active_provider;
 self.lyrics_providers = providers;
 self.lyrics_loading = false;
 }
 }
 BgTaskResult::SingleLyricsProviderDone { track_id, provider, lyrics } => {
 if self.loaded_lyrics_track_id.as_deref() == Some(track_id.as_str()) {
 if let Some(mut lyr) = lyrics {
 lyr.per_track_offset_ms = self.lyrics.per_track_offset_ms;
 for e in &mut self.lyrics_providers {
 if e.id == provider {
 e.status = rechord_pc::lyrics::ProviderFetchStatus::Found;
 e.lyrics = Some(lyr.clone());
 }
 }
 self.lyrics = lyr;
 self.active_lyrics_provider = Some(provider);
 self.show_lyrics_provider_picker = false;
 } else {
 for e in &mut self.lyrics_providers {
 if e.id == provider {
 e.status = rechord_pc::lyrics::ProviderFetchStatus::NotFound;
 }
 }
 }
 }
 }
 BgTaskResult::CoverArtLoaded {
 track_id,
 width,
 height,
 rgba,
 palette,
 } => {
 if self.loaded_art_track_id.as_deref() == Some(track_id.as_str()) {
                    self.current_cover_rgba = Some((width, height, rgba.clone()));
 self.base_palette = palette;
 self.refresh_palette();
 if let Some(gl) = frame.gl() {
 self.album_gl_tex = Some(upload_rgba_to_gl_texture(
 gl,
 self.album_gl_tex,
 width,
 height,
 &rgba,
 ));
 }
 let color_img = egui::ColorImage::from_rgba_unmultiplied(
 [width as usize, height as usize],
 &rgba,
 );
 self.album_egui_tex = Some(ctx.load_texture(
 format!("album_art_{track_id}"),
 color_img,
 egui::TextureOptions::LINEAR,
 ));
 }
 }
 BgTaskResult::BeatTrackReady { track_id, profile } => {
 if self.loaded_beat_track_id.as_deref() == Some(track_id.as_str()) {
 self.active_beat_profile = Some(profile);
 }
 }
 BgTaskResult::CoverDownloaded { key, result } => {
 self.cover_pending.remove(&key);
 match result {
 Ok((w, h, rgba)) if w > 0 && h > 0 && rgba.len() == (w as usize) * (h as usize) * 4 => {
 // Queue decoded RGBA for frame-budgeted GPU upload. The queue must
 // never silently drop a cover: a dropped one would be re-requested
 // forever (it looked like images vanishing). Dedupe by key instead.
 if self.pending_cover_keys.insert(key.clone()) {
 self.pending_cover_uploads.push_back((key, w, h, rgba));
 }
 }
 _ => {
 if self.cover_failed.len() < 512 {
 self.cover_failed.insert(key);
 }
 }
 }
 }
 BgTaskResult::TidalSearchDone(res) => {
 match res {
 Ok(items) => {
 self.search_ui.status_text =
 format!("Add-on: {} result(s).", items.len());
 self.search_ui.tidal_results = items;
 }
 Err(e) => {
 self.search_ui.status_text = format!("Add-on search failed: {e}");
 }
 }
 }
 BgTaskResult::TidalFileReady {
 item,
 download_only,
 queue_next,
 result,
 codec,
 sample_rate,
 bit_depth,
 bitrate_kbps,
 } => {
 self.search_ui.tidal_busy_item = None;
 match result {
 Ok(path) => {
 // Honest queue metadata from the ACTUAL downloaded
 // bytes: the add-on's reported codec/rates first,
 // then a local probe of the file. (Previously every
 // TIDAL entry was hardcoded M4A/0.0k — including
 // genuine FLAC-in-MP4 DASH — which also persisted
 // into the library.)
 let probed =
 rechord_pc::library::probe_audio_file(&path, &format!("tidal::{}", item.opaque_id));
 let mut track = TrackEntry {
 id: format!("tidal::{}", item.opaque_id),
 title: item.title.clone(),
 artist: item.artist.clone(),
 album: item.album.clone(),
 genre: probed.genre.clone(), year: probed.year.clone(),
 track_number: probed.track_number,
 duration_secs: if item.duration_secs > 0.0 {
 item.duration_secs
 } else {
 probed.duration_secs
 },
 format: rechord_pc::integrations::streaming::tidal_format_label(&codec)
 .unwrap_or_else(|| probed.format.clone()),
 sample_rate: if sample_rate > 0 {
 sample_rate
 } else {
 probed.sample_rate
 },
 // Lossy codecs have no meaningful bit depth
 // (the server synthesises 16) — leave None so
 // the label reads "AAC 44.1k", not "AAC 16/44.1k".
 bit_depth: if rechord_pc::integrations::streaming::is_lossy_codec(&codec) {
 None
 } else {
 bit_depth.or(probed.bit_depth)
 },
 bitrate_kbps: if bitrate_kbps > 0 {
 bitrate_kbps
 } else {
 probed.bitrate_kbps
 },
 channels: 2,
 media_kind: rechord_pc::library::MediaKind::Audio,
 video_width: 0,
 video_height: 0,
 video_fps: 0.0,
 video_is_hdr: false,
 file_path: Some(path.to_string_lossy().to_string()),
 stream_url: None,
 youtube_video_id: None,
 source_label: if download_only {
 format!("Add-on download: {}", path.display())
 } else if queue_next {
 "Add-on queue".into()
 } else {
 "Add-on stream".into()
 },
 favorite: false,
 star_rating: 0,
 play_count: 0,
 last_played_epoch_secs: 0, added_epoch_secs: std::time::SystemTime::now()
 .duration_since(std::time::UNIX_EPOCH)
 .map(|d| d.as_secs())
 .unwrap_or(0),
 cover_url: item.artwork_url.clone(),
 };
 if probed.channels > 0 {
 track.channels = probed.channels;
 }
 if download_only {
 self.library.upsert_track(track.clone());
 let _ = self.library.save();
 }
 // If the search row promised FLAC but TIDAL served
 // no lossless rendition, say so instead of quietly
 // substituting AAC (the fallback still plays).
 let lossy_substitution = rechord_pc::integrations::streaming::is_lossy_codec(&codec)
 && item.format.eq_ignore_ascii_case("flac");
 if download_only {
 self.search_ui.status_text = if lossy_substitution {
 format!(
 "Downloaded \"{}\" to {} (AAC — no lossless rendition of this track)",
 item.title,
 path.display()
 )
 } else {
 format!("Downloaded \"{}\" to {}", item.title, path.display())
 };
 } else if queue_next {
 self.player.enqueue_next(track);
 self.search_ui.status_text = format!("Queued \"{}\" to play next.", item.title);
 } else {
 self.video_engine.stop();
 self.player.play_queue(vec![track], 0);
 self.navigate_to(AppTab::NowPlaying);
 self.search_ui.status_text = if lossy_substitution {
 format!(
 "Add-on returned AAC for \"{}\" (no lossless rendition) — playing lossy fallback.",
 item.title
 )
 } else {
 format!("Streaming \"{}\" via add-on.", item.title)
 };
 }
 }
 Err(e) => {
 let msg = format!(
 "Add-on {} failed: {e}",
 if download_only { "download" } else { "stream" }
 );
 self.search_ui.status_text = msg.clone();
 self.player.last_error = Some(msg);
 }
 }
 }
 BgTaskResult::YtmAvatar(bytes) => {
 if let Some(bytes) = bytes {
 if let Ok(img) = image::load_from_memory(&bytes) {
 let rgba = img.to_rgba8();
 // Persist the picture so it is linked once and never re-synced.
 let cache = data_root_dir().join("cache");
 let _ = std::fs::create_dir_all(&cache);
 let _ = std::fs::write(cache.join("account_avatar.png"), &bytes);
 let tex = ctx.load_texture(
 "ytm_profile_avatar",
 egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()),
 egui::TextureOptions::LINEAR,
 );
 self.ytm_avatar_tex = Some(tex);
 }
 }
 }
 BgTaskResult::CookieExtractDone(res) => {
 match res {
 Ok(header) => {
 self.config.ytm_cookie_header = header.clone();
 self.vault.ytm_cookie_header = header;
 let _ = rechord_pc::storage::secure_vault::save_vault(&self.vault);
 self.persist_config();
 self.invalidate_home_ytm_feed();
 self.spawn_home_ytm_feed();
 self.settings_ui.pending_ytm_link = false;
 self.explore_ui.ytm_link_pending = false;
 self.explore_ui.status_text =
 "Signed in to YouTube Music from your browser cookie.".into();
 self.settings_ui.status_notice =
 "YouTube Music linked from browser sign-in.".into();
 self.setup_gate_active = false;
 self.setup_ui.status = "YouTube Music linked.".into();
 // Pick up the account picture right away (only when none is linked yet -
 // a linked photo is never re-synced).
 if !data_root_dir().join("cache").join("account_avatar.png").exists() {
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 thread::spawn(move || {
 let bytes = fetch_ytm_avatar_url(&cookie)
 .and_then(|url| fetch_image_bytes(&url))
 .or_else(|| rechord_pc::integrations::cookie_extract::browser_profile_picture());
 let _ = tx.send(BgTaskResult::YtmAvatar(bytes));
 });
 }
 // Stay on the user's current view while background YTM sync continues.
 }
 Err(e) => {
 let msg = format!(
 "Automatic sign-in failed ({e}). Stay signed in in the browser, then click Sign in with Google again."
 );
 self.explore_ui.status_text = msg.clone();
 self.settings_ui.status_notice = msg.clone();
 self.setup_ui.status = msg;
 }
 }
 }
 BgTaskResult::TrackCachedNoPlay { item, source_label, result } => {
 match result {
 Ok(path) => {
 let track = item.to_track_entry(Some(path), &source_label);
 self.library.upsert_track(track);
 let _ = self.library.save();
 if let Some(page) = &mut self.album_page {
 page.note = format!("Downloaded \"{}\" to your library.", item.title);
 page.error.clear();
 }
 }
 Err(e) => {
 if let Some(page) = &mut self.album_page {
 page.error = e;
 page.note.clear();
 }
 }
 }
 }
 BgTaskResult::AlbumPlayAllCached { shuffle, result } => {
 match result {
 Ok(entries) if !entries.is_empty() => {
 if shuffle {
 self.player.shuffle = true;
 }
 self.player.play_queue(entries, 0);
 }
 Ok(_) => {
 if let Some(page) = &mut self.album_page {
 page.error = "No playable tracks could be loaded.".into();
 }
 }
 Err(e) => {
 if let Some(page) = &mut self.album_page {
 page.error = e;
 }
 }
 }
 }
 BgTaskResult::GuestResolved(item) => {
 if let Some(item) = item {
 self.spawn_play_ytm_item(item);
 }
 }
 BgTaskResult::HostTrackResolved { track_id, video_id } => {
 if let Some(vid) = video_id {
 if !vid.is_empty() {
 self.host_resolved_vids.insert(track_id, vid);
 }
 }
 }
 BgTaskResult::RecommendationsLoaded { seed_id, entries } => {
 if seed_id != self.rec_chain_seed_id {
 // A new chain started while this batch was downloading.
 } else {
 self.rec_chain_in_flight = false;
 // Local files win over streams for the same song.
 let entries: Vec<TrackEntry> = entries.into_iter().map(|e| self.prefer_local_recommendation(e)).collect();
 // Only take over if playback is still sitting on the
 // ended seed track (the user may have started something
 // else while the first recommendation was downloading).
 let still_on_seed = self
 .player
 .current_track()
 .map(|t| t.id == seed_id)
 .unwrap_or(false);
 if still_on_seed && !entries.is_empty() {
 self.rec_chain_added += entries.len();
 self.player.play_queue(entries, 0);
 }
 }
 }
 BgTaskResult::RecommendationsAppended { seed_id, entries } => {
 if seed_id == self.rec_chain_seed_id {
 self.rec_chain_in_flight = false;
 // Local files win over streams for the same song.
 let entries: Vec<TrackEntry> = entries.into_iter().map(|e| self.prefer_local_recommendation(e)).collect();
 let mut added = 0usize;
 for e in entries {
 if !self.player.queue.iter().any(|t| t.id == e.id) {
 self.player.enqueue_back(e);
 added += 1;
 }
 }
 self.rec_chain_added += added;
 if added == 0 {
 self.rec_chain_failed = true;
 }
 }
 }
 BgTaskResult::RecommendationsFailed { seed_id, msg } => {
 if seed_id == self.rec_chain_seed_id {
 self.search_ui.status_text = msg;
 self.rec_chain_in_flight = false;
 self.rec_chain_failed = true;
 }
 }
 BgTaskResult::LibraryScanDone { tracks, added, label } => {
 self.library_scanning = false;
 self.library.tracks = tracks;
 let _ = self.library.save();
 self.settings_ui.status_notice =
 format!("{label} \u{2014} {added} new tracks ({} total).", self.library.tracks.len());
 }
 BgTaskResult::StreamDownloadDone { result } => {
 match result {
 Ok(entry) => {
 self.search_ui.status_text =
 format!("Downloaded \"{}\" to your library.", entry.title);
 self.explore_ui.status_text = self.search_ui.status_text.clone();
 for t in &mut self.player.queue {
 if t.id == entry.id {
 *t = entry.clone();
 }
 }
 self.library.upsert_track(entry);
 let _ = self.library.save();
 }
 Err(e) => {
 self.search_ui.status_text = format!("Download failed: {e}");
 }
 }
 }
 BgTaskResult::YtmVideoPlayReady { item, result } => {
 self.search_ui.caching_video_id = None;
 match result {
 Ok(path) => {
 let id = format!("video::{}", item.video_id);
 self.video_title = item.title.clone();
 let mut entry = rechord_pc::library::probe_local_video_entry(&path, &id);
 entry.title = item.title;
 entry.artist = item.artist;
 entry.album = item.album;
 entry.cover_url = item.thumbnail_url;
 entry.youtube_video_id = Some(item.video_id.clone());
 entry.source_label = "YouTube Video".into();
 self.play_track_or_video(entry);
 self.precache_next_video(&item.video_id);
 }
 Err(e) => self.search_ui.status_text = format!("Could not play video: {e}"),
 }
 }
 BgTaskResult::VideoQueueLoaded { seed_video_id, items } => {
 let current_matches = self.video_queue_seed.as_ref().map(|s| s.video_id == seed_video_id).unwrap_or(false);
 if current_matches {
 for it in items {
 if it.video_id == seed_video_id { continue; }
 if self.video_queue.iter().any(|q| q.video_id == it.video_id) { continue; }
 self.video_queue.push(it);
 if self.video_queue.len() >= 50 { break; }
 }
 }
 }
 BgTaskResult::YtmVideoStreamReady { item, video_url, audio_path } => {
 self.search_ui.caching_video_id = None;
 self.video_title = item.title.clone();
 let mut audio = rechord_pc::library::probe_audio_file(&audio_path, &format!("video-audio::{}", item.video_id));
 audio.title = item.title.clone();
 audio.artist = item.artist.clone();
 audio.album = item.album.clone();
 audio.cover_url = item.thumbnail_url.clone();
 audio.youtube_video_id = Some(item.video_id.clone());
 audio.source_label = "YouTube Video".into();
 if self.config.video_playback_enabled {
 self.search_ui.status_text = format!("Playing video \"{}\".", item.title);
 self.video_engine.stop();
 self.video_engine.play_video(std::path::Path::new(&video_url), 0.0);
 self.video_audio_active = true;
 } else {
 // Video is disabled: the video stage never opens, the audio plays alone.
 self.search_ui.status_text = format!("Playing audio of \"{}\" (video disabled in Settings).", item.title);
 self.video_audio_active = false;
 }
 self.player.play_queue(vec![audio], 0);
 self.navigate_to(AppTab::NowPlaying);
 if self.config.video_playback_enabled {
 self.precache_next_video(&item.video_id);
 }
 self.video_queue_seed = Some(item.clone());
 self.refill_video_queue();
 }
 BgTaskResult::SnippetExportDone(res) => {
                    self.loading_job_label = None;
                    self.loading_job_progress = None;
                    self.loading_job_cancel = None;
                    match res {
                        Ok(out) => {
                            let msg = format!("Saved {}s Story snippet to {}", out.duration_secs, out.output_path.display());
                            self.search_ui.status_text = msg.clone();
                            self.explore_ui.status_text = msg;
                            rechord_pc::platform::process_utils::reveal_in_file_manager(&out.output_path);
                        }
                        Err(e) => {
                            let msg = format!("Story snippet export failed: {e}");
                            self.search_ui.status_text = msg.clone();
                            self.explore_ui.status_text = msg;
                        }
                    }
                }
                BgTaskResult::YtmAudioOnlyReady { item, result } => {
 self.search_ui.caching_video_id = None;
 match result {
 Ok(audio_path) => {
 let mut audio = rechord_pc::library::probe_audio_file(&audio_path, &format!("video-audio::{}", item.video_id));
 audio.title = item.title.clone();
 audio.artist = item.artist.clone();
 audio.album = item.album.clone();
 audio.cover_url = item.thumbnail_url.clone();
 audio.youtube_video_id = Some(item.video_id.clone());
 audio.source_label = "YouTube Video \u{00b7} Audio".into();
 self.video_audio_active = false;
 self.search_ui.status_text = format!("Playing audio of \"{}\" (video disabled in Settings).", item.title);
 self.player.play_queue(vec![audio], 0);
 self.navigate_to(AppTab::NowPlaying);
 // The queue starts from this searched song: fill it with its
 // recommendations exactly like a normal song play.
 self.maybe_start_recommendations(false);
 }
 Err(e) => self.search_ui.status_text = format!("Could not play video audio: {e}"),
 }
 }
 BgTaskResult::QueuedTrackResolved { queue_index, requested_id, result } => {
 self.search_ui.caching_video_id = None;
 match result {
 Ok(resolved) => {
 let slot_matches = self.player.queue.get(queue_index).map(|t| t.id == requested_id).unwrap_or(false);
 if !slot_matches {
 // A newer play replaced this slot while it was resolving.
 } else if resolved.file_path.is_none() && resolved.stream_url.is_none() {
 // Never re-enter resolve for an entry that still has no audio.
 self.search_ui.status_text = format!("Could not play \"{}\": no audio source.", resolved.title);
 self.player.stop_playback();
 self.player.last_error = Some("Resolved track has no audio source.".into());
 } else {
 self.search_ui.status_text = format!(
 "Playing \"{}\" ({}).",
 resolved.title,
 resolved.quality_short()
 );
 self.player.update_resolved_track(queue_index, &requested_id, resolved, true);
 }
 }
 Err(e) => {
 // Stop on the failed track instead of skipping through the whole queue
 // (the old auto-skip turned every failed resolve into a play loop).
 self.search_ui.status_text = format!("Could not play track: {e}");
 let slot_matches = self.player.queue.get(queue_index).map(|t| t.id == requested_id).unwrap_or(false);
 if self.player.current_index == Some(queue_index) && slot_matches {
 self.player.stop_playback();
 self.player.last_error = Some(e);
 }
 }
 }
 }
 BgTaskResult::VideoAudioReady { track, video_path, result } => {
 match result {
 Ok(audio_path) => {
 if self.config.video_playback_enabled {
 // Delay frames by the DAC lead-in so lip-sync starts
 // aligned with the first audible sample.
 let delay_ms = if self.player.prefer_exclusive {
 self.config.dac_lead_in_silence_ms as u64
 } else {
 0
 };
 self.video_engine
 .play_video_delayed(&video_path, 0.0, delay_ms);
 self.video_audio_active = true;
 } else {
 self.video_audio_active = false;
 }
 let mut at = track.clone();
 at.file_path = Some(audio_path.to_string_lossy().to_string());
 at.media_kind = rechord_pc::library::MediaKind::Audio;
 at.source_label =
 format!("Video audio \u{00b7} {}", track.source_label);
 self.player.play_queue(vec![at], 0);
 // Keep the recommendation chain going for video-sourced audio too.
 self.maybe_start_recommendations(false);
 }
 Err(e) => {
 if self.config.video_playback_enabled {
 self.video_engine.play_video(&video_path, 0.0);
 self.video_audio_active = false;
 self.video_engine.status_message =
 format!("Video playing without audio: {e}");
 } else {
 self.video_audio_active = false;
 self.search_ui.status_text = format!("Could not extract the video's audio: {e}");
 }
 }
 }
 }
 BgTaskResult::ExploreFeaturedLoaded(res) => {
 self.explore_ui.featured_loading = false;
 if let Ok(items) = res {
 if !items.is_empty() {
 self.explore_ui.live_featured = items
 .iter()
 .map(|it| {
 let tag = if it.album.contains("Add-on") {
 it.album.to_uppercase()
 } else if it.album == "SPOTIFY" {
 "SPOTIFY".into()
 } else {
 "YOUTUBE MUSIC".into()
 };
 rechord_pc::ui::explore_view::LiveFeaturedItem {
 title: it.title.clone(),
 artist: it.artist.clone(),
 thumb_url: it.thumbnail_url.clone(),
 video_id: it.video_id.clone(),
 query: format!("{} {}", it.artist, it.title),
 tag,
 }
 })
 .collect();
 if self.explore_ui.results.is_empty() {
 self.explore_ui.results = items;
 }
 }
 }
 }
 BgTaskResult::YtmHomeSectionsLoaded(res) => {
 self.home_ytm_loading = false;
 self.home_ytm_loaded = true;
 match res {
 Ok(sections) => {
 self.home_ytm_offsets = vec![0; sections.len()];
 self.home_ytm_sections = sections;
 self.home_ytm_status = if self.home_ytm_sections.is_empty() {
 "Your YouTube Music home returned no shelves.".into()
 } else {
 String::new()
 };
 }
 Err(e) => self.home_ytm_status = format!("Could not load your YouTube Music home: {e}"),
 }
 }
 BgTaskResult::StreamedTrackReady(res) => {
 self.explore_ui.caching_video_id = None;
 self.search_ui.caching_video_id = None;
 let tail = std::mem::take(&mut self.pending_play_all_tail);
 match res {
 Ok(entry) => {
 self.explore_ui.status_text = format!(
 "Playing \"{}\" ({}) from {}.",
 entry.title,
 entry.quality_short(),
 entry.source_label
 );
 self.search_ui.status_text = self.explore_ui.status_text.clone();
 self.video_engine.stop();
 self.video_audio_active = false;
 let mut queue = vec![entry];
 for it in tail {
 queue.push(it.to_track_entry(None, "Explore Queue (Add-on / YTM)"));
 }
 self.player.play_queue(queue, 0);
 if self.active_tab != AppTab::AlbumDetail
 && !matches!(self.listen_together.role, ListenRole::Joined { .. })
 {
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 Err(e) => {
 self.explore_ui.status_text = format!("Stream failed: {e}");
 self.search_ui.status_text = self.explore_ui.status_text.clone();
 }
 }
 }
 BgTaskResult::RelayHealthChecked(msg) => {
 self.listen_ui.feedback = msg;
 }
 BgTaskResult::YtmSearchDone { target, label, res } => match target {
 SearchTarget::SearchTab => {
 self.search_ui.searching_remote = false;
 match res {
 Ok(items) => {
 self.search_ui.status_text =
 format!("Found {} remote results.", items.len());
 self.search_ui.remote_results = items;
 }
 Err(e) => self.search_ui.status_text = e,
 }
 }
 SearchTarget::Album => {
 if let Some(page) = &mut self.album_page {
 page.loading = false;
 match res {
 Ok(mut items) => {
 let q = page.query.clone();
 items.sort_by(|x, y| {
 let sx = rechord_pc::integrations::streaming::search_match_score(&q, &x.title, &x.artist);
 let sy = rechord_pc::integrations::streaming::search_match_score(&q, &y.title, &y.artist);
 sy.cmp(&sx)
 });
 page.tracks = items;
 }
 Err(e) => {
 page.error = e;
 }
 }
 }
 }
 SearchTarget::ExploreTab => {
 self.explore_ui.searching = false;
 match res {
 Ok(items) => {
 self.explore_ui.status_text =
 format!("Loaded {} curated tracks for \"{label}\".", items.len());
 self.explore_ui.results = items;
 }
 Err(e) => self.explore_ui.status_text = e,
 }
 }
 },
 BgTaskResult::YtmTrackCached {
 item,
 source_label,
 result,
 } => {
 self.explore_ui.caching_video_id = None;
 self.search_ui.caching_video_id = None;
 match result {
 Ok(cached_path) => {
 let track = item.to_track_entry(Some(cached_path), &source_label);
 self.video_engine.stop();
 self.player.play_queue(vec![track], 0);
 if self.active_tab != AppTab::AlbumDetail {
 self.navigate_to(AppTab::NowPlaying);
 }
 self.explore_ui.status_text =
 format!("Playing \"{}\" ({source_label}).", item.title);
 }
 Err(e) => {
 self.explore_ui.status_text = e.clone();
 self.search_ui.status_text = e;
 }
 }
 }
 BgTaskResult::SpotifyImported(res) => match res {
 Ok((pl_name, imported)) => {
 self.library.create_playlist(&pl_name);
 let mut matched_local = 0;
 for (title, artist, album) in &imported {
 let local_match = self.library.tracks.iter().find(|t| {
 t.title.eq_ignore_ascii_case(title)
 && t.artist.to_lowercase().contains(&artist.to_lowercase())
 });
 if let Some(m) = local_match {
 let id = m.id.clone();
 self.library.add_to_playlist(&pl_name, &id);
 matched_local += 1;
 } else {
 let stub_id = format!(
 "spotify::{}::{}",
 artist.to_lowercase(),
 title.to_lowercase()
 );
 self.library.upsert_track(TrackEntry {
 id: stub_id.clone(),
 title: title.clone(),
 artist: artist.clone(),
 album: album.clone(),
 genre: String::new(), year: None,
 track_number: None,
 duration_secs: 200.0,
 format: "SPOTIFY".into(),
 sample_rate: 48_000,
 bit_depth: None,
 bitrate_kbps: 0,
 channels: 2,
 media_kind: MediaKind::Audio,
 video_width: 0,
 video_height: 0,
 video_fps: 0.0,
 video_is_hdr: false,
 file_path: None,
 stream_url: None,
 youtube_video_id: None,
 source_label: format!("Spotify: {pl_name}"),
 favorite: false,
 star_rating: 0,
 play_count: 0,
 last_played_epoch_secs: 0, added_epoch_secs: 0,
 cover_url: None,
 });
 self.library.add_to_playlist(&pl_name, &stub_id);
 }
 }
 let _ = self.library.save();
 let status = format!(
 "Imported \"{pl_name}\" ({} tracks, {} matched locally).",
 imported.len(),
 matched_local
 );
 self.explore_ui.spotify_status = status.clone();
 self.settings_ui.spotify_status = status;
 }
 Err(e) => { self.explore_ui.spotify_status = e.clone(); self.settings_ui.spotify_status = e; }
 },
 }
 }

 // Frame-budgeted GPU texture uploads: a handful per frame so burst
 // downloads never stall the 60 FPS UI thread, but fast enough to drain the
 // whole library in a couple of seconds.
 for _ in 0..4 {
 let Some((key, w, h, rgba)) = self.pending_cover_uploads.pop_front() else {
 break;
 };
 self.pending_cover_keys.remove(&key);
 if self.ambient_fallback_gl_tex.is_none() {
 if let Some(gl) = frame.gl() {
 self.ambient_fallback_gl_tex = Some(upload_rgba_to_gl_texture(gl, None, w, h, &rgba));
 }
 }
 let tex = ctx.load_texture(
 &key,
 egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba),
 egui::TextureOptions::LINEAR,
 );
 if let Some(url) = key.strip_prefix("album:") {
 if self.album_cover_key == url {
 self.album_cover_tex = Some(tex);
 }
 } else if let Some(title) = key.strip_prefix("feat:") {
 if self.explore_ui.card_textures.len() >= 96 {
 if let Some(evict_k) = self.explore_ui.card_textures.keys().next().cloned() {
 self.explore_ui.card_textures.remove(&evict_k);
 }
 }
 self.explore_ui.card_textures.insert(title.to_string(), tex);
 } else if let Some(album_key) = key.strip_prefix("libcover:") {
 // Art textures are never offloaded: once loaded they stay in memory
 // until the app closes (the disk cache makes reloads cheap anyway).
 self.library_cover_tex.insert(album_key.to_string(), tex);
 } else if let Some(artist) = key.strip_prefix("artistphoto:") {
 // Freeze rule: a cached artist photo is never replaced.
 if !self.artist_photo_tex.contains_key(artist) {
 self.artist_photo_tex.insert(artist.to_string(), tex);
 }
 }
 }
 if !self.pending_cover_uploads.is_empty() {
 ctx.request_repaint_after(std::time::Duration::from_millis(16));
 }
 }

 fn refresh_palette(&mut self) {
 // Theme drives the palette: System = the default blue artwork palette,
 // Light = white paper, Dark = Tidal matte black, Glass = artwork palette
 // under the live OpenGL glass. "Disable blend effects" still wins.
 use rechord_pc::storage::persistence::ThemeMode;
 self.palette = match self.config.theme_mode {
 ThemeMode::System | ThemeMode::Glass => self.base_palette,
 ThemeMode::Light => AdaptivePalette::light_paper(),
 ThemeMode::Dark => AdaptivePalette::tidal_black(),
 };
 if self.config.disable_blend_effects {
 self.palette = AdaptivePalette::monochrome();
 }
 }

 fn apply_drawer_actions(&mut self, d_act: RightDrawerActions) {
 if d_act.close_lyrics {
 self.show_lyrics_drawer = false;
 }
 if d_act.close_queue {
 self.show_queue_drawer = false;
 }
 if let Some(ms) = d_act.seek_to_ms {
 self.player.seek_to_ms(ms);
 }
 if d_act.offset_delta_ms != 0 {
 self.lyrics.per_track_offset_ms =
 (self.lyrics.per_track_offset_ms + d_act.offset_delta_ms).clamp(-10_000, 10_000);
 if let Some(cur) = self.player.current_track() {
 let mut lcache = LyricsTimingCache::load();
 lcache.update_offset(&cur.title, &cur.artist, self.lyrics.per_track_offset_ms);
 let _ = lcache.save();
 }
 }
 if d_act.refetch_lyrics {
 if let Some(t) = self.player.current_track().cloned() {
 self.spawn_lyrics_fetch(&t);
 }
 }
 if let Some(idx) = d_act.play_queue_index {
 self.player.play_index(idx);
 }
 if let Some(idx) = d_act.add_to_library_index {
 if let Some(track) = self.player.queue.get(idx).cloned() {
 self.library.upsert_track(track);
 let _ = self.library.save();
 }
 }
 if let Some(rm) = d_act.remove_queue_index {
 if rm < self.player.queue.len() {
 self.player.queue.remove(rm);
 if let Some(cur) = self.player.current_index {
 if rm < cur {
 self.player.current_index = Some(cur - 1);
 } else if rm == cur {
 self.player.current_index = None;
 }
 }
 }
 }
 if let Some(idx) = d_act.play_video_index {
 if idx < self.video_queue.len() {
 let item = self.video_queue.remove(idx);
 self.spawn_play_ytm_video(item);
 }
 }
 if let Some(idx) = d_act.remove_video_index {
 if idx < self.video_queue.len() {
 self.video_queue.remove(idx);
 }
 }
 }

 fn toggle_active_favorite(&mut self) {
 if let Some(cur) = self.player.current_track().cloned() {
 let new_fav = self.library.toggle_favorite(&cur.id);
 if let Some(idx) = self.player.current_index {
 if let Some(q_track) = self.player.queue.get_mut(idx) {
 q_track.favorite = new_fav;
 }
 }
 let _ = self.library.save();
 }
 }

 fn set_active_star_rating(&mut self, stars: u8) {
 if let Some(cur) = self.player.current_track().cloned() {
 self.library.set_star_rating(&cur.id, stars);
 if let Some(idx) = self.player.current_index {
 if let Some(q_track) = self.player.queue.get_mut(idx) {
 q_track.star_rating = stars;
 }
 }
 let _ = self.library.save();
 }
 }

 fn open_video_file_dialog(&mut self) {
 if let Some(path) = rfd::FileDialog::new()
 .add_filter(
 "Video Files (H.266/H.265/H.264/MP4/AVI/MKV)",
 &["mp4", "mkv", "avi", "mov", "webm", "m4v", "wmv", "ts", "flv", "vvc", "266", "hevc"],
 )
 .pick_file()
 {
 if self.config.video_playback_enabled {
 self.player.stop_playback();
 self.video_engine.play_video(&path, 0.0);
 self.navigate_to(AppTab::NowPlaying);
 } else {
 // Video is disabled: play the file's audio track only.
 let id = format!("drop::{}", path.display());
 let entry = rechord_pc::library::probe_local_video_entry(&path, &id);
 self.play_track_or_video(entry);
 }
 }
 }
}

impl eframe::App for ReChordApp {
 fn on_exit(&mut self, gl: Option<&glow::Context>) {
 if let Some(gl) = gl {
 self.glass.destroy(gl);
 self.speaker.destroy(gl);
 if let Some(tex) = self.ambient_fallback_gl_tex.take() {
 unsafe {
 use eframe::glow::HasContext;
 gl.delete_texture(tex);
 }
 }
 }
 }

 fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
 let dt = ctx.input(|i| i.unstable_dt).clamp(0.0, 0.05);
 self.elapsed_anim_secs += dt;

 if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.show_fullscreen_lyrics {
     self.show_fullscreen_lyrics = false;
 }

 self.player.poll_frame();

 // Theme is the single appearance switch: Glass turns the glass stage on
 // (with its living aurora), Light swaps the egui chrome to light.
 {
 use rechord_pc::storage::persistence::ThemeMode;
 self.config.glass_ui_enabled = matches!(self.config.theme_mode, ThemeMode::Glass);
 if self.config.glass_ui_enabled {
 self.config.animated_glass_backdrop = true;
 }
 let want_light = matches!(self.config.theme_mode, ThemeMode::Light);
 self.refresh_palette();
 let tokens = rechord_pc::ui::theme::UiThemeTokens::for_mode(
 self.config.theme_mode,
 &self.palette,
 self.config.disable_blend_effects,
 );
 if self.applied_light != Some(want_light) {
 self.applied_light = Some(want_light);
 rechord_pc::ui::theme::apply_theme_tokens(ctx, &tokens);
 } else {
 rechord_pc::ui::theme::install_theme_tokens(ctx, tokens);
 }
 }
 // Keep the art cache complete: every cover/photo ends up in memory.
 self.warm_art_cache(ctx);

 // Playback error toast (foreground, above everything).
 if let Some(err_msg) = self.player.last_error.clone() {
 egui::Area::new(egui::Id::new("rechord_playback_error_toast"))
 .order(egui::Order::Foreground)
 .anchor(egui::Align2::CENTER_BOTTOM, egui::Vec2::new(0.0, -92.0))
 .show(ctx, |ui| {
 egui::Frame::new()
 .fill(egui::Color32::from_rgba_unmultiplied(44, 18, 22, 238))
 .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(228, 92, 102)))
 .corner_radius(egui::CornerRadius::same(14))
 .inner_margin(egui::Margin::symmetric(14, 9))
 .show(ui, |ui| {
 ui.horizontal(|ui| {
 ui.label(
 egui::RichText::new(format!("Playback error: {err_msg}"))
 .size(12.5)
 .color(egui::Color32::from_rgb(255, 224, 226)),
 );
 ui.add_space(8.0);
 if ui.small_button("Dismiss").clicked() {
 self.player.last_error = None;
 }
 });
 });
 });
 }

 // Browser-style page navigation: mouse side buttons (X1/X2 mapped by
 // egui-winit to PointerButton::Extra1/Extra2) + Alt+Arrow keys.
 if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
 self.go_back();
 } else if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
 self.go_forward();
 }
 if !ctx.wants_keyboard_input() {
 if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)) {
 self.go_back();
 } else if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight)) {
 self.go_forward();
 }
 }
 // Drag & drop files from Explorer: compatible audio/video plays immediately.
 {
 let dropped: Vec<PathBuf> = ctx.input(|i| {
 i.raw.dropped_files
 .iter()
 .filter_map(|f| f.path.clone())
 .collect()
 });
 if !dropped.is_empty() {
 let mut expanded_paths: Vec<PathBuf> = Vec::new();
                    for p in &dropped {
                        if p.is_dir() {
                            for dent in walkdir::WalkDir::new(p).follow_links(false).into_iter().flatten() {
                                if dent.file_type().is_file() {
                                    expanded_paths.push(dent.into_path());
                                }
                            }
                        } else if p.is_file() {
                            expanded_paths.push(p.clone());
                        }
                    }
                    expanded_paths.sort();
                    let mut entries: Vec<TrackEntry> = Vec::new();
                    for path in &expanded_paths {
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        let is_aud = rechord_pc::library::AUDIO_EXTENSIONS.contains(&ext.as_str());
                        let is_vid = rechord_pc::video::is_video_extension(&ext);
                        if !is_aud && !is_vid {
                            continue;
                        }
                        // Reuse an existing library entry for the same file (e.g. a
                        // TIDAL download `tidal::<id>`) instead of adding a second
                        // `drop::<path>` copy of the same song.
                        let path_key = path.to_string_lossy().replace('\\', "/").to_lowercase();
                        let existing = self
                            .library
                            .tracks
                            .iter()
                            .find(|t| {
                                t.file_path
                                    .as_deref()
                                    .map(|fp| fp.replace('\\', "/").to_lowercase() == path_key)
                                    .unwrap_or(false)
                            })
                            .cloned();
                        let entry = if let Some(existing) = existing {
                            existing
                        } else {
                            let id = format!("drop::{}", path.display());
                            let entry = if is_vid {
                                rechord_pc::library::probe_local_video_entry(path, &id)
                            } else {
                                rechord_pc::library::probe_audio_file(path, &id)
                            };
                            self.library.upsert_track(entry.clone());
                            entry
                        };
                        entries.push(entry);
                    }
 let _ = self.library.save();
 if !entries.is_empty() {
 let all_audio = entries
 .iter()
 .all(|e| e.media_kind == rechord_pc::library::MediaKind::Audio);
 if all_audio && entries.len() > 1 {
 self.video_engine.stop();
 self.video_audio_active = false;
 self.player.play_queue(entries, 0);
 self.navigate_to(AppTab::NowPlaying);
 } else if let Some(first) = entries.first().cloned() {
 self.play_track_or_video(first);
 }
 }
 }
 }

 // Resume grace for the drift check below: when both engines start
 // playing again, hold off correction for 2s so the WASAPI worker can
 // finish re-acquiring the DAC. Without this, the first frame after a
 // >2s pause always saw >400ms of artificial drift (audio position
 // still frozen, video already running) and fired a full video
 // restart (stop+join+ffprobe) on the UI thread — a multi-second
 // freeze, worst in fullscreen.
 let both_playing_now = self.video_audio_active
 && self.video_engine.is_active()
 && self.video_engine.is_playing
 && self.player.is_playing;
 if both_playing_now && !self.video_was_both_playing {
 self.video_last_resync = Instant::now();
 }
 self.video_was_both_playing = both_playing_now;

 // Video/audio drift correction: the WASAPI clock is the reference.
 // If decoded video has drifted >400ms from it (start offset or decode
 // pacing), re-seek the video to the audio position (throttled to 2s).
 if self.video_audio_active
 && self.video_engine.is_active()
 && self.video_engine.is_playing
 && self.player.is_playing
 && self.video_last_resync.elapsed() > std::time::Duration::from_secs(2)
 {
 self.video_last_resync = Instant::now();
 let vp = self.video_engine.position_ms();
 let ap = self.player.position_ms();
 let dur = self.video_engine.duration_ms().max(1);
 if vp.abs_diff(ap) > 400 {
 self.video_engine.seek_to_fraction(ap as f32 / dur as f32);
 }
 }

 self.drain_background_events(ctx, frame);
 self.sync_listen_together();

 // Space toggles on the initial key-down only. `key_pressed` also
 // fires for OS auto-repeat, so a held/rapidly tapped spacebar used
 // to flip play/pause dozens of times: every flip queued a full
 // exclusive-DAC release/reacquire on the audio thread (and, for
 // video, could trigger a UI-thread restart via the drift check),
 // freezing the window for seconds. Edge-detect the press, latch
 // until release, and enforce a 300ms minimum between toggles.
 let mut space_tap = false;
 let mut space_released = false;
 ctx.input(|i| {
 for ev in &i.events {
 if let egui::Event::Key {
 key: egui::Key::Space,
 pressed,
 repeat: false,
 ..
 } = ev
 {
 if *pressed {
 space_tap = true;
 } else {
 space_released = true;
 }
 }
 }
 });
 if space_released {
 self.space_down = false;
 }
 if space_tap && !self.space_down {
 self.space_down = true;
 if !ctx.wants_keyboard_input()
 && self.last_space_toggle.elapsed() >= Duration::from_millis(300)
 {
 self.last_space_toggle = Instant::now();
 if self.video_engine.is_active() {
 self.video_engine.toggle_pause();
 if self.video_audio_active {
 self.player.toggle_play_pause();
 }
 } else {
 self.player.toggle_play_pause();
 self.sync_discord_presence();
 }
 }
 }

 let progress_01 = self.player.progress_01();
 if !self.video_engine.is_active() {
 self.vinyl
 .update_physics(dt, self.player.is_playing, progress_01);
 let pos_secs_live = self.player.position_ms() as f32 / 1000.0;
 self.speaker.update_physics_with_audio(
 dt,
 self.player.is_playing,
 pos_secs_live,
 self.active_beat_profile.as_ref(),
 );
 }

 // Adaptive GPU-safe frame pacing:
 // - Minimized window: 0 FPS (zero GPU wakeups!).
 // - Idle / paused: 0 FPS (purely event-driven, 0% idle GPU).
 // - Playing on Now Playing / Video / Appearance modal: capped at 60 FPS focused (30 FPS unfocused)
 //   instead of uncapped `request_repaint()` so high-Hz monitors or VSync-off drivers never cause GPU spikes!
 // - Playing on Home / Library / EQ / Explore / Settings: 4 FPS (250 ms) for clock/scrubber ticks only.
 let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
 let is_focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
 if !is_minimized {
 let needs_smooth_anim = self.video_engine.is_playing
 || self.show_vinyl_appearance
 || self.show_tape_appearance
 || self.show_speaker_appearance
 || self.replay_modal.open
 || (self.active_tab == AppTab::NowPlaying
 && (self.player.is_playing
 || self.vinyl.angular_velocity > 0.01
 || (self.layout == PlayerLayout::Speaker && self.speaker.bass_env.abs() > 0.005)));
 // Fixed 60 FPS (16,666,667 ns) lock for Glass UI / Now Playing / Video,
 // 30 FPS (33,333,333 ns) unfocused, 4 FPS on static tabs, 0 FPS paused/idle.
 if needs_smooth_anim || self.config.animated_glass_backdrop {
 let ns = if is_focused { 16_666_667 } else { 33_333_333 };
 ctx.request_repaint_after(std::time::Duration::from_nanos(ns));
 } else if self.player.is_playing {
 ctx.request_repaint_after(std::time::Duration::from_millis(250));
 }
 }

 let snap_clone = {
 if let Ok(mut snap) = self.player.telemetry.write() {
 if let Ok(cfg) = self.shared_peq.read() {
 let sr = snap.output_sample_rate.max(44_100) as f64;
 let active = cfg.enabled && cfg.active_band_count() > 0;
 snap.peq_active = active;
 snap.peq_dsp_mode = if !active {
 PeqDspMode::Bypassed
 } else if cfg.hardware_dac_peq_passthrough {
 PeqDspMode::HardwareDacOffload
 } else {
 PeqDspMode::Software64BitDirect
 };
 snap.peq_active_bands = cfg.active_band_count();
 snap.peq_preamp_db = cfg.effective_preamp_db(sr) as f32;
 }
 snap.clone()
 } else {
 Default::default()
 }
 };

 let pos_ms = self.player.position_ms();
 let dur_ms = self.player.duration_ms();
 let elapsed_s = pos_ms / 1000;
 let dur_s = dur_ms / 1000;
 let elapsed_str = format!("{}:{:02}", elapsed_s / 60, elapsed_s % 60);
 let duration_str = format!("{}:{:02}", dur_s / 60, dur_s % 60);

 let cur_track = self.player.current_track().cloned();
 let cur_title = cur_track
 .as_ref()
 .map(|t| t.title.as_str())
 .unwrap_or("No Track Playing");
 let cur_artist = cur_track
 .as_ref()
 .map(|t| t.artist.as_str())
 .unwrap_or("Add a folder in Media Library or browse Explore");
 let cur_album = cur_track
 .as_ref()
 .map(|t| t.album.as_str())
 .unwrap_or("ReChord PC");
 let cur_source = cur_track
 .as_ref()
 .map(|t| t.source_label.as_str())
 .unwrap_or(&snap_clone.source_label);

 // Fullscreen video: hide every chrome panel so the stage owns the screen.
 let video_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
 && self.video_engine.is_active();
 let lyrics_fullscreen_now = self.show_fullscreen_lyrics && self.active_tab == AppTab::NowPlaying && !video_fullscreen;
 let hide_chrome = video_fullscreen || lyrics_fullscreen_now;

 // v1.06: Back/Forward moved from a top strip to each screen's title row.
 let can_back = !self.nav_back.is_empty() || (self.active_tab == AppTab::Library && !self.library_ui.back_stack.is_empty());
 let can_fwd = !self.nav_forward.is_empty() || (self.active_tab == AppTab::Library && !self.library_ui.forward_stack.is_empty());
 let mut nav = NavHeader::new(can_back, can_fwd);

 // =====================================================================
 // v1.9 canvas: deep obsidian navy with one faint cool glow.
 // =====================================================================
 let replay_summary_frame = rechord_pc::ui::replay_experience::cached_replay_summary(
 ctx,
 &self.library,
 &self.listening_history,
 &self.config.listen_together_nickname,
 );
 self.glass.begin_frame();
 install_glass_renderer_with_backdrop(
 ctx,
 &self.glass,
 self.config.glass_ui_enabled,
 self.config.animated_glass_backdrop,
 self.config.glass_blur_intensity,
 );
 rechord_pc::ui::glass_shell::set_unfolding_sleeves_enabled(
 ctx,
 self.config.unfolding_vinyl_sleeves,
 );
 let bg_painter = ctx.layer_painter(egui::LayerId::background());
 if self.config.glass_ui_enabled && self.config.animated_glass_backdrop && !is_minimized {
 let backdrop_tex = self.album_gl_tex.or(self.ambient_fallback_gl_tex);
 let cols = [
 self.palette.vinyl_primary,
 self.palette.vinyl_secondary,
 self.palette.vinyl_highlight,
 ];
 self.glass.paint_ambient_backdrop(
 &bg_painter,
 ctx.screen_rect(),
 self.elapsed_anim_secs,
 backdrop_tex,
 cols,
 self.config.disable_blend_effects,
 );
 self.glass.capture_and_blur(
 &bg_painter,
 ctx.screen_rect(),
 0,
 self.config.glass_blur_intensity,
 );
 } else {
 paint_tidal_matte_backdrop(
 &bg_painter,
 ctx.screen_rect(),
 &self.palette,
 self.active_tab == AppTab::NowPlaying && !self.config.disable_blend_effects,
 );
 }
 // GL fence for frame pacing (kept on the foreground layer).
 if !is_minimized && self.config.glass_ui_enabled {
 let fg_painter = ctx.layer_painter(egui::LayerId::new(
 egui::Order::Foreground,
 egui::Id::new("rechord_gl_fence_layer"),
 ));
 self.glass.enqueue_frame_fence(&fg_painter, ctx.screen_rect());
 }

 // =====================================================================
 // ZONE 2b: ANDROID TAB BAR (drawn first so the media bar sits above it)
 // =====================================================================
 if !hide_chrome && self.config.android_ui {
 self.show_android_chrome(ctx);
 }

 // =====================================================================
 // ZONE 1: PERSISTENT BOTTOM BAR (ONLY OUTSIDE Now Playing!)
 // =====================================================================
 if !hide_chrome && self.active_tab != AppTab::NowPlaying {
 egui::TopBottomPanel::bottom("rechord_global_player_bar")
 .resizable(false)
 .exact_height(72.0)
 .show_separator_line(false)
 .frame(egui::Frame::new().fill(egui::Color32::TRANSPARENT).inner_margin(egui::Margin::same(0)))
 .show(ctx, |ui| {
 paint_glass_painter(&ui.painter().with_clip_rect(ctx.screen_rect()), ui.max_rect(), 0.0, GlassTier::FloatingChrome, false);
 let bar_act = show_persistent_bottom_bar(
 ui,
 cur_title,
 cur_artist,
 self.player.is_playing,
 cur_track.as_ref().map(|t| t.favorite).unwrap_or(false),
 self.player.shuffle,
 self.player.repeat,
 progress_01,
 &elapsed_str,
 &duration_str,
 self.player.volume_01,
 self.show_lyrics_drawer,
 self.show_queue_drawer,
 self.album_egui_tex.as_ref().map(|t| t.id()),
 &snap_clone,
 &self.palette,
 cur_track.is_some(),
 &self.badges,
 self.config.android_ui,
 );

 if bar_act.jump_to_now_playing {
 self.navigate_to(AppTab::NowPlaying);
 }
 if bar_act.toggle_play {
 self.player.toggle_play_pause();
 self.sync_discord_presence();
 }
 if bar_act.prev_track {
 self.player.prev_track();
 }
 if bar_act.next_track {
 self.player.next_track();
 }
 if bar_act.toggle_like {
 self.toggle_active_favorite();
 }
 if bar_act.toggle_shuffle {
 if self.player.shuffle { self.player.disable_smart_shuffle_restore_order(); } else { self.player.enable_smart_shuffle_sync(); }
 }
 if bar_act.cycle_repeat {
 self.player.repeat = self.player.repeat.cycle();
 }
 if let Some(p) = bar_act.seek_changed {
 self.player.seek_to_fraction(p);
 }
 if let Some(v) = bar_act.volume_changed {
 self.player.set_volume(v);
 if let Some(id) = self.player.active_device_id.clone() {
 self.config.per_dac_volume.insert(id, v);
 }
 }
 if bar_act.toggle_lyrics_drawer {
 self.show_fullscreen_lyrics = !self.show_fullscreen_lyrics;
 if self.show_fullscreen_lyrics { self.show_lyrics_drawer = false; }
 self.narrow_drawer_prefer_queue = false;
 }
 if bar_act.toggle_queue_drawer {
 self.show_queue_drawer = !self.show_queue_drawer;
 self.narrow_drawer_prefer_queue = true;
 }
 if bar_act.open_audio_output {
 self.show_audio_output = !self.show_audio_output;
 }
 if bar_act.open_audio_pipeline {
 self.show_pipeline = true;
 }
 if bar_act.open_peq {
 if self.active_tab == AppTab::ParametricEq { self.navigate_to(AppTab::NowPlaying); } else { self.navigate_to(AppTab::ParametricEq); }
 }
 });
 }

 // =====================================================================
 // ZONE 2: CLASSIC LEFT RAIL (v1.08b redesign)
 // =====================================================================
 if !hide_chrome && !self.config.android_ui {
 self.show_classic_rail(ctx);
 }


 // =====================================================================
 // ZONE 3: DUAL SIDE-BY-SIDE DRAWERS (Lyrics & Queue simultaneously on wide screens)
 // =====================================================================
 let screen_w = ctx.screen_rect().width();
 let both_drawers = self.show_lyrics_drawer && self.show_queue_drawer;
 let monitor_w = ctx.input(|i| i.viewport().monitor_size.map_or(0.0, |s| s.x));
 // v0.094: hard floor so Media Library can never be squeezed into the drawers.
 let dual_min_w = if monitor_w > 0.0 { 1280.0_f32.min(monitor_w - 24.0).max(1024.0) } else { 1280.0 };
 let desired_min_w = if !hide_chrome && both_drawers { dual_min_w } else { 1024.0 };
 if (self.applied_min_inner_w - desired_min_w).abs() > 0.5 {
 self.applied_min_inner_w = desired_min_w;
 ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(desired_min_w, 720.0)));
 }
 // v0.093/v0.094: grow once when both drawers open on a narrow window.
 if !hide_chrome && both_drawers && !self.prev_dual_drawers && screen_w < 1560.0 {
 let target_w = if monitor_w > 0.0 { 1560.0_f32.min(monitor_w - 24.0) } else { 1560.0 }.max(dual_min_w);
 if target_w > screen_w + 8.0 {
 ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(target_w, ctx.screen_rect().height())));
 }
 }
 self.prev_dual_drawers = both_drawers;
 let can_show_both = screen_w >= 1500.0;
 if !hide_chrome && self.show_lyrics_drawer && self.show_queue_drawer && can_show_both {
 egui::SidePanel::right("rechord_queue_panel_dual")
 .resizable(true)
 .show_separator_line(false)
 .default_width(280.0)
 .min_width(240.0)
 .max_width(360.0)
 .frame(
 egui::Frame::new()
 .fill(egui::Color32::TRANSPARENT)
 .inner_margin(egui::Margin::symmetric(12, 10)),
 )
 .show(ctx, |ui| {
 paint_glass_painter(&ui.painter().with_clip_rect(ctx.screen_rect()), ui.max_rect().expand2(egui::vec2(12.0, 10.0)), 0.0, GlassTier::ShellPanel, false);
 let act = show_queue_panel(
 ui,
 &self.player.queue,
 self.player.current_index,
 &self.video_queue,
 &self.library,
 &self.badges,
 &self.palette,
 );
 self.apply_drawer_actions(act);
 });

 egui::SidePanel::right("rechord_lyrics_panel_dual")
 .resizable(true)
 .show_separator_line(false)
 .default_width(300.0)
 .min_width(240.0)
 .max_width(400.0)
 .frame(
 egui::Frame::new()
 .fill(egui::Color32::TRANSPARENT)
 .inner_margin(egui::Margin::symmetric(12, 10)),
 )
 .show(ctx, |ui| {
 paint_glass_painter(&ui.painter().with_clip_rect(ctx.screen_rect()), ui.max_rect().expand2(egui::vec2(12.0, 10.0)), 0.0, GlassTier::ShellPanel, false);
 let act = show_lyrics_panel(
 ui,
 &self.lyrics,
 self.lyrics_loading,
 pos_ms,
 self.config.lyrics_offset_ms,
 self.config.romanize_cjk_lyrics,
 self.config.blur_unfocused_lyrics,
 &self.palette,
 );
 self.apply_drawer_actions(act);
 });
 } else if !hide_chrome && (self.show_lyrics_drawer || self.show_queue_drawer) {
 egui::SidePanel::right("rechord_single_right_drawer")
 .resizable(true)
 .show_separator_line(false)
 .default_width(330.0)
 .min_width(270.0)
 .max_width(460.0)
 .frame(
 egui::Frame::new()
 .fill(egui::Color32::TRANSPARENT)
 .inner_margin(egui::Margin::symmetric(12, 10)),
 )
 .show(ctx, |ui| {
 paint_glass_painter(&ui.painter().with_clip_rect(ctx.screen_rect()), ui.max_rect().expand2(egui::vec2(12.0, 10.0)), 0.0, GlassTier::ShellPanel, false);
 if self.show_lyrics_drawer && self.show_queue_drawer {
 ui.horizontal(|ui| {
 if ui
 .selectable_label(!self.narrow_drawer_prefer_queue, "See Lyrics")
 .clicked()
 {
 self.narrow_drawer_prefer_queue = false;
 }
 if ui
 .selectable_label(self.narrow_drawer_prefer_queue, "Play Queue")
 .clicked()
 {
 self.narrow_drawer_prefer_queue = true;
 }
 });
 ui.separator();
 }

 let show_q = (self.show_queue_drawer && !self.show_lyrics_drawer)
 || (self.show_queue_drawer
 && self.show_lyrics_drawer
 && self.narrow_drawer_prefer_queue);

 let act = if show_q {
 show_queue_panel(
 ui,
 &self.player.queue,
 self.player.current_index,
 &self.video_queue,
 &self.library,
 &self.badges,
 &self.palette,
 )
 } else {
 show_lyrics_panel(
 ui,
 &self.lyrics,
 self.lyrics_loading,
 pos_ms,
 self.config.lyrics_offset_ms,
 self.config.romanize_cjk_lyrics,
 self.config.blur_unfocused_lyrics,
 &self.palette,
 )
 };
 self.apply_drawer_actions(act);
 });
 }

 // =====================================================================
 // ZONE 4: MAIN CENTRAL STAGE
 // =====================================================================
 egui::CentralPanel::default()
 .frame(
 if hide_chrome {
 egui::Frame::new()
 .fill(egui::Color32::TRANSPARENT)
 .corner_radius(egui::CornerRadius::ZERO)
 .inner_margin(egui::Margin::same(0))
 } else if self.config.android_ui {
 egui::Frame::new()
 .fill(if self.config.glass_ui_enabled { egui::Color32::TRANSPARENT } else { rechord_pc::ui::theme::theme_tokens(ctx).canvas })
 .corner_radius(egui::CornerRadius::ZERO)
 .inner_margin(egui::Margin { left: 36, right: 36, top: 14, bottom: 14 })
 } else {
 egui::Frame::new()
 .fill(egui::Color32::TRANSPARENT)
 .stroke(if self.config.glass_ui_enabled { egui::Stroke::NONE } else { egui::Stroke::new(1.0, rechord_pc::ui::theme::theme_tokens(ctx).border) })
 .corner_radius(egui::CornerRadius::same(12))
 .outer_margin(egui::Margin { left: 12, right: 12, top: 9, bottom: 11 })
 .inner_margin(egui::Margin { left: 23, right: 23, top: 13, bottom: 13 })
 },
 )
 .show(ctx, |ui| {
 if !hide_chrome && !self.config.android_ui {
 let stage_card = egui::Rect::from_min_max(
 ui.max_rect().min - egui::vec2(23.0, 13.0),
 ui.max_rect().max + egui::vec2(23.0, 13.0),
 );
 let unclipped_stage = ui.painter().with_clip_rect(ctx.screen_rect());
 paint_glass_painter(&unclipped_stage, stage_card, 12.0, GlassTier::StageContainer, false);
 }
 // Lay the content out in a child ui so an over-wide child can never grow
 // the frame itself: egui sizes Frame backgrounds from the content's
 // min_rect, which used to push the stage's right border off-screen.
 let mut stage_ui = ui.new_child(
 egui::UiBuilder::new()
 .max_rect(ui.max_rect())
 .layout(egui::Layout::top_down(egui::Align::Min)),
 );
 let ui = &mut stage_ui;
 // One control pill for every menu in the app.
 rechord_pc::ui::theme::apply_control_style(ui);
 let out = match self.active_tab {
 AppTab::Home => {
 self.show_home_tab(ui, &mut nav);
 if nav.back { self.go_back(); }
 if nav.forward { self.go_forward(); }
 }
 AppTab::AlbumDetail => {
 let mut play_item: Option<YtmSearchItem> = None;
 let mut download_item: Option<YtmSearchItem> = None;
 let mut fav_toggle: Option<String> = None;
 let mut play_all = false;
 let mut shuffle_all = false;

 match self.album_page.clone() {
 Some(page) => {
 {
 let desired_url = page.cover_url.clone().or_else(|| {
 page.tracks.first().and_then(|t| t.thumbnail_url.clone())
 });
 if let Some(url) = desired_url {
 let key = format!("album:{url}");
 if self.album_cover_key != url
 && !self.cover_pending.contains(&key)
 {
 self.spawn_cover_download(key, url);
 }
 }
 }
 ui.horizontal(|ui| {
 let (cover_rect, _) = ui.allocate_exact_size(egui::Vec2::new(132.0, 132.0), egui::Sense::hover());
 if let Some(tex) = &self.album_cover_tex {
 ui.put(
 cover_rect,
 egui::Image::new((tex.id(), cover_rect.size()))
 .corner_radius(egui::CornerRadius::same(12)),
 );
 } else {
 ui.painter().rect_filled(cover_rect, egui::CornerRadius::same(12), self.palette.button_fill);
 let initial = page.title.chars().next().unwrap_or('?').to_uppercase().next().unwrap_or('?');
 ui.painter().text(
 cover_rect.center(),
 egui::Align2::CENTER_CENTER,
 initial.to_string(),
 egui::FontId::proportional(44.0),
 self.palette.accent_soft.gamma_multiply(0.8),
 );
 }
 ui.add_space(14.0);
 ui.vertical(|ui| {
 ui.label(egui::RichText::new(&page.title).size(26.0).strong().color(egui::Color32::WHITE));
 ui.label(egui::RichText::new(&page.artist).size(15.0).color(egui::Color32::from_gray(200)));
 let total_secs: f64 = page.tracks.iter().map(|t| t.duration_secs).sum();
 let total_str = if total_secs >= 3600.0 {
 format!("{}:{:02}:{:02}", (total_secs / 3600.0) as u64, ((total_secs % 3600.0) / 60.0) as u64, (total_secs % 60.0) as u64)
 } else {
 format!("{}:{:02}", (total_secs / 60.0) as u64, (total_secs % 60.0) as u64)
 };
 ui.label(egui::RichText::new(format!("{} TRACKS ({})", page.tracks.len(), total_str)).size(11.5).color(egui::Color32::from_gray(160)));
 if !page.subtitle.is_empty() {
 ui.label(egui::RichText::new(&page.subtitle).size(11.5).color(egui::Color32::from_gray(150)));
 }
 ui.add_space(8.0);
 ui.horizontal(|ui| {
 let play_resp = ui.add(
 egui::Button::new(egui::RichText::new("\u{25b6} Play").strong().color(egui::Color32::from_rgb(14, 16, 20)))
 .fill(self.palette.accent)
 .corner_radius(egui::CornerRadius::same(18)),
 );
 if play_resp.clicked() && !page.tracks.is_empty() && !page.loading {
 play_all = true;
 }
 let shuffle_resp = ui.add(
 egui::Button::new(egui::RichText::new("\u{21c4} Shuffle").color(egui::Color32::WHITE))
 .fill(egui::Color32::from_rgb(38, 41, 48))
 .corner_radius(egui::CornerRadius::same(18)),
 );
 if shuffle_resp.clicked() && !page.tracks.is_empty() && !page.loading {
 shuffle_all = true;
 }
 });
 });
 });

 ui.add_space(10.0);
 ui.separator();
 if !page.note.is_empty() {
 ui.label(egui::RichText::new(&page.note).size(12.0).color(self.palette.accent_soft));
 ui.add_space(4.0);
 }

 if page.loading {
 ui.label(egui::RichText::new("Loading album...").size(13.0).color(egui::Color32::from_gray(175)));
 } else if !page.error.is_empty() {
 ui.label(egui::RichText::new(&page.error).size(13.0).color(egui::Color32::from_rgb(255, 150, 150)));
 } else if page.tracks.is_empty() {
 ui.label(egui::RichText::new("No tracks found for this release.").size(13.0).color(egui::Color32::from_gray(175)));
 } else {
 let fav_ids: std::collections::HashSet<String> = self
 .library
 .tracks
 .iter()
 .filter(|t| t.favorite)
 .map(|t| t.id.clone())
 .collect();
 egui::ScrollArea::vertical()
 .auto_shrink([false, false])
 .show(ui, |ui| {
 ui.horizontal(|ui| {
 ui.label(egui::RichText::new("#").size(11.0).color(egui::Color32::from_gray(140)));
 ui.label(egui::RichText::new("TITLE").size(11.0).color(egui::Color32::from_gray(140)));
 });
 ui.separator();
 for (idx, track) in page.tracks.iter().enumerate() {
 let (rect, row_resp) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 40.0), egui::Sense::click());
 if row_resp.hovered() {
 ui.painter().rect_filled(rect, egui::CornerRadius::same(8), egui::Color32::from_white_alpha(10));
 }
 let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(6.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
 if row_resp.hovered() {
 let (pic_rect, _) = row_ui.allocate_exact_size(egui::Vec2::new(28.0, 28.0), egui::Sense::hover());
 draw_icon(row_ui.painter(), IconKind::Play, pic_rect.center(), 9.0, egui::Color32::WHITE);
 } else {
 row_ui.label(egui::RichText::new(format!("{}", idx + 1)).size(12.0).color(egui::Color32::from_gray(150)));
 }
 row_ui.add_space(10.0);
 row_ui.vertical(|ui| {
 ui.label(egui::RichText::new(&track.title).size(13.5).strong().color(egui::Color32::WHITE));
 ui.label(egui::RichText::new(&track.artist).size(11.5).color(egui::Color32::from_gray(165)));
 });
 row_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
 ui.label(egui::RichText::new(&track.duration_str).size(12.0).color(egui::Color32::from_gray(175)));
 let dl_ok = self.addons.any_downloads_enabled();
 let dl_tip = if dl_ok { "Download as FLAC via add-on" } else { "Download disabled — load a download-capable add-on in Add-ons" };
 if ui.add_enabled(dl_ok, egui::Button::new("Download").small()).on_hover_text(dl_tip).clicked() {
 download_item = Some(track.clone());
 }
 let is_fav = fav_ids.contains(&format!("ytm::{}", track.video_id));
 let fav_resp = ui.add(
 egui::Button::new(
 egui::RichText::new(if is_fav { "\u{2665}" } else { "\u{2661}" })
 .size(15.0)
 .color(if is_fav { egui::Color32::from_rgb(245, 92, 118) } else { egui::Color32::from_gray(180) }),
 )
 .frame(false),
 );
 if fav_resp.on_hover_text("Toggle favorite").clicked() {
 fav_toggle = Some(track.video_id.clone());
 }
 });
 if row_resp.clicked() {
 play_item = Some(track.clone());
 }
 }
 });
 }
 }
 None => {
 ui.label(egui::RichText::new("No album selected. Open Explore and tap a release.").size(14.0).color(egui::Color32::from_gray(180)));
 }
 }

 if let Some(vid) = fav_toggle {
 let tid = format!("ytm::{vid}");
 if self.library.tracks.iter().any(|t| t.id == tid) {
 self.library.toggle_favorite(&tid);
 } else if let Some(page) = &self.album_page {
 if let Some(item) = page.tracks.iter().find(|t| t.video_id == vid) {
 let mut tr = item.to_track_entry(None, "YouTube Music");
 tr.favorite = true;
 self.library.upsert_track(tr);
 }
 }
 let _ = self.library.save();
 }

 if let Some(item) = download_item {
 if !self.addons.any_downloads_enabled() {
 self.search_ui.status_text = "Downloads are disabled until a download-capable add-on is loaded.".into();
 } else {
 let track = item.to_track_entry(None, "YouTube Music");
 self.spawn_stream_download(track);
 }
 }

 if let Some(item) = play_item {
 self.spawn_play_ytm_item(item);
 }

 if play_all || shuffle_all {
 if let Some(page) = &self.album_page {
 let tracks_clone = page.tracks.clone();
 let do_shuffle = shuffle_all;
 let tx = self.bg_tx.clone();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 thread::spawn(move || {
 let mut entries = Vec::new();
 for item in &tracks_clone {
 let addon_hit = addons_snap.resolve_hires_stream(
 &vault_snap,
 &item.title,
 &item.artist,
 &item.album,
 &item.video_id,
 );
 let (src_label, addon_url) = match addon_hit {
 Some((name, url)) => (format!("Playing from Add-on: {name}"), Some(url)),
 None => ("Playing from YouTube Music".into(), None),
 };
 if let Ok(path) = cache_track_audio_locally(&item.video_id, addon_url.as_deref()) {
 entries.push(item.to_track_entry(Some(path), &src_label));
 }
 }
 let result = if entries.is_empty() {
 Err("Could not cache any tracks (yt-dlp missing or sign-in required).".to_string())
 } else {
 Ok(entries)
 };
 let _ = tx.send(BgTaskResult::AlbumPlayAllCached { shuffle: do_shuffle, result });
 });
 }
 }
 }
 AppTab::Search => {
 let dl_enabled_now = self.addons.any_downloads_enabled();
 let s_act = show_search_view(
 ui,
 &mut self.search_ui,
 &self.library,
 &self.badges,
 &self.palette,
 &mut nav,
 dl_enabled_now,
 );
 if nav.back { self.go_back(); }
 if nav.forward { self.go_forward(); }
 if let Some(q) = s_act.trigger_remote_search {
 self.search_ui.addon_error = None;
 if self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Qobuz, &self.vault)
 && !self.vault.qobuz_app_id.is_empty()
 {
 let tx_q = self.bg_tx.clone();
 let q_str = q.clone();
 let q_tok = self.vault.qobuz_user_auth_token.clone();
 let q_aid = self.vault.qobuz_app_id.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::qobuz::search_tracks(&q_str, &q_tok, &q_aid, 15);
 let _ = tx_q.send(BgTaskResult::QobuzSearchDone(res));
 });
 } else {
 self.search_ui.qobuz_results.clear();
 }
 if self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Deezer, &self.vault) {
 let tx_d = self.bg_tx.clone();
 let q_str = q.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::deezer::search_tracks(&q_str, 15);
 let _ = tx_d.send(BgTaskResult::DeezerSearchDone(res));
 });
 } else {
 self.search_ui.deezer_results.clear();
 }
 let filter = self.search_ui.source_filter;
 // v1.05 rebuild: the source filter is authoritative - Add-ons only
 // never queries YouTube Music, and YouTube Music never hits the add-on.
 if matches!(
 filter,
 rechord_pc::ui::search_view::SearchSourceFilter::AllSources
 | rechord_pc::ui::search_view::SearchSourceFilter::YouTubeMusic
 ) {
 self.spawn_remote_search(SearchTarget::SearchTab, q.clone(), q.clone());
 }
 if matches!(
 filter,
 rechord_pc::ui::search_view::SearchSourceFilter::AllSources
 | rechord_pc::ui::search_view::SearchSourceFilter::Addons
 ) {
 let tidal_q = q;
 let addon_bases = self.addons.ordered_audio_addon_base_urls(
 &self.vault,
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 // Add-ons are never a default: with only LRCLIB loaded there
 // is nothing to search, and the red notice must stay visible.
 let has_native_account_addon = self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Qobuz, &self.vault)
 || self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Tidal, &self.vault)
 || self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Deezer, &self.vault);
 if addon_bases.is_empty() && !has_native_account_addon {
 self.search_ui.addon_error = Some("There are no add-ons active. Sign in to Qobuz/TIDAL/Deezer or load an add-on in Sources & Add-ons.".into());
 self.search_ui.status_text.clear();
 self.search_ui.tidal_results.clear();
 } else if addon_bases.is_empty() {
 if self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Tidal, &self.vault) {
 let tx = self.bg_tx.clone();
 let tok = self.vault.tidal_access_token.clone();
 let cc = self.vault.tidal_country_code.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::streaming::tidal_native_search_tracks(&tidal_q, &tok, &cc, 15);
 let _ = tx.send(BgTaskResult::TidalSearchDone(res));
 });
 }
 } else {
 let tx = self.bg_tx.clone();
 let addons_snap = self.addons.clone();
 let vault_snap = self.vault.clone();
 let leg_url = self.config.tidal_manifest_url.clone();
 let leg_json = self.config.tidal_addon_json.clone();
 thread::spawn(move || {
 let res = addons_snap.search_interactive_all_addons(&vault_snap, &leg_url, &leg_json, &tidal_q);
 let _ = tx.send(BgTaskResult::TidalSearchDone(res));
 });
 }
 }
 }
 if let Some(item) = s_act.tidal_play_next {
 self.search_ui.tidal_busy_item = Some(item.opaque_id.clone());
 let tx = self.bg_tx.clone();
 let tidal_base = self.addons.effective_audio_addon_base_url(
 &self.vault,
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 let native_tidal = self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Tidal, &self.vault);
 let allow_lossy = !self.config.strict_lossless_streaming;
 let tok = self.vault.tidal_access_token.clone();
 let rtok = self.vault.tidal_refresh_token.clone();
 let cid = self.vault.tidal_client_id.clone();
 let cc = self.vault.tidal_country_code.clone();
 let dest_dir = data_root_dir().join("cache").join("tidal");
 let item_for_worker = item.clone();
 thread::spawn(move || {
 let dl_res = if !tidal_base.is_empty() {
 tidal_download_to(&tidal_base, &item_for_worker, &dest_dir).or_else(|e| {
 if native_tidal {
 rechord_pc::integrations::streaming::tidal_native_download_to(&item_for_worker, &tok, &rtok, &cid, &cc, &dest_dir, allow_lossy, false)
 } else {
 Err(e)
 }
 })
 } else if native_tidal {
 rechord_pc::integrations::streaming::tidal_native_download_to(&item_for_worker, &tok, &rtok, &cid, &cc, &dest_dir, allow_lossy, false)
 } else {
 Err("There are no add-ons loaded. Sign in to TIDAL or load an add-on in Sources & Add-ons.".into())
 };
 let (result, codec, sample_rate, bit_depth, bitrate_kbps) = match dl_res {
 Ok(d) => (Ok(d.path), d.codec, d.sample_rate, d.bit_depth, d.bitrate_kbps),
 Err(e) => (Err(e), String::new(), 0, None, 0),
 };
 let _ = tx.send(BgTaskResult::TidalFileReady {
 item: item_for_worker,
 download_only: false,
 queue_next: true,
 result,
 codec,
 sample_rate,
 bit_depth,
 bitrate_kbps,
 });
 });
 }
 if let Some(item) = s_act.tidal_save {
 let fmt = item.format.to_uppercase();
 let entry = rechord_pc::library::TrackEntry::stream_stub(
 format!("tidal::{}", item.opaque_id),
 &item.title,
 &item.artist,
 &item.album,
 if fmt.is_empty() { "FLAC" } else { fmt.as_str() },
 "Add-on",
 );
 self.library.upsert_track(entry);
 let _ = self.library.save();
 self.search_ui.status_text = format!("Saved \"{}\" to Media Library.", item.title);
 }
 if let Some(item) = s_act.tidal_stream {
 self.search_ui.tidal_busy_item = Some(item.opaque_id.clone());
 let tx = self.bg_tx.clone();
 let tidal_base = self.addons.effective_audio_addon_base_url(
 &self.vault,
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 let native_tidal = self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Tidal, &self.vault);
 let allow_lossy = !self.config.strict_lossless_streaming;
 let tok = self.vault.tidal_access_token.clone();
 let rtok = self.vault.tidal_refresh_token.clone();
 let cid = self.vault.tidal_client_id.clone();
 let cc = self.vault.tidal_country_code.clone();
 let dest_dir = data_root_dir().join("cache").join("tidal");
 thread::spawn(move || {
 let dl_res = if !tidal_base.is_empty() {
 tidal_download_to_policy(&tidal_base, &item, &dest_dir, allow_lossy).or_else(|e| {
 if native_tidal {
 rechord_pc::integrations::streaming::tidal_native_download_to(&item, &tok, &rtok, &cid, &cc, &dest_dir, allow_lossy, false)
 } else {
 Err(e)
 }
 })
 } else if native_tidal {
 rechord_pc::integrations::streaming::tidal_native_download_to(&item, &tok, &rtok, &cid, &cc, &dest_dir, allow_lossy, false)
 } else {
 Err("There are no add-ons loaded. Sign in to TIDAL or load an add-on in Sources & Add-ons.".into())
 };
 let (result, codec, sample_rate, bit_depth, bitrate_kbps) = match dl_res {
 Ok(d) => (Ok(d.path), d.codec, d.sample_rate, d.bit_depth, d.bitrate_kbps),
 Err(e) => (Err(e), String::new(), 0, None, 0),
 };
 let _ = tx.send(BgTaskResult::TidalFileReady {
 item,
 download_only: false,
 queue_next: false,
 result,
 codec,
 sample_rate,
 bit_depth,
 bitrate_kbps,
 });
 });
 }
 if let Some(qitem) = s_act.qobuz_stream {
 self.search_ui.tidal_busy_item = Some(qitem.id.clone());
 let tx = self.bg_tx.clone();
 let tok = self.vault.qobuz_user_auth_token.clone();
 let aid = self.vault.qobuz_app_id.clone();
 let asec = self.vault.qobuz_app_secret.clone();
 let strict_lossless = self.config.strict_lossless_streaming;
 let cache_dir = data_root_dir().join("cache").join("qobuz_streams");
 thread::spawn(move || {
 let res = (|| -> Result<PathBuf, String> {
 std::fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
 let exts: &[&str] = if strict_lossless { &["flac"] } else { &["flac", "mp3", "m4a"] };
 for &ext in exts {
 let existing = cache_dir.join(format!("qobuz_{}.{ext}", qitem.id));
 if existing.is_file() && existing.metadata().map(|m| m.len() > 16_000).unwrap_or(false) {
 return Ok(existing);
 }
 }
 let url = rechord_pc::integrations::qobuz::get_track_stream_url_with_policy(&qitem.id, &tok, &aid, &asec, strict_lossless)?;
 let part = cache_dir.join(format!("qobuz_{}_{}.part", qitem.id, std::process::id()));
 let mut reader = ureq::get(&url).timeout(std::time::Duration::from_secs(45)).call().map_err(|e| e.to_string())?.into_reader();
 if let Err(e) = std::fs::File::create(&part).and_then(|mut f| std::io::copy(&mut reader, &mut f)) {
 let _ = std::fs::remove_file(&part);
 return Err(e.to_string());
 }
 let mut hdr = [0u8; 16];
 let n_hdr = std::fs::File::open(&part)
 .and_then(|mut f| std::io::Read::read(&mut f, &mut hdr))
 .unwrap_or(0);
 let true_ext = rechord_pc::integrations::youtube_music::sniff_audio_ext(&hdr[..n_hdr], "flac");
 let dest = cache_dir.join(format!("qobuz_{}.{true_ext}", qitem.id));
 let _ = std::fs::remove_file(&dest);
 if std::fs::rename(&part, &dest).is_err() {
 std::fs::copy(&part, &dest).map_err(|e| e.to_string())?;
 let _ = std::fs::remove_file(&part);
 }
 Ok(dest)
 })();
 let _ = tx.send(BgTaskResult::QobuzStreamReady { item: qitem, download_only: false, result: res });
 });
 }
 if let Some(qitem) = s_act.qobuz_download {
 if !self.addons.any_downloads_enabled_for_vault(&self.vault) {
 self.search_ui.status_text = "Downloads require an active signed-in add-on.".into();
 } else {
 self.search_ui.tidal_busy_item = Some(qitem.id.clone());
 self.search_ui.status_text = format!("Downloading \"{}\" as FLAC via Qobuz...", qitem.title);
 let tx = self.bg_tx.clone();
 let tok = self.vault.qobuz_user_auth_token.clone();
 let aid = self.vault.qobuz_app_id.clone();
 let asec = self.vault.qobuz_app_secret.clone();
 let strict_lossless = self.config.strict_lossless_streaming;
 let dest_dir = self.config.effective_downloads_dir_for(&self.library.watched_folders);
 thread::spawn(move || {
 let res = rechord_pc::integrations::qobuz::download_track_to_flac_with_policy(&qitem, &tok, &aid, &asec, &dest_dir, strict_lossless);
 let _ = tx.send(BgTaskResult::QobuzStreamReady { item: qitem, download_only: true, result: res });
 });
 }
 }
 if let Some(ditem) = s_act.deezer_stream {
 self.search_ui.tidal_busy_item = Some(ditem.id.clone());
 let tx = self.bg_tx.clone();
 let arl = self.vault.deezer_arl.clone();
 let api_tok = self.vault.deezer_api_token.clone();
 let strict_lossless = self.config.strict_lossless_streaming;
 let cache_dir = data_root_dir().join("cache").join("deezer_streams");
 thread::spawn(move || {
 let res = rechord_pc::integrations::deezer::stream_track_to_cache_with_policy(&ditem, &arl, &api_tok, &cache_dir, strict_lossless);
 let _ = tx.send(BgTaskResult::DeezerFileReady { item: ditem, download_only: false, result: res });
 });
 }
 if let Some(ditem) = s_act.deezer_download {
 if !self.addons.any_downloads_enabled_for_vault(&self.vault) {
 self.search_ui.status_text = "Downloads require an active signed-in add-on.".into();
 } else {
 self.search_ui.tidal_busy_item = Some(ditem.id.clone());
 self.search_ui.status_text = format!("Downloading \"{}\" as FLAC via Deezer...", ditem.title);
 let tx = self.bg_tx.clone();
 let arl = self.vault.deezer_arl.clone();
 let api_tok = self.vault.deezer_api_token.clone();
 let strict_lossless = self.config.strict_lossless_streaming;
 let dest_dir = self.config.effective_downloads_dir_for(&self.library.watched_folders);
 thread::spawn(move || {
 let res = rechord_pc::integrations::deezer::download_track_to_flac_with_policy(&ditem, &arl, &api_tok, &dest_dir, strict_lossless);
 let _ = tx.send(BgTaskResult::DeezerFileReady { item: ditem, download_only: true, result: res });
 });
 }
 }
 if let Some(item) = s_act.tidal_download {
 if !self.addons.any_downloads_enabled_for_vault(&self.vault) {
 self.search_ui.status_text = "Downloads are disabled until a download-capable add-on is loaded.".into();
 } else {
 self.search_ui.tidal_busy_item = Some(item.opaque_id.clone());
 self.search_ui.status_text = format!("Downloading \"{}\" as FLAC via TIDAL...", item.title);
 let tx = self.bg_tx.clone();
 let tidal_base = self.addons.effective_audio_addon_base_url(
 &self.vault,
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 let native_tidal = self.addons.is_account_addon_active(rechord_pc::addons::AccountProvider::Tidal, &self.vault);
 let allow_lossy = !self.config.strict_lossless_streaming;
 let tok = self.vault.tidal_access_token.clone();
 let rtok = self.vault.tidal_refresh_token.clone();
 let cid = self.vault.tidal_client_id.clone();
 let cc = self.vault.tidal_country_code.clone();
 let dest_dir = self.config.effective_downloads_dir_for(&self.library.watched_folders);
 thread::spawn(move || {
 let dl_res = if !tidal_base.is_empty() {
 tidal_download_to(&tidal_base, &item, &dest_dir).or_else(|e| {
 if native_tidal {
 rechord_pc::integrations::streaming::tidal_native_download_to(&item, &tok, &rtok, &cid, &cc, &dest_dir, allow_lossy, true)
 } else {
 Err(e)
 }
 })
 } else if native_tidal {
 rechord_pc::integrations::streaming::tidal_native_download_to(&item, &tok, &rtok, &cid, &cc, &dest_dir, allow_lossy, true)
 } else {
 Err("There are no add-ons loaded. Sign in to TIDAL or load an add-on in Sources & Add-ons.".into())
 };
 let (result, codec, sample_rate, bit_depth, bitrate_kbps) = match dl_res {
 Ok(d) => (Ok(d.path), d.codec, d.sample_rate, d.bit_depth, d.bitrate_kbps),
 Err(e) => (Err(e), String::new(), 0, None, 0),
 };
 let _ = tx.send(BgTaskResult::TidalFileReady {
 item,
 download_only: true,
 queue_next: false,
 result,
 codec,
 sample_rate,
 bit_depth,
 bitrate_kbps,
 });
 });
 }
 }
 if let Some(track) = s_act.play_local_track {
 let is_video_file = track.is_video();
 self.play_track_or_video(track);
 // A song picked from the search results always starts its
 // recommendation chain, even when it is a local file.
 if !is_video_file {
 self.maybe_start_recommendations_ex(false, true);
 }
 }
 if let Some(item) = s_act.play_remote_item {
 if item.is_video {
 self.spawn_play_ytm_video(item);
 } else {
 // Queue the track immediately on Play; stream resolution happens in
 // the background through NeedsStreamResolve.
 let track = item.to_track_entry(None, "YouTube Music");
 self.player.play_queue(vec![track], 0);
 self.search_ui.caching_video_id = Some(item.video_id.clone());
 self.search_ui.status_text = format!("Buffering \"{}\" from YouTube Music\u{2026}", item.title);
 // Start the 50-song chain right away (seed + 49) so the queue is not
 // stuck at one entry while the stream buffers.
 self.maybe_start_recommendations(false);
 }
 }
 if let Some(item) = s_act.play_next_remote_item {
 let track = item.to_track_entry(None, "YouTube Music");
 self.player.enqueue_next(track);
 self.search_ui.status_text = format!("Queued \"{}\" to play next.", item.title);
 }
 if let Some(item) = s_act.save_remote_item {
 if item.is_video {
 // A video needs its MP4 before it can live in the library.
 let track = item.to_track_entry(None, "YouTube Music");
 self.spawn_stream_download(track);
 } else {
 let track = item.to_track_entry(None, "YouTube Music");
 self.library.upsert_track(track);
 let _ = self.library.save();
 self.search_ui.status_text = format!("Saved \"{}\" to Media Library.", item.title);
 }
 }
 if let Some(item) = s_act.download_remote_item {
 let track = item.to_track_entry(None, "YouTube Music");
 self.spawn_stream_download(track);
 }
 }
 AppTab::NowPlaying => {
 if self.video_engine.is_active() {
 // Dedicated Widescreen Video Player (NO vinyl disc animation!)
 let v_pos = self.video_engine.position_ms() / 1000;
 let v_dur = self.video_engine.duration_ms() / 1000;
 let v_el = format!("{}:{:02}", v_pos / 60, v_pos % 60);
 let v_du = format!("{}:{:02}", v_dur / 60, v_dur % 60);
 let v_title = if self.video_title.trim().is_empty() {
 self.video_engine
 .active_path
 .as_deref()
 .and_then(|p| PathBuf::from(p).file_stem().map(|s| s.to_string_lossy().to_string()))
 .unwrap_or_else(|| "Video Playback".into())
 } else {
 self.video_title.clone()
 };
 let tex_tuple = self
 .video_frame_tex
 .as_ref()
 .map(|(h, w, hh, _)| (h.id(), *w, *hh));

 if self.video_engine.is_active()
 && self.video_engine.duration_ms() > 0
 && self.video_engine.position_ms() >= self.video_engine.duration_ms()
 {
 self.video_engine.stop();
 if self.video_audio_active {
 self.player.stop_playback();
 self.video_audio_active = false;
 }
 if !self.video_queue.is_empty() {
 let next = self.video_queue.remove(0);
 self.spawn_play_ytm_video(next);
 }
 self.refill_video_queue();
 }
 let v_act = show_video_player_stage(
 ui,
 &v_title,
 &self.video_engine.metadata,
 self.video_engine.is_playing,
 self.video_engine.progress_01(),
 &v_el,
 &v_du,
 self.player.volume_01,
 tex_tuple,
 &self.badges,
 &self.palette,
 video_fullscreen,
 );
 if v_act.toggle_queue {
 self.show_queue_drawer = !self.show_queue_drawer;
 }
 if v_act.toggle_audio_output {
 self.show_audio_output = !self.show_audio_output;
 }
 if v_act.toggle_play {
 self.video_engine.toggle_pause();
 if self.video_audio_active {
 self.player.toggle_play_pause();
 }
 }
 if v_act.stop_video {
 self.video_engine.stop();
 self.video_audio_active = false;
 self.player.stop_playback();
 }
 if let Some(p) = v_act.seek_changed {
 self.video_engine.seek_to_fraction(p);
 if self.video_audio_active {
 self.player.seek_to_fraction(p);
 }
 }
 if let Some(v) = v_act.volume_changed {
 self.player.set_volume(v);
 }
 if v_act.prev_track {
 self.player.prev_track();
 let pr = self.player.progress_01();
 self.video_engine.seek_to_fraction(pr);
 }
 if v_act.next_track {
 self.player.next_track();
 let pr = self.player.progress_01();
 self.video_engine.seek_to_fraction(pr);
 }
 if v_act.toggle_fullscreen {
 let cur = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
 ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!cur));
 }
 // open_video_file intentionally unwired: videos open from Media Library > Videos.
 } else {

 if self.show_fullscreen_lyrics && !video_fullscreen {
     let layout_now = self.layout;
     let vinyl_ref = &self.vinyl;
     let speaker_ref = &self.speaker;
     let pal_ref = &self.palette;
     let art_gl = self.album_gl_tex;
     let art_egui = self.album_egui_tex.as_ref().map(|t| t.id());
     let badges_ref = &self.badges;
     let is_playing_now = self.player.is_playing;
     let prog_now = progress_01;
     let album_cols = [pal_ref.vinyl_primary, pal_ref.vinyl_secondary, pal_ref.vinyl_highlight];
     let fs_act = show_fullscreen_lyrics_stage(
         ui,
         &self.lyrics,
         self.lyrics_loading,
         pos_ms,
         self.config.lyrics_offset_ms,
         self.config.romanize_cjk_lyrics,
         self.config.blur_unfocused_lyrics,
         self.config.lyrics_scrolling_karaoke,
         is_playing_now,
         cur_title,
         cur_artist,
         pal_ref,
         |left_ui, l_rect| {
             let pad = 28.0;
             let avail = l_rect.shrink(pad);
             match layout_now {
                 PlayerLayout::Vinyl => {
                     let r = (avail.width() / 2.28).min(avail.height() / 2.18).max(90.0);
                     let center = egui::Pos2::new(avail.center().x - r * 0.08, avail.center().y + r * 0.04);
                     let disc_rect = egui::Rect::from_center_size(center, egui::Vec2::splat(r * 2.0));
                     vinyl_ref.paint_disc_in_rect(left_ui, disc_rect, None, None, album_cols, art_gl);
                     vinyl_ref.paint_rigid_tonearm(&left_ui.painter().clone(), center, r);
                 }
                 PlayerLayout::Cassette => {
                     let m_c = rechord_pc::ui::now_playing_layout::compute_now_playing_metrics_with_style(
                         avail,
                         true,
                         vinyl_ref.photorealistic,
                     );
                     let _ = rechord_pc::ui::vinyl_now_playing::paint_cassette(
                         left_ui,
                         vinyl_ref,
                         &m_c,
                         true,
                         is_playing_now,
                         prog_now,
                         album_cols,
                         art_gl,
                     );
                 }
                 PlayerLayout::Speaker => {
                     let p = left_ui.painter().clone();
                     if !speaker_ref.dual_output {
                         let side = avail.width().min(avail.height()).max(140.0) * 0.88;
                         let c = avail.center();
                         let sp_rect = egui::Rect::from_center_size(c, egui::Vec2::splat(side));
                         rechord_pc::ui::speaker_renderer::SpeakerEngine::paint_feathered_drop_shadow(&p, c, side * 0.5);
                         speaker_ref.paint_speaker_in_rect(left_ui, sp_rect, None, None, album_cols, art_gl, None, None, true);
                         rechord_pc::ui::speaker_renderer::SpeakerEngine::paint_surround_progress_arc(&p, c, side * 0.5, prog_now, pal_ref.accent);
                     } else {
                         let d = (avail.width() / 2.12).min(avail.height() * 0.78).max(110.0);
                         let gap = d * 0.12;
                         let off = d * 0.5 + gap * 0.5;
                         for scx in [avail.center().x - off, avail.center().x + off] {
                             let c = egui::Pos2::new(scx, avail.center().y);
                             let sp_rect = egui::Rect::from_center_size(c, egui::Vec2::splat(d));
                             rechord_pc::ui::speaker_renderer::SpeakerEngine::paint_feathered_drop_shadow(&p, c, d * 0.5);
                             speaker_ref.paint_speaker_in_rect(left_ui, sp_rect, None, None, album_cols, art_gl, None, None, true);
                             rechord_pc::ui::speaker_renderer::SpeakerEngine::paint_surround_progress_arc(&p, c, d * 0.5, prog_now, pal_ref.accent);
                         }
                     }
                 }
                 PlayerLayout::Poster => {
                     let side = avail.width().min(avail.height()).max(150.0) * 0.82;
                     let art_rect = egui::Rect::from_center_size(avail.center(), egui::Vec2::splat(side));
                     if let Some(tid) = art_egui {
                         left_ui.put(
                             art_rect,
                             egui::Image::new((tid, egui::Vec2::splat(side))).corner_radius(egui::CornerRadius::same(22)),
                         );
                     }
                     if snap_clone.is_dsd() || snap_clone.is_hi_res() {
                         let stamp = egui::Rect::from_min_size(
                             egui::Pos2::new(art_rect.right() - 52.0, art_rect.bottom() - 52.0),
                             egui::Vec2::splat(42.0),
                         );
                         if snap_clone.is_dsd() { badges_ref.put_dsd_at(left_ui, stamp); } else { badges_ref.put_audio_at(left_ui, stamp); }
                     }
                 }
             }
         },
     );
     if fs_act.exit_fullscreen {
         self.show_fullscreen_lyrics = false;
     }
     if fs_act.open_lyrics_settings {
         self.show_lyrics_settings = true;
     }
     if fs_act.open_provider_picker {
         self.show_lyrics_provider_picker = true;
     }
     if fs_act.toggle_scrolling_mode {
         self.config.lyrics_scrolling_karaoke = !self.config.lyrics_scrolling_karaoke;
         self.persist_config();
     }
     if fs_act.reset_offset {
         self.lyrics.per_track_offset_ms = 0;
         self.config.lyrics_offset_ms = 0;
         if let Some(cur) = self.player.current_track() {
             let mut lcache = LyricsTimingCache::load();
             lcache.update_offset(&cur.title, &cur.artist, 0);
             let _ = lcache.save();
         }
         self.persist_config();
     } else if fs_act.offset_delta_ms != 0 {
         self.lyrics.per_track_offset_ms = (self.lyrics.per_track_offset_ms + fs_act.offset_delta_ms).clamp(-10_000, 10_000);
         if let Some(cur) = self.player.current_track() {
             let mut lcache = LyricsTimingCache::load();
             lcache.update_offset(&cur.title, &cur.artist, self.lyrics.per_track_offset_ms);
             let _ = lcache.save();
         }
     }
     if fs_act.refetch_lyrics {
         if let Some(t) = self.player.current_track().cloned() {
             self.spawn_lyrics_fetch(&t);
         }
     }
     if fs_act.toggle_play {
         self.player.toggle_play_pause();
         self.sync_discord_presence();
     }
     if fs_act.prev_track {
         self.player.prev_track();
     }
     if fs_act.next_track {
         self.player.next_track();
     }
     if let Some(ts) = fs_act.seek_to_ms {
         let total_offset = self.config.lyrics_offset_ms as i64 + self.lyrics.per_track_offset_ms as i64;
         self.player.seek_to_ms((ts as i64 - total_offset).max(0) as u64);
     }
 } else {
 self.page_header(ui, "Now Playing", true);
 let (lyric_lead, lyric_rest) = if self.lyrics.lines.is_empty() {
 (
 String::new(),
 if cur_track.is_some() { "Tap to See Lyrics".into() } else { "Open Media Library or Explore to play songs".into() },
 )
 } else {
 self.lyrics.active_preview_split(pos_ms, self.config.lyrics_offset_ms, self.config.romanize_cjk_lyrics)
 };
 let meta = TrackDisplayMeta {
 title: cur_title, artist: cur_artist, album: cur_album, source_subtitle: cur_source,
 active_lyric_lead: &lyric_lead, active_lyric_rest: &lyric_rest,
 is_playing: self.player.is_playing,
 is_liked: cur_track.as_ref().map(|t| t.favorite).unwrap_or(false),
 star_rating: cur_track.as_ref().map(|t| t.star_rating).unwrap_or(0),
 shuffle: self.player.shuffle, repeat_mode: self.player.repeat, progress_01,
 elapsed_str: &elapsed_str, duration_str: &duration_str, volume_01: self.player.volume_01,
 full_disc_mode: self.config.vinyl_full_disc_mode,
 cassette_full_art: self.vinyl.cassette_full_art,
 show_star_rating_bar: self.config.desktop_star_rating_bar,
 listen_together_active: self.listen_together.role != ListenRole::Idle,
 };
 let actions = match self.layout {
 PlayerLayout::Vinyl => show_vinyl_now_playing(ui, &self.vinyl, &self.palette, &meta, &snap_clone, self.album_gl_tex, &self.badges, false),
 PlayerLayout::Cassette => show_vinyl_now_playing(ui, &self.vinyl, &self.palette, &meta, &snap_clone, self.album_gl_tex, &self.badges, true),
 PlayerLayout::Speaker => show_speaker_now_playing(ui, &self.speaker, &self.palette, &meta, &snap_clone, self.album_gl_tex, &self.badges),
 PlayerLayout::Poster => show_poster_now_playing(ui, &self.palette, &meta, &snap_clone, self.album_egui_tex.as_ref().map(|t| t.id()), self.elapsed_anim_secs, &self.badges),
 };

 if actions.toggle_play {
 self.player.toggle_play_pause();
 self.sync_discord_presence();
 }
 if actions.stop_playback {
 self.player.stop_playback();
 self.sync_discord_presence();
 }
 if actions.prev_track {
 self.player.prev_track();
 }
 if actions.next_track {
 self.player.next_track();
 }
 if actions.toggle_like {
 self.toggle_active_favorite();
 }
 if let Some(stars) = actions.set_star_rating {
 self.set_active_star_rating(stars);
 }
 if actions.toggle_layout {
 self.layout = self.layout.toggle();
 self.persist_config();
 }
 if let Some(full_art) = actions.set_cassette_full_art {
 self.vinyl.cassette_full_art = full_art;
 self.config.cassette_full_art = full_art;
 self.persist_config();
 }
 if let Some(lay) = actions.set_layout {
 self.layout = lay;
 self.persist_config();
 }
 if actions.toggle_shuffle {
 if self.player.shuffle { self.player.disable_smart_shuffle_restore_order(); } else { self.player.enable_smart_shuffle_sync(); }
 }
 if actions.cycle_repeat {
 self.player.repeat = self.player.repeat.cycle();
 }
 if actions.open_overflow_menu {
 self.show_overflow = !self.show_overflow;
 if let Some(a) = actions.overflow_anchor {
 self.overflow_anchor = Some(a);
 }
 }
 if actions.toggle_lyrics_drawer {
 self.show_fullscreen_lyrics = !self.show_fullscreen_lyrics;
 if self.show_fullscreen_lyrics { self.show_lyrics_drawer = false; }
 self.narrow_drawer_prefer_queue = false;
 }
 if actions.toggle_queue_drawer {
 self.show_queue_drawer = !self.show_queue_drawer;
 self.narrow_drawer_prefer_queue = true;
 }
 if actions.open_audio_output {
 self.show_audio_output = !self.show_audio_output;
 }
 if actions.open_audio_pipeline {
 self.show_pipeline = true;
 }
 if actions.open_vinyl_appearance {
 match self.layout {
 PlayerLayout::Speaker => self.show_speaker_appearance = true,
 PlayerLayout::Cassette => self.show_tape_appearance = true,
 _ => self.show_vinyl_appearance = true,
 }
 }
 if actions.open_listen_together {
 self.show_listen_together = true;
 }
 if actions.open_peq {
 self.navigate_to(AppTab::ParametricEq);
 }
        if actions.share_snippet {
            self.spawn_story_snippet_export();
        }
 if let Some(v) = actions.volume_changed {
 self.player.set_volume(v);
 if let Some(id) = self.player.active_device_id.clone() {
 self.config.per_dac_volume.insert(id, v);
 }
 }
 if let Some(p) = actions.seek_changed {
 self.player.seek_to_fraction(p);
 }
 }
 }
 }
 AppTab::Library => {
 let active_id = cur_track.as_ref().map(|t| t.id.clone());
 let lib_title = if self.library_ui.browse_landing {
 "Library".to_string()
 } else {
 format!("Library · {}", self.library_ui.section.label())
 };
 self.page_header(ui, &lib_title, true);
 let lib_dl_enabled = self.addons.any_downloads_enabled();
 let lib_act = show_library_view(
 ui,
 &mut self.library,
 &mut self.library_ui,
 active_id.as_deref(),
 &self.badges,
 &self.palette,
 &self.library_cover_tex,
 self.config.android_ui,
 &mut nav,
 &self.artist_photo_tex,
 lib_dl_enabled,
 );
 if nav.back { self.go_back(); }
 if nav.forward { self.go_forward(); }
 // On-screen album covers, pinned so eviction never blinks them out.
 self.cover_pinned = lib_act.pinned_covers.iter().cloned().collect();
 if lib_act.sort_mode_changed.is_some() {
 self.persist_config();
 }
 if let Some((tracks, idx)) = lib_act.play_tracks_at {
 if let Some(picked) = tracks.get(idx) {
 if picked.is_video() {
 self.play_track_or_video(picked.clone());
 } else {
 self.video_engine.stop();
 self.player.play_queue(tracks, idx);
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 }
 if let Some(t) = lib_act.play_next {
 self.player.enqueue_next(t);
 }
 if let Some(t) = lib_act.add_to_queue {
 self.player.enqueue_back(t);
 }
 for (album_key, track) in lib_act.cover_requests {
 self.spawn_library_cover_load(album_key, &track);
 }
 for artist in lib_act.artist_photo_requests {
 self.spawn_artist_photo_load(&artist);
 }
 if lib_act.open_search {
 self.navigate_to(AppTab::Search);
 }
 if lib_act.request_genre_automap { self.spawn_genre_automap_job(); }
                if let Some((fp, g)) = lib_act.write_genre_file_tag {
                    let _ = rechord_pc::library::genre_tagger::write_genre_tag_lossless(std::path::Path::new(&fp), &g);
                }

 if lib_act.library_modified { let _ = self.library.save(); }

 if let Some(slide) = lib_act.open_replay_slide {
 self.replay_modal.open = true;
 self.replay_modal.active_slide = slide;
 }
 for t in lib_act.queue_tracks {
 self.player.enqueue_back(t);
 }
 if let Some(tracks) = lib_act.play_album_shuffled {
 if !tracks.is_empty() {
 self.video_engine.stop();
 self.player.play_queue(tracks, 0);
 self.player.enable_smart_shuffle_sync();
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 if let Some(t) = lib_act.download_track {
 self.spawn_stream_download(t);
 }
 if let Some(name) = lib_act.playlist_play_now {
 let entries = if let Some(kind) = rechord_pc::library::SmartPlaylistKind::ALL.iter().copied().find(|k| k.label() == name || self.library.build_smart_playlist(*k).title == name) {
 self.library.build_smart_playlist(kind).tracks
 } else {
 self.library.playlist_tracks(&name)
 };
 if !entries.is_empty() {
 // Playlist first (starting now), existing queue after.
 let mut new_queue = entries;
 new_queue.extend(self.player.queue.iter().cloned());
 self.video_engine.stop();
 self.player.play_queue(new_queue, 0);
 self.navigate_to(AppTab::NowPlaying);
 }
 }
 if let Some(name) = lib_act.playlist_play_next {
 let entries = self.library.playlist_tracks(&name);
 if !entries.is_empty() {
 if self.player.queue.is_empty() {
 self.player.play_queue(entries, 0);
 self.navigate_to(AppTab::NowPlaying);
 } else {
 self.player.queue.extend(entries);
 if self.player.current_index.is_none() {
 self.player.play_index(0);
 }
 }
 }
 }
 if let Some((old_name, new_name)) = lib_act.playlist_rename {
 if self.library.rename_playlist(&old_name, &new_name) {
 if self
 .library_ui
 .selected_playlist
 .as_deref()
 .map(|s| s.eq_ignore_ascii_case(&old_name))
 .unwrap_or(false)
 {
 self.library_ui.selected_playlist =
 Some(new_name.trim().to_string());
 }
 let _ = self.library.save();
 }
 }
 if let Some(name) = lib_act.playlist_delete {
 if self.library.delete_playlist(&name) {
 if self
 .library_ui
 .selected_playlist
 .as_deref()
 .map(|s| s.eq_ignore_ascii_case(&name))
 .unwrap_or(false)
 {
 self.library_ui.selected_playlist = None;
 }
 if self
 .library_ui
 .editing_playlist
 .as_deref()
 .map(|s| s.eq_ignore_ascii_case(&name))
 .unwrap_or(false)
 {
 self.library_ui.editing_playlist = None;
 }
 let _ = self.library.save();
 }
 }
 }
 AppTab::Explore => {
 self.page_header(ui, "Explore", true);
 // Explore's mix cards share Home's Recently played art: warm the same
 // embedded-cover loads (keyed by album) before drawing.
 {
 let fav_tracks: Vec<TrackEntry> = self.library.tracks.iter().filter(|t| t.favorite || t.star_rating >= 4 || t.play_count > 0).take(15).cloned().collect();
 for t in &fav_tracks {
 let key = format!("{}|{}|{}", t.album.trim().to_lowercase(), primary_artist_name(&t.artist).trim().to_lowercase(), t.year.clone().unwrap_or_default());
 self.spawn_library_cover_load(key, t);
 }
 }
 let discord_connected = self.config.discord_rpc_enabled
 && self.discord.status_message.starts_with("Connected");
 let ex_act = show_explore_view(
 ui,
 &mut self.explore_ui,
 &self.library,
 self.vault.has_ytm(),
 self.vault.has_spotify(),
 discord_connected,
 &self.badges,
 &self.palette,
 &mut nav,
 &self.library_cover_tex,
 );
 if nav.back { self.go_back(); }
 if nav.forward { self.go_forward(); }
 {
 let auth_key = format!(
 "yt:{}|sp:{}",
 !self.vault.ytm_cookie_header.is_empty(),
 !self.vault.spotify_access_token.is_empty()
 );
 if self.explore_ui.featured_fetched
 && self.explore_ui.featured_auth_key != auth_key
 {
 // Sign-in state changed: drop stale guest featured
 // content and refetch personalized shelves below.
 self.explore_ui.featured_fetched = false;
 self.explore_ui.live_featured.clear();
 }
 if !self.explore_ui.featured_fetched {
 self.explore_ui.featured_auth_key = auth_key;
 }
 }
 if ex_act.refresh_featured {
 self.explore_ui.featured_fetched = false;
 self.explore_ui.live_featured.clear();
 self.cover_failed.clear();
 }
 if !self.explore_ui.featured_fetched {
 self.explore_ui.featured_fetched = true;
 self.explore_ui.featured_loading = true;
 let tx = self.bg_tx.clone();
 let cookie = self.vault.ytm_cookie_header.clone();
 let spotify_token = self.vault.spotify_access_token.clone();
 let tidal_base = rechord_pc::integrations::streaming::tidal_base_url(
 &self.config.tidal_manifest_url,
 &self.config.tidal_addon_json,
 );
 thread::spawn(move || {
 // v0.095: Merge live Add-on artwork + YouTube Music / Spotify feeds so Explore
 // ALWAYS renders real cover art (never garish solid color blocks!).
 let mut merged: Vec<YtmSearchItem> = Vec::new();
 if !tidal_base.trim().is_empty() {
 for t in rechord_pc::integrations::streaming::tidal_fetch_featured_tracks(&tidal_base) {
 merged.push(YtmSearchItem { is_video: false,
 video_id: format!("tidal:{}", t.opaque_id),
 title: t.title,
 artist: t.artist,
 album: if t.audio_quality.is_empty() { "Add-on".into() } else { format!("Add-on · {}", t.audio_quality) },
 duration_str: format!("{}:{:02}", (t.duration_secs as u64) / 60, (t.duration_secs as u64) % 60),
 duration_secs: t.duration_secs,
 thumbnail_url: t.artwork_url,
 });
 }
 }
 if let Ok(ytm_items) = rechord_pc::integrations::youtube_music::fetch_home_feed(&cookie) {
 for it in ytm_items.into_iter().take(12) {
 if !merged.iter().any(|e| e.title.eq_ignore_ascii_case(&it.title)) {
 merged.push(it);
 }
 }
 }
 if merged.len() < 4 && !spotify_token.trim().is_empty() {
 if let Ok(sp_items) = rechord_pc::integrations::spotify::fetch_spotify_featured(&spotify_token) {
 for (title, artist, thumb) in sp_items {
 merged.push(YtmSearchItem { is_video: false,
 video_id: String::new(), title, artist, album: "SPOTIFY".into(),
 duration_str: String::new(), duration_secs: 0.0, thumbnail_url: thumb,
 });
 }
 }
 }
 let _ = tx.send(BgTaskResult::ExploreFeaturedLoaded(Ok(merged)));
 });
 }
 {
 let featured_snapshot = self.explore_ui.live_featured.clone();
 for item in &featured_snapshot {
 if let Some(url) = &item.thumb_url {
 if !self.explore_ui.card_textures.contains_key(&item.title) {
 self.spawn_cover_download(format!("feat:{}", item.title), url.clone());
 }
 }
 }
 let mix_snapshot: Vec<(String, Option<String>)> = self
 .explore_ui
 .results
 .iter()
 .take(24)
 .map(|it| (it.video_id.clone(), it.thumbnail_url.clone()))
 .collect();
 for (vid, url_opt) in mix_snapshot {
 if let Some(url) = url_opt {
 if !self.explore_ui.card_textures.contains_key(&vid) {
 self.spawn_cover_download(format!("feat:{vid}"), url);
 }
 }
 }
 let fav_snapshot: Vec<(String, Option<String>)> = self
 .library
 .tracks
 .iter()
 .filter(|t| t.favorite || t.star_rating >= 4 || t.play_count > 0)
 .take(15)
 .map(|t| (t.id.clone(), t.cover_url.clone()))
 .collect();
 for (tid, url_opt) in fav_snapshot {
 if let Some(url) = url_opt {
 if !self.explore_ui.card_textures.contains_key(&tid) {
 self.spawn_cover_download(format!("feat:{tid}"), url);
 }
 }
 }
 }
 if ex_act.open_account_security {
 self.navigate_to(AppTab::Settings);
 }
 if ex_act.auto_sign_in {
 if self.explore_ui.ytm_link_pending {
 self.explore_ui.status_text =
 "Importing YouTube cookie from your browser...".into();
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res =
 rechord_pc::integrations::cookie_extract::extract_youtube_cookie_header();
 let _ = tx.send(BgTaskResult::CookieExtractDone(res));
 });
 } else {
 rechord_pc::platform::process_utils::open_url_in_browser("https://music.youtube.com/");
                        self.explore_ui.ytm_link_pending = true;
                        self.explore_ui.status_text =
                            "Syncing YouTube Music in background — feel free to explore.".into();
                        self.spawn_youtube_link_autodetect();
 }
 }
 if let Some((label, query)) = ex_act.trigger_curated_search {
 self.album_page = Some(AlbumPageState {
 title: label.clone(),
 artist: String::new(),
 subtitle: query.clone(),
 cover_url: None,
 tracks: Vec::new(),
 loading: true,
 error: String::new(),
 note: String::new(),
 query: query.clone(),
 });
 self.album_cover_tex = None;
 self.album_cover_key.clear();
 self.navigate_to(AppTab::AlbumDetail);
 self.spawn_remote_search(SearchTarget::Album, label, query);
 }
 if let Some(item) = ex_act.play_ytm_item {
 self.spawn_play_ytm_item(item);
 }
 if ex_act.play_all_ytm_results {
 if let Some(first) = self.explore_ui.results.first().cloned() {
 self.pending_play_all_tail = self
 .explore_ui
 .results
 .iter()
 .skip(1)
 .take(23)
 .cloned()
 .collect();
 self.spawn_play_ytm_item(first);
 }
 }
 if let Some(item) = ex_act.save_ytm_item {
 let track = item.to_track_entry(None, "YouTube Music");
 self.library.upsert_track(track);
 let _ = self.library.save();
 self.explore_ui.status_text =
 format!("Saved \"{}\" to Media Library.", item.title);
 }
 if let Some(track) = ex_act.play_local_track {
 self.play_track_or_video(track);
 }
 if let Some(sp_url) = ex_act.import_spotify_url {
 self.explore_ui.spotify_status = "Importing Spotify playlist...".into();
 let tx = self.bg_tx.clone();
 let token = self.vault.spotify_access_token.clone();
 thread::spawn(move || {
 let res = import_spotify_playlist(&sp_url, &token).map(|(n, list)| {
 (
 n,
 list.into_iter()
 .map(|t| (t.title, t.artist, t.album))
 .collect(),
 )
 });
 let _ = tx.send(BgTaskResult::SpotifyImported(res));
 });
 }
 }
 AppTab::ParametricEq => {
 self.page_header(ui, "Equalizer", true);
 if show_peq_full_view(
 ui,
 &self.shared_peq,
 &mut self.peq_ui,
 snap_clone.output_sample_rate,
 &self.palette,
 ) {
 self.persist_config();
 }
 }
 AppTab::Addons => {
 let a_act = show_addons_view(
 ui,
 &mut self.addons,
 &mut self.vault,
 &mut self.config,
 &mut self.addons_ui,
 &self.palette,
 );
 if self.addons.has_active_audio_addon(&self.config.tidal_manifest_url, &self.config.tidal_addon_json) {
 self.search_ui.addon_error = None;
 }
 if a_act.qobuz_browser_sign_in {
 self.addons_ui.banner = "Opening Qobuz web sign-in window...".into();
 let tx = self.bg_tx.clone();
 let aid = self.vault.qobuz_app_id.clone();
 let asec = self.vault.qobuz_app_secret.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::web_auth::qobuz_browser_cdp_sign_in(&aid, &asec);
 let _ = tx.send(BgTaskResult::QobuzAuthDone(res));
 });
 }
 if a_act.tidal_web_pkce_sign_in {
 self.addons_ui.banner = "Opening TIDAL web PKCE sign-in window...".into();
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::web_auth::tidal_browser_cdp_sign_in();
 let _ = tx.send(BgTaskResult::TidalAuthDone(res));
 });
 }
 if let Some(cid) = a_act.tidal_custom_pkce_sign_in {
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::streaming::tidal_oauth_pkce_loopback(&cid);
 let _ = tx.send(BgTaskResult::TidalAuthDone(res));
 });
 }
 if a_act.deezer_browser_sign_in {
 self.addons_ui.banner = "Opening Deezer web sign-in window...".into();
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::web_auth::deezer_browser_cdp_sign_in();
 let _ = tx.send(BgTaskResult::DeezerAuthDone(res));
 });
 }
 if let Some(prov) = a_act.sign_out_provider {
 match prov {
 rechord_pc::addons::AccountProvider::Qobuz => self.vault.clear_qobuz(),
 rechord_pc::addons::AccountProvider::Tidal => self.vault.clear_tidal(),
 rechord_pc::addons::AccountProvider::Deezer => self.vault.clear_deezer(),
 }
 let _ = save_vault(&self.vault);
 self.addons.on_account_auth_changed(prov, false, &self.vault);
 self.addons_ui.banner = format!("{} signed out and turned OFF.", prov.display_name());
 }
 if a_act.config_changed {
 self.persist_config();
 }
 }
 AppTab::Settings => {
 self.page_header(ui, "Settings", true);
 let any_dl = self.addons.any_downloads_enabled();
 let watched_snapshot = self.library.watched_folders.clone();
 let s_act = show_settings_view(
 ui,
 &mut self.config,
 &mut self.vault,
 &watched_snapshot,
 &mut self.settings_ui,
 &self.discord.status_message,
 &self.listen_together.status_text,
 any_dl,
 &self.palette,
 &mut nav,
 &mut self.addons,
 );
 if nav.back { self.go_back(); }
 if nav.forward { self.go_forward(); }
 if s_act.link_youtube_browser {
                    rechord_pc::platform::process_utils::open_url_in_browser("https://music.youtube.com/");
                    self.settings_ui.pending_ytm_link = true;
                    self.settings_ui.status_notice =
                        "Syncing YouTube Music in background — feel free to explore.".into();
                    self.spawn_youtube_link_autodetect();
                }
 if s_act.finish_youtube_link {
 self.settings_ui.status_notice =
 "Importing YouTube cookie from your browser...".into();
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res =
 rechord_pc::integrations::cookie_extract::extract_youtube_cookie_header();
 let _ = tx.send(BgTaskResult::CookieExtractDone(res));
 });
 }
 if s_act.open_addons_page { self.navigate_to(AppTab::Addons); }
 if s_act.config_changed {
 let prev_excl = self.player.prefer_exclusive;
 let next_excl = self.config.effective_prefer_exclusive_usb();
 self.player.prefer_exclusive = next_excl;
 self.player.release_exclusive_on_pause =
 self.config.release_exclusive_on_pause;
 if prev_excl != next_excl {
 if let Ok(mut snap) = self.player.telemetry.write() {
 snap.backend = if snap.is_external_usb_dac && next_excl {
 OutputBackend::WasapiExclusivePolled
 } else {
 OutputBackend::SharedOsMixer
 };
 }
 if self.player.current_index.is_some() {
 let dev_id = self.player.active_device_id.clone();
 self.player.switch_output_device(dev_id, next_excl);
 }
 }
 self.player.lead_in_silence_ms = self.config.dac_lead_in_silence_ms;
        self.player.dsd_transition_mode = self.config.dsd_transition_mode;
        self.player.dsd_lpf_cutoff = self.config.dsd_lpf_cutoff;
        self.player.dsd_gain_db = self.config.dsd_gain_db;
        self.player.dsp_intersample_headroom_3db = self.config.dsp_intersample_headroom_3db;
 self.vinyl.photorealistic = self.config.photorealistic_playback;
 self.vinyl.cassette_full_art = self.config.cassette_full_art;
 self.vinyl.cassette_tape_brown = self.config.cassette_tape_brown;
 self.speaker.photorealistic = self.config.photorealistic_playback;
 self.persist_config();
 self.refresh_palette();
 }
 if let Some(url) = s_act.import_spotify_url {
 self.start_spotify_import(url);
 }
 // Qobuz, TIDAL (PKCE), and Deezer logins are triggered from Sources & Add-ons (Android parity).
 if s_act.link_spotify_browser {
 rechord_pc::platform::process_utils::open_url_in_browser("https://accounts.spotify.com/en/login");
 self.settings_ui.pending_spotify_link = true;
 self.settings_ui.status_notice = "Sign in to Spotify in your browser, then click Finish sign-in.".into();
 }
 if s_act.finish_spotify_link {
 self.settings_ui.status_notice = "Connecting your Spotify browser session...".into();
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::cookie_extract::extract_domain_cookie_header(&["spotify.com"]);
 let _ = tx.send(BgTaskResult::SpotifyAuthDone(res));
 });
 }
 if s_act.update_streaming_tools {
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res = rechord_pc::platform::process_utils::update_yt_dlp_uac_free();
 let _ = tx.send(BgTaskResult::ToolsUpdateDone(res));
 });
 }
 if let Some(mobile) = s_act.apply_ui_mode {
 // Relaunch the UI only: the player, its queue and the current
 // song keep running untouched.
 self.config.android_ui = mobile;
 self.persist_config();
 self.nav_back.clear();
 self.nav_forward.clear();
 self.show_lyrics_drawer = false;
 self.show_queue_drawer = false;
 self.show_audio_output = false;
 self.show_spotify_import = false;
 let (query, section) = (self.library_ui.search_query.clone(), self.library_ui.section);
 self.library_ui = LibraryUiState::default();
 self.library_ui.search_query = query;
 self.library_ui.section = section;
 self.active_tab = if mobile { AppTab::Home } else { AppTab::NowPlaying };
 }
 if s_act.logout_discord {
 self.config.discord_rpc_enabled = false;
 self.discord.disconnect();
 self.persist_config();
 } else if s_act.link_discord_instant || s_act.reconnect_discord || s_act.vault_changed {
 if s_act.vault_changed {
 self.config.ytm_cookie_header = self.vault.ytm_cookie_header.clone();
 self.persist_config();
 self.invalidate_home_ytm_feed();
 if self.vault.has_ytm() {
 self.spawn_home_ytm_feed();
 }
 }
 self.discord.enabled = self.config.discord_rpc_enabled;
 self.discord.client_id = self.vault.effective_discord_id().to_string();
 if self.config.discord_rpc_enabled {
 let ok = self.discord.connect_if_needed();
 self.sync_discord_presence();
 if s_act.link_discord_instant {
 self.settings_ui.status_notice = if ok {
 "Discord Rich Presence linked and connected.".into()
 } else {
 format!(
 "Discord enabled ({}). Make sure the Discord desktop app is running.",
 self.discord.status_message
 )
 };
 }
 } else {
 self.discord.disconnect();
 }
 }
 if s_act.add_music_folder {
 if let Some(folder) = rfd::FileDialog::new().pick_folder() {
 let norm = folder.to_string_lossy().to_string();
 if !self.library.watched_folders.iter().any(|f| f.eq_ignore_ascii_case(&norm)) {
 self.library.watched_folders.push(norm);
 }
 let _ = self.library.save();
 self.start_library_scan(format!("Added \"{}\"", folder.display()));
 }
 }
 if let Some(rm_folder) = s_act.remove_music_folder {
 self.library.remove_folder(&rm_folder);
 let _ = self.library.save();
 self.settings_ui.status_notice = format!(
 "Removed \"{rm_folder}\" ({} tracks remaining).",
 self.library.tracks.len()
 );
 }
 if s_act.rescan_folders {
 self.start_library_scan("Library rescan".into());
 }
 if s_act.open_vinyl_appearance {
 self.show_vinyl_appearance = true;
 }
 if s_act.open_tape_appearance {
 self.show_tape_appearance = true;
 }
 if s_act.open_speaker_appearance {
 self.show_speaker_appearance = true;
 }
 if s_act.open_listen_together {
 self.show_listen_together = true;
 }
 if s_act.open_addons {
 self.navigate_to(AppTab::Addons);
 }
 }
 };
 let _ = out;
 });

 // =====================================================================
 // MODALS & OVERLAYS
 // =====================================================================
 let menu_act = show_overflow_menu(ctx, &mut self.show_overflow, self.overflow_anchor, self.addons.any_downloads_enabled());
 if !self.show_overflow {
 self.overflow_anchor = None;
 }
 if menu_act.open_now_playing_layout {
 self.layout = self.layout.toggle();
 self.persist_config();
 }
 if menu_act.download {
 if let Some(cur) = self.player.current_track().cloned() {
 self.spawn_stream_download(cur);
 }
 }
 if menu_act.toggle_video_mode {
 self.open_video_file_dialog();
 }
 if menu_act.open_vinyl_appearance {
 match self.layout {
 PlayerLayout::Speaker => self.show_speaker_appearance = true,
 PlayerLayout::Cassette => self.show_tape_appearance = true,
 _ => self.show_vinyl_appearance = true,
 }
 }
 if menu_act.open_peq {
 self.navigate_to(AppTab::ParametricEq);
 }
 if menu_act.open_song_info {
 self.show_pipeline = true;
 }
 if menu_act.like {
                self.toggle_active_favorite();
            }
            if menu_act.share {
                    self.spawn_story_snippet_export();
                }
                if menu_act.dislike {
                    self.player.next_track();
                }
                if menu_act.start_radio {
                    self.maybe_start_recommendations(true);
                }
                if menu_act.sleep_timer {
                    self.search_ui.status_text = "Sleep timer is managed by system power settings.".into();
                }
                if menu_act.copy_log {
                    ctx.copy_text(snap_clone.tech_strip_line());
                }
                if menu_act.lyrics_offset {
 self.show_lyrics_settings = true;
 }

 let lset_act = show_lyrics_settings_modal(
 ctx,
 &mut self.show_lyrics_settings,
 self.config.lyrics_offset_ms + self.lyrics.per_track_offset_ms,
 &mut self.config.romanize_cjk_lyrics,
 &mut self.config.blur_unfocused_lyrics,
 &mut self.config.lyrics_scrolling_karaoke,
 &self.palette,
 );
 if lset_act.open_provider_picker {
 self.show_lyrics_provider_picker = true;
 }
 let pp_act = show_lyrics_provider_picker_modal(
 ctx,
 &mut self.show_lyrics_provider_picker,
 self.active_lyrics_provider,
 &self.lyrics_providers,
 &self.palette,
 );
 if let Some(pid) = pp_act.select_provider {
 if let Some(found) = self.lyrics_providers.iter().find(|e| e.id == pid).and_then(|e| e.lyrics.clone()) {
 let mut lyr = found;
 lyr.per_track_offset_ms = self.lyrics.per_track_offset_ms;
 if lyr.lines.iter().any(|l| rechord_pc::lyrics::cjk_romanizer::contains_cjk_script(&l.text))
 && lyr.lines.iter().all(|l| l.romanized.is_none())
 {
 let texts: Vec<String> = lyr.lines.iter().map(|l| l.text.clone()).collect();
 lyr.apply_romanized_lines(rechord_pc::lyrics::cjk_romanizer::romanize_lines_online(&texts));
 }
 self.lyrics = lyr;
 self.active_lyrics_provider = Some(pid);
 }
 }
 if let Some(pid) = pp_act.fetch_provider {
 if let Some(t) = self.player.current_track().cloned() {
 self.spawn_single_lyrics_provider_fetch(&t, pid);
 }
 }
 if lset_act.reset_offset || lset_act.offset_delta_ms != 0 {
     if lset_act.reset_offset {
         self.lyrics.per_track_offset_ms = 0;
         self.config.lyrics_offset_ms = 0;
     } else {
         self.lyrics.per_track_offset_ms = (self.lyrics.per_track_offset_ms + lset_act.offset_delta_ms).clamp(-10_000, 10_000);
     }
     if let Some(cur) = self.player.current_track() {
         let mut lcache = LyricsTimingCache::load();
         lcache.update_offset(&cur.title, &cur.artist, self.lyrics.per_track_offset_ms);
         let _ = lcache.save();
     }
     self.persist_config();
 }
 if lset_act.config_changed {
 self.persist_config();
 }
 if lset_act.refetch_lyrics {
 if let Some(t) = self.player.current_track().cloned() {
 self.spawn_lyrics_fetch(&t);
 }
 }

 let active_dev_id = self.player.active_device_id.clone().unwrap_or_default();
 let lt_sub = if self.listen_together.role == ListenRole::Hosting {
 format!(
 "Live · Room {} (click to copy link)",
 self.listen_together.room_code
 )
 } else {
 self.listen_together.status_text.clone()
 };
 let out_act = show_audio_output_sheet(
 ctx,
 &mut self.show_audio_output,
 &self.devices,
 &active_dev_id,
 self.spatial_audio,
 &lt_sub,
 self.player.volume_01,
 &snap_clone,
 &self.palette,
 );
 if out_act.refresh_devices {
 self.devices = enumerate_output_devices();
 }
 if let Some(id) = out_act.selected_device_id {
 self.select_device(&id);
 }
 if out_act.toggle_spatial_audio {
 self.spatial_audio = !self.spatial_audio;
 }
 if out_act.open_listen_together {
 self.show_audio_output = false;
 self.show_listen_together = true;
 }
 if out_act.open_peq {
 self.show_audio_output = false;
 self.navigate_to(AppTab::ParametricEq);
 }
 if out_act.open_pipeline {
 self.show_audio_output = false;
 self.show_pipeline = true;
 }
 if let Some(v) = out_act.volume_changed {
 self.player.set_volume(v);
 }


 let lt_act = show_listen_together_modal(
 ctx,
 &mut self.show_listen_together,
 &self.listen_together,
 &mut self.listen_ui,
 &self.palette,
 );
 if let Some(new_relay) = lt_act.relay_url_changed {
 let norm = rechord_pc::integrations::listen_together::normalize_relay_url(&new_relay);
 if norm != self.config.listen_together_relay_url {
 self.config.listen_together_relay_url = norm;
 self.persist_config();
 }
 }
 if lt_act.check_relay_health {
 let relay = self.config.listen_together_relay_url.clone();
 self.listen_ui.feedback = format!("Checking relay {relay}\u{2026}");
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let msg = match rechord_pc::integrations::listen_together::check_relay_health(&relay) {
 Ok(ok) => ok,
 Err(e) => e,
 };
 let _ = tx.send(BgTaskResult::RelayHealthChecked(msg));
 });
 }
 if lt_act.restart_host {
 let relay = self.config.listen_together_relay_url.clone();
 let nickname = self.config.listen_together_nickname.clone();
 self.listen_together.start_hosting(&relay, &nickname);
 self.listen_ui.feedback =
 "Creating your room on the relay\u{2026} (code appears here when ready)."
 .into();
 }
 if let Some(on) = lt_act.set_guest_control {
 self.listen_together.set_guest_control(on);
 }
 if let Some(n) = lt_act.set_max_members {
 self.listen_together.set_max_members(n);
 }
 if lt_act.stop_session {
 self.listen_together.stop_hosting();
 self.listen_ui.feedback = "Listen Together session stopped.".into();
 }
 if let Some(invite) = lt_act.join_invite {
 let relay = self.config.listen_together_relay_url.clone();
 let nickname = self.config.listen_together_nickname.clone();
 match self.listen_together.join_room_with(&invite, &relay, &nickname) {
 Ok(st) => {
 let active_base = self.listen_together.relay_base().to_string();
 self.listen_ui.relay_input = active_base.clone();
 if active_base != self.config.listen_together_relay_url {
 self.config.listen_together_relay_url = active_base;
 self.persist_config();
 }
 self.listen_ui.feedback = format!("Joining room {}\u{2026}", st.room_code);
 }
 Err(e) => {
 self.listen_ui.feedback = e;
 }
 }
 }

 show_audio_pipeline_modal(ctx, &mut self.show_pipeline, &snap_clone);
 let (replay_mix_opt, replay_cov_reqs, replay_art_reqs) =
 rechord_pc::ui::replay_experience::show_replay_26_modal_with_art(
 ctx,
 &mut self.replay_modal,
 &replay_summary_frame,
 &self.listening_history,
 &self.library,
 &self.library_cover_tex,
 &self.artist_photo_tex,
 &self.palette,
 );
 for (alb_k, tr) in replay_cov_reqs {
 self.spawn_library_cover_load(alb_k, &tr);
 }
 for art_name in replay_art_reqs {
 self.spawn_artist_photo_load(&art_name);
 }
 if let Some(replay_mix) = replay_mix_opt {
 self.video_engine.stop();
 self.player.play_queue(replay_mix, 0);
 self.navigate_to(AppTab::NowPlaying);
 }

 let before_finish = (
 self.vinyl.finish,
 self.vinyl.color_mode,
 self.vinyl.custom_color,
 self.vinyl.photorealistic,
 self.vinyl.cassette_full_art,
 self.vinyl.cassette_tape_brown,
 );
 show_vinyl_appearance_modal(ctx, &mut self.show_vinyl_appearance, &mut self.vinyl, &self.palette, self.album_gl_tex);
 show_tape_appearance_modal(ctx, &mut self.show_tape_appearance, &mut self.vinyl, &self.palette, self.album_gl_tex);
 let spk_before = (
 self.speaker.cone_finish as usize,
 self.speaker.color_mode as usize,
 self.speaker.custom_color,
 self.speaker.whole_view,
 self.speaker.move_with_music,
 self.speaker.dual_output,
 );
 show_speaker_appearance_modal(ctx, &mut self.show_speaker_appearance, &mut self.speaker, &self.palette, self.album_gl_tex);
 let spk_after = (
 self.speaker.cone_finish as usize,
 self.speaker.color_mode as usize,
 self.speaker.custom_color,
 self.speaker.whole_view,
 self.speaker.move_with_music,
 self.speaker.dual_output,
 );
 if spk_after != spk_before { self.persist_config(); }

 // v0.096 first-run setup gate: no linked YouTube Music / Spotify account.
 if self.setup_gate_active {
 let act = show_setup_page(
 ctx,
 &self.palette,
 &mut self.setup_ui,
 self.vault.has_ytm(),
 self.vault.has_spotify(),
 &mut self.config,
 &self.library.watched_folders,
 );
 if act.open_google_login {
                    rechord_pc::platform::process_utils::open_url_in_browser("https://music.youtube.com/");
                    self.settings_ui.pending_ytm_link = true;
                    self.explore_ui.ytm_link_pending = true;
                    self.setup_gate_active = false;
                    self.navigate_to(AppTab::Home);
                    self.explore_ui.status_text =
                        "Syncing YouTube Music in background — feel free to explore.".into();
                    self.settings_ui.status_notice =
                        "Syncing YouTube Music in background — feel free to explore.".into();
                    self.spawn_youtube_link_autodetect();
                }
 if act.finish_google_login {
 let tx = self.bg_tx.clone();
 thread::spawn(move || {
 let res = rechord_pc::integrations::cookie_extract::extract_youtube_cookie_header();
 let _ = tx.send(BgTaskResult::CookieExtractDone(res));
 });
 }
 if let Some(token) = act.save_spotify_token {
 self.vault.spotify_access_token = token;
 let _ = rechord_pc::storage::secure_vault::save_vault(&self.vault);
 self.navigate_to(AppTab::Settings);
 }
 if act.downloads_folder_changed {
 self.persist_config();
 }
 if self.vault.has_ytm() || self.vault.has_spotify() {
 self.setup_gate_active = false;
 self.setup_ui.status = "Account linked.".into();
 }
 }

 // v1.0: big folder scans run on a worker thread; this spinning Loading.gif
 // (6 RPM, the vinyl rate) replaces the Windows "Not Responding" ghost window.
 if self.library_scanning || self.loading_job_label.is_some() {
            self.scan_elapsed += ctx.input(|i| i.stable_dt);
            let heading = self.loading_job_label.as_deref().unwrap_or("Loading your Media Library...");
            draw_library_scan_modal(ctx, self.scan_elapsed, heading, self.loading_job_progress, self.loading_job_cancel.as_ref());
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            self.scan_elapsed = 0.0;
        }

 if (
 self.vinyl.finish,
 self.vinyl.color_mode,
 self.vinyl.custom_color,
 self.vinyl.photorealistic,
 self.vinyl.cassette_full_art,
 self.vinyl.cassette_tape_brown,
 ) != before_finish
 {
 self.persist_config();
 }
 }
}

const LOADING_GIF: &[u8] = include_bytes!("Loading.gif");
/// The GIF has 12 frames at 10 centiseconds each; drawing one frame at a time
/// around a circle reproduces its own clockwise chase instead of rotating the
/// whole image.
const LOADING_FRAMES: usize = 12;
const LOADING_FRAME_SECS: f32 = 0.10;

fn loading_gif_frames(ctx: &egui::Context) -> Vec<egui::TextureHandle> {
    let id = egui::Id::new("rechord_loading_gif_frames");
    if let Some(frames) = ctx.data(|data| data.get_temp::<Vec<egui::TextureHandle>>(id)) {
        return frames;
    }
    use image::AnimationDecoder;
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(LOADING_GIF))
        .expect("Loading.gif must decode");
    let frames = decoder
        .into_frames()
        .collect_frames()
        .expect("Loading.gif frames must decode");
    let handles: Vec<egui::TextureHandle> = frames
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            let buf = frame.buffer();
            let (w, h) = buf.dimensions();
            ctx.load_texture(
                format!("rechord_loading_gif_{i}"),
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], buf.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        })
        .collect();
    ctx.data_mut(|data| data.insert_temp(id, handles.clone()));
    handles
}

/// Paints Loading.gif rotated at exactly 6 RPM (one turn per 10 s), the vinyl rate.
/// Draws the actual Loading.gif frame for `elapsed` - pixel-identical to the
/// reference animation instead of a re-creation.
fn paint_spinning_gif(ui: &mut egui::Ui, rect: egui::Rect, elapsed: f32) {
    let frames = loading_gif_frames(ui.ctx());
    if frames.is_empty() {
        return;
    }
    let idx = ((elapsed / LOADING_FRAME_SECS) as usize) % frames.len();
    let aspect = 384.0 / 341.0;
    let h = rect.height().min(rect.width() / aspect);
    let size = egui::vec2(h * aspect, h);
    let img_rect = egui::Rect::from_center_size(rect.center(), size);
    ui.put(
        img_rect,
        egui::Image::new((frames[idx].id(), size)).texture_options(egui::TextureOptions::LINEAR),
    );
}

fn draw_library_scan_modal(
 ctx: &egui::Context,
 elapsed: f32,
 heading: &str,
 progress: Option<(usize, usize)>,
 cancel: Option<&std::sync::Arc<std::sync::atomic::AtomicBool>>,
) {
    let theme_t = rechord_pc::ui::theme::theme_tokens(ctx);
 egui::Modal::new(egui::Id::new("rechord_library_scan_progress"))
 .backdrop_color(egui::Color32::from_black_alpha(205))
 .frame(
 egui::Frame::new()
 .fill(theme_t.surface_card)
 .corner_radius(egui::CornerRadius::same(18))
 .stroke(egui::Stroke::new(1.0, theme_t.border))
 .inner_margin(egui::Margin::same(24)),
 )
 .show(ctx, |ui| {
 ui.set_width(340.0);
 // Reserve a square so the spinner is centred inside the modal.
 let side = ui.available_width().min(190.0);
 let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
 // Horizontal centre: the allocation starts at the left edge otherwise.
 let rect = egui::Rect::from_center_size(egui::Pos2::new(ui.max_rect().center().x, rect.center().y), rect.size());
 paint_spinning_gif(ui, rect, elapsed);
 ui.vertical_centered(|ui| {
 ui.label(
 egui::RichText::new(heading)
 .size(15.0)
 .strong()
 .color(theme_t.text_primary),
 );
 ui.add_space(6.0);
 if let Some((done, total)) = progress {
 if total > 0 {
 let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
 ui.add(egui::ProgressBar::new(frac).desired_width(280.0).show_percentage());
 ui.add_space(4.0);
 ui.label(
 egui::RichText::new(format!("Processed {done} / {total} tracks - saving in batches"))
 .size(11.5)
 .color(theme_t.text_muted),
 );
 } else {
 ui.label(
 egui::RichText::new("Scanning Manage Media Library folders...")
 .size(11.5)
 .color(theme_t.text_muted),
 );
 }
 } else {
 ui.label(
 egui::RichText::new("Large folders can take a while. The app stays responsive.")
 .size(11.5)
 .color(theme_t.text_muted),
 );
 }
 if let Some(cancel_flag) = cancel {
 ui.add_space(10.0);
 let already = cancel_flag.load(std::sync::atomic::Ordering::Relaxed);
 if ui
 .add_enabled(!already, egui::Button::new(if already { "Cancelling..." } else { "Cancel" }))
 .clicked()
 {
 cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
 }
 }
 });
 });
}

fn center_square(img: image::DynamicImage) -> image::DynamicImage {
 let (w, h) = (img.width(), img.height());
 if w == 0 || h == 0 || w == h {
 return img;
 }
 let side = w.min(h);
 img.crop_imm((w - side) / 2, (h - side) / 2, side, side)
}

#[allow(clippy::too_many_arguments)]
fn resolve_recommendation_audio(
 title: &str,
 artist: &str,
 album: &str,
 video_id: &str,
 duration_secs: f64,
 cover_url: Option<String>,
 tidal_base: &str,
 addons: &AddonRegistry,
 vault: &SecureSecrets,
 cache_dir: &std::path::Path,
) -> Result<TrackEntry, String> {
 if !tidal_base.trim().is_empty() {
 if let Ok((t_item, dl)) = rechord_pc::integrations::streaming::tidal_find_and_download_for_track(
 tidal_base, title, artist, duration_secs, cache_dir,
 ) {
 let probed = rechord_pc::library::probe_audio_file(
 &dl.path,
 &format!("tidal::{}", t_item.opaque_id),
 );
 return Ok(TrackEntry {
 id: format!("tidal::{}", t_item.opaque_id),
 title: if t_item.title.is_empty() { title.to_string() } else { t_item.title },
 artist: if t_item.artist.is_empty() { artist.to_string() } else { t_item.artist },
 album: if t_item.album.is_empty() { album.to_string() } else { t_item.album },
 genre: String::new(), year: None,
 track_number: None,
 duration_secs: if t_item.duration_secs > 0.0 {
 t_item.duration_secs
 } else if probed.duration_secs > 0.0 {
 probed.duration_secs
 } else {
 duration_secs
 },
 format: rechord_pc::integrations::streaming::tidal_format_label(&dl.codec)
 .unwrap_or_else(|| probed.format.clone()),
 sample_rate: if dl.sample_rate > 0 { dl.sample_rate } else { probed.sample_rate },
 bit_depth: if rechord_pc::integrations::streaming::is_lossy_codec(&dl.codec) {
 None
 } else {
 dl.bit_depth.or(probed.bit_depth)
 },
 bitrate_kbps: if dl.bitrate_kbps > 0 { dl.bitrate_kbps } else { probed.bitrate_kbps },
 channels: if probed.channels > 0 { probed.channels } else { 2 },
 media_kind: rechord_pc::library::MediaKind::Audio,
 video_width: 0,
 video_height: 0,
 video_fps: 0.0,
 video_is_hdr: false,
 file_path: Some(dl.path.to_string_lossy().to_string()),
 stream_url: None,
 youtube_video_id: if video_id.is_empty() { None } else { Some(video_id.to_string()) },
 source_label: "Recommended \u{00b7} Add-on".into(),
 favorite: false,
 star_rating: 0,
 play_count: 0,
 last_played_epoch_secs: 0, added_epoch_secs: std::time::SystemTime::now()
 .duration_since(std::time::UNIX_EPOCH)
 .map(|d| d.as_secs())
 .unwrap_or(0),
 cover_url: t_item.artwork_url.or(cover_url),
 });
 }
 }
 let addon_hit = addons.resolve_hires_stream(vault, title, artist, album, video_id);
 let (addon_label, addon_url) = match addon_hit {
 Some((name, u)) => (Some(name), Some(u)),
 None => (None, None),
 };
 let path = if let Some(ref u) = addon_url {
 match cache_track_audio_locally(video_id, Some(u.as_str())) {
 Ok(p) => p,
 Err(_) if !video_id.trim().is_empty() => cache_track_audio_locally(video_id, None)?,
 Err(e) => return Err(e),
 }
 } else {
 cache_track_audio_locally(video_id, None)?
 };
 let src_label = match addon_label {
 Some(name) => format!("Stream \u{00b7} {name}"),
 None => "Stream \u{00b7} YouTube Music".into(),
 };
 let item = YtmSearchItem { is_video: false,
 video_id: video_id.to_string(),
 title: title.to_string(),
 artist: artist.to_string(),
 album: album.to_string(),
 duration_str: String::new(),
 duration_secs,
 thumbnail_url: cover_url,
 };
 Ok(item.to_track_entry(Some(path), &src_label))
}

#[cfg(test)]
mod loading_gif_tests {
 #[test]
 fn loading_gif_decodes_with_the_gif_feature() {
 let img = image::load_from_memory(super::LOADING_GIF).expect("Loading.gif must decode");
 assert!(img.width() > 0 && img.height() > 0);
 }
}

fn truncate_dock(s: &str, max_chars: usize) -> String { if s.chars().count() <= max_chars { s.to_string() } else { let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect(); out.push('…'); out } }

fn now_epoch_secs_ui() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// Month/year ("12/26") for the MEMBER SINCE footer (civil-from-days).
fn month_year_from_epoch(secs: u64) -> String {
 let days = (secs / 86_400) as i64 + 719_468;
 let era = days.div_euclid(146_097);
 let doe = days.rem_euclid(146_097);
 let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
 let y = yoe + era * 400;
 let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
 let mp = (5 * doy + 2) / 153;
 let m = if mp < 10 { mp + 3 } else { mp - 9 };
 let year = if m <= 2 { y + 1 } else { y };
 format!("{:02}/{:02}", m, year.rem_euclid(100))
}

/// Small circular ‹ › glass button used by the Home Recommended strip.
fn rec_nav_btn(ui: &mut egui::Ui, glyph: &str) -> bool {
 let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::click());
 let p = ui.painter();
 let hot = resp.hovered();
 let nt = rechord_pc::ui::theme::theme_tokens(ui.ctx());
    paint_glass_circle(p, r.center(), 10.0, false, hot, nt.text_primary);
    p.text(r.center(), egui::Align2::CENTER_CENTER, glyph, egui::FontId::proportional(13.0), if hot { nt.text_primary } else { nt.text_secondary });
 resp.clicked()
}

fn listening_stat_card(ui: &mut egui::Ui, width: f32, wash: egui::Color32, brand_tex: Option<egui::TextureId>, title: &str, value: &str, label: &str, sub: &str, name: &str, since: &str) {
 let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(width, 122.0), egui::Sense::hover());
 let p = ui.painter();
 p.rect_filled(rect, egui::CornerRadius::same(10), OBSIDIAN_CARD);
 paint_radial_wash(p, rect, wash, rect.left_top() + egui::vec2(rect.width() * 0.30, rect.height() * 0.32), rect.width() * 0.95);
 p.rect_stroke(rect, egui::CornerRadius::same(10), egui::Stroke::new(1.0, OBSIDIAN_BORDER), egui::StrokeKind::Inside);
 let brand = egui::Rect::from_center_size(egui::Pos2::new(rect.right() - 22.0, rect.top() + 20.0), egui::Vec2::splat(20.0));
 if let Some(tex) = brand_tex {
 p.image(tex, brand, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), egui::Color32::from_white_alpha(220));
 }
 // Fonts +2 over the v1.9 render so the wide card reads at a glance.
 p.text(rect.left_top() + egui::vec2(12.0, 9.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(11.5), egui::Color32::from_gray(160));
 p.text(rect.left_top() + egui::vec2(12.0, 27.0), egui::Align2::LEFT_TOP, truncate_dock(value, 16), egui::FontId::proportional(23.0), egui::Color32::WHITE);
 p.text(rect.left_top() + egui::vec2(12.0, 57.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(11.0), egui::Color32::from_gray(160));
 p.text(rect.left_top() + egui::vec2(12.0, 74.0), egui::Align2::LEFT_TOP, truncate_dock(sub, 30), egui::FontId::proportional(11.5), egui::Color32::from_gray(160));
 p.text(rect.left_bottom() + egui::vec2(12.0, -10.0), egui::Align2::LEFT_BOTTOM, truncate_dock(name, 12), egui::FontId::proportional(12.0), egui::Color32::WHITE);
 p.text(rect.right_bottom() + egui::vec2(-12.0, -26.0), egui::Align2::RIGHT_BOTTOM, "MEMBER SINCE", egui::FontId::proportional(10.0), egui::Color32::from_gray(140));
 p.text(rect.right_bottom() + egui::vec2(-12.0, -9.0), egui::Align2::RIGHT_BOTTOM, since, egui::FontId::proportional(13.0), egui::Color32::WHITE);
}

fn home_stat_card(ui: &mut egui::Ui, palette: &AdaptivePalette, label: &str, value: &str, sub: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(214.0, 134.0), egui::Sense::hover());
    let p = ui.painter();
    // The color fade that matches the new backdrop - no white logo disc.
    p.rect_filled(rect, egui::CornerRadius::same(16), mix_color(palette.card_fill, palette.accent, 0.12));
    let fade_c = egui::Pos2::new(rect.right() - 40.0, rect.top() + 38.0);
    for (rad, a) in [(46.0_f32, 8u8), (34.0, 14), (23.0, 22), (12.0, 34)] {
        p.circle_filled(fade_c, rad, mix_color(palette.bg_bottom, palette.accent, a as f32 / 90.0));
    }
    p.circle_stroke(fade_c, 15.0, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(16)));
    p.rect_stroke(rect, egui::CornerRadius::same(16), egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(26)), egui::StrokeKind::Inside);
    p.text(rect.left_top() + egui::Vec2::new(14.0, 12.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(10.5), egui::Color32::from_gray(205));
    p.text(rect.left_top() + egui::Vec2::new(14.0, 46.0), egui::Align2::LEFT_TOP, truncate_dock(value, 24), egui::FontId::proportional(22.0), egui::Color32::WHITE);
    p.text(rect.left_top() + egui::Vec2::new(14.0, 86.0), egui::Align2::LEFT_TOP, truncate_dock(sub, 28), egui::FontId::proportional(11.5), egui::Color32::from_gray(175));
}
