//! 1080×1920 9:16 Story Share Exporters (Wave 5 Studio Upgrade):
//! 1. `export_story_snippet_mp4`: renders 450 animated RGBA frames (15s @ 30fps) using the
//!    EXACT live player face generators (`Poster`, `Vinyl` 16 finishes + rotated `tonearm_flat.png`
//!    or curved stylized arm, `TapeReel` stylized diagonal deck or `flanges_mechanism.png` with
//!    `Full Art` covers, and 2.5D Android-matched `Speaker` with center glass cover screen &
//!    inside-out cone ripples), smooth TrueType typography rasterized from `egui`'s font atlas,
//!    and the ReChord logo watermark centered at the bottom!
//! 2. `export_replay_story_png`: renders a crisp 1080×1920 PNG Replay Story Card with smooth
//!    TrueType text and the ReChord logo at the bottom.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use egui::{Color32, FontId};
use image::{Rgba, RgbaImage};

use crate::rechord_phase1::PlaybackFace;
use crate::rechord_phase2::format_streaming_flac_stem;
use crate::ui::rechord_faces::{
    generate_speaker_cone_rgba, generate_speaker_dome_cap_rgba, generate_speaker_frame_rgba,
    generate_vinyl_finish_rgba,
};

pub const STORY_W: u32 = 1080;
pub const STORY_H: u32 = 1920;
const FPS: u32 = 30;
const CLIP_SECS: u32 = 15;

const TONEARM_PNG: &[u8] = include_bytes!("../assets/quality/tonearm_flat.png");
const FLANGES_PNG: &[u8] = include_bytes!("../assets/quality/flanges_mechanism.png");
const SPEAKER_PAPER_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_paper.png");
const SPEAKER_WOVEN_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_woven.png");
const SPEAKER_ALU_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_aluminum.png");
const RECHORD_LOGO_PNG: &[u8] = include_bytes!("../assets/rechord_icon.png");

/// Pre-rasterized smooth TrueType text sprites captured from `egui::Context` right before export.
#[derive(Clone, Default)]
pub struct PreRenderedTextSprites {
    pub badge_img: Option<RgbaImage>,
    pub title_img: Option<RgbaImage>,
    pub artist_img: Option<RgbaImage>,
    pub brand_img: Option<RgbaImage>,
}

/// Rasterizes crisp anti-aliased TrueType text (full Unicode: Latin, CJK, Hangul, Tagalog, etc.)
/// directly from `egui`'s live font atlas into a tight `RgbaImage`!
pub fn rasterize_text_sprite(
    ctx: &egui::Context,
    text: &str,
    font: FontId,
    max_width: f32,
    color: Color32,
) -> Option<RgbaImage> {
    if text.trim().is_empty() {
        return None;
    }
    let galley = ctx.fonts_mut(|fv| fv.layout(text.to_owned(), font, Color32::WHITE, max_width));
    let atlas_img = ctx.fonts(|fv| fv.image());
    let aw = atlas_img.size[0];
    let ah = atlas_img.size[1];
    if aw == 0 || ah == 0 {
        return None;
    }
    let w = (galley.size().x.ceil() as u32).clamp(1, STORY_W);
    let h = (galley.size().y.ceil() as u32 + 6).clamp(1, 320);
    let mut out = RgbaImage::new(w, h);

    for row in &galley.rows {
        for gl in &row.row.glyphs {
            let uv = gl.uv_rect;
            if uv.is_nothing() {
                continue;
            }
            let dst_x0 = (row.pos.x + gl.pos.x + uv.offset.x).round() as i32;
            let dst_y0 = (row.pos.y + gl.pos.y + uv.offset.y).round() as i32;
            let dst_w = uv.size.x.round().max(1.0) as i32;
            let dst_h = uv.size.y.round().max(1.0) as i32;
            let u0 = uv.min[0] as f32;
            let v0 = uv.min[1] as f32;
            let uw = (uv.max[0].saturating_sub(uv.min[0])) as f32;
            let vh = (uv.max[1].saturating_sub(uv.min[1])) as f32;

            for dy in 0..dst_h {
                let py = dst_y0 + dy;
                if py < 0 || py >= h as i32 {
                    continue;
                }
                let sy = ((v0 + (dy as f32 + 0.5) / dst_h as f32 * vh) as usize).min(ah - 1);
                for dx in 0..dst_w {
                    let px = dst_x0 + dx;
                    if px < 0 || px >= w as i32 {
                        continue;
                    }
                    let sx = ((u0 + (dx as f32 + 0.5) / dst_w as f32 * uw) as usize).min(aw - 1);
                    let cov = atlas_img.pixels[sy * aw + sx].a();
                    if cov > 0 {
                        let a = ((cov as u32 * color.a() as u32) / 255) as u8;
                        blend_px_alpha(out.get_pixel_mut(px as u32, py as u32), Rgba([color.r(), color.g(), color.b(), a]));
                    }
                }
            }
        }
    }
    Some(out)
}

