//! 1080×1920 9:16 Story Share Exporters (Wave 8 — 1:1 Approved v1.18 Presentation):
//! 1. `export_story_snippet_mp4`: renders 450 animated RGBA frames (15s @ 30fps) matching all 6
//!    approved v1.18 Share outputs (Vinyl, Tape Deck, Speaker × Simple & Photorealistic) + Poster:
//!    - Off-edge hero framing (left-bleed Vinyl, diagonal dual-reel Tape Deck, left-bleed or whole Speaker)
//!    - Unified bottom HUD: smooth dark vignette, left-aligned Title, Artist, "Playing from …" source,
//!      live time-synced lyric preview line with trailing chevron, horizontal bar with white thumb knob,
//!      8-button vertical frosted glass media rail with accent-tinted vector icons, and clean monochrome
//!      white ReChord mark + wordmark at bottom center (NO top mode pill, NO Speaker rim arc!).
//! 2. `export_replay_story_png`: renders a crisp 1080×1920 PNG Replay Story Summary Card.

use std::f32::consts::TAU;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use egui::{Color32, FontId};
use image::{Rgba, RgbaImage};

use crate::rechord_phase1::PlaybackFace;
use crate::rechord_phase2::format_streaming_flac_stem;
use crate::ui::rechord_faces::{
    RIPPLE_DUR_SECS, SpeakerPhotoLayer, SpeakerPhysicsState, extract_clean_tape_mechanism_rgba,
    extract_speaker_photo_layer_rgba, generate_speaker_cone_rgba, generate_speaker_dome_cap_rgba,
    generate_speaker_frame_rgba, generate_speaker_surround_rgba, generate_vinyl_finish_rgba,
};

pub const STORY_W: u32 = 1080;
pub const STORY_H: u32 = 1920;
const FPS: u32 = 30;
const CLIP_SECS: u32 = 15;

const TONEARM_PNG: &[u8] = include_bytes!("../assets/quality/tonearm_flat.png");
const SPEAKER_PAPER_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_paper.png");
const SPEAKER_WOVEN_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_woven.png");
const SPEAKER_ALU_PNG: &[u8] = include_bytes!("../assets/quality/speaker_photo_aluminum.png");
const RECHORD_ICON_SRC_PNG: &[u8] = include_bytes!("../assets/rechord_icon.png");

/// A pre-rasterized timed lyric line sprite for live 15-second lyric sync inside Share MP4s.
#[derive(Clone)]
pub struct TimedLyricSprite {
    pub start_secs: f64,
    pub sprite: RgbaImage,
}

/// Pre-rasterized smooth TrueType text sprites captured from `egui::Context` right before export.
#[derive(Clone, Default)]
pub struct PreRenderedTextSprites {
    pub title_img: Option<RgbaImage>,
    pub artist_img: Option<RgbaImage>,
    pub source_img: Option<RgbaImage>,
    pub brand_img: Option<RgbaImage>,
    pub timed_lyrics: Vec<TimedLyricSprite>,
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
    pub speaker_whole_view: bool,
    pub speaker_center_album_art: bool,
    pub liked: bool,
    pub title: String,
    pub artist: String,
    pub source_label: String,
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

fn build_white_rechord_mark(target_h: u32) -> Option<RgbaImage> {
    let rgba = image::load_from_memory(RECHORD_ICON_SRC_PNG).ok()?.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    let mut mask = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let p = rgba.get_pixel(x, y);
            let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            let m = ((lum - 85.0) / 90.0).clamp(0.0, 1.0) * (p[3] as f32 / 255.0);
            let a = (m * 238.0).clamp(0.0, 255.0) as u8;
            if a > 12 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            mask.put_pixel(x, y, Rgba([250, 252, 255, a]));
        }
    }
    if max_x <= min_x || max_y <= min_y {
        return None;
    }
    let cw = max_x - min_x + 1;
    let ch = max_y - min_y + 1;
    let cropped = image::imageops::crop_imm(&mask, min_x, min_y, cw, ch).to_image();
    let target_w = ((cw as f32 / ch as f32) * target_h as f32).round().max(1.0) as u32;
    Some(image::imageops::resize(&cropped, target_w, target_h, image::imageops::FilterType::Lanczos3))
}

fn blit_rechord_footer(img: &mut RgbaImage, brand_sprite: Option<&RgbaImage>) {
    let logo_h = 34u32;
    let footer_y = 1838i32;
    let cx = STORY_W as i32 / 2;
    let logo = build_white_rechord_mark(logo_h);
    let lw = logo.as_ref().map(|l| l.width() as i32).unwrap_or(0);
    if let Some(bs) = brand_sprite {
        let gap = 12i32;
        let total_w = lw + gap + bs.width() as i32;
        let x0 = cx - total_w / 2;
        if let Some(lg) = &logo {
            blit_over_alpha(img, lg, x0, footer_y - (logo_h as i32 / 2));
        }
        blit_over_alpha(img, bs, x0 + lw + gap, footer_y - (bs.height() as i32 / 2) + 2);
    } else {
        let text_w = 7 * 6 * 4;
        let total_w = lw + 14 + text_w;
        let x0 = cx - total_w / 2;
        if let Some(lg) = &logo {
            blit_over_alpha(img, lg, x0, footer_y - (logo_h as i32 / 2));
        }
        draw_text_fallback_alpha(img, x0 + lw + 14, footer_y - 12, "RECHORD", 4, Rgba([245, 247, 252, 225]));
    }
}

/// Renders a 1080×1920 Replay Story PNG Summary Card with the clean monochrome ReChord mark at bottom.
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

