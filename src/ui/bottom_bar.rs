use egui::{
    Align2, Color32, CornerRadius, FontId, Image, Pos2, Rect, Sense, Stroke, TextureId, Ui, Vec2,
};

use crate::audio::player_controller::RepeatMode;
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::{paint_source_quality, HiResBadges};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;

#[derive(Debug, Default)]
pub struct BottomBarActions {
    pub jump_to_now_playing: bool,
    pub toggle_play: bool,
    pub prev_track: bool,
    pub next_track: bool,
    pub toggle_like: bool,
    pub toggle_shuffle: bool,
    pub cycle_repeat: bool,
    pub seek_changed: Option<f32>,
    pub volume_changed: Option<f32>,
    pub toggle_lyrics_drawer: bool,
    pub toggle_queue_drawer: bool,
    pub open_audio_output: bool,
    pub open_audio_pipeline: bool,
    pub open_peq: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_persistent_bottom_bar(
    ui: &mut Ui,
    title: &str,
    artist: &str,
    is_playing: bool,
    is_liked: bool,
    shuffle: bool,
    repeat_mode: RepeatMode,
    progress_01: f32,
    elapsed_str: &str,
    duration_str: &str,
    volume_01: f32,
    lyrics_open: bool,
    queue_open: bool,
    cover_tex: Option<TextureId>,
    snap: &PipelineSnapshot,
    palette: &AdaptivePalette,
    has_track: bool,
    badges: &HiResBadges,
    whole_bar_jump: bool,
) -> BottomBarActions {
    let mut actions = BottomBarActions::default();
    let full = ui.max_rect();
    let painter = ui.painter().clone();
    let orange = crate::ui::theme::RECHORD_ORANGE;
    let border = crate::ui::theme::OBSIDIAN_BORDER;

    // Flat bar: a hairline top border, no floating tile.
    painter.line_segment(
        [full.left_top(), full.right_top()],
        Stroke::new(1.0, border),
    );

    // ---------------------------------------------------------------------
    // LEFT: cover + title / artist / format
    // ---------------------------------------------------------------------
    let art = Rect::from_center_size(Pos2::new(full.left() + 38.0, full.center().y - 4.0), Vec2::splat(52.0));
    if let Some(tex) = cover_tex {
        ui.put(art, Image::new((tex, Vec2::splat(52.0))).corner_radius(CornerRadius::same(6)));
    } else {
        painter.rect_filled(art, CornerRadius::same(6), Color32::from_rgb(30, 40, 62));
        draw_icon(&painter, IconKind::MusicNote, art.center(), 10.0, palette.accent);
    }
    let meta_click = if whole_bar_jump {
        full
    } else {
        Rect::from_min_max(
            Pos2::new(full.left() + 8.0, full.top() + 8.0),
            Pos2::new(full.left() + 330.0, full.bottom() - 8.0),
        )
    };
    // Registered before the transport/seek/volume widgets: those are added
    // later, so they take precedence where they overlap this rect.
    if ui.interact(meta_click, ui.id().with("bar_jump_np"), Sense::click()).on_hover_text("Open Now Playing").clicked() {
        actions.jump_to_now_playing = true;
    }
    let text_x = art.right() + 14.0;
    let format_line = {
        let codec = if snap.container_format.trim().is_empty() { "AUDIO".to_string() } else { snap.container_format.to_uppercase() };
        match (snap.source_bit_depth, snap.source_sample_rate) {
            (Some(bd), sr) if sr > 0 => format!("{codec} · {bd}-bit · {:.1} kHz", sr as f32 / 1000.0),
            (None, sr) if sr > 0 => format!("{codec} · {:.1} kHz", sr as f32 / 1000.0),
            _ => codec,
        }
    };
    painter.text(Pos2::new(text_x, full.center().y - 20.0), Align2::LEFT_CENTER, truncate_chars(title, 30), FontId::proportional(14.5), Color32::WHITE);
    painter.text(Pos2::new(text_x, full.center().y - 2.0), Align2::LEFT_CENTER, truncate_chars(artist, 34), FontId::proportional(11.5), Color32::from_gray(165));
    painter.text(Pos2::new(text_x, full.center().y + 15.0), Align2::LEFT_CENTER, format_line, FontId::proportional(10.0), Color32::from_gray(135));

    // ---------------------------------------------------------------------
    // CENTER: transport + progress
    // ---------------------------------------------------------------------
    let center_x = full.center().x;
    let ctrl_y = full.top() + 26.0;
    let repeat_icon = IconKind::from_repeat_mode(repeat_mode);
    let controls = [
        (-104.0_f32, IconKind::Shuffle, if shuffle { "Shuffle: ON" } else { "Shuffle: OFF" }, shuffle),
        (-56.0, IconKind::PrevTrack, "Previous Track", false),
        (0.0, if is_playing { IconKind::Pause } else { IconKind::Play }, "Play / Pause", true),
        (56.0, IconKind::NextTrack, "Next Track", false),
        (104.0, repeat_icon, repeat_mode.label(), repeat_mode != RepeatMode::Off),
    ];
    for (idx, (dx, icon, tip, active)) in controls.iter().enumerate() {
        let pos = Pos2::new(center_x + dx, ctrl_y);
        let r = Rect::from_center_size(pos, Vec2::splat(if idx == 2 { 44.0 } else { 30.0 }));
        let resp = ui.interact(r, ui.id().with(("bar_ctrl", idx)), Sense::click()).on_hover_text(*tip);
        if idx == 2 {
            painter.circle_filled(pos, 22.0, Color32::WHITE);
            draw_icon(&painter, *icon, pos, if is_playing { 10.0 } else { 11.5 }, Color32::from_rgb(14, 18, 30));
        } else {
            if resp.hovered() { painter.circle_filled(pos, 15.0, Color32::from_white_alpha(12)); }
            draw_icon(&painter, *icon, pos, 9.0, if *active { orange } else { Color32::from_gray(175) });
        }
        if resp.clicked() {
            match idx {
                0 => actions.toggle_shuffle = true,
                1 => actions.prev_track = true,
                2 => actions.toggle_play = true,
                3 => actions.next_track = true,
                4 => actions.cycle_repeat = true,
                _ => {}
            }
        }
    }

    // Progress bar with elapsed / duration under the transport.
    let scrub_y = full.bottom() - 20.0;
    let bar_w = 420.0_f32.min(full.width() * 0.42);
    let scrub = Rect::from_center_size(Pos2::new(center_x, scrub_y), Vec2::new(bar_w, 4.0));
    let scrub_resp = ui.interact(scrub.expand(6.0), ui.id().with("bar_scrub"), Sense::click_and_drag());
    painter.rect_filled(scrub, CornerRadius::same(2), Color32::from_rgb(40, 56, 88));
    let fill_w = scrub.width() * progress_01.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_size(scrub.min, Vec2::new(fill_w, scrub.height())),
        CornerRadius::same(2),
        orange,
    );
    painter.circle_filled(Pos2::new(scrub.left() + fill_w, scrub_y), 5.0, Color32::WHITE);
    painter.text(Pos2::new(scrub.left() - 10.0, scrub_y), Align2::RIGHT_CENTER, elapsed_str, FontId::proportional(10.5), Color32::from_gray(150));
    painter.text(Pos2::new(scrub.right() + 10.0, scrub_y), Align2::LEFT_CENTER, duration_str, FontId::proportional(10.5), Color32::from_gray(150));
    if (scrub_resp.clicked() || scrub_resp.dragged()) && scrub_resp.interact_pointer_pos().is_some() {
        let px = scrub_resp.interact_pointer_pos().unwrap().x;
        actions.seek_changed = Some(((px - scrub.left()) / scrub.width()).clamp(0.0, 1.0));
    }

