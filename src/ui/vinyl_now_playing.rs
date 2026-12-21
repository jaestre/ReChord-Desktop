use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::audio::player_controller::RepeatMode;
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::glass_shell::truncate_to_width;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::now_playing_layout::{
    compute_now_playing_metrics_with_style, NowPlayingMetrics, CASSETTE_SRC_H, CASSETTE_SRC_W,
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
    pub set_cassette_full_art: Option<bool>,
    pub toggle_layout: bool,
    pub toggle_shuffle: bool,
    pub cycle_repeat: bool,
    pub open_overflow_menu: bool,
    /// Where the More Options button sits, so the dialog opens beside it.
    pub overflow_anchor: Option<egui::Pos2>,
    pub toggle_lyrics_drawer: bool,
    pub open_audio_output: bool,
    pub open_audio_pipeline: bool,
    pub toggle_queue_drawer: bool,
    pub open_peq: bool,
    pub share_snippet: bool,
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
    pub cassette_full_art: bool,
    pub show_star_rating_bar: bool,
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
    let m = compute_now_playing_metrics_with_style(canvas, meta.full_disc_mode, vinyl.photorealistic);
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
        let (seek_opt, open_appear) = paint_cassette(
            &mut vinyl_child,
            vinyl,
            &m,
            meta.full_disc_mode,
            meta.is_playing,
            meta.progress_01,
            album_cols,
            album_gl_tex,
        );
        if let Some(prog) = seek_opt {
            actions.seek_changed = Some(prog);
        }
        if open_appear {
            actions.open_vinyl_appearance = true;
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
                1 => { actions.open_overflow_menu = true; actions.overflow_anchor = Some(btn_rect.right_top()); }
                2 => actions.toggle_like = true,
                3 => actions.prev_track = true,
                4 => actions.toggle_play = true,
                5 => actions.next_track = true,
                6 => actions.open_peq = true,
                _ => {}
            }
        }
        // Theme-congruent "Share" snippet button sitting below the PEQ button.
        {
            let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
            let eq_idx = 6usize;
            let slot_h = btn_diam + btn_gap;
            let rail_rect = Rect::from_min_size(
                Pos2::new(rail_x - btn_diam * 0.5, rail_top),
                Vec2::new(btn_diam, 7.0 * btn_diam + 6.0 * btn_gap),
            );
            let eq_y = rail_rect.top() + (eq_idx as f32 + 0.5) * slot_h;
            let share_center = Pos2::new(rail_rect.center().x, eq_y + slot_h * 0.92);
            let share_rect = Rect::from_center_size(share_center, Vec2::splat(30.0 * s));
            let s_resp = ui.interact(share_rect, ui.id().with("vinyl_share_snippet_btn"), Sense::click());
            let s_hot = s_resp.hovered();
            crate::ui::glass_shell::paint_glass_circle(
                ui.painter(),
                share_center,
                14.5 * s,
                false,
                s_hot,
                theme_t.accent,
            );
            draw_icon(
                ui.painter(),
                IconKind::ShareArrow,
                share_center,
                10.5 * s,
                if s_hot { theme_t.text_primary } else { theme_t.text_secondary },
            );
            if s_hot {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let label = "Share";
                let gal = ui.painter().layout_no_wrap(label.to_string(), font.clone(), theme_t.text_primary);
                let tip_rect = Rect::from_min_size(
                    Pos2::new(share_rect.right() + 8.0, share_center.y - gal.size().y * 0.5 - 4.0),
                    gal.size() + Vec2::new(14.0, 8.0),
                );
                let fg_p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("vinyl_share_tip")));
                fg_p.rect_filled(tip_rect, CornerRadius::same(8), theme_t.surface_modal);
                fg_p.rect_stroke(tip_rect, CornerRadius::same(8), Stroke::new(1.0, theme_t.border_hover), egui::StrokeKind::Inside);
                fg_p.text(tip_rect.center(), Align2::CENTER_CENTER, label, font, theme_t.text_primary);
            }
            if s_resp.clicked() {
                actions.share_snippet = true;
            }
        }


        if idx == 0 {
            let popup_id = ui.id().with("layout_menu_popup");
            let current = if cassette {
                crate::ui::PlayerLayout::Cassette
            } else {
                crate::ui::PlayerLayout::Vinyl
            };
            if let Some((lay, full_opt)) = crate::ui::layout_menu_with_cassette_mode(
                ui,
                popup_id,
                &resp,
                current,
                meta.cassette_full_art,
                palette.button_fill,
                palette.accent,
            ) {
                actions.set_layout = Some(lay);
                actions.set_cassette_full_art = full_opt;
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

    // Desktop-only 1-5 Star Rating Row (hidden by default to match ReChord Android)
    if meta.show_star_rating_bar {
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
    }

    // Live Synced Lyric Preview
    let lyric_y = meta_top + (if meta.show_star_rating_bar { 92.0 } else { 76.0 }) * s;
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

/// Renders either the default mobile-matched OpenGL stylized diagonal cassette deck
/// (`!vinyl.photorealistic`, supporting both Visible Black-Tape Spools and Full Mode Art)
/// or the optional photographic `flanges_mechanism.png` deck (`vinyl.photorealistic`).
#[allow(clippy::too_many_arguments)]
fn paint_cassette(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    m: &NowPlayingMetrics,
    full_disc_mode: bool,
    is_playing: bool,
    progress: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) -> (Option<f32>, bool) {
    if !vinyl.photorealistic {
        return paint_stylized_mobile_cassette(
            ui,
            vinyl,
            m,
            full_disc_mode,
            is_playing,
            progress,
            album_cols,
            album_gl_tex,
        );
    }
    paint_photorealistic_cassette(
        ui,
        vinyl,
        m.cassette_img_rect,
        m.s,
        progress,
        album_cols,
        album_gl_tex,
    )
}

/// Default mobile-matched OpenGL 3.3 Core diagonal cassette deck:
/// - Lower-left Supply Reel & upper-right Take-Up Reel rendered on the GPU with all 16 finishes,
///   supporting both Partial Art (3-spoke visible matte-black tape spools) and Full Mode Art.
/// - Upper-left 3-roller pinholed guide path, tilted silver/copper magnetic playback head,
///   green/red LED block, and matte-black magnetic tape ribbon emerging from underneath the reels.
#[allow(clippy::too_many_arguments)]
fn paint_stylized_mobile_cassette(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    m: &NowPlayingMetrics,
    full_disc_mode: bool,
    is_playing: bool,
    progress: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) -> (Option<f32>, bool) {
    use crate::ui::vinyl_renderer::{
        apply_left_spool_drag_rewind, cassette_shader_tape_radius, cassette_spool_radii,
        CASSETTE_TAPE_MAX_R, CASSETTE_TAPE_MIN_R,
    };

    let s = m.s;
    let (reel_r, deck_mid) = if full_disc_mode {
        let vis = m.cassette_visual_rect;
        let r = (vis.height() / 3.44).min(vis.width() / 3.64).max(48.0);
        (r, vis.center())
    } else {
        let hero_h = (m.cassette_meta_top - m.canvas.top()).max(200.0);
        let r = (hero_h * 0.42).min(m.canvas.width() * 0.36).max(90.0);
        (r, Pos2::new(m.canvas.left() + r * 1.15, m.canvas.top() + hero_h * 0.48))
    };

    let supply_c = deck_mid + Vec2::new(-0.82 * reel_r, 0.72 * reel_r);
    let takeup_c = deck_mid + Vec2::new(0.82 * reel_r, -0.72 * reel_r);

    let roller_r = (reel_r * 0.112).max(8.0);
    let r1 = deck_mid + Vec2::new(-1.56 * reel_r, -0.26 * reel_r);
    let r2 = deck_mid + Vec2::new(-0.86 * reel_r, -0.54 * reel_r);
    let r3 = deck_mid + Vec2::new(-0.44 * reel_r, -1.48 * reel_r);

    let (left_wound, right_wound) = cassette_spool_radii(progress);
    let norm_wound = |w: f32| {
        ((w - CASSETTE_TAPE_MIN_R) / (CASSETTE_TAPE_MAX_R - CASSETTE_TAPE_MIN_R)).clamp(0.0, 1.0)
    };
    let supply_w01 = norm_wound(left_wound);
    let takeup_w01 = norm_wound(right_wound);

    let supply_tape_norm = cassette_shader_tape_radius(supply_w01);
    let takeup_tape_norm = cassette_shader_tape_radius(takeup_w01);
    // Both reels turn at the exact same rate: differing rates (tape-radius
    // compensation) broke the illusion of a single capstan-driven cassette.
    let reel_spin = vinyl.spin_accum_rad * 1.55;
    let supply_spin = reel_spin;
    let takeup_spin = reel_spin;

    let p = ui.painter().clone();

    // 1. Soft drop shadows beneath both reels
    for rc in [supply_c, takeup_c] {
        p.circle_filled(
            rc + Vec2::new(3.0 * s, 6.0 * s),
            reel_r * 1.01,
            Color32::from_black_alpha(88),
        );
    }

    // 2. Matte-black magnetic tape ribbon anchored to the live wound-tape pack radii
    //    (drawn BEFORE the GPU reels so the strand feeds cleanly underneath the reel rims!)
    let supply_attach = if vinyl.cassette_full_art { 0.94 } else { supply_tape_norm } * reel_r;
    let takeup_attach = if vinyl.cassette_full_art { 0.94 } else { takeup_tape_norm } * reel_r;

    let p_supply_out = supply_c + Vec2::new(-0.985 * supply_attach, -0.14 * supply_attach);
    let p_r1_in = r1 + Vec2::new(-roller_r * 0.96, roller_r * 0.12);
    let p_r1_out = r1 + Vec2::new(-roller_r * 0.18, -roller_r * 0.96);
    let p_r2_in = r2 + Vec2::new(roller_r * 0.34, roller_r * 0.92);
    let p_r2_out = r2 + Vec2::new(roller_r * 0.92, -roller_r * 0.34);
    let p_r3_in = r3 + Vec2::new(roller_r * 0.88, roller_r * 0.36);
    let p_r3_out = r3 + Vec2::new(roller_r * 0.16, -roller_r * 0.96);
    let p_takeup_in = takeup_c + Vec2::new(-0.55 * takeup_attach, -0.83 * takeup_attach);

    let tape_pts = vec![
        p_supply_out,
        p_r1_in,
        p_r1_out,
        p_r2_in,
        p_r2_out,
        p_r3_in,
        p_r3_out,
        p_takeup_in,
    ];
    let tape_w = (2.8 * s).max(2.0);
    p.add(egui::Shape::line(
        tape_pts.iter().map(|pt| *pt + Vec2::new(1.5 * s, 2.5 * s)).collect(),
        Stroke::new(tape_w + 1.4 * s, Color32::from_black_alpha(110)),
    ));
    p.add(egui::Shape::line(
        tape_pts.clone(),
        Stroke::new(tape_w, Color32::from_rgb(18, 20, 25)),
    ));
    p.add(egui::Shape::line(
        tape_pts,
        Stroke::new((0.9 * s).max(0.8), Color32::from_rgba_unmultiplied(178, 190, 208, 96)),
    ));

    // 3. Tilted Magnetic Tape Head & Dual Green/Red LED Block along the r2 -> r3 run
    let run_dir = (p_r3_in - p_r2_out).normalized();
    let run_perp = Vec2::new(-run_dir.y, run_dir.x);

    let head_anchor = p_r2_out + (p_r3_in - p_r2_out) * 0.42;
    let poly = |center: Pos2, half_along: f32, out_min: f32, out_max: f32| -> Vec<Pos2> {
        vec![
            center - run_dir * half_along + run_perp * out_min,
            center + run_dir * half_along + run_perp * out_min,
            center + run_dir * half_along + run_perp * out_max,
            center - run_dir * half_along + run_perp * out_max,
        ]
    };
    let hw_along = reel_r * 0.145;
    p.add(egui::Shape::convex_polygon(
        poly(head_anchor, hw_along, tape_w * 0.5, reel_r * 0.19),
        Color32::from_rgb(118, 126, 136),
        Stroke::new(1.0 * s, Color32::from_rgb(176, 186, 198)),
    ));
    for sd in [-0.075 * reel_r, 0.075 * reel_r] {
        let sc = head_anchor + run_dir * sd + run_perp * (reel_r * 0.125);
        p.circle_filled(sc, (2.2 * s).max(1.5), Color32::from_rgb(32, 36, 42));
        p.circle_stroke(sc, (2.2 * s).max(1.5), Stroke::new(0.8 * s, Color32::from_gray(195)));
    }
    p.add(egui::Shape::convex_polygon(
        poly(head_anchor, hw_along * 0.92, -reel_r * 0.135, -tape_w * 0.4),
        Color32::from_rgb(34, 37, 44),
        Stroke::new(1.0 * s, Color32::from_rgb(165, 174, 186)),
    ));
    p.add(egui::Shape::convex_polygon(
        poly(head_anchor, hw_along * 0.66, -reel_r * 0.105, -tape_w * 0.45),
        Color32::from_rgb(208, 148, 72),
        Stroke::new(0.9 * s, Color32::from_rgb(242, 204, 138)),
    ));
    p.add(egui::Shape::convex_polygon(
        poly(head_anchor, hw_along * 0.24, -reel_r * 0.03, reel_r * 0.08),
        Color32::from_rgb(220, 226, 234),
        Stroke::NONE,
    ));

    let led_anchor = p_r2_out + (p_r3_in - p_r2_out) * 0.78;
    p.add(egui::Shape::convex_polygon(
        poly(led_anchor, reel_r * 0.065, -reel_r * 0.085, reel_r * 0.125),
        Color32::from_rgb(20, 23, 29),
        Stroke::new(1.0 * s, Color32::from_white_alpha(28)),
    ));
    let green_pos = led_anchor + run_perp * (reel_r * 0.065);
    let red_pos = led_anchor - run_perp * (reel_r * 0.045);
    if is_playing {
        p.circle_filled(green_pos, reel_r * 0.048, Color32::from_rgba_unmultiplied(56, 232, 110, 54));
        p.circle_filled(green_pos, reel_r * 0.024, Color32::from_rgb(76, 248, 128));
    } else {
        p.circle_filled(green_pos, reel_r * 0.022, Color32::from_rgb(34, 96, 52));
    }
    p.circle_filled(red_pos, reel_r * 0.018, Color32::from_rgb(118, 28, 32));

    // 4. Three Rotating Pinholed Guide Rollers
    let roller_spin = vinyl.spin_accum_rad * 6.0;
    for (idx, rc) in [r1, r2, r3].iter().enumerate() {
        p.circle_filled(*rc + Vec2::new(1.5 * s, 2.5 * s), roller_r * 1.06, Color32::from_black_alpha(95));
        p.circle_filled(*rc, roller_r, Color32::from_rgb(36, 40, 48));
        p.circle_filled(*rc, roller_r * 0.84, Color32::from_rgb(186, 192, 202));
        p.circle_filled(
            *rc + Vec2::new(-roller_r * 0.18, -roller_r * 0.18),
            roller_r * 0.48,
            Color32::from_rgb(222, 227, 235),
        );
        for hole in 0..3 {
            let ha = roller_spin + idx as f32 * 0.7 + hole as f32 * (std::f32::consts::TAU / 3.0);
            let hp = *rc + Vec2::new(ha.cos(), ha.sin()) * (roller_r * 0.50);
            p.circle_filled(hp, (roller_r * 0.13).max(1.2), Color32::from_rgb(38, 42, 50));
        }
        p.circle_filled(*rc, (roller_r * 0.22).max(1.6), Color32::from_rgb(22, 25, 31));
        p.circle_stroke(*rc, roller_r * 0.84, Stroke::new(0.9 * s, Color32::from_white_alpha(65)));
    }

    // 5. OpenGL 3.3 Core Reels (Visible Black-Tape Spools OR Full Mode Art + All 16 Finishes!)
    let supply_rect = Rect::from_center_size(supply_c, Vec2::splat(reel_r * 2.0));
    let takeup_rect = Rect::from_center_size(takeup_c, Vec2::splat(reel_r * 2.0));
    vinyl.paint_cassette_reel_in_rect(
        ui,
        takeup_rect,
        None,
        takeup_spin,
        takeup_w01,
        vinyl.cassette_full_art,
        album_cols,
        album_gl_tex,
    );
    vinyl.paint_cassette_reel_in_rect(
        ui,
        supply_rect,
        None,
        supply_spin,
        supply_w01,
        vinyl.cassette_full_art,
        album_cols,
        album_gl_tex,
    );

    // 6. Supply Reel Drag-to-Rewind (25% per CCW turn) + Click Either Reel for Appearance Modal
    let seek_id = ui.id().with("cassette_seek");
    let supply_resp = ui
        .interact(supply_rect, seek_id, Sense::click_and_drag())
        .on_hover_text("Spin lower-left spool counter-clockwise to rewind · Click to customize finish & art mode");
    let takeup_resp = ui
        .interact(takeup_rect, ui.id().with("cassette_takeup_tap"), Sense::click())
        .on_hover_text("Click to customize cassette art mode (Visible Spools / Full Art) & 16 finishes");

    let open_appear = supply_resp.clicked() || takeup_resp.clicked();
    let angle_at = |pos: Pos2| (pos - supply_c).angle();
    let mut seek = None;
    let st_key = seek_id.with("state");
    if supply_resp.drag_started() {
        if let Some(pos) = supply_resp.interact_pointer_pos() {
            ui.data_mut(|d| d.insert_temp(st_key, (angle_at(pos), progress)));
        }
    }
    if supply_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(pos) = supply_resp.interact_pointer_pos() {
            let a = angle_at(pos);
            if let Some((prev, prog)) = ui.data(|d| d.get_temp::<(f32, f32)>(st_key)) {
                let (np, _) = apply_left_spool_drag_rewind(prog, prev, a);
                seek = Some(np);
                ui.data_mut(|d| d.insert_temp(st_key, (a, np)));
            }
        }
    }
    (seek, open_appear)
}

/// Optional Photorealistic Overhead Deck (`flanges_mechanism.png`), updated to use
/// matte-black magnetic tape windings and honor `vinyl.cassette_full_art`.
fn paint_photorealistic_cassette(
    ui: &mut Ui,
    vinyl: &VinylEngine,
    img_rect: Rect,
    ui_scale: f32,
    progress: f32,
    album_cols: [[f32; 3]; 3],
    album_gl_tex: Option<glow::Texture>,
) -> (Option<f32>, bool) {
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

    let Some(tex) = crate::ui::glass_shell::embedded_texture(ui.ctx(), "flanges_mechanism", FLANGES_PNG) else {
        return (None, false);
    };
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

    // Both spools share one angle: any phase or rate difference between the
    // reels reads as two mechanisms instead of one cassette.
    let reel_spin = vinyl.spin_accum_rad * 2.5;
    for (sx, sy, wound) in [
        (745.0_f32, 747.0_f32, left_wound),
        (1934.0, 745.0, right_wound),
    ] {
        let c = spool_pos(sx, sy);
        let spin = reel_spin;

        p.circle_filled(c, spool_r, Color32::from_rgb(13, 14, 18));

        vinyl.paint_disc_in_rect(
            ui,
            Rect::from_center_size(c, Vec2::splat(spool_r * 2.0)),
            None,
            Some(spin),
            album_cols,
            album_gl_tex,
        );

        if !vinyl.cassette_full_art {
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
                        Color32::from_rgb(11, 12, 15),
                        16,
                    );
                }
                if t_wound > 0.001 && tape_r > core_r + 0.5 {
                    // Matte-black / dark-graphite magnetic tape windings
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
                        let sheen = 0.55 + 0.45 * t0;
                        let base = if idx % 2 == 0 { 18.0 } else { 44.0 };
                        let l = (base + hash * 16.0) * sheen;
                        let col = Color32::from_rgb(
                            l.min(255.0) as u8,
                            (l * 1.03).min(255.0) as u8,
                            (l * 1.10).min(255.0) as u8,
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
                        Color32::from_rgba_unmultiplied(152, 158, 170, 175),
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
        }

        paint_cassette_rim(&p, c, rim_inner_r, spool_r);
        paint_cassette_hub(&p, c, spool_r * HUB_R);
    }

    let left_c = spool_pos(745.0, 747.0);
    let right_c = spool_pos(1934.0, 745.0);
    let seek_id = ui.id().with("cassette_photo_seek");
    let resp = ui
        .interact(
            Rect::from_center_size(left_c, Vec2::splat(spool_r * 2.0)),
            seek_id,
            Sense::click_and_drag(),
        )
        .on_hover_text("Spin the left spool to rewind · Click to customize finish & art mode");
    let right_resp = ui
        .interact(
            Rect::from_center_size(right_c, Vec2::splat(spool_r * 2.0)),
            ui.id().with("cassette_photo_right"),
            Sense::click(),
        )
        .on_hover_text("Click to customize cassette art mode & 16 finishes");
    let open_appear = resp.clicked() || right_resp.clicked();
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
    (seek, open_appear)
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