/// Renders a 1:1 approved v1.18 1080×1920 30fps 15-second animated MP4 Share Clip matching
/// the exact active player face (`Poster`, `Vinyl`, `Tape Deck`, `Speaker` × Simple / Photorealistic)
/// with the 8-button frosted glass media rail, bottom-left HUD + live synced lyrics + thumb-knob
/// progress bar, and clean monochrome white ReChord watermark at bottom center!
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

    // Load cover image from local disk cache OR fetch from URL fallback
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
            let bytes = rt.block_on(async {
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

    // 1. Rich atmospheric blurred cover backdrop (matching v1.18 approved clips!)
    let mut bg = make_gradient_bg(STORY_W, STORY_H, spec.accent_rgb);
    if let Some(cov) = &cover_img {
        let small = image::imageops::resize(cov, 96, 170, image::imageops::FilterType::Triangle);
        let blurred = image::imageops::blur(&small, 4.5);
        let full = image::imageops::resize(&blurred, STORY_W, STORY_H, image::imageops::FilterType::Triangle);
        for (dp, sp) in bg.pixels_mut().zip(full.pixels()) {
            dp[0] = ((sp[0] as u16 * 56 + dp[0] as u16 * 44) / 100) as u8;
            dp[1] = ((sp[1] as u16 * 56 + dp[1] as u16 * 44) / 100) as u8;
            dp[2] = ((sp[2] as u16 * 56 + dp[2] as u16 * 44) / 100) as u8;
            dp[3] = 255;
        }
    }

    // 2. Pre-build EXACT live player face textures ONCE before the 450-frame render loop!
    let vinyl_disc_img: Option<RgbaImage> = if spec.face == PlaybackFace::Vinyl {
        let dim = 1120usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_vinyl_finish_rgba(spec.vinyl_finish, spec.vinyl_base_rgb, dim, false))
    } else {
        None
    };
    let flange_disc_img: Option<RgbaImage> = if spec.face == PlaybackFace::TapeReel {
        let dim = 860usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_vinyl_finish_rgba(spec.vinyl_finish, spec.vinyl_base_rgb, dim, true))
    } else {
        None
    };
    let tonearm_raw: Option<RgbaImage> = if spec.face == PlaybackFace::Vinyl && spec.photorealistic {
        image::load_from_memory(TONEARM_PNG).ok().map(|i| i.to_rgba8())
    } else {
        None
    };
    let flanges_mech_crop: Option<RgbaImage> = if spec.face == PlaybackFace::TapeReel && spec.photorealistic {
        extract_clean_tape_mechanism_rgba(true).and_then(|(raw, w, h)| RgbaImage::from_raw(w, h, raw))
    } else {
        None
    };
    let spk_r_px: u32 = if spec.speaker_whole_view { 410 } else { 690 };
    let spk_frame_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && !spec.photorealistic {
        let dim = (spk_r_px * 2) as usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_frame_rgba(dim))
    } else {
        None
    };
    let spk_surr_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && !spec.photorealistic {
        let dim = ((spk_r_px as f32 * 0.892 * 2.0).round() as usize).max(320);
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_surround_rgba(dim))
    } else {
        None
    };
    let spk_cone_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && !spec.photorealistic {
        let dim = ((spk_r_px as f32 * 0.78) as u32 * 2).min(1024) as usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_cone_rgba(spec.speaker_finish, spec.speaker_base_rgb, dim))
    } else {
        None
    };
    let spk_cap_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && (!spec.speaker_center_album_art || cover_img.is_none()) {
        let dim = 320usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_dome_cap_rgba(dim))
    } else {
        None
    };
    let spk_photo_surr: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && spec.photorealistic {
        let dim = ((spk_r_px as f32 * 2.0 / 0.973) as u32).min(1440) as usize;
        extract_speaker_photo_layer_rgba(SPEAKER_PAPER_PNG, dim, SpeakerPhotoLayer::Surround)
            .and_then(|raw| RgbaImage::from_raw(dim as u32, dim as u32, raw))
    } else {
        None
    };
    let spk_photo_frame: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && spec.photorealistic {
        let dim = ((spk_r_px as f32 * 2.0 / 0.973) as u32).min(1440) as usize;
        extract_speaker_photo_layer_rgba(SPEAKER_PAPER_PNG, dim, SpeakerPhotoLayer::OuterFrame)
            .and_then(|raw| RgbaImage::from_raw(dim as u32, dim as u32, raw))
    } else {
        None
    };
    let spk_photo_cone: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && spec.photorealistic {
        let bytes = match spec.speaker_finish % 3 {
            1 => SPEAKER_WOVEN_PNG,
            2 => SPEAKER_ALU_PNG,
            _ => SPEAKER_PAPER_PNG,
        };
        let dim = ((spk_r_px as f32 * 2.0 / 0.973) as u32).min(1024) as usize;
        extract_speaker_photo_layer_rgba(bytes, dim, SpeakerPhotoLayer::Cone).and_then(|raw| {
            let mut img = RgbaImage::from_raw(dim as u32, dim as u32, raw)?;
            if spec.speaker_color_mode != 0 {
                let tr = (spec.speaker_base_rgb[0] as u32 * 65 + 255 * 35) / 100;
                let tg = (spec.speaker_base_rgb[1] as u32 * 65 + 255 * 35) / 100;
                let tb = (spec.speaker_base_rgb[2] as u32 * 65 + 255 * 35) / 100;
                for p in img.pixels_mut() {
                    if p[3] > 0 {
                        p[0] = ((p[0] as u32 * tr) / 255) as u8;
                        p[1] = ((p[1] as u32 * tg) / 255) as u8;
                        p[2] = ((p[2] as u32 * tb) / 255) as u8;
                    }
                }
            }
            Some(img)
        })
    } else {
        None
    };
    let cover_square = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 820, 820, image::imageops::FilterType::Lanczos3));
    let label_large = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 920, 920, image::imageops::FilterType::Lanczos3));
    let label_cap = cover_img
        .as_ref()
        .map(|c| image::imageops::resize(c, 520, 520, image::imageops::FilterType::Lanczos3));

    // Pre-build static HUD overlay (bottom dark vignette + 8-button frosted glass media rail +
    // bottom-left title/artist/source + clean monochrome white ReChord watermark!)
    let mut hud_overlay = RgbaImage::new(STORY_W, STORY_H);
    paint_bottom_vignette(&mut hud_overlay);
    paint_share_side_rail(&mut hud_overlay, spec.accent_rgb, spec.liked);
    if let Some(ts) = &spec.text_sprites.title_img {
        blit_over_alpha(&mut hud_overlay, ts, 54, 1510);
    } else {
        draw_text_fallback_alpha(&mut hud_overlay, 54, 1518, &truncate_ascii(&spec.title, 26), 5, Rgba([255, 255, 255, 255]));
    }
    if let Some(aspr) = &spec.text_sprites.artist_img {
        blit_over_alpha(&mut hud_overlay, aspr, 54, 1574);
    } else {
        draw_text_fallback_alpha(&mut hud_overlay, 54, 1582, &truncate_ascii(&spec.artist, 32), 4, Rgba([218, 224, 234, 225]));
    }
    if let Some(sspr) = &spec.text_sprites.source_img {
        blit_over_alpha(&mut hud_overlay, sspr, 54, 1622);
    } else {
        draw_text_fallback_alpha(&mut hud_overlay, 54, 1628, &truncate_ascii(&spec.source_label, 36), 3, Rgba([180, 188, 204, 185]));
    }
    blit_rechord_footer(&mut hud_overlay, spec.text_sprites.brand_img.as_ref());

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
    let mut spk_phys = SpeakerPhysicsState::default();
    // Extract the EXACT 15-second track audio's 28–175 Hz bass envelope via FFmpeg so Speaker Share
    // reacts 1:1 to the real kick drums & bassline just like the live music player!
    let clip_bass: Vec<f32> = if spec.face == PlaybackFace::Speaker {
        let env = extract_clip_bass_envelope(ffmpeg_bin, &spec.source_audio, spec.start_secs.max(0.0), total_frames as usize);
        if let Some(&b0) = env.first() {
            let pk = b0.max(0.15);
            let norm = b0 / pk;
            spk_phys.beat_peak = pk;
            spk_phys.beat_slow = norm;
            spk_phys.beat_avg = norm;
            spk_phys.beat_level = norm;
            spk_phys.beat_last = norm;
        }
        env
    } else {
        Vec::new()
    };

    for f in 0..total_frames {
        let t = f as f32 / FPS as f32;
        let frac = f as f32 / total_frames as f32;
        let song_t = spec.start_secs + t as f64;
        let mut frame = bg.clone();

        match spec.face {
            PlaybackFace::Poster => {
                let cx = STORY_W as i32 / 2;
                let cy = 780i32;
                fill_rounded_rect(&mut frame, cx - 418, cy - 404, 836, 836, 36, Rgba([0, 0, 0, 125]));
                if let Some(cs) = &cover_square {
                    blit_rounded_over(&mut frame, cs, cx - 410, cy - 410, 30);
                } else {
                    fill_rounded_rect(&mut frame, cx - 410, cy - 410, 820, 820, 30, Rgba([38, 44, 58, 255]));
                }
            }
            PlaybackFace::Vinyl => {
                // Approved v1.18 off-edge left-bleed hero Vinyl framing (`cx = 315, cy = 710, r = 560`)!
                let disc_cx = 315i32;
                let disc_cy = 710i32;
                let r = 560i32;
                let spin = t * (6.0 / 60.0) * TAU;
                fill_circle(&mut frame, disc_cx + 12, disc_cy + 26, r + 10, Rgba([0, 0, 0, 105]));
                if let Some(vd) = &vinyl_disc_img {
                    blit_circle_rotated(&mut frame, vd, disc_cx, disc_cy, r, spin);
                }
                let lbl_r = if spec.vinyl_finish == 12 { (r as f32 * 0.985) as i32 } else { (r as f32 * 0.365) as i32 };
                if let Some(lbl) = &label_large {
                    blit_circle_rotated(&mut frame, lbl, disc_cx, disc_cy, lbl_r, spin);
                } else {
                    fill_circle(&mut frame, disc_cx, disc_cy, lbl_r, Rgba([30, 32, 40, 255]));
                }
                if spec.vinyl_finish == 12 {
                    for i in 1..7 {
                        draw_ring(&mut frame, disc_cx, disc_cy, (r as f32 * (0.38 + i as f32 * 0.085)) as i32, 2, Rgba([255, 255, 255, 22]));
                    }
                }
                fill_circle(&mut frame, disc_cx, disc_cy, 22, Rgba([12, 13, 18, 255]));
                let arm_deg = 92.5 + frac * 16.5;
                if let Some(ta) = &tonearm_raw {
                    blit_tonearm_exact(&mut frame, ta, disc_cx as f32, disc_cy as f32, r as f32, arm_deg);
                } else {
                    draw_stylized_tonearm(&mut frame, disc_cx as f32, disc_cy as f32, r as f32, arm_deg);
                }
            }
            PlaybackFace::TapeReel => {
                // Approved v1.18 oversized diagonal dual-reel Tape Deck hero framing!
                let spin = t * 1.45;
                let tape_c = if spec.cassette_brown_tape { Rgba([112, 72, 44, 255]) } else { Rgba([18, 20, 26, 255]) };
                let reel_r = 435i32;
                let sup_x = 185i32;
                let sup_y = 1015i32;
                let tak_x = 825i32;
                let tak_y = 445i32;

                if let Some(mech) = &flanges_mech_crop {
                    // Pixel-verified tangent tape strands starting directly INSIDE the rotated roller edges
                    // (`(84, 379)` BL roller & `(330, 66)` TR roller, alpha > 180) and ending 30px INSIDE both reel flanges!
                    draw_butt_bar_aa(&mut frame, (84.0, 379.0), (14.0, 650.0), 5.5, tape_c);
                    draw_butt_bar_aa(&mut frame, (330.0, 66.0), (660.0, 74.0), 5.5, tape_c);
                    blit_rotated_image(&mut frame, mech, 244, 260, (-45.0_f32).to_radians());
                } else {
                    // Stylized 3-pinhole rollers + tilted 2-screw head + dual green/red LED block along diagonal!
                    let r1 = (55i32, 540i32);
                    let r2 = (268i32, 425i32);
                    let r3 = (392i32, 152i32);
                    draw_thick_line(&mut frame, sup_x - 360, sup_y - 90, r1.0 - 30, r1.1, 8, tape_c);
                    draw_thick_line(&mut frame, r1.0, r1.1 - 30, r2.0, r2.1 + 30, 8, tape_c);
                    draw_thick_line(&mut frame, r2.0 + 22, r2.1 - 14, r3.0 - 22, r3.1 + 14, 8, tape_c);
                    draw_thick_line(&mut frame, r3.0, r3.1 - 30, tak_x - 110, tak_y - 370, 8, tape_c);

                    let hx = (r2.0 + r3.0) / 2;
                    let hy = (r2.1 + r3.1) / 2 + 24;
                    fill_rounded_rect(&mut frame, hx - 54, hy - 34, 56, 68, 6, Rgba([134, 140, 152, 255]));
                    fill_circle(&mut frame, hx - 32, hy - 16, 5, Rgba([28, 32, 38, 255]));
                    fill_circle(&mut frame, hx - 32, hy + 16, 5, Rgba([28, 32, 38, 255]));
                    fill_rounded_rect(&mut frame, hx + 4, hy - 32, 38, 64, 5, Rgba([24, 26, 32, 255]));
                    fill_rounded_rect(&mut frame, hx + 6, hy - 22, 24, 44, 4, Rgba([220, 186, 128, 255]));
                    fill_rounded_rect(&mut frame, hx - 20, hy - 90, 56, 30, 5, Rgba([22, 24, 30, 255]));
                    fill_circle(&mut frame, hx - 4, hy - 75, 9, Rgba([46, 232, 118, 255]));
                    fill_circle(&mut frame, hx + 18, hy - 75, 8, Rgba([132, 38, 42, 255]));

                    for (rx, ry) in [r1, r2, r3] {
                        fill_circle(&mut frame, rx, ry, 36, Rgba([206, 212, 224, 255]));
                        fill_circle(&mut frame, rx, ry, 11, Rgba([24, 26, 32, 255]));
                        for pk in 0..3 {
                            let pa = spin * 1.4 + pk as f32 * (TAU / 3.0);
                            fill_circle(&mut frame, rx + (pa.cos() * 21.0) as i32, ry + (pa.sin() * 21.0) as i32, 5, Rgba([36, 40, 48, 255]));
                        }
                    }
                }
                fill_circle(&mut frame, sup_x + 12, sup_y + 22, reel_r + 12, Rgba([0, 0, 0, 95]));
                fill_circle(&mut frame, tak_x + 12, tak_y + 22, reel_r + 12, Rgba([0, 0, 0, 95]));
                draw_real_reel_flange(&mut frame, flange_disc_img.as_ref(), label_large.as_ref(), sup_x, sup_y, reel_r, spin, tape_c, spec.cassette_full_art);
                draw_real_reel_flange(&mut frame, flange_disc_img.as_ref(), label_large.as_ref(), tak_x, tak_y, reel_r, spin, tape_c, spec.cassette_full_art);
            }
            PlaybackFace::Speaker => {
                // Exact 1:1 parity with live Wave 16 Speaker: real track bass envelope -> Wave 16
                // `SpeakerPhysicsState` -> physically compressing/expanding rubber surround -> moving cone ->
                // stationary 8-screw frame -> sparse heavy-hit ripples -> flush center cap (ZERO glare/halo/shadow)!
                let heard_bass = clip_bass.get(f as usize).copied().unwrap_or_else(|| {
                    ((t * 3.8).sin().abs().powf(4.0) * 0.85 + (t * 7.6).sin().abs().powf(5.0) * 0.30 + 0.12).clamp(0.0, 1.0)
                });
                spk_phys.step_active(heard_bass, 1.0 / FPS as f32);
                let push = spk_phys.cone_pos_vis;
                let cap_push = spk_phys.cap_pos_vis;

                let (scx, scy) = if spec.speaker_whole_view { (540i32, 760i32) } else { (230i32, 735i32) };
                let base_r = spk_r_px as i32;
                let base_rf = base_r as f32;
                let cone_frac = if spec.photorealistic { 0.722_f32 } else { 0.745_f32 };
                let cone_rf = (base_rf * cone_frac) * (1.0 + 0.070 * push);
                let cone_r = cone_rf.round() as i32;
                let cap_r = ((base_rf * 0.33) * (1.0 + 0.115 * cap_push)).round() as i32;
                let bezel_r = (cap_r as f32 * 1.075).round() as i32;

                if let (Some(psurr), Some(pcone), Some(pframe)) = (&spk_photo_surr, &spk_photo_cone, &spk_photo_frame) {
                    fill_circle(&mut frame, scx, scy, (base_rf * 0.992) as i32, Rgba([12, 13, 17, 255]));
                    // Physically compress & expand the photographic rubber roll between the moving cone edge
                    // (`cone_rf`) and the stationary 8-screw frame (`0.896 * base_rf`)!
                    let src_rim = (psurr.width() as f32 * 0.5) * 0.973;
                    blit_flexing_surround(
                        &mut frame,
                        psurr,
                        scx as f32,
                        scy as f32,
                        cone_rf - 3.0,
                        base_rf * 0.896,
                        base_rf * 0.908,
                        src_rim * 0.722,
                        src_rim * 0.896,
                        push,
                    );
                    let qd = ((base_rf * 2.0 / 0.973) * (1.0 + 0.070 * push)).round().max(180.0) as u32;
                    let scaled_cone = image::imageops::resize(pcone, qd, qd, image::imageops::FilterType::Triangle);
                    let qr = qd as i32 / 2;
                    blit_over(&mut frame, &scaled_cone, scx - qr, scy - qr);
                    let fr_r = pframe.width() as i32 / 2;
                    blit_over(&mut frame, pframe, scx - fr_r, scy - fr_r);
                } else {
                    fill_circle(&mut frame, scx, scy, (base_rf * 0.995) as i32, Rgba([14, 15, 19, 255]));
                    if let Some(surr) = &spk_surr_img {
                        // Physically compress & expand the Simple glossy black rubber roll between the moving
                        // cone edge (`cone_rf`) and the stationary outer frame (`0.892 * base_rf`)!
                        let src_half = surr.width() as f32 * 0.5;
                        blit_flexing_surround(
                            &mut frame,
                            surr,
                            scx as f32,
                            scy as f32,
                            cone_rf - 3.0,
                            base_rf * 0.892,
                            base_rf * 0.898,
                            src_half * (0.745 / 0.892),
                            src_half * 0.992,
                            push,
                        );
                    }
                    if let Some(cone) = &spk_cone_img {
                        let d = (cone_r * 2).max(160) as u32;
                        let scaled = image::imageops::resize(cone, d, d, image::imageops::FilterType::Triangle);
                        blit_over(&mut frame, &scaled, scx - cone_r, scy - cone_r);
                    }
                    if let Some(fr) = &spk_frame_img {
                        blit_over(&mut frame, fr, scx - base_r, scy - base_r);
                    }
                }

                // Exact Wave 16 sparse heavy-hit sound-wave ripples (`kick >= 0.72`, `since_ripple >= 0.60`, subtle `0.18` alpha)
                for rip in &spk_phys.ripples {
                    if rip.age < 0.0 || rip.age >= RIPPLE_DUR_SECS {
                        continue;
                    }
                    let age = (rip.age / RIPPLE_DUR_SECS).clamp(0.0, 1.0);
                    let fade = 1.0 - age;
                    let rr = bezel_r as f32 + ((cone_rf - bezel_r as f32) - 5.0).max(8.0) * age;
                    let w_white = (3.2 * (1.0 - age * 0.5)).max(1.4);
                    let w_dark = (2.4 * (1.0 - age * 0.5)).max(1.1);
                    let a_w = (0.18 * rip.strength * fade * 255.0).clamp(0.0, 255.0) as u8;
                    let a_b = (0.12 * rip.strength * fade * 255.0).clamp(0.0, 255.0) as u8;
                    if a_w > 2 {
                        draw_ring_aa(&mut frame, scx as f32, scy as f32, rr, w_white, Rgba([255, 255, 255, a_w]));
                        draw_ring_aa(&mut frame, scx as f32, scy as f32, rr + 2.8, w_dark, Rgba([0, 0, 0, a_b]));
                    }
                }

                // Clean flush center cap bezel (ZERO offset dark drop-shadow crescent!)
                if spec.speaker_center_album_art
                    && let Some(lbl) = &label_cap
                {
                    fill_circle_aa(&mut frame, scx as f32, scy as f32, bezel_r as f32, Rgba([20, 22, 28, 255]));
                    draw_ring_aa(&mut frame, scx as f32, scy as f32, bezel_r as f32, 3.0, Rgba([255, 255, 255, 64]));
                    blit_circle_rotated(&mut frame, lbl, scx, scy, cap_r, 0.0);
                    fill_circle(&mut frame, scx - cap_r / 3, scy - cap_r / 3, cap_r / 3, Rgba([255, 255, 255, 16]));
                    draw_ring_aa(&mut frame, scx as f32, scy as f32, cap_r as f32, 2.0, Rgba([255, 255, 255, 56]));
                } else if let Some(cap) = &spk_cap_img {
                    let cd = (cap_r * 2).max(100) as u32;
                    let scaled_cap = image::imageops::resize(cap, cd, cd, image::imageops::FilterType::Triangle);
                    blit_over(&mut frame, &scaled_cap, scx - cap_r, scy - cap_r);
                }
            }
        }

        // Composite unified v1.18 bottom HUD (vignette + 8-button frosted glass media rail + title/artist/source + ReChord logo)
        blit_over(&mut frame, &hud_overlay, 0, 0);

        // Live time-synced lyric line (advances across the 15s clip!)
        if let Some(lyr) = spec
            .text_sprites
            .timed_lyrics
            .iter()
            .rev()
            .find(|l| song_t >= l.start_secs)
            .or_else(|| spec.text_sprites.timed_lyrics.first())
        {
            blit_over(&mut frame, &lyr.sprite, 54, 1666);
        }

        // Unified horizontal progress bar + crisp white circular thumb knob (`x = 54..905, y = 1732`)
        let bar_x = 54i32;
        let bar_w = 852i32;
        let bar_y = 1732i32;
        fill_rounded_rect(&mut frame, bar_x, bar_y, bar_w, 8, 4, Rgba([255, 255, 255, 62]));
        let pw = ((bar_w as f32 * frac).round() as i32).clamp(8, bar_w);
        fill_rounded_rect(&mut frame, bar_x, bar_y, pw, 8, 4, Rgba([255, 255, 255, 235]));
        fill_circle(&mut frame, bar_x + pw, bar_y + 4, 12, Rgba([255, 255, 255, 255]));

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

/// Smooth dark vignette across the bottom 660px so HUD text & media controls pop cleanly.
fn paint_bottom_vignette(dst: &mut RgbaImage) {
    let start_y = 1260u32;
    for y in start_y..STORY_H {
        let t = (y - start_y) as f32 / (STORY_H - start_y) as f32;
        let a = (t.powf(1.55) * 218.0).clamp(0.0, 224.0) as u8;
        for x in 0..STORY_W {
            dst.put_pixel(x, y, Rgba([8, 9, 13, a]));
        }
    }
}

fn dist_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let denom = (abx * abx + aby * aby).max(1e-6);
    let t = (((px - ax) * abx + (py - ay) * aby) / denom).clamp(0.0, 1.0);
    let dx = px - (ax + t * abx);
    let dy = py - (ay + t * aby);
    (dx * dx + dy * dy).sqrt()
}

