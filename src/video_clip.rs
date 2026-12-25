//! 1080×1920 9:16 Story Share Exporters:
//! 1. `export_story_snippet_mp4`: renders 450 animated RGBA frames (15s @ 30fps) of the active
//!    player face (`Poster`, `Vinyl`, `TapeReel`, `Speaker` + Photorealistic mode) and pipes them
//!    directly into bundled FFmpeg with the 15-second audio slice -> H.264/AAC `.mp4`.
//! 2. `export_replay_story_png`: renders a 1080×1920 PNG Replay Summary Story Card.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use image::{Rgba, RgbaImage};

use crate::rechord_phase1::PlaybackFace;
use crate::rechord_phase2::format_streaming_flac_stem;

pub const STORY_W: u32 = 1080;
pub const STORY_H: u32 = 1920;
const FPS: u32 = 30;
const CLIP_SECS: u32 = 15;

const TONEARM_PNG: &[u8] = include_bytes!("../assets/quality/tonearm_flat.png");
const FLANGES_PNG: &[u8] = include_bytes!("../assets/quality/flanges_mechanism.png");
const SPEAKER_PAPER_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_paper.png");
const SPEAKER_WOVEN_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_woven.png");
const SPEAKER_ALU_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_aluminum.png");

#[derive(Debug, Clone)]
pub struct StoryClipSpec {
    pub source_audio: PathBuf,
    pub cover_path: Option<PathBuf>,
    pub output_dir: PathBuf,
    pub start_secs: f64,
    pub face: PlaybackFace,
    pub photorealistic: bool,
    pub vinyl_finish: usize,
    pub vinyl_base_rgb: [u8; 3],
    pub cassette_full_art: bool,
    pub cassette_brown_tape: bool,
    pub speaker_finish: usize,
    pub speaker_base_rgb: [u8; 3],
    pub title: String,
    pub artist: String,
    pub accent_rgb: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct ReplayCardSpec {
    pub year: i32,
    pub total_plays: u64,
    pub total_minutes: u64,
    pub unique_artists: usize,
    pub top_song: String,
    pub top_artist: String,
    pub top_5: Vec<(String, String, u64)>,
    pub accent_rgb: [u8; 3],
}

pub fn snippets_dir(downloads_dir: &Path) -> PathBuf {
    downloads_dir.join("Snippets")
}

/// Renders a 1080×1920 Replay Story PNG Summary Card to `Downloads\...\Snippets`.
pub fn export_replay_story_png(spec: &ReplayCardSpec, downloads_dir: &Path) -> Result<PathBuf, String> {
    let dir = snippets_dir(downloads_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create Snippets folder: {e}"))?;
    let mut img = make_gradient_bg(STORY_W, STORY_H, spec.accent_rgb);

    // Header pill
    fill_rounded_rect(&mut img, 90, 120, 900, 92, 46, Rgba([255, 255, 255, 28]));
    draw_text_centered(&mut img, STORY_W as i32 / 2, 152, &format!("RECHORD REPLAY '{} ", spec.year % 100), 6, Rgba([255, 255, 255, 245]));

    draw_text_centered(&mut img, STORY_W as i32 / 2, 290, &format!("YOUR {} IN MUSIC", spec.year), 8, Rgba([255, 255, 255, 255]));

    // 3 hero metric cards
    let cards = [
        ("TOTAL PLAYS", spec.total_plays.to_string()),
        ("MINUTES", spec.total_minutes.to_string()),
        ("ARTISTS", spec.unique_artists.to_string()),
    ];
    for (i, (lbl, val)) in cards.iter().enumerate() {
        let cx = 90 + (i as i32) * 310;
        fill_rounded_rect(&mut img, cx, 420, 280, 180, 24, Rgba([18, 22, 32, 195]));
        draw_text_centered(&mut img, cx + 140, 460, lbl, 3, Rgba([185, 195, 215, 230]));
        draw_text_centered(&mut img, cx + 140, 515, val, 7, Rgba([255, 255, 255, 255]));
    }

    // #1 Song & Artist spotlight card
    fill_rounded_rect(&mut img, 90, 660, 900, 260, 28, Rgba([16, 20, 30, 205]));
    draw_text(&mut img, 140, 705, "TOP TRACK", 4, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 255]));
    draw_text(&mut img, 140, 755, &truncate_ascii(&spec.top_song, 26), 6, Rgba([255, 255, 255, 255]));
    draw_text(&mut img, 140, 835, &format!("TOP ARTIST: {}", truncate_ascii(&spec.top_artist, 24)), 4, Rgba([200, 210, 225, 235]));