    // ---------------------------------------------------------------------
    // RIGHT: quality badge, output chip, lyrics, queue, EQ, volume
    // ---------------------------------------------------------------------
    let row_y = ctrl_y;
    let right_x = full.right() - 18.0;
    let vol = Rect::from_min_max(Pos2::new(right_x - 90.0, row_y - 2.0), Pos2::new(right_x, row_y + 2.0));
    let vol_resp = ui.interact(vol.expand(7.0), ui.id().with("bar_vol"), Sense::click_and_drag());
    painter.rect_filled(vol, CornerRadius::same(2), Color32::from_rgb(40, 56, 88));
    painter.rect_filled(
        Rect::from_min_size(vol.min, Vec2::new(vol.width() * volume_01.clamp(0.0, 1.0), vol.height())),
        CornerRadius::same(2),
        orange,
    );
    let knob_x = vol.left() + vol.width() * volume_01.clamp(0.0, 1.0);
    painter.circle_filled(Pos2::new(knob_x, row_y), 5.5, Color32::WHITE);
    painter.text(Pos2::new(vol.left() - 14.0, row_y), Align2::RIGHT_CENTER, "", FontId::proportional(1.0), Color32::TRANSPARENT);
    draw_icon(&painter, IconKind::SpeakerHigh, Pos2::new(vol.left() - 16.0, row_y), 8.0, Color32::from_gray(185));
    if (vol_resp.clicked() || vol_resp.dragged()) && vol_resp.interact_pointer_pos().is_some() {
        let px = vol_resp.interact_pointer_pos().unwrap().x;
        actions.volume_changed = Some(((px - vol.left()) / vol.width()).clamp(0.0, 1.0));
    }