#[derive(Clone)]
pub struct StoryClipSpec {
    pub source_audio: PathBuf,
    pub cover_path: Option<PathBuf>,
    pub cover_url: Option<String>,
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
    pub speaker_color_mode: usize,
    pub title: String,
    pub artist: String,
    pub accent_rgb: [u8; 3],
    pub text_sprites: PreRenderedTextSprites,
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

/// Blits the ReChord icon + "ReChord" wordmark cleanly at the bottom of a 1080×1920 story frame!
fn blit_rechord_footer(img: &mut RgbaImage, brand_sprite: Option<&RgbaImage>) {
    let logo_sz = 52u32;
    let footer_y = 1812i32;
    let cx = STORY_W as i32 / 2;
    let logo = image::load_from_memory(RECHORD_LOGO_PNG)
        .ok()
        .map(|im| image::imageops::resize(&im.to_rgba8(), logo_sz, logo_sz, image::imageops::FilterType::Lanczos3));

    if let Some(bs) = brand_sprite {
        let gap = 14i32;
        let total_w = logo_sz as i32 + gap + bs.width() as i32;
        let x0 = cx - total_w / 2;
        if let Some(lg) = &logo {
            blit_over(img, lg, x0, footer_y - (logo_sz as i32 / 2));
        }
        blit_over(img, bs, x0 + logo_sz as i32 + gap, footer_y - (bs.height() as i32 / 2));
    } else {
        let text_w = 7 * 6 * 4;
        let total_w = logo_sz as i32 + 16 + text_w;
        let x0 = cx - total_w / 2;
        if let Some(lg) = &logo {
            blit_over(img, lg, x0, footer_y - (logo_sz as i32 / 2));
        }
        draw_text_fallback(img, x0 + logo_sz as i32 + 16, footer_y - 14, "RECHORD", 4, Rgba([255, 255, 255, 220]));
    }
}

/// Renders a 1080×1920 Replay Story PNG Summary Card with the ReChord logo watermark at bottom.
pub fn export_replay_story_png(spec: &ReplayCardSpec, downloads_dir: &Path) -> Result<PathBuf, String> {
    let dir = snippets_dir(downloads_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create Snippets folder: {e}"))?;
    let mut img = make_gradient_bg(STORY_W, STORY_H, spec.accent_rgb);

    fill_rounded_rect(&mut img, 90, 120, 900, 92, 46, Rgba([255, 255, 255, 28]));
    draw_text_centered_fallback(&mut img, STORY_W as i32 / 2, 152, &format!("RECHORD REPLAY '{} ", spec.year % 100), 6, Rgba([255, 255, 255, 245]));
    draw_text_centered_fallback(&mut img, STORY_W as i32 / 2, 290, &format!("YOUR {} IN MUSIC", spec.year), 8, Rgba([255, 255, 255, 255]));

    let cards = [
        ("TOTAL PLAYS", spec.total_plays.to_string()),
        ("MINUTES", spec.total_minutes.to_string()),
        ("ARTISTS", spec.unique_artists.to_string()),
    ];
    for (i, (lbl, val)) in cards.iter().enumerate() {
        let cx = 90 + (i as i32) * 310;
        fill_rounded_rect(&mut img, cx, 420, 280, 180, 24, Rgba([18, 22, 32, 195]));
        draw_text_centered_fallback(&mut img, cx + 140, 460, lbl, 3, Rgba([185, 195, 215, 230]));
        draw_text_centered_fallback(&mut img, cx + 140, 515, val, 7, Rgba([255, 255, 255, 255]));
    }

    fill_rounded_rect(&mut img, 90, 660, 900, 260, 28, Rgba([16, 20, 30, 205]));
    draw_text_fallback(&mut img, 140, 705, "TOP TRACK", 4, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 255]));
    draw_text_fallback(&mut img, 140, 755, &truncate_ascii(&spec.top_song, 26), 6, Rgba([255, 255, 255, 255]));
    draw_text_fallback(&mut img, 140, 835, &format!("TOP ARTIST: {}", truncate_ascii(&spec.top_artist, 24)), 4, Rgba([200, 210, 225, 235]));

    fill_rounded_rect(&mut img, 90, 970, 900, 720, 28, Rgba([14, 18, 26, 205]));
    draw_text_fallback(&mut img, 140, 1020, "TOP 5 TRACKS", 5, Rgba([255, 255, 255, 240]));
    for (idx, (title, artist, plays)) in spec.top_5.iter().take(5).enumerate() {
        let y = 1110 + (idx as i32) * 108;
        draw_text_fallback(&mut img, 140, y, &format!("#{}", idx + 1), 5, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 255]));
        draw_text_fallback(&mut img, 230, y, &truncate_ascii(title, 26), 4, Rgba([255, 255, 255, 245]));
        draw_text_fallback(&mut img, 230, y + 40, &format!("{}  ({} PLAYS)", truncate_ascii(artist, 20), plays), 3, Rgba([170, 180, 198, 220]));
    }

    blit_rechord_footer(&mut img, None);

    let out = dir.join(format!("ReChord Replay '{}' Summary.png", spec.year % 100));
    img.save(&out).map_err(|e| format!("Failed saving Replay PNG: {e}"))?;
    Ok(std::fs::canonicalize(&out).unwrap_or(out))
}

