use std::path::{Path, PathBuf};

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use image::{imageops, Rgba, RgbaImage};

use crate::library::{extract_cover_art_bytes, upgrade_artwork_url, TrackEntry};
use crate::platform::process_utils::hidden_command;

pub const STORY_WIDTH: u32 = 1080;
pub const STORY_HEIGHT: u32 = 1920;

const FONT_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-ExtraBold.ttf");
const FONT_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
const FONT_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const FONT_DEVANAGARI: &[u8] = include_bytes!("../../assets/fonts/NotoSansDevanagari.ttf");
const TONEARM_PNG: &[u8] = include_bytes!("../../assets/quality/tonearm_flat.png");
const FLANGES_MECHANISM_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");
const RECHORD_ICON_PNG: &[u8] = include_bytes!("../../assets/rechord_icon.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetFrameStyle {
    Cassette,
    Vinyl,
    Poster,
}

#[derive(Debug, Clone)]
pub struct SnippetExportRequest {
    pub track: TrackEntry,
    pub start_secs: f64,
    pub duration_secs: u32,
    pub output_dir: PathBuf,
    pub cover_rgba: Option<(u32, u32, Vec<u8>)>,
    pub frame_style: SnippetFrameStyle,
    pub source_label: String,
    pub tech_line: String,
    pub quality_label: String,
    pub lyric_line: String,
    pub elapsed_str: String,
    pub duration_str: String,
    pub progress_01: f32,
    pub volume_01: f32,
    pub vinyl_full_art: bool,
    pub cassette_full_art: bool,
    pub photorealistic_tonearm: bool,
    pub is_playing: bool,
    pub is_liked: bool,
    pub accent_rgb: [u8; 3],
    pub bg_top_rgb: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct SnippetExportResult {
    pub output_path: PathBuf,
    pub duration_secs: u32,
}

fn safe_slug(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Track".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn load_system_cjk_fallback_bytes() -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        let dir = std::env::var("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        for cand in ["YuGothM.ttc", "msyh.ttc", "malgun.ttf", "msgothic.ttc", "tahoma.ttf"] {
            if let Ok(b) = std::fs::read(dir.join(cand)) {
                return Some(b);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        for cand in [
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        ] {
            if let Ok(b) = std::fs::read(cand) {
                return Some(b);
            }
        }
    }
    None
}

#[inline]
fn blend_px(canvas: &mut RgbaImage, x: i32, y: i32, src: Rgba<u8>) {
    if x < 0 || y < 0 || x >= canvas.width() as i32 || y >= canvas.height() as i32 {
        return;
    }
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.001 {
        return;
    }
    let dst = *canvas.get_pixel(x as u32, y as u32);
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.001 {
        return;
    }
    let mix = |sc: u8, dc: u8| -> u8 {
        (((sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0)) as u8
    };
    canvas.put_pixel(
        x as u32,
        y as u32,
        Rgba([
            mix(src[0], dst[0]),
            mix(src[1], dst[1]),
            mix(src[2], dst[2]),
            (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        ]),
    );
}

#[inline]
fn sample_bilinear(img: &RgbaImage, sx: f32, sy: f32) -> Rgba<u8> {
    let x0 = sx.floor() as i32;
    let y0 = sy.floor() as i32;
    let fx = sx - x0 as f32;
    let fy = sy - y0 as f32;
    let w = img.width() as i32;
    let h = img.height() as i32;
    let get = |x: i32, y: i32| -> [f32; 4] {
        let p = img.get_pixel(x.clamp(0, w - 1) as u32, y.clamp(0, h - 1) as u32);
        [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]
    };
    let p00 = get(x0, y0);
    let p10 = get(x0 + 1, y0);
    let p01 = get(x0, y0 + 1);
    let p11 = get(x0 + 1, y0 + 1);
    let mut out = [0u8; 4];
    for c in 0..4 {
        let top = p00[c] * (1.0 - fx) + p10[c] * fx;
        let bot = p01[c] * (1.0 - fx) + p11[c] * fx;
        out[c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgba(out)
}

fn draw_aa_disc(canvas: &mut RgbaImage, cx: f32, cy: f32, radius: f32, color: Rgba<u8>) {
    let min_x = (cx - radius - 1.5).floor() as i32;
    let max_x = (cx + radius + 1.5).ceil() as i32;
    let min_y = (cy - radius - 1.5).floor() as i32;
    let max_y = (cy + radius + 1.5).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let cov = (radius + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut c = color;
                c[3] = ((c[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, c);
            }
        }
    }
}

fn draw_aa_ring(canvas: &mut RgbaImage, cx: f32, cy: f32, radius: f32, thickness: f32, color: Rgba<u8>) {
    let half = thickness * 0.5;
    let min_x = (cx - radius - half - 1.5).floor() as i32;
    let max_x = (cx + radius + half + 1.5).ceil() as i32;
    let min_y = (cy - radius - half - 1.5).floor() as i32;
    let max_y = (cy + radius + half + 1.5).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let dist = (d - radius).abs();
            let cov = (half + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut c = color;
                c[3] = ((c[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, c);
            }
        }
    }
}

fn draw_aa_segment(
    canvas: &mut RgbaImage,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    color: Rgba<u8>,
) {
    let half = thickness * 0.5;
    let min_x = (x0.min(x1) - half - 1.5).floor() as i32;
    let max_x = (x0.max(x1) + half + 1.5).ceil() as i32;
    let min_y = (y0.min(y1) - half - 1.5).floor() as i32;
    let max_y = (y0.max(y1) + half + 1.5).ceil() as i32;
    let vx = x1 - x0;
    let vy = y1 - y0;
    let len2 = (vx * vx + vy * vy).max(1e-4);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let t = (((x as f32 - x0) * vx + (y as f32 - y0) * vy) / len2).clamp(0.0, 1.0);
            let px = x0 + t * vx;
            let py = y0 + t * vy;
            let d = ((x as f32 - px).powi(2) + (y as f32 - py).powi(2)).sqrt();
            let cov = (half + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut c = color;
                c[3] = ((c[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, c);
            }
        }
    }
}

fn draw_aa_triangle(
    canvas: &mut RgbaImage,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    color: Rgba<u8>,
) {
    let min_x = a.0.min(b.0).min(c.0).floor() as i32 - 1;
    let max_x = a.0.max(b.0).max(c.0).ceil() as i32 + 1;
    let min_y = a.1.min(b.1).min(c.1).floor() as i32 - 1;
    let max_y = a.1.max(b.1).max(c.1).ceil() as i32 + 1;
    let edge = |p: (f32, f32), v0: (f32, f32), v1: (f32, f32)| -> f32 {
        let ex = v1.0 - v0.0;
        let ey = v1.1 - v0.1;
        let len = (ex * ex + ey * ey).sqrt().max(1e-4);
        ((p.0 - v0.0) * ey - (p.1 - v0.1) * ex) / len
    };
    let area_sign = if (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) >= 0.0 {
        -1.0
    } else {
        1.0
    };
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = (x as f32, y as f32);
            let d0 = edge(p, a, b) * area_sign;
            let d1 = edge(p, b, c) * area_sign;
            let d2 = edge(p, c, a) * area_sign;
            let min_d = d0.min(d1).min(d2);
            let cov = (min_d + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut col = color;
                col[3] = ((col[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, col);
            }
        }
    }
}

fn draw_rounded_box(
    canvas: &mut RgbaImage,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
    color: Rgba<u8>,
) {
    let min_x = (cx - half_w - 2.0).floor() as i32;
    let max_x = (cx + half_w + 2.0).ceil() as i32;
    let min_y = (cy - half_h - 2.0).floor() as i32;
    let max_y = (cy + half_h + 2.0).ceil() as i32;
    let r = radius.min(half_w).min(half_h);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let qx = (x as f32 - cx).abs() - half_w + r;
            let qy = (y as f32 - cy).abs() - half_h + r;
            let d = qx.max(qy).min(0.0) + (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut c = color;
                c[3] = ((c[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, c);
            }
        }
    }
}

struct FontStack<'a> {
    primary: FontRef<'a>,
    devanagari: Option<FontRef<'a>>,
    cjk: Option<FontRef<'a>>,
}

impl<'a> FontStack<'a> {
    fn pick(&self, ch: char) -> &FontRef<'a> {
        if self.primary.glyph_id(ch).0 != 0 {
            return &self.primary;
        }
        if let Some(ref cjk) = self.cjk {
            if cjk.glyph_id(ch).0 != 0 {
                return cjk;
            }
        }
        if let Some(ref dev) = self.devanagari {
            if dev.glyph_id(ch).0 != 0 {
                return dev;
            }
        }
        &self.primary
    }
}

fn measure_text_width(stack: &FontStack<'_>, text: &str, px: f32) -> f32 {
    let scale = PxScale::from(px);
    let mut w = 0.0f32;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let f = stack.pick(ch);
        let sf = f.as_scaled(scale);
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, gid);
        }
        w += sf.h_advance(gid);
        prev = Some(gid);
    }
    w
}

fn truncate_text_px(stack: &FontStack<'_>, text: &str, px: f32, max_w: f32) -> String {
    if measure_text_width(stack, text, px) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let cand = format!("{out}{ch}\u{2026}");
        if measure_text_width(stack, &cand, px) > max_w {
            break;
        }
        out.push(ch);
    }
    format!("{out}\u{2026}")
}

