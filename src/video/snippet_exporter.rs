use std::path::{Path, PathBuf};
use image::{imageops, Rgba, RgbaImage};
use crate::library::TrackEntry;
use crate::platform::process_utils::hidden_command;

pub const STORY_WIDTH: u32 = 1080;
pub const STORY_HEIGHT: u32 = 1920;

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
    pub layout_snapshot_rgba: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Debug, Clone)]
pub struct SnippetExportResult {
    pub output_path: PathBuf,
    pub duration_secs: u32,
}

fn safe_slug(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        "Track".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn draw_filled_circle(canvas: &mut RgbaImage, cx: f32, cy: f32, radius: f32, color: Rgba<u8>) {
    let min_x = ((cx - radius - 1.0).floor().max(0.0)) as u32;
    let max_x = ((cx + radius + 1.0).ceil().min((STORY_WIDTH - 1) as f32)) as u32;
    let min_y = ((cy - radius - 1.0).floor().max(0.0)) as u32;
    let max_y = ((cy + radius + 1.0).ceil().min((STORY_HEIGHT - 1) as f32)) as u32;
    let r2 = radius * radius;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy <= r2 {
                canvas.put_pixel(x, y, color);
            }
        }
    }
}

fn draw_rounded_rect(canvas: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32, color: Rgba<u8>) {
    let x1 = (x0 + w).min(STORY_WIDTH);
    let y1 = (y0 + h).min(STORY_HEIGHT);
    for y in y0..y1 {
        for x in x0..x1 {
            canvas.put_pixel(x, y, color);
        }
    }
}

fn blit_circular_artwork(canvas: &mut RgbaImage, art: &RgbaImage, cx: f32, cy: f32, radius: f32) {
    let diam = (radius * 2.0).round().max(1.0) as u32;
    let resized = imageops::resize(art, diam, diam, imageops::FilterType::Lanczos3);
    let r2 = radius * radius;
    let x_start = (cx - radius).floor() as i32;
    let y_start = (cy - radius).floor() as i32;
    for dy in 0..diam {
        for dx in 0..diam {
            let px = x_start + dx as i32;
            let py = y_start + dy as i32;
            if px < 0 || py < 0 || px >= STORY_WIDTH as i32 || py >= STORY_HEIGHT as i32 {
                continue;
            }
            let fx = px as f32 - cx;
            let fy = py as f32 - cy;
            if fx * fx + fy * fy <= r2 {
                let src = resized.get_pixel(dx, dy);
                if src[3] > 0 {
                    canvas.put_pixel(px as u32, py as u32, *src);
                }
            }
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
    snapshot: Option<(u32, u32, &[u8])>,
) -> RgbaImage {
    let mut canvas = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([14, 17, 23, 255]));
    let art_img = cover.and_then(|(w, h, rgba)| {
        if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
            return None;
        }
        RgbaImage::from_raw(w, h, rgba.to_vec())
    });

    if let Some((sw, sh, srgba)) = snapshot {
        if sw > 0 && sh > 0 && srgba.len() == (sw as usize) * (sh as usize) * 4 {
            if let Some(snap_img) = RgbaImage::from_raw(sw, sh, srgba.to_vec()) {
                let bg_low = imageops::resize(&snap_img, 180, 320, imageops::FilterType::Triangle);
                let bg_full = imageops::resize(&bg_low, STORY_WIDTH, STORY_HEIGHT, imageops::FilterType::Triangle);
                for (dst, p) in canvas.pixels_mut().zip(bg_full.pixels()) {
                    *dst = Rgba([
                        (p[0] as u16 * 35 / 100) as u8,
                        (p[1] as u16 * 35 / 100) as u8,
                        (p[2] as u16 * 40 / 100) as u8,
                        255,
                    ]);
                }
            }
        }
    } else if let Some(ref src) = art_img {
        let bg_low = imageops::resize(src, 180, 180, imageops::FilterType::Triangle);
        let bg_full = imageops::resize(&bg_low, STORY_WIDTH, STORY_HEIGHT, imageops::FilterType::Triangle);
        for (dst, p) in canvas.pixels_mut().zip(bg_full.pixels()) {
            *dst = Rgba([
                (p[0] as u16 * 26 / 100) as u8,
                (p[1] as u16 * 26 / 100) as u8,
                (p[2] as u16 * 32 / 100) as u8,
                255,
            ]);
        }
    }

    match style {
        SnippetFrameStyle::Vinyl => {
            let cx = 540.0;
            let cy = 670.0;
            let outer_r = 390.0;
            draw_filled_circle(&mut canvas, cx, cy, outer_r + 14.0, Rgba([32, 36, 44, 255]));
            draw_filled_circle(&mut canvas, cx, cy, outer_r, Rgba([18, 20, 25, 255]));
            if let Some(ref src) = art_img {
                blit_circular_artwork(&mut canvas, src, cx, cy, outer_r * 0.86);
            }
            draw_filled_circle(&mut canvas, cx, cy, 42.0, Rgba([14, 17, 23, 255]));
        }
        SnippetFrameStyle::Cassette => {
            let r = 215.0;
            let left_c = (310.0, 620.0);
            let right_c = (770.0, 790.0);
            for (cx, cy) in [left_c, right_c] {
                draw_filled_circle(&mut canvas, cx, cy, r + 12.0, Rgba([44, 48, 58, 255]));
                draw_filled_circle(&mut canvas, cx, cy, r, Rgba([22, 25, 32, 255]));
                if let Some(ref src) = art_img {
                    blit_circular_artwork(&mut canvas, src, cx, cy, r * 0.84);
                }
                draw_filled_circle(&mut canvas, cx, cy, 28.0, Rgba([14, 17, 23, 255]));
            }
        }
        SnippetFrameStyle::Poster => {
            let side = 780u32;
            let x0 = (STORY_WIDTH - side) / 2;
            let y0 = 290u32;
            draw_rounded_rect(&mut canvas, x0 - 12, y0 - 12, side + 24, side + 24, Rgba([34, 38, 48, 255]));
            if let Some(ref src) = art_img {
                let sq = imageops::resize(src, side, side, imageops::FilterType::Lanczos3);
                imageops::overlay(&mut canvas, &sq, i64::from(x0), i64::from(y0));
            } else {
                draw_rounded_rect(&mut canvas, x0, y0, side, side, Rgba([28, 32, 42, 255]));
            }
        }
    }

    draw_rounded_rect(&mut canvas, 96, 1185, 888, 92, Rgba([26, 30, 40, 235]));
    draw_rounded_rect(&mut canvas, 96, 1291, 640, 66, Rgba([22, 26, 34, 225]));
    draw_rounded_rect(&mut canvas, 96, 1373, 420, 52, Rgba([230, 92, 40, 245]));

    let _ = (title, artist, album, source_label);
    canvas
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
            return crate::integrations::youtube_music::cache_track_audio_locally(&safe_id, None);
        }
    }
    Err("No local or cached audio source available for this track.".into())
}