    // Top 5 list card
    fill_rounded_rect(&mut img, 90, 970, 900, 720, 28, Rgba([14, 18, 26, 205]));
    draw_text(&mut img, 140, 1020, "TOP 5 TRACKS", 5, Rgba([255, 255, 255, 240]));
    for (idx, (title, artist, plays)) in spec.top_5.iter().take(5).enumerate() {
        let y = 1110 + (idx as i32) * 108;
        draw_text(&mut img, 140, y, &format!("#{}", idx + 1), 5, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 255]));
        draw_text(&mut img, 230, y, &truncate_ascii(title, 26), 4, Rgba([255, 255, 255, 245]));
        draw_text(&mut img, 230, y + 40, &format!("{}  ({} PLAYS)", truncate_ascii(artist, 20), plays), 3, Rgba([170, 180, 198, 220]));
    }

    draw_text_centered(&mut img, STORY_W as i32 / 2, 1790, "RECHORD DESKTOP", 4, Rgba([255, 255, 255, 190]));

    let out = dir.join(format!("ReChord Replay '{}' Summary.png", spec.year % 100));
    img.save(&out).map_err(|e| format!("Failed saving Replay PNG: {e}"))?;
    Ok(out)
}

/// Renders a real 1080×1920 30fps 15-second animated MP4 clip showing the active player face
/// (`Poster`, `Vinyl`, `TapeReel`, or `Speaker`, stylized or photorealistic) + audio via FFmpeg.
pub fn export_story_snippet_mp4(spec: &StoryClipSpec, ffmpeg_bin: &Path) -> Result<PathBuf, String> {
    let dir = snippets_dir(&spec.output_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create Snippets folder: {e}"))?;
    let stem = format_streaming_flac_stem(&spec.artist, &spec.title, false);
    let suffix = if spec.photorealistic && spec.face.supports_photorealistic() {
        format!("{} (Photo)", spec.face.label())
    } else {
        spec.face.label().to_string()
    };
    let out_mp4 = dir.join(format!("{stem} - 15s [{suffix}].mp4"));

    // Load cover image if present
    let cover_img: Option<RgbaImage> = spec
        .cover_path
        .as_ref()
        .and_then(|p| image::open(p).ok())
        .map(|im| im.to_rgba8());

    // Build static background frame once (fast!)
    let mut bg = make_gradient_bg(STORY_W, STORY_H, spec.accent_rgb);
    if let Some(cov) = &cover_img {
        let small = image::imageops::resize(cov, 90, 160, image::imageops::FilterType::Triangle);
        let blurred = image::imageops::blur(&small, 4.5);
        let full = image::imageops::resize(&blurred, STORY_W, STORY_H, image::imageops::FilterType::Triangle);
        for (dp, sp) in bg.pixels_mut().zip(full.pixels()) {
            dp[0] = ((sp[0] as u16 * 55 + dp[0] as u16 * 45) / 100) as u8;
            dp[1] = ((sp[1] as u16 * 55 + dp[1] as u16 * 45) / 100) as u8;
            dp[2] = ((sp[2] as u16 * 55 + dp[2] as u16 * 45) / 100) as u8;
            dp[3] = 255;
        }
    }
    // Header pill + static track title & artist footer
    fill_rounded_rect(&mut bg, 260, 110, 560, 76, 38, Rgba([255, 255, 255, 26]));
    draw_text_centered(&mut bg, STORY_W as i32 / 2, 136, &format!("RECHORD · {}", suffix.to_uppercase()), 4, Rgba([255, 255, 255, 240]));
    draw_text_centered(&mut bg, STORY_W as i32 / 2, 1460, &truncate_ascii(&spec.title, 26), 6, Rgba([255, 255, 255, 255]));
    draw_text_centered(&mut bg, STORY_W as i32 / 2, 1540, &truncate_ascii(&spec.artist, 34), 4, Rgba([210, 218, 232, 230]));

    // Pre-decode optional photographic assets once
    let tonearm_img = if spec.face == PlaybackFace::Vinyl && spec.photorealistic {
        image::load_from_memory(TONEARM_PNG).ok().map(|i| image::imageops::resize(&i.to_rgba8(), 620, 349, image::imageops::FilterType::Triangle))
    } else {
        None
    };
    let flanges_img = if spec.face == PlaybackFace::TapeReel && spec.photorealistic {
        image::load_from_memory(FLANGES_PNG).ok().map(|i| image::imageops::resize(&i.to_rgba8(), 960, 540, image::imageops::FilterType::Triangle))
    } else {
        None
    };
    let speaker_photo = if spec.face == PlaybackFace::Speaker && spec.photorealistic {
        let bytes = match spec.speaker_finish % 3 {
            1 => SPEAKER_WOVEN_PNG,
            2 => SPEAKER_ALU_PNG,
            _ => SPEAKER_PAPER_PNG,
        };
        image::load_from_memory(bytes).ok().map(|i| image::imageops::resize(&i.to_rgba8(), 760, 760, image::imageops::FilterType::Triangle))
    } else {
        None
    };
    let cover_square = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 740, 740, image::imageops::FilterType::Triangle));
    let label_square = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 260, 260, image::imageops::FilterType::Triangle));

    // Spawn FFmpeg accepting raw RGBA frames on stdin + audio slice on input 1
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        "1080x1920",
        "-r",
        "30",
        "-i",
        "pipe:0",
        "-ss",
        &format!("{:.3}", spec.start_secs.max(0.0)),
        "-t",
        &CLIP_SECS.to_string(),
        "-i",
        &spec.source_audio.to_string_lossy(),
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-preset",
        "veryfast",
        "-crf",
        "20",
        "-c:a",
        "aac",
        "-b:a",
        "256k",
        "-shortest",
        "-movflags",
        "+faststart",
        &out_mp4.to_string_lossy(),
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Failed launching FFmpeg: {e}"))?;
    let mut stdin = child.stdin.take().ok_or_else(|| "FFmpeg stdin unavailable".to_string())?;

    let total_frames = FPS * CLIP_SECS;
    let cx = STORY_W as i32 / 2;
    let cy = 830i32;

    for f in 0..total_frames {
        let t = f as f32 / FPS as f32;
        let frac = f as f32 / total_frames as f32;
        let mut frame = bg.clone();

        match spec.face {
            PlaybackFace::Poster => {
                fill_rounded_rect(&mut frame, cx - 378, cy - 378, 756, 756, 36, Rgba([0, 0, 0, 120]));
                if let Some(cs) = &cover_square {
                    blit_over(&mut frame, cs, cx - 370, cy - 370);
                } else {
                    fill_rounded_rect(&mut frame, cx - 370, cy - 370, 740, 740, 30, Rgba([38, 44, 58, 255]));
                }
            }
            PlaybackFace::Vinyl => {
                let disc_cx = cx - 40;
                let r = 340i32;
                draw_vinyl_disc(&mut frame, disc_cx, cy, r, t * 0.9, spec.vinyl_finish, spec.vinyl_base_rgb);
                if let Some(lbl) = &label_square {
                    blit_circle_rotated(&mut frame, lbl, disc_cx, cy, 126, t * 0.9);
                }
                fill_circle(&mut frame, disc_cx, cy, 15, Rgba([14, 15, 20, 255]));
                if let Some(ta) = &tonearm_img {
                    blit_over(&mut frame, ta, disc_cx + 30, cy - 310);
                } else {
                    draw_thick_line(&mut frame, disc_cx + 310, cy - 260, disc_cx + 210, cy + 165, 11, Rgba([218, 224, 234, 255]));
                    fill_circle(&mut frame, disc_cx + 310, cy - 260, 44, Rgba([206, 212, 222, 255]));
                    fill_circle(&mut frame, disc_cx + 310, cy - 260, 16, Rgba([42, 46, 54, 255]));
                }
            }
            PlaybackFace::TapeReel => {
                let tape_c = if spec.cassette_brown_tape { Rgba([96, 56, 34, 255]) } else { Rgba([22, 24, 30, 255]) };
                if let Some(fl) = &flanges_img {
                    blit_over(&mut frame, fl, cx - 480, cy - 270);
                    let lx = cx - 480 + (745 * 960 / 2720);
                    let rx = cx - 480 + (1934 * 960 / 2720);
                    draw_tape_spool(&mut frame, lx, cy - 2, 162, t * 2.2, spec.vinyl_base_rgb, tape_c, spec.cassette_full_art);
                    draw_tape_spool(&mut frame, rx, cy - 2, 162, t * 2.2, spec.vinyl_base_rgb, tape_c, spec.cassette_full_art);
                } else {
                    draw_thick_line(&mut frame, cx - 290, cy + 60, cx - 140, cy - 170, 8, tape_c);
                    draw_thick_line(&mut frame, cx - 140, cy - 170, cx + 190, cy - 160, 8, tape_c);
                    draw_tape_spool(&mut frame, cx - 185, cy + 145, 195, t * 2.0, spec.vinyl_base_rgb, tape_c, spec.cassette_full_art);
                    draw_tape_spool(&mut frame, cx + 185, cy - 145, 195, t * 2.0, spec.vinyl_base_rgb, tape_c, spec.cassette_full_art);
                }
            }
            PlaybackFace::Speaker => {
                let pulse = ((t * 4.2).sin().abs().powf(2.0) * 18.0) as i32;
                let r = 360 + pulse;
                if let Some(sp) = &speaker_photo {
                    let s = (r * 2).max(200) as u32;
                    let scaled = image::imageops::resize(sp, s, s, image::imageops::FilterType::Triangle);
                    blit_over(&mut frame, &scaled, cx - r, cy - r);
                } else {
                    fill_circle(&mut frame, cx, cy, r, Rgba([18, 20, 25, 255]));
                    fill_circle(&mut frame, cx, cy, (r as f32 * 0.85) as i32, Rgba([32, 35, 42, 255]));
                    fill_circle(&mut frame, cx, cy, (r as f32 * 0.72) as i32, Rgba([spec.speaker_base_rgb[0], spec.speaker_base_rgb[1], spec.speaker_base_rgb[2], 255]));
                    fill_circle(&mut frame, cx, cy, (r as f32 * 0.30) as i32, Rgba([20, 22, 28, 255]));
                }
            }
        }

        // Animated 15-second progress bar
        fill_rounded_rect(&mut frame, 140, 1650, 800, 14, 7, Rgba([255, 255, 255, 55]));
        let pw = ((800.0 * frac).round() as i32).max(14);
        fill_rounded_rect(&mut frame, 140, 1650, pw, 14, 7, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 255]));

        if stdin.write_all(frame.as_raw()).is_err() {
            break;
        }
    }
    drop(stdin);

    let output = child.wait_with_output().map_err(|e| format!("FFmpeg wait error: {e}"))?;
    if !output.status.success() || !out_mp4.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("FFmpeg clip export failed: {}", stderr.trim()));
    }
    Ok(out_mp4)
}