/// Renders a studio-quality 1080×1920 30fps 15-second animated MP4 clip matching the ACTUAL
/// active player face (`Poster`, `Vinyl`, `TapeReel`, or 2.5D `Speaker`) + smooth TrueType
/// typography + ReChord logo watermark at the bottom!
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

    // Load cover image from local disk cache OR fetch from URL fallback (for streaming/add-on tracks!)
    let cover_img: Option<RgbaImage> = spec
        .cover_path
        .as_ref()
        .and_then(|p| image::open(p).ok())
        .map(|im| im.to_rgba8())
        .or_else(|| {
            let url = spec.cover_url.as_deref()?;
            if !url.starts_with("http") {
                return None;
            }
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
            let bytes = rt
                .block_on(async {
                    let resp = reqwest::Client::new()
                        .get(url)
                        .timeout(std::time::Duration::from_secs(10))
                        .send()
                        .await
                        .ok()?;
                    resp.error_for_status().ok()?.bytes().await.ok()
                })?;
            image::load_from_memory(&bytes).ok().map(|im| im.to_rgba8())
        });

    // 1. Rich blurred album-art gradient background + top glass header + smooth TrueType title/artist + ReChord logo at bottom!
    let mut bg = make_gradient_bg(STORY_W, STORY_H, spec.accent_rgb);
    if let Some(cov) = &cover_img {
        let small = image::imageops::resize(cov, 90, 160, image::imageops::FilterType::Triangle);
        let blurred = image::imageops::blur(&small, 5.0);
        let full = image::imageops::resize(&blurred, STORY_W, STORY_H, image::imageops::FilterType::Triangle);
        for (dp, sp) in bg.pixels_mut().zip(full.pixels()) {
            dp[0] = ((sp[0] as u16 * 52 + dp[0] as u16 * 48) / 100) as u8;
            dp[1] = ((sp[1] as u16 * 52 + dp[1] as u16 * 48) / 100) as u8;
            dp[2] = ((sp[2] as u16 * 52 + dp[2] as u16 * 48) / 100) as u8;
            dp[3] = 255;
        }
    }

    // Subtle top pill
    let cx = STORY_W as i32 / 2;
    fill_rounded_rect(&mut bg, cx - 230, 108, 460, 62, 31, Rgba([255, 255, 255, 24]));
    if let Some(bs) = &spec.text_sprites.badge_img {
        blit_over(&mut bg, bs, cx - bs.width() as i32 / 2, 139 - bs.height() as i32 / 2);
    } else {
        draw_text_centered_fallback(&mut bg, cx, 128, &suffix.to_uppercase(), 3, Rgba([255, 255, 255, 235]));
    }

    // Smooth TrueType track title & artist (or fallback)
    if let Some(ts) = &spec.text_sprites.title_img {
        blit_over(&mut bg, ts, cx - ts.width() as i32 / 2, 1455);
    } else {
        draw_text_centered_fallback(&mut bg, cx, 1460, &truncate_ascii(&spec.title, 26), 6, Rgba([255, 255, 255, 255]));
    }
    if let Some(aspr) = &spec.text_sprites.artist_img {
        blit_over(&mut bg, aspr, cx - aspr.width() as i32 / 2, 1538);
    } else {
        draw_text_centered_fallback(&mut bg, cx, 1545, &truncate_ascii(&spec.artist, 34), 4, Rgba([210, 218, 232, 230]));
    }

    // ReChord Logo + Wordmark centered at the bottom!
    blit_rechord_footer(&mut bg, spec.text_sprites.brand_img.as_ref());

    // 2. Pre-build EXACT live player face textures ONCE before the 450-frame render loop!
    let vinyl_disc_img: Option<RgbaImage> = if spec.face == PlaybackFace::Vinyl {
        let dim = 680usize;
        let raw = generate_vinyl_finish_rgba(spec.vinyl_finish, spec.vinyl_base_rgb, dim, false);
        RgbaImage::from_raw(dim as u32, dim as u32, raw)
    } else {
        None
    };
    let flange_disc_img: Option<RgbaImage> = if spec.face == PlaybackFace::TapeReel {
        let dim = 420usize;
        let raw = generate_vinyl_finish_rgba(spec.vinyl_finish, spec.vinyl_base_rgb, dim, true);
        RgbaImage::from_raw(dim as u32, dim as u32, raw)
    } else {
        None
    };
    let tonearm_raw: Option<RgbaImage> = if spec.face == PlaybackFace::Vinyl && spec.photorealistic {
        image::load_from_memory(TONEARM_PNG).ok().map(|i| i.to_rgba8())
    } else {
        None
    };
    let flanges_img = if spec.face == PlaybackFace::TapeReel && spec.photorealistic {
        image::load_from_memory(FLANGES_PNG)
            .ok()
            .map(|i| image::imageops::resize(&i.to_rgba8(), 980, 551, image::imageops::FilterType::Lanczos3))
    } else {
        None
    };
    let spk_frame_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && !spec.photorealistic {
        let dim = 760usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_frame_rgba(dim))
    } else {
        None
    };
    let spk_cone_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker {
        let dim = 560usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_cone_rgba(spec.speaker_finish, spec.speaker_base_rgb, dim))
    } else {
        None
    };
    let spk_cap_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && !spec.photorealistic {
        let dim = 260usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_dome_cap_rgba(dim))
    } else {
        None
    };
    let spk_photo_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && spec.photorealistic {
        let bytes = match spec.speaker_finish % 3 {
            1 => SPEAKER_WOVEN_PNG,
            2 => SPEAKER_ALU_PNG,
            _ => SPEAKER_PAPER_PNG,
        };
        image::load_from_memory(bytes)
            .ok()
            .map(|i| image::imageops::resize(&i.to_rgba8(), 760, 760, image::imageops::FilterType::Lanczos3))
    } else {
        None
    };
    let cover_square = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 740, 740, image::imageops::FilterType::Lanczos3));
    let label_square = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 360, 360, image::imageops::FilterType::Lanczos3));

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
    let cy = 835i32;

    for f in 0..total_frames {
        let t = f as f32 / FPS as f32;
        let frac = f as f32 / total_frames as f32;
        let mut frame = bg.clone();

        match spec.face {
            PlaybackFace::Poster => {
                fill_rounded_rect(&mut frame, cx - 378, cy - 368, 756, 756, 36, Rgba([0, 0, 0, 120]));
                if let Some(cs) = &cover_square {
                    blit_rounded_over(&mut frame, cs, cx - 370, cy - 370, 30);
                } else {
                    fill_rounded_rect(&mut frame, cx - 370, cy - 370, 740, 740, 30, Rgba([38, 44, 58, 255]));
                }
            }
            PlaybackFace::Vinyl => {
                let disc_cx = cx - 44;
                let r = 340i32;
                let spin = t * (6.0 / 60.0) * std::f32::consts::TAU;
                fill_circle(&mut frame, disc_cx + 6, cy + 14, r + 4, Rgba([0, 0, 0, 110]));
                if let Some(vd) = &vinyl_disc_img {
                    blit_circle_rotated(&mut frame, vd, disc_cx, cy, r, spin);
                }
                let lbl_r = if spec.vinyl_finish == 12 { (r as f32 * 0.985) as i32 } else { (r as f32 * 0.365) as i32 };
                if let Some(lbl) = &label_square {
                    blit_circle_rotated(&mut frame, lbl, disc_cx, cy, lbl_r, spin);
                } else {
                    fill_circle(&mut frame, disc_cx, cy, lbl_r, Rgba([30, 32, 40, 255]));
                }
                fill_circle(&mut frame, disc_cx, cy, 15, Rgba([12, 13, 18, 255]));
                // Exact rotated photorealistic tonearm OR stylized curved brushed-aluminum arm!
                let arm_deg = 92.0 + frac * 18.0;
                if let Some(ta) = &tonearm_raw {
                    blit_tonearm_exact(&mut frame, ta, disc_cx as f32, cy as f32, r as f32, arm_deg);
                } else {
                    draw_stylized_tonearm(&mut frame, disc_cx as f32, cy as f32, r as f32, arm_deg);
                }
            }
            PlaybackFace::TapeReel => {
                let spin = t * 1.45;
                let tape_c = if spec.cassette_brown_tape { Rgba([112, 72, 44, 255]) } else { Rgba([20, 22, 28, 255]) };
                if let Some(fl) = &flanges_img {
                    let ox = cx - fl.width() as i32 / 2;
                    let oy = cy - fl.height() as i32 / 2;
                    blit_over(&mut frame, fl, ox, oy);
                    let lx = ox + (745 * fl.width() as i32 / 2720);
                    let rx = ox + (1934 * fl.width() as i32 / 2720);
                    let spool_r = (470 * fl.width() as i32 / 2720).max(80);
                    draw_real_reel_flange(&mut frame, flange_disc_img.as_ref(), label_square.as_ref(), lx, cy - 2, spool_r, spin, tape_c, spec.cassette_full_art);
                    draw_real_reel_flange(&mut frame, flange_disc_img.as_ref(), label_square.as_ref(), rx, cy - 2, spool_r, spin, tape_c, spec.cassette_full_art);
                } else {
                    // Exact stylized diagonal open-reel deck matching live UI!
                    let reel_r = 212i32;
                    let sup_x = cx - (0.82 * reel_r as f32) as i32;
                    let sup_y = cy + (0.72 * reel_r as f32) as i32;
                    let tak_x = cx + (0.82 * reel_r as f32) as i32;
                    let tak_y = cy - (0.72 * reel_r as f32) as i32;
                    let r1 = (cx - (1.56 * reel_r as f32) as i32, cy - (0.26 * reel_r as f32) as i32);
                    let r2 = (cx - (0.86 * reel_r as f32) as i32, cy - (0.54 * reel_r as f32) as i32);
                    let r3 = (cx - (0.44 * reel_r as f32) as i32, cy - (1.48 * reel_r as f32) as i32);
                    draw_thick_line(&mut frame, sup_x - (reel_r as f32 * 0.85) as i32, sup_y - 24, r1.0 - 22, r1.1, 7, tape_c);
                    draw_thick_line(&mut frame, r1.0, r1.1 - 22, r2.0, r2.1 + 22, 7, tape_c);
                    draw_thick_line(&mut frame, r2.0 + 18, r2.1 - 10, r3.0 - 18, r3.1 + 10, 7, tape_c);
                    draw_thick_line(&mut frame, r3.0, r3.1 - 22, tak_x - 52, tak_y - (reel_r as f32 * 0.84) as i32, 7, tape_c);
                    // Exact v1.18 tilted 2-screw silver/brass playback head + dual green/red LED block
                    let hx = (r2.0 + r3.0) / 2;
                    let hy = (r2.1 + r3.1) / 2;
                    fill_rounded_rect(&mut frame, hx - 42, hy - 26, 44, 52, 5, Rgba([132, 138, 150, 255]));
                    fill_circle(&mut frame, hx - 26, hy - 12, 4, Rgba([28, 32, 38, 255]));
                    fill_circle(&mut frame, hx - 26, hy + 12, 4, Rgba([28, 32, 38, 255]));
                    fill_rounded_rect(&mut frame, hx + 2, hy - 24, 30, 48, 4, Rgba([24, 26, 32, 255]));
                    fill_rounded_rect(&mut frame, hx + 4, hy - 17, 19, 34, 3, Rgba([220, 186, 128, 255]));
                    fill_rounded_rect(&mut frame, hx - 18, hy - 68, 44, 24, 4, Rgba([22, 24, 30, 255]));
                    fill_circle(&mut frame, hx - 6, hy - 56, 7, Rgba([46, 232, 118, 255]));
                    fill_circle(&mut frame, hx + 12, hy - 56, 6, Rgba([132, 38, 42, 255]));
                    for (rx, ry) in [r1, r2, r3] {
                        fill_circle(&mut frame, rx, ry, 26, Rgba([206, 212, 224, 255]));
                        fill_circle(&mut frame, rx, ry, 8, Rgba([24, 26, 32, 255]));
                        for pk in 0..3 {
                            let pa = spin * 1.4 + pk as f32 * (std::f32::consts::TAU / 3.0);
                            let px = rx + (pa.cos() * 15.0) as i32;
                            let py = ry + (pa.sin() * 15.0) as i32;
                            fill_circle(&mut frame, px, py, 4, Rgba([36, 40, 48, 255]));
                        }
                    }
                    fill_circle(&mut frame, sup_x + 6, sup_y + 12, reel_r + 6, Rgba([0, 0, 0, 100]));
                    fill_circle(&mut frame, tak_x + 6, tak_y + 12, reel_r + 6, Rgba([0, 0, 0, 100]));
                    draw_real_reel_flange(&mut frame, flange_disc_img.as_ref(), label_square.as_ref(), sup_x, sup_y, reel_r, spin, tape_c, spec.cassette_full_art);
                    draw_real_reel_flange(&mut frame, flange_disc_img.as_ref(), label_square.as_ref(), tak_x, tak_y, reel_r, spin, tape_c, spec.cassette_full_art);
                }
            }
            PlaybackFace::Speaker => {
                // Exact v1.18 2.5D Speaker (stationary 8-screw frame, moving cone, inside-out ripples, matte-black 3D dome cap — NO cover screen!)
                let base_r = 380i32;
                let beat = ((t * 4.2).sin().abs().powf(3.0) * 0.85 + (t * 8.4).sin().abs().powf(4.0) * 0.25).clamp(0.0, 1.0);
                let cone_r = ((base_r as f32 * 0.72) * (1.0 + 0.068 * beat)) as i32;
                let cap_r = ((base_r as f32 * 0.305) * (1.0 + 0.085 * beat)) as i32;

                fill_circle(&mut frame, cx + 8, cy + 20, base_r + 16, Rgba([0, 0, 0, 75]));

                if let Some(sp) = &spk_photo_img {
                    blit_over(&mut frame, sp, cx - base_r, cy - base_r);
                } else {
                    fill_circle(&mut frame, cx, cy, (base_r as f32 * 0.86) as i32, Rgba([22, 24, 30, 255]));
                    if let Some(cone) = &spk_cone_img {
                        let d = (cone_r * 2).max(120) as u32;
                        let scaled = image::imageops::resize(cone, d, d, image::imageops::FilterType::Triangle);
                        blit_over(&mut frame, &scaled, cx - cone_r, cy - cone_r);
                    }
                    if let Some(fr) = &spk_frame_img {
                        blit_over(&mut frame, fr, cx - base_r, cy - base_r);
                    }
                }

                let rip_age = (t * 1.75).fract();
                let rip_r = cap_r + ((cone_r - cap_r - 8).max(12) as f32 * rip_age) as i32;
                let rip_a = (((1.0 - rip_age).powi(2)) * 165.0) as u8;
                draw_ring(&mut frame, cx, cy, rip_r, 4, Rgba([255, 255, 255, rip_a]));

                if let Some(cap) = &spk_cap_img {
                    let cd = (cap_r * 2).max(80) as u32;
                    let scaled_cap = image::imageops::resize(cap, cd, cd, image::imageops::FilterType::Triangle);
                    blit_over(&mut frame, &scaled_cap, cx - cap_r, cy - cap_r);
                }

                // Recessed inner-bezel 280° progress arc with glowing white knob!
                let arc_r = (base_r as f32 * 0.902) as i32;
                draw_arc(&mut frame, cx, cy, arc_r, 130.0, 410.0, 5, Rgba([255, 255, 255, 48]));
                draw_arc(&mut frame, cx, cy, arc_r, 130.0, 130.0 + 280.0 * frac, 6, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 245]));
                let ka = (130.0 + 280.0 * frac).to_radians();
                let kx = cx + (ka.cos() * arc_r as f32) as i32;
                let ky = cy + (ka.sin() * arc_r as f32) as i32;
                fill_circle(&mut frame, kx, ky, 14, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 140]));
                fill_circle(&mut frame, kx, ky, 9, Rgba([255, 255, 255, 255]));
            }
        }

        // Animated 15-second progress bar (for Poster/Vinyl/Tape; Speaker uses its inner bezel ring!)
        if spec.face != PlaybackFace::Speaker {
            fill_rounded_rect(&mut frame, 140, 1655, 800, 12, 6, Rgba([255, 255, 255, 50]));
            let pw = ((800.0 * frac).round() as i32).max(12);
            fill_rounded_rect(&mut frame, 140, 1655, pw, 12, 6, Rgba([spec.accent_rgb[0], spec.accent_rgb[1], spec.accent_rgb[2], 255]));
        }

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
    Ok(std::fs::canonicalize(&out_mp4).unwrap_or(out_mp4))
}

