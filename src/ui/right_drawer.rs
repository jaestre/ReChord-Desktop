use egui::{Color32, CornerRadius, Margin, Rect, Stroke, Ui, Vec2};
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
                let size = if is_active { 17.5 } else if blur_unfocused { 13.0 } else { 13.5 };
                let (tokens, active_w, _wp) = lyrics.line_words_for_display(idx, position_ms, lyrics_offset_ms, romanize_cjk);
                let resp = paint_wrapped_word_highlighted_line(
                    ui,
                    &tokens,
                    is_active,
                    is_past,
                    active_w,
                    blur_unfocused,
                    size,
                    palette,
                    theme_t.text_primary,
                    theme_t.text_muted,
                );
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


fn paint_wrapped_word_highlighted_line(
    ui: &mut Ui,
    tokens: &[(String, u64, u64)],
    is_active: bool,
    is_past: bool,
    active_word: Option<usize>,
    blur_unfocused: bool,
    font_size: f32,
    palette: &AdaptivePalette,
    primary_col: Color32,
    muted_col: Color32,
) -> egui::Response {
    let max_w = ui.available_width().max(80.0);
    let font = egui::FontId::proportional(font_size);
    let line_h = font_size * 1.38;
    let space_w = ui.painter().layout_no_wrap(" ".into(), font.clone(), primary_col).size().x;

    struct PlacedWord<'a> {
        text: &'a str,
        rect: egui::Rect,
        idx: usize,
    }
    let mut placed: Vec<PlacedWord<'_>> = Vec::with_capacity(tokens.len());
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    for (i, (w_txt, _, _)) in tokens.iter().enumerate() {
        let galley = ui.painter().layout_no_wrap(w_txt.clone(), font.clone(), primary_col);
        let ww = galley.size().x;
        if cx > 0.0 && cx + ww > max_w {
            cx = 0.0;
            cy += line_h;
        }
        placed.push(PlacedWord {
            text: w_txt.as_str(),
            rect: egui::Rect::from_min_size(egui::pos2(cx, cy), egui::vec2(ww, line_h)),
            idx: i,
        });
        cx += ww + space_w;
    }
    let total_h = (cy + line_h).max(line_h);
    let (area, resp) = ui.allocate_exact_size(egui::vec2(max_w, total_h), egui::Sense::click());
    let p = ui.painter();

    for pw in &placed {
        let r = pw.rect.translate(area.min.to_vec2());
        let col = if is_active {
            match active_word {
                Some(aw) if pw.idx == aw => {
                    p.text(r.left_top() + egui::vec2(0.7, 0.0), egui::Align2::LEFT_TOP, pw.text, font.clone(), Color32::from_white_alpha(230));
                    Color32::WHITE
                }
                Some(aw) if pw.idx < aw => Color32::from_white_alpha(232),
                _ => Color32::from_white_alpha(128),
            }
        } else if blur_unfocused {
            Color32::from_white_alpha(if is_past { 52 } else { 78 })
        } else if is_past {
            palette.accent_soft.gamma_multiply(0.62)
        } else {
            muted_col
        };
        p.text(r.left_top(), egui::Align2::LEFT_TOP, pw.text, font.clone(), col);
    }
    resp
}

#[derive(Debug, Default)]
pub struct FullscreenLyricsActions {
    pub exit_fullscreen: bool,
    pub open_lyrics_settings: bool,
    pub open_provider_picker: bool,
    pub toggle_scrolling_mode: bool,
    pub offset_delta_ms: i32,
    pub reset_offset: bool,
    pub refetch_lyrics: bool,
    pub toggle_play: bool,
    pub prev_track: bool,
    pub next_track: bool,
    pub seek_to_ms: Option<u64>,
}