fn draw_text_line(
    canvas: &mut RgbaImage,
    stack: &FontStack<'_>,
    text: &str,
    x_left: f32,
    y_top: f32,
    px: f32,
    max_w: f32,
    color: Rgba<u8>,
    centered: bool,
) {
    if text.trim().is_empty() {
        return;
    }
    let clipped = truncate_text_px(stack, text, px, max_w);
    let line_w = measure_text_width(stack, &clipped, px);
    let mut pen_x = if centered {
        x_left + ((max_w - line_w) * 0.5).max(0.0)
    } else {
        x_left
    };
    let scale = PxScale::from(px);
    let ascent = stack.primary.as_scaled(scale).ascent();
    let baseline_y = y_top + ascent;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in clipped.chars() {
        let f = stack.pick(ch);
        let sf = f.as_scaled(scale);
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            pen_x += sf.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, point(pen_x, baseline_y));
        if let Some(outlined) = f.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let bx = bounds.min.x.floor() as i32;
            let by = bounds.min.y.floor() as i32;
            outlined.draw(|gx, gy, cov| {
                let a = ((color[3] as f32) * cov).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    blend_px(
                        canvas,
                        bx + gx as i32,
                        by + gy as i32,
                        Rgba([color[0], color[1], color[2], a]),
                    );
                }
            });
        }
        pen_x += sf.h_advance(gid);
        prev = Some(gid);
    }
}

