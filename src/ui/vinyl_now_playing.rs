use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::audio::player_controller::RepeatMode;
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::glass_shell::truncate_to_width;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::now_playing_layout::{
    compute_now_playing_metrics, CASSETTE_SRC_H, CASSETTE_SRC_W,
};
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

/// Renders the responsive ReChord Vinyl & Cassette Now Playing view, scaling cleanly
/// from 1024x720 split windows up to 1440p, ultrawide, and 60" 4K TVs while keeping
/// the hero centered with the Search bar and disjoint from both header and title card.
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

    // Header-safe canvas: begins strictly below `page_header` (Classic) or `mobile_header` (Mobile).
    let canvas = ui.available_rect_before_wrap();
    let m = compute_now_playing_metrics(canvas, meta.full_disc_mode);
    let s = m.s;

    let disc_r = m.vinyl_radius;
    let disc_center = m.vinyl_center;
    let disc_rect = Rect::from_center_size(disc_center, Vec2::splat(disc_r * 2.0));

    let (meta_top, rail_x, rail_top) = if cassette {
        (m.cassette_meta_top, m.cassette_rail_x, m.cassette_rail_top)
    } else {
        (m.vinyl_meta_top, m.vinyl_rail_x, m.vinyl_rail_top)
    };

    // Clip hero child strictly to the upper hero band so even cropped corner-platter mode
    // (`!full_disc_mode`) can never bleed into the Search bar above or Title card below.
    let hero_clip = if cassette || meta.full_disc_mode {
        canvas
    } else {
        Rect::from_min_max(canvas.min, Pos2::new(canvas.right(), (meta_top - 8.0 * s).max(canvas.top() + 32.0)))
    };
    let mut vinyl_child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(canvas)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    vinyl_child.set_clip_rect(hero_clip);

    let album_cols = [
        palette.vinyl_primary,
        palette.vinyl_secondary,
        palette.vinyl_highlight,
    ];

    if cassette {
        if let Some(prog) = paint_cassette(
            &mut vinyl_child,
            vinyl,
            m.cassette_img_rect,
            s,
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

    if !cassette {
        let disc_click_rect = disc_rect.intersect(hero_clip);
        let disc_resp = vinyl_child
            .interact(
                disc_click_rect,
                ui.id().with("vinyl_disc_tap"),
                Sense::click_and_drag(),
            )
            .on_hover_text("Drag vinyl grooves to seek · Click to customize appearance (16 styles)");
        if disc_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(pos) = disc_resp.interact_pointer_pos() {
                let r_norm = (pos - disc_center).length() / disc_r.max(1.0);
                actions.seek_changed = Some(((0.945 - r_norm) / (0.945 - 0.425)).clamp(0.0, 1.0));
            }
        } else if disc_resp.clicked() {
            actions.open_vinyl_appearance = true;
        }
    }

    // 2. Right-Edge Vertical Glass Rail (7 circular controls, scaled with viewport `s`)
    let btn_diam = m.btn_diam;
    let btn_gap = m.btn_gap;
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
        draw_icon(ui.painter(), *icon, btn_rect.center(), 13.0 * s, palette.accent);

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

    // 3. Proportional Lower Metadata + Controls Stack (strictly below `meta_top`, zero overlap)
    let content_w = m.content_w;
    let content_left = m.content_left;
    let content_right = content_left + content_w;
    let stage_cx = canvas.center().x;
    let painter = ui.painter().clone();

    let title_font = FontId::proportional(25.0 * s);
    let title_str = truncate_to_width(&painter, meta.title, title_font.clone(), content_w);
    painter.text(
        Pos2::new(content_left, meta_top),
        Align2::LEFT_TOP,
        title_str,
        title_font,
        palette.accent,
    );

    let artist_font = FontId::proportional(15.5 * s);
    let artist_str = truncate_to_width(&painter, meta.artist, artist_font.clone(), content_w);
    painter.text(
        Pos2::new(content_left, meta_top + 30.0 * s),
        Align2::LEFT_TOP,
        artist_str,
        artist_font,
        palette.accent_soft,
    );

    let src_font = FontId::proportional(12.0 * s);
    let src_str = truncate_to_width(&painter, meta.source_subtitle, src_font.clone(), content_w);
    painter.text(
        Pos2::new(content_left, meta_top + 50.0 * s),
        Align2::LEFT_TOP,
        src_str,
        src_font,
        palette.accent_soft.gamma_multiply(0.82),
    );

    // Interactive 1-5 Star Rating Row
    let star_y = meta_top + 74.0 * s;
    for st in 1..=5_u8 {
        let sx = content_left + (8.0 + (st - 1) as f32 * 22.0) * s;
        let srect = Rect::from_center_size(Pos2::new(sx, star_y), Vec2::splat(20.0 * s));
        let sresp = ui
            .interact(srect, ui.id().with(("np_star", st)), Sense::click())
            .on_hover_text(format!("Rate {st} / 5 stars"));
        let filled = st <= meta.star_rating;
        let col = if filled {
            Color32::from_rgb(245, 200, 74)
        } else {
            Color32::from_gray(115)
        };
        draw_icon(
            &painter,
            if filled {
                IconKind::StarFilled
            } else {
                IconKind::StarOutline
            },
            srect.center(),
            8.5 * s,
            col,
        );
        if sresp.clicked() {
            actions.set_star_rating = Some(if meta.star_rating == st { 0 } else { st });
        }
    }

    // Live Synced Lyric Preview
    let lyric_y = meta_top + 92.0 * s;
    let lyric_rect = Rect::from_min_size(Pos2::new(content_left, lyric_y), Vec2::new(content_w, 22.0 * s));
    if ui
        .interact(lyric_rect, ui.id().with("np_lyric_preview"), Sense::click())
        .on_hover_text("Toggle Synced Lyrics Side Panel")
        .clicked()
    {
        actions.toggle_lyrics_drawer = true;
    }
    let lyric_font = FontId::proportional(15.0 * s);
    let lead_str = truncate_to_width(&painter, meta.active_lyric_lead, lyric_font.clone(), content_w * 0.65);
    let lead_galley = painter.layout_no_wrap(lead_str, lyric_font.clone(), palette.accent);
    let lead_w = lead_galley.size().x;
    painter.galley(Pos2::new(content_left, lyric_y), lead_galley, palette.accent);
    let rest_avail = (content_w - lead_w - 6.0 * s).max(24.0);
    let rest_raw = format!("{}  ›", meta.active_lyric_rest);
    let rest_str = truncate_to_width(&painter, &rest_raw, lyric_font.clone(), rest_avail);
    painter.text(
        Pos2::new(content_left + lead_w + 5.0 * s, lyric_y),
        Align2::LEFT_TOP,
        rest_str,
        lyric_font,
        palette.accent_soft.gamma_multiply(0.75),
    );

    // TRACK PROGRESS BAR BANNED ON VINYL VIEW (v0.93 DO NOT DO rule).
    let _ = (meta.progress_01, meta.elapsed_str, meta.duration_str);

    // 5. Centered Audio Telemetry Strip (Clickable -> Audio Pipeline)
    let tech_y = meta_top + 128.0 * s;
    let tech_rect = Rect::from_center_size(Pos2::new(stage_cx, tech_y), Vec2::new(content_w, 20.0 * s));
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
        FontId::proportional(12.0 * s),
        Color32::from_gray(205),
    );

    // 6. Speaker-Flanked Volume Bar
    let slider_y = meta_top + 153.0 * s;
    draw_icon(
        &painter,
        IconKind::SpeakerLow,
        Pos2::new(content_left + 8.0 * s, slider_y),
        8.5 * s,
        palette.accent_soft,
    );
    draw_icon(
        &painter,
        IconKind::SpeakerHigh,
        Pos2::new(content_right - 8.0 * s, slider_y),
        9.5 * s,
        palette.accent_soft,
    );
    let bar_half_h = (4.0 * s).max(3.0);
    let bar_rect = Rect::from_min_max(
        Pos2::new(content_left + 26.0 * s, slider_y - bar_half_h),
        Pos2::new(content_right - 26.0 * s, slider_y + bar_half_h),
    );
    let bar_interact = ui.interact(
        bar_rect.expand(6.0 * s),
        ui.id().with("vol_bar"),
        Sense::click_and_drag(),
    );
    let bar_cr = CornerRadius::same((bar_half_h.round() as u8).max(3));
    painter.rect_filled(bar_rect, bar_cr, palette.button_fill);
    let fill_w = bar_rect.width() * meta.volume_01.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height())),
        bar_cr,
        palette.accent,
    );
    if (bar_interact.clicked() || bar_interact.dragged())
        && bar_interact.interact_pointer_pos().is_some()
    {
        let px = bar_interact.interact_pointer_pos().unwrap().x;
        actions.volume_changed = Some(((px - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0));
    }

    // 7. Quality Tier Badge + Official Hi-Res AUDIO Logo
    let badge_y = meta_top + 177.0 * s;
    let (score, headline) = snap.fidelity_score();
    let hi_res = snap.is_hi_res();
    let score_text = if hi_res {
        format!("{score}/100 ({headline})")
    } else {
        format!("{} \u{00b7} {score}/100 ({headline})", snap.quality_tier_label())
    };
    let text_color = if score >= 98 {
        Color32::from_rgb(92, 224, 148)
    } else {
        Color32::from_gray(175)
    };
    let galley = painter.layout_no_wrap(score_text, FontId::proportional(12.0 * s), text_color);
    let (logo_size, gap) = (22.0 * s, 8.0 * s);
    let total_w = if hi_res {
        logo_size + gap + galley.size().x
    } else {
        galley.size().x
    };
    let start_x = stage_cx - total_w / 2.0;
    if ui
        .interact(
            Rect::from_min_size(
                Pos2::new(start_x, badge_y - 10.0 * s),
                Vec2::new(total_w.max(1.0), 20.0 * s),
            ),
            ui.id().with("hires_badge"),
            Sense::click(),
        )
        .on_hover_text("Open Audio Pipeline")
        .clicked()
    {
        actions.open_audio_pipeline = true;
    }
    if hi_res {
        badges.put_audio_at(
            ui,
            Rect::from_min_size(
                Pos2::new(start_x, badge_y - logo_size / 2.0),
                Vec2::splat(logo_size),
            ),
        );
        painter.galley(
            Pos2::new(start_x + logo_size + gap, badge_y - galley.size().y / 2.0),
            galley,
            text_color,
        );
    } else {
        painter.galley(
            Pos2::new(start_x, badge_y - galley.size().y / 2.0),
            galley,
            text_color,
        );
    }

    // 8. Natural 5-Icon Now Playing Dock
    let dock_y = meta_top + 205.0 * s;
    let center_icon = if snap.is_external_usb_dac {
        IconKind::Headphones
    } else {
        IconKind::Cast
    };
    let repeat_icon = IconKind::from_repeat_mode(meta.repeat_mode);
    let dock_span = content_w.min(560.0 * s);
    let dock_left = stage_cx - dock_span * 0.5;

    let dock_items = [
        (dock_left + dock_span * 0.08, IconKind::LyricsBubble, "Toggle Synced Lyrics", false),
        (
            dock_left + dock_span * 0.29,
            IconKind::Shuffle,
            if meta.shuffle { "Shuffle: ON" } else { "Shuffle: OFF" },
            meta.shuffle,
        ),
        (
            stage_cx,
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
        let r = Rect::from_center_size(Pos2::new(*x, dock_y), Vec2::splat(40.0 * s));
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
        draw_icon(&painter, *icon, r.center(), 13.0 * s, col);
        if *active && (idx == 1 || idx == 3) {
            painter.circle_filled(Pos2::new(*x, dock_y + 16.0 * s), 2.5 * s, palette.accent);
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
    let dev_y = meta_top + 230.0 * s;
    let dev_rect = Rect::from_center_size(Pos2::new(stage_cx, dev_y), Vec2::new(content_w, 22.0 * s));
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
    let dev_font = FontId::proportional(13.0 * s);
    let dev_str = truncate_to_width(
        &painter,
        &format!("{}{}", snap.device_name, lock_suffix),
        dev_font.clone(),
        content_w,
    );
    painter.text(
        dev_rect.center(),
        Align2::CENTER_CENTER,
        dev_str,
        dev_font,
        palette.accent_soft,
    );

    actions
}

/// The cassette deck hero (`assets/quality/flanges_mechanism.png`, 2048x1152 4K-ready RGBA),
/// positioned by `NowPlayingMetrics` so the two spools sit dead-center beneath the Search bar
/// and scale proportionally with the window from 720p up to a 60" 4K TV.
fn paint_cassette(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    img_rect: Rect,
    ui_scale: f32,
    progress: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) -> Option<f32> {
    use crate::ui::vinyl_renderer::{
        apply_left_spool_drag_rewind, cassette_spool_radii, CASSETTE_TAPE_MAX_R,
        CASSETTE_TAPE_MIN_R,
    };
    const FLANGES_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");

    const CORE_R: f32 = 0.455;
    const SPOKE_DEG: f32 = 60.0;
    const RIM_INNER_R: f32 = 0.94;
    const TAPE_FULL_R: f32 = 0.905;
    const HUB_R: f32 = 0.072;

    let tex = crate::ui::glass_shell::embedded_texture(ui.ctx(), "flanges_mechanism", FLANGES_PNG)?;
    let p = ui.painter().clone();

    p.image(
        tex.id(),
        img_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    let img_w = img_rect.width();
    let img_h = img_rect.height();
    let src = img_w / CASSETTE_SRC_W;
    let spool_pos = |sx: f32, sy: f32| {
        Pos2::new(
            img_rect.left() + sx / CASSETTE_SRC_W * img_w,
            img_rect.top() + sy / CASSETTE_SRC_H * img_h,
        )
    };
    let spool_r = 470.0 * src;
    let core_r = spool_r * CORE_R;
    let rim_inner_r = spool_r * RIM_INNER_R;

    let (left_wound, right_wound) = cassette_spool_radii(progress);
    let flange_widen = (2.0 * ui_scale) / rim_inner_r.max(1.0);
    let gap_half = (60.0_f32 - SPOKE_DEG * 0.5).to_radians() - flange_widen;

    for (sx, sy, phase, wound) in [
        (745.0_f32, 747.0_f32, 0.0_f32, left_wound),
        (1934.0, 745.0, 1.3, right_wound),
    ] {
        let c = spool_pos(sx, sy);
        let spin = vinyl.spin_accum_rad * 2.5 + phase;

        p.circle_filled(c, spool_r, Color32::from_rgb(13, 14, 18));

        vinyl.paint_disc_in_rect(
            ui,
            Rect::from_center_size(c, Vec2::splat(spool_r * 2.0)),
            None,
            Some(spin),
            album_cols,
            album_gl_tex,
        );

        let t_wound = ((wound - CASSETTE_TAPE_MIN_R) / (CASSETTE_TAPE_MAX_R - CASSETTE_TAPE_MIN_R))
            .clamp(0.0, 1.0);
        let tape_r = spool_r * (CORE_R + (TAPE_FULL_R - CORE_R) * t_wound);

        let mut chamber_mesh = egui::Mesh::default();
        let mut tape_mesh = egui::Mesh::default();
        let mut lip_mesh = egui::Mesh::default();
        for k in 0..3 {
            let gap_center =
                spin + k as f32 * std::f32::consts::TAU / 3.0 + std::f32::consts::FRAC_PI_3;
            let a0 = gap_center - gap_half;
            let a1 = gap_center + gap_half;
            if tape_r < rim_inner_r - 0.5 {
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
                push_annular_sector(
                    &mut lip_mesh,
                    c,
                    tape_r - (spool_r * 0.012).max(1.2 * ui_scale),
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

        p.circle_stroke(
            c,
            core_r,
            Stroke::new((spool_r * 0.012).max(1.0 * ui_scale), Color32::from_rgb(22, 22, 27)),
        );
        p.circle_stroke(
            c,
            core_r + (spool_r * 0.008).max(1.0 * ui_scale),
            Stroke::new(1.0 * ui_scale, Color32::from_white_alpha(20)),
        );

        paint_cassette_rim(&p, c, rim_inner_r, spool_r);
        paint_cassette_hub(&p, c, spool_r * HUB_R);
    }

    // Spinning the left spool rewinds, one CCW turn = 25% of the track; clicking opens 16 finishes.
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