fn paint_share_glass_button(dst: &mut RgbaImage, cx: i32, cy: i32, diam: f32, accent: [u8; 3], idx: usize, liked: bool) {
    let primary = idx == 3;
    let active = primary || (idx == 1 && liked);
    let rad = diam * 0.5;
    let pad = (rad.ceil() as i32) + 4;
    let x0 = (cx - pad).max(0);
    let x1 = (cx + pad).min(dst.width() as i32 - 1);
    let y0 = (cy - pad).max(0);
    let y1 = (cy + pad).min(dst.height() as i32 - 1);

    let fill_rgb = if primary {
        [
            ((255.0 * 0.20 * 0.45) + accent[0] as f32 * 0.38 * 0.55) / 0.30,
            ((255.0 * 0.20 * 0.45) + accent[1] as f32 * 0.38 * 0.55) / 0.30,
            ((255.0 * 0.20 * 0.45) + accent[2] as f32 * 0.38 * 0.55) / 0.30,
        ]
    } else if active {
        [accent[0] as f32, accent[1] as f32, accent[2] as f32]
    } else {
        [255.0, 255.0, 255.0]
    };
    let fill_a: f32 = if primary { 76.0 } else if active { 61.0 } else { 29.0 };
    let stroke_rgb = if active { accent } else { [255, 255, 255] };
    let stroke_a: f32 = if active { 165.0 } else { 44.0 };
    let stroke_w = if active { 1.6 } else { 1.35 };

    let icon_r = if primary { 19.5_f32 } else { 17.5_f32 };
    let scale = icon_r / 12.0;
    let sw = (icon_r * 0.145).max(2.1);
    let fg_rgb = if primary {
        [
            ((accent[0] as f32 * 0.68) + 255.0 * 0.32).clamp(0.0, 255.0) as u8,
            ((accent[1] as f32 * 0.68) + 255.0 * 0.32).clamp(0.0, 255.0) as u8,
            ((accent[2] as f32 * 0.68) + 255.0 * 0.32).clamp(0.0, 255.0) as u8,
        ]
    } else if active {
        [
            ((accent[0] as f32 * 0.88) + 255.0 * 0.12).clamp(0.0, 255.0) as u8,
            ((accent[1] as f32 * 0.88) + 255.0 * 0.12).clamp(0.0, 255.0) as u8,
            ((accent[2] as f32 * 0.88) + 255.0 * 0.12).clamp(0.0, 255.0) as u8,
        ]
    } else {
        [
            ((accent[0] as f32 * 0.82) + 255.0 * 0.18).clamp(0.0, 255.0) as u8,
            ((accent[1] as f32 * 0.82) + 255.0 * 0.18).clamp(0.0, 255.0) as u8,
            ((accent[2] as f32 * 0.82) + 255.0 * 0.18).clamp(0.0, 255.0) as u8,
        ]
    };
    let p24 = |x: f32, y: f32| (cx as f32 + (x - 12.0) * scale, cy as f32 + (y - 12.0) * scale);

    let mut heart_pts = [(0.0f32, 0.0f32); 28];
    if idx == 1 {
        for (i, slot) in heart_pts.iter_mut().enumerate() {
            let t = (i as f32 / 27.0) * TAU;
            let hx = 16.0 * t.sin().powi(3);
            let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
            *slot = (cx as f32 + hx * (icon_r / 20.5), cy as f32 + (hy + 1.0) * (icon_r / 20.5));
        }
    }

    for py in y0..=y1 {
        for px in x0..=x1 {
            let fpx = px as f32 + 0.5;
            let fpy = py as f32 + 0.5;
            let dx = fpx - cx as f32;
            let dy = fpy - cy as f32;
            let d = (dx * dx + dy * dy).sqrt();
            if d > rad + stroke_w + 1.5 {
                continue;
            }
            let fc = (rad - d + 0.5).clamp(0.0, 1.0);
            if fc > 0.0 {
                blend_px_alpha(
                    dst.get_pixel_mut(px as u32, py as u32),
                    Rgba([fill_rgb[0].clamp(0.0, 255.0) as u8, fill_rgb[1].clamp(0.0, 255.0) as u8, fill_rgb[2].clamp(0.0, 255.0) as u8, (fc * fill_a) as u8]),
                );
            }
            let sd = ((d - (rad - stroke_w * 0.5)).abs() - stroke_w * 0.5).max(0.0);
            let sc = (1.0 - sd).clamp(0.0, 1.0);
            if sc > 0.0 {
                blend_px_alpha(
                    dst.get_pixel_mut(px as u32, py as u32),
                    Rgba([stroke_rgb[0], stroke_rgb[1], stroke_rgb[2], (sc * stroke_a) as u8]),
                );
            }
            if d > icon_r + 3.5 {
                continue;
            }
            let mut ic_a = 0.0f32;
            match idx {
                0 => {
                    let a = p24(12.0, 5.2);
                    let b = p24(18.6, 12.0);
                    let c = p24(12.0, 18.8);
                    let e = p24(5.4, 12.0);
                    let dd = dist_seg(fpx, fpy, a.0, a.1, b.0, b.1)
                        .min(dist_seg(fpx, fpy, b.0, b.1, c.0, c.1))
                        .min(dist_seg(fpx, fpy, c.0, c.1, e.0, e.1))
                        .min(dist_seg(fpx, fpy, e.0, e.1, a.0, a.1));
                    ic_a = ic_a.max((sw * 0.5 + 0.65 - dd).clamp(0.0, 1.0));
                    let ang = dy.atan2(dx);
                    if (-0.72..=0.72).contains(&ang) || ang >= 2.42 || ang <= -2.42 {
                        let arc_d = (d - 9.2 * scale).abs();
                        ic_a = ic_a.max((sw * 0.40 + 0.55 - arc_d).clamp(0.0, 1.0) * 0.85);
                    }
                }
                1 => {
                    let mut min_d = f32::INFINITY;
                    let mut inside = false;
                    for i in 0..27 {
                        let p0 = heart_pts[i];
                        let p1 = heart_pts[i + 1];
                        min_d = min_d.min(dist_seg(fpx, fpy, p0.0, p0.1, p1.0, p1.1));
                        if ((p0.1 > fpy) != (p1.1 > fpy))
                            && (fpx < (p1.0 - p0.0) * (fpy - p0.1) / (p1.1 - p0.1 + 1e-6) + p0.0)
                        {
                            inside = !inside;
                        }
                    }
                    ic_a = (sw * 0.5 + 0.65 - min_d).clamp(0.0, 1.0);
                    if liked && inside {
                        ic_a = 1.0;
                    }
                }
                2 => {
                    let b0 = p24(5.4, 6.0);
                    let b1 = p24(7.8, 18.0);
                    if fpx >= b0.0 - 0.6 && fpx <= b1.0 + 0.6 && fpy >= b0.1 - 0.6 && fpy <= b1.1 + 0.6 {
                        ic_a = 1.0;
                    }
                    let (t0, t1, t2) = (p24(8.6, 12.0), p24(18.2, 6.2), p24(18.2, 17.8));
                    let e0 = (fpx - t0.0) * (t1.1 - t0.1) - (fpy - t0.1) * (t1.0 - t0.0);
                    let e1 = (fpx - t1.0) * (t2.1 - t1.1) - (fpy - t1.1) * (t2.0 - t1.0);
                    let e2 = (fpx - t2.0) * (t0.1 - t2.1) - (fpy - t2.1) * (t0.0 - t2.0);
                    if (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0) {
                        ic_a = 1.0;
                    }
                }
                3 => {
                    for (lx, rx) in [(7.0_f32, 10.2_f32), (13.8_f32, 17.0_f32)] {
                        let b0 = p24(lx, 5.8);
                        let b1 = p24(rx, 18.2);
                        if fpx >= b0.0 && fpx <= b1.0 && fpy >= b0.1 && fpy <= b1.1 {
                            ic_a = 1.0;
                        }
                    }
                }
                4 => {
                    let b0 = p24(16.2, 6.0);
                    let b1 = p24(18.6, 18.0);
                    if fpx >= b0.0 - 0.6 && fpx <= b1.0 + 0.6 && fpy >= b0.1 - 0.6 && fpy <= b1.1 + 0.6 {
                        ic_a = 1.0;
                    }
                    let (t0, t1, t2) = (p24(15.4, 12.0), p24(5.8, 6.2), p24(5.8, 17.8));
                    let e0 = (fpx - t0.0) * (t1.1 - t0.1) - (fpy - t0.1) * (t1.0 - t0.0);
                    let e1 = (fpx - t1.0) * (t2.1 - t1.1) - (fpy - t1.1) * (t2.0 - t1.0);
                    let e2 = (fpx - t2.0) * (t0.1 - t2.1) - (fpy - t2.1) * (t0.0 - t2.0);
                    if (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0) {
                        ic_a = 1.0;
                    }
                }
                5 => {
                    for (kx, ky) in [(6.4_f32, 15.2_f32), (12.0, 8.6), (17.6, 13.8)] {
                        let a = p24(kx, 4.6);
                        let b = p24(kx, 19.4);
                        ic_a = ic_a.max((sw * 0.5 + 0.55 - dist_seg(fpx, fpy, a.0, a.1, b.0, b.1)).clamp(0.0, 1.0));
                        let kp = p24(kx, ky);
                        ic_a = ic_a.max((icon_r * 0.19 + 0.55 - ((fpx - kp.0).powi(2) + (fpy - kp.1).powi(2)).sqrt()).clamp(0.0, 1.0));
                    }
                }
                _ => {
                    let l = (cx as f32 - icon_r * 0.42, cy as f32 + icon_r * 0.03);
                    let tr = (cx as f32 + icon_r * 0.42, cy as f32 - icon_r * 0.42);
                    let brp = (cx as f32 + icon_r * 0.42, cy as f32 + icon_r * 0.44);
                    let sd_l = dist_seg(fpx, fpy, l.0, l.1, tr.0, tr.1).min(dist_seg(fpx, fpy, l.0, l.1, brp.0, brp.1));
                    ic_a = ic_a.max((icon_r * 0.075 + 0.65 - sd_l).clamp(0.0, 1.0));
                    let nr = (icon_r * 0.22).max(3.2);
                    for np in [l, tr, brp] {
                        ic_a = ic_a.max((nr + 0.55 - ((fpx - np.0).powi(2) + (fpy - np.1).powi(2)).sqrt()).clamp(0.0, 1.0));
                    }
                }
            }
            if ic_a > 0.01 {
                blend_px_alpha(
                    dst.get_pixel_mut(px as u32, py as u32),
                    Rgba([fg_rgb[0], fg_rgb[1], fg_rgb[2], (ic_a * 246.0) as u8]),
                );
            }
        }
    }
}

