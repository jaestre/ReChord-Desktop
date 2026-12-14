use egui::{Color32, CornerRadius, Margin, Sense, Stroke, Ui, Vec2};
use crate::integrations::tidal::{is_hires_quality, TidalSearchItem};
use crate::integrations::youtube_music::YtmSearchItem;
use crate::library::{MediaLibrary, TrackEntry};
use crate::ui::badges::{source_tag_badge, HiResBadges, StreamBadge};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;
use crate::ui::NavHeader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchSourceFilter { AllSources, LocalLibrary, YouTubeMusic, Addons, VideosOnly }
impl SearchSourceFilter {
    pub const ALL: [SearchSourceFilter; 5] = [SearchSourceFilter::AllSources, SearchSourceFilter::LocalLibrary, SearchSourceFilter::YouTubeMusic, SearchSourceFilter::Addons, SearchSourceFilter::VideosOnly];
    pub fn label(self) -> &'static str { match self { Self::AllSources => "All sources", Self::LocalLibrary => "Media Library", Self::YouTubeMusic => "YouTube Music", Self::Addons => "Loaded Add-ons", Self::VideosOnly => "Videos" } }
}
pub struct SearchUiState {
    pub query: String, pub source_filter: SearchSourceFilter, pub searching_remote: bool,
    pub remote_results: Vec<YtmSearchItem>, pub tidal_results: Vec<TidalSearchItem>,
    pub tidal_busy_item: Option<String>, pub caching_video_id: Option<String>, pub status_text: String,
    pub addon_error: Option<String>,
}
impl Default for SearchUiState { fn default() -> Self { Self { query: String::new(), source_filter: SearchSourceFilter::AllSources, searching_remote: false, remote_results: Vec::new(), tidal_results: Vec::new(), tidal_busy_item: None, caching_video_id: None, status_text: String::new(), addon_error: None } } }
#[derive(Debug, Default)]
pub struct SearchActions {
    pub trigger_remote_search: Option<String>, pub play_local_track: Option<TrackEntry>,
    pub play_remote_item: Option<YtmSearchItem>, pub save_remote_item: Option<YtmSearchItem>,
    pub tidal_stream: Option<TidalSearchItem>, pub tidal_download: Option<TidalSearchItem>,
    pub tidal_play_next: Option<TidalSearchItem>, pub tidal_save: Option<TidalSearchItem>,
    pub download_remote_item: Option<YtmSearchItem>,
    pub play_next_remote_item: Option<YtmSearchItem>,
}