fn draw_real_reel_flange(
    dst: &mut RgbaImage,
    flange: Option<&RgbaImage>,
    cover: Option<&RgbaImage>,
    cx: i32,
    cy: i32,
    r: i32,
    spin: f32,
    tape_c: Rgba<u8>,
    full_art: bool,
) {
    fill_circle(dst, cx, cy, (r as f32 * 1.03) as i32, Rgba([52, 56, 64, 255]));
    if let Some(fl) = flange {
        blit_circle_rotated(dst, fl, cx, cy, r, spin);
    } else {
        fill_circle(dst, cx, cy, r, Rgba([180, 190, 206, 255]));
    }
    if full_art
        && let Some(cov) = cover
    {
        blit_circle_rotated(dst, cov, cx, cy, (r as f32 * 0.93) as i32, spin);
    } else if !full_art {
        fill_circle(dst, cx, cy, (r as f32 * 0.72) as i32, tape_c);
        for k in 0..3 {
            let a = spin + k as f32 * (std::f32::consts::TAU / 3.0);
            let x2 = cx + (a.cos() * r as f32 * 0.90) as i32;
            let y2 = cy + (a.sin() * r as f32 * 0.90) as i32;
            draw_thick_line(dst, cx, cy, x2, y2, (r as f32 * 0.14) as i32, Rgba([206, 214, 226, 235]));
        }
    }
    fill_circle(dst, cx, cy, (r as f32 * 0.15) as i32, Rgba([196, 202, 214, 255]));
    fill_circle(dst, cx, cy, (r as f32 * 0.085) as i32, Rgba([18, 20, 24, 255]));
}