fn paint_share_side_rail(dst: &mut RgbaImage, accent: [u8; 3], liked: bool) {
    let cx = 992i32;
    let top_y = 1045i32;
    let step_y = 98i32;
    for idx in 0..7 {
        let cy = top_y + idx * step_y;
        let diam = if idx == 3 { 74.0 } else { 66.0 };
        paint_share_glass_button(dst, cx, cy, diam, accent, idx as usize, liked);
    }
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
    if full_art
        && let Some(cov) = cover
    {
        // Sculpted 1.18 3D dark metallic outer flange bevel (matching `image_e9b4a9.png` left 1:1!)
        fill_circle_aa(dst, cx as f32, cy as f32, r as f32 * 1.032, Rgba([24, 26, 30, 255]));
        draw_ring_aa(dst, cx as f32, cy as f32, r as f32 * 1.005, (r as f32 * 0.038).max(8.0), Rgba([138, 144, 152, 220]));
        draw_ring_aa(dst, cx as f32, cy as f32, r as f32 * 0.976, (r as f32 * 0.016).max(4.0), Rgba([34, 38, 44, 235]));
        blit_circle_rotated(dst, cov, cx, cy, (r as f32 * 0.964) as i32, spin);
        draw_ring_aa(dst, cx as f32, cy as f32, r as f32 * 0.56, 2.0, Rgba([20, 22, 26, 75]));
    } else {
        fill_circle_aa(dst, cx as f32, cy as f32, r as f32 * 1.03, Rgba([52, 56, 64, 255]));
        if let Some(fl) = flange {
            blit_circle_rotated(dst, fl, cx, cy, r, spin);
        } else {
            fill_circle(dst, cx, cy, r, Rgba([180, 190, 206, 255]));
        }
        fill_circle(dst, cx, cy, (r as f32 * 0.72) as i32, tape_c);
        for k in 0..3 {
            let a = spin + k as f32 * (TAU / 3.0);
            let x2 = cx + (a.cos() * r as f32 * 0.90) as i32;
            let y2 = cy + (a.sin() * r as f32 * 0.90) as i32;
            draw_thick_line(dst, cx, cy, x2, y2, (r as f32 * 0.14) as i32, Rgba([206, 214, 226, 235]));
        }
    }
    // Sleek v1.18 3-prong metallic NAB hub (slim proportions matching `image_e9b4a9.png` left!)
    let hub_r = r as f32 * 0.094;
    let hole_r = r as f32 * 0.056;
    draw_ring_aa(dst, cx as f32, cy as f32, hub_r, (r as f32 * 0.022).max(4.5), Rgba([158, 164, 174, 238]));
    draw_ring_aa(dst, cx as f32, cy as f32, hub_r + 2.5, 2.2, Rgba([28, 30, 36, 215]));
    fill_circle_aa(dst, cx as f32, cy as f32, hole_r, Rgba([44, 48, 56, 210]));
    fill_circle_aa(dst, cx as f32, cy as f32, r as f32 * 0.026, Rgba([16, 18, 22, 255]));
    for k in 0..3 {
        let a = spin + k as f32 * (TAU / 3.0);
        let p0 = (cx as f32 + a.cos() * r as f32 * 0.032, cy as f32 + a.sin() * r as f32 * 0.032);
        let p1 = (cx as f32 + a.cos() * (hub_r + 1.5), cy as f32 + a.sin() * (hub_r + 1.5));
        draw_butt_bar_aa(dst, p0, p1, (r as f32 * 0.016).max(3.6), Rgba([24, 26, 32, 240]));
    }
}