fn make_gradient_bg(w: u32, h: u32, accent: [u8; 3]) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        let t = y as f32 / h.max(1) as f32;
        let r = ((accent[0] as f32 * 0.34) * (1.0 - t) + 12.0 * t).clamp(0.0, 255.0) as u8;
        let g = ((accent[1] as f32 * 0.34) * (1.0 - t) + 14.0 * t).clamp(0.0, 255.0) as u8;
        let b = ((accent[2] as f32 * 0.38) * (1.0 - t) + 20.0 * t).clamp(0.0, 255.0) as u8;
        for x in 0..w {
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img
}

fn blend_px(dst: &mut Rgba<u8>, src: Rgba<u8>) {
    let a = src[3] as u32;
    if a == 0 {
        return;
    }
    if a == 255 {
        *dst = src;
        return;
    }
    let inv = 255 - a;
    dst[0] = ((src[0] as u32 * a + dst[0] as u32 * inv) / 255) as u8;
    dst[1] = ((src[1] as u32 * a + dst[1] as u32 * inv) / 255) as u8;
    dst[2] = ((src[2] as u32 * a + dst[2] as u32 * inv) / 255) as u8;
    dst[3] = 255;
}

fn fill_circle(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, col: Rgba<u8>) {
    let r2 = r * r;
    let x0 = (cx - r).max(0);
    let x1 = (cx + r).min(img.width() as i32 - 1);
    let y0 = (cy - r).max(0);
    let y1 = (cy + r).min(img.height() as i32 - 1);
    for y in y0..=y1 {
        let dy = y - cy;
        for x in x0..=x1 {
            let dx = x - cx;
            if dx * dx + dy * dy <= r2 {
                blend_px(img.get_pixel_mut(x as u32, y as u32), col);
            }
        }
    }
}

