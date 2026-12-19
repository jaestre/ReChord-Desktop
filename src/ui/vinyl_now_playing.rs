use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::audio::player_controller::RepeatMode;
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;
use crate::ui::vinyl_renderer::VinylEngine;

#[derive(Debug, Default)]
pub struct NowPlayingActions {
    pub toggle_play: bool,
    pub stop_playback: bool,
    pub prev_track: bool,
    pub next_track: bool,
    pub toggle_like: bool,
    pub set_star_rating: Option<u8>,
    pub set_layout: Option<crate::ui::PlayerLayout>,
    pub toggle_layout: bool,
    pub toggle_shuffle: bool,
    pub cycle_repeat: bool,
    pub open_overflow_menu: bool,
    pub toggle_lyrics_drawer: bool,
    pub open_audio_output: bool,
    pub open_audio_pipeline: bool,
    pub toggle_queue_drawer: bool,
    pub open_peq: bool,
    pub open_vinyl_appearance: bool,
    pub open_listen_together: bool,
    pub volume_changed: Option<f32>,
    pub seek_changed: Option<f32>,
}

pub struct TrackDisplayMeta<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub source_subtitle: &'a str,
    pub active_lyric_lead: &'a str,
    pub active_lyric_rest: &'a str,
    pub is_playing: bool,
    pub is_liked: bool,
    pub star_rating: u8,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub progress_01: f32,
    pub elapsed_str: &'a str,
    pub duration_str: &'a str,
    pub volume_01: f32,
    pub full_disc_mode: bool,
    pub listen_together_active: bool,
}