/// Uniform-scale rotated blit of `tonearm_flat.png` matching live `paint_tonearm()` kinematics!
fn blit_tonearm_exact(dst: &mut RgbaImage, src: &RgbaImage, disc_cx: f32, disc_cy: f32, r: f32, angle_deg: f32) {
    let pivot_x = disc_cx + 0.96 * r;
    let pivot_y = disc_cy - 0.82 * r;
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let sty_x = pivot_x + 1.408 * r * cos_t - 0.152 * r * sin_t;
    let sty_y = pivot_y + 1.408 * r * sin_t + 0.152 * r * cos_t;

    let img_w = src.width() as f32;
    let img_h = src.height() as f32;
    let piv_ix = 1349.0 * (img_w / 2720.0);
    let piv_iy = 320.0 * (img_h / 1530.0);
    let sty_ix = 1203.0 * (img_w / 2720.0);
    let sty_iy = 1447.0 * (img_h / 1530.0);

    let ivx = sty_ix - piv_ix;
    let ivy = sty_iy - piv_iy;
    let wvx = sty_x - pivot_x;
    let wvy = sty_y - pivot_y;
    let scale = (wvx * wvx + wvy * wvy).sqrt() / (ivx * ivx + ivy * ivy).sqrt().max(1.0);
    let rot = wvy.atan2(wvx) - ivy.atan2(ivx);
    let (sin_r, cos_r) = (-rot).sin_cos();
    let inv_s = 1.0 / scale.max(1e-4);

    // Bounding box around pivot & stylus
    let x0 = ((pivot_x.min(sty_x) - r * 0.65) as i32).max(0);
    let x1 = ((pivot_x.max(sty_x) + r * 0.65) as i32).min(dst.width() as i32 - 1);
    let y0 = ((pivot_y.min(sty_y) - r * 0.45) as i32).max(0);
    let y1 = ((pivot_y.max(sty_y) + r * 0.45) as i32).min(dst.height() as i32 - 1);

    for py in y0..=y1 {
        let dy = py as f32 - pivot_y;
        for px in x0..=x1 {
            let dx = px as f32 - pivot_x;
            let sx = (dx * cos_r - dy * sin_r) * inv_s + piv_ix;
            let sy = (dx * sin_r + dy * cos_r) * inv_s + piv_iy;
            if sx >= 0.0 && sx < img_w && sy >= 0.0 && sy < img_h {
                let sp = *src.get_pixel(sx as u32, sy as u32);
                if sp[3] > 2 {
                    blend_px(dst.get_pixel_mut(px as u32, py as u32), sp);
                }
            }
        }
    }
}