fn draw_vinyl_disc(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, angle: f32, finish: usize, base: [u8; 3]) {
    let rf = r as f32;
    let x0 = (cx - r).max(0);
    let x1 = (cx + r).min(img.width() as i32 - 1);
    let y0 = (cy - r).max(0);
    let y1 = (cy + r).min(img.height() as i32 - 1);
    for y in y0..=y1 {
        let dy = (y - cy) as f32;
        for x in x0..=x1 {
            let dx = (x - cx) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > rf {
                continue;
            }
            let rn = dist / rf;
            let ang = dy.atan2(dx) - angle;
            let aniso = (ang * 2.0 - 0.8).cos().abs().powf(3.0) * 48.0;
            let groove = if rn > 0.36 { (rn * 220.0).sin() * 10.0 } else { 0.0 };
            let swirl = if matches!(finish, 4 | 5 | 7 | 13 | 14) {
                ((ang * 3.0 + rn * 8.0).sin() * 0.5 + 0.5) * 42.0
            } else {
                0.0
            };
            let (br, bg, bb) = if finish == 15 {
                (212.0, 174.0, 62.0)
            } else {
                (base[0] as f32, base[1] as f32, base[2] as f32)
            };
            let px = Rgba([
                (br + aniso + groove + swirl).clamp(0.0, 255.0) as u8,
                (bg + aniso + groove).clamp(0.0, 255.0) as u8,
                (bb + aniso + groove + swirl * 0.5).clamp(0.0, 255.0) as u8,
                if finish == 1 { 205 } else { 255 },
            ]);
            blend_px(img.get_pixel_mut(x as u32, y as u32), px);
        }
    }
}

