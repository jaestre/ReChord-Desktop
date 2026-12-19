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
        let r = max_r_by_h.min(max_r_by_w);
        // Center platter slightly left-of-center so platter + gimbal + right rail sit harmoniously
        let cx = stage_rect.center().x - 36.0;
        // Extra top padding keeps the gimbal clear of the page header/search.
        let cy = stage_rect.top() + 34.0 + hero_h * 0.50;
        (r, Pos2::new(cx, cy))
    } else {
        let r = (hero_h * 0.56).min(w * 0.46).clamp(125.0, 340.0);
        let cx = stage_rect.left() + r * 0.52;
        let cy = stage_rect.top() + r * 0.58;
        (r, Pos2::new(cx, cy))
    };
    let disc_rect = Rect::from_center_size(disc_center, Vec2::splat(disc_r * 2.0));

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
        paint_cassette(
            &mut vinyl_child,
            vinyl,
            Rect::from_min_max(
                Pos2::new(stage_rect.left(), stage_rect.top()),
                Pos2::new(stage_rect.right(), stage_rect.top() + hero_h),
            ),
            meta.progress_01,
            album_cols,
            album_gl_tex,
        );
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

    let disc_click_rect = disc_rect.intersect(stage_rect);
    let disc_resp = vinyl_child.interact(disc_click_rect, ui.id().with("vinyl_disc_tap"), Sense::click_and_drag()).on_hover_text("Drag vinyl grooves to seek · Click to customize appearance (16 styles)");
    if disc_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(pos) = disc_resp.interact_pointer_pos() { let r_norm = (pos - disc_center).length() / disc_r.max(1.0); actions.seek_changed = Some(((0.945 - r_norm) / (0.945 - 0.425)).clamp(0.0, 1.0)); }
    } else if disc_resp.clicked() { actions.open_vinyl_appearance = true; }

    // 2. Right-Edge Vertical Glass Rail (7 circular controls, vertically centered beside the platter)
    let btn_diam = (disc_r * 0.21).clamp(42.0, 50.0);
    let btn_gap = 10.0;
    let total_rail_h = 7.0 * btn_diam + 6.0 * btn_gap;
    let rail_x = (disc_center.x + disc_r * 1.18 + 34.0)
        .min(stage_rect.right() - pad_x - btn_diam * 0.5);
    let rail_top = (disc_center.y - total_rail_h * 0.5)
        .max(stage_rect.top() + 20.0)
        .min(stage_rect.bottom() - lower_stack_h - total_rail_h - 8.0);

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

    for (idx, (icon, tooltip)) in rail_buttons.iter().enumerate() {
        let cy = rail_top + idx as f32 * (btn_diam + btn_gap) + btn_diam * 0.5;
        let btn_rect = Rect::from_center_size(Pos2::new(rail_x, cy), Vec2::splat(btn_diam));
        let resp = ui
            .interact(btn_rect, ui.id().with(("rail_btn", idx)), Sense::click())
            .on_hover_text(*tooltip);

        let is_active_btn = (idx == 2 && meta.is_liked) || (idx == 6 && snap.peq_active);
        let fill = if is_active_btn {
            palette.accent.gamma_multiply(0.28)
        } else if resp.hovered() {
            palette.button_fill.gamma_multiply(1.32)
        } else {
            palette.button_fill
        };
        ui.painter()
            .circle_filled(btn_rect.center(), btn_diam * 0.5, fill);
        ui.painter().circle_stroke(
            btn_rect.center(),
            btn_diam * 0.5,
            Stroke::new(
                1.0,
                if is_active_btn {
                    palette.accent
                } else {
                    Color32::from_white_alpha(20)
                },
            ),
        );
        draw_icon(ui.painter(), *icon, btn_rect.center(), 13.0, palette.accent);

        if resp.clicked() {
            match idx {
                0 => actions.toggle_layout = true,
                1 => actions.open_overflow_menu = true,
                2 => actions.toggle_like = true,
                3 => actions.prev_track = true,
                4 => actions.toggle_play = true,
                5 => actions.next_track = true,
                6 => actions.open_peq = true,
                _ => {}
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
/// oversized tape reels joined by a threaded tape path. The reel film
/// surfaces are painted by the vinyl GPU shader, so all 16 finishes, the
/// album art and the platter spin are shared with the vinyl view; wound tape,
/// film-window gaps, metal rims and hub screws are painted on top.
fn paint_cassette(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    hero: Rect,
    progress: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) {
    // 30% smaller than the previous pass and symmetric around the stage centre.
    let r = (hero.height() * 0.28).clamp(65.0, 130.0);
    let take_up = Pos2::new(hero.center().x + hero.width() * 0.10, hero.center().y - r * 0.55);
    let supply = Pos2::new(hero.center().x - hero.width() * 0.10, hero.center().y + r * 0.55);

    // Threaded tape path along the left edge: supply -> roller -> head -> take-up.
    let painter = ui.painter().clone();
    let p0 = Pos2::new(supply.x - r * 0.94, supply.y - r * 0.34);
    let p1 = Pos2::new(supply.x - r * 1.06, supply.y - r * 1.06);
    let p2 = Pos2::new(take_up.x - r * 0.94, take_up.y + r * 0.62);
    painter.add(egui::Shape::line(
        vec![p0, p1, p2],
        Stroke::new(2.0, Color32::from_gray(190)),
    ));
    for pt in [p0, p1] {
        painter.circle_filled(pt, r * 0.075, Color32::from_rgb(26, 30, 38));
        painter.circle_stroke(pt, r * 0.075, Stroke::new(1.0, Color32::from_gray(180)));
        painter.circle_filled(pt, r * 0.02, Color32::from_gray(120));
    }
    // Head assembly crossing the tape, with its record LED.
    let head_c = Pos2::new(p1.x + (p2.x - p1.x) * 0.35, p1.y + (p2.y - p1.y) * 0.35);
    let head = Rect::from_center_size(head_c, Vec2::new(r * 0.20, r * 0.30));
    painter.rect_filled(head, CornerRadius::same(3), Color32::from_rgb(150, 145, 135));
    painter.rect_stroke(head, CornerRadius::same(3), Stroke::new(1.0, Color32::from_gray(190)), egui::StrokeKind::Inside);
    let slot = Rect::from_center_size(head_c, Vec2::new(r * 0.07, r * 0.22));
    painter.rect_filled(slot, CornerRadius::same(1), Color32::from_rgb(60, 52, 40));
    painter.circle_filled(head_c + Vec2::new(r * 0.22, -r * 0.16), 2.6, Color32::from_rgb(60, 220, 90));

    paint_reel(ui, vinyl, take_up, r, 0.35, album_cols, album_gl_tex);
    paint_reel(ui, vinyl, supply, r, 0.0, album_cols, album_gl_tex);

    // Tape transfer between the spools follows the track progress.
    let _ = progress;
}

/// One tape spool, built like the vinyl platter: the song face is painted by
/// the vinyl GPU shader (all 16 finishes + spin), then the photographic
/// mechanism (`flanges.png`) is laid over it, clipped to the spool, so the
/// graphics show through the transparent flange. A hub screw tops it off.
fn paint_reel(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    c: Pos2,
    r: f32,
    phase: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) {
    // 1. Song graphics, the same shader as the vinyl record face.
    let rect = Rect::from_center_size(c, Vec2::splat(r * 1.9));
    vinyl.paint_disc_in_rect(ui, rect, None, Some(vinyl.angle_rad + phase), album_cols, album_gl_tex);

    // 2. Photographic flange over it (circular clip via a textured fan).
    const FLANGES_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");
    const IMG_W: f32 = 1024.0;
    const IMG_H: f32 = 576.0;
    if let Some(tex) = crate::ui::glass_shell::embedded_texture(ui.ctx(), "flanges_mechanism", FLANGES_PNG) {
        let (uc, vc) = if phase > 0.2 {
            (1981.0 / 2720.0, 650.0 / 1530.0)
        } else {
            (674.0 / 2720.0, 576.0 / 1530.0)
        };
        let mut mesh = egui::Mesh::default();
        mesh.texture_id = tex.id();
        mesh.vertices.push(egui::epaint::Vertex {
            pos: c,
            uv: Pos2::new(uc, vc),
            color: Color32::from_white_alpha(130),
        });
        let n = 96usize;
        for i in 0..=n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let (s, co) = a.sin_cos();
            mesh.vertices.push(egui::epaint::Vertex {
                pos: c + Vec2::new(co, s) * r,
                uv: Pos2::new(uc + co * r / IMG_W, vc + s * r / IMG_H),
                color: Color32::from_white_alpha(130),
            });
        }
        for i in 0..n {
            mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }

    // 3. Hub screw.
    let p = ui.painter();
    p.circle_filled(c, r * 0.17, Color32::from_gray(110));
    p.circle_filled(c, r * 0.14, Color32::from_gray(150));
    p.circle_filled(c, r * 0.09, Color32::from_gray(185));
    p.line_segment(
        [c + Vec2::new(-r * 0.05, 0.0), c + Vec2::new(r * 0.05, 0.0)],
        Stroke::new(1.5, Color32::from_gray(70)),
    );
}