fn blit_rotated_image(dst: &mut RgbaImage, src: &RgbaImage, dst_cx: i32, dst_cy: i32, angle_rad: f32) {
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    let half_diag = ((sw * sw + sh * sh).sqrt() * 0.5).ceil() as i32;
    let (sin_r, cos_r) = (-angle_rad).sin_cos();
    let x0 = (dst_cx - half_diag).max(0);
    let x1 = (dst_cx + half_diag).min(dst.width() as i32 - 1);
    let y0 = (dst_cy - half_diag).max(0);
    let y1 = (dst_cy + half_diag).min(dst.height() as i32 - 1);
    for py in y0..=y1 {
        let dy = (py - dst_cy) as f32;
        for px in x0..=x1 {
            let dx = (px - dst_cx) as f32;
            let sx = dx * cos_r - dy * sin_r + sw * 0.5;
            let sy = dx * sin_r + dy * cos_r + sh * 0.5;
            if sx >= 0.0 && sx < sw && sy >= 0.0 && sy < sh {
                let sp = *src.get_pixel(sx as u32, sy as u32);
                if sp[3] > 2 {
                    blend_px(dst.get_pixel_mut(px as u32, py as u32), sp);
                }
            }
        }
    }
}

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

fn fill_quad_aa(dst: &mut RgbaImage, pts: [(f32, f32); 4], col: Rgba<u8>) {
    if col[3] == 0 {
        return;
    }
    let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
    let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil().min(dst.width() as f32 - 1.0) as i32;
    let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
    let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil().min(dst.height() as f32 - 1.0) as i32;
    let area2: f32 = (0..4).map(|i| { let a = pts[i]; let b = pts[(i + 1) % 4]; a.0 * b.1 - b.0 * a.1 }).sum();
    let sign = if area2 >= 0.0 { 1.0_f32 } else { -1.0_f32 };
    let mut edges = [(0.0f32, 0.0f32, 0.0f32, 0.0f32, 1.0f32); 4];
    for i in 0..4 {
        let (a, b) = (pts[i], pts[(i + 1) % 4]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        edges[i] = (a.0, a.1, ex, ey, (ex * ex + ey * ey).sqrt().max(1e-5));
    }
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let mut min_in = f32::INFINITY;
            for &(ax, ay, ex, ey, el) in &edges {
                min_in = min_in.min(((fx - ax) * ey - (fy - ay) * ex) * (-sign) / el);
            }
            let cov = (min_in + 0.5).clamp(0.0, 1.0);
            if cov > 0.01 {
                blend_px(dst.get_pixel_mut(px as u32, py as u32), Rgba([col[0], col[1], col[2], (col[3] as f32 * cov) as u8]));
            }
        }
    }
}