fn draw_tape_spool(
    img: &mut RgbaImage,
    cx: i32,
    cy: i32,
    r: i32,
    angle: f32,
    base: [u8; 3],
    tape_c: Rgba<u8>,
    full_art: bool,
) {
    fill_circle(img, cx, cy, r, Rgba([base[0], base[1], base[2], 255]));
    if !full_art {
        fill_circle(img, cx, cy, (r as f32 * 0.72) as i32, tape_c);
    }
    fill_circle(img, cx, cy, (r as f32 * 0.22) as i32, Rgba([206, 212, 222, 255]));
    fill_circle(img, cx, cy, (r as f32 * 0.11) as i32, Rgba([18, 20, 24, 255]));
    for k in 0..3 {
        let a = angle + k as f32 * (std::f32::consts::TAU / 3.0);
        let x2 = cx + (a.cos() * r as f32 * 0.88) as i32;
        let y2 = cy + (a.sin() * r as f32 * 0.88) as i32;
        draw_thick_line(img, cx, cy, x2, y2, 7, Rgba([220, 226, 236, 220]));
    }
}

fn fill_rounded_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, rad: i32, col: Rgba<u8>) {
    let rad = rad.min(w / 2).min(h / 2);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w - 1).min(img.width() as i32 - 1);
    let y1 = (y + h - 1).min(img.height() as i32 - 1);
    for py in y0..=y1 {
        for px in x0..=x1 {
            let rx = if px < x + rad {
                x + rad - px
            } else if px > x + w - 1 - rad {
                px - (x + w - 1 - rad)
            } else {
                0
            };
            let ry = if py < y + rad {
                y + rad - py
            } else if py > y + h - 1 - rad {
                py - (y + h - 1 - rad)
            } else {
                0
            };
            if rx * rx + ry * ry <= rad * rad {
                blend_px(img.get_pixel_mut(px as u32, py as u32), col);
            }
        }
    }
}