/// Builds the Vinyl Platter sprite supporting all 4 approved Vinyl recordings:
/// - `full_art == false`: Partial Art matte-black grooved vinyl platter + circular center album label (0.37 R)
/// - `full_art == true`: Full Art picture-disc vinyl platter + concentric vinyl micro-grooves + dark outer bezel
/// - `photorealistic == false`: Simplified spindle ring + crisp white center dot
/// - `photorealistic == true`: Realistic 3D metallic silver spindle dome
fn build_vinyl_wheel_sprite(
    art_img: Option<&RgbaImage>,
    radius: f32,
    full_art: bool,
    photorealistic: bool,
    accent: [u8; 3],
) -> RgbaImage {
    let side = (radius * 2.0 + 8.0).ceil() as u32;
    let c = side as f32 * 0.5;
    let mut sprite = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
    let resized_art = art_img.map(|a| {
        let d = (radius * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let label_r = radius * 0.37;
    let label_art = art_img.map(|a| {
        let d = (label_r * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let art_off = (c - radius).round() as i32;
    let lbl_off = (c - label_r).round() as i32;

    for y in 0..side {
        for x in 0..side {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > radius + 0.8 {
                continue;
            }
            let edge_aa = (radius + 0.8 - dist).clamp(0.0, 1.0);
            let r_norm = dist / radius;
            let angle = dy.atan2(dx);
            let sheen = ((angle * 2.0 - 0.72).cos().max(0.0)).powi(4) * 32.0
                + ((angle * 2.0 + 0.85).cos().max(0.0)).powi(8) * 14.0;
            let groove = ((r_norm * 235.0).sin() * 0.5 + 0.5) * 9.5
                + ((r_norm * 92.0).sin() * 0.5 + 0.5) * 4.0;

            let mut rgb = if r_norm > 0.962 {
                // Dark outer vinyl rim bezel
                let rim = 16.0 + sheen * 0.45;
                [rim, rim + 1.0, rim + 3.0]
            } else if !full_art && r_norm > 0.37 {
                // Approved Partial Art: deep matte-black grooved vinyl platter
                let v = 13.0 + groove * 1.10 + sheen * 0.92;
                [v, v + 1.0, v + 2.5]
            } else if !full_art {
                // Circular center album artwork label
                if let Some(ref lbl) = label_art {
                    let ax = (x as i32 - lbl_off).clamp(0, lbl.width() as i32 - 1) as u32;
                    let ay = (y as i32 - lbl_off).clamp(0, lbl.height() as i32 - 1) as u32;
                    let p = lbl.get_pixel(ax, ay);
                    [p[0] as f32, p[1] as f32, p[2] as f32]
                } else {
                    [accent[0] as f32 * 0.65 + 24.0, accent[1] as f32 * 0.65 + 28.0, accent[2] as f32 * 0.65 + 36.0]
                }
            } else if let Some(ref art) = resized_art {
                let ax = (x as i32 - art_off).clamp(0, art.width() as i32 - 1) as u32;
                let ay = (y as i32 - art_off).clamp(0, art.height() as i32 - 1) as u32;
                let p = art.get_pixel(ax, ay);
                [
                    (p[0] as f32 * 0.93 + groove * 0.8 + sheen * 0.55).clamp(0.0, 255.0),
                    (p[1] as f32 * 0.93 + groove * 0.8 + sheen * 0.55).clamp(0.0, 255.0),
                    (p[2] as f32 * 0.93 + groove * 0.8 + sheen * 0.55).clamp(0.0, 255.0),
                ]
            } else {
                [
                    accent[0] as f32 * 0.35 + 22.0 + groove,
                    accent[1] as f32 * 0.35 + 26.0 + groove,
                    accent[2] as f32 * 0.35 + 34.0 + groove,
                ]
            };

            // Inner run-out ring shadow around 0.37 R
            if (r_norm - 0.37).abs() < 0.008 {
                rgb[0] *= 0.72;
                rgb[1] *= 0.72;
                rgb[2] *= 0.72;
            }

            sprite.put_pixel(
                x,
                y,
                Rgba([
                    rgb[0].clamp(0.0, 255.0) as u8,
                    rgb[1].clamp(0.0, 255.0) as u8,
                    rgb[2].clamp(0.0, 255.0) as u8,
                    (255.0 * edge_aa).round() as u8,
                ]),
            );
        }
    }

    draw_aa_ring(&mut sprite, c, c, radius * 0.962, 3.0, Rgba([10, 12, 16, 220]));
    draw_aa_ring(&mut sprite, c, c, radius * 0.37, 2.2, Rgba([14, 16, 22, 175]));
    if photorealistic {
        // Realistic metallic 3D spindle pin
        draw_aa_disc(&mut sprite, c, c, radius * 0.044, Rgba([22, 24, 30, 245]));
        draw_aa_disc(&mut sprite, c, c, radius * 0.033, Rgba([176, 182, 192, 255]));
        draw_aa_disc(&mut sprite, c - radius * 0.007, c - radius * 0.007, radius * 0.015, Rgba([242, 246, 252, 255]));
        draw_aa_ring(&mut sprite, c, c, radius * 0.034, 1.8, Rgba([64, 68, 76, 230]));
    } else {
        // Approved Simplified spindle ring + crisp white center dot
        if full_art {
            draw_aa_disc(&mut sprite, c, c, radius * 0.118, Rgba([20, 22, 28, 225]));
            draw_aa_ring(&mut sprite, c, c, radius * 0.118, 2.6, Rgba([218, 224, 234, 215]));
        }
        draw_aa_disc(&mut sprite, c, c, radius * 0.038, Rgba([246, 248, 252, 255]));
    }
    sprite
}

/// Builds the Cassette Spool sprite supporting all 4 approved Cassette recordings:
/// - `full_art == false`: Approved Partial Art spool (brushed-silver outer rim + wide dark
///   concentrically grooved magnetic tape pack `0.425..0.935 R` + circular center album art + 3-slot hub)
/// - `full_art == true`: Approved Full Art spool (continuous radial-grooved album art `0..0.935 R`
///   inside brushed-silver outer rim + 3-slot center hub)
fn build_cassette_reel_sprite(
    art_img: Option<&RgbaImage>,
    radius: f32,
    full_art: bool,
    photorealistic: bool,
    accent: [u8; 3],
) -> RgbaImage {
    let side = (radius * 2.0 + 8.0).ceil() as u32;
    let c = side as f32 * 0.5;
    let mut sprite = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
    let resized_art = art_img.map(|a| {
        let d = (radius * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let center_r = radius * 0.425;
    let center_art = art_img.map(|a| {
        let d = (center_r * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let art_off = (c - radius).round() as i32;
    let ctr_off = (c - center_r).round() as i32;

    for y in 0..side {
        for x in 0..side {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > radius + 0.8 {
                continue;
            }
            let edge_aa = (radius + 0.8 - dist).clamp(0.0, 1.0);
            let r_norm = dist / radius;
            let angle = dy.atan2(dx);
            let sheen = ((angle * 2.0 + 0.65).cos().max(0.0)).powi(3) * 32.0;
            let ring_tex = ((r_norm * 190.0).sin() * 0.5 + 0.5) * 10.0;

            let rgb = if r_norm > 0.942 {
                // Brushed metallic outer flange rim
                let prof = (((r_norm - 0.942) / 0.058) * std::f32::consts::PI).sin();
                let m = (138.0 + prof * 62.0 + sheen * 0.7).clamp(55.0, 244.0);
                [m, m + 3.0, m + 7.0]
            } else if full_art {
                let art_px = if let Some(ref art) = resized_art {
                    let ax = (x as i32 - art_off).clamp(0, art.width() as i32 - 1) as u32;
                    let ay = (y as i32 - art_off).clamp(0, art.height() as i32 - 1) as u32;
                    let p = art.get_pixel(ax, ay);
                    [p[0] as f32, p[1] as f32, p[2] as f32]
                } else {
                    [accent[0] as f32 * 0.55 + 65.0, accent[1] as f32 * 0.55 + 78.0, accent[2] as f32 * 0.55 + 95.0]
                };
                [
                    (art_px[0] * 0.93 + ring_tex * 0.85 + sheen * 0.45).clamp(0.0, 255.0),
                    (art_px[1] * 0.93 + ring_tex * 0.85 + sheen * 0.45).clamp(0.0, 255.0),
                    (art_px[2] * 0.93 + ring_tex * 0.85 + sheen * 0.45).clamp(0.0, 255.0),
                ]
            } else if r_norm > 0.422 {
                // Approved Partial Art: dark warm-graphite concentrically wound magnetic tape pack
                let fine_tape = ((r_norm * 310.0).sin() * 0.5 + 0.5) * 9.0
                    + ((r_norm * 95.0).cos() * 0.5 + 0.5) * 5.0;
                let base = if photorealistic { 34.0 } else { 24.0 } + fine_tape + sheen * 0.62;
                [
                    (base * 1.06).clamp(0.0, 255.0),
                    (base * 0.99).clamp(0.0, 255.0),
                    (base * 0.86).clamp(0.0, 255.0),
                ]
            } else {
                // Circular center album art inside 0.422 R
                let art_px = if let Some(ref ctr) = center_art {
                    let ax = (x as i32 - ctr_off).clamp(0, ctr.width() as i32 - 1) as u32;
                    let ay = (y as i32 - ctr_off).clamp(0, ctr.height() as i32 - 1) as u32;
                    let p = ctr.get_pixel(ax, ay);
                    [p[0] as f32, p[1] as f32, p[2] as f32]
                } else {
                    [accent[0] as f32 * 0.65 + 45.0, accent[1] as f32 * 0.65 + 55.0, accent[2] as f32 * 0.65 + 70.0]
                };
                [
                    (art_px[0] * 0.95 + ring_tex * 0.5).clamp(0.0, 255.0),
                    (art_px[1] * 0.95 + ring_tex * 0.5).clamp(0.0, 255.0),
                    (art_px[2] * 0.95 + ring_tex * 0.5).clamp(0.0, 255.0),
                ]
            };

            sprite.put_pixel(
                x,
                y,
                Rgba([
                    rgb[0] as u8,
                    rgb[1] as u8,
                    rgb[2] as u8,
                    (255.0 * edge_aa).round() as u8,
                ]),
            );
        }
    }

    draw_aa_ring(&mut sprite, c, c, radius * 0.942, 3.2, Rgba([24, 26, 32, 230]));
    draw_aa_ring(&mut sprite, c, c, radius * 0.422, 3.0, Rgba([16, 18, 24, 210]));
    // 3-slot machined cassette spindle hub
    let hub_r = radius * 0.112;
    draw_aa_disc(&mut sprite, c, c, hub_r + 3.0, Rgba([20, 22, 28, 220]));
    draw_aa_disc(&mut sprite, c, c, hub_r, Rgba([202, 208, 216, 255]));
    draw_aa_ring(&mut sprite, c, c, hub_r, 2.4, Rgba([56, 62, 70, 240]));
    for k in 0..3 {
        let a = k as f32 * std::f32::consts::TAU / 3.0 - 0.52;
        draw_aa_segment(
            &mut sprite,
            c + a.cos() * (hub_r * 0.36),
            c + a.sin() * (hub_r * 0.36),
            c + a.cos() * (hub_r * 0.92),
            c + a.sin() * (hub_r * 0.92),
            (radius * 0.016).max(5.5),
            Rgba([22, 24, 30, 255]),
        );
    }
    draw_aa_disc(&mut sprite, c, c, hub_r * 0.40, Rgba([16, 18, 24, 255]));
    sprite
}

/// Draws either the unclipped Photorealistic Chrome S-shaped Tonearm (`tonearm_flat.png`)
/// or the exact Simplified Bent Vector Tonearm (with full top counterweight, dual-screw headshell,
/// finger lift, and white stylus tip).
fn draw_tonearm_on_fg(fg: &mut RgbaImage, disc_cx: f32, disc_cy: f32, disc_r: f32, photorealistic: bool) {
    // Pivot positioned at (882, 212) so 100% of the top counterweight and anti-skate dial stay inside 1080x1920!
    let pivot = (882.0f32, 212.0f32);
    let stylus = (disc_cx + disc_r * 0.48, disc_cy + disc_r * 0.40);

    if photorealistic {
        if let Ok(dyn_img) = image::load_from_memory(TONEARM_PNG) {
            let ta = dyn_img.to_rgba8();
            let (iw, ih) = (ta.width() as f32, ta.height() as f32);
            let piv_i = (1349.0 * (iw / 2720.0), 320.0 * (ih / 1530.0));
            let sty_i = (1203.0 * (iw / 2720.0), 1447.0 * (ih / 1530.0));
            let iv = (sty_i.0 - piv_i.0, sty_i.1 - piv_i.1);
            let wv = (stylus.0 - pivot.0, stylus.1 - pivot.1);
            let i_len = (iv.0 * iv.0 + iv.1 * iv.1).sqrt().max(1.0);
            let w_len = (wv.0 * wv.0 + wv.1 * wv.1).sqrt().max(1.0);
            let scale = w_len / i_len;
            let rot = wv.1.atan2(wv.0) - iv.1.atan2(iv.0);
            let (sr, cr) = rot.sin_cos();
            let inv_s = 1.0 / scale.max(0.05);

            for y in 0..920i32 {
                for x in 320..1080i32 {
                    let dx = (x as f32 - pivot.0) * inv_s;
                    let dy = (y as f32 - pivot.1) * inv_s;
                    let sx = piv_i.0 + dx * cr + dy * sr;
                    let sy = piv_i.1 - dx * sr + dy * cr;
                    if sx >= 0.0 && sy >= 0.0 && sx < iw - 2.0 && sy < ih - 2.0 {
                        let p = sample_bilinear(&ta, sx, sy);
                        if p[3] > 2 {
                            blend_px(fg, x, y, p);
                        }
                    }
                }
            }
            return;
        }
    }

    // Approved Simplified Tonearm (exact gimbal, full rear counterweight, elbow bend, 2-screw headshell + finger lift)
    let dir_x = stylus.0 - pivot.0;
    let dir_y = stylus.1 - pivot.1;
    let len = (dir_x * dir_x + dir_y * dir_y).sqrt().max(1.0);
    let ux = dir_x / len;
    let uy = dir_y / len;
    let px = -uy;
    let py = ux;

    // 1. Circular dark plinth + light-grey gimbal disc + dark center pivot
    draw_aa_disc(fg, pivot.0, pivot.1, 96.0, Rgba([20, 23, 29, 248]));
    draw_aa_disc(fg, pivot.0, pivot.1, 72.0, Rgba([218, 223, 230, 255]));
    draw_aa_ring(fg, pivot.0, pivot.1, 72.0, 2.0, Rgba([136, 142, 152, 230]));
    draw_aa_disc(fg, pivot.0, pivot.1, 23.0, Rgba([32, 36, 42, 255]));

    // 2. Full rear counterweight sticking out top-right (completely unclipped)
    draw_aa_segment(
        fg,
        pivot.0 - ux * 18.0,
        pivot.1 - uy * 18.0,
        pivot.0 - ux * 86.0,
        pivot.1 - uy * 86.0,
        42.0,
        Rgba([198, 204, 212, 255]),
    );
    draw_aa_segment(
        fg,
        pivot.0 - ux * 70.0,
        pivot.1 - uy * 70.0,
        pivot.0 - ux * 96.0,
        pivot.1 - uy * 96.0,
        46.0,
        Rgba([242, 245, 250, 255]),
    );

    // 3. Bent aluminum arm tube with soft drop shadow
    let elbow = (
        pivot.0 + ux * (len * 0.75) - px * 38.0,
        pivot.1 + uy * (len * 0.75) - py * 38.0,
    );
    let collar = (stylus.0 - ux * 58.0 + px * 4.0, stylus.1 - uy * 58.0 + py * 4.0);
    draw_aa_segment(fg, pivot.0 + 7.0, pivot.1 + 12.0, elbow.0 + 7.0, elbow.1 + 12.0, 19.0, Rgba([0, 0, 0, 110]));
    draw_aa_segment(fg, elbow.0 + 7.0, elbow.1 + 12.0, collar.0 + 7.0, collar.1 + 12.0, 18.0, Rgba([0, 0, 0, 110]));
    draw_aa_segment(fg, pivot.0, pivot.1, elbow.0, elbow.1, 16.5, Rgba([228, 233, 240, 255]));
    draw_aa_segment(fg, elbow.0, elbow.1, collar.0, collar.1, 15.5, Rgba([228, 233, 240, 255]));
    draw_aa_segment(fg, pivot.0 - 2.0, pivot.1 - 2.0, elbow.0 - 2.0, elbow.1 - 2.0, 4.5, Rgba([252, 254, 255, 210]));

    // 4. Angled black headshell + finger lift + 2 white screw rings + white stylus tip
    let hdx = stylus.0 - collar.0;
    let hdy = stylus.1 - collar.1;
    let hlen = (hdx * hdx + hdy * hdy).sqrt().max(1.0);
    let (hux, huy) = (hdx / hlen, hdy / hlen);
    let (hpx, hpy) = (-huy, hux);

    draw_aa_segment(fg, collar.0, collar.1, stylus.0, stylus.1, 46.0, Rgba([22, 24, 30, 255]));
    draw_aa_segment(
        fg,
        collar.0 + hux * 18.0 - hpx * 22.0,
        collar.1 + huy * 18.0 - hpy * 22.0,
        collar.0 + hux * 26.0 - hpx * 56.0,
        collar.1 + huy * 26.0 - hpy * 56.0,
        7.5,
        Rgba([226, 231, 238, 255]),
    );
    let s1 = (collar.0 + hux * 18.0, collar.1 + huy * 18.0);
    let s2 = (collar.0 + hux * 40.0, collar.1 + huy * 40.0);
    draw_aa_ring(fg, s1.0, s1.1, 7.5, 2.4, Rgba([238, 242, 248, 255]));
    draw_aa_ring(fg, s2.0, s2.1, 7.5, 2.4, Rgba([238, 242, 248, 255]));

    let tip = (stylus.0 + hux * 26.0, stylus.1 + huy * 26.0);
    draw_aa_segment(fg, stylus.0, stylus.1, tip.0, tip.1, 5.5, Rgba([242, 246, 252, 255]));
    draw_aa_disc(fg, tip.0, tip.1, 7.0, Rgba([255, 255, 255, 255]));
}

/// Simplified 3-roller + 1-head + green/red LED diagonal upper-left cassette feeder (zero spool overlap).
fn draw_cassette_guides_on_bg(bg: &mut RgbaImage, supply_c: (f32, f32), takeup_c: (f32, f32), reel_r: f32) {
    let r1 = (118.0f32, 560.0f32);
    let r2 = (306.0f32, 488.0f32);
    let r3 = (452.0f32, 165.0f32);
    let roller_r = 34.0f32;

    let pts = [
        (supply_c.0 - reel_r * 0.42, supply_c.1 - reel_r * 0.88),
        (r1.0 - roller_r * 0.72, r1.1 - roller_r * 0.55),
        (r1.0 + roller_r * 0.15, r1.1 - roller_r * 0.94),
        (r2.0 + roller_r * 0.35, r2.1 + roller_r * 0.88),
        (r2.0 + roller_r * 0.88, r2.1 - roller_r * 0.28),
        (r3.0 - roller_r * 0.75, r3.1 + roller_r * 0.52),
        (r3.0 - roller_r * 0.10, r3.1 - roller_r * 0.95),
        (takeup_c.0 - reel_r * 0.56, takeup_c.1 - reel_r * 0.81),
    ];
    for w in pts.windows(2) {
        draw_aa_segment(bg, w[0].0 + 3.0, w[0].1 + 5.0, w[1].0 + 3.0, w[1].1 + 5.0, 8.5, Rgba([0, 0, 0, 130]));
        draw_aa_segment(bg, w[0].0, w[0].1, w[1].0, w[1].1, 5.5, Rgba([22, 24, 30, 255]));
        draw_aa_segment(bg, w[0].0, w[0].1, w[1].0, w[1].1, 1.8, Rgba([168, 178, 192, 118]));
    }

    // Tilted Magnetic Tape Head along r2 -> r3
    let run_dx = r3.0 - r2.0;
    let run_dy = r3.1 - r2.1;
    let run_len = (run_dx * run_dx + run_dy * run_dy).sqrt().max(1.0);
    let (ux, uy) = (run_dx / run_len, run_dy / run_len);
    let (px, py) = (-uy, ux);

    let hx = r2.0 + run_dx * 0.44;
    let hy = r2.1 + run_dy * 0.44;
    draw_aa_segment(bg, hx - ux * 34.0 - px * 22.0, hy - uy * 34.0 - py * 22.0, hx + ux * 34.0 - px * 22.0, hy + uy * 34.0 - py * 22.0, 42.0, Rgba([146, 154, 166, 255]));
    draw_aa_disc(bg, hx - ux * 20.0 - px * 26.0, hy - uy * 20.0 - py * 26.0, 4.5, Rgba([28, 32, 38, 255]));
    draw_aa_disc(bg, hx + ux * 20.0 - px * 26.0, hy + uy * 20.0 - py * 26.0, 4.5, Rgba([28, 32, 38, 255]));
    draw_aa_segment(bg, hx - ux * 30.0 + px * 16.0, hy - uy * 30.0 + py * 16.0, hx + ux * 30.0 + px * 16.0, hy + uy * 30.0 + py * 16.0, 28.0, Rgba([34, 38, 46, 255]));
    draw_aa_segment(bg, hx - ux * 22.0 + px * 14.0, hy - uy * 22.0 + py * 14.0, hx + ux * 22.0 + px * 14.0, hy + uy * 22.0 + py * 14.0, 20.0, Rgba([218, 164, 82, 255]));
    draw_aa_segment(bg, hx - px * 16.0, hy - py * 16.0, hx + px * 6.0, hy + py * 6.0, 16.0, Rgba([232, 236, 244, 255]));

    // Dual Green/Red LED sensor block above head
    let lx = r2.0 + run_dx * 0.78;
    let ly = r2.1 + run_dy * 0.78;
    draw_aa_segment(bg, lx - px * 20.0, ly - py * 20.0, lx + px * 18.0, ly + py * 18.0, 32.0, Rgba([22, 26, 32, 245]));
    draw_aa_disc(bg, lx - px * 11.0, ly - py * 11.0, 14.0, Rgba([64, 238, 120, 75]));
    draw_aa_disc(bg, lx - px * 11.0, ly - py * 11.0, 7.0, Rgba([82, 248, 134, 255]));
    draw_aa_disc(bg, lx + px * 9.0, ly + py * 9.0, 5.0, Rgba([138, 32, 36, 255]));

    // Three Pinholed Silver Guide Rollers
    for (idx, rc) in [r1, r2, r3].iter().enumerate() {
        draw_aa_disc(bg, rc.0 + 3.0, rc.1 + 5.0, roller_r + 2.0, Rgba([0, 0, 0, 120]));
        draw_aa_disc(bg, rc.0, rc.1, roller_r, Rgba([44, 48, 56, 255]));
        draw_aa_disc(bg, rc.0, rc.1, roller_r * 0.86, Rgba([198, 205, 215, 255]));
        for hole in 0..3 {
            let ha = idx as f32 * 0.65 + hole as f32 * (std::f32::consts::TAU / 3.0);
            draw_aa_disc(
                bg,
                rc.0 + ha.cos() * (roller_r * 0.48),
                rc.1 + ha.sin() * (roller_r * 0.48),
                5.0,
                Rgba([34, 38, 46, 255]),
            );
        }
        draw_aa_disc(bg, rc.0, rc.1, 7.5, Rgba([22, 25, 31, 255]));
    }
}

/// Photorealistic Brushed-Metal Upper Feeder (`flanges_mechanism.png` upper feeder isolated cleanly
/// from both spools and rotated into the upper-left diagonal zone with zero spool overlap).
fn draw_photorealistic_cassette_feeder_on_bg(
    bg: &mut RgbaImage,
    supply_c: (f32, f32),
    takeup_c: (f32, f32),
    reel_r: f32,
) {
    let src_cx = 1031.5f32;
    let src_cy = 223.5f32;
    let dst_cx = 235.0f32;
    let dst_cy = 265.0f32;
    let scale = 0.72f32;
    let rot = -0.62f32;
    let (sr, cr) = rot.sin_cos();
    let map_pt = |sx: f32, sy: f32| -> (f32, f32) {
        let dx = (sx - src_cx) * scale;
        let dy = (sy - src_cy) * scale;
        (dst_cx + dx * cr - dy * sr, dst_cy + dx * sr + dy * cr)
    };

    // Connect authentic dark-brown magnetic tape ribbons cleanly from the feeder's outer guide rollers into both spools
    let left_roller = map_pt(756.9, 215.2);
    let right_roller = map_pt(1294.7, 144.4);
    let sup_attach = (supply_c.0 - reel_r * 0.46, supply_c.1 - reel_r * 0.87);
    let tak_attach = (takeup_c.0 - reel_r * 0.50, takeup_c.1 - reel_r * 0.85);

    draw_aa_segment(bg, sup_attach.0 + 2.0, sup_attach.1 + 4.0, left_roller.0 - 16.0, left_roller.1 + 4.0, 7.0, Rgba([0, 0, 0, 115]));
    draw_aa_segment(bg, sup_attach.0, sup_attach.1, left_roller.0 - 16.0, left_roller.1, 4.8, Rgba([44, 30, 22, 248]));
    draw_aa_segment(bg, right_roller.0 + 8.0, right_roller.1 - 10.0, tak_attach.0 + 2.0, tak_attach.1 + 4.0, 7.0, Rgba([0, 0, 0, 115]));
    draw_aa_segment(bg, right_roller.0 + 8.0, right_roller.1 - 14.0, tak_attach.0, tak_attach.1, 4.8, Rgba([44, 30, 22, 248]));

    if let Ok(dyn_img) = image::load_from_memory(FLANGES_MECHANISM_PNG) {
        let src = dyn_img.to_rgba8();
        let (iw, ih) = (src.width() as f32, src.height() as f32);
        let s_ratio = iw / 2720.0;
        let lc = (745.0 * s_ratio, 747.0 * s_ratio);
        let rc = (1934.0 * s_ratio, 745.0 * s_ratio);
        let excl_r2 = (476.0 * s_ratio + 10.0).powi(2);
        let inv_s = 1.0 / scale;

        for y in 20..600i32 {
            for x in 0..560i32 {
                let dx = (x as f32 - dst_cx) * inv_s;
                let dy = (y as f32 - dst_cy) * inv_s;
                let sx = src_cx + dx * cr + dy * sr;
                let sy = src_cy - dx * sr + dy * cr;
                if sx >= 715.0 && sx <= 1355.0 && sy >= 98.0 && sy <= 355.0 && sx < iw - 2.0 && sy < ih - 2.0 {
                    let dl2 = (sx - lc.0).powi(2) + (sy - lc.1).powi(2);
                    let dr2 = (sx - rc.0).powi(2) + (sy - rc.1).powi(2);
                    if dl2 > excl_r2 && dr2 > excl_r2 {
                        let p = sample_bilinear(&src, sx, sy);
                        if p[3] > 6 {
                            blend_px(bg, x, y, p);
                        }
                    }
                }
            }
        }
    }
}

/// Approved Shared Chrome across all 8 Share Captures:
/// - Exact 8 circular right-side UI buttons with coral-red icons
/// - Clean bottom-left track title, artist, source, and synced lyric preview
/// - Clean horizontal playback seek bar (ZERO FLAC/bitrate strip, ZERO volume bar, ZERO Android dock)
/// - Side-by-side ReChord rounded-square logo + white "ReChord" wordmark centered at the bottom
fn draw_player_chrome_and_text(fg: &mut RgbaImage, req: &SnippetExportRequest) {
    let cjk_bytes = load_system_cjk_fallback_bytes();
    let cjk_font = cjk_bytes
        .as_deref()
        .and_then(|b| FontRef::try_from_slice_and_index(b, 0).ok());
    let dev_font = FontRef::try_from_slice(FONT_DEVANAGARI).ok();
    let bold_ref = FontRef::try_from_slice(FONT_BOLD).expect("Inter-ExtraBold");
    let semi_ref = FontRef::try_from_slice(FONT_SEMIBOLD).expect("Inter-SemiBold");
    let reg_ref = FontRef::try_from_slice(FONT_REGULAR).expect("Inter-Regular");

    let stack_bold = FontStack { primary: bold_ref, devanagari: dev_font.clone(), cjk: cjk_font.clone() };
    let stack_semi = FontStack { primary: semi_ref, devanagari: dev_font.clone(), cjk: cjk_font.clone() };
    let stack_reg = FontStack { primary: reg_ref, devanagari: dev_font, cjk: cjk_font };

    // 1. Right-side vertical rail: all 8 actual UI buttons
    let rail_x = 986.0f32;
    let rail_ys = [972.0f32, 1066.0, 1160.0, 1254.0, 1348.0, 1442.0, 1536.0, 1630.0];
    let coral = Rgba([226, 98, 92, 255]);
    for (idx, &ry) in rail_ys.iter().enumerate() {
        draw_aa_disc(fg, rail_x, ry + 3.0, 40.0, Rgba([0, 0, 0, 72]));
        draw_aa_disc(fg, rail_x, ry, 39.0, Rgba([28, 34, 46, 205]));
        draw_aa_ring(fg, rail_x, ry, 39.0, 1.8, Rgba([130, 144, 168, 72]));
        match idx {
            0 => {
                // Layout switch diamond + subtle side brackets
                draw_aa_segment(fg, rail_x, ry - 11.5, rail_x + 11.5, ry, 2.5, coral);
                draw_aa_segment(fg, rail_x + 11.5, ry, rail_x, ry + 11.5, 2.5, coral);
                draw_aa_segment(fg, rail_x, ry + 11.5, rail_x - 11.5, ry, 2.5, coral);
                draw_aa_segment(fg, rail_x - 11.5, ry, rail_x, ry - 11.5, 2.5, coral);
                draw_aa_segment(fg, rail_x - 16.5, ry - 6.0, rail_x - 19.0, ry, 2.0, coral);
                draw_aa_segment(fg, rail_x - 19.0, ry, rail_x - 16.5, ry + 6.0, 2.0, coral);
                draw_aa_segment(fg, rail_x + 16.5, ry - 6.0, rail_x + 19.0, ry, 2.0, coral);
                draw_aa_segment(fg, rail_x + 19.0, ry, rail_x + 16.5, ry + 6.0, 2.0, coral);
            }
            1 => {
                for dx in [-10.0f32, 0.0, 10.0] {
                    draw_aa_disc(fg, rail_x + dx, ry, 2.9, coral);
                }
            }
            2 => {
                draw_aa_ring(fg, rail_x - 5.5, ry - 3.5, 5.8, 2.6, coral);
                draw_aa_ring(fg, rail_x + 5.5, ry - 3.5, 5.8, 2.6, coral);
                draw_aa_segment(fg, rail_x - 11.0, ry - 0.5, rail_x, ry + 12.5, 2.6, coral);
                draw_aa_segment(fg, rail_x + 11.0, ry - 0.5, rail_x, ry + 12.5, 2.6, coral);
            }
            3 => {
                draw_aa_segment(fg, rail_x - 9.5, ry - 9.0, rail_x - 9.5, ry + 9.0, 2.8, coral);
                draw_aa_triangle(fg, (rail_x - 6.5, ry), (rail_x + 9.5, ry - 9.5), (rail_x + 9.5, ry + 9.5), coral);
            }
            4 => {
                if req.is_playing {
                    draw_aa_segment(fg, rail_x - 5.5, ry - 10.0, rail_x - 5.5, ry + 10.0, 4.4, coral);
                    draw_aa_segment(fg, rail_x + 5.5, ry - 10.0, rail_x + 5.5, ry + 10.0, 4.4, coral);
                } else {
                    draw_aa_triangle(fg, (rail_x - 7.5, ry - 11.0), (rail_x + 11.5, ry), (rail_x - 7.5, ry + 11.0), coral);
                }
            }
            5 => {
                draw_aa_segment(fg, rail_x + 9.5, ry - 9.0, rail_x + 9.5, ry + 9.0, 2.8, coral);
                draw_aa_triangle(fg, (rail_x + 6.5, ry), (rail_x - 9.5, ry - 9.5), (rail_x - 9.5, ry + 9.5), coral);
            }
            6 => {
                for (dx, ky) in [(-9.5f32, -3.5f32), (0.0, 4.5), (9.5, -2.0)] {
                    draw_aa_segment(fg, rail_x + dx, ry - 11.5, rail_x + dx, ry + 11.5, 2.4, coral);
                    draw_aa_disc(fg, rail_x + dx, ry + ky, 3.6, coral);
                }
            }
            _ => {
                let (a, b, c) = ((rail_x - 8.5, ry), (rail_x + 7.5, ry - 8.5), (rail_x + 7.5, ry + 8.5));
                draw_aa_segment(fg, a.0, a.1, b.0, b.1, 2.4, coral);
                draw_aa_segment(fg, a.0, a.1, c.0, c.1, 2.4, coral);
                for pt in [a, b, c] {
                    draw_aa_disc(fg, pt.0, pt.1, 3.8, coral);
                }
            }
        }
    }

    if req.frame_style == SnippetFrameStyle::Poster {
        let hero_lyric = if !req.lyric_line.trim().is_empty() {
            req.lyric_line.trim().to_string()
        } else if !req.track.album.trim().is_empty() {
            req.track.album.clone()
        } else {
            req.track.title.clone()
        };
        let words: Vec<&str> = hero_lyric.split_whitespace().collect();
        let mid = ((words.len() + 1) / 2).max(1).min(words.len());
        let l1 = words[..mid].join(" ");
        let l2 = if mid < words.len() { words[mid..].join(" ") } else { String::new() };
        draw_text_line(fg, &stack_bold, &l1, 56.0, 1120.0, 72.0, 840.0, Rgba([250, 248, 245, 255]), false);
        if !l2.is_empty() {
            draw_text_line(fg, &stack_bold, &l2, 56.0, 1212.0, 66.0, 840.0, Rgba([220, 218, 214, 155]), false);
        }
    }

    // 2. Bottom-left Track Metadata + Synced Lyric Preview
    let left_x = 56.0f32;
    let max_meta_w = 840.0f32;
    let white_hi = Rgba([246, 247, 250, 255]);
    let sub_col = Rgba([202, 208, 218, 238]);
    let src_col = Rgba([162, 170, 184, 224]);

    draw_text_line(fg, &stack_bold, &req.track.title, left_x, 1432.0, 58.0, max_meta_w, white_hi, false);
    draw_text_line(fg, &stack_reg, &req.track.artist, left_x, 1506.0, 36.0, max_meta_w, sub_col, false);

    let raw_src = req.source_label.trim();
    let playing_from = if raw_src.is_empty() {
        "Playing from Local Music".to_string()
    } else if raw_src.to_ascii_lowercase().starts_with("playing from") {
        raw_src.to_string()
    } else {
        format!("Playing from {raw_src}")
    };
    draw_text_line(fg, &stack_reg, &playing_from, left_x, 1556.0, 27.0, max_meta_w, src_col, false);

    if !req.lyric_line.trim().is_empty() && req.frame_style != SnippetFrameStyle::Poster {
        let preview = format!("{} \u{203a}", req.lyric_line.trim());
        draw_text_line(fg, &stack_reg, &preview, left_x, 1618.0, 31.0, max_meta_w, white_hi, false);
    }

    // 3. Clean Horizontal Playback Seek Bar (no FLAC/bitrate, no volume bar, no Android nav icons)
    let seek_y = 1738.0f32;
    let seek_l = 56.0f32;
    let seek_r = 1024.0f32;
    draw_aa_segment(fg, seek_l, seek_y, seek_r, seek_y, 6.0, Rgba([120, 130, 146, 105]));
    let knob_x = seek_l + (seek_r - seek_l) * req.progress_01.clamp(0.08, 0.92);
    draw_aa_segment(fg, seek_l, seek_y, knob_x, seek_y, 6.0, Rgba([244, 246, 250, 242]));
    draw_aa_disc(fg, knob_x, seek_y, 12.0, Rgba([252, 253, 255, 255]));

    // 4. Side-by-Side ReChord Rounded-Square Badge + "ReChord" Wordmark Centered at Bottom
    let brand_y = 1836.0f32;
    let label_px = 40.0f32;
    let badge_sz = 50.0f32;
    let icon_sz = 38u32;
    let gap = 18.0f32;
    let word_w = measure_text_width(&stack_reg, "ReChord", label_px);
    let total_w = badge_sz + gap + word_w;
    let start_x = ((STORY_WIDTH as f32 - total_w) * 0.5).round();
    let badge_cx = start_x + badge_sz * 0.5;

    draw_rounded_box(fg, badge_cx, brand_y, badge_sz * 0.5, badge_sz * 0.5, 13.0, Rgba([18, 21, 28, 245]));
    if let Ok(icon_dyn) = image::load_from_memory(RECHORD_ICON_PNG) {
        let icon_img = imageops::resize(&icon_dyn.to_rgba8(), icon_sz, icon_sz, imageops::FilterType::Lanczos3);
        imageops::overlay(
            fg,
            &icon_img,
            (badge_cx - icon_sz as f32 * 0.5).round() as i64,
            (brand_y - icon_sz as f32 * 0.5).round() as i64,
        );
    }
    draw_text_line(
        fg,
        &stack_reg,
        "ReChord",
        start_x + badge_sz + gap,
        brand_y - label_px * 0.56,
        label_px,
        word_w + 20.0,
        Rgba([244, 246, 250, 248]),
        false,
    );
}

fn paint_adaptive_backdrop(art_img: Option<&RgbaImage>, bg_top: [u8; 3]) -> RgbaImage {
    let mut bg = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([12, 15, 20, 255]));
    let blurred = art_img.map(|src| {
        let tiny = imageops::resize(src, 64, 64, imageops::FilterType::Triangle);
        imageops::resize(&tiny, STORY_WIDTH, STORY_HEIGHT, imageops::FilterType::Triangle)
    });
    for y in 0..STORY_HEIGHT {
        let fy = y as f32 / STORY_HEIGHT as f32;
        let top_w = (1.0 - fy * 1.12).clamp(0.0, 1.0);
        for x in 0..STORY_WIDTH {
            let mut r = bg_top[0] as f32 * top_w * 0.62 + 12.0;
            let mut g = bg_top[1] as f32 * top_w * 0.62 + 15.0;
            let mut b = bg_top[2] as f32 * top_w * 0.62 + 21.0;
            if let Some(ref bl) = blurred {
                let p = bl.get_pixel(x, y);
                let art_w = 0.28 * (1.0 - fy * 0.45);
                r = r * (1.0 - art_w) + p[0] as f32 * art_w;
                g = g * (1.0 - art_w) + p[1] as f32 * art_w;
                b = b * (1.0 - art_w) + p[2] as f32 * art_w;
            }
            bg.put_pixel(
                x,
                y,
                Rgba([
                    r.clamp(0.0, 255.0) as u8,
                    g.clamp(0.0, 255.0) as u8,
                    b.clamp(0.0, 255.0) as u8,
                    255,
                ]),
            );
        }
    }
    bg
}

const VINYL_STORY_CX: i32 = 205;
const VINYL_STORY_CY: i32 = 535;
const VINYL_STORY_R: f32 = 635.0;

const CASSETTE_TAKEUP_CX: i32 = 855;
const CASSETTE_TAKEUP_CY: i32 = 455;
const CASSETTE_SUPPLY_CX: i32 = 215;
const CASSETTE_SUPPLY_CY: i32 = 1025;
const CASSETTE_STORY_R: f32 = 460.0;

fn build_story_layers(
    req: &SnippetExportRequest,
    art_img: Option<&RgbaImage>,
) -> (RgbaImage, Option<RgbaImage>, RgbaImage, RgbaImage) {
    let mut bg = paint_adaptive_backdrop(art_img, req.bg_top_rgb);
    let mut fg = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([0, 0, 0, 0]));

    match req.frame_style {
        SnippetFrameStyle::Vinyl => {
            let (cx, cy, r) = (VINYL_STORY_CX as f32, VINYL_STORY_CY as f32, VINYL_STORY_R);
            draw_aa_disc(&mut bg, cx + 10.0, cy + 18.0, r + 10.0, Rgba([0, 0, 0, 130]));
            let wheel = build_vinyl_wheel_sprite(
                art_img,
                r,
                req.vinyl_full_art,
                req.photorealistic_tonearm,
                req.accent_rgb,
            );
            draw_tonearm_on_fg(&mut fg, cx, cy, r, req.photorealistic_tonearm);
            draw_player_chrome_and_text(&mut fg, req);

            let mut full = bg.clone();
            let half = wheel.width() as i64 / 2;
            imageops::overlay(&mut full, &wheel, cx as i64 - half, cy as i64 - half);
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg, Some(wheel), fg, full)
        }
        SnippetFrameStyle::Cassette => {
            let reel_r = CASSETTE_STORY_R;
            let takeup_c = (CASSETTE_TAKEUP_CX as f32, CASSETTE_TAKEUP_CY as f32);
            let supply_c = (CASSETTE_SUPPLY_CX as f32, CASSETTE_SUPPLY_CY as f32);
            draw_aa_disc(&mut bg, takeup_c.0 + 8.0, takeup_c.1 + 14.0, reel_r + 6.0, Rgba([0, 0, 0, 125]));
            draw_aa_disc(&mut bg, supply_c.0 + 8.0, supply_c.1 + 14.0, reel_r + 6.0, Rgba([0, 0, 0, 125]));
            if req.photorealistic_tonearm {
                draw_photorealistic_cassette_feeder_on_bg(&mut bg, supply_c, takeup_c, reel_r);
            } else {
                draw_cassette_guides_on_bg(&mut bg, supply_c, takeup_c, reel_r);
            }
            let wheel = build_cassette_reel_sprite(
                art_img,
                reel_r,
                req.cassette_full_art,
                req.photorealistic_tonearm,
                req.accent_rgb,
            );
            draw_player_chrome_and_text(&mut fg, req);

            let mut full = bg.clone();
            let half = wheel.width() as i64 / 2;
            imageops::overlay(&mut full, &wheel, takeup_c.0 as i64 - half, takeup_c.1 as i64 - half);
            imageops::overlay(&mut full, &wheel, supply_c.0 as i64 - half, supply_c.1 as i64 - half);
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg, Some(wheel), fg, full)
        }
        SnippetFrameStyle::Poster => {
            let curve_y = |x: f32| -> f32 { 968.0 - 252.0 * (x / STORY_WIDTH as f32).powf(1.35) };
            if let Some(src) = art_img {
                let top_art = imageops::resize(src, STORY_WIDTH, STORY_WIDTH, imageops::FilterType::Lanczos3);
                for x in 0..STORY_WIDTH {
                    let cy = curve_y(x as f32);
                    let max_y = (cy.ceil() as u32 + 2).min(top_art.height()).min(STORY_HEIGHT);
                    for y in 0..max_y {
                        let cov = (cy - y as f32 + 0.5).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            let mut p = *top_art.get_pixel(x, y);
                            p[3] = (255.0 * cov).round() as u8;
                            blend_px(&mut bg, x as i32, y as i32, p);
                        }
                    }
                }
            }
            let arc_y = |x: f32| -> f32 { curve_y(x) + 22.0 };
            let prog_x = 84.0 + (STORY_WIDTH as f32 - 150.0) * req.progress_01.clamp(0.05, 1.0);
            let mut prev_pt = (84.0f32, arc_y(84.0));
            let mut x = 96.0f32;
            while x <= STORY_WIDTH as f32 - 48.0 {
                let ny = arc_y(x);
                let col = if x <= prog_x {
                    Rgba([244, 232, 220, 235])
                } else {
                    Rgba([180, 176, 172, 110])
                };
                draw_aa_segment(&mut fg, prev_pt.0, prev_pt.1, x, ny, 4.0, col);
                prev_pt = (x, ny);
                x += 12.0;
            }
            draw_player_chrome_and_text(&mut fg, req);
            let mut full = bg.clone();
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg, None, fg, full)
        }
    }
}

pub fn compose_story_card_rgba(
    title: &str,
    artist: &str,
    album: &str,
    source_label: &str,
    style: SnippetFrameStyle,
    cover: Option<(u32, u32, &[u8])>,
) -> RgbaImage {
    let art_img = cover.and_then(|(w, h, rgba)| {
        if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
            return None;
        }
        RgbaImage::from_raw(w, h, rgba.to_vec())
    });
    let mut dummy = TrackEntry {
        id: String::new(),
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        year: None,
        track_number: None,
        duration_secs: 0.0,
        format: String::new(),
        sample_rate: 0,
        bit_depth: None,
        bitrate_kbps: 0,
        channels: 2,
        media_kind: crate::library::MediaKind::Audio,
        video_width: 0,
        video_height: 0,
        video_fps: 0.0,
        video_is_hdr: false,
        file_path: None,
        stream_url: None,
        youtube_video_id: None,
        source_label: String::new(),
        favorite: false,
        star_rating: 0,
        play_count: 0,
        added_epoch_secs: 0,
        genre: String::new(),
        last_played_epoch_secs: 0,
        cover_url: None,
    };
    dummy.title = title.to_string();
    dummy.artist = artist.to_string();
    dummy.album = album.to_string();
    let req = SnippetExportRequest {
        track: dummy,
        start_secs: 0.0,
        duration_secs: 15,
        output_dir: PathBuf::new(),
        cover_rgba: None,
        frame_style: style,
        source_label: source_label.to_string(),
        tech_line: String::new(),
        quality_label: String::new(),
        lyric_line: String::new(),
        elapsed_str: "0:15".into(),
        duration_str: "3:45".into(),
        progress_01: 0.34,
        volume_01: 0.72,
        vinyl_full_art: true,
        cassette_full_art: false,
        photorealistic_tonearm: false,
        is_playing: true,
        is_liked: false,
        accent_rgb: [226, 98, 92],
        bg_top_rgb: [36, 48, 66],
    };
    build_story_layers(&req, art_img.as_ref()).3
}

fn resolve_cover_image(req: &SnippetExportRequest) -> Option<RgbaImage> {
    if let Some((w, h, ref bytes)) = req.cover_rgba {
        if w > 0 && h > 0 && bytes.len() == (w as usize) * (h as usize) * 4 {
            if let Some(img) = RgbaImage::from_raw(w, h, bytes.clone()) {
                return Some(img);
            }
        }
    }
    let raw = req
        .track
        .file_path
        .as_deref()
        .map(Path::new)
        .and_then(extract_cover_art_bytes)
        .or_else(|| {
            let u = req.track.cover_url.as_deref().map(upgrade_artwork_url)?;
            if u.trim().is_empty() {
                return None;
            }
            let resp = ureq::get(&u)
                .timeout(std::time::Duration::from_secs(6))
                .call()
                .ok()?;
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut resp.into_reader(), &mut buf).ok()?;
            Some(buf)
        })?;
    image::load_from_memory(&raw).ok().map(|d| d.to_rgba8())
}

fn find_audio_input(track: &TrackEntry) -> Result<PathBuf, String> {
    if let Some(ref p) = track.file_path {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Ok(path);
        }
    }
    if let Some(ref u) = track.stream_url {
        if Path::new(u).is_file() {
            return Ok(PathBuf::from(u));
        }
    }
    if let Some(ref vid) = track.youtube_video_id {
        let safe_id: String = vid
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !safe_id.is_empty() {
            return crate::integrations::youtube_music::cache_track_audio_locally(
                &safe_id,
                track.stream_url.as_deref(),
            );
        }
    }
    if let Some(ref u) = track.stream_url {
        if u.starts_with("http://") || u.starts_with("https://") {
            return Ok(PathBuf::from(u));
        }
    }
    Err("No local or cached audio source available for this track.".into())
}

pub fn export_story_snippet_mp4(req: SnippetExportRequest) -> Result<SnippetExportResult, String> {
    let dur = req.duration_secs.clamp(5, 60);
    std::fs::create_dir_all(&req.output_dir)
        .map_err(|e| format!("Cannot create Snippets folder: {e}"))?;

    let audio_in = find_audio_input(&req.track)?;
    let art_img = resolve_cover_image(&req);
    let (bg_img, wheel_opt, fg_img, full_img) = build_story_layers(&req, art_img.as_ref());

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let pid = std::process::id();
    let tmp_dir = std::env::temp_dir();
    let bg_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_bg.png"));
    let wh_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_wh.png"));
    let fg_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_fg.png"));
    let full_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_full.png"));

    let cleanup = |paths: &[&Path]| {
        for p in paths {
            let _ = std::fs::remove_file(p);
        }
    };

    full_img
        .save(&full_png)
        .map_err(|e| format!("Failed to write story PNG: {e}"))?;

    let base_name = format!(
        "{} - {} ({}s Story)",
        safe_slug(&req.track.artist),
        safe_slug(&req.track.title),
        dur
    );
    let mut out_path = req.output_dir.join(format!("{base_name}.mp4"));
    if out_path.exists() {
        let ts = (stamp / 1_000_000_000) as u64;
        out_path = req.output_dir.join(format!("{base_name}_{ts}.mp4"));
    }

    let clamped_start = if req.track.duration_secs > 1.0 {
        req.start_secs
            .max(0.0)
            .min((req.track.duration_secs - dur as f64).max(0.0))
    } else {
        req.start_secs.max(0.0)
    };
    let start_arg = format!("{clamped_start:.3}");
    let dur_arg = format!("{dur}");
    let fade_out_start = (dur as f64 - 0.5).max(0.0);
    let af_filter = format!("afade=t=in:st=0:d=0.35,afade=t=out:st={fade_out_start:.3}:d=0.5");

    let mut animated_ok = false;
    if let Some(ref wheel) = wheel_opt {
        if bg_img.save(&bg_png).is_ok() && wheel.save(&wh_png).is_ok() && fg_img.save(&fg_png).is_ok() {
            let half = wheel.width() as i32 / 2;
            let filter_graph = match req.frame_style {
                SnippetFrameStyle::Vinyl => {
                    let ox = VINYL_STORY_CX - half;
                    let oy = VINYL_STORY_CY - half;
                    format!(
                        "[1:v]format=rgba,rotate=PI*t/5:fillcolor=0x00000000[w];\
                         [0:v][w]overlay={ox}:{oy}:format=auto[t1];\
                         [t1][2:v]overlay=0:0:format=auto,format=yuv420p[vout]"
                    )
                }
                SnippetFrameStyle::Cassette => {
                    let ox1 = CASSETTE_TAKEUP_CX - half;
                    let oy1 = CASSETTE_TAKEUP_CY - half;
                    let ox2 = CASSETTE_SUPPLY_CX - half;
                    let oy2 = CASSETTE_SUPPLY_CY - half;
                    format!(
                        "[1:v]format=rgba,rotate=PI*t/3.2:fillcolor=0x00000000,split=2[w1][w2];\
                         [0:v][w1]overlay={ox1}:{oy1}:format=auto[t1];\
                         [t1][w2]overlay={ox2}:{oy2}:format=auto[t2];\
                         [t2][2:v]overlay=0:0:format=auto,format=yuv420p[vout]"
                    )
                }
                SnippetFrameStyle::Poster => String::new(),
            };

            if !filter_graph.is_empty() {
                if let Ok(st) = hidden_command("ffmpeg")
                    .args([
                        "-y", "-hide_banner", "-loglevel", "error",
                        "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &bg_png.to_string_lossy(),
                        "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &wh_png.to_string_lossy(),
                        "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &fg_png.to_string_lossy(),
                        "-ss", &start_arg, "-t", &dur_arg, "-i", &audio_in.to_string_lossy(),
                        "-filter_complex", &filter_graph,
                        "-map", "[vout]", "-map", "3:a:0",
                        "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-r", "30",
                        "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-af", &af_filter,
                        "-movflags", "+faststart", "-shortest",
                        &out_path.to_string_lossy(),
                    ])
                    .status()
                {
                    animated_ok = st.success() && out_path.is_file();
                }
            }
        }
    }

    if !animated_ok {
        let status = hidden_command("ffmpeg")
            .args([
                "-y", "-hide_banner", "-loglevel", "error",
                "-loop", "1", "-framerate", "30", "-i", &full_png.to_string_lossy(),
                "-ss", &start_arg, "-t", &dur_arg, "-i", &audio_in.to_string_lossy(),
                "-map", "0:v:0", "-map", "1:a:0",
                "-c:v", "libx264", "-preset", "veryfast", "-tune", "stillimage",
                "-pix_fmt", "yuv420p", "-r", "30",
                "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-af", &af_filter,
                "-movflags", "+faststart", "-shortest",
                &out_path.to_string_lossy(),
            ])
            .status()
            .map_err(|e| {
                cleanup(&[&bg_png, &wh_png, &fg_png, &full_png]);
                format!("Could not launch ffmpeg ({e}).")
            })?;

        if !status.success() || !out_path.is_file() {
            cleanup(&[&bg_png, &wh_png, &fg_png, &full_png]);
            return Err("ffmpeg failed to render the 9:16 Story MP4 snippet.".into());
        }
    }

    cleanup(&[&bg_png, &wh_png, &fg_png, &full_png]);
    Ok(SnippetExportResult {
        output_path: out_path,
        duration_secs: dur,
    })
}
