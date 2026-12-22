//! Unified Responsive Layout & TV-Scale Geometry Engine for Now Playing
//! (Vinyl, Cassette, and Poster views).
//!
//! Guarantees across every viewport from 1024x720 (including narrow split/drawer
//! states) through 1080p, 1440p, 3440x1440 ultrawide, and 60" 4K TVs (3840x2160):
//! 1. Header-safe canvas (`ui.available_rect_before_wrap()`), strictly below Search bar.
//! 2. Shared center axis (`canvas.center().x`) matching the centered Search bar (`0.0 px` drift
//!    on standard/wide screens, with smooth overflow-only nudge on narrow drawer states).
//! 3. Matched visual hero scale (~58-64% of canvas height) across Vinyl, Cassette, and Poster
//!    with zero artificial pixel ceilings (`960`, `680`, `345`, `460` removed).
//! 4. Disjoint vertical bands so neither Vinyl, Tonearm, Cassette, nor Poster ever collides
//!    with the Search bar above or the Title/Controls stack below.

use egui::{Pos2, Rect, Vec2};

/// Exact measured ratios of the `2720x1530` (`16:9`) cassette mechanism cut-out (`reference_assets/flanges.png`):
/// - Spools horizontal span: left outer edge `745 - 470 = 275.0`, right outer edge `1934 + 470 = 2404.0`
///   -> width = `2129.0 / 2720.0`, visual two-spool center = `1339.5 / 2720.0 = 0.4924632`.
/// - Opaque mechanism vertical span: top roller `y = 139.0` to bottom head assembly `y = 1482.0`
///   -> top = `139.0 / 1530.0`, height = `1343.0 / 1530.0`.
pub const CASSETTE_SRC_W: f32 = 2720.0;
pub const CASSETTE_SRC_H: f32 = 1530.0;
pub const CASSETTE_VIS_W_FRAC: f32 = 2129.0 / 2720.0;
pub const CASSETTE_VIS_MID_X_FRAC: f32 = 1339.5 / 2720.0;
pub const CASSETTE_VIS_Y0_FRAC: f32 = 139.0 / 1530.0;
pub const CASSETTE_VIS_H_FRAC: f32 = 1343.0 / 1530.0;
pub const CASSETTE_VIS_ASPECT: f32 = 2129.0 / 1343.0;
/// Symmetric bounding aspect of the default stylized diagonal mobile cassette (`3.64 R` x `3.44 R`).
pub const STYLIZED_CASSETTE_ASPECT: f32 = 3.64 / 3.44;

/// Exact measured outer bounds of `tonearm_flat.png` in units of vinyl `disc_r` (`R`)
/// across the full `83.0 deg` (parked) .. `116.31 deg` (inner groove) sweep:
/// - Gimbal counterweight top: `disc_center.y - 1.130 * R`
/// - Gimbal / anti-skate / parked headshell right: `disc_center.x + 1.232 * R`
pub const TONEARM_TOP_EXTENT_R: f32 = 1.130;
pub const TONEARM_RIGHT_EXTENT_R: f32 = 1.232;

#[derive(Debug, Clone, Copy)]
pub struct NowPlayingMetrics {
    pub canvas: Rect,
    /// Chrome & typography scale multiplier (`0.74 ..= 2.15`), sub-linear so 10-foot 60" 4K TVs
    /// scale text & buttons cleanly (~2.07x) while maximizing hero artwork size.
    pub s: f32,
    pub pad_x: f32,
    pub btn_diam: f32,
    pub btn_gap: f32,
    pub rail_gap: f32,
    pub lower_h: f32,
    pub content_w: f32,
    pub content_left: f32,

    // Vinyl layout
    pub vinyl_center: Pos2,
    pub vinyl_radius: f32,
    pub vinyl_gimbal_top: f32,
    pub vinyl_meta_top: f32,
    pub vinyl_rail_x: f32,
    pub vinyl_rail_top: f32,

    // Cassette layout
    pub cassette_visual_center_x: f32,
    pub cassette_visual_rect: Rect,
    pub cassette_img_rect: Rect,
    pub cassette_meta_top: f32,
    pub cassette_rail_x: f32,
    pub cassette_rail_top: f32,