/// Renders the natural, un-docked ReChord Vinyl Now Playing view that scales generously
/// to fill large 1080p/1440p monitors with ZERO wasted vertical middle void!
pub fn show_vinyl_now_playing(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    palette: &AdaptivePalette,
    meta: &TrackDisplayMeta<'_>,
    snap: &PipelineSnapshot,
    album_gl_tex: Option<glow::Texture>,
    badges: &HiResBadges,
    cassette: bool,
) -> NowPlayingActions {
    let mut actions = NowPlayingActions::default();
    let full_rect = ui.max_rect();

    // Responsive stage width: expands cleanly on wide monitors up to 960px instead of being stuck at 620px!
    let stage_w = (full_rect.width() * 0.90).clamp(480.0, 960.0);
    let stage_rect = Rect::from_center_size(
        full_rect.center(),
        Vec2::new(stage_w, full_rect.height()),
    );

    let pad_x = 28.0;
    let w = stage_rect.width();
    let h = stage_rect.height();

    // Reserve exact vertical space for the natural lower metadata + controls stack (298px)
    let lower_stack_h = 298.0;
    let hero_h = (h - lower_stack_h - 24.0).max(240.0);

    // 1. Hero Vinyl Platter + Rigid Outer-Edge Tonearm (scales generously to fill hero_h!)
    let (disc_r, disc_center) = if meta.full_disc_mode {
        // Leave room for upper-right gimbal (+1.12R) and right-hand circular glass rail (78px)
        let max_r_by_h = (hero_h * 0.47).clamp(115.0, 345.0);
        let max_r_by_w = ((w - pad_x * 2.0 - 96.0) / 2.25).clamp(115.0, 345.0);
        // 0.25 cm (9.45 px at 96 dpi) smaller so the disc never touches the
        // title card below it.
        const QUARTER_CM: f32 = 0.25 * 96.0 / 2.54;
        let r = (max_r_by_h.min(max_r_by_w) - QUARTER_CM).max(115.0);
        // Center platter slightly left-of-center so platter + gimbal + right rail sit harmoniously
        let cx = stage_rect.center().x - 46.0;
        // Extra top padding keeps the gimbal clear of the page header/search.
        let cy = stage_rect.top() + 53.0 + hero_h * 0.50;
        (r, Pos2::new(cx, cy))
    } else {
        let r = (hero_h * 0.56).min(w * 0.46).clamp(125.0, 340.0);
        let cx = stage_rect.left() + r * 0.52;
        let cy = stage_rect.top() + r * 0.58 + 4.0;
        (r, Pos2::new(cx, cy))
    };
    let disc_rect = Rect::from_center_size(disc_center, Vec2::splat(disc_r * 2.0));

    // 2. Right-Edge Vertical Glass Rail geometry (computed first so the
    // cassette hero can be fitted into the clear region left of the rail).
    let btn_diam = (disc_r * 0.21).clamp(42.0, 50.0);
    let btn_gap = 10.0;
    let total_rail_h = 7.0 * btn_diam + 6.0 * btn_gap;
    // Keep ~3/4 cm (≈28 px at 96 dpi) between the media buttons and the
    // tonearm: the gimbal's outer edge reaches ~1.156 R, the buttons' left
    // edge is rail_x - btn_diam/2. This round shifts the rail 1 cm right.
    const CM_RIGHT_SHIFT: f32 = 37.8; // 1 cm at 96 dpi
    let rail_x = (disc_center.x + disc_r * 1.18 + (28.0 + btn_diam * 0.5 - disc_r * 0.024).max(16.0) + CM_RIGHT_SHIFT)
        .min(stage_rect.right() - pad_x - btn_diam * 0.5);
    let rail_top = (disc_center.y - total_rail_h * 0.5)
        .max(stage_rect.top() + 24.0)
        .min(stage_rect.bottom() - lower_stack_h - total_rail_h - 8.0);

    let mut vinyl_child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(stage_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    vinyl_child.set_clip_rect(stage_rect);

    let album_cols = [
        palette.vinyl_primary,
        palette.vinyl_secondary,
        palette.vinyl_highlight,
    ];
    // The GPU shader owns the disc so every finish (picture disc included)
    // keeps its look and spins with the platter angle.
    if cassette {
        if let Some(prog) = paint_cassette(
            &mut vinyl_child,
            vinyl,
            Rect::from_min_max(
                Pos2::new(stage_rect.left(), stage_rect.top()),
                Pos2::new(stage_rect.right(), stage_rect.top() + hero_h),
            ),
            rail_x - btn_diam * 0.5 - 16.0,
            meta.progress_01,
            album_cols,
            album_gl_tex,
        ) {
            actions.seek_changed = Some(prog);
        }
    } else {
        vinyl.paint_disc_in_rect(
            &mut vinyl_child,
            disc_rect,
            None,
            None,
            album_cols,
            album_gl_tex,
        );
        vinyl.paint_rigid_tonearm(vinyl_child.painter(), disc_center, disc_r);
    }

    // Vinyl-only disc interaction (drag grooves to seek, click to customize).
    // In cassette mode the left spool owns the pointer instead.
    if !cassette {
        let disc_click_rect = disc_rect.intersect(stage_rect);
        let disc_resp = vinyl_child.interact(disc_click_rect, ui.id().with("vinyl_disc_tap"), Sense::click_and_drag()).on_hover_text("Drag vinyl grooves to seek · Click to customize appearance (16 styles)");
        if disc_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(pos) = disc_resp.interact_pointer_pos() { let r_norm = (pos - disc_center).length() / disc_r.max(1.0); actions.seek_changed = Some(((0.945 - r_norm) / (0.945 - 0.425)).clamp(0.0, 1.0)); }
        } else if disc_resp.clicked() { actions.open_vinyl_appearance = true; }
    }

    // 2. Right-Edge Vertical Glass Rail (7 circular controls, vertically centered beside the platter)
    let rail_buttons = [
        (IconKind::LayoutSwitch, "Switch Layout (Vinyl / Poster / Cassette)"),
        (IconKind::MoreDots, "More Options"),
        (
            if meta.is_liked {
                IconKind::HeartFilled
            } else {
                IconKind::HeartOutline
            },
            "Favorite",
        ),
        (IconKind::PrevTrack, "Previous Track"),
        (
            if meta.is_playing {
                IconKind::Pause
            } else {
                IconKind::Play
            },
            "Play / Pause (releases USB DAC when paused)",
        ),
        (IconKind::NextTrack, "Next Track"),
        (IconKind::SlidersEq, "Parametric EQ (Peace GUI)"),
    ];

    crate::ui::glass_shell::capture_live_glass_tier(ui.painter());
    for (idx, (icon, tooltip)) in rail_buttons.iter().enumerate() {
        let cy = rail_top + idx as f32 * (btn_diam + btn_gap) + btn_diam * 0.5;
        let btn_rect = Rect::from_center_size(Pos2::new(rail_x, cy), Vec2::splat(btn_diam));
        let resp = ui
            .interact(btn_rect, ui.id().with(("rail_btn", idx)), Sense::click())
            .on_hover_text(*tooltip);

        let is_active_btn = (idx == 2 && meta.is_liked) || (idx == 6 && snap.peq_active);
        crate::ui::glass_shell::paint_glass_circle(
            ui.painter(),
            btn_rect.center(),
            btn_diam * 0.5,
            is_active_btn,
            resp.hovered(),
            palette.accent,
        );
        draw_icon(ui.painter(), *icon, btn_rect.center(), 13.0, palette.accent);

        if resp.clicked() {
            match idx {
                0 => {}
                1 => actions.open_overflow_menu = true,
                2 => actions.toggle_like = true,
                3 => actions.prev_track = true,
                4 => actions.toggle_play = true,
                5 => actions.next_track = true,
                6 => actions.open_peq = true,
                _ => {}
            }
        }

        // Switch-layout button: a dropdown with all three faces (the active
        // one included) so a user can always back out of a switch.
        if idx == 0 {
            let popup_id = ui.id().with("layout_menu_popup");
            let current = if cassette {
                crate::ui::PlayerLayout::Cassette
            } else {
                crate::ui::PlayerLayout::Vinyl
            };
            if let Some(lay) = crate::ui::layout_menu(
                ui,
                popup_id,
                &resp,
                current,
                palette.button_fill,
                palette.accent,
            ) {
                actions.set_layout = Some(lay);
            }
        }
    }

    // 3. Natural Lower Metadata + Controls Stack (anchored cleanly directly below the hero platter!)
    let content_w = (w - pad_x * 2.0).min(720.0);
    let content_left = stage_rect.center().x - content_w * 0.5;
    let content_right = content_left + content_w;
    let meta_top = (disc_rect.bottom() + 18.0).min(stage_rect.bottom() - lower_stack_h);
    let painter = ui.painter().clone();

    painter.text(
        Pos2::new(content_left, meta_top),
        Align2::LEFT_TOP,
        meta.title,
        FontId::proportional(25.0),
        palette.accent,
    );
    painter.text(
        Pos2::new(content_left, meta_top + 32.0),
        Align2::LEFT_TOP,
        meta.artist,
        FontId::proportional(15.5),
        palette.accent_soft,
    );
    painter.text(
        Pos2::new(content_left, meta_top + 53.0),
        Align2::LEFT_TOP,
        meta.source_subtitle,
        FontId::proportional(12.0),
        palette.accent_soft.gamma_multiply(0.82),
    );

    // Interactive 1-5 Star Rating Row
    let star_y = meta_top + 79.0;
    for s in 1..=5_u8 {
        let sx = content_left + 8.0 + (s - 1) as f32 * 22.0;
        let srect = Rect::from_center_size(Pos2::new(sx, star_y), Vec2::splat(20.0));
        let sresp = ui
            .interact(srect, ui.id().with(("np_star", s)), Sense::click())
            .on_hover_text(format!("Rate {s} / 5 stars"));
        let filled = s <= meta.star_rating;
        let col = if filled {
            Color32::from_rgb(245, 200, 74)
        } else {
            Color32::from_gray(115)
        };
        draw_icon(&painter,
            if filled {
                IconKind::StarFilled
            } else {
                IconKind::StarOutline
            },
            srect.center(),
            8.5,
            col,
        );
        if sresp.clicked() {
            actions.set_star_rating = Some(if meta.star_rating == s { 0 } else { s });
        }
    }

    // Live Synced Lyric Preview
    let lyric_y = meta_top + 97.0;
    let lyric_rect = Rect::from_min_size(Pos2::new(content_left, lyric_y), Vec2::new(content_w, 24.0));
    if ui
        .interact(lyric_rect, ui.id().with("np_lyric_preview"), Sense::click())
        .on_hover_text("Toggle Synced Lyrics Side Panel")
        .clicked()
    {
        actions.toggle_lyrics_drawer = true;
    }
    let lead_galley = painter.layout_no_wrap(
        meta.active_lyric_lead.to_string(),
        FontId::proportional(15.5),
        palette.accent,
    );
    let lead_w = lead_galley.size().x;
    painter.galley(Pos2::new(content_left, lyric_y), lead_galley, palette.accent);
    painter.text(
        Pos2::new(content_left + lead_w + 5.0, lyric_y),
        Align2::LEFT_TOP,
        format!("{}  ›", meta.active_lyric_rest),
        FontId::proportional(15.5),
        palette.accent_soft.gamma_multiply(0.75),
    );

    // TRACK PROGRESS BAR BANNED ON VINYL VIEW (v0.93 DO NOT DO rule).
    let _ = (meta.progress_01, meta.elapsed_str, meta.duration_str);

    // 5. Centered Audio Telemetry Strip (Clickable -> Audio Pipeline)
    let tech_y = meta_top + 158.0;
    let tech_rect = Rect::from_center_size(
        Pos2::new(stage_rect.center().x, tech_y),
        Vec2::new(content_w, 20.0),
    );
    if ui
        .interact(tech_rect, ui.id().with("tech_strip"), Sense::click())
        .on_hover_text("Inspect Live Audio Pipeline")
        .clicked()
    {
        actions.open_audio_pipeline = true;
    }
    painter.text(
        tech_rect.center(),
        Align2::CENTER_CENTER,
        snap.tech_strip_line(),
        FontId::proportional(12.0),
        Color32::from_gray(205),
    );

    // 6. Speaker-Flanked Volume Bar
    let slider_y = meta_top + 186.0;
    draw_icon(&painter,
        IconKind::SpeakerLow,
        Pos2::new(content_left + 8.0, slider_y),
        8.5,
        palette.accent_soft,
    );
    draw_icon(&painter,
        IconKind::SpeakerHigh,
        Pos2::new(content_right - 8.0, slider_y),
        9.5,
        palette.accent_soft,
    );
    let bar_rect = Rect::from_min_max(
        Pos2::new(content_left + 26.0, slider_y - 4.0),
        Pos2::new(content_right - 26.0, slider_y + 4.0),
    );
    let bar_interact = ui.interact(
        bar_rect.expand(6.0),
        ui.id().with("vol_bar"),
        Sense::click_and_drag(),
    );
    painter.rect_filled(bar_rect, CornerRadius::same(4), palette.button_fill);
    let fill_w = bar_rect.width() * meta.volume_01.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height())),
        CornerRadius::same(4),
        palette.accent,
    );
    if (bar_interact.clicked() || bar_interact.dragged())
        && bar_interact.interact_pointer_pos().is_some()
    {
        let px = bar_interact.interact_pointer_pos().unwrap().x;
        actions.volume_changed = Some(((px - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0));
    }

    // 7. Quality Tier Badge + Official Hi-Res AUDIO Logo (v0.94 DO NOT DO rule:
    // NEVER print "Hi-Res Lossless" next to the Hi-Res logo — print score only!)
    let badge_y = meta_top + 212.0;
    let (score, headline) = snap.fidelity_score();
    let hi_res = snap.is_hi_res();
    let score_text = if hi_res { format!("{score}/100 ({headline})") } else { format!("{} \u{00b7} {score}/100 ({headline})", snap.quality_tier_label()) };
    let text_color = if score >= 98 { Color32::from_rgb(92, 224, 148) } else { Color32::from_gray(175) };
    let galley = painter.layout_no_wrap(score_text, FontId::proportional(12.0), text_color);
    let (logo_size, gap) = (22.0, 8.0);
    let total_w = if hi_res { logo_size + gap + galley.size().x } else { galley.size().x };
    let start_x = stage_rect.center().x - total_w / 2.0;
    if ui.interact(Rect::from_min_size(Pos2::new(start_x, badge_y - 10.0), Vec2::new(total_w.max(1.0), 20.0)), ui.id().with("hires_badge"), Sense::click()).on_hover_text("Open Audio Pipeline").clicked() { actions.open_audio_pipeline = true; }
    if hi_res {
        badges.put_audio_at(ui, Rect::from_min_size(Pos2::new(start_x, badge_y - logo_size / 2.0), Vec2::splat(logo_size)));
        painter.galley(Pos2::new(start_x + logo_size + gap, badge_y - galley.size().y / 2.0), galley, text_color);
    } else { painter.galley(Pos2::new(start_x, badge_y - galley.size().y / 2.0), galley, text_color); }

    // 8. Natural 5-Icon Now Playing Dock:
    //    Lyrics | Shuffle (true icon) | Audio Output DAC | Repeat (3-state cycling icon) | Queue
    let dock_y = meta_top + 244.0;
    let center_icon = if snap.is_external_usb_dac {
        IconKind::Headphones
    } else {
        IconKind::Cast
    };
    let repeat_icon = IconKind::from_repeat_mode(meta.repeat_mode);
    let dock_span = content_w.min(540.0);
    let dock_left = stage_rect.center().x - dock_span * 0.5;

    let dock_items = [
        (dock_left + dock_span * 0.08, IconKind::LyricsBubble, "Toggle Synced Lyrics", false),
        (
            dock_left + dock_span * 0.29,
            IconKind::Shuffle,
            if meta.shuffle { "Shuffle: ON" } else { "Shuffle: OFF" },
            meta.shuffle,
        ),
        (
            stage_rect.center().x,
            center_icon,
            "Audio Output, External USB DAC & Listen Together",
            snap.is_external_usb_dac,
        ),
        (
            dock_left + dock_span * 0.71,
            repeat_icon,
            meta.repeat_mode.label(),
            meta.repeat_mode != RepeatMode::Off,
        ),
        (dock_left + dock_span * 0.92, IconKind::QueueList, "Toggle Play Queue", false),
    ];

    for (idx, (x, icon, tip, active)) in dock_items.iter().enumerate() {
        let r = Rect::from_center_size(Pos2::new(*x, dock_y), Vec2::splat(40.0));
        let resp = ui
            .interact(r, ui.id().with(("dock_btn", idx)), Sense::click())
            .on_hover_text(*tip);
        let col = if resp.hovered() {
            Color32::WHITE
        } else if *active {
            palette.accent
        } else {
            palette.accent.gamma_multiply(0.70)
        };
        draw_icon(&painter, *icon, r.center(), 13.0, col);
        if *active && (idx == 1 || idx == 3) {
            painter.circle_filled(Pos2::new(*x, dock_y + 16.0), 2.5, palette.accent);
        }
        if resp.clicked() {
            match idx {
                0 => actions.toggle_lyrics_drawer = true,
                1 => actions.toggle_shuffle = true,
                2 => actions.open_audio_output = true,
                3 => actions.cycle_repeat = true,
                4 => actions.toggle_queue_drawer = true,
                _ => {}
            }
        }
    }

    // 9. Active Output Device Label + Listen Together Indicator
    let dev_y = meta_top + 276.0;
    let dev_rect = Rect::from_center_size(
        Pos2::new(stage_rect.center().x, dev_y),
        Vec2::new(content_w, 22.0),
    );
    if ui
        .interact(dev_rect, ui.id().with("active_dac_label"), Sense::click())
        .on_hover_text("Change Audio Output / External USB DAC / Listen Together")
        .clicked()
    {
        actions.open_audio_output = true;
    }
    let lock_suffix = if snap.backend.is_exclusive() && !snap.exclusive_lock_held {
        "  (DAC Released for OS Audio)"
    } else if meta.listen_together_active {
        "  ·  Listen Together Live"
    } else {
        ""
    };
    painter.text(
        dev_rect.center(),
        Align2::CENTER_CENTER,
        format!("{}{}", snap.device_name, lock_suffix),
        FontId::proportional(13.0),
        palette.accent_soft,
    );

    actions
}