fn draw_thick_line(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, col: Rgba<u8>) {
    let steps = ((x1 - x0).abs().max((y1 - y0).abs())).max(1);
    let r = (width / 2).max(1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let px = x0 as f32 + (x1 - x0) as f32 * t;
        let py = y0 as f32 + (y1 - y0) as f32 * t;
        fill_circle(img, px as i32, py as i32, r, col);
    }
}

fn blit_over(dst: &mut RgbaImage, src: &RgbaImage, ox: i32, oy: i32) {
    for sy in 0..src.height() {
        let dy = oy + sy as i32;
        if dy < 0 || dy >= dst.height() as i32 {
            continue;
        }
        for sx in 0..src.width() {
            let dx = ox + sx as i32;
            if dx < 0 || dx >= dst.width() as i32 {
                continue;
            }
            blend_px(dst.get_pixel_mut(dx as u32, dy as u32), *src.get_pixel(sx, sy));
        }
    }
}

fn blit_circle_rotated(dst: &mut RgbaImage, src: &RgbaImage, cx: i32, cy: i32, r: i32, angle: f32) {
    let (s, c) = (-angle).sin_cos();
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    let rf = r as f32;
    for dy in -r..=r {
        let py = cy + dy;
        if py < 0 || py >= dst.height() as i32 {
            continue;
        }
        for dx in -r..=r {
            if dx * dx + dy * dy > r * r {
                continue;
            }
            let px = cx + dx;
            if px < 0 || px >= dst.width() as i32 {
                continue;
            }
            let rx = (dx as f32 * c - dy as f32 * s) / (2.0 * rf) + 0.5;
            let ry = (dx as f32 * s + dy as f32 * c) / (2.0 * rf) + 0.5;
            let sx = (rx * sw) as i32;
            let sy = (ry * sh) as i32;
            if sx >= 0 && sx < src.width() as i32 && sy >= 0 && sy < src.height() as i32 {
                blend_px(dst.get_pixel_mut(px as u32, py as u32), *src.get_pixel(sx as u32, sy as u32));
            }
        }
    }
}

fn truncate_ascii(s: &str, max_chars: usize) -> String {
    let clean: String = s.chars().map(|c| if c.is_ascii() { c.to_ascii_uppercase() } else { ' ' }).collect();
    let trimmed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.chars().count() <= max_chars {
        trimmed
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

fn draw_text_centered(img: &mut RgbaImage, cx: i32, y: i32, text: &str, scale: i32, col: Rgba<u8>) {
    let w = (text.len() as i32) * 6 * scale;
    draw_text(img, cx - w / 2, y, text, scale, col);
}

fn draw_text(img: &mut RgbaImage, mut x: i32, y: i32, text: &str, scale: i32, col: Rgba<u8>) {
    for ch in text.chars() {
        let rows = glyph_5x7(ch.to_ascii_uppercase());
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = x + (rx as i32) * scale + sx;
                            let py = y + (ry as i32) * scale + sy;
                            if px >= 0 && px < img.width() as i32 && py >= 0 && py < img.height() as i32 {
                                blend_px(img.get_pixel_mut(px as u32, py as u32), col);
                            }
                        }
                    }
                }
            }
        }
        x += 6 * scale;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' | '·' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        _ => [0x00; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_story_png_exports_1080x1920() {
        let dir = std::env::temp_dir().join("rechord-wave3-replay-png-test");
        let _ = std::fs::remove_dir_all(&dir);
        let spec = ReplayCardSpec {
            year: 2026,
            total_plays: 196,
            total_minutes: 797,
            unique_artists: 142,
            top_song: "Despacito".into(),
            top_artist: "Luis Fonsi".into(),
            top_5: vec![("Despacito".into(), "Luis Fonsi".into(), 12)],
            accent_rgb: [96, 172, 240],
        };
        let path = export_replay_story_png(&spec, &dir).expect("png export");
        let img = image::open(&path).expect("valid png");
        assert_eq!((img.width(), img.height()), (STORY_W, STORY_H));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
