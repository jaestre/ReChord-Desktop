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
    pub cassette_full_art: bool,
    pub photorealistic_tonearm: bool,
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

fn build_vinyl_wheel_sprite(
    art_img: Option<&RgbaImage>,
    radius: f32,
    accent: [u8; 3],
) -> RgbaImage {
    let side = (radius * 2.0 + 8.0).ceil() as u32;
    let c = side as f32 * 0.5;
    let mut sprite = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
    let resized_art = art_img.map(|a| {
        let d = (radius * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let art_off = (c - radius).round() as i32;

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
            let sheen = ((angle * 2.0 - 0.8).cos().max(0.0)).powi(3) * 26.0;
            let groove = ((r_norm * 210.0).sin() * 0.5 + 0.5) * 11.0;

            let mut rgb = if let Some(ref art) = resized_art {
                let ax = (x as i32 - art_off).clamp(0, art.width() as i32 - 1) as u32;
                let ay = (y as i32 - art_off).clamp(0, art.height() as i32 - 1) as u32;
                let p = art.get_pixel(ax, ay);
                [p[0] as f32, p[1] as f32, p[2] as f32]
            } else {
                [
                    accent[0] as f32 * 0.35 + 22.0,
                    accent[1] as f32 * 0.35 + 26.0,
                    accent[2] as f32 * 0.35 + 34.0,
                ]
            };

            if r_norm > 0.965 {
                let rim = 42.0 + sheen * 1.4;
                rgb = [rim, rim + 2.0, rim + 5.0];
            } else if r_norm > 0.14 {
                rgb[0] = (rgb[0] * 0.92 + groove + sheen).clamp(0.0, 255.0);
                rgb[1] = (rgb[1] * 0.92 + groove + sheen).clamp(0.0, 255.0);
                rgb[2] = (rgb[2] * 0.92 + groove + sheen).clamp(0.0, 255.0);
            }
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
    draw_aa_ring(&mut sprite, c, c, radius * 0.33, 2.2, Rgba([18, 20, 24, 150]));
    draw_aa_disc(&mut sprite, c, c, radius * 0.085, Rgba([24, 26, 32, 255]));
    draw_aa_ring(&mut sprite, c, c, radius * 0.085, 2.5, Rgba([185, 192, 204, 210]));
    draw_aa_disc(&mut sprite, c, c, radius * 0.028, Rgba([215, 220, 228, 255]));
    sprite
}

fn build_cassette_reel_sprite(
    art_img: Option<&RgbaImage>,
    radius: f32,
    full_art: bool,
    accent: [u8; 3],
) -> RgbaImage {
    let side = (radius * 2.0 + 8.0).ceil() as u32;
    let c = side as f32 * 0.5;
    let mut sprite = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
    let resized_art = art_img.map(|a| {
        let d = (radius * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let art_off = (c - radius).round() as i32;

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
            let sheen = ((angle * 2.0 + 0.6).cos().max(0.0)).powi(2) * 34.0;
            let ring_tex = ((r_norm * 165.0).sin() * 0.5 + 0.5) * 10.0;

            let art_px = if let Some(ref art) = resized_art {
                let ax = (x as i32 - art_off).clamp(0, art.width() as i32 - 1) as u32;
                let ay = (y as i32 - art_off).clamp(0, art.height() as i32 - 1) as u32;
                let p = art.get_pixel(ax, ay);
                [p[0] as f32, p[1] as f32, p[2] as f32]
            } else {
                [
                    accent[0] as f32 * 0.45 + 95.0,
                    accent[1] as f32 * 0.45 + 115.0,
                    accent[2] as f32 * 0.45 + 135.0,
                ]
            };

            let rgb = if r_norm > 0.945 {
                let m = (146.0 + sheen).clamp(0.0, 245.0);
                [m, m + 4.0, m + 8.0]
            } else if full_art {
                [
                    (art_px[0] * 0.93 + ring_tex + sheen * 0.6).clamp(0.0, 255.0),
                    (art_px[1] * 0.93 + ring_tex + sheen * 0.6).clamp(0.0, 255.0),
                    (art_px[2] * 0.93 + ring_tex + sheen * 0.6).clamp(0.0, 255.0),
                ]
            } else {
                let sector = (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU / 3.0);
                let in_window = r_norm > 0.40 && r_norm < 0.89 && sector > 0.44 && sector < 1.65;
                if in_window {
                    let tape = 12.0 + ring_tex * 0.9;
                    [tape, tape + 1.0, tape + 2.0]
                } else {
                    [
                        (art_px[0] * 0.62 + 64.0 + sheen).clamp(0.0, 255.0),
                        (art_px[1] * 0.62 + 70.0 + sheen).clamp(0.0, 255.0),
                        (art_px[2] * 0.62 + 76.0 + sheen).clamp(0.0, 255.0),
                    ]
                }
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
    draw_aa_ring(&mut sprite, c, c, radius * 0.945, 3.0, Rgba([42, 46, 54, 220]));
    draw_aa_disc(&mut sprite, c, c, radius * 0.125, Rgba([186, 194, 204, 255]));
    draw_aa_ring(&mut sprite, c, c, radius * 0.125, 2.5, Rgba([62, 68, 76, 240]));
    draw_aa_disc(&mut sprite, c, c, radius * 0.048, Rgba([18, 20, 26, 255]));
    for k in 0..3 {
        let a = k as f32 * std::f32::consts::TAU / 3.0 - 0.5;
        draw_aa_segment(
            &mut sprite,
            c + a.cos() * radius * 0.045,
            c + a.sin() * radius * 0.045,
            c + a.cos() * radius * 0.105,
            c + a.sin() * radius * 0.105,
            5.0,
            Rgba([18, 20, 26, 255]),
        );
    }
    sprite
}

fn draw_tonearm_on_fg(fg: &mut RgbaImage, disc_cx: f32, disc_cy: f32, disc_r: f32, photorealistic: bool) {
    let pivot = (955.0f32, 138.0f32);
    let stylus = (disc_cx + disc_r * 0.50, disc_cy + disc_r * 0.43);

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

            for y in 0..860i32 {
                for x in 360..1080i32 {
                    let dx = (x as f32 - pivot.0) * inv_s;
                    let dy = (y as f32 - pivot.1) * inv_s;
                    let sx = piv_i.0 + dx * cr + dy * sr;
                    let sy = piv_i.1 - dx * sr + dy * cr;
                    if sx >= 0.0 && sy >= 0.0 && sx < iw - 1.0 && sy < ih - 1.0 {
                        let p = *ta.get_pixel(sx as u32, sy as u32);
                        if p[3] > 2 {
                            blend_px(fg, x, y, p);
                        }
                    }
                }
            }
            return;
        }
    }

    draw_aa_segment(fg, pivot.0 - 18.0, pivot.1 - 24.0, pivot.0 - 18.0, pivot.1 + 78.0, 128.0, Rgba([18, 20, 26, 235]));
    draw_aa_disc(fg, pivot.0 - 14.0, pivot.1 + 12.0, 52.0, Rgba([168, 176, 188, 255]));
    draw_aa_disc(fg, pivot.0 - 14.0, pivot.1 + 12.0, 22.0, Rgba([34, 38, 44, 255]));
    let dir_x = stylus.0 - pivot.0;
    let dir_y = stylus.1 - pivot.1;
    let len = (dir_x * dir_x + dir_y * dir_y).sqrt().max(1.0);
    let ux = dir_x / len;
    let uy = dir_y / len;
    draw_aa_segment(
        fg,
        pivot.0 - ux * 18.0,
        pivot.1 - uy * 18.0,
        pivot.0 - ux * 82.0,
        pivot.1 - uy * 82.0,
        34.0,
        Rgba([205, 212, 222, 255]),
    );
    draw_aa_segment(fg, pivot.0 + 8.0, pivot.1 + 14.0, stylus.0 + 8.0, stylus.1 + 14.0, 18.0, Rgba([0, 0, 0, 115]));
    draw_aa_segment(fg, pivot.0, pivot.1, stylus.0, stylus.1, 15.0, Rgba([218, 224, 232, 255]));
    draw_aa_segment(fg, pivot.0 - 2.0, pivot.1 - 2.0, stylus.0 - 2.0, stylus.1 - 2.0, 5.0, Rgba([250, 252, 255, 210]));
    let hx = stylus.0 - ux * 36.0;
    let hy = stylus.1 - uy * 36.0;
    draw_aa_segment(fg, hx, hy, stylus.0 + ux * 18.0, stylus.1 + uy * 18.0, 34.0, Rgba([22, 25, 30, 255]));
    draw_aa_disc(fg, stylus.0 - ux * 8.0 - uy * 5.0, stylus.1 - uy * 8.0 + ux * 5.0, 3.5, Rgba([220, 226, 235, 255]));
    draw_aa_disc(fg, stylus.0 - ux * 8.0 + uy * 5.0, stylus.1 - uy * 8.0 - ux * 5.0, 3.5, Rgba([220, 226, 235, 255]));
}

fn draw_cassette_guides_on_bg(bg: &mut RgbaImage, supply_c: (f32, f32), takeup_c: (f32, f32), reel_r: f32) {
    let r1 = (78.0f32, 472.0f32);
    let r2 = (284.0f32, 376.0f32);
    let r3 = (398.0f32, 52.0f32);
    let roller_r = 34.0f32;

    let pts = [
        (supply_c.0 - reel_r * 0.90, supply_c.1 - reel_r * 0.24),
        (r1.0 - roller_r * 0.85, r1.1 + roller_r * 0.15),
        (r1.0 + roller_r * 0.15, r1.1 - roller_r * 0.88),
        (r2.0 + roller_r * 0.30, r2.1 + roller_r * 0.85),
        (r2.0 + roller_r * 0.85, r2.1 - roller_r * 0.30),
        (r3.0 - roller_r * 0.82, r3.1 + roller_r * 0.30),
        (r3.0 + roller_r * 0.20, r3.1 - roller_r * 0.85),
        (takeup_c.0 - reel_r * 0.62, takeup_c.1 - reel_r * 0.72),
    ];
    for w in pts.windows(2) {
        draw_aa_segment(bg, w[0].0 + 3.0, w[0].1 + 5.0, w[1].0 + 3.0, w[1].1 + 5.0, 8.0, Rgba([0, 0, 0, 120]));
        draw_aa_segment(bg, w[0].0, w[0].1, w[1].0, w[1].1, 5.5, Rgba([26, 28, 34, 255]));
        draw_aa_segment(bg, w[0].0, w[0].1, w[1].0, w[1].1, 2.0, Rgba([168, 178, 192, 130]));
    }
    let hx = (r2.0 + r3.0) * 0.5 - 24.0;
    let hy = (r2.1 + r3.1) * 0.5 + 12.0;
    draw_aa_segment(bg, hx - 12.0, hy + 32.0, hx + 14.0, hy - 36.0, 56.0, Rgba([154, 162, 174, 255]));
    draw_aa_segment(bg, hx - 2.0, hy + 24.0, hx + 18.0, hy - 28.0, 26.0, Rgba([214, 166, 88, 255]));
    draw_aa_disc(bg, hx + 26.0, hy - 96.0, 16.0, Rgba([24, 30, 34, 240]));
    draw_aa_disc(bg, hx + 26.0, hy - 96.0, 9.0, Rgba([72, 238, 128, 255]));

    for rc in [r1, r2, r3] {
        draw_aa_disc(bg, rc.0 + 3.0, rc.1 + 5.0, roller_r + 2.0, Rgba([0, 0, 0, 120]));
        draw_aa_disc(bg, rc.0, rc.1, roller_r, Rgba([196, 204, 214, 255]));
        draw_aa_ring(bg, rc.0, rc.1, roller_r, 3.0, Rgba([82, 88, 98, 240]));
        draw_aa_disc(bg, rc.0, rc.1, 10.0, Rgba([28, 32, 38, 255]));
    }
}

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

    let acc = Rgba([req.accent_rgb[0], req.accent_rgb[1], req.accent_rgb[2], 255]);
    let title_col = Rgba([
        ((req.accent_rgb[0] as u16 + 255) / 2) as u8,
        ((req.accent_rgb[1] as u16 + 255) / 2) as u8,
        ((req.accent_rgb[2] as u16 + 255) / 2) as u8,
        255,
    ]);
    let sub_col = Rgba([186, 198, 212, 235]);
    let src_col = Rgba([
        ((req.accent_rgb[0] as u16 + 220) / 2) as u8,
        ((req.accent_rgb[1] as u16 + 230) / 2) as u8,
        ((req.accent_rgb[2] as u16 + 240) / 2) as u8,
        235,
    ]);

    let rail_x = 986.0f32;
    let rail_ys = [918.0f32, 1026.0, 1134.0, 1242.0, 1350.0, 1458.0];
    for (idx, &ry) in rail_ys.iter().enumerate() {
        draw_aa_disc(fg, rail_x, ry, 43.0, Rgba([38, 46, 56, 178]));
        draw_aa_ring(fg, rail_x, ry, 43.0, 1.6, Rgba([255, 255, 255, 38]));
        let ic = title_col;
        match idx {
            0 => {
                draw_aa_segment(fg, rail_x, ry - 16.0, rail_x + 16.0, ry, 2.8, ic);
                draw_aa_segment(fg, rail_x + 16.0, ry, rail_x, ry + 16.0, 2.8, ic);
                draw_aa_segment(fg, rail_x, ry + 16.0, rail_x - 16.0, ry, 2.8, ic);
                draw_aa_segment(fg, rail_x - 16.0, ry, rail_x, ry - 16.0, 2.8, ic);
            }
            1 => {
                for dx in [-11.0f32, 0.0, 11.0] {
                    draw_aa_disc(fg, rail_x + dx, ry, 3.3, ic);
                }
            }
            2 => {
                let hc = if req.is_liked { acc } else { ic };
                draw_aa_ring(fg, rail_x - 6.5, ry - 4.0, 7.0, 2.8, hc);
                draw_aa_ring(fg, rail_x + 6.5, ry - 4.0, 7.0, 2.8, hc);
                draw_aa_segment(fg, rail_x - 13.0, ry, rail_x, ry + 14.0, 2.8, hc);
                draw_aa_segment(fg, rail_x + 13.0, ry, rail_x, ry + 14.0, 2.8, hc);
            }
            3 => {
                draw_aa_segment(fg, rail_x - 11.0, ry - 10.0, rail_x - 11.0, ry + 10.0, 3.2, ic);
                draw_aa_segment(fg, rail_x - 9.0, ry, rail_x + 9.0, ry - 10.0, 3.2, ic);
                draw_aa_segment(fg, rail_x - 9.0, ry, rail_x + 9.0, ry + 10.0, 3.2, ic);
                draw_aa_segment(fg, rail_x + 9.0, ry - 10.0, rail_x + 9.0, ry + 10.0, 3.2, ic);
            }
            4 => {
                draw_aa_segment(fg, rail_x - 6.5, ry - 11.0, rail_x - 6.5, ry + 11.0, 5.2, ic);
                draw_aa_segment(fg, rail_x + 6.5, ry - 11.0, rail_x + 6.5, ry + 11.0, 5.2, ic);
            }
            _ => {
                draw_aa_segment(fg, rail_x + 11.0, ry - 10.0, rail_x + 11.0, ry + 10.0, 3.2, ic);
                draw_aa_segment(fg, rail_x + 9.0, ry, rail_x - 9.0, ry - 10.0, 3.2, ic);
                draw_aa_segment(fg, rail_x + 9.0, ry, rail_x - 9.0, ry + 10.0, 3.2, ic);
                draw_aa_segment(fg, rail_x - 9.0, ry - 10.0, rail_x - 9.0, ry + 10.0, 3.2, ic);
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
        draw_text_line(fg, &stack_bold, &l1, 60.0, 1070.0, 74.0, 840.0, Rgba([250, 248, 245, 255]), false);
        if !l2.is_empty() {
            draw_text_line(fg, &stack_bold, &l2, 60.0, 1164.0, 68.0, 840.0, Rgba([220, 218, 214, 155]), false);
        }
    }

    let left_x = 58.0f32;
    let max_meta_w = 850.0f32;
    draw_text_line(fg, &stack_semi, &req.track.title, left_x, 1340.0, 56.0, max_meta_w, title_col, false);
    draw_text_line(fg, &stack_reg, &req.track.artist, left_x, 1412.0, 35.0, max_meta_w, sub_col, false);

    let raw_src = req.source_label.trim();
    let playing_from = if raw_src.is_empty() {
        "Playing from Local Music".to_string()
    } else if raw_src.to_ascii_lowercase().starts_with("playing from") {
        raw_src.to_string()
    } else {
        format!("Playing from {raw_src}")
    };
    draw_text_line(fg, &stack_semi, &playing_from, left_x, 1464.0, 27.0, max_meta_w, src_col, false);

    if !req.lyric_line.trim().is_empty() && req.frame_style != SnippetFrameStyle::Poster {
        let preview = format!("{}  \u{203a}", req.lyric_line.trim());
        draw_text_line(fg, &stack_reg, &preview, left_x, 1524.0, 29.0, max_meta_w, title_col, false);
    } else {
        draw_aa_disc(fg, left_x + 8.0, 1542.0, 7.5, title_col);
        draw_aa_disc(fg, left_x + 36.0, 1542.0, 7.5, Rgba([180, 194, 210, 180]));
        draw_aa_disc(fg, left_x + 64.0, 1542.0, 7.5, Rgba([150, 164, 180, 140]));
        draw_aa_segment(fg, left_x + 106.0, 1534.0, left_x + 115.0, 1542.0, 2.5, sub_col);
        draw_aa_segment(fg, left_x + 115.0, 1542.0, left_x + 106.0, 1550.0, 2.5, sub_col);
    }

    let tech = if req.tech_line.trim().is_empty() {
        "FLAC \u{00b7} 24-bit \u{00b7} 48.0 kHz \u{00b7} Lossless \u{00b7} Stereo"
    } else {
        req.tech_line.trim()
    };
    draw_text_line(fg, &stack_reg, tech, 60.0, 1608.0, 25.0, 960.0, Rgba([196, 206, 218, 225]), true);

    let vol_y = 1682.0f32;
    let vol_l = 142.0f32;
    let vol_r = 938.0f32;
    draw_aa_segment(fg, vol_l, vol_y, vol_r, vol_y, 13.0, Rgba([72, 80, 92, 165]));
    let vol_fill_x = vol_l + (vol_r - vol_l) * req.volume_01.clamp(0.08, 1.0);
    draw_aa_segment(fg, vol_l, vol_y, vol_fill_x, vol_y, 13.0, title_col);
    draw_aa_disc(fg, 84.0, vol_y, 8.0, src_col);
    draw_aa_disc(fg, 996.0, vol_y, 8.0, src_col);
    draw_aa_ring(fg, 998.0, vol_y, 16.0, 2.4, src_col);

    let qual = if req.quality_label.trim().is_empty() {
        "Lossless"
    } else {
        req.quality_label.trim()
    };
    draw_text_line(fg, &stack_semi, qual, 60.0, 1720.0, 25.0, 960.0, Rgba([176, 188, 202, 215]), true);

    let dock_y = 1805.0f32;
    let dock_col = Rgba([186, 198, 212, 210]);
    draw_aa_ring(fg, 224.0, dock_y, 18.0, 2.6, dock_col);
    draw_aa_disc(fg, 219.0, dock_y, 2.6, dock_col);
    draw_aa_disc(fg, 229.0, dock_y, 2.6, dock_col);
    draw_aa_segment(fg, 520.0, dock_y - 14.0, 560.0, dock_y - 14.0, 2.6, dock_col);
    draw_aa_segment(fg, 560.0, dock_y - 14.0, 560.0, dock_y + 14.0, 2.6, dock_col);
    draw_aa_segment(fg, 560.0, dock_y + 14.0, 520.0, dock_y + 14.0, 2.6, dock_col);
    draw_aa_segment(fg, 520.0, dock_y + 14.0, 520.0, dock_y - 14.0, 2.6, dock_col);
    draw_aa_ring(fg, 524.0, dock_y + 10.0, 9.0, 2.4, dock_col);
    for dy in [-10.0f32, 0.0, 10.0] {
        draw_aa_disc(fg, 836.0, dock_y + dy, 2.6, dock_col);
        draw_aa_segment(fg, 846.0, dock_y + dy, 876.0, dock_y + dy, 2.8, dock_col);
    }
    draw_text_line(fg, &stack_semi, "ReChord", 60.0, 1858.0, 22.0, 960.0, src_col, true);
}

fn paint_adaptive_backdrop(art_img: Option<&RgbaImage>, bg_top: [u8; 3]) -> RgbaImage {
    let mut bg = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([12, 15, 20, 255]));
    let blurred = art_img.map(|src| {
        let tiny = imageops::resize(src, 72, 72, imageops::FilterType::Triangle);
        imageops::resize(&tiny, STORY_WIDTH, STORY_HEIGHT, imageops::FilterType::Triangle)
    });
    for y in 0..STORY_HEIGHT {
        let fy = y as f32 / STORY_HEIGHT as f32;
        let top_w = (1.0 - fy * 1.15).clamp(0.0, 1.0);
        for x in 0..STORY_WIDTH {
            let mut r = bg_top[0] as f32 * top_w * 0.65 + 11.0;
            let mut g = bg_top[1] as f32 * top_w * 0.65 + 14.0;
            let mut b = bg_top[2] as f32 * top_w * 0.65 + 19.0;
            if let Some(ref bl) = blurred {
                let p = bl.get_pixel(x, y);
                let art_w = 0.24 * (1.0 - fy * 0.55);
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

fn build_story_layers(
    req: &SnippetExportRequest,
    art_img: Option<&RgbaImage>,
) -> (RgbaImage, Option<RgbaImage>, RgbaImage, RgbaImage) {
    let mut bg = paint_adaptive_backdrop(art_img, req.bg_top_rgb);
    let mut fg = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([0, 0, 0, 0]));

    match req.frame_style {
        SnippetFrameStyle::Vinyl => {
            let (cx, cy, r) = (205.0f32, 565.0f32, 620.0f32);
            draw_aa_disc(&mut bg, cx + 10.0, cy + 18.0, r + 8.0, Rgba([0, 0, 0, 125]));
            let wheel = build_vinyl_wheel_sprite(art_img, r, req.accent_rgb);
            draw_tonearm_on_fg(&mut fg, cx, cy, r, req.photorealistic_tonearm);
            draw_player_chrome_and_text(&mut fg, req);

            let mut full = bg.clone();
            let half = wheel.width() as i64 / 2;
            imageops::overlay(&mut full, &wheel, cx as i64 - half, cy as i64 - half);
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg, Some(wheel), fg, full)
        }
        SnippetFrameStyle::Cassette => {
            let reel_r = 415.0f32;
            let takeup_c = (880.0f32, 346.0f32);
            let supply_c = (200.0f32, 944.0f32);
            draw_aa_disc(&mut bg, takeup_c.0 + 8.0, takeup_c.1 + 14.0, reel_r + 6.0, Rgba([0, 0, 0, 118]));
            draw_aa_disc(&mut bg, supply_c.0 + 8.0, supply_c.1 + 14.0, reel_r + 6.0, Rgba([0, 0, 0, 118]));
            draw_cassette_guides_on_bg(&mut bg, supply_c, takeup_c, reel_r);
            let wheel = build_cassette_reel_sprite(art_img, reel_r, req.cassette_full_art, req.accent_rgb);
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
            let mut tx = 132.0f32;
            while tx <= STORY_WIDTH as f32 - 72.0 {
                let ty = arc_y(tx);
                let dy = arc_y(tx + 4.0) - arc_y(tx - 4.0);
                let len = (64.0 + dy * dy).sqrt();
                let nx = -dy / len;
                let ny = 8.0 / len;
                draw_aa_segment(
                    &mut fg,
                    tx + nx * 8.0,
                    ty + ny * 8.0,
                    tx + nx * 32.0,
                    ty + ny * 32.0,
                    2.6,
                    Rgba([230, 222, 214, 145]),
                );
                tx += 38.0;
            }
            let reg_ref = FontRef::try_from_slice(FONT_REGULAR).expect("Inter-Regular");
            let stack_reg = FontStack { primary: reg_ref, devanagari: None, cjk: None };
            let el = if req.elapsed_str.is_empty() { "0:15" } else { &req.elapsed_str };
            let du = if req.duration_str.is_empty() { "3:30" } else { &req.duration_str };
            draw_text_line(&mut fg, &stack_reg, el, 24.0, arc_y(36.0) - 10.0, 22.0, 90.0, Rgba([225, 218, 210, 215]), false);
            draw_text_line(&mut fg, &stack_reg, du, 1008.0, arc_y(1030.0) - 12.0, 22.0, 72.0, Rgba([225, 218, 210, 215]), false);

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
        tech_line: "FLAC \u{00b7} 24-bit \u{00b7} 96.0 kHz \u{00b7} 3069 kbps \u{00b7} Stereo".into(),
        quality_label: "Hi-Res Lossless".into(),
        lyric_line: String::new(),
        elapsed_str: "0:15".into(),
        duration_str: "3:45".into(),
        progress_01: 0.25,
        volume_01: 0.72,
        cassette_full_art: false,
        photorealistic_tonearm: false,
        is_liked: false,
        accent_rgb: [130, 198, 238],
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
                    let ox = 205 - half;
                    let oy = 565 - half;
                    format!(
                        "[1:v]format=rgba,rotate=PI*t/5:fillcolor=0x00000000[w];\
                         [0:v][w]overlay={ox}:{oy}:format=auto[t1];\
                         [t1][2:v]overlay=0:0:format=auto,format=yuv420p[vout]"
                    )
                }
                SnippetFrameStyle::Cassette => {
                    let ox1 = 880 - half;
                    let oy1 = 346 - half;
                    let ox2 = 200 - half;
                    let oy2 = 944 - half;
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
