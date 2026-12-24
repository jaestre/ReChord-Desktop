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
    pub offset_delta_ms: i32,
    pub refetch_lyrics: bool,
    pub toggle_play: bool,
    pub prev_track: bool,
    pub next_track: bool,
    pub seek_to_ms: Option<u64>,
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
    let right_rect = egui::Rect::from_min_max(egui::pos2(split_x + 24.0, full.top() + 56.0), egui::pos2(full.right() - 44.0, full.bottom() - 84.0));

    // Left column: selected player hero face ONLY (Vinyl, Tape, Speaker, or Poster).
    let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect).layout(egui::Layout::top_down(egui::Align::Center)));
    render_left_player(&mut left_ui, left_rect);

    // Top-left Back control: exits full-screen lyrics mode (Esc also works).
    let back_rect = egui::Rect::from_min_size(egui::pos2(full.left() + 18.0, full.top() + 14.0), egui::vec2(110.0, 34.0));
    let mut back_ui = ui.new_child(egui::UiBuilder::new().max_rect(back_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if back_ui.add(egui::Button::new("← Back").corner_radius(CornerRadius::same(10))).on_hover_text("Exit See Lyrics (Esc)").clicked() {
        actions.exit_fullscreen = true;
    }

    // Top-right floating controls: Quick sync nudge (-100/+100ms) + Lyrics settings + Exit (Esc)
    let top_bar_rect = egui::Rect::from_min_size(egui::pos2(full.right() - 440.0, full.top() + 14.0), egui::vec2(422.0, 34.0));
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
        if ui.add(egui::Button::new("-100ms").corner_radius(CornerRadius::same(10))).on_hover_text("Delay lyrics by 100 ms for this track").clicked() {
            actions.offset_delta_ms = -100;
        }
    });

    // Right column: TV-style Karaoke Box Live Subtitles (shows ONLY the currently active
    // verse/cue in giant display typography, with the currently sung word enlarged, boldened,
    // and softly glowing in pure white — zero scrolling slideshow list and zero grey boxes!).
    let p = ui.painter();
    let scale = (full.height() / 900.0).clamp(0.75, 1.85);
    let base_sz = 46.0 * scale;
    let active_sz = 64.0 * scale;
    let line_h = active_sz * 1.18;

    // Subtle track header at top-left of right pane (non-intrusive)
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
            "Fetching synced lyrics...",
            egui::FontId::proportional(26.0 * scale),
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
        empty_ui.add_space(subtitle_box.height() * 0.38);
        empty_ui.label(
            egui::RichText::new("No synced lyrics available for this track")
                .size(24.0 * scale)
                .color(Color32::from_white_alpha(175)),
        );
        empty_ui.add_space(12.0);
        if empty_ui.add(egui::Button::new("Refetch lyrics").corner_radius(CornerRadius::same(10))).clicked() {
            actions.refetch_lyrics = true;
        }
    } else if !lyrics.is_synced {
        p.text(
            subtitle_box.center(),
            egui::Align2::CENTER_CENTER,
            "Unsynced lyrics only — open side drawer to read",
            egui::FontId::proportional(22.0 * scale),
            Color32::from_white_alpha(165),
        );
    } else if let Some((_idx, tokens, active_w, fade)) =
        lyrics.active_subtitle_cue(position_ms, lyrics_offset_ms, romanize_cjk)
    {
        let base_font = egui::FontId::proportional(base_sz);
        let active_font = egui::FontId::proportional(active_sz);
        let space_w = p.layout_no_wrap(" ".into(), base_font.clone(), Color32::WHITE).size().x * 1.18;
        let max_w = subtitle_box.width().max(200.0);

        struct KaraokeWord {
            text: String,
            width: f32,
            is_cur: bool,
            is_past: bool,
        }

        let mut rows: Vec<Vec<KaraokeWord>> = vec![Vec::new()];
        let mut row_w = 0.0_f32;
        for (wi, (w_txt, _, _)) in tokens.iter().enumerate() {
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
                is_cur,
                is_past,
            });
            row_w += ww + space_w;
        }

        let total_h = rows.len() as f32 * line_h;
        let y0 = subtitle_box.center().y - total_h * 0.5;
        for (ri, row) in rows.iter().enumerate() {
            let mut x = subtitle_box.left();
            let baseline_y = y0 + ri as f32 * line_h + active_sz * 0.84;
            for kw in row {
                let alpha = if kw.is_cur {
                    (255.0 * fade) as u8
                } else if kw.is_past {
                    (230.0 * fade) as u8
                } else {
                    (148.0 * fade) as u8
                };
                if kw.is_cur {
                    // Soft diffused multi-pass white luminescence + enlarged boldened word (zero grey boxes!)
                    let glow_col = Color32::from_white_alpha((34.0 * fade) as u8);
                    for &(ox, oy) in &[(-2.8, 0.0), (2.8, 0.0), (0.0, -2.8), (0.0, 2.8), (-1.8, -1.8), (1.8, 1.8)] {
                        p.text(
                            egui::pos2(x + ox, baseline_y + oy),
                            egui::Align2::LEFT_BOTTOM,
                            &kw.text,
                            active_font.clone(),
                            glow_col,
                        );
                    }
                    let bold_col = Color32::from_white_alpha(alpha);
                    p.text(egui::pos2(x + 1.0, baseline_y), egui::Align2::LEFT_BOTTOM, &kw.text, active_font.clone(), bold_col);
                    p.text(egui::pos2(x, baseline_y), egui::Align2::LEFT_BOTTOM, &kw.text, active_font.clone(), bold_col);
                } else {
                    p.text(
                        egui::pos2(x, baseline_y),
                        egui::Align2::LEFT_BOTTOM,
                        &kw.text,
                        base_font.clone(),
                        Color32::from_white_alpha(alpha),
                    );
                }
                x += kw.width + space_w;
            }
        }
    } else {
        // Intro / instrumental interlude between cues: subtle centered waiting dots (no premature lyrics!)
        let pulse = ((position_ms as f32 / 420.0).sin() * 0.30 + 0.55).clamp(0.25, 0.85);
        p.text(
            subtitle_box.center(),
            egui::Align2::CENTER_CENTER,
            "•  •  •",
            egui::FontId::proportional(34.0 * scale),
            Color32::from_white_alpha((190.0 * pulse) as u8),
        );
    }
    let _ = blur_unfocused;

    // Minimal bottom transport strip
    let ctrl_rect = egui::Rect::from_center_size(egui::pos2(split_x + right_rect.width() * 0.5, full.bottom() - 36.0), egui::vec2(260.0, 38.0));
    let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(ctrl_rect).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
    c_ui.horizontal(|ui| {
        if ui.button("⏮").clicked() { actions.prev_track = true; }
        if ui.button(if is_playing { "⏸" } else { "▶" }).clicked() { actions.toggle_play = true; }
        if ui.button("⏭").clicked() { actions.next_track = true; }
    });

    actions
}

#[derive(Debug, Default)]
pub struct LyricsSettingsActions {
    pub offset_delta_ms: i32,
    pub reset_offset: bool,
    pub config_changed: bool,
    pub refetch_lyrics: bool,
}

pub fn show_lyrics_settings_modal(
    ctx: &egui::Context,
    open: &mut bool,
    lyrics_offset_ms: i32,
    romanize_cjk: &mut bool,
    blur_unfocused: &mut bool,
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
                ui.set_min_width(340.0);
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
                if ui.checkbox(romanize_cjk, "Romanize Japanese / Korean / CJK lyrics (Romaji & Romaja)").changed() {
                    acts.config_changed = true;
                }
                if ui.checkbox(blur_unfocused, "Blur & dim unfocused lines").changed() {
                    acts.config_changed = true;
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Refetch lyrics").clicked() { acts.refetch_lyrics = true; }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() { *open = false; }
                    });
                });
            });
        });
    acts
}
