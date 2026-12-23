use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::{imageops, ImageEncoder, Rgba, RgbaImage};

use crate::library::{extract_cover_art_bytes, upgrade_artwork_url, TrackEntry};
use crate::platform::process_utils::hidden_command;
use crate::ui::vinyl_renderer::{
    cassette_shader_tape_radius, cassette_spool_radii, compute_cassette_tape_path,
    solve_circle_tangent, CASSETTE_TAPE_MAX_R, CASSETTE_TAPE_MIN_R,
};

pub const STORY_WIDTH: u32 = 1080;
pub const STORY_HEIGHT: u32 = 1920;

const FONT_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-ExtraBold.ttf");
const FONT_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
const FONT_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const FONT_DEVANAGARI: &[u8] = include_bytes!("../../assets/fonts/NotoSansDevanagari.ttf");
const TONEARM_PNG: &[u8] = include_bytes!("../../assets/quality/tonearm_flat.png");
const FLANGES_MECHANISM_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");
const SPEAKER_PHOTO_PAPER_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_paper.png");
const SPEAKER_PHOTO_WOVEN_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_woven.png");
const SPEAKER_PHOTO_ALU_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_aluminum.png");
const RECHORD_ICON_PNG: &[u8] = include_bytes!("../../assets/rechord_icon.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetFrameStyle {
    Cassette,
    Vinyl,
    Poster,
    Speaker,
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
    /// Tape colour in the snippet's tape-reel frame: false = black, true = brown.
    pub cassette_tape_brown: bool,
    pub photorealistic_tonearm: bool,
    /// Speaker cone finish: 0 = Paper, 1 = Woven, 2 = Brushed aluminum.
    pub speaker_cone_finish: usize,
    /// Speaker color mode: 0 = Graphite, 1 = Match album art, 2 = Custom.
    pub speaker_color_mode: usize,
    /// Custom speaker cone color RGB (0.0..=1.0).
    pub speaker_custom_color: [f32; 3],
    /// Share framing: true = centered whole speaker; false = zoomed side close-up. Always Single speaker.
    pub speaker_whole_view: bool,
    /// Pre-analyzed bass & BPM beat profile reused from live playback (avoids re-decoding the track).
    pub beat_profile: Option<crate::audio::beat_tracker::BeatTrackProfile>,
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

static CACHED_CJK_FONT_BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();

fn load_system_cjk_fallback_bytes() -> Option<&'static [u8]> {
    CACHED_CJK_FONT_BYTES
        .get_or_init(|| {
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
        })
        .as_deref()
}

static CACHED_SPEAKER_PHOTO_PAPER: OnceLock<Option<RgbaImage>> = OnceLock::new();
static CACHED_SPEAKER_PHOTO_WOVEN: OnceLock<Option<RgbaImage>> = OnceLock::new();
static CACHED_SPEAKER_PHOTO_ALU: OnceLock<Option<RgbaImage>> = OnceLock::new();

fn cached_speaker_photo_master(finish: usize) -> Option<&'static RgbaImage> {
    let (slot, raw) = match finish {
        1 => (&CACHED_SPEAKER_PHOTO_WOVEN, SPEAKER_PHOTO_WOVEN_PNG),
        2 => (&CACHED_SPEAKER_PHOTO_ALU, SPEAKER_PHOTO_ALU_PNG),
        _ => (&CACHED_SPEAKER_PHOTO_PAPER, SPEAKER_PHOTO_PAPER_PNG),
    };
    slot.get_or_init(|| image::load_from_memory(raw).ok().map(|im| im.to_rgba8()))
        .as_ref()
}

fn save_png_fast(img: &RgbaImage, path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("Failed to create temp PNG: {e}"))?;
    let bw = BufWriter::with_capacity(256 * 1024, file);
    let enc = PngEncoder::new_with_quality(bw, CompressionType::Fast, PngFilterType::NoFilter);
    enc.write_image(img.as_raw(), img.width(), img.height(), image::ColorType::Rgba8.into())
        .map_err(|e| format!("Failed to encode temp PNG: {e}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoEncoderKind {
    Nvenc,
    Amf,
    Qsv,
    VideoToolbox,
    Libx264,
}

static CACHED_VIDEO_ENCODER: OnceLock<VideoEncoderKind> = OnceLock::new();

fn encoder_ffmpeg_args(kind: VideoEncoderKind) -> &'static [&'static str] {
    match kind {
        VideoEncoderKind::Nvenc => &["-c:v", "h264_nvenc", "-preset", "fast", "-cq", "22", "-pix_fmt", "yuv420p"],
        VideoEncoderKind::Amf => &["-c:v", "h264_amf", "-quality", "speed", "-rc", "cqp", "-qp_i", "20", "-qp_p", "20", "-pix_fmt", "yuv420p"],
        VideoEncoderKind::Qsv => &["-c:v", "h264_qsv", "-preset", "veryfast", "-global_quality", "22", "-pix_fmt", "yuv420p"],
        VideoEncoderKind::VideoToolbox => &["-c:v", "h264_videotoolbox", "-q:v", "65", "-pix_fmt", "yuv420p"],
        VideoEncoderKind::Libx264 => &["-c:v", "libx264", "-preset", "superfast", "-crf", "20", "-threads", "0", "-pix_fmt", "yuv420p"],
    }
}

fn probe_best_video_encoder() -> VideoEncoderKind {
    *CACHED_VIDEO_ENCODER.get_or_init(|| {
        #[cfg(windows)]
        let candidates = [
            VideoEncoderKind::Nvenc,
            VideoEncoderKind::Amf,
            VideoEncoderKind::Qsv,
        ];
        #[cfg(target_os = "macos")]
        let candidates = [VideoEncoderKind::VideoToolbox];
        #[cfg(all(not(windows), not(target_os = "macos")))]
        let candidates: [VideoEncoderKind; 0] = [];

        for &kind in &candidates {
            let mut cmd = hidden_command("ffmpeg");
            cmd.args([
                "-hide_banner", "-loglevel", "error",
                "-f", "lavfi", "-i", "color=c=black:s=256x256:d=0.04",
                "-frames:v", "1",
            ]);
            cmd.args(encoder_ffmpeg_args(kind));
            cmd.args(["-f", "null", "-"]);
            let ok = cmd
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                return kind;
            }
        }
        VideoEncoderKind::Libx264
    })
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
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
    let x0 = (sx.floor() as i32).clamp(0, img.width() as i32 - 1) as u32;
    let y0 = (sy.floor() as i32).clamp(0, img.height() as i32 - 1) as u32;
    let x1 = (x0 + 1).min(img.width() - 1);
    let y1 = (y0 + 1).min(img.height() - 1);
    let fx = (sx - x0 as f32).clamp(0.0, 1.0);
    let fy = (sy - y0 as f32).clamp(0.0, 1.0);
    let p00 = img.get_pixel(x0, y0);
    let p10 = img.get_pixel(x1, y0);
    let p01 = img.get_pixel(x0, y1);
    let p11 = img.get_pixel(x1, y1);
    let mut out = [0u8; 4];
    for c in 0..4 {
        let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
        let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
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

fn draw_aa_quad(canvas: &mut RgbaImage, pts: [(f32, f32); 4], color: Rgba<u8>) {
    let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor() as i32 - 2;
    let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil() as i32 + 2;
    let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor() as i32 - 2;
    let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil() as i32 + 2;

    // Ensure consistent winding sign
    let area2 = (pts[1].0 - pts[0].0) * (pts[2].1 - pts[0].1)
        - (pts[1].1 - pts[0].1) * (pts[2].0 - pts[0].0);
    let sign = if area2 >= 0.0 { 1.0f32 } else { -1.0f32 };

    let mut edges = [(0.0f32, 0.0f32, 0.0f32, 0.0f32, 1.0f32); 4];
    for i in 0..4 {
        let a = pts[i];
        let b = pts[(i + 1) % 4];
        let ex = b.0 - a.0;
        let ey = b.1 - a.1;
        let elen = (ex * ex + ey * ey).sqrt().max(1e-4);
        edges[i] = (a.0, a.1, ex, ey, elen);
    }

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let mut min_in = f32::INFINITY;
            for &(ax, ay, ex, ey, elen) in &edges {
                let d_in = sign * (ex * (y as f32 - ay) - ey * (x as f32 - ax)) / elen;
                if d_in < min_in {
                    min_in = d_in;
                }
            }
            let cov = (min_in + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut c = color;
                c[3] = ((c[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, c);
            }
        }
    }
}

fn draw_aa_flat_rect_seg(
    canvas: &mut RgbaImage,
    p0: (f32, f32),
    p1: (f32, f32),
    width: f32,
    color: Rgba<u8>,
) {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len = (dx * dx + dy * dy).sqrt().max(1e-4);
    let px = -dy / len * (width * 0.5);
    let py = dx / len * (width * 0.5);
    draw_aa_quad(
        canvas,
        [
            (p0.0 + px, p0.1 + py),
            (p0.0 - px, p0.1 - py),
            (p1.0 - px, p1.1 - py),
            (p1.0 + px, p1.1 + py),
        ],
        color,
    );
}

fn draw_aa_quad_outline(canvas: &mut RgbaImage, pts: [(f32, f32); 4], thickness: f32, color: Rgba<u8>) {
    for i in 0..4 {
        let a = pts[i];
        let b = pts[(i + 1) % 4];
        draw_aa_segment(canvas, a.0, a.1, b.0, b.1, thickness, color);
    }
}

fn draw_aa_triangle(
    canvas: &mut RgbaImage,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    color: Rgba<u8>,
) {
    let min_x = a.0.min(b.0).min(c.0).floor() as i32 - 2;
    let max_x = a.0.max(b.0).max(c.0).ceil() as i32 + 2;
    let min_y = a.1.min(b.1).min(c.1).floor() as i32 - 2;
    let max_y = a.1.max(b.1).max(c.1).ceil() as i32 + 2;
    let edge = |p0: (f32, f32), p1: (f32, f32), px: f32, py: f32| -> f32 {
        (px - p0.0) * (p1.1 - p0.1) - (py - p0.1) * (p1.0 - p0.0)
    };
    let area = edge(a, b, c.0, c.1);
    if area.abs() < 1e-3 {
        return;
    }
    let sign = area.signum();
    let l0 = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1.0);
    let l1 = ((c.0 - b.0).powi(2) + (c.1 - b.1).powi(2)).sqrt().max(1.0);
    let l2 = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt().max(1.0);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d0 = sign * edge(a, b, x as f32, y as f32) / l0;
            let d1 = sign * edge(b, c, x as f32, y as f32) / l1;
            let d2 = sign * edge(c, a, x as f32, y as f32) / l2;
            let cov = (d0.min(d1).min(d2) + 0.5).clamp(0.0, 1.0);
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
    let r = radius.min(half_w).min(half_h);
    let min_x = (cx - half_w - 2.0).floor() as i32;
    let max_x = (cx + half_w + 2.0).ceil() as i32;
    let min_y = (cy - half_h - 2.0).floor() as i32;
    let max_y = (cy + half_h + 2.0).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let qx = (x as f32 - cx).abs() - (half_w - r);
            let qy = (y as f32 - cy).abs() - (half_h - r);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let mut col = color;
                col[3] = ((col[3] as f32) * cov).round() as u8;
                blend_px(canvas, x, y, col);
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
        let cand = format!("{out}{ch}...");
        if measure_text_width(stack, &cand, px) > max_w {
            break;
        }
        out.push(ch);
    }
    format!("{}...", out.trim_end())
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