fn draw_stylized_tonearm(dst: &mut RgbaImage, disc_cx: f32, disc_cy: f32, r: f32, angle_deg: f32) {
    let pivot_x = disc_cx + 0.96 * r;
    let pivot_y = disc_cy - 0.82 * r;
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let to_w = |u: f32, v: f32| ((pivot_x + u * cos_t - v * sin_t) as i32, (pivot_y + u * sin_t + v * cos_t) as i32);

    draw_thick_line(
        dst,
        (pivot_x - 0.02 * r) as i32,
        (pivot_y - 0.04 * r) as i32,
        (pivot_x - 0.08 * r) as i32,
        (pivot_y + 0.16 * r) as i32,
        (0.22 * r) as i32,
        Rgba([28, 29, 34, 255]),
    );
    fill_circle(dst, pivot_x as i32, pivot_y as i32, (0.150 * r) as i32, Rgba([130, 134, 142, 255]));
    fill_circle(dst, pivot_x as i32, pivot_y as i32, (0.145 * r) as i32, Rgba([218, 222, 228, 255]));
    fill_circle(dst, pivot_x as i32, pivot_y as i32, (0.045 * r) as i32, Rgba([44, 48, 56, 255]));

    let cw0 = to_w(-0.05 * r, 0.0);
    let cw1 = to_w(-0.19 * r, 0.0);
    let cw2 = to_w(-0.15 * r, 0.0);
    draw_thick_line(dst, cw0.0, cw0.1, cw1.0, cw1.1, (0.085 * r) as i32, Rgba([188, 192, 200, 255]));
    draw_thick_line(dst, cw2.0, cw2.1, cw1.0, cw1.1, (0.095 * r) as i32, Rgba([235, 238, 242, 255]));

    let elb = to_w(1.06 * r, 0.0);
    let col = to_w(1.22 * r, 0.075 * r);
    let tip = to_w(1.38 * r, 0.140 * r);
    let tw = (0.036 * r) as i32;
    draw_thick_line(dst, pivot_x as i32 + 5, pivot_y as i32 + 8, elb.0 + 5, elb.1 + 8, tw, Rgba([0, 0, 0, 95]));
    draw_thick_line(dst, elb.0 + 5, elb.1 + 8, col.0 + 5, col.1 + 8, tw, Rgba([0, 0, 0, 95]));
    draw_thick_line(dst, pivot_x as i32, pivot_y as i32, elb.0, elb.1, tw, Rgba([214, 218, 225, 255]));
    draw_thick_line(dst, elb.0, elb.1, col.0, col.1, tw, Rgba([214, 218, 225, 255]));
    let hl0 = to_w(0.08 * r, -0.008 * r);
    let hl1 = to_w(1.04 * r, -0.008 * r);
    draw_thick_line(dst, hl0.0, hl0.1, hl1.0, hl1.1, (tw / 3).max(2), Rgba([248, 250, 255, 255]));

    draw_thick_line(dst, col.0, col.1, tip.0, tip.1, (0.105 * r) as i32, Rgba([24, 25, 29, 255]));
    let dx = (tip.0 - col.0) as f32;
    let dy = (tip.1 - col.1) as f32;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let la_x = (col.0 as f32 + ux * (0.05 * r) - px * (0.048 * r)) as i32;
    let la_y = (col.1 as f32 + uy * (0.05 * r) - py * (0.048 * r)) as i32;
    let lb_x = (la_x as f32 - px * (0.065 * r) + ux * (0.04 * r)) as i32;
    let lb_y = (la_y as f32 - py * (0.065 * r) + uy * (0.04 * r)) as i32;
    draw_thick_line(dst, la_x, la_y, lb_x, lb_y, 4, Rgba([210, 214, 220, 255]));
    let sm_x = col.0 as f32 + dx * 0.45;
    let sm_y = col.1 as f32 + dy * 0.45;
    for sign in [-1.0_f32, 1.0] {
        fill_circle(dst, (sm_x + px * (0.022 * r) * sign) as i32, (sm_y + py * (0.022 * r) * sign) as i32, (0.013 * r).max(3.0) as i32, Rgba([225, 228, 236, 255]));
    }
    fill_circle(dst, (tip.0 as f32 + ux * (0.032 * r)) as i32, (tip.1 as f32 + uy * (0.032 * r)) as i32, (0.017 * r).max(4.0) as i32, Rgba([238, 240, 246, 255]));
}

