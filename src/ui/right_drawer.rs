use egui::{Color32, CornerRadius, Margin, Stroke, Ui, Vec2};
use crate::integrations::youtube_music::YtmSearchItem;
use crate::library::{MediaLibrary, TrackEntry};
use crate::lyrics::SyncedLyrics;
use crate::ui::badges::{source_tag_badge, HiResBadges};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;

#[derive(Debug, Default)]
pub struct RightDrawerActions {
    pub seek_to_ms: Option<u64>,
    pub offset_delta_ms: i32,
    pub refetch_lyrics: bool,
    pub play_queue_index: Option<usize>,
    pub remove_queue_index: Option<usize>,
    pub add_to_library_index: Option<usize>,
    pub play_video_index: Option<usize>,
    pub remove_video_index: Option<usize>,
    pub close_lyrics: bool,
    pub close_queue: bool,
}

pub fn show_lyrics_panel(ui: &mut Ui, lyrics: &SyncedLyrics, lyrics_loading: bool, position_ms: u64, lyrics_offset_ms: i32, romanize_cjk: bool, blur_unfocused: bool, palette: &AdaptivePalette) -> RightDrawerActions {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let mut actions = RightDrawerActions::default();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Synced Lyrics").size(15.0).strong().color(theme_t.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new("×").corner_radius(CornerRadius::same(8))).on_hover_text("Close Lyrics panel").clicked() { actions.close_lyrics = true; }
            if ui.small_button("Refetch").clicked() { actions.refetch_lyrics = true; }
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(if lyrics_loading { "Fetching synced lyrics..." } else if lyrics.source.is_empty() { "No lyrics loaded" } else { &lyrics.source }).size(11.0).color(theme_t.text_muted));
    });
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("Offset: {:+} ms", lyrics_offset_ms)).size(11.0).color(theme_t.text_secondary));
        if ui.small_button("-250").clicked() { actions.offset_delta_ms = -250; }
        if ui.small_button("-50").clicked() { actions.offset_delta_ms = -50; }
        if ui.small_button("+50").clicked() { actions.offset_delta_ms = 50; }
        if ui.small_button("+250").clicked() { actions.offset_delta_ms = 250; }
    });
    ui.separator();
    if lyrics.lines.is_empty() {
        ui.add_space(12.0);
        ui.label(egui::RichText::new("No synced lyrics found for this track yet.\nPlace a matching .lrc file next to your audio file or click Refetch.").size(12.5).color(theme_t.text_muted));
    } else {
        let active_idx = lyrics.active_line_index(position_ms, lyrics_offset_ms);
        egui::ScrollArea::vertical().id_salt("lyrics_scroll_pane").auto_shrink([false, false]).show(ui, |ui| {
            for (idx, line) in lyrics.lines.iter().enumerate() {
                let is_active = active_idx == Some(idx);
                let is_past = active_idx.map(|a| idx < a).unwrap_or(false);
                // v1.04 "Blur unfocused lyrics": keep the spotlight on the active
                // line - inactive lines fade and get a frosted veil (egui has no
                // real gaussian blur, so this is the closest glass look).
                let (color, size) = if is_active {
                    (theme_t.text_primary, 17.0)
                } else if blur_unfocused {
                    (Color32::from_white_alpha(if is_past { 45 } else { 70 }), 13.0)
                } else if is_past {
                    (palette.accent_soft.gamma_multiply(0.62), 13.5)
                } else {
                    (theme_t.text_muted, 13.5)
                };
                let resp = ui.add(egui::Label::new(egui::RichText::new(lyrics.display_text(idx, romanize_cjk)).size(size).strong().color(color)).wrap().sense(egui::Sense::click()));
                if blur_unfocused && !is_active {
                    ui.painter().rect_filled(resp.rect.expand2(Vec2::new(3.0, 1.0)), CornerRadius::same(7), Color32::from_rgba_unmultiplied(16, 18, 24, 80));
                }
                if is_active { resp.scroll_to_me(Some(egui::Align::Center)); }
                if resp.clicked() && lyrics.is_synced { actions.seek_to_ms = Some(line.timestamp_ms); }
                ui.add_space(7.0);
            }
        });
    }
    actions
}