/// Paints a single karaoke word with Android-style progressive left-to-right white fill
/// (`7950.mp4` / `image_535ec1.png`):
/// - Un-sung base text in soft translucent gray (`alpha_dim`).
/// - Sung portion `[x .. x + w * progress]` clipped cleanly with soft multi-pass white
///   luminescence halo + pure bright white foreground (zero harsh boxes!).
#[allow(clippy::too_many_arguments)]
fn paint_progressive_karaoke_word(
    p: &egui::Painter,
    x: f32,
    baseline_y: f32,
    text: &str,
    word_w: f32,
    font_size: f32,
    font: &egui::FontId,
    progress_01: f32,
    fade_01: f32,
    with_glow: bool,
    dim_alpha: u8,
    bright_alpha: u8,
) {
    let dim_col = Color32::from_white_alpha(((dim_alpha as f32) * fade_01).round().clamp(0.0, 255.0) as u8);
    let y_lift = if progress_01 > 0.01 && progress_01 < 0.99 { -1.5 } else { 0.0 };
    let base_pos = egui::pos2(x, baseline_y + y_lift);

    // 1. Always paint the muted un-sung base word
    p.text(base_pos, egui::Align2::LEFT_BOTTOM, text, font.clone(), dim_col);

    if progress_01 <= 0.005 {
        return;
    }

    let bright_col = Color32::from_white_alpha(((bright_alpha as f32) * fade_01).round().clamp(0.0, 255.0) as u8);
    let top_y = baseline_y - font_size * 1.25;
    let bot_y = baseline_y + font_size * 0.35;
    let cut_x = x + word_w * progress_01.clamp(0.0, 1.0);

    // 2. Clipped progressive bright white fill + soft diffused bloom halo
    let clip_rect = Rect::from_min_max(
        egui::pos2(x - 10.0, top_y - 8.0),
        egui::pos2(cut_x + 1.0, bot_y + 8.0),
    );
    let cp = p.with_clip_rect(clip_rect);
    if with_glow {
        let glow_a = (36.0 * fade_01).round().clamp(0.0, 255.0) as u8;
        let glow_col = Color32::from_white_alpha(glow_a);
        for &(ox, oy) in &[(-2.6, 0.0), (2.6, 0.0), (0.0, -2.6), (0.0, 2.6), (-1.6, -1.6), (1.6, 1.6)] {
            cp.text(
                egui::pos2(base_pos.x + ox, base_pos.y + oy),
                egui::Align2::LEFT_BOTTOM,
                text,
                font.clone(),
                glow_col,
            );
        }
        // Subtle sub-pixel bold reinforcement on active sung word
        cp.text(egui::pos2(base_pos.x + 0.8, base_pos.y), egui::Align2::LEFT_BOTTOM, text, font.clone(), bright_col);
    }
    cp.text(base_pos, egui::Align2::LEFT_BOTTOM, text, font.clone(), bright_col);

    // 3. Soft 8px feathered leading edge so the wipe glides like Android's horizontal gradient!
    if progress_01 > 0.02 && progress_01 < 0.98 {
        let feather_rect = Rect::from_min_max(
            egui::pos2(cut_x, top_y),
            egui::pos2((cut_x + 7.0).min(x + word_w + 1.0), bot_y),
        );
        let fp = p.with_clip_rect(feather_rect);
        let mid_a = (((bright_alpha as f32 * 0.55) + (dim_alpha as f32 * 0.45)) * fade_01).round().clamp(0.0, 255.0) as u8;
        fp.text(base_pos, egui::Align2::LEFT_BOTTOM, text, font.clone(), Color32::from_white_alpha(mid_a));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_fullscreen_lyrics_stage(
    ui: &mut Ui,
    lyrics: &SyncedLyrics,
    lyrics_loading: bool,
    position_ms: u64,
    lyrics_offset_ms: i32,
    romanize_cjk: bool,
    blur_unfocused: bool,
    scrolling_karaoke: bool,
    is_playing: bool,
    title: &str,
    artist: &str,
    palette: &AdaptivePalette,
    render_left_player: impl FnOnce(&mut Ui, egui::Rect),
) -> FullscreenLyricsActions {
    let mut actions = FullscreenLyricsActions::default();
    let full = ui.max_rect();
    let split_x = full.left() + full.width() * 0.45;
    let left_rect = egui::Rect::from_min_max(full.min, egui::pos2(split_x, full.bottom()));
    let right_rect = egui::Rect::from_min_max(
        egui::pos2(split_x + 24.0, full.top() + 56.0),
        egui::pos2(full.right() - 44.0, full.bottom() - 84.0),
    );

    // Left column: selected player hero face ONLY (Vinyl, Tape, Speaker, or Poster).
    let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect).layout(egui::Layout::top_down(egui::Align::Center)));
    render_left_player(&mut left_ui, left_rect);

    // Top-left Back control: exits full-screen lyrics mode (Esc also works).
    let back_rect = egui::Rect::from_min_size(egui::pos2(full.left() + 18.0, full.top() + 14.0), egui::vec2(110.0, 34.0));
    let mut back_ui = ui.new_child(egui::UiBuilder::new().max_rect(back_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if back_ui.add(egui::Button::new("← Back").corner_radius(CornerRadius::same(10))).on_hover_text("Exit See Lyrics (Esc)").clicked() {
        actions.exit_fullscreen = true;
    }

    // Top-right floating controls: [Mode] [-100ms] [Offset] [+100ms] [Lyrics settings] [Exit (Esc)]
    let effective_offset_ms = lyrics_offset_ms + lyrics.per_track_offset_ms;
    let offset_label = if effective_offset_ms == 0 {
        "0 ms".to_string()
    } else {
        format!("{:+} ms", effective_offset_ms)
    };
    let top_bar_rect = egui::Rect::from_min_size(egui::pos2(full.right() - 670.0, full.top() + 14.0), egui::vec2(652.0, 34.0));
    let mut top_ui = ui.new_child(egui::UiBuilder::new().max_rect(top_bar_rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
    top_ui.horizontal(|ui| {
        if ui.add(egui::Button::new("Exit (Esc)").corner_radius(CornerRadius::same(10))).clicked() {
            actions.exit_fullscreen = true;
        }
        if ui.add(egui::Button::new("Lyrics settings").corner_radius(CornerRadius::same(10))).clicked() {
            actions.open_lyrics_settings = true;
        }
        if ui.add(egui::Button::new("+100ms").corner_radius(CornerRadius::same(10))).on_hover_text("Advance lyrics by 100 ms for this track").clicked() {
            actions.offset_delta_ms = 100;
        }
        let off_col = if effective_offset_ms != 0 { palette.accent } else { Color32::from_white_alpha(210) };
        let off_btn = egui::Button::new(egui::RichText::new(&offset_label).strong().color(off_col))
            .fill(Color32::from_rgba_unmultiplied(18, 22, 32, 210))
            .stroke(Stroke::new(1.0, if effective_offset_ms != 0 { palette.accent.gamma_multiply(0.75) } else { Color32::from_white_alpha(45) }))
            .corner_radius(CornerRadius::same(10));
        if ui.add(off_btn).on_hover_text("Current lyrics sync offset — click to reset to 0 ms").clicked() {
            actions.reset_offset = true;
        }
        if ui.add(egui::Button::new("-100ms").corner_radius(CornerRadius::same(10))).on_hover_text("Delay lyrics by 100 ms for this track").clicked() {
            actions.offset_delta_ms = -100;
        }
        let mode_lbl = if scrolling_karaoke { "Karaoke Box" } else { "Android Scroll" };
        if ui.add(egui::Button::new(mode_lbl).corner_radius(CornerRadius::same(10))).on_hover_text("Switch between TV Karaoke Box (single verse) and Android Scrolling Karaoke").clicked() {
            actions.toggle_scrolling_mode = true;
        }
    });

    let p = ui.painter();
    let scale = (full.height() / 900.0).clamp(0.75, 1.85);
    let total_offset = lyrics_offset_ms as i64 + lyrics.per_track_offset_ms as i64;
    let adj_ms = (position_ms as i64 + total_offset).max(0) as u64;

    // Subtle track header at top-left of right pane
    p.text(
        egui::pos2(right_rect.left(), right_rect.top()),
        egui::Align2::LEFT_TOP,
        title,
        egui::FontId::proportional((18.0 * scale).clamp(14.0, 24.0)),
        Color32::from_white_alpha(190),
    );
    p.text(
        egui::pos2(right_rect.left(), right_rect.top() + (24.0 * scale).clamp(18.0, 32.0)),
        egui::Align2::LEFT_TOP,
        artist,
        egui::FontId::proportional((13.0 * scale).clamp(11.0, 17.0)),
        palette.accent_soft,
    );

    let subtitle_box = egui::Rect::from_min_max(
        egui::pos2(right_rect.left(), right_rect.top() + 56.0 * scale),
        right_rect.max,
    );

    if lyrics_loading {
        p.text(
            subtitle_box.center(),
            egui::Align2::CENTER_CENTER,
            "Fetching synced lyrics across providers...",
            egui::FontId::proportional(24.0 * scale),
            Color32::from_white_alpha(175),
        );
    } else if lyrics.source.contains("Instrumental") {
        p.text(
            subtitle_box.center(),
            egui::Align2::CENTER_CENTER,
            "Instrumental track",
            egui::FontId::proportional(28.0 * scale),
            Color32::from_white_alpha(165),
        );
    } else if lyrics.lines.is_empty() {
        let mut empty_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(subtitle_box)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        empty_ui.add_space(subtitle_box.height() * 0.36);
        empty_ui.label(
            egui::RichText::new("No synced lyrics available for this track")
                .size(24.0 * scale)
                .color(Color32::from_white_alpha(175)),
        );
        empty_ui.add_space(12.0);
        empty_ui.horizontal(|ui| {
            if ui.add(egui::Button::new("Choose provider").corner_radius(CornerRadius::same(10))).clicked() {
                actions.open_provider_picker = true;
            }
            if ui.add(egui::Button::new("Refetch lyrics").corner_radius(CornerRadius::same(10))).clicked() {
                actions.refetch_lyrics = true;
            }
        });
    } else if !lyrics.is_synced {
        p.text(
            subtitle_box.center(),
            egui::Align2::CENTER_CENTER,
            "Unsynced lyrics only — choose another provider below",
            egui::FontId::proportional(22.0 * scale),
            Color32::from_white_alpha(165),
        );
    } else if scrolling_karaoke {
        // =====================================================================
        // MODE B: ANDROID SCROLLING KARAOKE (7950.mp4 / image_535ec1.png)
        // Progressive left-to-right white word sweep + brief appearing/disappearing
        // second-voice background vocals ("Yeah, yeah")!
        // =====================================================================
        let active_idx = lyrics.active_line_index(position_ms, lyrics_offset_ms);
        let mut scroll_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(subtitle_box)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        let lead_sz = 34.0 * scale;
        let bg_sz = 23.0 * scale;
        let lead_font = egui::FontId::proportional(lead_sz);
        let bg_font = egui::FontId::proportional(bg_sz);
        let max_w = subtitle_box.width().max(220.0);

        egui::ScrollArea::vertical()
            .id_salt("android_karaoke_scroll_stage")
            .auto_shrink([false, false])
            .show(&mut scroll_ui, |ui| {
                ui.add_space(subtitle_box.height() * 0.22);
                for (idx, line) in lyrics.lines.iter().enumerate() {
                    let is_active = active_idx == Some(idx);
                    let is_past = active_idx.map(|a| idx < a).unwrap_or(false);
                    let (tokens, _, _) = lyrics.line_words_for_display(idx, position_ms, lyrics_offset_ms, romanize_cjk);
                    let space_w = ui.painter().layout_no_wrap(" ".into(), lead_font.clone(), Color32::WHITE).size().x * 1.1;

                    let mut rows: Vec<Vec<(String, f32, u64, u64)>> = vec![Vec::new()];
                    let mut rw = 0.0_f32;
                    for (wt, st, en) in tokens {
                        let ww = ui.painter().layout_no_wrap(wt.clone(), lead_font.clone(), Color32::WHITE).size().x;
                        if !rows.last().unwrap().is_empty() && rw + ww > max_w {
                            rows.push(Vec::new());
                            rw = 0.0;
                        }
                        rows.last_mut().unwrap().push((wt, ww, st, en));
                        rw += ww + space_w;
                    }
                    let line_h = lead_sz * 1.24;
                    let block_h = rows.len() as f32 * line_h;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(max_w, block_h), egui::Sense::click());
                    let lp = ui.painter();

                    let dim_a = if is_active {
                        105u8
                    } else if is_past {
                        if blur_unfocused { 56u8 } else { 88u8 }
                    } else if blur_unfocused {
                        52u8
                    } else {
                        84u8
                    };
                    for (ri, row) in rows.iter().enumerate() {
                        let mut x = rect.left();
                        let by = rect.top() + ri as f32 * line_h + lead_sz * 0.86;
                        for (wt, ww, st, en) in row {
                            let prog = if is_active {
                                if adj_ms <= *st {
                                    0.0
                                } else if adj_ms >= *en {
                                    1.0
                                } else {
                                    ((adj_ms - *st) as f32 / (en - st).max(1) as f32).clamp(0.0, 1.0)
                                }
                            } else {
                                0.0
                            };
                            paint_progressive_karaoke_word(
                                lp, x, by, wt, *ww, lead_sz, &lead_font, prog, 1.0, is_active, dim_a, 255,
                            );
                            x += *ww + space_w;
                        }
                    }
                    if is_active {
                        resp.scroll_to_me(Some(egui::Align::Center));
                    }
                    if resp.clicked() {
                        actions.seek_to_ms = Some(line.timestamp_ms);
                    }

                    // Appearing & disappearing second-voice background vocal ("Yeah, yeah")!
                    if let Some((bg_tokens, open_01, bg_now)) =
                        lyrics.active_background_cue(idx, position_ms, lyrics_offset_ms, romanize_cjk)
                    {
                        let bg_space = ui.painter().layout_no_wrap(" ".into(), bg_font.clone(), Color32::WHITE).size().x * 1.1;
                        let bg_h = (bg_sz * 1.32) * open_01;
                        let (bg_rect, _) = ui.allocate_exact_size(egui::vec2(max_w, bg_h.max(1.0)), egui::Sense::hover());
                        let bp = ui.painter();
                        let mut bx = bg_rect.left();
                        let rise_y = (1.0 - open_01) * 6.0 * scale;
                        let by = bg_rect.top() + bg_sz * 0.90 + rise_y;
                        for (bt, bst, ben) in &bg_tokens {
                            let bw = bp.layout_no_wrap(bt.clone(), bg_font.clone(), Color32::WHITE).size().x;
                            let bprog = if bg_now <= *bst {
                                0.0
                            } else if bg_now >= *ben {
                                1.0
                            } else {
                                ((bg_now - *bst) as f32 / (ben - bst).max(1) as f32).clamp(0.0, 1.0)
                            };
                            paint_progressive_karaoke_word(
                                bp, bx, by, bt, bw, bg_sz, &bg_font, bprog, open_01 * 0.78, false, 115, 240,
                            );
                            bx += bw + bg_space;
                        }
                    }

                    ui.add_space(16.0 * scale);
                }
                ui.add_space(subtitle_box.height() * 0.35);
            });
    } else if let Some((active_idx, tokens, active_w, fade)) =
        lyrics.active_subtitle_cue(position_ms, lyrics_offset_ms, romanize_cjk)
    {
        // =====================================================================
        // MODE A: TV KARAOKE BOX (Single Active Verse + Progressive White Fill
        // + Brief Appearing/Disappearing Second Voice "Yeah, yeah" underneath!)
        // =====================================================================
        let base_sz = 46.0 * scale;
        let active_sz = 60.0 * scale;
        let bg_sz = 30.0 * scale;
        let line_h = active_sz * 1.18;
        let base_font = egui::FontId::proportional(base_sz);
        let active_font = egui::FontId::proportional(active_sz);
        let bg_font = egui::FontId::proportional(bg_sz);
        let space_w = p.layout_no_wrap(" ".into(), base_font.clone(), Color32::WHITE).size().x * 1.18;
        let max_w = subtitle_box.width().max(200.0);

        struct KaraokeWord {
            text: String,
            width: f32,
            start_ms: u64,
            end_ms: u64,
            is_cur: bool,
            is_past: bool,
        }

        let mut rows: Vec<Vec<KaraokeWord>> = vec![Vec::new()];
        let mut row_w = 0.0_f32;
        for (wi, (w_txt, st, en)) in tokens.iter().enumerate() {
            let is_cur = active_w == Some(wi);
            let is_past = active_w.map(|a| wi < a).unwrap_or(false);
            let f_use = if is_cur { &active_font } else { &base_font };
            let ww = p.layout_no_wrap(w_txt.clone(), f_use.clone(), Color32::WHITE).size().x;
            if !rows.last().unwrap().is_empty() && row_w + ww > max_w {
                rows.push(Vec::new());
                row_w = 0.0;
            }
            rows.last_mut().unwrap().push(KaraokeWord {
                text: w_txt.clone(),
                width: ww,
                start_ms: *st,
                end_ms: *en,
                is_cur,
                is_past,
            });
            row_w += ww + space_w;
        }

        let bg_cue = lyrics.active_background_cue(active_idx, position_ms, lyrics_offset_ms, romanize_cjk);
        let bg_extra_h = bg_cue.as_ref().map(|(_, open, _)| bg_sz * 1.45 * open).unwrap_or(0.0);
        let total_h = rows.len() as f32 * line_h + bg_extra_h;
        let y0 = subtitle_box.center().y - total_h * 0.5;

        for (ri, row) in rows.iter().enumerate() {
            let mut x = subtitle_box.left();
            let baseline_y = y0 + ri as f32 * line_h + active_sz * 0.84;
            for kw in row {
                let (font_use, sz_use) = if kw.is_cur { (&active_font, active_sz) } else { (&base_font, base_sz) };
                let prog = if kw.is_past {
                    1.0
                } else if kw.is_cur {
                    if adj_ms <= kw.start_ms {
                        0.0
                    } else if adj_ms >= kw.end_ms {
                        1.0
                    } else {
                        ((adj_ms - kw.start_ms) as f32 / (kw.end_ms - kw.start_ms).max(1) as f32).clamp(0.0, 1.0)
                    }
                } else {
                    0.0
                };
                paint_progressive_karaoke_word(
                    p,
                    x,
                    baseline_y,
                    &kw.text,
                    kw.width,
                    sz_use,
                    font_use,
                    prog,
                    fade,
                    kw.is_cur || kw.is_past,
                    122,
                    if kw.is_cur { 255 } else { 236 },
                );
                x += kw.width + space_w;
            }
        }

        // Second-voice background vocal ("Yeah, yeah") briefly appears below lead, sweeps white, then vanishes!
        if let Some((bg_tokens, open_01, bg_now)) = bg_cue {
            let bg_space = p.layout_no_wrap(" ".into(), bg_font.clone(), Color32::WHITE).size().x * 1.12;
            let mut bx = subtitle_box.left();
            let rise_y = (1.0 - open_01) * 8.0 * scale;
            let by = y0 + rows.len() as f32 * line_h + bg_sz * 0.95 + rise_y;
            for (bt, bst, ben) in &bg_tokens {
                let bw = p.layout_no_wrap(bt.clone(), bg_font.clone(), Color32::WHITE).size().x;
                let bprog = if bg_now <= *bst {
                    0.0
                } else if bg_now >= *ben {
                    1.0
                } else {
                    ((bg_now - *bst) as f32 / (ben - bst).max(1) as f32).clamp(0.0, 1.0)
                };
                paint_progressive_karaoke_word(
                    p, bx, by, bt, bw, bg_sz, &bg_font, bprog, open_01 * fade * 0.78, false, 118, 242,
                );
                bx += bw + bg_space;
            }
        }
    } else {
        // Intro / instrumental interlude between cues: subtle centered waiting dots
        let pulse = ((position_ms as f32 / 420.0).sin() * 0.30 + 0.55).clamp(0.25, 0.85);
        p.text(
            subtitle_box.center(),
            egui::Align2::CENTER_CENTER,
            "•  •  •",
            egui::FontId::proportional(34.0 * scale),
            Color32::from_white_alpha((190.0 * pulse) as u8),
        );
    }

    // Bottom bar: clickable `Lyrics by <Provider>` footer (opens Choose lyrics provider modal!) + transport
    let prov_text = if lyrics.source.trim().is_empty() {
        "Choose lyrics provider".to_string()
    } else {
        format!("Lyrics by {}", lyrics.source)
    };
    let footer_rect = egui::Rect::from_center_size(
        egui::pos2(split_x + right_rect.width() * 0.5, full.bottom() - 62.0),
        egui::vec2(right_rect.width().min(420.0), 24.0),
    );
    let mut f_ui = ui.new_child(egui::UiBuilder::new().max_rect(footer_rect).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
    if f_ui
        .add(
            egui::Button::new(egui::RichText::new(&prov_text).size(12.5).underline().color(Color32::from_white_alpha(190)))
                .fill(Color32::TRANSPARENT),
        )
        .on_hover_text("Choose lyrics provider (YouLyPlus, lrc.red, BetterLyrics, NetEase, QQ Music, Deezer, KuGou, LRCLIB...)")
        .clicked()
    {
        actions.open_provider_picker = true;
    }

    let ctrl_rect = egui::Rect::from_center_size(
        egui::pos2(split_x + right_rect.width() * 0.5, full.bottom() - 28.0),
        egui::vec2(260.0, 32.0),
    );
    let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(ctrl_rect).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
    c_ui.horizontal(|ui| {
        if ui.button("⏮").clicked() { actions.prev_track = true; }
        if ui.button(if is_playing { "⏸" } else { "▶" }).clicked() { actions.toggle_play = true; }
        if ui.button("⏭").clicked() { actions.next_track = true; }
    });

    actions
}

#[derive(Debug, Default)]
pub struct ProviderPickerActions {
    pub select_provider: Option<crate::lyrics::LyricsProviderId>,
    pub fetch_provider: Option<crate::lyrics::LyricsProviderId>,
}

/// Interactive Android-parity "Choose lyrics provider" modal (`image_5356df.png` / `image_5356e2.png`).
pub fn show_lyrics_provider_picker_modal(
    ctx: &egui::Context,
    open: &mut bool,
    active_provider: Option<crate::lyrics::LyricsProviderId>,
    providers: &[crate::lyrics::ProviderFetchEntry],
    palette: &AdaptivePalette,
) -> ProviderPickerActions {
    use crate::lyrics::ProviderFetchStatus;
    let mut acts = ProviderPickerActions::default();
    if !*open {
        return acts;
    }
    egui::Window::new("Choose lyrics provider")
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 18, Margin::same(16), |ui| {
                ui.set_min_width(380.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Choose lyrics provider").size(16.5).strong().color(Color32::WHITE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Close").clicked() {
                            *open = false;
                        }
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for entry in providers {
                        let is_current = active_provider == Some(entry.id);
                        let (glyph, sub, clickable) = match entry.status {
                            ProviderFetchStatus::Found if is_current => ("✓", "Current provider", false),
                            ProviderFetchStatus::Found => ("✓", "Lyrics found · Tap to use", true),
                            ProviderFetchStatus::NotFound => ("×", "Lyrics not found · Tap to retry", true),
                            ProviderFetchStatus::TapToFetch => ("🔍", "Tap to fetch", true),
                            ProviderFetchStatus::Fetching => ("…", "Fetching...", false),
                        };
                        let bg = if is_current {
                            palette.accent.gamma_multiply(0.22)
                        } else {
                            Color32::from_rgba_unmultiplied(30, 34, 46, 175)
                        };
                        let stroke = if is_current {
                            Stroke::new(1.2, palette.accent)
                        } else {
                            Stroke::new(1.0, Color32::from_white_alpha(24))
                        };
                        let frame_resp = egui::Frame::new()
                            .fill(bg)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_min_width(344.0);
                                ui.horizontal(|ui| {
                                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                                    ui.painter().circle_filled(ic_r.center(), 14.0, Color32::from_white_alpha(24));
                                    ui.painter().text(
                                        ic_r.center(),
                                        egui::Align2::CENTER_CENTER,
                                        glyph,
                                        egui::FontId::proportional(13.0),
                                        if entry.status == ProviderFetchStatus::Found { Color32::WHITE } else { Color32::from_white_alpha(175) },
                                    );
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        let word_tag = if entry.id.is_word_synced_capable() { " · Word-synced" } else { "" };
                                        ui.label(egui::RichText::new(format!("{}{word_tag}", entry.id.label())).size(13.5).strong().color(Color32::WHITE));
                                        ui.label(egui::RichText::new(sub).size(11.5).color(if is_current { palette.accent } else { Color32::from_white_alpha(155) }));
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if clickable && frame_resp.clicked() {
                            if entry.status == ProviderFetchStatus::Found && entry.lyrics.is_some() {
                                acts.select_provider = Some(entry.id);
                                *open = false;
                            } else {
                                acts.fetch_provider = Some(entry.id);
                            }
                        }
                        ui.add_space(6.0);
                    }
                });
            });
        });
    acts
}

#[derive(Debug, Default)]
pub struct LyricsSettingsActions {
    pub offset_delta_ms: i32,
    pub reset_offset: bool,
    pub config_changed: bool,
    pub refetch_lyrics: bool,
    pub open_provider_picker: bool,
}

pub fn show_lyrics_settings_modal(
    ctx: &egui::Context,
    open: &mut bool,
    lyrics_offset_ms: i32,
    romanize_cjk: &mut bool,
    blur_unfocused: &mut bool,
    scrolling_karaoke: &mut bool,
    palette: &AdaptivePalette,
) -> LyricsSettingsActions {
    let mut acts = LyricsSettingsActions::default();
    if !*open {
        return acts;
    }
    egui::Window::new("Lyrics settings")
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 18, Margin::same(18), |ui| {
                ui.set_min_width(350.0);
                ui.label(egui::RichText::new("Lyrics settings").size(16.0).strong().color(palette.accent));
                ui.add_space(10.0);
                ui.label(format!("Timing offset: {:+} ms", lyrics_offset_ms));
                ui.horizontal(|ui| {
                    if ui.small_button("-250 ms").clicked() { acts.offset_delta_ms = -250; }
                    if ui.small_button("-50 ms").clicked() { acts.offset_delta_ms = -50; }
                    if ui.small_button("+50 ms").clicked() { acts.offset_delta_ms = 50; }
                    if ui.small_button("+250 ms").clicked() { acts.offset_delta_ms = 250; }
                    if ui.small_button("Reset").clicked() { acts.reset_offset = true; }
                });
                ui.add_space(10.0);
                if ui.checkbox(scrolling_karaoke, "Android Scrolling Karaoke view (off = TV Karaoke Box)").changed() {
                    acts.config_changed = true;
                }
                if ui.checkbox(romanize_cjk, "Romanize Japanese / Korean / CJK lyrics (Romaji & Romaja)").changed() {
                    acts.config_changed = true;
                }
                if ui.checkbox(blur_unfocused, "Blur & dim unfocused lines").changed() {
                    acts.config_changed = true;
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Choose provider").clicked() {
                        acts.open_provider_picker = true;
                        *open = false;
                    }
                    if ui.button("Refetch lyrics").clicked() { acts.refetch_lyrics = true; }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() { *open = false; }
                    });
                });
            });
        });
    acts
}