/// The cassette deck hero, modelled on assets/quality/cassette.png: two
/// flange reels on the cut-out deck mechanism (`flanges_mechanism.png`).
/// Every spool face is painted by the vinyl GPU shader (all 16 finishes, the
/// album art and the platter spin), then the rotating three-spoke flange
/// windows expose near-black tape-chamber gaps with live grooved tape, the
/// brushed metal rims and the fixed hub with its keyed slots and open hole.
fn paint_cassette(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    hero: Rect,
    clear_right: f32,
    progress: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) -> Option<f32> {
    use crate::ui::vinyl_renderer::{
        apply_left_spool_drag_rewind, cassette_spool_radii, CASSETTE_TAPE_MAX_R,
        CASSETTE_TAPE_MIN_R,
    };
    const IMG_W: f32 = 1024.0;
    const IMG_H: f32 = 576.0;
    const SRC_W: f32 = 2720.0;
    const SRC_H: f32 = 1530.0;
    // Visible alpha bounds of the cut-out photo inside the 1024x576 asset.
    const VIS_X0: f32 = 5.0;
    const VIS_X1: f32 = 903.0;
    const FLANGES_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");

    // Rotating flange / tape geometry, in units of the flange radius R.
    const CORE_R: f32 = 0.455;
    // Flange spokes carry the album art; wider spokes show more of it.
    const SPOKE_DEG: f32 = 60.0;
    const RIM_INNER_R: f32 = 0.94;
    const TAPE_FULL_R: f32 = 0.905;
    const HUB_R: f32 = 0.072;

    let tex = crate::ui::glass_shell::embedded_texture(ui.ctx(), "flanges_mechanism", FLANGES_PNG)?;
    let p = ui.painter().clone();

    // Sized from the stage WIDTH only (the stage width is identical in
    // Classic and Mobile) so both shells render the cassette at exactly the
    // same size, 10% larger than before. The clear-right cap below keeps it
    // off the media rail, and the height clamp only guards tiny windows.
    let mut scale = (hero.width() / IMG_W) * 0.96 * 0.8 * 1.10;
    scale = scale.min(hero.height() / IMG_H);
    let avail_w = (clear_right - hero.left()).max(64.0);
    let vis_w = (VIS_X1 - VIS_X0) / IMG_W * IMG_W * scale;
    if vis_w > avail_w {
        scale *= avail_w / vis_w;
    }
    let img_w = IMG_W * scale;
    let img_h = IMG_H * scale;
    // Centre the visible (opaque) photo bounds in the rail-free stage region,
    // 1 cm right of that centre this round (the rail also moved 1 cm, so the
    // cassette rides along), never crossing the media rail.
    let vis_center_in_img = (VIS_X0 + VIS_X1) * 0.5 / IMG_W;
    let vis_w_final = (VIS_X1 - VIS_X0) * scale;
    let region_center_x = (hero.left() + clear_right) * 0.5 + 37.8 * 0.5;
    let img_left = (region_center_x - vis_center_in_img * img_w)
        .min(clear_right - vis_w_final - 4.0)
        .max(hero.left());
    let img_rect = Rect::from_min_size(
        Pos2::new(img_left, hero.center().y - img_h * 0.5),
        Vec2::new(img_w, img_h),
    );

    // The cut-out mechanism render exactly as supplied (own alpha, no backdrop).
    p.image(
        tex.id(),
        img_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    let src = img_w / SRC_W;
    let spool_pos = |sx: f32, sy: f32| {
        Pos2::new(
            img_rect.left() + sx / SRC_W * img_w,
            img_rect.top() + sy / SRC_H * img_h,
        )
    };
    let spool_r = 470.0 * src;
    let core_r = spool_r * CORE_R;
    let rim_inner_r = spool_r * RIM_INNER_R;

    // Tape transfers from the left spool to the right as the song plays.
    let (left_wound, right_wound) = cassette_spool_radii(progress);
    // Three art spokes centred every 120°; the gaps between them show the tape.
    // Each flange is 2px wider on each side (4px per flange, measured at the
    // rim), so the art gains a little on every spoke.
    let flange_widen = 2.0 / rim_inner_r;
    let gap_half = (60.0_f32 - SPOKE_DEG * 0.5).to_radians() - flange_widen;

    for (sx, sy, phase, wound) in [
        (745.0_f32, 747.0_f32, 0.0_f32, left_wound),
        (1934.0, 745.0, 1.3, right_wound),
    ] {
        let c = spool_pos(sx, sy);
        // Continuous, never-wrapping spin: a multiplier of the wrapped
        // platter angle snapped back once a revolution, now it just turns.
        let spin = vinyl.spin_accum_rad * 2.5 + phase;

        // Opaque dark backing so translucent finishes never reveal the baked
        // photo art underneath the GPU disc.
        p.circle_filled(c, spool_r, Color32::from_rgb(13, 14, 18));

        // Spool face: the album-art / finish disc from the shared vinyl shader,
        // spinning with the platter like every other vinyl surface.
        vinyl.paint_disc_in_rect(
            ui,
            Rect::from_center_size(c, Vec2::splat(spool_r * 2.0)),
            None,
            Some(spin),
            album_cols,
            album_gl_tex,
        );

        // Wound-tape visual radius: the spec radii [0.36, 0.62] map linearly
        // onto the visible tape ring [core edge, ~0.905 R] like the video reel.
        let t_wound = ((wound - CASSETTE_TAPE_MIN_R) / (CASSETTE_TAPE_MAX_R - CASSETTE_TAPE_MIN_R))
            .clamp(0.0, 1.0);
        let tape_r = spool_r * (CORE_R + (TAPE_FULL_R - CORE_R) * t_wound);

        // Window gaps between the rotating art spokes: the empty chamber is
        // near-black, the wound magnetic tape a warm film reel with fine
        // concentric windings - draining on the left, growing on the right.
        let mut chamber_mesh = egui::Mesh::default();
        let mut tape_mesh = egui::Mesh::default();
        let mut lip_mesh = egui::Mesh::default();
        for k in 0..3 {
            let gap_center =
                spin + k as f32 * std::f32::consts::TAU / 3.0 + std::f32::consts::FRAC_PI_3;
            let a0 = gap_center - gap_half;
            let a1 = gap_center + gap_half;
            if tape_r < rim_inner_r - 0.5 {
                // Chamber: soft radial falloff from the tape edge to the rim.
                let mid = tape_r + (rim_inner_r - tape_r) * 0.45;
                push_annular_sector(
                    &mut chamber_mesh,
                    c,
                    tape_r,
                    mid,
                    a0,
                    a1,
                    Color32::from_rgb(5, 5, 7),
                    16,
                );
                push_annular_sector(
                    &mut chamber_mesh,
                    c,
                    mid,
                    rim_inner_r,
                    a0,
                    a1,
                    Color32::from_rgb(12, 12, 15),
                    16,
                );
            }
            if t_wound > 0.001 && tape_r > core_r + 0.5 {
                // Fine windings: alternating groove edges in warm tape brown,
                // brighter toward the outside where the reel catches light.
                const BANDS: usize = 46;
                for idx in 0..BANDS {
                    let t0 = idx as f32 / BANDS as f32;
                    let t1 = (idx + 1) as f32 / BANDS as f32;
                    let r0 = core_r + (tape_r - core_r) * t0;
                    let r1 = core_r + (tape_r - core_r) * t1;
                    let ring = idx as f32;
                    let hash = ((ring * 12.9898 + 4.1414).sin() * 43758.5453)
                        .fract()
                        .abs();
                    let sheen = 0.45 + 0.55 * t0;
                    let base = if idx % 2 == 0 { 30.0 } else { 88.0 };
                    let l = (base + hash * 30.0) * sheen;
                    let col = Color32::from_rgb(
                        (l * 1.18).min(255.0) as u8,
                        (l * 0.96).min(255.0) as u8,
                        (l * 0.76).min(255.0) as u8,
                    );
                    push_annular_sector(&mut tape_mesh, c, r0, r1, a0, a1, col, 14);
                }
                // Bright outer winding lip so the reel's edge reads clearly.
                push_annular_sector(
                    &mut lip_mesh,
                    c,
                    tape_r - (spool_r * 0.012).max(1.2),
                    tape_r,
                    a0,
                    a1,
                    Color32::from_rgba_unmultiplied(214, 200, 168, 190),
                    14,
                );
            }
        }
        p.add(egui::Shape::mesh(chamber_mesh));
        if !tape_mesh.vertices.is_empty() {
            p.add(egui::Shape::mesh(tape_mesh));
            p.add(egui::Shape::mesh(lip_mesh));
        }

        // Core boundary ring (separates the art core from the tape chamber).
        p.circle_stroke(
            c,
            core_r,
            Stroke::new((spool_r * 0.012).max(1.0), Color32::from_rgb(22, 22, 27)),
        );
        p.circle_stroke(
            c,
            core_r + (spool_r * 0.008).max(1.0),
            Stroke::new(1.0, Color32::from_white_alpha(20)),
        );

        // Brushed metal rim ring and the fixed hub (never rotates; open hole).
        paint_cassette_rim(&p, c, rim_inner_r, spool_r);
        paint_cassette_hub(&p, c, spool_r * HUB_R);
    }

    // Spinning the left spool rewinds, one CCW turn = 25% of the track.
    let left_c = spool_pos(745.0, 747.0);
    let seek_id = ui.id().with("cassette_seek");
    let resp = ui
        .interact(
            Rect::from_center_size(left_c, Vec2::splat(spool_r * 2.0)),
            seek_id,
            Sense::click_and_drag(),
        )
        .on_hover_text("Spin the left spool to rewind");
    let angle_at = |pos: Pos2| (pos - left_c).angle();
    let mut seek = None;
    let st_key = seek_id.with("state");
    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            ui.data_mut(|d| d.insert_temp(st_key, (angle_at(pos), progress)));
        }
    }
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let a = angle_at(pos);
            if let Some((prev, prog)) = ui.data(|d| d.get_temp::<(f32, f32)>(st_key)) {
                let (np, _) = apply_left_spool_drag_rewind(prog, prev, a);
                seek = Some(np);
                ui.data_mut(|d| d.insert_temp(st_key, (a, np)));
            }
        }
    }
    seek
}