fn draw_ring(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, thick: i32, col: Rgba<u8>) {
    if col[3] == 0 || r <= 0 {
        return;
    }
    let steps = (r * 3).clamp(48, 240);
    for i in 0..steps {
        let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let x = cx + (a.cos() * r as f32) as i32;
        let y = cy + (a.sin() * r as f32) as i32;
        fill_circle(img, x, y, (thick / 2).max(1), col);
    }
}

fn draw_arc(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, start_deg: f32, end_deg: f32, thick: i32, col: Rgba<u8>) {
    if end_deg <= start_deg || col[3] == 0 {
        return;
    }
    let steps = (((end_deg - start_deg) * 0.8).ceil() as i32).max(12);
    for i in 0..=steps {
        let a = (start_deg + (end_deg - start_deg) * (i as f32 / steps as f32)).to_radians();
        let x = cx + (a.cos() * r as f32) as i32;
        let y = cy + (a.sin() * r as f32) as i32;
        fill_circle(img, x, y, (thick / 2).max(1), col);
    }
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

fn blend_px_alpha(dst: &mut Rgba<u8>, src: Rgba<u8>) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    let da = dst[3] as u32;
    let out_a = sa + (da * (255 - sa)) / 255;
    if out_a == 0 {
        return;
    }
    dst[0] = ((src[0] as u32 * sa + dst[0] as u32 * da * (255 - sa) / 255) / out_a) as u8;
    dst[1] = ((src[1] as u32 * sa + dst[1] as u32 * da * (255 - sa) / 255) / out_a) as u8;
    dst[2] = ((src[2] as u32 * sa + dst[2] as u32 * da * (255 - sa) / 255) / out_a) as u8;
    dst[3] = out_a.min(255) as u8;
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

fn blit_rounded_over(dst: &mut RgbaImage, src: &RgbaImage, ox: i32, oy: i32, rad: i32) {
    let w = src.width() as i32;
    let h = src.height() as i32;
    let rad = rad.min(w / 2).min(h / 2);
    for sy in 0..h {
        let dy = oy + sy;
        if dy < 0 || dy >= dst.height() as i32 {
            continue;
        }
        let ry = if sy < rad { rad - sy } else if sy > h - 1 - rad { sy - (h - 1 - rad) } else { 0 };
        for sx in 0..w {
            let dx = ox + sx;
            if dx < 0 || dx >= dst.width() as i32 {
                continue;
            }
            let rx = if sx < rad { rad - sx } else if sx > w - 1 - rad { sx - (w - 1 - rad) } else { 0 };
            if rx * rx + ry * ry <= rad * rad {
                blend_px(dst.get_pixel_mut(dx as u32, dy as u32), *src.get_pixel(sx as u32, sy as u32));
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

fn draw_text_centered_fallback(img: &mut RgbaImage, cx: i32, y: i32, text: &str, scale: i32, col: Rgba<u8>) {
    let w = (text.len() as i32) * 6 * scale;
    draw_text_fallback(img, cx - w / 2, y, text, scale, col);
}

fn draw_text_fallback(img: &mut RgbaImage, mut x: i32, y: i32, text: &str, scale: i32, col: Rgba<u8>) {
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
        let dir = std::env::temp_dir().join("rechord-wave5-replay-png-test");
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
