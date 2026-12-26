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
    SpeakerPhysicsState, generate_speaker_cone_rgba, generate_speaker_dome_cap_rgba,
    generate_speaker_frame_rgba, generate_vinyl_finish_rgba,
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
const RECHORD_MARK_WHITE_PNG: &[u8] = include_bytes!("../assets/icon/liquid-glass-foreground.png");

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

/// Blits the clean monochrome white ReChord mark (`liquid-glass-foreground.png`, cropped tight,
/// NO dark square box!) + `"ReChord"` wordmark centered at the bottom!
fn blit_rechord_footer(img: &mut RgbaImage, brand_sprite: Option<&RgbaImage>) {
    let logo_sz = 36u32;
    let footer_y = 1838i32;
    let cx = STORY_W as i32 / 2;
    let logo = image::load_from_memory(RECHORD_MARK_WHITE_PNG).ok().map(|im| {
        let rgba = im.to_rgba8();
        let cropped = image::imageops::crop_imm(&rgba, 71, 71, 290, 290).to_image();
        let mut resized = image::imageops::resize(&cropped, logo_sz, logo_sz, image::imageops::FilterType::Lanczos3);
        for p in resized.pixels_mut() {
            p[0] = 245;
            p[1] = 247;
            p[2] = 252;
            p[3] = ((p[3] as u32 * 225) / 255) as u8;
        }
        resized
    });

    if let Some(bs) = brand_sprite {
        let gap = 12i32;
        let total_w = logo_sz as i32 + gap + bs.width() as i32;
        let x0 = cx - total_w / 2;
        if let Some(lg) = &logo {
            blit_over(img, lg, x0, footer_y - (logo_sz as i32 / 2));
        }
        blit_over(img, bs, x0 + logo_sz as i32 + gap, footer_y - (bs.height() as i32 / 2) + 2);
    } else {
        let text_w = 7 * 6 * 4;
        let total_w = logo_sz as i32 + 14 + text_w;
        let x0 = cx - total_w / 2;
        if let Some(lg) = &logo {
            blit_over(img, lg, x0, footer_y - (logo_sz as i32 / 2));
        }
        draw_text_fallback(img, x0 + logo_sz as i32 + 14, footer_y - 12, "RECHORD", 4, Rgba([245, 247, 252, 220]));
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
    // Crop the upper photographic head/roller assembly from `flanges_mechanism.png` for diagonal Tape Deck!
    let flanges_mech_crop: Option<RgbaImage> = if spec.face == PlaybackFace::TapeReel && spec.photorealistic {
        image::load_from_memory(FLANGES_PNG).ok().map(|i| {
            let rgba = i.to_rgba8();
            let crop = image::imageops::crop_imm(&rgba, 540, 0, 960, 410).to_image();
            image::imageops::resize(&crop, 520, 222, image::imageops::FilterType::Lanczos3)
        })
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
    let spk_cone_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker {
        let dim = ((spk_r_px as f32 * 0.78) as u32 * 2).min(1024) as usize;
        RgbaImage::from_raw(dim as u32, dim as u32, generate_speaker_cone_rgba(spec.speaker_finish, spec.speaker_base_rgb, dim))
    } else {
        None
    };
    let spk_cap_img: Option<RgbaImage> = if spec.face == PlaybackFace::Speaker && (!spec.speaker_center_album_art || cover_img.is_none()) && !spec.photorealistic {
        let dim = 320usize;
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
        image::load_from_memory(bytes).ok().map(|i| {
            let mut img = image::imageops::resize(&i.to_rgba8(), spk_r_px * 2, spk_r_px * 2, image::imageops::FilterType::Lanczos3);
            if spec.speaker_color_mode != 0 {
                let tr = (spec.speaker_base_rgb[0] as u32 + 255) / 2;
                let tg = (spec.speaker_base_rgb[1] as u32 + 255) / 2;
                let tb = (spec.speaker_base_rgb[2] as u32 + 255) / 2;
                for p in img.pixels_mut() {
                    if p[3] > 0 {
                        p[0] = ((p[0] as u32 * tr) / 255) as u8;
                        p[1] = ((p[1] as u32 * tg) / 255) as u8;
                        p[2] = ((p[2] as u32 * tb) / 255) as u8;
                    }
                }
            }
            img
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
        draw_text_fallback(&mut hud_overlay, 54, 1518, &truncate_ascii(&spec.title, 26), 5, Rgba([255, 255, 255, 255]));
    }
    if let Some(aspr) = &spec.text_sprites.artist_img {
        blit_over_alpha(&mut hud_overlay, aspr, 54, 1574);
    } else {
        draw_text_fallback(&mut hud_overlay, 54, 1582, &truncate_ascii(&spec.artist, 32), 4, Rgba([218, 224, 234, 225]));
    }
    if let Some(sspr) = &spec.text_sprites.source_img {
        blit_over_alpha(&mut hud_overlay, sspr, 54, 1622);
    } else {
        draw_text_fallback(&mut hud_overlay, 54, 1628, &truncate_ascii(&spec.source_label, 36), 3, Rgba([180, 188, 204, 185]));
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
                    // Photographic diagonal tape runs + rotated upper mechanism between reels!
                    draw_thick_line(&mut frame, sup_x - 160, sup_y - 310, 125, 435, 8, tape_c);
                    draw_thick_line(&mut frame, 125, 435, 405, 175, 8, tape_c);
                    draw_thick_line(&mut frame, 405, 175, tak_x - 240, tak_y - 355, 8, tape_c);
                    blit_rotated_image(&mut frame, mech, 265, 285, (-42.0_f32).to_radians());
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
                // Approved v1.18 close-up left-bleed (or whole-speaker when toggled) + true SpeakerSpring physics +
                // upright circular album art seated cleanly in center cone throat, ZERO rim progress arc!
                let synth_bass = ((t * 4.0).sin().abs().powf(3.0) * 0.78 + (t * 8.0).sin().abs().powf(4.0) * 0.28 + 0.14).clamp(0.0, 1.0);
                spk_phys.step_active(synth_bass, 1.0 / FPS as f32);
                let push = spk_phys.cone_pos;
                let cap_push = spk_phys.cap_pos;

                let (scx, scy) = if spec.speaker_whole_view { (540i32, 760i32) } else { (230i32, 735i32) };
                let base_r = spk_r_px as i32;
                let cone_r = ((base_r as f32 * 0.72) * (1.0 + 0.070 * push)) as i32;
                let cap_r = ((base_r as f32 * 0.33) * (1.0 + 0.115 * cap_push)) as i32;
                let bezel_r = (cap_r as f32 * 1.07) as i32;

                if let Some(sp) = &spk_photo_img {
                    blit_over(&mut frame, sp, scx - base_r, scy - base_r);
                } else {
                    fill_circle(&mut frame, scx, scy, (base_r as f32 * 0.86) as i32, Rgba([22, 24, 30, 255]));
                    if let Some(cone) = &spk_cone_img {
                        let d = (cone_r * 2).max(160) as u32;
                        let scaled = image::imageops::resize(cone, d, d, image::imageops::FilterType::Triangle);
                        blit_over(&mut frame, &scaled, scx - cone_r, scy - cone_r);
                    }
                    if let Some(fr) = &spk_frame_img {
                        blit_over(&mut frame, fr, scx - base_r, scy - base_r);
                    }
                }

                // Upright circular glass album-art screen seated in center bezel OR smooth matte dome (matching live Speaker!)
                if spec.speaker_center_album_art
                    && let Some(lbl) = &label_cap
                {
                    fill_circle(&mut frame, scx, scy, bezel_r, Rgba([24, 26, 32, 255]));
                    blit_circle_rotated(&mut frame, lbl, scx, scy, cap_r, 0.0);
                    fill_circle(&mut frame, scx - cap_r / 3, scy - cap_r / 3, cap_r / 3, Rgba([255, 255, 255, 16]));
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

/// Software-rasterizes the live 7-button vertical frosted glass media rail along the right edge
/// (NO 3-dot button! Exact order: Player Face > Favorite > Previous > Pause > Next > PEQ > Share).
fn paint_share_side_rail(dst: &mut RgbaImage, accent: [u8; 3], liked: bool) {
    let cx = 992i32;
    let top_y = 1045i32;
    let step_y = 98i32;
    let r = 34i32;
    let fg = Rgba([
        ((accent[0] as u16 * 65 + 255 * 35) / 100) as u8,
        ((accent[1] as u16 * 65 + 255 * 35) / 100) as u8,
        ((accent[2] as u16 * 65 + 255 * 35) / 100) as u8,
        245,
    ]);
    let glass_fill = Rgba([32, 34, 42, 138]);
    let glass_rim = Rgba([accent[0], accent[1], accent[2], 145]);

    for idx in 0..7 {
        let cy = top_y + idx * step_y;
        let br = if idx == 3 { r + 4 } else { r };
        fill_circle_alpha(dst, cx, cy, br, if idx == 3 { Rgba([accent[0] / 3 + 22, accent[1] / 3 + 22, accent[2] / 3 + 28, 178]) } else { glass_fill });
        draw_ring_alpha(dst, cx, cy, br, 2, glass_rim);

        match idx {
            0 => {
                draw_thick_line_alpha(dst, cx, cy - 12, cx + 12, cy, 3, fg);
                draw_thick_line_alpha(dst, cx + 12, cy, cx, cy + 12, 3, fg);
                draw_thick_line_alpha(dst, cx, cy + 12, cx - 12, cy, 3, fg);
                draw_thick_line_alpha(dst, cx - 12, cy, cx, cy - 12, 3, fg);
            }
            1 => {
                let hc = if liked { Rgba([accent[0], accent[1], accent[2], 255]) } else { fg };
                fill_circle_alpha(dst, cx - 6, cy - 3, 6, hc);
                fill_circle_alpha(dst, cx + 6, cy - 3, 6, hc);
                draw_thick_line_alpha(dst, cx - 11, cy, cx, cy + 11, 5, hc);
                draw_thick_line_alpha(dst, cx + 11, cy, cx, cy + 11, 5, hc);
            }
            2 => {
                fill_rounded_rect_alpha(dst, cx - 12, cy - 10, 4, 20, 1, fg);
                draw_filled_tri_alpha(dst, (cx - 6, cy), (cx + 11, cy - 10), (cx + 11, cy + 10), fg);
            }
            3 => {
                fill_rounded_rect_alpha(dst, cx - 10, cy - 12, 6, 24, 2, fg);
                fill_rounded_rect_alpha(dst, cx + 4, cy - 12, 6, 24, 2, fg);
            }
            4 => {
                fill_rounded_rect_alpha(dst, cx + 8, cy - 10, 4, 20, 1, fg);
                draw_filled_tri_alpha(dst, (cx + 6, cy), (cx - 11, cy - 10), (cx - 11, cy + 10), fg);
            }
            5 => {
                for (dx, ky) in [(-10, 5), (0, -6), (10, 2)] {
                    draw_thick_line_alpha(dst, cx + dx, cy - 12, cx + dx, cy + 12, 3, fg);
                    fill_circle_alpha(dst, cx + dx, cy + ky, 4, fg);
                }
            }
            _ => {
                let l = (cx - 8, cy + 1);
                let tr = (cx + 8, cy - 9);
                let brp = (cx + 8, cy + 10);
                draw_thick_line_alpha(dst, l.0, l.1, tr.0, tr.1, 3, fg);
                draw_thick_line_alpha(dst, l.0, l.1, brp.0, brp.1, 3, fg);
                fill_circle_alpha(dst, l.0, l.1, 4, fg);
                fill_circle_alpha(dst, tr.0, tr.1, 4, fg);
                fill_circle_alpha(dst, brp.0, brp.1, 4, fg);
            }
        }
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
    fill_circle(dst, cx, cy, (r as f32 * 1.03) as i32, Rgba([52, 56, 64, 255]));
    if let Some(fl) = flange {
        blit_circle_rotated(dst, fl, cx, cy, r, spin);
    } else {
        fill_circle(dst, cx, cy, r, Rgba([180, 190, 206, 255]));
    }
    if full_art
        && let Some(cov) = cover
    {
        blit_circle_rotated(dst, cov, cx, cy, (r as f32 * 0.935) as i32, spin);
        for i in 1..6 {
            draw_ring(dst, cx, cy, (r as f32 * (0.28 + i as f32 * 0.12)) as i32, 2, Rgba([255, 255, 255, 20]));
        }
    } else if !full_art {
        fill_circle(dst, cx, cy, (r as f32 * 0.72) as i32, tape_c);
        for k in 0..3 {
            let a = spin + k as f32 * (TAU / 3.0);
            let x2 = cx + (a.cos() * r as f32 * 0.90) as i32;
            let y2 = cy + (a.sin() * r as f32 * 0.90) as i32;
            draw_thick_line(dst, cx, cy, x2, y2, (r as f32 * 0.14) as i32, Rgba([206, 214, 226, 235]));
        }
    }
    // Exact 3-prong metallic NAB hub matching live UI & approved v1.18 Tape Deck clips!
    let hub_r = (r as f32 * 0.145) as i32;
    let hole_r = (r as f32 * 0.082) as i32;
    fill_circle(dst, cx, cy, hub_r, Rgba([196, 202, 214, 255]));
    fill_circle(dst, cx, cy, hole_r, Rgba([18, 20, 24, 255]));
    for k in 0..3 {
        let a = spin + k as f32 * (TAU / 3.0);
        let p0x = cx + (a.cos() * r as f32 * 0.045) as i32;
        let p0y = cy + (a.sin() * r as f32 * 0.045) as i32;
        let p1x = cx + (a.cos() * r as f32 * 0.142) as i32;
        let p1y = cy + (a.sin() * r as f32 * 0.142) as i32;
        draw_thick_line(dst, p0x, p0y, p1x, p1y, (r as f32 * 0.032).max(5.0) as i32, Rgba([16, 18, 22, 255]));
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

fn draw_stylized_tonearm(dst: &mut RgbaImage, disc_cx: f32, disc_cy: f32, r: f32, angle_deg: f32) {
    let pivot_x = disc_cx + 0.96 * r;
    let pivot_y = disc_cy - 0.82 * r;
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let to_w = |u: f32, v: f32| (pivot_x + u * cos_t - v * sin_t, pivot_y + u * sin_t + v * cos_t);

    fill_circle(dst, pivot_x as i32 + 5, pivot_y as i32 + 10, (0.165 * r) as i32, Rgba([0, 0, 0, 90]));
    fill_circle(dst, (pivot_x - 0.02 * r) as i32, (pivot_y + 0.05 * r) as i32, (0.145 * r) as i32, Rgba([26, 28, 34, 255]));
    fill_circle(dst, pivot_x as i32, pivot_y as i32, (0.145 * r) as i32, Rgba([216, 220, 226, 255]));
    fill_circle(dst, pivot_x as i32, pivot_y as i32, (0.044 * r) as i32, Rgba([38, 40, 46, 255]));

    let cw_a = to_w(-0.05 * r, 0.0);
    let cw_b = to_w(-0.18 * r, 0.0);
    let cw_w = (0.076 * r) as i32;
    draw_thick_line(dst, cw_a.0 as i32, cw_a.1 as i32, cw_b.0 as i32, cw_b.1 as i32, cw_w, Rgba([186, 190, 200, 255]));
    fill_circle(dst, cw_b.0 as i32, cw_b.1 as i32, cw_w / 2, Rgba([228, 232, 238, 255]));

    // Smooth curved elbow path (8 Bezier segments)
    let p1 = to_w(0.92 * r, 0.0);
    let ctrl = to_w(1.06 * r, 0.0);
    let col = to_w(1.22 * r, 0.075 * r);
    let tip = to_w(1.38 * r, 0.140 * r);
    let tw = (0.032 * r) as i32;
    draw_thick_line(dst, pivot_x as i32 + 6, pivot_y as i32 + 10, p1.0 as i32 + 6, p1.1 as i32 + 10, tw, Rgba([0, 0, 0, 88]));
    draw_thick_line(dst, pivot_x as i32, pivot_y as i32, p1.0 as i32, p1.1 as i32, tw, Rgba([214, 218, 226, 255]));
    let mut prev = p1;
    for s in 1..=8 {
        let t = s as f32 / 8.0;
        let mt = 1.0 - t;
        let cur = (
            mt * mt * p1.0 + 2.0 * mt * t * ctrl.0 + t * t * col.0,
            mt * mt * p1.1 + 2.0 * mt * t * ctrl.1 + t * t * col.1,
        );
        draw_thick_line(dst, prev.0 as i32 + 6, prev.1 as i32 + 10, cur.0 as i32 + 6, cur.1 as i32 + 10, tw, Rgba([0, 0, 0, 88]));
        draw_thick_line(dst, prev.0 as i32, prev.1 as i32, cur.0 as i32, cur.1 as i32, tw, Rgba([214, 218, 226, 255]));
        prev = cur;
    }

    // Integrated rounded black headshell + dual white screws + finger lift (no floating dot!)
    let hw = (0.098 * r) as i32;
    draw_thick_line(dst, col.0 as i32, col.1 as i32, tip.0 as i32, tip.1 as i32, hw, Rgba([22, 24, 28, 255]));
    let dx = tip.0 - col.0;
    let dy = tip.1 - col.1;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let la = (col.0 + ux * 0.05 * r - px * 0.048 * r, col.1 + uy * 0.05 * r - py * 0.048 * r);
    let lb = (la.0 - px * 0.062 * r + ux * 0.04 * r, la.1 - py * 0.062 * r + uy * 0.04 * r);
    draw_thick_line(dst, la.0 as i32, la.1 as i32, lb.0 as i32, lb.1 as i32, 5, Rgba([212, 216, 222, 255]));
    let sm = (col.0 + dx * 0.48, col.1 + dy * 0.48);
    for sign in [-1.0_f32, 1.0] {
        fill_circle(dst, (sm.0 + px * 0.020 * r * sign) as i32, (sm.1 + py * 0.020 * r * sign) as i32, (0.012 * r).max(4.0) as i32, Rgba([232, 236, 242, 255]));
    }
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

fn draw_ring_alpha(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, thick: i32, col: Rgba<u8>) {
    if col[3] == 0 || r <= 0 {
        return;
    }
    let steps = (r * 4).clamp(48, 200);
    for i in 0..steps {
        let a = (i as f32 / steps as f32) * TAU;
        fill_circle_alpha(img, cx + (a.cos() * r as f32) as i32, cy + (a.sin() * r as f32) as i32, (thick / 2).max(1), col);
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

fn fill_circle_alpha(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, col: Rgba<u8>) {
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
                blend_px_alpha(img.get_pixel_mut(x as u32, y as u32), col);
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

fn fill_rounded_rect_alpha(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, rad: i32, col: Rgba<u8>) {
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
                blend_px_alpha(img.get_pixel_mut(px as u32, py as u32), col);
            }
        }
    }
}

fn draw_filled_tri_alpha(img: &mut RgbaImage, a: (i32, i32), b: (i32, i32), c: (i32, i32), col: Rgba<u8>) {
    let min_x = a.0.min(b.0).min(c.0).max(0);
    let max_x = a.0.max(b.0).max(c.0).min(img.width() as i32 - 1);
    let min_y = a.1.min(b.1).min(c.1).max(0);
    let max_y = a.1.max(b.1).max(c.1).min(img.height() as i32 - 1);
    let edge = |p0: (i32, i32), p1: (i32, i32), x: i32, y: i32| (x - p0.0) * (p1.1 - p0.1) - (y - p0.1) * (p1.0 - p0.0);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let w0 = edge(a, b, x, y);
            let w1 = edge(b, c, x, y);
            let w2 = edge(c, a, x, y);
            if (w0 >= 0 && w1 >= 0 && w2 >= 0) || (w0 <= 0 && w1 <= 0 && w2 <= 0) {
                blend_px_alpha(img.get_pixel_mut(x as u32, y as u32), col);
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

fn draw_thick_line_alpha(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, col: Rgba<u8>) {
    let steps = ((x1 - x0).abs().max((y1 - y0).abs())).max(1);
    let r = (width / 2).max(1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        fill_circle_alpha(img, (x0 as f32 + (x1 - x0) as f32 * t) as i32, (y0 as f32 + (y1 - y0) as f32 * t) as i32, r, col);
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
