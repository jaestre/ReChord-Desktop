use std::path::{Path, PathBuf};
use image::{imageops, Rgba, RgbaImage};
use crate::library::TrackEntry;
use crate::platform::process_utils::hidden_command;

pub const STORY_WIDTH: u32 = 1080;
pub const STORY_HEIGHT: u32 = 1920;

#[derive(Debug, Clone)]
pub struct SnippetExportRequest {
    pub track: TrackEntry,
    pub start_secs: f64,
    pub duration_secs: u32,
    pub output_dir: PathBuf,
    pub cover_rgba: Option<(u32, u32, Vec<u8>)>,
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

pub fn compose_story_card_rgba(
    title: &str,
    artist: &str,
    album: &str,
    snippet_secs: u32,
    cover: Option<(u32, u32, &[u8])>,
) -> RgbaImage {
    let mut canvas = RgbaImage::from_pixel(STORY_WIDTH, STORY_HEIGHT, Rgba([10, 12, 18, 255]));
    let art_img = cover.and_then(|(w, h, rgba)| {
        if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
            return None;
        }
        RgbaImage::from_raw(w, h, rgba.to_vec())
    });

    if let Some(ref src) = art_img {
        let bg = imageops::resize(src, STORY_WIDTH / 6, STORY_HEIGHT / 6, imageops::FilterType::Triangle);
        let bg_full = imageops::resize(&bg, STORY_WIDTH, STORY_HEIGHT, imageops::FilterType::Triangle);
        for (dst, p) in canvas.pixels_mut().zip(bg_full.pixels()) {
            *dst = Rgba([
                (p[0] as u16 * 32 / 100) as u8,
                (p[1] as u16 * 32 / 100) as u8,
                (p[2] as u16 * 38 / 100) as u8,
                255,
            ]);
        }
    }

    let art_size = 560u32;
    let art_x = (STORY_WIDTH - art_size) / 2;
    let art_y = 350u32;
    if let Some(ref src) = art_img {
        let resized = imageops::resize(src, art_size, art_size, imageops::FilterType::Lanczos3);
        imageops::overlay(&mut canvas, &resized, i64::from(art_x), i64::from(art_y));
    } else {
        for y in art_y..(art_y + art_size) {
            for x in art_x..(art_x + art_size) {
                canvas.put_pixel(x, y, Rgba([32, 36, 48, 255]));
            }
        }
    }

    let band_y = 995u32;
    for y in band_y..(band_y + 6) {
        for x in 120..(STORY_WIDTH - 120) {
            canvas.put_pixel(x, y, Rgba([230, 92, 40, 255]));
        }
    }
    let _ = (title, artist, album, snippet_secs);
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
    let cover_ref = req
        .cover_rgba
        .as_ref()
        .map(|(w, h, v)| (*w, *h, v.as_slice()));
    let card_img = compose_story_card_rgba(
        &req.track.title,
        &req.track.artist,
        &req.track.album,
        dur,
        cover_ref,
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
