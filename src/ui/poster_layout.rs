use egui::{
    Align2, Color32, CornerRadius, FontId, Image, Pos2, Rect, Sense, Stroke, TextureId, Ui, Vec2,
};

use crate::audio::player_controller::RepeatMode;
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::icons::{draw_icon, IconKind};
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
    let full_rect = ui.max_rect();
    if !crate::ui::glass_shell::is_glass_enabled(ui.ctx()) {
        paint_vertical_backdrop(ui.painter(), full_rect, palette.bg_top, palette.bg_bottom);
    }

    let stage_w = (full_rect.width() * 0.85).clamp(460.0, 680.0);
    let stage = Rect::from_center_size(full_rect.center(), Vec2::new(stage_w, full_rect.height()));
    let painter = ui.painter().clone();

    let art_side = (stage.width() - 60.0).min(stage.height() * 0.48).clamp(180.0, 480.0);
    let art_rect = Rect::from_center_size(
        Pos2::new(stage.center().x, stage.top() + 26.0 + art_side * 0.5),
        Vec2::splat(art_side),
    );

    if let Some(tex) = cover_tex {
        ui.put(
            art_rect,
            Image::new((tex, Vec2::splat(art_side))).corner_radius(CornerRadius::same(22)),
        );
    } else {
        painter.rect_filled(
            art_rect,
            CornerRadius::same(22),
            Color32::from_rgb(232, 186, 192),
        );
        painter.text(
            art_rect.center(),
            Align2::CENTER_CENTER,
            meta.title,
            FontId::proportional(24.0),
            Color32::from_rgb(30, 26, 28),
        );
    }

    if snap.is_hi_res() {
        let stamp = Rect::from_min_size(
            Pos2::new(art_rect.right() - 52.0, art_rect.bottom() - 52.0),
            Vec2::splat(42.0),
        );
        badges.put_audio_at(ui, stamp);
    }

    let pill_y = art_rect.bottom() + 24.0;
    let pill_rect =
        Rect::from_center_size(Pos2::new(stage.center().x, pill_y), Vec2::new(92.0, 22.0));
    if ui
        .interact(pill_rect, ui.id().with("bitxact_pill"), Sense::click())
        .clicked()
    {
        actions.open_audio_pipeline = true;
    }
    painter.rect_filled(pill_rect, CornerRadius::same(8), Color32::from_white_alpha(26));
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
        FontId::proportional(11.5),
        Color32::from_gray(235),
    );

    painter.text(
        Pos2::new(stage.center().x, pill_y + 22.0),
        Align2::CENTER_TOP,
        meta.title,
        FontId::proportional(22.0),
        Color32::WHITE,
    );
    painter.text(
        Pos2::new(stage.center().x, pill_y + 50.0),
        Align2::CENTER_TOP,
        format!("{} · {}", meta.artist, meta.album),
        FontId::proportional(14.0),
        Color32::from_gray(190),
    );

    let spec_y = pill_y + 80.0;
    let spec_rect = Rect::from_center_size(
        Pos2::new(stage.center().x, spec_y),
        Vec2::new(stage.width() - 32.0, 24.0),
    );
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
        Color32::from_rgb(108, 222, 168)
    } else {
        Color32::from_rgb(245, 178, 72)
    };
    // DO NOT repeat "Hi-Res Lossless" text when the Hi-Res AUDIO logo is already shown (v0.094 rule).
    let tier_prefix = if snap.is_hi_res() { String::new() } else { format!("{} ", snap.quality_tier_label()) };
    let spec_text = format!("{tier_prefix}{} \u{00b7} {}/{:.1} kHz \u{00b7} {} kbps \u{00b7} {}", snap.container_format, snap.output_valid_bits, snap.output_sample_rate as f32 / 1000.0, if snap.compressed_bitrate_kbps > 0 { snap.compressed_bitrate_kbps } else { snap.pcm_data_rate_kbps() }, snap.backend.short_mode_tag());
    painter.text(
        Pos2::new(stage.center().x, spec_y),
        Align2::CENTER_CENTER,
        spec_text,
        FontId::proportional(12.5),
        dot_col,
    );

    let scrub_y = spec_y + 38.0;
    let scrub_rect = Rect::from_min_max(
        Pos2::new(stage.left() + 26.0, scrub_y - 10.0),
        Pos2::new(stage.right() - 26.0, scrub_y + 10.0),
    );
    let scrub_resp = ui.interact(
        scrub_rect,
        ui.id().with("poster_scrub"),
        Sense::click_and_drag(),
    );
    let knob_x = scrub_rect.left() + scrub_rect.width() * meta.progress_01.clamp(0.0, 1.0);
    painter.line_segment(
        [Pos2::new(knob_x, scrub_y), Pos2::new(scrub_rect.right(), scrub_y)],
        Stroke::new(3.0, Color32::from_white_alpha(38)),
    );
    let wave_steps = 48;
    let mut wave_pts = Vec::with_capacity(wave_steps + 1);
    for i in 0..=wave_steps {
        let t = i as f32 / wave_steps as f32;
        let x = scrub_rect.left() + (knob_x - scrub_rect.left()) * t;
        let amp = if meta.is_playing { 3.2 } else { 0.8 };
        let y = scrub_y + (t * 8.0 - time_secs * 3.0).sin() * amp;
        wave_pts.push(Pos2::new(x, y));
    }
    painter.add(egui::Shape::line(wave_pts, Stroke::new(3.2, palette.accent)));
    painter.circle_filled(Pos2::new(knob_x, scrub_y), 6.0, Color32::WHITE);
    painter.circle_stroke(
        Pos2::new(knob_x, scrub_y),
        6.0,
        Stroke::new(2.0, palette.accent),
    );

    if (scrub_resp.clicked() || scrub_resp.dragged())
        && scrub_resp.interact_pointer_pos().is_some()
    {
        let px = scrub_resp.interact_pointer_pos().unwrap().x;
        actions.seek_changed =
            Some(((px - scrub_rect.left()) / scrub_rect.width()).clamp(0.0, 1.0));
    }

    painter.text(
        Pos2::new(scrub_rect.left(), scrub_y + 16.0),
        Align2::LEFT_TOP,
        meta.elapsed_str,
        FontId::proportional(11.5),
        Color32::from_rgb(196, 130, 146),
    );
    painter.text(
        Pos2::new(scrub_rect.right(), scrub_y + 16.0),
        Align2::RIGHT_TOP,
        meta.duration_str,
        FontId::proportional(11.5),
        Color32::from_gray(160),
    );

    let sec_y = scrub_y + 56.0;
    let repeat_icon = IconKind::from_repeat_mode(meta.repeat_mode);
    let sec_icons = [
        (IconKind::SlidersEq, "Parametric EQ (Peace GUI)", snap.peq_active),
        (IconKind::Shuffle, "Toggle Shuffle", meta.shuffle),
        (repeat_icon, meta.repeat_mode.label(), meta.repeat_mode != RepeatMode::Off),
        (IconKind::Headphones, "Audio Output & USB DAC", snap.is_external_usb_dac),
        (IconKind::MoreDots, "More Options", false),
    ];
    let step_x = 64.0;
    let start_x = stage.center().x - step_x * 2.0;
    for (i, (icon, tip, active)) in sec_icons.iter().enumerate() {
        let pos = Pos2::new(start_x + i as f32 * step_x, sec_y);
        let r = Rect::from_center_size(pos, Vec2::splat(38.0));
        let resp = ui
            .interact(r, ui.id().with(("poster_sec", i)), Sense::click())
            .on_hover_text(*tip);
        if *active {
            painter.circle_filled(pos, 19.0, Color32::from_white_alpha(28));
            painter.circle_stroke(pos, 19.0, Stroke::new(1.0, Color32::from_white_alpha(70)));
        }
        draw_icon(&painter, *icon, pos, 11.5, Color32::from_gray(235));
        if resp.clicked() {
            match i {
                0 => actions.open_peq = true,
                1 => actions.toggle_shuffle = true,
                2 => actions.cycle_repeat = true,
                3 => actions.open_audio_output = true,
                4 => actions.open_overflow_menu = true,
                _ => {}
            }
        }
    }

    let trans_y = sec_y + 68.0;
    let trans_x = [-130.0_f32, -70.0, 0.0, 70.0, 130.0];
    for (i, dx) in trans_x.iter().enumerate() {
        let pos = Pos2::new(stage.center().x + dx, trans_y);
        let diam = if i == 2 { 64.0 } else { 40.0 };
        let r = Rect::from_center_size(pos, Vec2::splat(diam));
        let resp = ui.interact(r, ui.id().with(("poster_trans", i)), Sense::click());
        if i == 2 {
            painter.circle_filled(pos, 32.0, Color32::WHITE);
            draw_icon(&painter,
                if meta.is_playing {
                    IconKind::Pause
                } else {
                    IconKind::Play
                },
                pos,
                16.0,
                Color32::from_rgb(18, 18, 22),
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
            draw_icon(&painter, icon, pos, 13.0, Color32::WHITE);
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
        // Switch-layout button: dropdown with all three faces, active included.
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

    let eq_y = stage.bottom() - 20.0;
    let cols = 52;
    let eq_left = stage.left() + 18.0;
    let eq_step = (stage.width() - 36.0) / cols as f32;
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
            painter.circle_filled(Pos2::new(x, eq_y - row as f32 * 5.0), 2.1, dot_col);
        }
    }

    actions
}