// ==============================================================================
// 1. VINYL PLATTER — 1:1 GLASS UI SHADER (`src/ui/vinyl_renderer.rs:824-853`)
//    - Single clean blank center spindle hole (`r < 0.026 R` -> transparent!)
//    - Subtle dark bevel ring (`0.026..0.042 R`), subtle run-out groove at `0.37 R`,
//      bow-tie vinyl specular sheen, glossy beveled edge (no fake thick rubber rim!)
// ==============================================================================
fn build_vinyl_wheel_sprite(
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
            let r_norm = dist / radius;
            if r_norm > 1.005 || r_norm < 0.024 {
                continue;
            }
            let outer_aa = ((0.996 - r_norm) * radius * 0.85).clamp(0.0, 1.0);
            let hole_aa = ((r_norm - 0.026) * radius * 1.10).clamp(0.0, 1.0);
            let alpha = outer_aa * hole_aa;
            if alpha <= 0.002 {
                continue;
            }

            let angle = dy.atan2(dx);
            let bow_tie = (angle * 2.0 - 0.72).cos().abs().powi(6) * 28.0
                + (angle * 2.0 + 0.85).cos().abs().powi(10) * 14.0;
            let groove = ((r_norm * 245.0).sin() * 0.5 + 0.5) * 8.5
                + ((r_norm * 96.0).sin() * 0.5 + 0.5) * 3.5;

            let mut rgb = if !full_art && r_norm > 0.37 {
                let v = 14.0 + groove * 1.05 + bow_tie * 0.90;
                [v, v + 1.0, v + 2.5]
            } else if !full_art {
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
                let g_zone = if r_norm > 0.38 && r_norm < 0.96 { 1.0 } else { 0.0 };
                [
                    p[0] as f32 * 0.96 + groove * 0.75 + bow_tie * g_zone,
                    p[1] as f32 * 0.96 + groove * 0.75 + bow_tie * g_zone,
                    p[2] as f32 * 0.96 + groove * 0.75 + bow_tie * g_zone,
                ]
            } else {
                [
                    accent[0] as f32 * 0.35 + 22.0 + groove,
                    accent[1] as f32 * 0.35 + 26.0 + groove,
                    accent[2] as f32 * 0.35 + 34.0 + groove,
                ]
            };

            // Subtle inner run-out groove ring around 0.37 R
            let inner_groove = (1.0 - (r_norm - 0.37).abs() / 0.012).clamp(0.0, 1.0);
            rgb[0] *= 1.0 - inner_groove * 0.30;
            rgb[1] *= 1.0 - inner_groove * 0.30;
            rgb[2] *= 1.0 - inner_groove * 0.30;

            // Glossy beveled rim highlight (0.955..0.987 R)
            let rim_hi = ((r_norm - 0.955) / 0.032).clamp(0.0, 1.0) * 24.0;
            rgb[0] += rim_hi;
            rgb[1] += rim_hi;
            rgb[2] += rim_hi;

            // Subtle dark bevel ring around the single blank center spindle hole (0.026..0.042 R)
            let spindle_ring = ((0.042 - r_norm) / (0.042 - 0.028)).clamp(0.0, 1.0);
            if spindle_ring > 0.0 {
                let k = spindle_ring * 0.65;
                rgb[0] = rgb[0] * (1.0 - k) + 34.0 * k;
                rgb[1] = rgb[1] * (1.0 - k) + 34.0 * k;
                rgb[2] = rgb[2] * (1.0 - k) + 34.0 * k;
            }

            sprite.put_pixel(
                x,
                y,
                Rgba([
                    rgb[0].clamp(0.0, 255.0) as u8,
                    rgb[1].clamp(0.0, 255.0) as u8,
                    rgb[2].clamp(0.0, 255.0) as u8,
                    (255.0 * alpha).round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    sprite
}

/// Annular outer drop shadow beneath the vinyl platter leaving the center blank spindle hole 100% clear.
fn draw_vinyl_drop_shadow_annular(bg: &mut RgbaImage, cx: f32, cy: f32, radius: f32) {
    let sh_cx = cx + 8.0;
    let sh_cy = cy + 14.0;
    let sh_r = radius + 8.0;
    let hole_r = radius * 0.024;
    let min_x = (sh_cx - sh_r - 2.0).floor().max(0.0) as i32;
    let max_x = (sh_cx + sh_r + 2.0).ceil().min(bg.width() as f32 - 1.0) as i32;
    let min_y = (sh_cy - sh_r - 2.0).floor().max(0.0) as i32;
    let max_y = (sh_cy + sh_r + 2.0).ceil().min(bg.height() as f32 - 1.0) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d_sh = ((x as f32 - sh_cx).powi(2) + (y as f32 - sh_cy).powi(2)).sqrt();
            let cov_outer = (sh_r + 0.5 - d_sh).clamp(0.0, 1.0);
            if cov_outer <= 0.0 {
                continue;
            }
            let d_hole = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let cov_hole = ((d_hole - hole_r) * 1.2).clamp(0.0, 1.0);
            let a = (115.0 * cov_outer * cov_hole).round().clamp(0.0, 255.0) as u8;
            if a > 0 {
                blend_px(bg, x, y, Rgba([0, 0, 0, a]));
            }
        }
    }
}

// ==============================================================================
// 2. PHOTOREALISTIC CASSETTE REEL (Full Art & 3-Spoke Visible Spools)
//    Matches `paint_photorealistic_cassette` (`src/ui/vinyl_now_playing.rs:850-995`)
// ==============================================================================
fn build_cassette_reel_photo_sprite(
    art_img: Option<&RgbaImage>,
    radius: f32,
    full_art: bool,
    tape_r_norm: f32,
    rot_offset: f32,
    accent: [u8; 3],
    tape_brown: bool,
) -> RgbaImage {
    let side = (radius * 2.0 + 8.0).ceil() as u32;
    let c = side as f32 * 0.5;
    let mut sprite = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
    let resized_art = art_img.map(|a| {
        let d = (radius * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let art_off = (c - radius).round() as i32;
    let period = std::f32::consts::TAU / 3.0;
    let win_center = std::f32::consts::TAU / 6.0;
    let win_half = 38.0_f32.to_radians(); // 76 deg open cutout window, 44 deg solid flange spoke
    let tape_r_norm = tape_r_norm.clamp(0.47, 0.91);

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
            let light = 0.84 + 0.22 * (angle + 2.25).cos() + 0.035 * (angle * 7.0).sin();
            let sheen = ((angle * 2.0 + 0.65).cos().max(0.0)).powi(3) * 28.0;
            let ring_tex = ((r_norm * 200.0).sin() * 0.5 + 0.5) * 9.0;

            let art_px = if let Some(ref art) = resized_art {
                let ax = (x as i32 - art_off).clamp(0, art.width() as i32 - 1) as u32;
                let ay = (y as i32 - art_off).clamp(0, art.height() as i32 - 1) as u32;
                let p = art.get_pixel(ax, ay);
                [p[0] as f32, p[1] as f32, p[2] as f32]
            } else {
                [
                    accent[0] as f32 * 0.55 + 65.0,
                    accent[1] as f32 * 0.55 + 78.0,
                    accent[2] as f32 * 0.55 + 95.0,
                ]
            };
            let art_layer = [
                (art_px[0] * 0.93 + ring_tex * 0.80 + sheen * 0.45).clamp(0.0, 255.0),
                (art_px[1] * 0.93 + ring_tex * 0.80 + sheen * 0.45).clamp(0.0, 255.0),
                (art_px[2] * 0.93 + ring_tex * 0.80 + sheen * 0.45).clamp(0.0, 255.0),
            ];

            let mut rgb = if full_art {
                art_layer
            } else {
                let a_shift = (angle + rot_offset).rem_euclid(period);
                let d1 = (win_half - (a_shift - win_center).abs()) * dist.max(1.0);
                let d2 = (r_norm - 0.452) * radius;
                let d3 = (0.938 - r_norm) * radius;
                let win_sdf = smin(smin(d1, d2, 12.0), d3, 12.0);
                let win_alpha = (win_sdf * 0.8 + 0.5).clamp(0.0, 1.0);

                let in_tape = ((tape_r_norm - r_norm) * radius * 0.8 + 0.5).clamp(0.0, 1.0);
                let t_ch = ((r_norm - 0.50) / 0.44).clamp(0.0, 1.0);
                let chamber = [8.0 + 4.0 * t_ch, 9.0 + 4.0 * t_ch, 12.0 + 5.0 * t_ch];

                let ring_idx = ((r_norm - 0.452) * 105.0).floor();
                let ring_hash = ((ring_idx * 12.9898 + 4.1414).sin() * 43758.5453).fract().abs();
                let fine_band = (r_norm * 540.0).sin() * 0.5 + 0.5;
                let tape_sheen = 0.58
                    + 0.42 * ((r_norm - 0.452) / 0.45).clamp(0.0, 1.0)
                    + ((angle * 2.0 - 0.62).cos().max(0.0)).powi(5) * 0.35;
                let l_val = (18.0 + fine_band * 24.0 + ring_hash * 14.0) * tape_sheen;
                let mut tape_rgb = if tape_brown {
                    [l_val * 1.18, l_val * 0.94, l_val * 0.74]
                } else {
                    [l_val, l_val * 1.02, l_val * 1.08]
                };

                let lip = (1.0 - (r_norm - (tape_r_norm - 0.005)).abs() / 0.007).clamp(0.0, 1.0) * 0.55;
                let lip_col = if tape_brown { [196.0, 168.0, 128.0] } else { [156.0, 162.0, 174.0] };
                tape_rgb[0] = tape_rgb[0] * (1.0 - lip) + lip_col[0] * lip;
                tape_rgb[1] = tape_rgb[1] * (1.0 - lip) + lip_col[1] * lip;
                tape_rgb[2] = tape_rgb[2] * (1.0 - lip) + lip_col[2] * lip;

                let win_rgb = [
                    chamber[0] * (1.0 - in_tape) + tape_rgb[0] * in_tape,
                    chamber[1] * (1.0 - in_tape) + tape_rgb[1] * in_tape,
                    chamber[2] * (1.0 - in_tape) + tape_rgb[2] * in_tape,
                ];
                let bevel = (1.0 - win_sdf.abs() / 2.8).clamp(0.0, 1.0) * 0.62;
                let b_col = [
                    (172.0 * light).clamp(50.0, 245.0),
                    (178.0 * light).clamp(50.0, 245.0),
                    (188.0 * light).clamp(50.0, 245.0),
                ];
                [
                    (art_layer[0] * (1.0 - win_alpha) + win_rgb[0] * win_alpha) * (1.0 - bevel) + b_col[0] * bevel,
                    (art_layer[1] * (1.0 - win_alpha) + win_rgb[1] * win_alpha) * (1.0 - bevel) + b_col[1] * bevel,
                    (art_layer[2] * (1.0 - win_alpha) + win_rgb[2] * win_alpha) * (1.0 - bevel) + b_col[2] * bevel,
                ]
            };

            if r_norm > 0.940 {
                let rim_t = ((r_norm - 0.940) / 0.060).clamp(0.0, 1.0);
                let f_rim = ((0.52 + 0.60 * (rim_t * std::f32::consts::PI).sin()) * light).clamp(0.32, 1.32);
                rgb = [162.0 * f_rim, 166.0 * f_rim, 175.0 * f_rim];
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

    draw_aa_ring(&mut sprite, c, c, radius * 0.940, 2.4, Rgba([22, 23, 28, 230]));
    if full_art {
        draw_aa_ring(&mut sprite, c, c, radius * 0.452, 1.8, Rgba([20, 22, 28, 120]));
    }

    // Compact realistic 3-slot steel hub (matches `paint_cassette_hub`)
    let hub_r = radius * 0.084;
    draw_aa_disc(&mut sprite, c + 2.0, c + 3.0, hub_r + 3.0, Rgba([0, 0, 0, 135]));
    draw_aa_disc(&mut sprite, c, c, hub_r, Rgba([92, 95, 103, 255]));
    draw_aa_disc(&mut sprite, c, c, hub_r * 0.88, Rgba([188, 191, 199, 255]));
    draw_aa_disc(&mut sprite, c - hub_r * 0.16, c - hub_r * 0.18, hub_r * 0.58, Rgba([220, 224, 232, 220]));
    for a in [std::f32::consts::PI, -0.96_f32, 1.66_f32] {
        draw_aa_segment(
            &mut sprite,
            c + a.cos() * (hub_r * 0.26),
            c + a.sin() * (hub_r * 0.26),
            c + a.cos() * (hub_r * 0.88),
            c + a.sin() * (hub_r * 0.88),
            (hub_r * 0.24).max(4.5),
            Rgba([46, 48, 58, 240]),
        );
    }
    draw_aa_disc(&mut sprite, c, c, hub_r * 0.34, Rgba([5, 6, 9, 255]));
    draw_aa_ring(&mut sprite, c, c, hub_r * 0.34, 2.0, Rgba([42, 44, 52, 230]));
    sprite
}

// ==============================================================================
// 3. SIMPLE CASSETTE REEL — EXACT LE SSERAFIM REFERENCE (Full Art & 3-Spoke Spools)
// ==============================================================================
fn build_cassette_reel_simple_sprite(
    art_img: Option<&RgbaImage>,
    radius: f32,
    full_art: bool,
    _is_takeup: bool,
    rot_offset: f32,
    accent: [u8; 3],
    tape_brown: bool,
) -> RgbaImage {
    let side = (radius * 2.0 + 8.0).ceil() as u32;
    let c = side as f32 * 0.5;
    let mut sprite = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
    let resized_art = art_img.map(|a| {
        let d = (radius * 2.0).ceil().max(2.0) as u32;
        imageops::resize(a, d, d, imageops::FilterType::Lanczos3)
    });
    let mean_col = if let Some(ref art) = resized_art {
        let (mut sr, mut sg, mut sb, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let step = (art.width() / 24).max(1);
        for yy in (0..art.height()).step_by(step as usize) {
            for xx in (0..art.width()).step_by(step as usize) {
                let p = art.get_pixel(xx, yy);
                sr += p[0] as f64;
                sg += p[1] as f64;
                sb += p[2] as f64;
                n += 1.0;
            }
        }
        if n > 0.0 {
            [(sr / n) as f32, (sg / n) as f32, (sb / n) as f32]
        } else {
            [140.0, 140.0, 150.0]
        }
    } else {
        [accent[0] as f32, accent[1] as f32, accent[2] as f32]
    };

    let art_off = (c - radius).round() as i32;
    let period = std::f32::consts::TAU / 3.0;
    let win_center = std::f32::consts::TAU / 6.0;
    let win_half = 40.0_f32.to_radians(); // 80 deg open cutout window, 40 deg solid art spoke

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
            let sheen = ((angle * 2.0 + 0.55).cos().max(0.0)).powf(2.5) * 26.0;
            let groove = ((r_norm * 205.0).sin() * 0.5 + 0.5) * 8.5;

            let art_px = if let Some(ref art) = resized_art {
                let ax = (x as i32 - art_off).clamp(0, art.width() as i32 - 1) as u32;
                let ay = (y as i32 - art_off).clamp(0, art.height() as i32 - 1) as u32;
                let p = art.get_pixel(ax, ay);
                [p[0] as f32, p[1] as f32, p[2] as f32]
            } else {
                [
                    accent[0] as f32 * 0.55 + 65.0,
                    accent[1] as f32 * 0.55 + 78.0,
                    accent[2] as f32 * 0.55 + 95.0,
                ]
            };
            let art_layer = [
                (art_px[0] * 0.94 + groove * 0.78 + sheen * 0.50).clamp(0.0, 255.0),
                (art_px[1] * 0.94 + groove * 0.78 + sheen * 0.50).clamp(0.0, 255.0),
                (art_px[2] * 0.94 + groove * 0.78 + sheen * 0.50).clamp(0.0, 255.0),
            ];

            let mut rgb = if full_art {
                art_layer
            } else {
                let a_shift = (angle + rot_offset).rem_euclid(period);
                let d1 = (win_half - (a_shift - win_center).abs()) * dist.max(1.0);
                let d2 = (r_norm - 0.442) * radius;
                let d3 = (0.946 - r_norm) * radius;
                let win_sdf = smin(smin(d1, d2, 11.0), d3, 11.0);
                let win_alpha = (win_sdf * 0.82 + 0.5).clamp(0.0, 1.0);

                let tape_rgb = if tape_brown {
                    // Warm brown magnetic tape - both reels share the colour.
                    let tape_g = ((r_norm * 310.0).sin() * 0.5 + 0.5) * 18.0
                        + ((r_norm * 92.0).cos() * 0.5 + 0.5) * 8.0;
                    let base = 36.0 + tape_g + sheen * 0.72;
                    [base * 1.14, base * 0.92, base * 0.72]
                } else {
                    // Deep matte-black wound magnetic tape pack.
                    let tape_g = ((r_norm * 270.0).sin() * 0.5 + 0.5) * 3.5;
                    let base = 10.0 + tape_g + sheen * 0.14;
                    [base, base + 0.4, base + 1.0]
                };

                let bevel = (1.0 - win_sdf.abs() / 2.6).clamp(0.0, 1.0) * 0.58;
                [
                    (art_layer[0] * (1.0 - win_alpha) + tape_rgb[0] * win_alpha) * (1.0 - bevel) + 186.0 * bevel,
                    (art_layer[1] * (1.0 - win_alpha) + tape_rgb[1] * win_alpha) * (1.0 - bevel) + 168.0 * bevel,
                    (art_layer[2] * (1.0 - win_alpha) + tape_rgb[2] * win_alpha) * (1.0 - bevel) + 148.0 * bevel,
                ]
            };

            if r_norm > 0.952 {
                let prof = (((r_norm - 0.952) / 0.048).clamp(0.0, 1.0) * std::f32::consts::PI).sin();
                let m_scale = 0.72 + prof * 0.34 + sheen * 0.008;
                rgb = [
                    ((mean_col[0] * 0.30 + 132.0) * m_scale).clamp(48.0, 240.0),
                    ((mean_col[1] * 0.30 + 132.0) * m_scale).clamp(48.0, 240.0),
                    ((mean_col[2] * 0.30 + 132.0) * m_scale).clamp(48.0, 240.0),
                ];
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

    draw_aa_ring(&mut sprite, c, c, radius * 0.952, 1.8, Rgba([26, 24, 30, 185]));

    // Compact 3D shaded silver 3-slot hub (0.080 R)
    let hub_r = radius * 0.080;
    draw_aa_disc(&mut sprite, c + 2.0, c + 3.0, hub_r + 3.0, Rgba([0, 0, 0, 130]));
    draw_aa_disc(&mut sprite, c, c, hub_r, Rgba([138, 144, 154, 255]));
    draw_aa_ring(&mut sprite, c, c, hub_r, 2.0, Rgba([40, 44, 52, 240]));
    draw_aa_disc(&mut sprite, c - hub_r * 0.18, c - hub_r * 0.22, hub_r * 0.60, Rgba([206, 212, 222, 165]));
    for k in 0..3 {
        let a = k as f32 * std::f32::consts::TAU / 3.0 - std::f32::consts::FRAC_PI_2 + rot_offset * 0.35;
        draw_aa_segment(
            &mut sprite,
            c + a.cos() * (hub_r * 0.30),
            c + a.sin() * (hub_r * 0.30),
            c + a.cos() * (hub_r * 0.94),
            c + a.sin() * (hub_r * 0.94),
            (radius * 0.013).max(4.5),
            Rgba([20, 22, 28, 255]),
        );
    }
    draw_aa_disc(&mut sprite, c, c, hub_r * 0.32, Rgba([16, 18, 24, 255]));
    sprite
}

// ==============================================================================
// 4. TONEARMS — 1:1 PORT OF GLASS UI `VinylEngine::paint_asset_tonearm` & `paint_rigid_tonearm`
// ==============================================================================
fn stylus_disc_coords_norm(theta_deg: f32) -> (f32, f32) {
    let du = 1.38_f32 - 1.22_f32;
    let dv = 0.140_f32 - 0.075_f32;
    let dlen = du.hypot(dv);
    let u_s = 1.38 + (du / dlen) * 0.030;
    let v_s = 0.140 + (dv / dlen) * 0.030;
    let (sin_t, cos_t) = theta_deg.to_radians().sin_cos();
    (0.96 + u_s * cos_t - v_s * sin_t, -0.82 + u_s * sin_t + v_s * cos_t)
}

fn draw_tonearm_on_fg(fg: &mut RgbaImage, disc_cx: f32, disc_cy: f32, disc_r: f32, photorealistic: bool) {
    const THETA_DEG: f32 = 98.5;
    let pivot = (disc_cx + 0.96 * disc_r, disc_cy - 0.82 * disc_r);
    let (wx, wy) = stylus_disc_coords_norm(THETA_DEG);
    let stylus = (disc_cx + wx * disc_r, disc_cy + wy * disc_r);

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

            for y in 0..1240i32 {
                for x in 340..1080i32 {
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

    // 1:1 port of `VinylEngine::paint_rigid_tonearm` (`src/ui/vinyl_renderer.rs:363-472`)
    let r = disc_r;
    let (sin_t, cos_t) = THETA_DEG.to_radians().sin_cos();
    let to_world = |u: f32, v: f32| -> (f32, f32) {
        (pivot.0 + u * cos_t - v * sin_t, pivot.1 + u * sin_t + v * cos_t)
    };

    // 1. Fixed dark rectangular plinth block + light-grey gimbal disc + dark center pivot
    let base_top = (pivot.0 - 0.02 * r, pivot.1 - 0.04 * r);
    let base_bot = (pivot.0 - 0.08 * r, pivot.1 + 0.16 * r);
    draw_aa_flat_rect_seg(fg, base_top, base_bot, 0.24 * r, Rgba([28, 29, 34, 255]));
    draw_aa_disc(fg, pivot.0, pivot.1, 0.145 * r, Rgba([218, 222, 228, 255]));
    draw_aa_ring(fg, pivot.0, pivot.1, 0.145 * r, 2.0, Rgba([130, 134, 142, 255]));
    draw_aa_disc(fg, pivot.0, pivot.1, 0.045 * r, Rgba([48, 50, 56, 255]));

    // 2. Flat-capped rectangular rear counterweight + white end cap
    draw_aa_flat_rect_seg(fg, to_world(-0.05 * r, 0.0), to_world(-0.19 * r, 0.0), 0.085 * r, Rgba([188, 192, 200, 255]));
    draw_aa_flat_rect_seg(fg, to_world(-0.15 * r, 0.0), to_world(-0.19 * r, 0.0), 0.095 * r, Rgba([235, 238, 242, 255]));

    // 3. Soft drop shadow beneath rigid arm
    let elbow = to_world(1.06 * r, 0.0);
    let collar = to_world(1.22 * r, 0.075 * r);
    let tip = to_world(1.38 * r, 0.140 * r);
    let sh = (3.0f32, 5.0f32);
    draw_aa_segment(fg, pivot.0 + sh.0, pivot.1 + sh.1, elbow.0 + sh.0, elbow.1 + sh.1, 0.036 * r, Rgba([0, 0, 0, 95]));
    draw_aa_segment(fg, elbow.0 + sh.0, elbow.1 + sh.1, collar.0 + sh.0, collar.1 + sh.1, 0.034 * r, Rgba([0, 0, 0, 95]));

    // 4. Fixed-length brushed aluminum arm tube + crisp white specular highlight
    let tube_w = (0.034 * r).max(3.0);
    draw_aa_segment(fg, pivot.0, pivot.1, elbow.0, elbow.1, tube_w, Rgba([214, 218, 225, 255]));
    draw_aa_segment(fg, elbow.0, elbow.1, collar.0, collar.1, tube_w * 0.94, Rgba([214, 218, 225, 255]));
    let hi0 = to_world(0.08 * r, -0.008 * r);
    let hi1 = to_world(1.04 * r, -0.008 * r);
    draw_aa_segment(fg, hi0.0, hi0.1, hi1.0, hi1.1, (tube_w * 0.30).max(1.5), Rgba([248, 250, 255, 255]));

    // 5. Sharp trapezoidal black headshell + right finger lift + side-by-side dual white screws + stylus
    let hdx = tip.0 - collar.0;
    let hdy = tip.1 - collar.1;
    let hlen = hdx.hypot(hdy).max(1e-4);
    let (hux, huy) = (hdx / hlen, hdy / hlen);
    let (hpx, hpy) = (-huy, hux);
    let hw = 0.055 * r;
    let hs_pts = [
        (collar.0 + hpx * hw * 0.80, collar.1 + hpy * hw * 0.80),
        (collar.0 - hpx * hw * 0.80, collar.1 - hpy * hw * 0.80),
        (tip.0 - hpx * hw, tip.1 - hpy * hw),
        (tip.0 + hpx * hw, tip.1 + hpy * hw),
    ];
    draw_aa_quad(fg, hs_pts, Rgba([24, 25, 29, 255]));
    draw_aa_quad_outline(fg, hs_pts, 1.4, Rgba([80, 84, 92, 255]));

    let lift_a = (collar.0 + hux * 0.05 * r - hpx * hw * 0.85, collar.1 + huy * 0.05 * r - hpy * hw * 0.85);
    let lift_b = (lift_a.0 - hpx * 0.065 * r + hux * 0.04 * r, lift_a.1 - hpy * 0.065 * r + huy * 0.04 * r);
    draw_aa_segment(fg, lift_a.0, lift_a.1, lift_b.0, lift_b.1, (0.014 * r).max(2.0), Rgba([210, 214, 222, 255]));

    let mid_hs = (collar.0 + hux * 0.085 * r, collar.1 + huy * 0.085 * r);
    let screw_r = (0.013 * r).max(2.0);
    draw_aa_ring(fg, mid_hs.0 + hpx * (hw * 0.38), mid_hs.1 + hpy * (hw * 0.38), screw_r, 1.8, Rgba([210, 214, 222, 255]));
    draw_aa_ring(fg, mid_hs.0 - hpx * (hw * 0.38), mid_hs.1 - hpy * (hw * 0.38), screw_r, 1.8, Rgba([210, 214, 222, 255]));

    let sty_pt = (tip.0 + hux * 0.030 * r, tip.1 + huy * 0.030 * r);
    draw_aa_segment(fg, tip.0, tip.1, sty_pt.0, sty_pt.1, (0.014 * r).max(2.0), Rgba([235, 238, 245, 255]));
    draw_aa_disc(fg, sty_pt.0, sty_pt.1, (0.011 * r).max(2.0), Rgba([255, 255, 255, 255]));
}

// ==============================================================================
// 5. SIMPLE CASSETTE TAPE FEEDER — EXACT LE SSERAFIM TANGENT-ARC FEEDER
// ==============================================================================
fn draw_cassette_guides_on_bg(
    bg: &mut RgbaImage,
    supply_c: (f32, f32),
    takeup_c: (f32, f32),
    reel_r: f32,
    supply_tape_r: f32,
    takeup_tape_r: f32,
    tape_brown: bool,
) {
    let r1 = (78.0f32, 514.0f32);
    let r2 = (268.0f32, 424.0f32);
    let r3 = (398.0f32, 152.0f32);
    let rr = 26.0f32;
    let tr = rr + 2.5;

    let (pts, p_run0, p_run1) = compute_cassette_tape_path(
        supply_c,
        supply_tape_r.min(reel_r * 0.91),
        r1,
        r2,
        r3,
        tr,
        takeup_c,
        takeup_tape_r.min(reel_r * 0.91),
    );

    let (tape_edge, tape_mid, tape_hi) = if tape_brown {
        (
            Rgba([42, 26, 18, 255]),
            Rgba([148, 106, 70, 255]),
            Rgba([212, 170, 126, 200]),
        )
    } else {
        (
            Rgba([14, 16, 22, 255]),
            Rgba([34, 38, 46, 255]),
            Rgba([172, 184, 202, 125]),
        )
    };

    for w in pts.windows(2) {
        draw_aa_segment(bg, w[0].0 + 3.5, w[0].1 + 5.0, w[1].0 + 3.5, w[1].1 + 5.0, 6.5, Rgba([0, 0, 0, 115]));
        draw_aa_segment(bg, w[0].0, w[0].1, w[1].0, w[1].1, 5.2, tape_edge);
        draw_aa_segment(bg, w[0].0, w[0].1, w[1].0, w[1].1, 3.5, tape_mid);
        draw_aa_segment(bg, w[0].0 - 0.7, w[0].1 - 0.7, w[1].0 - 0.7, w[1].1 - 0.7, 1.2, tape_hi);
    }
    let rdx = p_run1.0 - p_run0.0;
    let rdy = p_run1.1 - p_run0.1;
    let rlen = rdx.hypot(rdy).max(1.0);
    let (ux, uy) = (rdx / rlen, rdy / rlen);
    let (rx, ry) = (-uy, ux);

    let box_quad = |cx: f32, cy: f32, a0: f32, a1: f32, r0: f32, r1_: f32| -> [(f32, f32); 4] {
        [
            (cx + ux * a0 + rx * r0, cy + uy * a0 + ry * r0),
            (cx + ux * a1 + rx * r0, cy + uy * a1 + ry * r0),
            (cx + ux * a1 + rx * r1_, cy + uy * a1 + ry * r1_),
            (cx + ux * a0 + rx * r1_, cy + uy * a0 + ry * r1_),
        ]
    };

    // 1. Tilted Slate-Silver + Champagne/Brass Magnetic Tape Head (~43% along R2 -> R3)
    let hx = p_run0.0 + rdx * 0.43;
    let hy = p_run0.1 + rdy * 0.43;
    draw_aa_quad(bg, box_quad(hx + 4.0, hy + 6.0, -40.0, 40.0, -50.0, 25.0), Rgba([0, 0, 0, 115]));
    let left_h = box_quad(hx, hy, -37.0, 37.0, -48.0, -4.0);
    draw_aa_quad(bg, left_h, Rgba([128, 134, 144, 255]));
    draw_aa_quad_outline(bg, left_h, 1.4, Rgba([64, 68, 76, 255]));
    draw_aa_quad(bg, box_quad(hx, hy, -34.0, 34.0, -44.0, -12.0), Rgba([154, 160, 170, 225]));
    draw_aa_quad(bg, box_quad(hx, hy, -21.0, 21.0, -15.0, -4.0), Rgba([224, 228, 236, 240]));
    draw_aa_quad(bg, box_quad(hx, hy, -4.5, 4.5, -23.0, -4.0), Rgba([26, 28, 34, 255]));
    for sa in [-24.0_f32, 24.0] {
        let scx = hx + ux * sa + rx * (-34.0);
        let scy = hy + uy * sa + ry * (-34.0);
        draw_aa_disc(bg, scx, scy, 4.0, Rgba([214, 218, 226, 240]));
        draw_aa_ring(bg, scx, scy, 4.0, 1.2, Rgba([58, 62, 70, 255]));
        draw_aa_disc(bg, scx, scy, 2.0, Rgba([46, 50, 58, 255]));
    }
    draw_aa_quad(bg, box_quad(hx, hy, -42.0, 42.0, 4.0, 23.0), Rgba([22, 24, 30, 255]));
    let c_lip = box_quad(hx, hy, -42.0, 42.0, 15.0, 23.0);
    draw_aa_quad(bg, c_lip, Rgba([192, 198, 208, 255]));
    draw_aa_quad_outline(bg, c_lip, 1.0, Rgba([88, 94, 104, 220]));
    draw_aa_quad(bg, box_quad(hx, hy, 35.0, 42.0, 2.0, 23.0), Rgba([192, 198, 208, 255]));
    draw_aa_quad(bg, box_quad(hx, hy, -42.0, -35.0, 2.0, 23.0), Rgba([192, 198, 208, 255]));
    let brass = box_quad(hx, hy, -26.0, 26.0, -2.0, 14.0);
    draw_aa_quad(bg, brass, Rgba([224, 196, 146, 255]));
    draw_aa_quad_outline(bg, brass, 1.2, Rgba([146, 114, 68, 255]));
    draw_aa_quad(bg, box_quad(hx, hy, -21.0, 21.0, 0.0, 10.0), Rgba([244, 224, 180, 230]));
    for da in [-13.0_f32, -4.5, 4.5, 13.0] {
        for dr_ in [3.0_f32, 8.0] {
            let dx2 = hx + ux * da + rx * dr_;
            let dy2 = hy + uy * da + ry * dr_;
            draw_aa_disc(bg, dx2, dy2, 1.3, Rgba([138, 104, 58, 190]));
        }
    }

    // 2. Tilted Dark Dual Green/Red LED Strip (~81% along R2 -> R3)
    let lx = p_run0.0 + rdx * 0.81;
    let ly = p_run0.1 + rdy * 0.81;
    draw_aa_quad(bg, box_quad(lx + 3.0, ly + 5.0, -14.0, 14.0, -33.0, 23.0), Rgba([0, 0, 0, 115]));
    let led_box = box_quad(lx, ly, -13.0, 13.0, -31.0, 21.0);
    draw_aa_quad(bg, led_box, Rgba([24, 26, 32, 240]));
    draw_aa_quad_outline(bg, led_box, 1.1, Rgba([66, 72, 82, 170]));
    let gx = lx + rx * (-15.0);
    let gy = ly + ry * (-15.0);
    draw_aa_disc(bg, gx, gy, 15.0, Rgba([54, 232, 116, 48]));
    draw_aa_disc(bg, gx, gy, 10.0, Rgba([72, 244, 132, 128]));
    draw_aa_disc(bg, gx, gy, 5.5, Rgba([138, 255, 178, 255]));
    let rdx2 = lx + rx * 10.0;
    let rdy2 = ly + ry * 10.0;
    draw_aa_disc(bg, rdx2, rdy2, 4.0, Rgba([118, 28, 34, 255]));

    // 3. Three Unclipped Compact Smooth Brushed-Silver Pulley Rollers
    for (idx, rc) in [r1, r2, r3].iter().enumerate() {
        draw_aa_disc(bg, rc.0 + 2.5, rc.1 + 4.0, rr + 1.0, Rgba([0, 0, 0, 118]));
        draw_aa_disc(bg, rc.0, rc.1, rr, Rgba([42, 46, 54, 255]));
        draw_aa_disc(bg, rc.0, rc.1, rr * 0.87, Rgba([170, 176, 186, 255]));
        draw_aa_ring(bg, rc.0, rc.1, rr * 0.87, 1.4, Rgba([228, 232, 240, 200]));
        draw_aa_disc(bg, rc.0 - 2.5, rc.1 - 2.5, rr * 0.56, Rgba([224, 229, 238, 165]));
        draw_aa_disc(bg, rc.0, rc.1, 4.5, Rgba([22, 25, 31, 255]));
        for hk in 0..3 {
            let ha = idx as f32 * 0.7 + hk as f32 * (std::f32::consts::TAU / 3.0);
            draw_aa_disc(
                bg,
                rc.0 + ha.cos() * (rr * 0.44),
                rc.1 + ha.sin() * (rr * 0.44),
                1.8,
                Rgba([56, 60, 70, 185]),
            );
        }
    }
}

/// Photorealistic Brushed-Metal Upper Feeder (`flanges_mechanism.png` upper feeder isolated cleanly
/// from both spools and rotated into the upper-left diagonal zone with zero spool overlap).
fn draw_photorealistic_cassette_feeder_on_bg(
    bg: &mut RgbaImage,
    supply_c: (f32, f32),
    takeup_c: (f32, f32),
    reel_r: f32,
    supply_tape_r: f32,
    takeup_tape_r: f32,
    tape_brown: bool,
) {
    // Exact measured guide-roller axle centers in `flanges_mechanism.png` (2048x1152)
    const LEFT_ROLLER_SRC: (f32, f32) = (831.5, 198.0);
    const RIGHT_ROLLER_SRC: (f32, f32) = (1302.0, 135.8);
    const ROLLER_OUTER_R_SRC: f32 = 28.0;

    let src_cx = 1031.5f32;
    let src_cy = 223.5f32;
    let dst_cx = 235.0f32;
    let dst_cy = 254.0f32;
    let scale = 0.72f32;
    let rot = -0.62f32;
    let (sr, cr) = rot.sin_cos();
    let map_pt = |sx: f32, sy: f32| -> (f32, f32) {
        let dx = (sx - src_cx) * scale;
        let dy = (sy - src_cy) * scale;
        (dst_cx + dx * cr - dy * sr, dst_cy + dx * sr + dy * cr)
    };

    // Exact external circle-to-circle tangents from supply reel -> left guide roller
    // and from right guide roller -> take-up reel (zero breaks, zero stubs, zero forks).
    let left_roller_dst = map_pt(LEFT_ROLLER_SRC.0, LEFT_ROLLER_SRC.1);
    let right_roller_dst = map_pt(RIGHT_ROLLER_SRC.0, RIGHT_ROLLER_SRC.1);
    let roller_r_dst = ROLLER_OUTER_R_SRC * scale;

    let (_a0, _a1, p_sup, p_lr) = solve_circle_tangent(
        supply_c,
        supply_tape_r.min(reel_r * 0.90),
        1.0,
        left_roller_dst,
        roller_r_dst,
        1.0,
    );
    let (_b0, _b1, p_rr, p_tak) = solve_circle_tangent(
        right_roller_dst,
        roller_r_dst,
        1.0,
        takeup_c,
        takeup_tape_r.min(reel_r * 0.90),
        1.0,
    );

    // Extend tangent endpoints a couple pixels into each roller brass groove so they tuck cleanly under the roller cap
    let tuck_into = |a: (f32, f32), b: (f32, f32), ext: f32| -> (f32, f32) {
        let d = (b.0 - a.0).hypot(b.1 - a.1).max(1.0);
        (b.0 + (b.0 - a.0) / d * ext, b.1 + (b.1 - a.1) / d * ext)
    };
    let p_lr_tucked = tuck_into(p_sup, p_lr, 6.0);
    let p_rr_tucked = tuck_into(p_tak, p_rr, 6.0);

    let (tape_main, tape_hi) = if tape_brown {
        (Rgba([54, 34, 22, 250]), Rgba([164, 118, 78, 175]))
    } else {
        (Rgba([22, 24, 30, 250]), Rgba([128, 138, 152, 135]))
    };

    for (p0, p1) in [(p_sup, p_lr_tucked), (p_rr_tucked, p_tak)] {
        draw_aa_segment(bg, p0.0 + 2.5, p0.1 + 4.0, p1.0 + 2.5, p1.1 + 4.0, 7.0, Rgba([0, 0, 0, 115]));
        draw_aa_segment(bg, p0.0, p0.1, p1.0, p1.1, 4.8, tape_main);
        draw_aa_segment(bg, p0.0 - 0.6, p0.1 - 0.6, p1.0 - 0.6, p1.1 - 0.6, 1.3, tape_hi);
    }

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
                    // Trim ONLY the photographed outer tape stubs outside the left/right guide roller rims
                    // so they never fork or dangle next to our exact tangent ribbons.
                    let dl_roller2 = (sx - LEFT_ROLLER_SRC.0).powi(2) + (sy - LEFT_ROLLER_SRC.1).powi(2);
                    let dr_roller2 = (sx - RIGHT_ROLLER_SRC.0).powi(2) + (sy - RIGHT_ROLLER_SRC.1).powi(2);
                    let in_left_stub = sx < 825.0 && sy < 252.0 && dl_roller2 > 30.5_f32.powi(2);
                    let in_right_stub = sx > 1302.0 && sy < 175.0 && dr_roller2 > 31.5_f32.powi(2);
                    if in_left_stub || in_right_stub {
                        continue;
                    }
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

// ==============================================================================
// 6. STANDARDIZED SHARED CHROME ACROSS ALL 7 SHARE CAPTURES
//    - Identical Title (y=1524), Artist (y=1594), Source (y=1642), Seek (y=1746),
//      ReChord brand (y=1838), and 8 coral-red right-rail buttons (x=986, y=972..1630).
// ==============================================================================
fn draw_player_chrome_and_text(fg: &mut RgbaImage, req: &SnippetExportRequest) {
    let cjk_font = load_system_cjk_fallback_bytes()
        .and_then(|b| FontRef::try_from_slice_and_index(b, 0).ok());
    let dev_font = FontRef::try_from_slice(FONT_DEVANAGARI).ok();
    let bold_ref = FontRef::try_from_slice(FONT_BOLD).expect("Inter-ExtraBold");
    let semi_ref = FontRef::try_from_slice(FONT_SEMIBOLD).expect("Inter-SemiBold");
    let reg_ref = FontRef::try_from_slice(FONT_REGULAR).expect("Inter-Regular");

    let stack_bold = FontStack { primary: bold_ref, devanagari: dev_font.clone(), cjk: cjk_font.clone() };
    let _stack_semi = FontStack { primary: semi_ref, devanagari: dev_font.clone(), cjk: cjk_font.clone() };
    let stack_reg = FontStack { primary: reg_ref, devanagari: dev_font, cjk: cjk_font };

    // 1. Right-side vertical rail: all 8 actual UI buttons (coral-red icons)
    let rail_x = 986.0f32;
    let rail_ys = [972.0f32, 1066.0, 1160.0, 1254.0, 1348.0, 1442.0, 1536.0, 1630.0];
    let coral = Rgba([226, 98, 92, 255]);
    for (idx, &ry) in rail_ys.iter().enumerate() {
        draw_aa_disc(fg, rail_x, ry + 3.0, 40.0, Rgba([0, 0, 0, 72]));
        draw_aa_disc(fg, rail_x, ry, 39.0, Rgba([28, 34, 46, 205]));
        draw_aa_ring(fg, rail_x, ry, 39.0, 1.8, Rgba([130, 144, 168, 72]));
        match idx {
            0 => {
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

    // Poster Spotlight Lyrics / Album Headline (centered cleanly above standardized Title)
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
        draw_text_line(fg, &stack_bold, &l1, 56.0, 1170.0, 66.0, 840.0, Rgba([250, 248, 245, 255]), false);
        if !l2.is_empty() {
            draw_text_line(fg, &stack_bold, &l2, 56.0, 1262.0, 60.0, 840.0, Rgba([220, 218, 214, 155]), false);
        }
    }

    // 2. Standardized Bottom-Left Track Metadata (58+ px clear below Cassette reel, 51 px clear left of rail)
    let left_x = 56.0f32;
    let max_meta_w = 840.0f32;
    let white_hi = Rgba([246, 247, 250, 255]);
    let sub_col = Rgba([202, 208, 218, 238]);
    let src_col = Rgba([162, 170, 184, 224]);

    draw_text_line(fg, &stack_bold, &req.track.title, left_x, 1524.0, 54.0, max_meta_w, white_hi, false);
    draw_text_line(fg, &stack_reg, &req.track.artist, left_x, 1594.0, 36.0, max_meta_w, sub_col, false);

    let raw_src = req.source_label.trim();
    let playing_from = if raw_src.is_empty() {
        "Playing from Local Music".to_string()
    } else if raw_src.to_ascii_lowercase().starts_with("playing from") {
        raw_src.to_string()
    } else {
        format!("Playing from {raw_src}")
    };
    draw_text_line(fg, &stack_reg, &playing_from, left_x, 1642.0, 27.0, max_meta_w, src_col, false);

    if !req.lyric_line.trim().is_empty() && req.frame_style != SnippetFrameStyle::Poster {
        let preview = format!("{} \u{203a}", req.lyric_line.trim());
        draw_text_line(fg, &stack_reg, &preview, left_x, 1684.0, 24.0, max_meta_w, white_hi, false);
    }

    // 3. Clean Horizontal Playback Seek Bar (standardized at y=1746)
    let seek_y = 1746.0f32;
    let seek_l = 56.0f32;
    let seek_r = 1024.0f32;
    draw_aa_segment(fg, seek_l, seek_y, seek_r, seek_y, 6.0, Rgba([120, 130, 146, 105]));
    let knob_x = seek_l + (seek_r - seek_l) * req.progress_01.clamp(0.08, 0.92);
    draw_aa_segment(fg, seek_l, seek_y, knob_x, seek_y, 6.0, Rgba([244, 246, 250, 242]));
    draw_aa_disc(fg, knob_x, seek_y, 12.0, Rgba([252, 253, 255, 255]));

    // 4. Centered ReChord Rounded-Square Badge + Wordmark at Bottom (standardized at y=1838)
    let brand_y = 1838.0f32;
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
        let tiny = imageops::resize(src, 72, 72, imageops::FilterType::Triangle);
        imageops::resize(&tiny, STORY_WIDTH, STORY_HEIGHT, imageops::FilterType::Triangle)
    });
    let w = STORY_WIDTH as usize;
    let h = STORY_HEIGHT as usize;
    let row_bytes = w * 4;
    let n_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let rows_per_chunk = (h + n_threads - 1) / n_threads;
    let bl_raw = blurred.as_ref().map(|b| b.as_raw().as_slice());

    let bg_raw: &mut [u8] = bg.as_mut();
    std::thread::scope(|scope| {
        for (ci, chunk) in bg_raw.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
            let y_start = ci * rows_per_chunk;
            scope.spawn(move || {
                let rows_in_chunk = chunk.len() / row_bytes;
                for ly in 0..rows_in_chunk {
                    let y = y_start + ly;
                    let fy = y as f32 / STORY_HEIGHT as f32;
                    let top_w = (1.0 - fy * 1.15).clamp(0.0, 1.0);
                    let base_r = bg_top[0] as f32 * top_w * 0.65 + 11.0;
                    let base_g = bg_top[1] as f32 * top_w * 0.65 + 14.0;
                    let base_b = bg_top[2] as f32 * top_w * 0.65 + 19.0;
                    let dst_row = &mut chunk[ly * row_bytes..(ly + 1) * row_bytes];
                    if let Some(b_slice) = bl_raw {
                        let art_w = 0.24 * (1.0 - fy * 0.55);
                        let inv_w = 1.0 - art_w;
                        let src_row = &b_slice[y * row_bytes..(y + 1) * row_bytes];
                        for x in 0..w {
                            let o = x * 4;
                            dst_row[o] = (base_r * inv_w + src_row[o] as f32 * art_w).clamp(0.0, 255.0) as u8;
                            dst_row[o + 1] = (base_g * inv_w + src_row[o + 1] as f32 * art_w).clamp(0.0, 255.0) as u8;
                            dst_row[o + 2] = (base_b * inv_w + src_row[o + 2] as f32 * art_w).clamp(0.0, 255.0) as u8;
                            dst_row[o + 3] = 255;
                        }
                    } else {
                        let rb = base_r.clamp(0.0, 255.0) as u8;
                        let gb = base_g.clamp(0.0, 255.0) as u8;
                        let bb = base_b.clamp(0.0, 255.0) as u8;
                        for x in 0..w {
                            let o = x * 4;
                            dst_row[o] = rb;
                            dst_row[o + 1] = gb;
                            dst_row[o + 2] = bb;
                            dst_row[o + 3] = 255;
                        }
                    }
                }
            });
        }
    });
    bg
}

const VINYL_STORY_CX: i32 = 305;
const VINYL_STORY_CY: i32 = 705;
const VINYL_STORY_R: f32 = 585.0;

const CASSETTE_TAKEUP_CX: i32 = 860;
const CASSETTE_TAKEUP_CY: i32 = 428;
const CASSETTE_SUPPLY_CX: i32 = 196;
const CASSETTE_SUPPLY_CY: i32 = 1014;
const CASSETTE_STORY_R: f32 = 452.0;

/// Returns `(bg_layer, wheel_pair_opt, fg_layer, composite_still)`.
/// - Vinyl: `Some((vinyl_wheel, None))`
/// - Cassette: `Some((takeup_wheel, Some(supply_wheel)))` (supports distinct supply vs take-up reels!)
/// - Poster: `None`
fn build_story_layers(
    req: &SnippetExportRequest,
    art_img: Option<&RgbaImage>,
) -> (RgbaImage, Option<(RgbaImage, Option<RgbaImage>)>, RgbaImage, RgbaImage) {
    let mut bg = paint_adaptive_backdrop(art_img, req.bg_top_rgb);
    let mut fg = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([0, 0, 0, 0]));

    match req.frame_style {
        SnippetFrameStyle::Vinyl => {
            let (cx, cy, r) = (VINYL_STORY_CX as f32, VINYL_STORY_CY as f32, VINYL_STORY_R);
            draw_vinyl_drop_shadow_annular(&mut bg, cx, cy, r);
            let wheel = build_vinyl_wheel_sprite(art_img, r, req.vinyl_full_art, req.accent_rgb);
            draw_tonearm_on_fg(&mut fg, cx, cy, r, req.photorealistic_tonearm);
            draw_player_chrome_and_text(&mut fg, req);

            let mut full = bg.clone();
            let half = wheel.width() as i64 / 2;
            imageops::overlay(&mut full, &wheel, cx as i64 - half, cy as i64 - half);
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg, Some((wheel, None)), fg, full)
        }
        SnippetFrameStyle::Cassette => {
            let reel_r = CASSETTE_STORY_R;
            let takeup_c = (CASSETTE_TAKEUP_CX as f32, CASSETTE_TAKEUP_CY as f32);
            let supply_c = (CASSETTE_SUPPLY_CX as f32, CASSETTE_SUPPLY_CY as f32);
            draw_aa_disc(&mut bg, takeup_c.0 + 8.0, takeup_c.1 + 14.0, reel_r + 6.0, Rgba([0, 0, 0, 125]));
            draw_aa_disc(&mut bg, supply_c.0 + 8.0, supply_c.1 + 14.0, reel_r + 6.0, Rgba([0, 0, 0, 125]));
            let (left_w, right_w) = cassette_spool_radii(req.progress_01);
            let norm_w = |w: f32| {
                ((w - CASSETTE_TAPE_MIN_R) / (CASSETTE_TAPE_MAX_R - CASSETTE_TAPE_MIN_R)).clamp(0.0, 1.0)
            };
            let sup_tape_norm = cassette_shader_tape_radius(norm_w(left_w));
            let tak_tape_norm = cassette_shader_tape_radius(norm_w(right_w));
            let sup_attach_r = if req.cassette_full_art { 0.88 } else { sup_tape_norm } * reel_r;
            let tak_attach_r = if req.cassette_full_art { 0.88 } else { tak_tape_norm } * reel_r;

            let (wh_tak, wh_sup) = if req.photorealistic_tonearm {
                draw_photorealistic_cassette_feeder_on_bg(
                    &mut bg,
                    supply_c,
                    takeup_c,
                    reel_r,
                    sup_attach_r,
                    tak_attach_r,
                    req.cassette_tape_brown,
                );
                (
                    build_cassette_reel_photo_sprite(art_img, reel_r, req.cassette_full_art, tak_tape_norm, 0.22, req.accent_rgb, req.cassette_tape_brown),
                    build_cassette_reel_photo_sprite(art_img, reel_r, req.cassette_full_art, sup_tape_norm, 0.22, req.accent_rgb, req.cassette_tape_brown),
                )
            } else {
                draw_cassette_guides_on_bg(
                    &mut bg,
                    supply_c,
                    takeup_c,
                    reel_r,
                    sup_attach_r,
                    tak_attach_r,
                    req.cassette_tape_brown,
                );
                (
                    build_cassette_reel_simple_sprite(art_img, reel_r, req.cassette_full_art, true, 0.22, req.accent_rgb, req.cassette_tape_brown),
                    build_cassette_reel_simple_sprite(art_img, reel_r, req.cassette_full_art, false, 0.22, req.accent_rgb, req.cassette_tape_brown),
                )
            };
            draw_player_chrome_and_text(&mut fg, req);

            let mut full = bg.clone();
            let half = wh_tak.width() as i64 / 2;
            imageops::overlay(&mut full, &wh_tak, takeup_c.0 as i64 - half, takeup_c.1 as i64 - half);
            imageops::overlay(&mut full, &wh_sup, supply_c.0 as i64 - half, supply_c.1 as i64 - half);
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg, Some((wh_tak, Some(wh_sup))), fg, full)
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
        SnippetFrameStyle::Speaker => {
            let (mut bg_spk, quad_d, cx, cy) = render_speaker_story_base(req, art_img);
            draw_speaker_story_progress_arc(&mut bg_spk, cx, cy, quad_d * 0.5, req.progress_01, req.accent_rgb);
            draw_player_chrome_and_text(&mut fg, req);
            let mut full = bg_spk.clone();
            imageops::overlay(&mut full, &fg, 0, 0);
            (bg_spk, None, fg, full)
        }
    }
}

/// Renders the static 1080x1920 Speaker Story canvas (backdrop, drop shadow,
/// Photorealistic or Simple speaker, circular dust-cap art, and unplayed 280° rim groove)
/// in parallel across CPU cores WITHOUT the active elapsed progress arc or foreground UI chrome.
fn render_speaker_story_base(
    req: &SnippetExportRequest,
    art_img: Option<&RgbaImage>,
) -> (RgbaImage, f32, f32, f32) {
    let mut bg = paint_adaptive_backdrop(art_img, req.bg_top_rgb);
    let (quad_d, cx, cy) = if req.speaker_whole_view {
        (1064.0f32, STORY_WIDTH as f32 * 0.50, 536.0f32)
    } else {
        (1560.0f32, 200.0f32, 580.0f32)
    };
    let half_q = quad_d * 0.5;
    let r_rim = half_q * 0.968;
    let r_cone_out = half_q * 0.714;
    let r_cone_in = half_q * 0.336;
    let r_dc = half_q * 0.319;
    draw_aa_disc(&mut bg, cx, cy + 16.0, r_rim + 10.0, Rgba([0, 0, 0, 140]));

    let cone_tint: [f32; 3] = match req.speaker_color_mode {
        0 => [0.27, 0.28, 0.30],
        2 => req.speaker_custom_color,
        _ => [
            (req.accent_rgb[0] as f32 / 255.0 * 0.74 + 0.14).clamp(0.14, 0.90),
            (req.accent_rgb[1] as f32 / 255.0 * 0.74 + 0.14).clamp(0.14, 0.90),
            (req.accent_rgb[2] as f32 / 255.0 * 0.74 + 0.16).clamp(0.14, 0.92),
        ],
    };

    let photo_loaded = if req.photorealistic_tonearm {
        cached_speaker_photo_master(req.speaker_cone_finish).map(|master| {
            let side = quad_d.round() as u32;
            imageops::resize(master, side, side, imageops::FilterType::Triangle)
        })
    } else {
        None
    };

    let w_usize = STORY_WIDTH as usize;
    let row_bytes = w_usize * 4;
    let n_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);

    if let Some(photo_sp) = photo_loaded {
        let side = photo_sp.width() as i32;
        let ox = (cx - half_q).round() as i32;
        let oy = (cy - half_q).round() as i32;
        let min_y = oy.max(0) as usize;
        let max_y = (oy + side - 1).min(STORY_HEIGHT as i32 - 1) as usize;
        let min_x = ox.max(0) as usize;
        let max_x = (ox + side - 1).min(STORY_WIDTH as i32 - 1) as usize;
        if min_y <= max_y && min_x <= max_x {
            let sp_raw = photo_sp.as_raw();
            let sp_w = photo_sp.width() as usize;
            let span_h = max_y - min_y + 1;
            let rows_per_chunk = (span_h + n_threads - 1) / n_threads;
            let bg_raw: &mut [u8] = bg.as_mut();
            let bg_slice = &mut bg_raw[min_y * row_bytes..(max_y + 1) * row_bytes];
            let color_mode = req.speaker_color_mode;
            let finish = req.speaker_cone_finish;

            std::thread::scope(|scope| {
                for (ci, chunk) in bg_slice.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
                    let y0 = min_y + ci * rows_per_chunk;
                    scope.spawn(move || {
                        let n_rows = chunk.len() / row_bytes;
                        for ly in 0..n_rows {
                            let py = y0 + ly;
                            let sy = (py as i32 - oy) as usize;
                            let dy_px = sy as f32 - half_q;
                            let dst_row = &mut chunk[ly * row_bytes..(ly + 1) * row_bytes];
                            let src_row_off = sy * sp_w * 4;
                            for px in min_x..=max_x {
                                let sx = (px as i32 - ox) as usize;
                                let so = src_row_off + sx * 4;
                                let sa = sp_raw[so + 3];
                                if sa == 0 { continue; }
                                let mut pr = sp_raw[so];
                                let mut pg = sp_raw[so + 1];
                                let mut pb = sp_raw[so + 2];
                                if color_mode != 0 {
                                    let dx_px = sx as f32 - half_q;
                                    let r_px = dx_px.hypot(dy_px);
                                    if r_px > r_cone_in && r_px < r_cone_out {
                                        let lum = (0.299 * pr as f32 + 0.587 * pg as f32 + 0.114 * pb as f32) / 255.0;
                                        let c_in = ((r_px - r_cone_in) / 14.0).clamp(0.0, 1.0);
                                        let c_out = ((r_cone_out - r_px) / 14.0).clamp(0.0, 1.0);
                                        let w = c_in * c_out * 0.86;
                                        let apply = |orig_u8: u8, t_c: f32| -> u8 {
                                            let raw_t = if finish == 2 {
                                                (lum / 0.54) * (t_c * 0.44 + 0.45)
                                            } else {
                                                (lum / 0.28) * t_c * 0.74
                                            };
                                            let soft_t = raw_t / (1.0 + (raw_t - 0.82).max(0.0) * 1.4);
                                            let orig = orig_u8 as f32 / 255.0;
                                            ((orig * (1.0 - w) + soft_t.clamp(0.0, 1.0) * w) * 255.0).round().clamp(0.0, 255.0) as u8
                                        };
                                        pr = apply(pr, cone_tint[0]);
                                        pg = apply(pg, cone_tint[1]);
                                        pb = apply(pb, cone_tint[2]);
                                    }
                                }
                                let doff = px * 4;
                                if sa == 255 {
                                    dst_row[doff] = pr;
                                    dst_row[doff + 1] = pg;
                                    dst_row[doff + 2] = pb;
                                    dst_row[doff + 3] = 255;
                                } else {
                                    let a = sa as u32;
                                    let ia = 255 - a;
                                    dst_row[doff] = ((pr as u32 * a + dst_row[doff] as u32 * ia) / 255) as u8;
                                    dst_row[doff + 1] = ((pg as u32 * a + dst_row[doff + 1] as u32 * ia) / 255) as u8;
                                    dst_row[doff + 2] = ((pb as u32 * a + dst_row[doff + 2] as u32 * ia) / 255) as u8;
                                    dst_row[doff + 3] = 255;
                                }
                            }
                        }
                    });
                }
            });
        }
    } else {
        // Android-faithful Simple Speaker pixel shader parallelized across CPU cores.
        let min_x = ((cx - half_q).floor() as i32).max(0) as usize;
        let max_x = ((cx + half_q).ceil() as i32).min(STORY_WIDTH as i32 - 1) as usize;
        let min_y = ((cy - half_q).floor() as i32).max(0) as usize;
        let max_y = ((cy + half_q).ceil() as i32).min(STORY_HEIGHT as i32 - 1) as usize;
        let (rn_rim, rn_ring_in, rn_lock, rn_cone_out, rn_dc) = (0.968f32, 0.900f32, 0.876f32, 0.714f32, 0.319f32);
        let base_c = if req.speaker_color_mode == 0 { [0.30f32, 0.31, 0.33] } else { cone_tint };
        let screws: [(f32, f32, f32, f32); 8] = std::array::from_fn(|k| {
            let sa = (22.5 + k as f32 * 45.0).to_radians();
            (sa.cos() * 0.934, sa.sin() * 0.934, (sa + 0.4).cos(), (sa + 0.4).sin())
        });
        let finish = req.speaker_cone_finish;
        let color_mode = req.speaker_color_mode;
        let span_h = max_y.saturating_sub(min_y) + 1;
        let rows_per_chunk = (span_h + n_threads - 1) / n_threads;
        let bg_raw: &mut [u8] = bg.as_mut();
        if min_y <= max_y && min_x <= max_x {
        let bg_slice = &mut bg_raw[min_y * row_bytes..(max_y + 1) * row_bytes];

        std::thread::scope(|scope| {
            for (ci, chunk) in bg_slice.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
                let y0 = min_y + ci * rows_per_chunk;
                scope.spawn(move || {
                    let smooth = |e0: f32, e1: f32, v: f32| -> f32 {
                        let t = ((v - e0) / (e1 - e0)).clamp(0.0, 1.0);
                        t * t * (3.0 - 2.0 * t)
                    };
                    let n_rows = chunk.len() / row_bytes;
                    for ly in 0..n_rows {
                        let py = y0 + ly;
                        let uy = (py as f32 + 0.5 - cy) / half_q;
                        let dst_row = &mut chunk[ly * row_bytes..(ly + 1) * row_bytes];
                        for px in min_x..=max_x {
                            let ux = (px as f32 + 0.5 - cx) / half_q;
                            let r = ux.hypot(uy);
                            if r > rn_rim + 0.008 { continue; }
                            let alpha_f = ((rn_rim + 0.004 - r) * half_q).clamp(0.0, 1.0);
                            if alpha_f <= 0.001 { continue; }
                            let ang = uy.atan2(ux);
                            let key = 0.72 + 0.28 * (ang + 2.18).cos();
                            let mut col = [0.0f32; 3];

                            if r >= rn_ring_in {
                                let tf = ((r - rn_ring_in) / (rn_rim - rn_ring_in)).clamp(0.0, 1.0);
                                let prof = if tf < 0.12 {
                                    0.42 + (tf / 0.12) * 0.50
                                } else if tf < 0.78 {
                                    0.90 + 0.12 * (((tf - 0.12) / 0.66) * std::f32::consts::PI).sin()
                                } else {
                                    1.06 - ((tf - 0.78) / 0.22) * 0.50
                                };
                                let mul = prof * (0.76 + 0.30 * (ang + 2.18).cos());
                                let hi = (-((r - (rn_rim - 0.011)) / 0.0045).powi(2)).exp() * 0.11 * key
                                       + (-((r - (rn_ring_in + 0.007)) / 0.0045).powi(2)).exp() * 0.07 * key;
                                col = [0.155 * mul + hi, 0.158 * mul + hi, 0.178 * mul + hi];
                            } else if r >= rn_lock {
                                let tg = ((r - 0.886).abs() / 0.014).clamp(0.0, 1.0);
                                let m = 0.75 + 0.55 * tg;
                                col = [0.032 * m, 0.034 * m, 0.044 * m];
                            } else if r >= rn_cone_out {
                                let ts = ((r - rn_cone_out) / (rn_lock - rn_cone_out)).clamp(0.0, 1.0);
                                let tor = (1.0 - (ts * 2.0 - 1.0).powi(2)).max(0.0).sqrt();
                                let sp = (ang + 2.12).cos().max(0.0).powf(3.2) * tor.powi(4) * 0.20
                                       + (ang - 0.92).cos().max(0.0).powf(4.0) * tor.powi(5) * 0.09;
                                let ao = (0.24 + 0.76 * (ts * std::f32::consts::PI).sin()) * (0.70 + 0.48 * tor * key);
                                let crev = (-((r - (rn_cone_out + 0.004)) / 0.007).powi(2)).exp()
                                         + (-((r - (rn_lock - 0.004)) / 0.007).powi(2)).exp();
                                let cm = 1.0 - (crev * 0.65).clamp(0.0, 0.82);
                                col = [(0.095 * ao + sp) * cm, (0.097 * ao + sp) * cm, (0.112 * ao + sp) * cm];
                            } else if r >= rn_dc {
                                let ct = ((r - rn_dc) / (rn_cone_out - rn_dc)).clamp(0.0, 1.0);
                                let dish = (0.62 + 0.46 * ct.powf(0.72)) * (1.0 - 0.22 * (ang + 2.18).cos() * ct);
                                let ao = (1.0 - 0.50 * (-((r - rn_dc) / 0.020).powi(2)).exp())
                                       * (1.0 - 0.44 * (-((r - rn_cone_out) / 0.020).powi(2)).exp());
                                if finish == 0 {
                                    let rb = 0.5 + 0.5 * (r * 255.0).sin();
                                    let gr = ((ux * 240.0 * 12.9898 + uy * 240.0 * 78.233).sin() * 43758.5453).fract() - 0.5;
                                    let fac = (0.85 + 0.16 * rb + 0.035 * gr) * dish * 0.88 * ao;
                                    col = [base_c[0] * fac, base_c[1] * fac, base_c[2] * fac];
                                } else if finish == 1 {
                                    let wu = (ux + uy) / 0.036;
                                    let wv = (ux - uy) / 0.036;
                                    let par = (wu * std::f32::consts::PI).sin() * (wv * std::f32::consts::PI).sin();
                                    let wr = if par > 0.0 {
                                        0.58 + 0.50 * (0.5 + 0.5 * (wu * std::f32::consts::TAU).cos()).powf(0.72)
                                    } else {
                                        0.48 + 0.44 * (0.5 + 0.5 * (wv * std::f32::consts::TAU).cos()).powf(0.72)
                                    };
                                    let fu = wu.rem_euclid(1.0);
                                    let fv = wv.rem_euclid(1.0);
                                    let sg = smooth(0.0, 0.14, fu.min(1.0 - fu)) * smooth(0.0, 0.14, fv.min(1.0 - fv));
                                    let an = 0.88 + 0.18 * (ang * 2.0 - 0.52).cos().abs().powi(2);
                                    let fac = (0.42 + 0.66 * (wr * (0.64 + 0.36 * sg))) * dish * an * 0.90 * ao;
                                    col = [base_c[0] * fac, base_c[1] * fac, base_c[2] * fac];
                                } else {
                                    let spun = 0.92 + 0.07 * (r * 410.0).sin() + 0.025 * (r * 145.0).sin();
                                    let bow = (ang * 2.0 + 0.56).cos().abs().powf(2.8) * 0.52
                                            + (ang - 2.35).cos().abs().powf(2.2) * 0.14;
                                    let mt = if color_mode == 0 {
                                        [0.64f32, 0.65, 0.68]
                                    } else {
                                        [base_c[0] * 0.48 + 0.76 * 0.52, base_c[1] * 0.48 + 0.77 * 0.52, base_c[2] * 0.48 + 0.80 * 0.52]
                                    };
                                    let m = spun * (0.52 * dish + 0.74 * bow);
                                    col = [(mt[0] * m + bow * 0.12) * ao, (mt[1] * m + bow * 0.12) * ao, (mt[2] * m + bow * 0.12) * ao];
                                }
                            } else {
                                col = [0.09, 0.095, 0.115];
                            }

                            if r > rn_ring_in - 0.01 {
                                for &(spx, spy, cs, sn) in &screws {
                                    let dvx = ux - spx;
                                    let dvy = uy - spy;
                                    let sd = dvx.hypot(dvy);
                                    if sd < 0.036 {
                                        let rdx = dvx * cs + dvy * sn;
                                        let rdy = -dvx * sn + dvy * cs;
                                        let hm = 1.0 - smooth(0.021, 0.027, sd);
                                        let rm = 1.0 - smooth(0.027, 0.035, sd);
                                        let sp_s = (-(((dvx + 0.006) / 0.013).powi(2) + ((dvy + 0.006) / 0.013).powi(2))).exp() * 0.34;
                                        let sl = ((1.0 - smooth(0.0026, 0.0046, rdy.abs())) * (1.0 - smooth(0.013, 0.017, rdx.abs())))
                                            .max((1.0 - smooth(0.0026, 0.0046, rdx.abs())) * (1.0 - smooth(0.013, 0.017, rdy.abs())));
                                        let s_mul = 1.0 - sl * 0.84;
                                        let hc = [(0.46 + sp_s) * s_mul, (0.48 + sp_s) * s_mul, (0.52 + sp_s) * s_mul];
                                        let sc = [
                                            0.04 * (1.0 - hm) + hc[0] * hm,
                                            0.04 * (1.0 - hm) + hc[1] * hm,
                                            0.055 * (1.0 - hm) + hc[2] * hm,
                                        ];
                                        for ch in 0..3 {
                                            col[ch] = col[ch] * (1.0 - rm) + sc[ch] * rm;
                                        }
                                    }
                                }
                            }
                            let doff = px * 4;
                            let pr = (col[0].clamp(0.0, 1.0) * 255.0).round() as u32;
                            let pg = (col[1].clamp(0.0, 1.0) * 255.0).round() as u32;
                            let pb = (col[2].clamp(0.0, 1.0) * 255.0).round() as u32;
                            let a = (alpha_f * 255.0).round() as u32;
                            if a >= 255 {
                                dst_row[doff] = pr as u8;
                                dst_row[doff + 1] = pg as u8;
                                dst_row[doff + 2] = pb as u8;
                                dst_row[doff + 3] = 255;
                            } else {
                                let ia = 255 - a;
                                dst_row[doff] = ((pr * a + dst_row[doff] as u32 * ia) / 255) as u8;
                                dst_row[doff + 1] = ((pg * a + dst_row[doff + 1] as u32 * ia) / 255) as u8;
                                dst_row[doff + 2] = ((pb * a + dst_row[doff + 2] as u32 * ia) / 255) as u8;
                                dst_row[doff + 3] = 255;
                            }
                        }
                    }
                });
            }
        });
        }
    }

    // Circular album art dust cap (clipped cleanly to circle r_dc).
    if let Some(src) = art_img {
        let d = (r_dc * 2.0).ceil().max(4.0) as u32;
        let cap = imageops::resize(src, d, d, imageops::FilterType::Triangle);
        let ox = (cx - r_dc).round() as i32;
        let oy = (cy - r_dc).round() as i32;
        for sy in 0..d {
            let py = oy + sy as i32;
            if py < 0 || py >= STORY_HEIGHT as i32 { continue; }
            for sx in 0..d {
                let px = ox + sx as i32;
                if px < 0 || px >= STORY_WIDTH as i32 { continue; }
                let dist = (sx as f32 + 0.5 - r_dc).hypot(sy as f32 + 0.5 - r_dc);
                let cov = (r_dc - dist + 0.7).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let mut p = *cap.get_pixel(sx, sy);
                    p[3] = (p[3] as f32 * cov).round() as u8;
                    blend_px(&mut bg, px, py, p);
                }
            }
        }
    } else {
        draw_aa_disc(&mut bg, cx, cy, r_dc, Rgba([24, 25, 30, 255]));
    }
    draw_aa_ring(&mut bg, cx, cy, r_dc, 5.0, Rgba([16, 17, 22, 255]));

    // Subtle rim-blended unplayed 280° circular track groove (analytical ring raster, <1 ms).
    let r_arc = half_q * 0.8857;
    let unplayed_col = Rgba([
        ((req.accent_rgb[0] as u16 + 150) / 2).min(255) as u8,
        ((req.accent_rgb[1] as u16 + 150) / 2).min(255) as u8,
        ((req.accent_rgb[2] as u16 + 160) / 2).min(255) as u8,
        56,
    ]);
    let amin_x = ((cx - r_arc - 6.0).floor() as i32).max(0);
    let amax_x = ((cx + r_arc + 6.0).ceil() as i32).min(STORY_WIDTH as i32 - 1);
    let amin_y = ((cy - r_arc - 6.0).floor() as i32).max(0);
    let amax_y = ((cy + r_arc + 6.0).ceil() as i32).min(STORY_HEIGHT as i32 - 1);
    for py in amin_y..=amax_y {
        let dy = py as f32 + 0.5 - cy;
        for px in amin_x..=amax_x {
            let dx = px as f32 + 0.5 - cx;
            let d_rad = (dx.hypot(dy) - r_arc).abs();
            if d_rad > 4.2 { continue; }
            let mut deg_cw = dy.atan2(dx).to_degrees();
            if deg_cw < 90.0 { deg_cw += 360.0; }
            if !(130.0..=410.0).contains(&deg_cw) { continue; }
            let bg_cov = (4.0 - d_rad).clamp(0.0, 1.0);
            if bg_cov > 0.0 {
                blend_px(&mut bg, px, py, Rgba([8, 10, 14, (108.0 * bg_cov) as u8]));
            }
            let fg_cov = (2.6 - d_rad).clamp(0.0, 1.0);
            if fg_cov > 0.0 {
                blend_px(&mut bg, px, py, Rgba([unplayed_col[0], unplayed_col[1], unplayed_col[2], (unplayed_col[3] as f32 * fg_cov) as u8]));
            }
        }
    }

    (bg, quad_d, cx, cy)
}

/// Draws the track-adaptive elapsed outer-ring arc and leading white scrubber bead at `progress_01`
/// (used by static preview / still fallback).
fn draw_speaker_story_progress_arc(
    canvas: &mut RgbaImage,
    cx: f32,
    cy: f32,
    half_q: f32,
    progress_01: f32,
    accent_rgb: [u8; 3],
) {
    let r_arc = half_q * 0.8857;
    let p_clamped = progress_01.clamp(0.0, 1.0);
    let end_deg = 130.0 + p_clamped * 280.0;
    let (ac_r, ac_g, ac_b) = (accent_rgb[0], accent_rgb[1], accent_rgb[2]);
    if p_clamped > 0.004 {
        let halo_col = Rgba([
            ((ac_r as u16 * 82 + 46 * 18) / 100).min(255) as u8,
            ((ac_g as u16 * 82 + 46 * 18) / 100).min(255) as u8,
            ((ac_b as u16 * 82 + 54 * 18) / 100).min(255) as u8,
            92,
        ]);
        let core_col = Rgba([
            (ac_r as u16 * 65 / 100 + 92).min(255) as u8,
            (ac_g as u16 * 65 / 100 + 92).min(255) as u8,
            (ac_b as u16 * 65 / 100 + 92).min(255) as u8,
            215,
        ]);
        let amin_x = ((cx - r_arc - 8.0).floor() as i32).max(0);
        let amax_x = ((cx + r_arc + 8.0).ceil() as i32).min(STORY_WIDTH as i32 - 1);
        let amin_y = ((cy - r_arc - 8.0).floor() as i32).max(0);
        let amax_y = ((cy + r_arc + 8.0).ceil() as i32).min(STORY_HEIGHT as i32 - 1);
        for py in amin_y..=amax_y {
            let dy = py as f32 + 0.5 - cy;
            for px in amin_x..=amax_x {
                let dx = px as f32 + 0.5 - cx;
                let d_rad = (dx.hypot(dy) - r_arc).abs();
                if d_rad > 6.8 { continue; }
                let mut deg_cw = dy.atan2(dx).to_degrees();
                if deg_cw < 90.0 { deg_cw += 360.0; }
                if deg_cw < 130.0 || deg_cw > end_deg { continue; }
                let h_cov = (6.5 - d_rad).clamp(0.0, 1.0);
                if h_cov > 0.0 {
                    blend_px(canvas, px, py, Rgba([halo_col[0], halo_col[1], halo_col[2], (halo_col[3] as f32 * h_cov) as u8]));
                }
                let c_cov = (3.0 - d_rad).clamp(0.0, 1.0);
                if c_cov > 0.0 {
                    blend_px(canvas, px, py, Rgba([core_col[0], core_col[1], core_col[2], (core_col[3] as f32 * c_cov) as u8]));
                }
            }
        }
    }
    let ea = end_deg.to_radians();
    let (bx, by) = (cx + ea.cos() * r_arc, cy + ea.sin() * r_arc);
    let br = (half_q * 0.028).max(12.0);
    draw_aa_disc(canvas, bx, by + 2.5, br * 1.15, Rgba([0, 0, 0, 145]));
    draw_aa_disc(canvas, bx, by, br, Rgba([248, 246, 255, 255]));
    draw_aa_ring(canvas, bx, by, br, 2.5, Rgba([ac_r, ac_g, ac_b, 200]));
}

#[inline(always)]
fn rgb_to_y_u8(r: i32, g: i32, b: i32) -> u8 {
    (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(16, 235) as u8
}

#[inline(always)]
fn rgb_to_uv_u8(r: i32, g: i32, b: i32) -> (u8, u8) {
    let u = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
    let v = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
    (u, v)
}

#[derive(Clone, Copy)]
struct ArcYPx {
    off: usize,
    deg_cw: f32,
    y: u8,
}

#[derive(Clone, Copy)]
struct ArcUvPx {
    off: usize,
    deg_cw: f32,
    u: u8,
    v: u8,
}

#[derive(Clone, Copy)]
struct SparseFgPx {
    x: usize,
    y: usize,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

#[derive(Clone, Copy)]
struct SpeakerFrameAnimState {
    bass_env: f32,
    boom_p: f32,
    boom_s: f32,
    progress_t: f32,
}

const RADIAL_LUT_LEN: usize = 1024;
const MAX_FLEX_RNORM: f32 = 0.912;

/// High-speed multi-threaded 30 FPS animated Speaker Story exporter:
/// - Reuses cached `BeatTrackProfile` (or analyzes audio concurrently with static base setup)
/// - Precomputes 1D radial LUTs (zero `exp()`/`sqrt()`/`div` in inner pixel loop)
/// - Precomputes sorted 280° `arc_y_lut` + `arc_uv_lut` (eliminates per-frame AA segment drawing)
/// - Renders 2x2 speaker blocks directly into planar YUV420p (2.67x less pipe I/O, zero FFmpeg swscale)
/// - Overlaps multi-core batch rendering with FFmpeg H.264 encoding (GPU HW encoder with superfast x264 fallback)
#[allow(clippy::too_many_arguments)]
fn export_animated_speaker_story_mp4(
    req: &SnippetExportRequest,
    art_img: Option<&RgbaImage>,
    audio_in: &Path,
    clamped_start: f64,
    dur: u32,
    start_arg: &str,
    dur_arg: &str,
    af_filter: &str,
    out_path: &Path,
) -> bool {
    // 1. Build static layers + beat profile + encoder probe concurrently!
    let (speaker_rest_bg, quad_d, cx, cy, fg, beat_profile, enc_kind) = std::thread::scope(|scope| {
        let h_beat = scope.spawn(|| {
            if let Some(ref bp) = req.beat_profile {
                Some(bp.clone())
            } else if audio_in.is_file() {
                crate::audio::beat_tracker::analyze_track_beats(req.track.id.clone(), audio_in)
            } else {
                None
            }
        });
        let h_fg = scope.spawn(|| {
            let mut fg_img = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([0, 0, 0, 0]));
            draw_player_chrome_and_text(&mut fg_img, req);
            fg_img
        });
        let h_enc = scope.spawn(probe_best_video_encoder);

        let (rest_bg, qd, cx_, cy_) = render_speaker_story_base(req, art_img);
        let fg_img = h_fg.join().unwrap_or_else(|_| RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([0, 0, 0, 0])));
        let bp = h_beat.join().ok().flatten();
        let ek = h_enc.join().unwrap_or(VideoEncoderKind::Libx264);
        (rest_bg, qd, cx_, cy_, fg_img, bp, ek)
    });

    let mut base_frame = speaker_rest_bg.clone();
    imageops::overlay(&mut base_frame, &fg, 0, 0);

    let w_usize = STORY_WIDTH as usize;
    let h_usize = STORY_HEIGHT as usize;
    let y_plane_len = w_usize * h_usize;
    let uv_plane_len = (w_usize / 2) * (h_usize / 2);
    let yuv_frame_len = y_plane_len + uv_plane_len * 2;
    let half_q = quad_d * 0.5;

    // 2. Pack contiguous 3-byte RGB buffers (`rest_rgb`, `base_rgb`) and precompute `base_yuv` in parallel!
    let mut rest_rgb = vec![0u8; w_usize * h_usize * 3];
    let mut base_rgb = vec![0u8; w_usize * h_usize * 3];
    let mut base_yuv = vec![0u8; yuv_frame_len];
    let rest_raw = speaker_rest_bg.as_raw();
    let base_raw = base_frame.as_raw();

    {
        let (y_pl, uv_pl) = base_yuv.split_at_mut(y_plane_len);
        let (u_pl, v_pl) = uv_pl.split_at_mut(uv_plane_len);
        let n_t = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
        let pair_rows = h_usize / 2;
        let pairs_per_chunk = (pair_rows + n_t - 1) / n_t;

        std::thread::scope(|scope| {
            let y_chunks = y_pl.chunks_mut(pairs_per_chunk * 2 * w_usize);
            let u_chunks = u_pl.chunks_mut(pairs_per_chunk * (w_usize / 2));
            let v_chunks = v_pl.chunks_mut(pairs_per_chunk * (w_usize / 2));
            let rest_chunks = rest_rgb.chunks_mut(pairs_per_chunk * 2 * w_usize * 3);
            let base_chunks = base_rgb.chunks_mut(pairs_per_chunk * 2 * w_usize * 3);

            for (ci, ((((yc, uc), vc), rc), bc)) in y_chunks
                .zip(u_chunks)
                .zip(v_chunks)
                .zip(rest_chunks)
                .zip(base_chunks)
                .enumerate()
            {
                let y0_pair = ci * pairs_per_chunk;
                scope.spawn(move || {
                    let n_pairs = uc.len() / (w_usize / 2);
                    for lp in 0..n_pairs {
                        let py0 = (y0_pair + lp) * 2;
                        let py1 = py0 + 1;
                        let r0_off = py0 * w_usize * 4;
                        let r1_off = py1 * w_usize * 4;
                        let y0_dst = lp * 2 * w_usize;
                        let y1_dst = y0_dst + w_usize;
                        let uv_dst = lp * (w_usize / 2);
                        let rgb0_dst = lp * 2 * w_usize * 3;
                        let rgb1_dst = rgb0_dst + w_usize * 3;
                        for hx in 0..(w_usize / 2) {
                            let px0 = hx * 2;
                            let px1 = px0 + 1;
                            let o00 = r0_off + px0 * 4;
                            let o10 = r0_off + px1 * 4;
                            let o01 = r1_off + px0 * 4;
                            let o11 = r1_off + px1 * 4;

                            let d00 = rgb0_dst + px0 * 3;
                            let d10 = rgb0_dst + px1 * 3;
                            let d01 = rgb1_dst + px0 * 3;
                            let d11 = rgb1_dst + px1 * 3;

                            rc[d00..d00 + 3].copy_from_slice(&rest_raw[o00..o00 + 3]);
                            rc[d10..d10 + 3].copy_from_slice(&rest_raw[o10..o10 + 3]);
                            rc[d01..d01 + 3].copy_from_slice(&rest_raw[o01..o01 + 3]);
                            rc[d11..d11 + 3].copy_from_slice(&rest_raw[o11..o11 + 3]);

                            let (r00, g00, b00) = (base_raw[o00] as i32, base_raw[o00 + 1] as i32, base_raw[o00 + 2] as i32);
                            let (r10, g10, b10) = (base_raw[o10] as i32, base_raw[o10 + 1] as i32, base_raw[o10 + 2] as i32);
                            let (r01, g01, b01) = (base_raw[o01] as i32, base_raw[o01 + 1] as i32, base_raw[o01 + 2] as i32);
                            let (r11, g11, b11) = (base_raw[o11] as i32, base_raw[o11 + 1] as i32, base_raw[o11 + 2] as i32);

                            bc[d00] = r00 as u8; bc[d00 + 1] = g00 as u8; bc[d00 + 2] = b00 as u8;
                            bc[d10] = r10 as u8; bc[d10 + 1] = g10 as u8; bc[d10 + 2] = b10 as u8;
                            bc[d01] = r01 as u8; bc[d01 + 1] = g01 as u8; bc[d01 + 2] = b01 as u8;
                            bc[d11] = r11 as u8; bc[d11 + 1] = g11 as u8; bc[d11 + 2] = b11 as u8;

                            yc[y0_dst + px0] = rgb_to_y_u8(r00, g00, b00);
                            yc[y0_dst + px1] = rgb_to_y_u8(r10, g10, b10);
                            yc[y1_dst + px0] = rgb_to_y_u8(r01, g01, b01);
                            yc[y1_dst + px1] = rgb_to_y_u8(r11, g11, b11);

                            let (u_v, v_v) = rgb_to_uv_u8(
                                (r00 + r10 + r01 + r11) >> 2,
                                (g00 + g10 + g01 + g11) >> 2,
                                (b00 + b10 + b01 + b11) >> 2,
                            );
                            uc[uv_dst + hx] = u_v;
                            vc[uv_dst + hx] = v_v;
                        }
                    }
                });
            }
        });
    }

    // 3. Build compact 2-byte radial index map (`r_idx_map`), even-aligned 2x2 row spans,
    //    and 1D radial LUTs (`flex_w_lut`, `rclip_lut`).
    let max_r_px = half_q * 0.915;
    let bx0 = ((((cx - max_r_px).floor() as i32).max(0) as usize) & !1).min(w_usize - 2);
    let bx1 = ((((cx + max_r_px).ceil() as i32).min(STORY_WIDTH as i32 - 1) as usize + 2) & !1).min(w_usize);
    let by0 = ((((cy - max_r_px).floor() as i32).max(0) as usize) & !1).min(h_usize - 2);
    let by1 = ((((cy + max_r_px).ceil() as i32).min(STORY_HEIGHT as i32 - 1) as usize + 2) & !1).min(h_usize);
    let bw = bx1 - bx0;
    let bh = by1 - by0;

    let mut r_idx_map = vec![u16::MAX; bw * bh];
    let mut flex_row_spans: Vec<(usize, usize, usize)> = Vec::with_capacity(bh / 2);
    let mut fg_over_flex: Vec<SparseFgPx> = Vec::new();
    let fg_raw = fg.as_raw();
    let r_scale = (RADIAL_LUT_LEN - 1) as f32 / MAX_FLEX_RNORM;

    for py in by0..by1 {
        let dy = py as f32 + 0.5 - cy;
        let row_off = (py - by0) * bw;
        for px in bx0..bx1 {
            let dx = px as f32 + 0.5 - cx;
            let r_norm = dx.hypot(dy) / half_q;
            if r_norm <= MAX_FLEX_RNORM {
                let ri = (r_norm * r_scale).round().clamp(0.0, (RADIAL_LUT_LEN - 1) as f32) as u16;
                r_idx_map[row_off + (px - bx0)] = ri;
                let fo = (py * w_usize + px) * 4;
                let fa = fg_raw[fo + 3];
                if fa > 0 {
                    fg_over_flex.push(SparseFgPx {
                        x: px,
                        y: py,
                        r: fg_raw[fo],
                        g: fg_raw[fo + 1],
                        b: fg_raw[fo + 2],
                        a: fa,
                    });
                }
            }
        }
    }

    for py in (by0..by1).step_by(2) {
        let r0 = (py - by0) * bw;
        let r1 = (py + 1 - by0) * bw;
        let mut x_min = usize::MAX;
        let mut x_max = 0usize;
        for px in (bx0..bx1).step_by(2) {
            let lx = px - bx0;
            if r_idx_map[r0 + lx] != u16::MAX
                || r_idx_map[r0 + lx + 1] != u16::MAX
                || r_idx_map[r1 + lx] != u16::MAX
                || r_idx_map[r1 + lx + 1] != u16::MAX
            {
                if px < x_min { x_min = px; }
                x_max = px + 2;
            }
        }
        if x_min < x_max {
            flex_row_spans.push((py, x_min, x_max));
        }
    }

    let mut flex_w_lut = [0.0f32; RADIAL_LUT_LEN];
    let mut rclip_lut = [0.0f32; RADIAL_LUT_LEN];
    let mut r_norm_lut = [0.0f32; RADIAL_LUT_LEN];
    for i in 0..RADIAL_LUT_LEN {
        let rn = (i as f32 / (RADIAL_LUT_LEN - 1) as f32) * MAX_FLEX_RNORM;
        r_norm_lut[i] = rn;
        let tf = ((0.876 - rn) / (0.876 - 0.714)).clamp(0.0, 1.0);
        flex_w_lut[i] = tf * tf * (3.0 - 2.0 * tf);
        let tc = ((0.912 - rn) / (0.912 - 0.882)).clamp(0.0, 1.0);
        rclip_lut[i] = tc * tc * (3.0 - 2.0 * tc);
    }

    // 4. Precompute sorted 280° glowing elapsed arc (`arc_y_lut`, `arc_uv_lut`, `arc_full_rgb`) ONCE!
    let r_arc = half_q * 0.8857;
    let (ac_r, ac_g, ac_b) = (req.accent_rgb[0], req.accent_rgb[1], req.accent_rgb[2]);
    let halo_col = [
        ((ac_r as u16 * 82 + 46 * 18) / 100).min(255) as f32,
        ((ac_g as u16 * 82 + 46 * 18) / 100).min(255) as f32,
        ((ac_b as u16 * 82 + 54 * 18) / 100).min(255) as f32,
    ];
    let core_col = [
        (ac_r as u16 * 65 / 100 + 92).min(255) as f32,
        (ac_g as u16 * 65 / 100 + 92).min(255) as f32,
        (ac_b as u16 * 65 / 100 + 92).min(255) as f32,
    ];

    let mut arc_full_rgb = base_rgb.clone();
    let mut arc_y_lut: Vec<ArcYPx> = Vec::with_capacity(48_000);
    let mut arc_uv_lut: Vec<ArcUvPx> = Vec::with_capacity(14_000);

    let amin_x = ((((cx - r_arc - 8.0).floor() as i32).max(0) as usize) & !1).min(w_usize - 2);
    let amax_x = ((((cx + r_arc + 8.0).ceil() as i32).min(STORY_WIDTH as i32 - 1) as usize + 2) & !1).min(w_usize);
    let amin_y = ((((cy - r_arc - 8.0).floor() as i32).max(0) as usize) & !1).min(h_usize - 2);
    let amax_y = ((((cy + r_arc + 8.0).ceil() as i32).min(STORY_HEIGHT as i32 - 1) as usize + 2) & !1).min(h_usize);

    for py in amin_y..amax_y {
        let dy = py as f32 + 0.5 - cy;
        for px in amin_x..amax_x {
            let dx = px as f32 + 0.5 - cx;
            let d_rad = (dx.hypot(dy) - r_arc).abs();
            if d_rad > 6.8 { continue; }
            let mut deg_cw = dy.atan2(dx).to_degrees();
            if deg_cw < 90.0 { deg_cw += 360.0; }
            if !(130.0..=410.0).contains(&deg_cw) { continue; }
            let o = (py * w_usize + px) * 3;
            let mut rf = base_rgb[o] as f32;
            let mut gf = base_rgb[o + 1] as f32;
            let mut bf = base_rgb[o + 2] as f32;
            let h_cov = (6.5 - d_rad).clamp(0.0, 1.0);
            if h_cov > 0.0 {
                let ha = (92.0 / 255.0) * h_cov;
                rf = rf * (1.0 - ha) + halo_col[0] * ha;
                gf = gf * (1.0 - ha) + halo_col[1] * ha;
                bf = bf * (1.0 - ha) + halo_col[2] * ha;
            }
            let c_cov = (3.0 - d_rad).clamp(0.0, 1.0);
            if c_cov > 0.0 {
                let ca = (215.0 / 255.0) * c_cov;
                rf = rf * (1.0 - ca) + core_col[0] * ca;
                gf = gf * (1.0 - ca) + core_col[1] * ca;
                bf = bf * (1.0 - ca) + core_col[2] * ca;
            }
            let ri = rf.round().clamp(0.0, 255.0) as u8;
            let gi = gf.round().clamp(0.0, 255.0) as u8;
            let bi = bf.round().clamp(0.0, 255.0) as u8;
            arc_full_rgb[o] = ri;
            arc_full_rgb[o + 1] = gi;
            arc_full_rgb[o + 2] = bi;
            arc_y_lut.push(ArcYPx {
                off: py * w_usize + px,
                deg_cw,
                y: rgb_to_y_u8(ri as i32, gi as i32, bi as i32),
            });
        }
    }
    for py in (amin_y..amax_y).step_by(2) {
        let dy = py as f32 + 1.0 - cy;
        for px in (amin_x..amax_x).step_by(2) {
            let dx = px as f32 + 1.0 - cx;
            let d_rad = (dx.hypot(dy) - r_arc).abs();
            if d_rad > 7.8 { continue; }
            let mut deg_cw = dy.atan2(dx).to_degrees();
            if deg_cw < 90.0 { deg_cw += 360.0; }
            if !(130.0..=410.0).contains(&deg_cw) { continue; }
            let o00 = (py * w_usize + px) * 3;
            let o10 = o00 + 3;
            let o01 = ((py + 1) * w_usize + px) * 3;
            let o11 = o01 + 3;
            let avg_r = (arc_full_rgb[o00] as i32 + arc_full_rgb[o10] as i32 + arc_full_rgb[o01] as i32 + arc_full_rgb[o11] as i32) >> 2;
            let avg_g = (arc_full_rgb[o00 + 1] as i32 + arc_full_rgb[o10 + 1] as i32 + arc_full_rgb[o01 + 1] as i32 + arc_full_rgb[o11 + 1] as i32) >> 2;
            let avg_b = (arc_full_rgb[o00 + 2] as i32 + arc_full_rgb[o10 + 2] as i32 + arc_full_rgb[o01 + 2] as i32 + arc_full_rgb[o11 + 2] as i32) >> 2;
            let (u, v) = rgb_to_uv_u8(avg_r, avg_g, avg_b);
            arc_uv_lut.push(ArcUvPx {
                off: (py / 2) * (w_usize / 2) + (px / 2),
                deg_cw,
                u,
                v,
            });
        }
    }
    arc_y_lut.sort_unstable_by(|a, b| a.deg_cw.total_cmp(&b.deg_cw));
    arc_uv_lut.sort_unstable_by(|a, b| a.deg_cw.total_cmp(&b.deg_cw));

    // 5. Precompute per-frame animation states (tiny 10 KB Vec) so every frame renders independently!
    let fps = 30u32;
    let total_frames = (dur * fps) as usize;
    let dt = 1.0_f32 / fps as f32;
    let mut frame_states: Vec<SpeakerFrameAnimState> = Vec::with_capacity(total_frames);
    let mut bass_env = 0.0_f32;
    for f_idx in 0..total_frames {
        let t_clip = f_idx as f32 * dt;
        let pos_secs = clamped_start as f32 + t_clip;
        let (boom_p, boom_s) = if let Some(ref bt) = beat_profile {
            let raw_bass = bt.sample_bass(pos_secs);
            let shaped_bass = if raw_bass < 0.07 {
                0.0
            } else {
                ((raw_bass - 0.07) / 0.93).powf(1.25).clamp(0.0, 1.0)
            };
            let beat_info = bt.recent_beat_age(pos_secs).or_else(|| {
                let p = (60.0 / bt.bpm.clamp(70.0, 172.0)).clamp(0.35, 0.85);
                Some((pos_secs % p, p))
            });
            if let Some((age, period)) = beat_info {
                let wave_dur = (period * 0.82).clamp(0.28, 0.56);
                let kick_attack = if age < 0.055 {
                    (age / 0.055).powf(0.6)
                } else {
                    (-((age - 0.055) / (period * 0.42).max(0.14)) * 2.8).exp()
                };
                let target_exc = (shaped_bass * 0.65 + kick_attack * (0.35 + 0.35 * shaped_bass)).clamp(0.0, 1.0);
                let rate = if target_exc > bass_env { 30.0 } else { 12.0 };
                bass_env += (target_exc - bass_env) * (dt * rate).min(1.0);
                if age <= wave_dur {
                    let wp = (age / wave_dur).clamp(0.0, 1.0);
                    let fade_in = (wp / 0.10).min(1.0);
                    let fade_out = (1.0 - ((wp - 0.24) / 0.76).max(0.0)).powf(1.35);
                    (wp, (fade_in * fade_out * (0.55 + 0.45 * shaped_bass)).clamp(0.0, 1.0))
                } else {
                    (-1.0_f32, 0.0_f32)
                }
            } else {
                let rate = if shaped_bass > bass_env { 24.0 } else { 10.0 };
                bass_env += (shaped_bass * 0.75 - bass_env) * (dt * rate).min(1.0);
                (-1.0_f32, 0.0_f32)
            }
        } else {
            let period = 0.50_f32;
            let beat_t = (t_clip % period) / period;
            let target = if beat_t < 0.20 {
                (beat_t / 0.20).powf(0.65)
            } else if beat_t < 0.76 {
                (-((beat_t - 0.20) / 0.56) * 2.8).exp()
            } else {
                0.0
            };
            let rate = if target > bass_env { 22.0 } else { 10.0 };
            bass_env += (target * 0.78 - bass_env) * (dt * rate).min(1.0);
            if beat_t <= 0.80 {
                let wp = (beat_t / 0.80).clamp(0.0, 1.0);
                let fade_in = (wp / 0.10).min(1.0);
                let fade_out = (1.0 - ((wp - 0.24) / 0.76).max(0.0)).powf(1.35);
                (wp, (fade_in * fade_out * 0.65).clamp(0.0, 1.0))
            } else {
                (-1.0_f32, 0.0_f32)
            }
        };
        let progress_t = if req.track.duration_secs > 1.0 {
            (pos_secs / req.track.duration_secs as f32).clamp(0.0, 1.0)
        } else {
            (req.progress_01 + t_clip / 180.0).clamp(0.0, 1.0)
        };
        frame_states.push(SpeakerFrameAnimState { bass_env, boom_p, boom_s, progress_t });
    }

    // Helper closure to render a single frame directly into `yuv_buf` (3.11 MB YUV420p).
    let max_sx = (STORY_WIDTH - 2) as i32;
    let max_sy = (STORY_HEIGHT - 2) as i32;
    let accent_rgb = req.accent_rgb;

    let render_one_frame = |st: SpeakerFrameAnimState, yuv_buf: &mut [u8]| {
        yuv_buf.copy_from_slice(&base_yuv);
        let (y_plane, uv_planes) = yuv_buf.split_at_mut(y_plane_len);
        let (u_plane, v_plane) = uv_planes.split_at_mut(uv_plane_len);

        // Compute per-frame 1D radial LUTs (only 1024 entries = <4 microseconds!).
        let mut inv_sc_lut = [1.0f32; RADIAL_LUT_LEN];
        let mut lift_q8_lut = [256i32; RADIAL_LUT_LEN];
        let mut boom_q8_lut = [0i32; RADIAL_LUT_LEN];
        let exc_pos = st.bass_env.max(0.0);
        let boom_active = (0.0..=1.0).contains(&st.boom_p) && st.boom_s > 0.002;
        let (wr, inv_sig_core, inv_sig_halo) = if boom_active {
            let ease = 1.0 - (1.0 - st.boom_p).powf(1.65);
            let wr = 0.319 * 0.98 + ease * (0.876 * 1.01 - 0.319 * 0.98);
            let sig = 0.021 + ease * 0.030;
            (wr, 1.0 / (sig * 0.45), 1.0 / (sig * 1.35))
        } else {
            (0.0, 1.0, 1.0)
        };
        for i in 0..RADIAL_LUT_LEN {
            let fw = flex_w_lut[i];
            inv_sc_lut[i] = 1.0 / (1.0 + 0.115 * st.bass_env * fw).max(0.78);
            lift_q8_lut[i] = ((1.0 + 0.06 * exc_pos * fw) * 256.0).round() as i32;
            if boom_active {
                let d_w = r_norm_lut[i] - wr;
                let core = (-(d_w * inv_sig_core).powi(2)).exp();
                let halo = (-(d_w * inv_sig_halo).powi(2)).exp() * 0.45;
                let wa = ((core * 0.82 + halo * 0.42) * st.boom_s * rclip_lut[i]).clamp(0.0, 0.88);
                boom_q8_lut[i] = (wa * 256.0).round() as i32;
            }
        }

        #[inline(always)]
        fn warp_px(
            px: usize,
            py: usize,
            bx0: usize,
            by0: usize,
            bw: usize,
            w_usize: usize,
            cx: f32,
            cy: f32,
            max_sx: i32,
            max_sy: i32,
            r_idx_map: &[u16],
            base_rgb: &[u8],
            rest_rgb: &[u8],
            inv_sc_lut: &[f32; RADIAL_LUT_LEN],
            lift_q8_lut: &[i32; RADIAL_LUT_LEN],
            boom_q8_lut: &[i32; RADIAL_LUT_LEN],
        ) -> (i32, i32, i32) {
            let ri = r_idx_map[(py - by0) * bw + (px - bx0)];
            if ri == u16::MAX {
                let bo = (py * w_usize + px) * 3;
                return (base_rgb[bo] as i32, base_rgb[bo + 1] as i32, base_rgb[bo + 2] as i32);
            }
            let riu = ri as usize;
            let inv_sc = inv_sc_lut[riu];
            let sx = cx + (px as f32 + 0.5 - cx) * inv_sc - 0.5;
            let sy = cy + (py as f32 + 0.5 - cy) * inv_sc - 0.5;
            let x0 = (sx.floor() as i32).clamp(0, max_sx) as usize;
            let y0 = (sy.floor() as i32).clamp(0, max_sy) as usize;
            let fx = ((sx - x0 as f32).clamp(0.0, 1.0) * 256.0) as i32;
            let fy = ((sy - y0 as f32).clamp(0.0, 1.0) * 256.0) as i32;
            let ifx = 256 - fx;
            let ify = 256 - fy;
            let w00 = ifx * ify;
            let w10 = fx * ify;
            let w01 = ifx * fy;
            let w11 = fx * fy;
            let o00 = (y0 * w_usize + x0) * 3;
            let o10 = o00 + 3;
            let o01 = o00 + w_usize * 3;
            let o11 = o01 + 3;

            let mut r_i = (rest_rgb[o00] as i32 * w00 + rest_rgb[o10] as i32 * w10 + rest_rgb[o01] as i32 * w01 + rest_rgb[o11] as i32 * w11) >> 16;
            let mut g_i = (rest_rgb[o00 + 1] as i32 * w00 + rest_rgb[o10 + 1] as i32 * w10 + rest_rgb[o01 + 1] as i32 * w01 + rest_rgb[o11 + 1] as i32 * w11) >> 16;
            let mut b_i = (rest_rgb[o00 + 2] as i32 * w00 + rest_rgb[o10 + 2] as i32 * w10 + rest_rgb[o01 + 2] as i32 * w01 + rest_rgb[o11 + 2] as i32 * w11) >> 16;

            let lift_q8 = lift_q8_lut[riu];
            if lift_q8 != 256 {
                r_i = ((r_i * lift_q8) >> 8).min(255);
                g_i = ((g_i * lift_q8) >> 8).min(255);
                b_i = ((b_i * lift_q8) >> 8).min(255);
            }
            let wa_q8 = boom_q8_lut[riu];
            if wa_q8 > 0 {
                let inv_w = 256 - wa_q8;
                r_i = (r_i * inv_w + 255 * wa_q8) >> 8;
                g_i = (g_i * inv_w + 255 * wa_q8) >> 8;
                b_i = (b_i * inv_w + 255 * wa_q8) >> 8;
            }
            (r_i, g_i, b_i)
        }

        // 2x2 block speaker warp directly into Y, U, V planes!
        for &(py, x_start, x_end) in &flex_row_spans {
            let y0_off = py * w_usize;
            let y1_off = (py + 1) * w_usize;
            let uv_row_off = (py / 2) * (w_usize / 2);
            let mut px = x_start;
            while px < x_end {
                let (r00, g00, b00) = warp_px(px, py, bx0, by0, bw, w_usize, cx, cy, max_sx, max_sy, &r_idx_map, &base_rgb, &rest_rgb, &inv_sc_lut, &lift_q8_lut, &boom_q8_lut);
                let (r10, g10, b10) = warp_px(px + 1, py, bx0, by0, bw, w_usize, cx, cy, max_sx, max_sy, &r_idx_map, &base_rgb, &rest_rgb, &inv_sc_lut, &lift_q8_lut, &boom_q8_lut);
                let (r01, g01, b01) = warp_px(px, py + 1, bx0, by0, bw, w_usize, cx, cy, max_sx, max_sy, &r_idx_map, &base_rgb, &rest_rgb, &inv_sc_lut, &lift_q8_lut, &boom_q8_lut);
                let (r11, g11, b11) = warp_px(px + 1, py + 1, bx0, by0, bw, w_usize, cx, cy, max_sx, max_sy, &r_idx_map, &base_rgb, &rest_rgb, &inv_sc_lut, &lift_q8_lut, &boom_q8_lut);

                y_plane[y0_off + px] = rgb_to_y_u8(r00, g00, b00);
                y_plane[y0_off + px + 1] = rgb_to_y_u8(r10, g10, b10);
                y_plane[y1_off + px] = rgb_to_y_u8(r01, g01, b01);
                y_plane[y1_off + px + 1] = rgb_to_y_u8(r11, g11, b11);

                let (u_v, v_v) = rgb_to_uv_u8(
                    (r00 + r10 + r01 + r11) >> 2,
                    (g00 + g10 + g01 + g11) >> 2,
                    (b00 + b10 + b01 + b11) >> 2,
                );
                let uv_o = uv_row_off + (px / 2);
                u_plane[uv_o] = u_v;
                v_plane[uv_o] = v_v;
                px += 2;
            }
        }

        // Re-overlay any sparse foreground UI chrome pixels inside the flexing circle.
        for fp in &fg_over_flex {
            let y_fg = rgb_to_y_u8(fp.r as i32, fp.g as i32, fp.b as i32);
            let a = fp.a as i32;
            let ia = 255 - a;
            let yo = fp.y * w_usize + fp.x;
            y_plane[yo] = ((y_fg as i32 * a + y_plane[yo] as i32 * ia) / 255) as u8;
            if (fp.x & 1) == 0 && (fp.y & 1) == 0 {
                let (u_fg, v_fg) = rgb_to_uv_u8(fp.r as i32, fp.g as i32, fp.b as i32);
                let uvo = (fp.y / 2) * (w_usize / 2) + (fp.x / 2);
                u_plane[uvo] = ((u_fg as i32 * a + u_plane[uvo] as i32 * ia) / 255) as u8;
                v_plane[uvo] = ((v_fg as i32 * a + v_plane[uvo] as i32 * ia) / 255) as u8;
            }
        }

        // Apply precomputed elapsed glowing circular outer-ring arc (~0.015 ms!).
        let end_deg = 130.0 + st.progress_t.clamp(0.0, 1.0) * 280.0;
        if st.progress_t > 0.004 {
            let y_cnt = arc_y_lut.partition_point(|p| p.deg_cw <= end_deg);
            for p in &arc_y_lut[..y_cnt] {
                y_plane[p.off] = p.y;
            }
            let uv_cnt = arc_uv_lut.partition_point(|p| p.deg_cw <= end_deg);
            for p in &arc_uv_lut[..uv_cnt] {
                u_plane[p.off] = p.u;
                v_plane[p.off] = p.v;
            }
        }

        // Rasterize tiny leading white scrubber bead (~48x48 even-aligned box) directly into YUV!
        let ea = end_deg.to_radians();
        let bx = cx + ea.cos() * r_arc;
        let by = cy + ea.sin() * r_arc;
        let br = (half_q * 0.028).max(12.0);
        let pad = br * 1.15 + 4.5;
        let kmin_x = ((((bx - pad).floor() as i32).max(0) as usize) & !1).min(w_usize - 2);
        let kmax_x = ((((bx + pad).ceil() as i32).min(STORY_WIDTH as i32 - 1) as usize + 2) & !1).min(w_usize);
        let kmin_y = ((((by - pad).floor() as i32).max(0) as usize) & !1).min(h_usize - 2);
        let kmax_y = ((((by + pad).ceil() as i32).min(STORY_HEIGHT as i32 - 1) as usize + 2) & !1).min(h_usize);

        let eval_bead_px = |px: usize, py: usize| -> (i32, i32, i32) {
            let dx_c = px as f32 + 0.5 - cx;
            let dy_c = py as f32 + 0.5 - cy;
            let mut deg_cw = dy_c.atan2(dx_c).to_degrees();
            if deg_cw < 90.0 { deg_cw += 360.0; }
            let o = (py * w_usize + px) * 3;
            let src_bg = if deg_cw <= end_deg { &arc_full_rgb } else { &base_rgb };
            let mut rf = src_bg[o] as f32;
            let mut gf = src_bg[o + 1] as f32;
            let mut bf = src_bg[o + 2] as f32;

            let d_sh = (px as f32 - bx).hypot(py as f32 - (by + 2.5));
            let sh_cov = (br * 1.15 + 0.5 - d_sh).clamp(0.0, 1.0);
            if sh_cov > 0.0 {
                let sa = (145.0 / 255.0) * sh_cov;
                rf *= 1.0 - sa;
                gf *= 1.0 - sa;
                bf *= 1.0 - sa;
            }
            let d_b = (px as f32 - bx).hypot(py as f32 - by);
            let b_cov = (br + 0.5 - d_b).clamp(0.0, 1.0);
            if b_cov > 0.0 {
                rf = rf * (1.0 - b_cov) + 248.0 * b_cov;
                gf = gf * (1.0 - b_cov) + 246.0 * b_cov;
                bf = bf * (1.0 - b_cov) + 255.0 * b_cov;
            }
            let r_cov = (1.75 - (d_b - br).abs()).clamp(0.0, 1.0);
            if r_cov > 0.0 {
                let ra = (200.0 / 255.0) * r_cov;
                rf = rf * (1.0 - ra) + accent_rgb[0] as f32 * ra;
                gf = gf * (1.0 - ra) + accent_rgb[1] as f32 * ra;
                bf = bf * (1.0 - ra) + accent_rgb[2] as f32 * ra;
            }
            (rf.round().clamp(0.0, 255.0) as i32, gf.round().clamp(0.0, 255.0) as i32, bf.round().clamp(0.0, 255.0) as i32)
        };

        for py in (kmin_y..kmax_y).step_by(2) {
            let y0_off = py * w_usize;
            let y1_off = (py + 1) * w_usize;
            let uv_row_off = (py / 2) * (w_usize / 2);
            for px in (kmin_x..kmax_x).step_by(2) {
                let (r00, g00, b00) = eval_bead_px(px, py);
                let (r10, g10, b10) = eval_bead_px(px + 1, py);
                let (r01, g01, b01) = eval_bead_px(px, py + 1);
                let (r11, g11, b11) = eval_bead_px(px + 1, py + 1);
                y_plane[y0_off + px] = rgb_to_y_u8(r00, g00, b00);
                y_plane[y0_off + px + 1] = rgb_to_y_u8(r10, g10, b10);
                y_plane[y1_off + px] = rgb_to_y_u8(r01, g01, b01);
                y_plane[y1_off + px + 1] = rgb_to_y_u8(r11, g11, b11);
                let (u_v, v_v) = rgb_to_uv_u8(
                    (r00 + r10 + r01 + r11) >> 2,
                    (g00 + g10 + g01 + g11) >> 2,
                    (b00 + b10 + b01 + b11) >> 2,
                );
                let uvo = uv_row_off + (px / 2);
                u_plane[uvo] = u_v;
                v_plane[uvo] = v_v;
            }
        }
    };

    // 6. Double-buffered parallel batch render + concurrent FFmpeg YUV420p pipe writer!
    //    Tries the cached GPU HW encoder first, and falls back to superfast libx264 on any failure.
    let n_workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 6);
    let size_arg = format!("{}x{}", STORY_WIDTH, STORY_HEIGHT);

    let run_encode_with = |kind: VideoEncoderKind| -> bool {
        let mut cmd = hidden_command("ffmpeg");
        cmd.args([
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "rawvideo", "-pixel_format", "yuv420p",
            "-video_size", &size_arg, "-framerate", "30",
            "-i", "pipe:0",
            "-ss", start_arg, "-t", dur_arg, "-i", &audio_in.to_string_lossy(),
            "-map", "0:v:0", "-map", "1:a:0",
        ]);
        cmd.args(encoder_ffmpeg_args(kind));
        cmd.args([
            "-r", "30",
            "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-af", af_filter,
            "-movflags", "+faststart", "-shortest",
            &out_path.to_string_lossy(),
        ]);
        let mut child = match cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        };
        let mut writer = BufWriter::with_capacity(yuv_frame_len * 2, stdin);

        let mut render_bufs: Vec<Vec<u8>> = (0..n_workers).map(|_| vec![0u8; yuv_frame_len]).collect();
        let mut write_bufs: Vec<Vec<u8>> = (0..n_workers).map(|_| vec![0u8; yuv_frame_len]).collect();
        let mut pending_write_count = 0usize;
        let mut write_ok = true;
        let mut f_cursor = 0usize;

        while f_cursor < total_frames && write_ok {
            let cur_count = (total_frames - f_cursor).min(n_workers);
            let write_slice = &write_bufs[..pending_write_count];
            let render_slice = &mut render_bufs[..cur_count];
            let states_slice = &frame_states[f_cursor..f_cursor + cur_count];

            let batch_write_ok = std::thread::scope(|scope| {
                let w_handle = scope.spawn(|| {
                    for buf in write_slice {
                        if writer.write_all(buf).is_err() {
                            return false;
                        }
                    }
                    true
                });
                let render_ref = &render_one_frame;
                for (st, buf) in states_slice.iter().zip(render_slice.iter_mut()) {
                    let st_copy = *st;
                    scope.spawn(move || {
                        render_ref(st_copy, buf.as_mut_slice());
                    });
                }
                w_handle.join().unwrap_or(false)
            });

            if !batch_write_ok {
                write_ok = false;
                break;
            }
            std::mem::swap(&mut render_bufs, &mut write_bufs);
            pending_write_count = cur_count;
            f_cursor += cur_count;
        }

        if write_ok {
            for buf in &write_bufs[..pending_write_count] {
                if writer.write_all(buf).is_err() {
                    write_ok = false;
                    break;
                }
            }
        }
        let flush_ok = writer.flush().is_ok();
        drop(writer);
        let status_ok = child.wait().map(|s| s.success()).unwrap_or(false);
        write_ok
            && flush_ok
            && status_ok
            && out_path.is_file()
            && out_path.metadata().map(|m| m.len() > 10_000).unwrap_or(false)
    };

    if run_encode_with(enc_kind) {
        true
    } else if enc_kind != VideoEncoderKind::Libx264 {
        run_encode_with(VideoEncoderKind::Libx264)
    } else {
        false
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
        progress_01: 0.28,
        volume_01: 0.72,
        vinyl_full_art: true,
        cassette_full_art: false,
        cassette_tape_brown: false,
        photorealistic_tonearm: false,
        speaker_cone_finish: 0,
        speaker_color_mode: 1,
        speaker_custom_color: [0.48, 0.52, 0.71],
        speaker_whole_view: true,
        beat_profile: None,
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

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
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

    // True 30 FPS animated Speaker Story export (live beat-synced cone excursion + white boom circles + advancing rim arc).
    if req.frame_style == SnippetFrameStyle::Speaker
        && export_animated_speaker_story_mp4(
            &req,
            art_img.as_ref(),
            &audio_in,
            clamped_start,
            dur,
            &start_arg,
            &dur_arg,
            &af_filter,
            &out_path,
        )
    {
        return Ok(SnippetExportResult {
            output_path: out_path,
            duration_secs: dur,
        });
    }

    let (bg_img, wheels_opt, fg_img, full_img) = build_story_layers(&req, art_img.as_ref());

    let pid = std::process::id();
    let tmp_dir = std::env::temp_dir();
    let bg_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_bg.png"));
    let wh1_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_wh1.png"));
    let wh2_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_wh2.png"));
    let fg_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_fg.png"));
    let full_png = tmp_dir.join(format!("rechord_story_{pid}_{stamp}_full.png"));

    let cleanup = |paths: &[&Path]| {
        for p in paths {
            let _ = std::fs::remove_file(p);
        }
    };

    let enc_kind = probe_best_video_encoder();
    let mut animated_ok = false;
    if let Some((ref w1, ref w2_opt)) = wheels_opt {
        // Save temp layer PNGs in parallel with Fast/NoFilter compression (~5x faster than default PNG deflate!).
        let saved_ok = std::thread::scope(|scope| {
            let h_bg = scope.spawn(|| save_png_fast(&bg_img, &bg_png).is_ok());
            let h_w1 = scope.spawn(|| save_png_fast(w1, &wh1_png).is_ok());
            let h_fg = scope.spawn(|| save_png_fast(&fg_img, &fg_png).is_ok());
            let h_w2 = scope.spawn(|| match w2_opt {
                Some(ref w2) => save_png_fast(w2, &wh2_png).is_ok(),
                None => true,
            });
            h_bg.join().unwrap_or(false)
                && h_w1.join().unwrap_or(false)
                && h_fg.join().unwrap_or(false)
                && h_w2.join().unwrap_or(false)
        });

        if saved_ok {
            let enc_attempts = [enc_kind, VideoEncoderKind::Libx264];
            let enc_list: &[VideoEncoderKind] = if enc_kind == VideoEncoderKind::Libx264 {
                &enc_attempts[..1]
            } else {
                &enc_attempts[..]
            };
            let half = w1.width() as i32 / 2;
            match (req.frame_style, w2_opt) {
                (SnippetFrameStyle::Vinyl, _) => {
                    let ox = VINYL_STORY_CX - half;
                    let oy = VINYL_STORY_CY - half;
                    let fg_graph = format!(
                        "[1:v]format=rgba,rotate=PI*t/5:fillcolor=0x00000000[w];\
                         [0:v][w]overlay={ox}:{oy}:format=auto[t1];\
                         [t1][2:v]overlay=0:0:format=auto,format=yuv420p[vout]"
                    );
                    for &try_enc in enc_list {
                        let mut cmd = hidden_command("ffmpeg");
                        cmd.args([
                            "-y", "-hide_banner", "-loglevel", "error",
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &bg_png.to_string_lossy(),
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &wh1_png.to_string_lossy(),
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &fg_png.to_string_lossy(),
                            "-ss", &start_arg, "-t", &dur_arg, "-i", &audio_in.to_string_lossy(),
                            "-filter_complex", &fg_graph,
                            "-map", "[vout]", "-map", "3:a:0",
                        ]);
                        cmd.args(encoder_ffmpeg_args(try_enc));
                        cmd.args([
                            "-r", "30",
                            "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-af", &af_filter,
                            "-movflags", "+faststart", "-shortest",
                            &out_path.to_string_lossy(),
                        ]);
                        if let Ok(st) = cmd.status() {
                            if st.success() && out_path.is_file() {
                                animated_ok = true;
                                break;
                            }
                        }
                    }
                }
                (SnippetFrameStyle::Cassette, Some(_)) => {
                    let ox1 = CASSETTE_TAKEUP_CX - half;
                    let oy1 = CASSETTE_TAKEUP_CY - half;
                    let ox2 = CASSETTE_SUPPLY_CX - half;
                    let oy2 = CASSETTE_SUPPLY_CY - half;
                    let fg_graph = format!(
                        "[1:v]format=rgba,rotate=PI*t/3.2:fillcolor=0x00000000[w1];\
                         [2:v]format=rgba,rotate=PI*t/3.2:fillcolor=0x00000000[w2];\
                         [0:v][w1]overlay={ox1}:{oy1}:format=auto[t1];\
                         [t1][w2]overlay={ox2}:{oy2}:format=auto[t2];\
                         [t2][3:v]overlay=0:0:format=auto,format=yuv420p[vout]"
                    );
                    for &try_enc in enc_list {
                        let mut cmd = hidden_command("ffmpeg");
                        cmd.args([
                            "-y", "-hide_banner", "-loglevel", "error",
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &bg_png.to_string_lossy(),
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &wh1_png.to_string_lossy(),
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &wh2_png.to_string_lossy(),
                            "-loop", "1", "-framerate", "30", "-t", &dur_arg, "-i", &fg_png.to_string_lossy(),
                            "-ss", &start_arg, "-t", &dur_arg, "-i", &audio_in.to_string_lossy(),
                            "-filter_complex", &fg_graph,
                            "-map", "[vout]", "-map", "4:a:0",
                        ]);
                        cmd.args(encoder_ffmpeg_args(try_enc));
                        cmd.args([
                            "-r", "30",
                            "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-af", &af_filter,
                            "-movflags", "+faststart", "-shortest",
                            &out_path.to_string_lossy(),
                        ]);
                        if let Ok(st) = cmd.status() {
                            if st.success() && out_path.is_file() {
                                animated_ok = true;
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if !animated_ok {
        save_png_fast(&full_img, &full_png)?;
        let status = hidden_command("ffmpeg")
            .args([
                "-y", "-hide_banner", "-loglevel", "error",
                "-loop", "1", "-framerate", "30", "-i", &full_png.to_string_lossy(),
                "-ss", &start_arg, "-t", &dur_arg, "-i", &audio_in.to_string_lossy(),
                "-map", "0:v:0", "-map", "1:a:0",
                "-c:v", "libx264", "-preset", "superfast", "-crf", "20", "-tune", "stillimage", "-threads", "0",
                "-pix_fmt", "yuv420p", "-r", "30",
                "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-af", &af_filter,
                "-movflags", "+faststart", "-shortest",
                &out_path.to_string_lossy(),
            ])
            .status()
            .map_err(|e| {
                cleanup(&[&bg_png, &wh1_png, &wh2_png, &fg_png, &full_png]);
                format!("Could not launch ffmpeg ({e}).")
            })?;

        if !status.success() || !out_path.is_file() {
            cleanup(&[&bg_png, &wh1_png, &wh2_png, &fg_png, &full_png]);
            return Err("ffmpeg failed to render the 9:16 Story MP4 snippet.".into());
        }
    }

    cleanup(&[&bg_png, &wh1_png, &wh2_png, &fg_png, &full_png]);
    Ok(SnippetExportResult {
        output_path: out_path,
        duration_secs: dur,
    })
}