fn draw_butt_bar_aa(dst: &mut RgbaImage, a: (f32, f32), b: (f32, f32), width: f32, col: Rgba<u8>) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-5);
    let (nx, ny) = (-dy / len * (width * 0.5), dx / len * (width * 0.5));
    fill_quad_aa(dst, [(a.0 + nx, a.1 + ny), (a.0 - nx, a.1 - ny), (b.0 - nx, b.1 - ny), (b.0 + nx, b.1 + ny)], col);
}

fn fill_circle_aa(dst: &mut RgbaImage, cx: f32, cy: f32, r: f32, col: Rgba<u8>) {
    if col[3] == 0 || r <= 0.0 { return; }
    let x0 = (cx - r - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + r + 1.5).ceil().min(dst.width() as f32 - 1.0) as i32;
    let y0 = (cy - r - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + r + 1.5).ceil().min(dst.height() as f32 - 1.0) as i32;
    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - cy;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - cx;
            let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov > 0.01 {
                blend_px(dst.get_pixel_mut(px as u32, py as u32), Rgba([col[0], col[1], col[2], (col[3] as f32 * cov) as u8]));
            }
        }
    }
}

fn draw_ring_aa(dst: &mut RgbaImage, cx: f32, cy: f32, r: f32, thick: f32, col: Rgba<u8>) {
    if col[3] == 0 || r <= 0.0 { return; }
    let half = thick * 0.5;
    let x0 = (cx - r - half - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + r + half + 1.5).ceil().min(dst.width() as f32 - 1.0) as i32;
    let y0 = (cy - r - half - 1.5).floor().max(0.0) as i32;
    let y1 = (cy + r + half + 1.5).ceil().min(dst.height() as f32 - 1.0) as i32;
    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - cy;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - cx;
            let cov = (half - ((dx * dx + dy * dy).sqrt() - r).abs() + 0.5).clamp(0.0, 1.0);
            if cov > 0.01 {
                blend_px(dst.get_pixel_mut(px as u32, py as u32), Rgba([col[0], col[1], col[2], (col[3] as f32 * cov) as u8]));
            }
        }
    }
}

