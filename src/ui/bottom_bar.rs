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
) -> BottomBarActions {
    let mut actions = BottomBarActions::default();
    let full = ui.max_rect();
    let painter = ui.painter().clone();

    // Top subtle divider border
    painter.line_segment(
        [full.left_top(), full.right_top()],
        Stroke::new(1.0, Color32::from_white_alpha(22)),
    );

    let total_w = full.width();
    let left_w = (total_w * 0.28).clamp(220.0, 340.0);
    let right_w = (total_w * 0.31).clamp(280.0, 410.0);
    let center_left = full.left() + left_w;
    let center_right = full.right() - right_w;
    let center_x = (center_left + center_right) * 0.5;

    // -------------------------------------------------------------------------
    // LEFT: Mini Album Art + Title/Artist (click -> Now Playing) + Heart
    // -------------------------------------------------------------------------
    let art_rect = Rect::from_center_size(
        Pos2::new(full.left() + 36.0, full.center().y),
        Vec2::splat(52.0),
    );
    if let Some(tex) = cover_tex {
        ui.put(
            art_rect,
            Image::new((tex, Vec2::splat(52.0))).corner_radius(CornerRadius::same(8)),
        );
    } else {
        painter.rect_filled(art_rect, CornerRadius::same(8), Color32::from_rgb(36, 40, 50));
        draw_icon(&painter, IconKind::Play, art_rect.center(), 10.0, palette.accent);
    }
    let meta_click = Rect::from_min_max(
        Pos2::new(full.left() + 8.0, full.top() + 8.0),
        Pos2::new(full.left() + left_w - 42.0, full.bottom() - 8.0),
    );
    if ui
        .interact(meta_click, ui.id().with("bar_jump_np"), Sense::click())
        .on_hover_text("Return to Now Playing")
        .clicked()
    {
        actions.jump_to_now_playing = true;
    }

    let text_x = art_rect.right() + 12.0;
    let title_clip = truncate_chars(title, 26);
    let artist_clip = truncate_chars(artist, 28);
    painter.text(
        Pos2::new(text_x, full.center().y - 10.0),
        Align2::LEFT_CENTER,
        title_clip,
        FontId::proportional(13.5),
        Color32::WHITE,
    );
    painter.text(
        Pos2::new(text_x, full.center().y + 10.0),
        Align2::LEFT_CENTER,
        artist_clip,
        FontId::proportional(11.5),
        Color32::from_gray(165),
    );

    let heart_rect = Rect::from_center_size(
        Pos2::new(full.left() + left_w - 22.0, full.center().y),
        Vec2::splat(30.0),
    );
    let heart_resp = ui
        .interact(heart_rect, ui.id().with("bar_heart"), Sense::click())
        .on_hover_text("Favorite");
    draw_icon(&painter,
        if is_liked {
            IconKind::HeartFilled
        } else {
            IconKind::HeartOutline
        },
        heart_rect.center(),
        10.0,
        if is_liked {
            Color32::from_rgb(245, 92, 118)
        } else {
            Color32::from_gray(175)
        },
    );
    if heart_resp.clicked() {
        actions.toggle_like = true;
    }

    // -------------------------------------------------------------------------
    // CENTER: Transport (Shuffle | Prev | Play/Pause | Next | 3-State Repeat) + Scrubber
    // -------------------------------------------------------------------------
    let ctrl_y = full.top() + 26.0;
    let repeat_icon = IconKind::from_repeat_mode(repeat_mode);
    let controls = [
        (-152.0_f32, IconKind::Shuffle, if shuffle { "Shuffle: ON" } else { "Shuffle: OFF" }, shuffle),
        (-102.0, IconKind::Headphones, "Audio Output", false),
        (-52.0, IconKind::PrevTrack, "Previous Track", false),
        (
            0.0,
            if is_playing { IconKind::Pause } else { IconKind::Play },
            "Play / Pause (releases USB DAC when paused)",
            true,
        ),
        (52.0, IconKind::NextTrack, "Next Track", false),
        (102.0, repeat_icon, repeat_mode.label(), repeat_mode != RepeatMode::Off),
    ];

    for (idx, (dx, icon, tip, active)) in controls.iter().enumerate() {
        let pos = Pos2::new(center_x + dx, ctrl_y);
        let diam = if idx == 3 { 38.0 } else { 30.0 };
        let r = Rect::from_center_size(pos, Vec2::splat(diam));
        let resp = ui
            .interact(r, ui.id().with(("bar_ctrl", idx)), Sense::click())
            .on_hover_text(*tip);

        if idx == 3 {
            painter.circle_filled(pos, 18.0, palette.accent);
            painter.circle_stroke(pos, 18.0, Stroke::new(1.0, Color32::from_white_alpha(70)));
            draw_icon(&painter, *icon, pos, 10.5, Color32::WHITE);
        } else {
            if resp.hovered() { painter.rect_filled(r, CornerRadius::same(8), palette.accent.gamma_multiply(0.25)); }
            let col = if resp.hovered() {
                Color32::WHITE
            } else if *active {
                palette.accent
            } else {
                Color32::from_gray(175)
            };
            draw_icon(&painter, *icon, pos, 10.5, col);
            if *active && (idx == 0 || idx == 5) {
                painter.circle_filled(Pos2::new(pos.x, pos.y + 13.0), 2.0, palette.accent);
            }
        }
        if resp.clicked() {
            match idx {
                0 => actions.toggle_shuffle = true,
                1 => actions.open_audio_output = true,
                2 => actions.prev_track = true,
                3 => actions.toggle_play = true,
                4 => actions.next_track = true,
                5 => actions.cycle_repeat = true,
                _ => {}
            }
        }
    }

    // Center Scrubber Bar
    let scrub_y = full.bottom() - 18.0;
    let bar_w = (center_right - center_left - 96.0).clamp(160.0, 520.0);
    let scrub_rect = Rect::from_center_size(Pos2::new(center_x, scrub_y), Vec2::new(bar_w, 5.0));
    let scrub_resp = ui.interact(
        scrub_rect.expand(6.0),
        ui.id().with("bar_scrub"),
        Sense::click_and_drag(),
    );
    painter.rect_filled(scrub_rect, CornerRadius::same(3), palette.accent.gamma_multiply(0.22));
    let fill_w = scrub_rect.width() * progress_01.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_size(scrub_rect.min, Vec2::new(fill_w, scrub_rect.height())),
        CornerRadius::same(3),
        palette.accent,
    );
    painter.circle_filled(Pos2::new(scrub_rect.left() + fill_w, scrub_y), 4.5, Color32::WHITE);

    painter.text(
        Pos2::new(scrub_rect.left() - 8.0, scrub_y),
        Align2::RIGHT_CENTER,
        elapsed_str,
        FontId::proportional(10.5),
        Color32::from_gray(165),
    );
    painter.text(
        Pos2::new(scrub_rect.right() + 8.0, scrub_y),
        Align2::LEFT_CENTER,
        duration_str,
        FontId::proportional(10.5),
        Color32::from_gray(165),
    );
    if (scrub_resp.clicked() || scrub_resp.dragged())
        && scrub_resp.interact_pointer_pos().is_some()
    {
        let px = scrub_resp.interact_pointer_pos().unwrap().x;
        actions.seek_changed =
            Some(((px - scrub_rect.left()) / scrub_rect.width()).clamp(0.0, 1.0));
    }

    // -------------------------------------------------------------------------
    // RIGHT: Lyrics | Queue | PEQ | Audio Output / DAC Pill + Fidelity + Volume
    // -------------------------------------------------------------------------
    let row1_y = full.top() + 26.0;
    let row2_y = full.bottom() - 20.0;
    let right_x = full.right() - 16.0;

    // Volume slider on top-right
    let vol_bar = Rect::from_min_max(
        Pos2::new(right_x - 94.0, row1_y - 3.0),
        Pos2::new(right_x, row1_y + 3.0),
    );
    let vol_resp = ui.interact(
        vol_bar.expand(6.0),
        ui.id().with("bar_vol"),
        Sense::click_and_drag(),
    );
    painter.rect_filled(vol_bar, CornerRadius::same(3), palette.accent.gamma_multiply(0.24));
    painter.rect_filled(
        Rect::from_min_size(
            vol_bar.min,
            Vec2::new(vol_bar.width() * volume_01.clamp(0.0, 1.0), vol_bar.height()),
        ),
        CornerRadius::same(3),
        palette.accent,
    );
    draw_icon(&painter,
        IconKind::SpeakerHigh,
        Pos2::new(vol_bar.left() - 14.0, row1_y),
        8.5,
        Color32::from_gray(185),
    );
    if (vol_resp.clicked() || vol_resp.dragged()) && vol_resp.interact_pointer_pos().is_some() {
        let px = vol_resp.interact_pointer_pos().unwrap().x;
        actions.volume_changed = Some(((px - vol_bar.left()) / vol_bar.width()).clamp(0.0, 1.0));
    }

    // Action icons left of volume: Lyrics | Queue | PEQ | Audio Output
    let icon_btns = [
        (vol_bar.left() - 134.0, IconKind::LyricsBubble, "Toggle Synced Lyrics", lyrics_open),
        (vol_bar.left() - 102.0, IconKind::QueueList, "Toggle Play Queue", queue_open),
        (vol_bar.left() - 70.0, IconKind::SlidersEq, "Parametric EQ", snap.peq_active),
    ];
    for (idx, (x, icon, tip, active)) in icon_btns.iter().enumerate() {
        let r = Rect::from_center_size(Pos2::new(*x, row1_y), Vec2::splat(28.0));
        let resp = ui
            .interact(r, ui.id().with(("bar_rbtn", idx)), Sense::click())
            .on_hover_text(*tip);
        if resp.hovered() { painter.rect_filled(r, CornerRadius::same(8), palette.accent.gamma_multiply(0.25)); }
        let col = if resp.hovered() {
            Color32::WHITE
        } else if *active {
            palette.accent
        } else {
            Color32::from_gray(175)
        };
        draw_icon(&painter, *icon, r.center(), 10.0, col);
        if resp.clicked() {
            match idx {
                0 => actions.toggle_lyrics_drawer = true,
                1 => actions.toggle_queue_drawer = true,
                2 => actions.open_peq = true,
                _ => {}
            }
        }
    }

    // Bottom-right integrated DAC + Fidelity Pill (hidden while nothing plays).
    if has_track {
        let (score, headline) = snap.fidelity_score();
        let dac_pill = Rect::from_min_max(
            Pos2::new(full.right() - right_w + 16.0, row2_y - 11.0),
            Pos2::new(right_x, row2_y + 11.0),
        );
        // Source-file quality sticker (Hi-Res logo or FLAC/MP3/AAC/WAV).
        let badge_rect = Rect::from_min_size(
            Pos2::new(dac_pill.left() - 50.0, row2_y - 9.0),
            Vec2::new(42.0, 18.0),
        );
        paint_source_quality(ui, badge_rect, &snap.container_format, snap.source_bit_depth, snap.source_sample_rate, badges);
        let dac_resp = ui
            .interact(dac_pill, ui.id().with("bar_dac_pill"), Sense::click())
            .on_hover_text("Click to switch Audio Output / Right-click for Audio Pipeline");
        painter.rect_filled(
            dac_pill,
            CornerRadius::same(10),
            if dac_resp.hovered() {
                Color32::from_rgba_unmultiplied(34, 50, 76, 170)
            } else {
                Color32::from_rgba_unmultiplied(20, 34, 54, 150)
            },
        );
        painter.text(
            dac_pill.center(),
            Align2::CENTER_CENTER,
            truncate_chars(&format!("{} · {score}/100 {headline}", snap.device_name), 44),
            FontId::proportional(11.0),
            if score >= 98 {
                Color32::from_rgb(92, 224, 148)
            } else {
                palette.accent_soft
            },
        );
        if dac_resp.clicked() {
            actions.open_audio_output = true;
        } else if dac_resp.secondary_clicked() {
            actions.open_audio_pipeline = true;
        }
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