/// Appends an annular sector to a vertex-coloured mesh (no texture).
fn push_annular_sector(
    mesh: &mut egui::Mesh,
    c: Pos2,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
    color: Color32,
    steps: usize,
) {
    let base = mesh.vertices.len() as u32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = a0 + (a1 - a0) * t;
        let (s, co) = a.sin_cos();
        let dir = Vec2::new(co, s);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: c + dir * r0,
            uv: Pos2::ZERO,
            color,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: c + dir * r1,
            uv: Pos2::ZERO,
            color,
        });
    }
    for i in 0..steps {
        let b = base + i as u32 * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 2, b + 3);
    }
}

/// Brushed-metal flange rim (`r_in..r_out`) with a soft top-left key light and
/// beveled inner/outer edges.
fn paint_cassette_rim(p: &egui::Painter, c: Pos2, r_in: f32, r_out: f32) {
    const STEPS: usize = 96;
    const PROFILE: [(f32, f32); 6] = [
        (0.0, 0.52),
        (0.14, 0.88),
        (0.44, 1.12),
        (0.72, 0.98),
        (0.90, 0.78),
        (1.0, 0.50),
    ];
    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        let (s, co) = a.sin_cos();
        let dir = Vec2::new(co, s);
        // Broad specular lobe from the upper-left in screen (y-down) coords
        // plus a fine brushed-metal ripple.
        let light = 0.84 + 0.24 * (a + 2.25).cos() + 0.045 * (a * 7.0).sin();
        for &(t, prof) in &PROFILE {
            let r = r_in + (r_out - r_in) * t;
            let f = (prof * light).clamp(0.30, 1.32);
            let col = Color32::from_rgb(
                (160.0 * f).min(255.0) as u8,
                (164.0 * f).min(255.0) as u8,
                (173.0 * f).min(255.0) as u8,
            );
            mesh.vertices.push(egui::epaint::Vertex {
                pos: c + dir * r,
                uv: Pos2::ZERO,
                color: col,
            });
        }
    }
    let lay = PROFILE.len() as u32;
    let steps = STEPS as u32;
    for i in 0..steps {
        for j in 0..lay - 1 {
            let a = i * lay + j;
            let b = a + lay;
            mesh.add_triangle(a, b, a + 1);
            mesh.add_triangle(a + 1, b, b + 1);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.circle_stroke(c, r_in, Stroke::new(1.0, Color32::from_rgb(22, 23, 28)));
    p.circle_stroke(c, r_out - 0.8, Stroke::new(1.2, Color32::from_rgb(18, 19, 23)));
}

/// Fixed centre hub: silver cap, three fixed keyed slots and an open black
/// spindle hole (the mechanism never rotates and the hole is never covered).
fn paint_cassette_hub(p: &egui::Painter, c: Pos2, r: f32) {
    p.circle_filled(c, r, Color32::from_rgb(92, 95, 103));
    p.circle_filled(c, r * 0.88, Color32::from_rgb(188, 191, 199));
    p.circle_filled(
        c + Vec2::new(-r * 0.16, -r * 0.18),
        r * 0.58,
        Color32::from_rgb(218, 221, 228),
    );
    for a in [std::f32::consts::PI, -0.96_f32, 1.66_f32] {
        let (s, co) = a.sin_cos();
        let dir = Vec2::new(co, s);
        p.line_segment(
            [c + dir * (r * 0.26), c + dir * (r * 0.88)],
            Stroke::new(
                (r * 0.24).max(1.2),
                Color32::from_rgba_unmultiplied(56, 58, 68, 235),
            ),
        );
    }
    p.circle_filled(c, r * 0.34, Color32::from_rgb(5, 6, 9));
    p.circle_stroke(
        c,
        r * 0.34,
        Stroke::new((r * 0.07).max(0.8), Color32::from_rgb(38, 40, 48)),
    );
}
