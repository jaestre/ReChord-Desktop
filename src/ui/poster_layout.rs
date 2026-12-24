use egui::{
    Align2, Color32, CornerRadius, FontId, Image, Pos2, Rect, Sense, Stroke, TextureId, Ui, Vec2,
};

use crate::audio::player_controller::RepeatMode;
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::glass_shell::truncate_to_width;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::now_playing_layout::compute_now_playing_metrics;
use crate::ui::theme::{paint_vertical_backdrop, AdaptivePalette};
use crate::ui::vinyl_now_playing::{NowPlayingActions, TrackDisplayMeta};

pub fn show_poster_now_playing(
    ui: &mut Ui,
    palette: &AdaptivePalette,
    meta: &TrackDisplayMeta<'_>,
    snap: &PipelineSnapshot,
    cover_tex: Option<TextureId>,
    time_secs: f32,
    badges: &HiResBadges,
) -> NowPlayingActions {
    let mut actions = NowPlayingActions::default();

    // Header-safe canvas: starts strictly below `page_header` (Classic) or `mobile_header` (Mobile)
    // so the Poster artwork can never cover or crowd the Search bar!
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let canvas = ui.available_rect_before_wrap();
    if !crate::ui::glass_shell::is_glass_enabled(ui.ctx()) {
        let (top_c, bot_c) = if theme_t.is_light {
            (theme_t.surface_card, theme_t.canvas)
        } else {
            (palette.bg_top, palette.bg_bottom)
        };
        paint_vertical_backdrop(ui.painter(), canvas, top_c, bot_c);
    }

    let m = compute_now_playing_metrics(canvas, meta.full_disc_mode);
    let s = m.s;
    let cx = canvas.center().x;
    let art_rect = m.poster_art_rect;
    let art_side = art_rect.width();
    let max_text_w = (canvas.width() - m.pad_x * 2.0).max(240.0);
    let painter = ui.painter().clone();

    let art_cr = CornerRadius::same((22.0 * s).round().clamp(14.0, 44.0) as u8);
    if let Some(tex) = cover_tex {
        ui.put(
            art_rect,
            Image::new((tex, Vec2::splat(art_side))).corner_radius(art_cr),
        );
    } else {
        painter.rect_filled(art_rect, art_cr, theme_t.surface_card);
        let ph_font = FontId::proportional(24.0 * s);
        let ph_title = truncate_to_width(&painter, meta.title, ph_font.clone(), art_side * 0.86);
        painter.text(
            art_rect.center(),
            Align2::CENTER_CENTER,
            ph_title,
            ph_font,
            theme_t.text_primary,
        );
    }

    if snap.is_dsd() || snap.is_hi_res() {
        let stamp_side = 42.0 * s;
        let inset = 10.0 * s;
        let stamp = Rect::from_min_size(
            Pos2::new(art_rect.right() - stamp_side - inset, art_rect.bottom() - stamp_side - inset),
            Vec2::splat(stamp_side),
        );
        if snap.is_dsd() {
            badges.put_dsd_at(ui, stamp);
        } else {
            badges.put_audio_at(ui, stamp);
        }
    }

    let pill_y = art_rect.bottom() + 20.0 * s;
    let pill_rect = Rect::from_center_size(Pos2::new(cx, pill_y), Vec2::new(96.0 * s, 23.0 * s));
    if ui
        .interact(pill_rect, ui.id().with("bitxact_pill"), Sense::click())
        .clicked()
    {
        actions.open_audio_pipeline = true;
    }
    let pill_cr = CornerRadius::same((8.0 * s).round().clamp(6.0, 18.0) as u8);
    painter.rect_filled(pill_rect, pill_cr, theme_t.control_fill);
    painter.rect_stroke(pill_rect, pill_cr, Stroke::new(1.0, theme_t.border), egui::StrokeKind::Inside);
    painter.text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        if snap.is_strict_bit_perfect() {
            "bitXact"
        } else if snap.is_bit_perfect_transport_with_peq() {
            "bitXact PEQ"
        } else {
            "Direct"
        },
        FontId::proportional(11.5 * s),
        theme_t.text_primary,
    );

    let title_font = FontId::proportional(22.5 * s);
    let title_str = truncate_to_width(&painter, meta.title, title_font.clone(), max_text_w);
    painter.text(
        Pos2::new(cx, art_rect.bottom() + 38.0 * s),
        Align2::CENTER_TOP,
        title_str,
        title_font,
        theme_t.text_primary,
    );

    let sub_font = FontId::proportional(14.0 * s);
    let sub_raw = format!("{} \u{00b7} {}", meta.artist, meta.album);
    let sub_str = truncate_to_width(&painter, &sub_raw, sub_font.clone(), max_text_w);
    painter.text(
        Pos2::new(cx, art_rect.bottom() + 66.0 * s),
        Align2::CENTER_TOP,
        sub_str,
        sub_font,
        theme_t.text_secondary,
    );

    let spec_y = art_rect.bottom() + 95.0 * s;
    let spec_rect = Rect::from_center_size(Pos2::new(cx, spec_y), Vec2::new(m.poster_scrub_w, 24.0 * s));
    if ui
        .interact(spec_rect, ui.id().with("poster_spec_line"), Sense::click())
        .on_hover_text("Open Audio Pipeline Verifier")
        .clicked()
    {
        actions.open_audio_pipeline = true;
    }
    let dot_col = if snap.is_strict_bit_perfect() {
        Color32::from_rgb(86, 156, 255)
    } else if snap.peq_active {
        Color32::from_rgb(46, 194, 138)
    } else {
        Color32::from_rgb(230, 152, 44)
    };
    let tier_prefix = if snap.is_hi_res() {
        String::new()
    } else {
        format!("{} ", snap.quality_tier_label())
    };
    let spec_text = format!(
        "{tier_prefix}{} \u{00b7} {}/{:.1} kHz \u{00b7} {} kbps \u{00b7} {}",
        snap.container_format,
        snap.output_valid_bits,
        snap.output_sample_rate as f32 / 1000.0,
        if snap.compressed_bitrate_kbps > 0 {
            snap.compressed_bitrate_kbps
        } else {
            snap.pcm_data_rate_kbps()
        },
        snap.backend.short_mode_tag()
    );
    painter.text(
        Pos2::new(cx, spec_y),
        Align2::CENTER_CENTER,
        spec_text,
        FontId::proportional(12.5 * s),
        dot_col,
    );

    let scrub_y = art_rect.bottom() + 128.0 * s;
    let scrub_half_w = m.poster_scrub_w * 0.5;
    let scrub_rect = Rect::from_min_max(
        Pos2::new(cx - scrub_half_w, scrub_y - 10.0 * s),
        Pos2::new(cx + scrub_half_w, scrub_y + 10.0 * s),
    );
    let scrub_resp = ui.interact(
        scrub_rect,
        ui.id().with("poster_scrub"),
        Sense::click_and_drag(),
    );
    let knob_x = scrub_rect.left() + scrub_rect.width() * meta.progress_01.clamp(0.0, 1.0);
    painter.line_segment(
        [Pos2::new(knob_x, scrub_y), Pos2::new(scrub_rect.right(), scrub_y)],
        Stroke::new(3.0 * s, theme_t.track_bg),
    );
    let wave_steps = 48;
    let mut wave_pts = Vec::with_capacity(wave_steps + 1);
    for i in 0..=wave_steps {
        let t = i as f32 / wave_steps as f32;
        let x = scrub_rect.left() + (knob_x - scrub_rect.left()) * t;
        let amp = (if meta.is_playing { 3.2 } else { 0.8 }) * s;
        let y = scrub_y + (t * 8.0 - time_secs * 3.0).sin() * amp;
        wave_pts.push(Pos2::new(x, y));
    }
    painter.add(egui::Shape::line(wave_pts, Stroke::new(3.2 * s, palette.accent)));
    painter.circle_filled(Pos2::new(knob_x, scrub_y), 6.0 * s, theme_t.text_primary);
    painter.circle_stroke(
        Pos2::new(knob_x, scrub_y),
        6.0 * s,
        Stroke::new(2.0 * s, palette.accent),
    );

    if (scrub_resp.clicked() || scrub_resp.dragged())
        && scrub_resp.interact_pointer_pos().is_some()
    {
        let px = scrub_resp.interact_pointer_pos().unwrap().x;
        actions.seek_changed =
            Some(((px - scrub_rect.left()) / scrub_rect.width()).clamp(0.0, 1.0));
    }

    painter.text(
        Pos2::new(scrub_rect.left(), scrub_y + 14.0 * s),
        Align2::LEFT_TOP,
        meta.elapsed_str,
        FontId::proportional(11.5 * s),
        palette.accent,
    );
    painter.text(
        Pos2::new(scrub_rect.right(), scrub_y + 14.0 * s),
        Align2::RIGHT_TOP,
        meta.duration_str,
        FontId::proportional(11.5 * s),
        theme_t.text_muted,
    );

    let sec_y = art_rect.bottom() + 176.0 * s;
    let repeat_icon = IconKind::from_repeat_mode(meta.repeat_mode);
    let sec_icons = [
        (IconKind::LyricsBubble, "See Lyrics", false),
        (IconKind::QueueList, "Toggle Play Queue", false),
        (IconKind::ShareArrow, "Share", false),
        (IconKind::SlidersEq, "Parametric EQ (Peace GUI)", snap.peq_active),
        (IconKind::Shuffle, "Toggle Shuffle", meta.shuffle),
        (repeat_icon, meta.repeat_mode.label(), meta.repeat_mode != RepeatMode::Off),
        (IconKind::Headphones, "Audio Output & USB DAC", snap.is_external_usb_dac),
        (IconKind::MoreDots, "More Options", false),
    ];
    let step_x = 60.0 * s;
    let start_x = cx - step_x * ((sec_icons.len() as f32 - 1.0) * 0.5);
    for (i, (icon, tip, active)) in sec_icons.iter().enumerate() {
        let pos = Pos2::new(start_x + i as f32 * step_x, sec_y);
        let r = Rect::from_center_size(pos, Vec2::splat(38.0 * s));
        let resp = ui
            .interact(r, ui.id().with(("poster_sec", i)), Sense::click())
            .on_hover_text(*tip);
        crate::ui::glass_shell::paint_glass_circle(
            &painter,
            pos,
            19.0 * s,
            *active,
            resp.hovered(),
            palette.accent,
        );
        let ic_col = if *active {
            palette.accent
        } else if resp.hovered() {
            theme_t.text_primary
        } else {
            theme_t.text_secondary
        };
        draw_icon(&painter, *icon, pos, 11.5 * s, ic_col);
        if resp.clicked() {
            match i {
                0 => actions.toggle_lyrics_drawer = true,
                1 => actions.toggle_queue_drawer = true,
                2 => actions.share_snippet = true,
                3 => actions.open_peq = true,
                4 => actions.toggle_shuffle = true,
                5 => actions.cycle_repeat = true,
                6 => actions.open_audio_output = true,
                7 => {
                    actions.open_overflow_menu = true;
                    actions.overflow_anchor = Some(r.right_top());
                }
                _ => {}
            }
        }
    }

    let trans_y = art_rect.bottom() + 234.0 * s;
    let trans_x = [-130.0_f32, -70.0, 0.0, 70.0, 130.0];
    for (i, dx) in trans_x.iter().enumerate() {
        let pos = Pos2::new(cx + dx * s, trans_y);
        let diam = (if i == 2 { 64.0 } else { 40.0 }) * s;
        let r = Rect::from_center_size(pos, Vec2::splat(diam));
        let resp = ui.interact(r, ui.id().with(("poster_trans", i)), Sense::click());
        if i == 2 {
            painter.circle_filled(pos, 32.0 * s, theme_t.text_primary);
            draw_icon(
                &painter,
                if meta.is_playing {
                    IconKind::Pause
                } else {
                    IconKind::Play
                },
                pos,
                16.0 * s,
                theme_t.canvas,
            );
        } else {
            let icon = match i {
                0 => IconKind::LayoutSwitch,
                1 => IconKind::PrevTrack,
                3 => IconKind::NextTrack,
                _ => {
                    if meta.is_liked {
                        IconKind::HeartFilled
                    } else {
                        IconKind::HeartOutline
                    }
                }
            };
            let fg = if i == 4 && meta.is_liked {
                palette.accent
            } else if resp.hovered() {
                theme_t.text_primary
            } else {
                theme_t.text_secondary
            };
            draw_icon(&painter, icon, pos, 13.0 * s, fg);
        }
        if resp.clicked() {
            match i {
                0 => {}
                1 => actions.prev_track = true,
                2 => actions.toggle_play = true,
                3 => actions.next_track = true,
                4 => actions.toggle_like = true,
                _ => {}
            }
        }
        if i == 0 {
            let popup_id = ui.id().with("poster_layout_menu");
            if let Some(lay) = crate::ui::layout_menu(
                ui,
                popup_id,
                &resp,
                crate::ui::PlayerLayout::Poster,
                palette.button_fill,
                palette.accent,
            ) {
                actions.set_layout = Some(lay);
            }
        }
    }

    // Integrated 52-column EQ dot visualizer anchored right beneath transport controls
    // (eliminating the massive empty gap that previously opened on 1440p and 4K screens!)
    let eq_y = art_rect.bottom() + 278.0 * s;
    let cols = 52;
    let eq_left = cx - scrub_half_w + 8.0 * s;
    let eq_span = (m.poster_scrub_w - 16.0 * s).max(120.0);
    let eq_step = eq_span / cols as f32;
    for c in 0..cols {
        let f = c as f32 / cols as f32;
        let x = eq_left + c as f32 * eq_step;
        let energy = if meta.is_playing {
            ((time_secs * 5.2 + c as f32 * 0.45).sin().abs() * (1.0 - f * 0.55) * 3.0) as i32
        } else {
            0
        };
        let dot_col = Color32::from_rgb(
            (72.0 + f * 180.0) as u8,
            (190.0 - (f - 0.45).abs() * 110.0) as u8,
            (245.0 - f * 185.0) as u8,
        );
        for row in 0..=energy.min(2) {
            painter.circle_filled(Pos2::new(x, eq_y - row as f32 * 5.0 * s), 2.1 * s, dot_col);
        }
    }

    actions
}