    // Poster layout
    pub poster_art_rect: Rect,
    pub poster_lower_h: f32,
    pub poster_scrub_w: f32,
    pub poster_total_bottom: f32,
}

pub fn compute_now_playing_metrics(canvas: Rect, full_disc_mode: bool) -> NowPlayingMetrics {
    compute_now_playing_metrics_with_style(canvas, full_disc_mode, true)
}

pub fn compute_now_playing_metrics_with_style(
    canvas: Rect,
    full_disc_mode: bool,
    photorealistic_cassette: bool,
) -> NowPlayingMetrics {
    let cw = canvas.width().max(320.0);
    let ch = canvas.height().max(360.0);
    let cx = canvas.center().x;

    let u_dim = (cw / 1060.0).min(ch / 880.0);
    let s = u_dim.powf(0.85).clamp(0.74, 2.15);

    let pad_x = 22.0 * s;
    let top_pad = 8.0 * s;
    let bot_pad = 10.0 * s;
    let hero_gap = 16.0 * s;
    let lower_h = 238.0 * s;

    let btn_diam = 46.0 * s;
    let btn_gap = 10.0 * s;
    let rail_gap = 28.0 * s;
    let total_rail_h = 8.0 * btn_diam + 7.0 * btn_gap;

    let content_w = (cw - pad_x * 2.0).clamp(260.0, 780.0 * s);
    let content_left = cx - content_w * 0.5;

    let hero_avail_h = (ch - top_pad - bot_pad - lower_h - hero_gap).max(150.0);

    // -------------------------------------------------------------------------
    // 1. VINYL HERO + RIGHT RAIL + LOWER STACK
    // -------------------------------------------------------------------------
    let (vinyl_radius, vinyl_center, vinyl_gimbal_top, vinyl_meta_top, vinyl_rail_x) =
        if full_disc_mode {
            let max_r_by_h = hero_avail_h / (TONEARM_TOP_EXTENT_R + 1.000);
            let max_r_by_w =
                ((cw - pad_x * 2.0 - rail_gap - btn_diam) / (1.000 + TONEARM_RIGHT_EXTENT_R)).max(85.0);
            let r = max_r_by_h.min(max_r_by_w).max(85.0);

            // Dead-center on `cx` (matching Search bar); nudge left ONLY if right rail would overflow
            let right_reach = r * TONEARM_RIGHT_EXTENT_R + rail_gap + btn_diam;
            let overflow = ((cx + right_reach) - (canvas.right() - pad_x)).max(0.0);
            let v_cx = (cx - overflow).max(canvas.left() + pad_x + r);

            let v_hero_h = r * (TONEARM_TOP_EXTENT_R + 1.000);
            let v_ensemble_h = v_hero_h + hero_gap + lower_h;
            let gimbal_top = (canvas.top() + top_pad).max(canvas.center().y - v_ensemble_h * 0.5);
            let v_cy = gimbal_top + r * TONEARM_TOP_EXTENT_R;
            let meta_top = (v_cy + r + hero_gap).min(canvas.bottom() - bot_pad - lower_h);

            let rail_x = (v_cx + r * TONEARM_RIGHT_EXTENT_R + rail_gap + btn_diam * 0.5)
                .min(canvas.right() - pad_x - btn_diam * 0.5);
            (r, Pos2::new(v_cx, v_cy), gimbal_top, meta_top, rail_x)
        } else {
            let r = (hero_avail_h * 0.58).min(cw * 0.44).max(110.0);
            let v_cx = canvas.left() + r * 0.52;
            let v_cy = canvas.top() + top_pad + r * 0.56;
            let meta_top = canvas.bottom() - bot_pad - lower_h;
            let rail_x = canvas.right() - pad_x - btn_diam * 0.5;
            (r, Pos2::new(v_cx, v_cy), canvas.top() + top_pad, meta_top, rail_x)
        };

    let vinyl_rail_top = (vinyl_center.y - total_rail_h * 0.5)
        .min(vinyl_meta_top - total_rail_h - 6.0 * s)
        .max(canvas.top() + top_pad);

    // -------------------------------------------------------------------------
    // 2. CASSETTE HERO + RIGHT RAIL + LOWER STACK
    // -------------------------------------------------------------------------
    let eff_cass_aspect = if photorealistic_cassette {
        CASSETTE_VIS_ASPECT
    } else {
        STYLIZED_CASSETTE_ASPECT
    };
    let max_cass_h = hero_avail_h * 0.96;
    let max_cass_w = (cw - pad_x * 2.0 - rail_gap - btn_diam).max(180.0);
    let cass_vis_h = max_cass_h.min(max_cass_w / eff_cass_aspect).max(120.0);
    let cass_vis_w = cass_vis_h * eff_cass_aspect;

    // Place the exact two-spool visual midpoint dead-center on `cx` (matching Search bar);
    // nudge left ONLY if the right vertical button rail would overflow narrow windows.
    let c_right_reach = cass_vis_w * 0.5 + rail_gap + btn_diam;
    let c_overflow = ((cx + c_right_reach) - (canvas.right() - pad_x)).max(0.0);
    let cass_cx = (cx - c_overflow).max(canvas.left() + pad_x + cass_vis_w * 0.5);

    let c_ensemble_h = cass_vis_h + hero_gap + lower_h;
    let cass_vis_top = (canvas.top() + top_pad).max(canvas.center().y - c_ensemble_h * 0.5);
    let cassette_visual_rect = Rect::from_min_size(
        Pos2::new(cass_cx - cass_vis_w * 0.5, cass_vis_top),
        Vec2::new(cass_vis_w, cass_vis_h),
    );
    let cassette_meta_top =
        (cassette_visual_rect.bottom() + hero_gap).min(canvas.bottom() - bot_pad - lower_h);

    let img_h = cass_vis_h / CASSETTE_VIS_H_FRAC;
    let img_w = img_h * (CASSETTE_SRC_W / CASSETTE_SRC_H);
    let img_left = cass_cx - CASSETTE_VIS_MID_X_FRAC * img_w;
    let img_top = cass_vis_top - CASSETTE_VIS_Y0_FRAC * img_h;
    let cassette_img_rect = Rect::from_min_size(Pos2::new(img_left, img_top), Vec2::new(img_w, img_h));

    let cassette_rail_x = (cassette_visual_rect.right() + rail_gap + btn_diam * 0.5)
        .min(canvas.right() - pad_x - btn_diam * 0.5);
    let spools_cy = if photorealistic_cassette {
        img_top + (746.0 / CASSETTE_SRC_H) * img_h
    } else {
        cassette_visual_rect.center().y
    };
    let cassette_rail_top = (spools_cy - total_rail_h * 0.5)
        .min(cassette_meta_top - total_rail_h - 6.0 * s)
        .max(canvas.top() + top_pad);

    // -------------------------------------------------------------------------
    // 3. POSTER HERO + INTEGRATED TRANSPORT + EQ VISUALIZER
    // -------------------------------------------------------------------------
    let poster_lower_h = 282.0 * s;
    let p_top_pad = 16.0 * s;
    let p_bot_pad = 14.0 * s;
    let max_art_h = (ch - p_top_pad - p_bot_pad - poster_lower_h).max(140.0);
    let max_art_w = ((cw - pad_x * 2.0) * 0.72).max(140.0);
    let art_side = max_art_h.min(max_art_w);
    let p_ensemble_h = art_side + poster_lower_h;
    let art_top = (canvas.top() + p_top_pad).max(canvas.center().y - p_ensemble_h * 0.5);
    let poster_art_rect = Rect::from_min_size(
        Pos2::new(cx - art_side * 0.5, art_top),
        Vec2::splat(art_side),
    );
    let poster_scrub_w = (art_side * 1.14)
        .max(380.0 * s)
        .min((cw - pad_x * 2.0).max(220.0));
    let poster_total_bottom = art_top + p_ensemble_h;

    NowPlayingMetrics {
        canvas,
        s,
        pad_x,
        btn_diam,
        btn_gap,
        rail_gap,
        lower_h,
        content_w,
        content_left,
        vinyl_center,
        vinyl_radius,
        vinyl_gimbal_top,
        vinyl_meta_top,
        vinyl_rail_x,
        vinyl_rail_top,
        cassette_visual_center_x: cass_cx,
        cassette_visual_rect,
        cassette_img_rect,
        cassette_meta_top,
        cassette_rail_x,
        cassette_rail_top,
        poster_art_rect,
        poster_lower_h,
        poster_scrub_w,
        poster_total_bottom,
    }
}
