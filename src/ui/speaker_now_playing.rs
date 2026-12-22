use eframe::glow;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::glass_shell::truncate_to_width;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::now_playing_layout::compute_now_playing_metrics_with_style;
use crate::ui::speaker_renderer::SpeakerEngine;
use crate::ui::theme::AdaptivePalette;
use crate::ui::vinyl_now_playing::{NowPlayingActions, TrackDisplayMeta};

pub fn show_speaker_now_playing(ui: &mut Ui, speaker: &SpeakerEngine, palette: &AdaptivePalette, meta: &TrackDisplayMeta<'_>, snap: &PipelineSnapshot, album_gl_tex: Option<glow::Texture>, _badges: &HiResBadges) -> NowPlayingActions {
    let mut actions = NowPlayingActions::default();
    let canvas = ui.available_rect_before_wrap();
    let m = compute_now_playing_metrics_with_style(canvas, speaker.whole_view, speaker.photorealistic);
    let s = m.s;
    let album_cols = [palette.vinyl_primary, palette.vinyl_secondary, palette.vinyl_highlight];
    let (spk_center, spk_r) = if speaker.whole_view {
        let r = (canvas.width() * 0.432).min(canvas.height() * 0.255).max(110.0);
        (Pos2::new(canvas.center().x, canvas.top() + r * 1.14), r)
    } else {
        let r = (canvas.width() * 0.675).max(180.0);
        (Pos2::new(canvas.left() + canvas.width() * 0.17, canvas.top() + r * 0.92), r)
    };
    let spk_rect = Rect::from_center_size(spk_center, Vec2::splat(spk_r * 2.0));
    let painter = ui.painter().clone();
    painter.circle_filled(spk_center + Vec2::new(0.0, 8.0 * s), spk_r * 1.01, Color32::from_black_alpha(125));
    let mut spk_ui = ui.new_child(egui::UiBuilder::new().max_rect(canvas).layout(egui::Layout::top_down(egui::Align::LEFT)));
    speaker.paint_speaker_in_rect(&mut spk_ui, spk_rect, None, None, album_cols, album_gl_tex, None);
    let seek_resp = ui.interact(spk_rect, ui.id().with("speaker_arc_seek"), Sense::click_and_drag());
    let arc_r = spk_r * 0.818;
    if seek_resp.clicked() || seek_resp.dragged() {
        if let Some(pos) = seek_resp.interact_pointer_pos() {
            let v = pos - spk_center;
            if (v.length() - arc_r).abs() <= (spk_r * 0.12).max(16.0) {
                let mut deg = v.angle().to_degrees();
                if deg < 90.0 { deg += 360.0; }
                actions.seek_changed = Some(((deg - 130.0) / 280.0).clamp(0.0, 1.0));
            }
        }
    }
    if speaker.move_with_music { SpeakerEngine::paint_surround_progress_arc(&painter, spk_center, spk_r, meta.progress_01, palette.accent); }
    if ui.interact(Rect::from_center_size(spk_center, Vec2::splat(spk_r * 0.62)), ui.id().with("speaker_cap_tap"), Sense::click()).clicked() { actions.open_vinyl_appearance = true; }
    let rail_x = (canvas.right() - 46.0 * s).max(spk_center.x + spk_r * 0.55);
    let btn_diam = (42.0 * s).clamp(32.0, 52.0);
    let btn_gap = (12.0 * s).clamp(8.0, 18.0);
    let rail_top = (canvas.bottom() - (8.0 * btn_diam + 7.0 * btn_gap) - 118.0 * s).max(canvas.top() + 24.0 * s);
    let rail_buttons = [
        (IconKind::LayoutSwitch, "Switch Layout"), (IconKind::MoreDots, "More Options"),
        (if meta.is_liked { IconKind::HeartFilled } else { IconKind::HeartOutline }, "Favorite"),
        (IconKind::PrevTrack, "Previous Track"), (if meta.is_playing { IconKind::Pause } else { IconKind::Play }, "Play / Pause"),
        (IconKind::NextTrack, "Next Track"), (IconKind::SlidersEq, "Parametric EQ"), (IconKind::ShareArrow, "Share"),
    ];
    for (idx, (icon, tooltip)) in rail_buttons.iter().enumerate() {
        let cy = rail_top + idx as f32 * (btn_diam + btn_gap) + btn_diam * 0.5;
        let btn_rect = Rect::from_center_size(Pos2::new(rail_x, cy), Vec2::splat(btn_diam));
        let resp = ui.interact(btn_rect, ui.id().with(("spk_rail", idx)), Sense::click()).on_hover_text(*tooltip);
        let active = (idx == 2 && meta.is_liked) || (idx == 6 && snap.peq_active);
        crate::ui::glass_shell::paint_glass_circle(&painter, btn_rect.center(), btn_diam * 0.5, active, resp.hovered(), palette.accent);
        draw_icon(&painter, *icon, btn_rect.center(), 12.5 * s, palette.accent);
        if resp.clicked() {
            match idx { 0 => {}, 1 => { actions.open_overflow_menu = true; actions.overflow_anchor = Some(btn_rect.right_top()); }, 2 => actions.toggle_like = true, 3 => actions.prev_track = true, 4 => actions.toggle_play = true, 5 => actions.next_track = true, 6 => actions.open_peq = true, 7 => actions.share_snippet = true, _ => {} }
        }
        if idx == 0 {
            if let Some((lay, full_opt)) = crate::ui::layout_menu_with_cassette_mode(ui, ui.id().with("spk_layout_popup"), &resp, crate::ui::PlayerLayout::Speaker, meta.cassette_full_art, palette.button_fill, palette.accent) {
                actions.set_layout = Some(lay); actions.set_cassette_full_art = full_opt;
            }
        }
    }
    let content_left = canvas.left() + 28.0 * s;
    let content_w = (rail_x - btn_diam * 0.5 - 24.0 * s - content_left).max(160.0);
    let meta_top = (canvas.bottom() - 216.0 * s).max(canvas.top() + 120.0);
    painter.text(Pos2::new(content_left, meta_top), Align2::LEFT_TOP, truncate_to_width(&painter, meta.title, FontId::proportional(24.0 * s), content_w), FontId::proportional(24.0 * s), palette.accent);
    painter.text(Pos2::new(content_left, meta_top + 30.0 * s), Align2::LEFT_TOP, truncate_to_width(&painter, meta.artist, FontId::proportional(15.0 * s), content_w), FontId::proportional(15.0 * s), palette.accent_soft);
    painter.text(Pos2::new(content_left, meta_top + 50.0 * s), Align2::LEFT_TOP, truncate_to_width(&painter, meta.source_subtitle, FontId::proportional(12.0 * s), content_w), FontId::proportional(12.0 * s), palette.accent_soft.gamma_multiply(0.82));
    let lyric = format!("{} {}", meta.active_lyric_lead.trim(), meta.active_lyric_rest.trim());
    if !lyric.trim().is_empty() { painter.text(Pos2::new(content_left, meta_top + 74.0 * s), Align2::LEFT_TOP, truncate_to_width(&painter, &format!("{}  ›", lyric.trim()), FontId::proportional(13.0 * s), content_w), FontId::proportional(13.0 * s), Color32::from_white_alpha(225)); }
    painter.text(Pos2::new(content_left, meta_top + 96.0 * s), Align2::LEFT_TOP, format!("{} · {} / {}", snap.container_format, meta.elapsed_str, meta.duration_str), FontId::proportional(11.0 * s), Color32::from_white_alpha(165));
    let vol_y = canvas.bottom() - 42.0 * s;
    let vol_rect = Rect::from_min_max(Pos2::new(content_left, vol_y - 10.0 * s), Pos2::new(canvas.right() - 28.0 * s, vol_y + 10.0 * s));
    let vol_resp = ui.interact(vol_rect, ui.id().with("spk_vol_slider"), Sense::click_and_drag());
    if vol_resp.clicked() || vol_resp.dragged() {
        if let Some(pos) = vol_resp.interact_pointer_pos() {
            actions.volume_changed = Some(((pos.x - vol_rect.left()) / vol_rect.width().max(1.0)).clamp(0.0, 1.0));
        }
    }
    painter.line_segment([Pos2::new(vol_rect.left(), vol_y), Pos2::new(vol_rect.right(), vol_y)], Stroke::new(4.0 * s, Color32::from_white_alpha(70)));
    let knob_x = vol_rect.left() + vol_rect.width() * meta.volume_01.clamp(0.0, 1.0);
    painter.line_segment([Pos2::new(vol_rect.left(), vol_y), Pos2::new(knob_x, vol_y)], Stroke::new(4.0 * s, palette.accent));
    painter.circle_filled(Pos2::new(knob_x, vol_y), 6.5 * s, Color32::WHITE);
    actions
}
