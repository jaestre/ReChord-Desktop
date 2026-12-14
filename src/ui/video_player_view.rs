use egui::{Align2, Color32, CornerRadius, FontId, Image, Pos2, Rect, Sense, Stroke, TextureId, Ui, Vec2};
use crate::ui::badges::HiResBadges;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;
use crate::video::VideoMetadata;

#[derive(Debug, Default)]
pub struct VideoViewActions {
    pub toggle_play: bool, pub stop_video: bool, pub seek_changed: Option<f32>, pub volume_changed: Option<f32>,
    pub open_video_file: bool, pub prev_track: bool, pub next_track: bool, pub toggle_fullscreen: bool,
    pub toggle_queue: bool, pub toggle_audio_output: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_video_player_stage(
    ui: &mut Ui, title: &str, meta: &VideoMetadata, is_playing: bool, progress_01: f32,
    elapsed_str: &str, duration_str: &str, volume_01: f32, frame_tex: Option<(TextureId, usize, usize)>,
    badges: &HiResBadges, palette: &AdaptivePalette, fullscreen: bool,
) -> VideoViewActions {
    let mut actions = VideoViewActions::default();
    let full = ui.max_rect();
    ui.painter().rect_filled(full, CornerRadius::same(0), Color32::from_rgb(8, 9, 12));
    let (now, cur_pos) = (ui.ctx().input(|i| i.time), ui.ctx().input(|i| i.pointer.hover_pos()));
    let (move_id, pos_id) = (ui.id().with("vid_last_move"), ui.id().with("vid_last_pos"));
    if cur_pos != ui.ctx().data(|d| d.get_temp::<Option<Pos2>>(pos_id)).flatten() { ui.ctx().data_mut(|d| { d.insert_temp(pos_id, cur_pos); d.insert_temp(move_id, now); }); }
    let last_move: f64 = ui.ctx().data(|d| d.get_temp(move_id)).unwrap_or(now);
    let controls_visible = !fullscreen || !is_playing || (now - last_move) < 1.2;
    if fullscreen && !controls_visible && is_playing { ui.ctx().set_cursor_icon(egui::CursorIcon::None); }
    let (pad, controls_h) = (if fullscreen { 0.0 } else { 18.0 }, 104.0);
    // v1.04: the video area keeps its shape when paused - the header is drawn
    // as an overlay instead of shrinking (and reshaping) the video surface.
    let (va_top, va_bottom) = if fullscreen && !controls_visible { (full.top(), full.bottom()) } else { (full.top() + pad, full.bottom() - controls_h - 8.0) };
    let video_area = Rect::from_min_max(Pos2::new(full.left() + pad, va_top), Pos2::new(full.right() - pad, va_bottom));
    ui.painter().rect_filled(video_area, CornerRadius::same(if fullscreen { 0 } else { 10 }), Color32::BLACK);
    if !is_playing {
        let header_rect = Rect::from_min_max(Pos2::new(full.left() + 18.0, full.top() + 10.0), Pos2::new(full.right() - 18.0, full.top() + 50.0));
        ui.painter().rect_filled(header_rect.expand2(Vec2::new(6.0, 4.0)), CornerRadius::same(8), Color32::from_rgba_unmultiplied(8, 9, 12, 150));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(header_rect), |ui| {
            ui.horizontal(|ui| {
                if meta.is_hi_res_video() { badges.show_video(ui, 28.0); ui.add_space(6.0); }
                ui.vertical(|ui| { ui.label(egui::RichText::new(title).size(15.5).strong().color(Color32::WHITE)); ui.label(egui::RichText::new(format!("{} · {} · {:.0} fps{}", meta.codec, meta.resolution_label(), meta.fps, if meta.is_hdr { " · HDR" } else { "" })).size(11.5).color(Color32::from_gray(175))); });
            });
        });
    }
    if let Some((tex_id, fw, fh)) = frame_tex {
        let aspect = (fw as f32 / fh.max(1) as f32).clamp(0.5, 3.0);
        let draw_size = if video_area.width() / video_area.height().max(1.0) > aspect { Vec2::new(video_area.height() * aspect, video_area.height()) } else { Vec2::new(video_area.width(), video_area.width() / aspect) };
        let draw_rect = Rect::from_center_size(video_area.center(), draw_size);
        ui.put(draw_rect, Image::new((tex_id, draw_size)).corner_radius(CornerRadius::same(if fullscreen { 0 } else { 8 })));
        let r = ui.interact(draw_rect, ui.id().with("video_surface_click"), Sense::click());
        if r.double_clicked() { actions.toggle_fullscreen = true; } else if r.clicked() { actions.toggle_play = true; }
    } else { ui.painter().text(video_area.center(), Align2::CENTER_CENTER, "Decoding video stream (H.266 / H.265 / H.264 / MP4 / AVI)...", FontId::proportional(15.0), Color32::from_gray(190)); }
    if !controls_visible { return actions; }
    let bar_rect = Rect::from_min_max(Pos2::new(full.left(), full.bottom() - controls_h), full.max);
    ui.painter().rect_filled(bar_rect, CornerRadius::same(0), Color32::from_rgba_unmultiplied(10, 12, 16, 215));
    let (bar_left, bar_right, scrub_y) = (full.left() + 20.0, full.right() - 20.0, bar_rect.top() + 20.0);
    let scrub_rect = Rect::from_min_max(Pos2::new(bar_left + 46.0, scrub_y - 4.0), Pos2::new(bar_right - 46.0, scrub_y + 4.0));
    let scrub_resp = ui.interact(scrub_rect.expand(6.0), ui.id().with("video_scrub"), Sense::click_and_drag());
    let painter = ui.painter().clone();
    painter.rect_filled(scrub_rect, CornerRadius::same(4), Color32::from_white_alpha(30));
    let fw = scrub_rect.width() * progress_01.clamp(0.0, 1.0);
    painter.rect_filled(Rect::from_min_size(scrub_rect.min, Vec2::new(fw, scrub_rect.height())), CornerRadius::same(4), palette.accent);
    painter.circle_filled(Pos2::new(scrub_rect.left() + fw, scrub_y), 5.5, Color32::WHITE);
    painter.text(Pos2::new(bar_left, scrub_y), Align2::LEFT_CENTER, elapsed_str, FontId::proportional(11.5), Color32::from_gray(185));
    painter.text(Pos2::new(bar_right, scrub_y), Align2::RIGHT_CENTER, duration_str, FontId::proportional(11.5), Color32::from_gray(185));
    if (scrub_resp.clicked() || scrub_resp.dragged()) && scrub_resp.interact_pointer_pos().is_some() { actions.seek_changed = Some(((scrub_resp.interact_pointer_pos().unwrap().x - scrub_rect.left()) / scrub_rect.width()).clamp(0.0, 1.0)); }
    let ctrl_y = bar_rect.top() + 64.0;
    let (prev_r, play_r, next_r) = (Rect::from_center_size(Pos2::new(full.center().x - 56.0, ctrl_y), Vec2::splat(36.0)), Rect::from_center_size(Pos2::new(full.center().x, ctrl_y), Vec2::splat(44.0)), Rect::from_center_size(Pos2::new(full.center().x + 56.0, ctrl_y), Vec2::splat(36.0)));
    if ui.interact(prev_r, ui.id().with("vid_prev"), Sense::click()).clicked() { actions.prev_track = true; }
    draw_icon(&painter, IconKind::PrevTrack, prev_r.center(), 11.0, Color32::WHITE);
    if ui.interact(play_r, ui.id().with("vid_play"), Sense::click()).clicked() { actions.toggle_play = true; }
    painter.circle_filled(play_r.center(), 22.0, Color32::WHITE);
    draw_icon(&painter, if is_playing { IconKind::Pause } else { IconKind::Play }, play_r.center(), 12.0, Color32::from_rgb(16, 18, 22));
    if ui.interact(next_r, ui.id().with("vid_next"), Sense::click()).clicked() { actions.next_track = true; }
    draw_icon(&painter, IconKind::NextTrack, next_r.center(), 11.0, Color32::WHITE);
    let fs_rect = Rect::from_center_size(Pos2::new(bar_right - 14.0, ctrl_y), Vec2::splat(28.0));
    if ui.interact(fs_rect, ui.id().with("vid_fs"), Sense::click()).on_hover_text("Toggle Fullscreen").clicked() { actions.toggle_fullscreen = true; }
    let (s, b, d) = (Stroke::new(1.8, Color32::WHITE), fs_rect.shrink(6.0), 5.0);
    for (p0, p1) in [(b.left_top(), b.left_top() + Vec2::new(d, 0.0)), (b.left_top(), b.left_top() + Vec2::new(0.0, d)), (b.right_top(), b.right_top() + Vec2::new(-d, 0.0)), (b.right_top(), b.right_top() + Vec2::new(0.0, d)), (b.left_bottom(), b.left_bottom() + Vec2::new(d, 0.0)), (b.left_bottom(), b.left_bottom() + Vec2::new(0.0, -d)), (b.right_bottom(), b.right_bottom() + Vec2::new(-d, 0.0)), (b.right_bottom(), b.right_bottom() + Vec2::new(0.0, -d))] { painter.line_segment([p0, p1], s); }
    let vol_bar = Rect::from_min_max(Pos2::new(fs_rect.left() - 124.0, ctrl_y - 3.5), Pos2::new(fs_rect.left() - 14.0, ctrl_y + 3.5));
    let vol_resp = ui.interact(vol_bar.expand(6.0), ui.id().with("vid_vol"), Sense::click_and_drag());
    painter.rect_filled(vol_bar, CornerRadius::same(3), Color32::from_white_alpha(28));
    painter.rect_filled(Rect::from_min_size(vol_bar.min, Vec2::new(vol_bar.width() * volume_01.clamp(0.0, 1.0), vol_bar.height())), CornerRadius::same(3), palette.accent);
    draw_icon(&painter, IconKind::SpeakerHigh, Pos2::new(vol_bar.left() - 16.0, ctrl_y), 9.0, Color32::from_gray(190));
    if (vol_resp.clicked() || vol_resp.dragged()) && vol_resp.interact_pointer_pos().is_some() { actions.volume_changed = Some(((vol_resp.interact_pointer_pos().unwrap().x - vol_bar.left()) / vol_bar.width()).clamp(0.0, 1.0)); }
    // v1.04: all transport toggles live on the right, next to the volume bar:
    // Play Queue -> Audio Output -> Volume -> Maximize (maximize stays last).
    let ao_rect = Rect::from_center_size(Pos2::new(vol_bar.left() - 41.0, ctrl_y), Vec2::splat(30.0));
    if ui.interact(ao_rect, ui.id().with("vid_audio_out"), Sense::click()).on_hover_text("Audio Output").clicked() { actions.toggle_audio_output = true; }
    draw_icon(&painter, IconKind::Headphones, ao_rect.center(), 10.0, Color32::WHITE);
    let q_rect = Rect::from_center_size(Pos2::new(ao_rect.center().x - 38.0, ctrl_y), Vec2::splat(30.0));
    if ui.interact(q_rect, ui.id().with("vid_queue"), Sense::click()).on_hover_text("Play Queue").clicked() { actions.toggle_queue = true; }
    draw_icon(&painter, IconKind::QueueList, q_rect.center(), 10.0, Color32::WHITE);
    actions
}