    let icon_btns = [
        (vol.left() - 48.0, IconKind::LyricsBubble, "Toggle Synced Lyrics", lyrics_open),
        (vol.left() - 82.0, IconKind::QueueList, "Toggle Play Queue", queue_open),
        (vol.left() - 116.0, IconKind::SlidersEq, "Parametric EQ", snap.peq_active),
    ];
    for (idx, (x, icon, tip, active)) in icon_btns.iter().enumerate() {
        let r = Rect::from_center_size(Pos2::new(*x, row_y), Vec2::splat(28.0));
        let resp = ui.interact(r, ui.id().with(("bar_rbtn", idx)), Sense::click()).on_hover_text(*tip);
        if resp.hovered() { painter.rect_filled(r, CornerRadius::same(8), Color32::from_white_alpha(10)); }
        draw_icon(&painter, *icon, r.center(), 9.0, if *active { orange } else if resp.hovered() { Color32::WHITE } else { Color32::from_gray(175) });
        if resp.clicked() {
            match idx {
                0 => actions.toggle_lyrics_drawer = true,
                1 => actions.toggle_queue_drawer = true,
                2 => actions.open_peq = true,
                _ => {}
            }
        }
    }

    // Output chip (the active transport backend).
    let backend = match snap.backend {
        crate::audio::telemetry::OutputBackend::WasapiExclusivePolled
        | crate::audio::telemetry::OutputBackend::WasapiExclusiveEvents => "WASAPI Exclusive",
        crate::audio::telemetry::OutputBackend::CoreAudioHog => "CoreAudio Hog",
        crate::audio::telemetry::OutputBackend::AlsaDirect => "ALSA Direct",
        crate::audio::telemetry::OutputBackend::SharedOsMixer => "WASAPI Shared",
    };
    let chip_w = 104.0_f32.max(backend.len() as f32 * 6.6 + 20.0);
    // The output chip and quality sticker are invisible while nothing plays.
    if has_track {
    let chip = Rect::from_min_max(
        Pos2::new(vol.left() - 116.0 - 16.0 - chip_w, row_y - 12.0),
        Pos2::new(vol.left() - 116.0 - 16.0, row_y + 12.0),
    );
    let chip_resp = ui.interact(chip, ui.id().with("bar_out_chip"), Sense::click()).on_hover_text("Switch Audio Output");
    painter.rect_filled(chip, CornerRadius::same(12), Color32::from_rgba_unmultiplied(30, 48, 76, 120));
    painter.rect_stroke(chip, CornerRadius::same(12), Stroke::new(1.0, Color32::from_rgb(64, 96, 140)), egui::StrokeKind::Inside);
    painter.text(chip.center(), Align2::CENTER_CENTER, backend, FontId::proportional(10.5), Color32::from_rgb(190, 220, 245));
    if chip_resp.clicked() { actions.open_audio_output = true; }

    // Source quality sticker at the far right of the chip row.
    let badge = Rect::from_center_size(Pos2::new(chip.left() - 26.0, row_y), Vec2::splat(28.0));
    paint_source_quality(ui, badge, &snap.container_format, snap.source_bit_depth, snap.source_sample_rate, badges)
        .on_hover_text("Source quality");
    }

    actions
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