fn draw_stylized_tonearm(dst: &mut RgbaImage, disc_cx: f32, disc_cy: f32, r: f32, angle_deg: f32) {
    let pivot = (disc_cx + 0.96 * r, disc_cy - 0.82 * r);
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let to_w = |u: f32, v: f32| (pivot.0 + u * cos_t - v * sin_t, pivot.1 + u * sin_t + v * cos_t);

    draw_butt_bar_aa(dst, (pivot.0 - 0.02 * r, pivot.1 - 0.04 * r), (pivot.0 - 0.08 * r, pivot.1 + 0.16 * r), 0.22 * r, Rgba([28, 29, 34, 255]));
    fill_circle_aa(dst, pivot.0, pivot.1, 0.145 * r, Rgba([218, 222, 228, 255]));
    draw_ring_aa(dst, pivot.0, pivot.1, 0.145 * r, (0.005 * r).max(2.2), Rgba([130, 134, 142, 255]));
    fill_circle_aa(dst, pivot.0, pivot.1, 0.045 * r, Rgba([48, 50, 56, 255]));
    draw_butt_bar_aa(dst, to_w(-0.05 * r, 0.0), to_w(-0.19 * r, 0.0), 0.085 * r, Rgba([188, 192, 200, 255]));
    draw_butt_bar_aa(dst, to_w(-0.15 * r, 0.0), to_w(-0.19 * r, 0.0), 0.095 * r, Rgba([235, 238, 242, 255]));

    let (elb, col, tip) = (to_w(1.06 * r, 0.0), to_w(1.22 * r, 0.075 * r), to_w(1.38 * r, 0.140 * r));
    let tw = (0.034 * r).max(4.0);
    let sh = (0.011 * r, 0.018 * r);
    draw_butt_bar_aa(dst, (pivot.0 + sh.0, pivot.1 + sh.1), (elb.0 + sh.0, elb.1 + sh.1), tw, Rgba([0, 0, 0, 88]));
    draw_butt_bar_aa(dst, (elb.0 + sh.0, elb.1 + sh.1), (col.0 + sh.0, col.1 + sh.1), tw * 0.94, Rgba([0, 0, 0, 88]));
    draw_butt_bar_aa(dst, pivot, elb, tw, Rgba([214, 218, 225, 255]));
    draw_butt_bar_aa(dst, elb, col, tw * 0.94, Rgba([214, 218, 225, 255]));
    draw_butt_bar_aa(dst, to_w(0.08 * r, -0.008 * r), to_w(1.04 * r, -0.008 * r), (tw * 0.30).max(2.0), Rgba([248, 250, 255, 255]));

    let (dx, dy) = (tip.0 - col.0, tip.1 - col.1);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let (ux, uy, px, py) = (dx / len, dy / len, -dy / len, dx / len);
    let hw = 0.055 * r;
    let hs = [
        (col.0 + px * hw * 0.80, col.1 + py * hw * 0.80),
        (col.0 - px * hw * 0.80, col.1 - py * hw * 0.80),
        (tip.0 - px * hw, tip.1 - py * hw),
        (tip.0 + px * hw, tip.1 + py * hw),
    ];
    fill_quad_aa(dst, hs, Rgba([24, 25, 29, 255]));
    for i in 0..4 {
        draw_butt_bar_aa(dst, hs[i], hs[(i + 1) % 4], 1.8, Rgba([80, 84, 92, 220]));
    }
    let la = (col.0 + ux * 0.05 * r - px * hw * 0.85, col.1 + uy * 0.05 * r - py * hw * 0.85);
    let lb = (la.0 - px * 0.065 * r + ux * 0.04 * r, la.1 - py * 0.065 * r + uy * 0.04 * r);
    draw_butt_bar_aa(dst, la, lb, (0.012 * r).max(2.4), Rgba([210, 214, 220, 255]));
    let sm = (col.0 + dx * 0.45, col.1 + dy * 0.45);
    for sign in [-1.0_f32, 1.0] {
        draw_ring_aa(dst, sm.0 + px * hw * 0.38 * sign, sm.1 + py * hw * 0.38 * sign, (0.015 * r).max(4.5), (0.006 * r).max(2.2), Rgba([225, 228, 236, 255]));
    }
    fill_circle_aa(dst, tip.0 + ux * 0.032 * r, tip.1 + uy * 0.032 * r, (0.016 * r).max(4.5), Rgba([235, 238, 244, 255]));
}

fn draw_ring(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, thick: i32, col: Rgba<u8>) {
    if col[3] == 0 || r <= 0 {
        return;
    }
    let steps = (r * 3).clamp(48, 260);
    for i in 0..steps {
        let a = (i as f32 / steps as f32) * TAU;
        fill_circle(img, cx + (a.cos() * r as f32) as i32, cy + (a.sin() * r as f32) as i32, (thick / 2).max(1), col);
    }
}

fn draw_text_fallback_alpha(img: &mut RgbaImage, mut x: i32, y: i32, text: &str, scale: i32, col: Rgba<u8>) {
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
                                blend_px_alpha(img.get_pixel_mut(px as u32, py as u32), col);
                            }
                        }
                    }
                }
            }
        }
        x += 6 * scale;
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
            let rx = if px < x + rad { x + rad - px } else if px > x + w - 1 - rad { px - (x + w - 1 - rad) } else { 0 };
            let ry = if py < y + rad { y + rad - py } else if py > y + h - 1 - rad { py - (y + h - 1 - rad) } else { 0 };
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
        fill_circle(img, (x0 as f32 + (x1 - x0) as f32 * t) as i32, (y0 as f32 + (y1 - y0) as f32 * t) as i32, r, col);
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