pub fn show_queue_panel(ui: &mut Ui, queue: &[TrackEntry], current_index: Option<usize>, video_queue: &[YtmSearchItem], library: &MediaLibrary, badges: &HiResBadges, palette: &AdaptivePalette) -> RightDrawerActions {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let mut actions = RightDrawerActions::default();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("Play Queue ({})", queue.len())).size(15.0).strong().color(theme_t.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new("×").corner_radius(CornerRadius::same(8))).on_hover_text("Close Queue panel").clicked() { actions.close_queue = true; }
        });
    });
    ui.separator();
    if queue.is_empty() {
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Queue is empty.\nOpen Media Library or Explore to play songs.").size(12.5).color(theme_t.text_muted));
    } else {
        let row_h = 54.0;
        // v1.04: the Video Radio now sits directly below the queue rows, so
        // cap the audio queue at its own content and give the radio the rest
        // of the drawer (maximized space instead of a fixed bottom slice).
        let max_q_h = if video_queue.is_empty() {
            ui.available_height()
        } else {
            (queue.len() as f32 * row_h + 10.0).min(ui.available_height() * 0.45)
        };
        egui::ScrollArea::vertical().id_salt("queue_scroll_pane").max_height(max_q_h).auto_shrink([false, false]).show_rows(ui, row_h, queue.len(), |ui, row_range| {
            for idx in row_range {
                let track = &queue[idx];
                let is_cur = current_index == Some(idx);
                let already_in_library = library.contains_track(track);
                crate::ui::glass_shell::show_glass_frame(ui, 10, if is_cur { crate::ui::glass_renderer::GlassTier::AccentPill } else { crate::ui::glass_renderer::GlassTier::Card }, Margin::symmetric(10, 6), if is_cur { Some(Stroke::new(1.0, palette.accent)) } else { None }, |ui| {
                    ui.set_height(row_h - 16.0);
                    ui.horizontal(|ui| {
                        let label_resp = ui.vertical(|ui| {
                            let prefix = if is_cur { "▶ " } else { "" };
                            ui.label(egui::RichText::new(format!("{prefix}{}", truncate_q(&track.title, 26))).size(12.5).strong().color(if is_cur { palette.accent } else { theme_t.text_primary }));
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("{} ·", truncate_q(&track.artist, 16))).size(10.5).color(theme_t.text_muted));
                                if let Some(tag) = track.source_tag() { source_tag_badge(ui, tag); } else { ui.label(egui::RichText::new(track.quality_short()).size(10.5).color(theme_t.text_muted)); }
                                ui.label(egui::RichText::new(format!("· {}", track.duration_mm_ss())).size(10.5).color(theme_t.text_muted));
                            });
                        }).response.interact(egui::Sense::click());
                        if label_resp.clicked() { actions.play_queue_index = Some(idx); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_sized(Vec2::new(22.0, 22.0), egui::Button::new("×").frame(false)).clicked() { actions.remove_queue_index = Some(idx); }
                            if !already_in_library {
                                let (lib_rect, lib_resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), egui::Sense::click());
                                draw_icon(ui.painter(), IconKind::LibraryAdd, lib_rect.center(), 7.5, Color32::from_rgb(78, 198, 240));
                                if lib_resp.on_hover_text("Add this song to the Media Library").clicked() { actions.add_to_library_index = Some(idx); }
                            }
                            if track.is_hi_res_video() { badges.show_video(ui, 20.0); } else if track.is_dsd() { badges.show_dsd(ui, 20.0); } else if track.is_hi_res_audio() { badges.show_audio(ui, 20.0); }
                        });
                    });
                });
            }
        });
    }
    if !video_queue.is_empty() {
        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Video Radio ({})", video_queue.len())).size(12.5).strong().color(theme_t.text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("click a row to play it next").size(9.5).color(theme_t.text_muted));
            });
        });
        ui.add_space(4.0);
        let row_h = 40.0;
        egui::ScrollArea::vertical().id_salt("video_radio_scroll_pane").auto_shrink([false, false]).show_rows(ui, row_h, video_queue.len(), |ui, row_range| {
            for idx in row_range {
                let item = &video_queue[idx];
                crate::ui::glass_shell::show_glass_frame(ui, 8, crate::ui::glass_renderer::GlassTier::Card, Margin::symmetric(8, 4), None, |ui| {
                    ui.set_height(row_h - 12.0);
                    ui.horizontal(|ui| {
                        let label_resp = ui.vertical(|ui| {
                            ui.label(egui::RichText::new(truncate_q(&item.title, 24)).size(11.5).strong().color(theme_t.text_primary));
                            ui.label(egui::RichText::new(format!("{} · {}", truncate_q(&item.artist, 14), item.duration_str)).size(10.0).color(theme_t.text_muted));
                        }).response.interact(egui::Sense::click());
                        if label_resp.on_hover_text("Play this video now").clicked() { actions.play_video_index = Some(idx); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_sized(Vec2::new(20.0, 20.0), egui::Button::new("×").frame(false)).on_hover_text("Remove from Video Radio").clicked() { actions.remove_video_index = Some(idx); }
                        });
                    });
                });
                ui.add_space(2.0);
            }
        });
    }
    actions
}

fn truncate_q(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_string() } else { let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect(); out.push('…'); out }
}