pub fn show_search_view(ui: &mut Ui, state: &mut SearchUiState, library: &MediaLibrary, badges: &HiResBadges, palette: &AdaptivePalette, nav: &mut NavHeader) -> SearchActions {
    let mut actions = SearchActions::default();
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        nav.show(ui);
        ui.label(egui::RichText::new("Search").size(24.0).strong().color(Color32::WHITE));
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let mut enter = false;
        // v1.05.03: a grey rounded field so the search bar reads as a text box.
        egui::Frame::new()
            .fill(Color32::from_rgb(30, 33, 40))
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(16)))
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                let input_resp = ui.add_sized(Vec2::new((ui.available_width() - 230.0).clamp(220.0, 560.0), 28.0), egui::TextEdit::singleline(&mut state.query).hint_text("Search songs, artists, albums, videos, or Hi-Res add-ons...").frame(false).margin(Margin::symmetric(2, 4)));
                enter = input_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        egui::ComboBox::from_id_salt("search_source_filter_combo").selected_text(state.source_filter.label()).width(142.0).show_ui(ui, |ui| { for f in SearchSourceFilter::ALL { ui.selectable_value(&mut state.source_filter, f, f.label()); } });
        let (btn_rect, btn_resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
        ui.painter().rect_filled(btn_rect, CornerRadius::same(10), if btn_resp.hovered() { palette.accent } else { palette.accent.gamma_multiply(0.88) });
        draw_icon(ui.painter(), IconKind::SearchGlass, btn_rect.center(), 10.5, Color32::from_rgb(14, 16, 20));
        if (btn_resp.on_hover_text("Run search").clicked() || enter) && !state.query.trim().is_empty() && !matches!(state.source_filter, SearchSourceFilter::LocalLibrary | SearchSourceFilter::VideosOnly) {
            actions.trigger_remote_search = Some(state.query.clone());
        }
    });
    if !state.status_text.is_empty() { ui.add_space(4.0); ui.label(egui::RichText::new(&state.status_text).size(12.0).color(palette.accent_soft)); }
    if let Some(err) = &state.addon_error {
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(Color32::from_rgb(48, 20, 24))
            .corner_radius(CornerRadius::same(8))
            .stroke(Stroke::new(1.0, Color32::from_rgb(170, 60, 66)))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(err).size(12.0).strong().color(Color32::from_rgb(255, 120, 120)));
            });
    }
    ui.add_space(10.0); ui.separator();
    let q_trimmed = state.query.trim();
    if q_trimmed.is_empty() && state.remote_results.is_empty() && state.tidal_results.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| { ui.label(egui::RichText::new("Search across your Local Media Library, Videos, YouTube Music, and Loaded Add-ons.").size(14.0).color(Color32::from_gray(160))); });
        return actions;
    }
    let show_local = matches!(state.source_filter, SearchSourceFilter::AllSources | SearchSourceFilter::LocalLibrary | SearchSourceFilter::VideosOnly);
    let show_remote = matches!(state.source_filter, SearchSourceFilter::AllSources | SearchSourceFilter::YouTubeMusic | SearchSourceFilter::VideosOnly);
    let show_tidal = matches!(state.source_filter, SearchSourceFilter::AllSources | SearchSourceFilter::Addons);
    egui::ScrollArea::vertical().id_salt("search_results_scroll").auto_shrink([false, false]).show(ui, |ui| {
        if show_local && !q_trimmed.is_empty() {
            let local_hits = library.filter_and_sort_tracks(q_trimmed, false, false, state.source_filter == SearchSourceFilter::VideosOnly, 0, None, crate::library::LibrarySortMode::TitleAsc);
            if !local_hits.is_empty() {
                ui.label(egui::RichText::new(format!("Local Library ({})", local_hits.len())).size(15.0).strong().color(Color32::WHITE)); ui.add_space(6.0);
                for track in local_hits.iter().take(60) {
                    egui::Frame::new().fill(Color32::from_rgb(22, 25, 31)).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, Color32::from_white_alpha(14))).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("▶").clicked() { actions.play_local_track = Some(track.clone()); }
                            ui.vertical(|ui| { ui.label(egui::RichText::new(&track.title).size(13.5).strong().color(Color32::WHITE)); ui.horizontal(|ui| { ui.label(egui::RichText::new(format!("{} · {}", track.artist, track.album)).size(11.5).color(Color32::from_gray(160))); if let Some(tag) = track.source_tag() { source_tag_badge(ui, tag); } else { ui.label(egui::RichText::new(track.quality_short()).size(11.5).color(Color32::from_gray(160))); } }); });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(egui::RichText::new(track.duration_mm_ss()).size(11.5).color(Color32::from_gray(155))); if track.is_hi_res_video() { badges.show_video(ui, 22.0); } else if track.is_hi_res_audio() { badges.show_audio(ui, 22.0); } });
                        });
                    }); ui.add_space(5.0);
                } ui.add_space(10.0);
            }
        }
        if show_remote && !state.remote_results.is_empty() {
            ui.label(egui::RichText::new(format!("YouTube Music ({})", state.remote_results.len())).size(15.0).strong().color(Color32::WHITE)); ui.add_space(6.0);
            for item in state.remote_results.iter().filter(|it| state.source_filter != SearchSourceFilter::VideosOnly || it.is_video) {
                let is_buf = state.caching_video_id.as_deref() == Some(item.video_id.as_str());
                egui::Frame::new().fill(Color32::from_rgb(22, 25, 31)).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, Color32::from_white_alpha(14))).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| { ui.label(egui::RichText::new(&item.title).size(13.5).strong().color(Color32::WHITE)); ui.horizontal(|ui| { if item.is_video { ui.label(egui::RichText::new("VIDEO").size(10.0).strong().color(Color32::from_rgb(255, 120, 120))); } ui.label(egui::RichText::new(format!("{} · {} · {}", item.artist, item.album, item.duration_str)).size(11.5).color(Color32::from_gray(160))); ui.add(StreamBadge); }); });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let action_blue = Color32::from_rgb(78, 198, 240);
                            let icon_size = Vec2::splat(32.0);
                            let radius = 12.0;
                            // Order (left to right): Play, Play Next, Download, Add to Library.
                            let (lib_rect, lib_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::LibraryAdd, lib_rect.center(), radius, action_blue);
                            if lib_resp.on_hover_text("Add to Library").clicked() { actions.save_remote_item = Some(item.clone()); }
                            let (dl_rect, dl_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::Download, dl_rect.center(), radius, action_blue);
                            if dl_resp.on_hover_text(if item.is_video { "Download video (MP4)" } else { "Download to your library" }).clicked() { actions.download_remote_item = Some(item.clone()); }
                            let (pn_rect, pn_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::PlayNext, pn_rect.center(), radius, action_blue);
                            if pn_resp.on_hover_text("Play Next").clicked() { actions.play_next_remote_item = Some(item.clone()); }
                            let (play_rect, play_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::Play, play_rect.center(), radius, if is_buf { Color32::from_gray(115) } else { action_blue });
                            if play_resp.on_hover_text(if is_buf { "Buffering..." } else { "Play" }).clicked() && !is_buf { actions.play_remote_item = Some(item.clone()); }
                        });
                    });
                }); ui.add_space(5.0);
            } ui.add_space(10.0);
        }
        if show_tidal && !state.tidal_results.is_empty() {
            ui.label(egui::RichText::new(format!("Add-ons ({})", state.tidal_results.len())).size(15.0).strong().color(Color32::WHITE)); ui.add_space(6.0);
            for item in &state.tidal_results {
                let is_busy = state.tidal_busy_item.as_deref() == Some(item.opaque_id.as_str());
                egui::Frame::new().fill(Color32::from_rgb(22, 25, 31)).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, Color32::from_white_alpha(14))).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| { ui.label(egui::RichText::new(&item.title).size(13.5).strong().color(Color32::WHITE)); ui.label(egui::RichText::new(format!("{} · {} {}", item.artist, item.format, item.audio_quality)).size(11.5).color(Color32::from_gray(160))); });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let action_blue = Color32::from_rgb(78, 198, 240);
                            let icon_size = Vec2::splat(32.0);
                            let radius = 12.0;
                            // Same icon set/order as YouTube results: Play, Play Next, Download, Add to Library.
                            let (lib_rect, lib_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::LibraryAdd, lib_rect.center(), radius, action_blue);
                            if lib_resp.on_hover_text("Add to Library").clicked() { actions.tidal_save = Some(item.clone()); }
                            let (dl_rect, dl_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::Download, dl_rect.center(), radius, action_blue);
                            if dl_resp.on_hover_text("Download").clicked() { actions.tidal_download = Some(item.clone()); }
                            let (pn_rect, pn_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::PlayNext, pn_rect.center(), radius, action_blue);
                            if pn_resp.on_hover_text("Play Next").clicked() { actions.tidal_play_next = Some(item.clone()); }
                            let (play_rect, play_resp) = ui.allocate_exact_size(icon_size, Sense::click());
                            draw_icon(ui.painter(), IconKind::Play, play_rect.center(), radius, if is_busy { Color32::from_gray(115) } else { action_blue });
                            if play_resp.on_hover_text(if is_busy { "Working..." } else { "Play" }).clicked() && !is_busy { actions.tidal_stream = Some(item.clone()); }
                            if is_hires_quality(&item.audio_quality) { badges.show_audio(ui, 22.0); }
                        });
                    });
                }); ui.add_space(5.0);
            }
        }
    });
    actions
}