pub fn export_story_snippet_mp4(req: SnippetExportRequest) -> Result<SnippetExportResult, String> {
    let dur = req.duration_secs.clamp(5, 60);
    std::fs::create_dir_all(&req.output_dir)
        .map_err(|e| format!("Cannot create Snippets folder: {e}"))?;

    let audio_in = find_audio_input(&req.track)?;
    let cover_ref = req.cover_rgba.as_ref().map(|(w, h, v)| (*w, *h, v.as_slice()));
    let snap_ref = req
        .layout_snapshot_rgba
        .as_ref()
        .map(|(w, h, v)| (*w, *h, v.as_slice()));
    let card_img = compose_story_card_rgba(
        &req.track.title,
        &req.track.artist,
        &req.track.album,
        &req.source_label,
        req.frame_style,
        cover_ref,
        snap_ref,
    );

    let png_path = req.output_dir.join(".snippet_card_tmp.png");
    card_img
        .save(&png_path)
        .map_err(|e| format!("Failed to write story card PNG: {e}"))?;

    let base_name = format!(
        "{} - {} ({}s Story)",
        safe_slug(&req.track.artist),
        safe_slug(&req.track.title),
        dur
    );
    let mut out_path = req.output_dir.join(format!("{base_name}.mp4"));
    if out_path.exists() {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(1);
        out_path = req.output_dir.join(format!("{base_name}_{ts}.mp4"));
    }

    let start_arg = format!("{:.3}", req.start_secs.max(0.0));
    let dur_arg = format!("{dur}");
    let fade_out_start = (dur as f64 - 0.5).max(0.0);
    let af_filter = format!(
        "afade=t=in:st=0:d=0.35,afade=t=out:st={fade_out_start:.3}:d=0.5"
    );

    let status = hidden_command("ffmpeg")
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-loop",
            "1",
            "-i",
            &png_path.to_string_lossy(),
            "-ss",
            &start_arg,
            "-t",
            &dur_arg,
            "-i",
            &audio_in.to_string_lossy(),
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-tune",
            "stillimage",
            "-pix_fmt",
            "yuv420p",
            "-r",
            "30",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            "48000",
            "-af",
            &af_filter,
            "-movflags",
            "+faststart",
            "-shortest",
            &out_path.to_string_lossy(),
        ])
        .status()
        .map_err(|e| format!("Could not launch ffmpeg ({e})."))?;

    let _ = std::fs::remove_file(&png_path);
    if !status.success() || !out_path.is_file() {
        return Err("ffmpeg failed to render the 9:16 Story MP4 snippet.".into());
    }

    Ok(SnippetExportResult {
        output_path: out_path,
        duration_secs: dur,
    })
}