fn blit_over_alpha(dst: &mut RgbaImage, src: &RgbaImage, ox: i32, oy: i32) {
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
            blend_px_alpha(dst.get_pixel_mut(dx as u32, dy as u32), *src.get_pixel(sx, sy));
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
        let dir = std::env::temp_dir().join("rechord-wave8-replay-png-test");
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


/// Decodes the exact 15-second clip audio via FFmpeg into mono 22.05 kHz f32le PCM and computes
/// a per-frame 28–175 Hz bass envelope matching the live player's `audio::spectrum` bass response.
fn extract_clip_bass_envelope(ffmpeg_bin: &Path, source_audio: &Path, start_secs: f64, total_frames: usize) -> Vec<f32> {
    const SR: f64 = 22_050.0;
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &format!("{start_secs:.3}"),
        "-t",
        &CLIP_SECS.to_string(),
        "-i",
        &source_audio.to_string_lossy(),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "22050",
        "-f",
        "f32le",
        "pipe:1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() || out.stdout.len() < 4096 {
        return Vec::new();
    }
    let sample_count = out.stdout.len() / 4;
    let mut pcm = Vec::with_capacity(sample_count);
    for ch in out.stdout.chunks_exact(4) {
        let s = f32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
        pcm.push(if s.is_finite() { s as f64 } else { 0.0 });
    }

    // 2nd-order Butterworth 28 Hz High-Pass -> 175 Hz Low-Pass cascade isolating kick + sub-bass
    let biquad = |fc: f64, highpass: bool| -> (f64, f64, f64, f64, f64) {
        let w0 = std::f64::consts::TAU * fc / SR;
        let (s, c) = w0.sin_cos();
        let alpha = s / std::f64::consts::SQRT_2;
        let (b0, b1, b2) = if highpass {
            ((1.0 + c) * 0.5, -(1.0 + c), (1.0 + c) * 0.5)
        } else {
            ((1.0 - c) * 0.5, 1.0 - c, (1.0 - c) * 0.5)
        };
        let a0 = 1.0 + alpha;
        (b0 / a0, b1 / a0, b2 / a0, (-2.0 * c) / a0, (1.0 - alpha) / a0)
    };
    let run_biquad = |buf: &mut [f64], (b0, b1, b2, a1, a2): (f64, f64, f64, f64, f64)| {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for x in buf.iter_mut() {
            let x0 = *x;
            let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            x2 = x1;
            x1 = x0;
            y2 = y1;
            y1 = y0;
            *x = y0;
        }
    };
    run_biquad(&mut pcm, biquad(28.0, true));
    run_biquad(&mut pcm, biquad(175.0, false));

    let win = (SR as usize / FPS as usize).max(1);
    let mut raw = Vec::with_capacity(total_frames);
    for f in 0..total_frames {
        let i0 = (f * win).min(pcm.len());
        let i1 = ((f + 1) * win).min(pcm.len());
        if i1 <= i0 {
            raw.push(0.0f32);
            continue;
        }
        let mut sum2 = 0.0f64;
        let mut pk = 0.0f64;
        for &v in &pcm[i0..i1] {
            let a = v.abs();
            sum2 += v * v;
            if a > pk {
                pk = a;
            }
        }
        let rms = (sum2 / (i1 - i0) as f64).sqrt();
        raw.push((0.65 * rms + 0.35 * pk) as f32);
    }

    let mut sorted = raw.clone();
    sorted.sort_by(f32::total_cmp);
    let ref_peak = sorted.get((sorted.len() * 96) / 100).copied().unwrap_or(0.0).max(1e-4);

    let mut out_env = Vec::with_capacity(total_frames);
    let mut prev = 0.0f32;
    for v in raw {
        let norm = (v / ref_peak) * 0.92;
        let comp = if norm <= 0.6 {
            norm
        } else {
            0.6 + 0.4 * ((norm - 0.6) / 0.4).tanh()
        }
        .clamp(0.0, 1.0);
        if comp > prev {
            prev += (comp - prev) * 0.90;
        } else {
            prev = comp.max(prev - 0.14);
        }
        out_env.push(prev);
    }
    out_env
}

/// Bilinearly samples an `RgbaImage` at fractional coordinates `(fx, fy)`.
#[inline]
fn sample_bilinear(src: &RgbaImage, fx: f32, fy: f32) -> Rgba<u8> {
    let w = src.width() as i32;
    let h = src.height() as i32;
    if w <= 1 || h <= 1 {
        return Rgba([0, 0, 0, 0]);
    }
    let x0 = (fx.floor() as i32).clamp(0, w - 2);
    let y0 = (fy.floor() as i32).clamp(0, h - 2);
    let tx = (fx - x0 as f32).clamp(0.0, 1.0);
    let ty = (fy - y0 as f32).clamp(0.0, 1.0);
    let p00 = *src.get_pixel(x0 as u32, y0 as u32);
    let p10 = *src.get_pixel((x0 + 1) as u32, y0 as u32);
    let p01 = *src.get_pixel(x0 as u32, (y0 + 1) as u32);
    let p11 = *src.get_pixel((x0 + 1) as u32, (y0 + 1) as u32);
    let mut out = [0u8; 4];
    for c in 0..4 {
        let top = p00[c] as f32 + (p10[c] as f32 - p00[c] as f32) * tx;
        let bot = p01[c] as f32 + (p11[c] as f32 - p01[c] as f32) * tx;
        out[c] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
    }
    Rgba(out)
}

/// Radially compresses and expands the rubber surround texture between the moving cone edge
/// (`r_in_cur`) and the stationary cast-metal frame (`r_out`), shifting the roll crest inward on
/// push and outward on pull just like a real physical woofer surround!
#[allow(clippy::too_many_arguments)]
fn blit_flexing_surround(
    dst: &mut RgbaImage,
    src: &RgbaImage,
    cx: f32,
    cy: f32,
    r_in_cur: f32,
    r_out: f32,
    r_out_draw: f32,
    r_in_src: f32,
    r_out_src: f32,
    push: f32,
) {
    let cur_span = (r_out - r_in_cur).max(8.0);
    let src_span = (r_out_src - r_in_src).max(4.0);
    let src_cx = src.width() as f32 * 0.5;
    let src_cy = src.height() as f32 * 0.5;
    let lean_exp = (1.0 + 0.35 * push).clamp(0.72, 1.38);

    let r_min_2 = (r_in_cur - 2.0).max(0.0).powi(2);
    let r_max_2 = (r_out_draw + 1.0).powi(2);
    let x0 = (cx - r_out_draw - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r_out_draw + 2.0).ceil().min(dst.width() as f32 - 1.0) as i32;
    let y0 = (cy - r_out_draw - 2.0).floor().max(0.0) as i32;
    let y1 = (cy + r_out_draw + 2.0).ceil().min(dst.height() as f32 - 1.0) as i32;

    for py in y0..=y1 {
        let dy = py as f32 + 0.5 - cy;
        let dy2 = dy * dy;
        for px in x0..=x1 {
            let dx = px as f32 + 0.5 - cx;
            let d2 = dx * dx + dy2;
            if d2 < r_min_2 || d2 > r_max_2 {
                continue;
            }
            let r = d2.sqrt().max(1e-4);
            let u = ((r - r_in_cur) / cur_span).clamp(0.0, 1.0);
            let u_warped = u.powf(lean_exp);
            let r_src = r_in_src + u_warped * src_span;
            let inv_r = r_src / r;
            let sp = sample_bilinear(src, src_cx + dx * inv_r, src_cy + dy * inv_r);
            if sp[3] > 1 {
                blend_px(dst.get_pixel_mut(px as u32, py as u32), sp);
            }
        }
    }
}
