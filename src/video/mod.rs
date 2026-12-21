pub mod snippet_exporter;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::platform::process_utils::hidden_command;

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "avi", "mov", "webm", "m4v", "wmv", "ts", "m2ts", "flv", "vvc", "266", "hevc", "h265", "h264", "mpg", "mpeg"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VideoMetadata {
    pub width: u32, pub height: u32, pub codec: String, pub fps: f32,
    pub duration_secs: f64, pub bit_depth: u8, pub is_hdr: bool, pub audio_codec: String, pub audio_sample_rate: u32,
}
impl VideoMetadata {
    pub fn is_hi_res_video(&self) -> bool { self.height >= 1080 || self.is_hdr || self.bit_depth >= 10 || self.fps >= 59.0 }
    pub fn resolution_label(&self) -> String {
        if self.height >= 4320 { format!("8K UHD ({}×{})", self.width, self.height) }
        else if self.height >= 2160 { format!("4K UHD ({}×{})", self.width, self.height) }
        else if self.height >= 1440 { format!("1440p QHD ({}×{})", self.width, self.height) }
        else if self.height >= 1080 { format!("1080p HD ({}×{})", self.width, self.height) }
        else if self.height > 0 { format!("{}p ({}×{})", self.height, self.width, self.height) }
        else { "Video".into() }
    }
}
pub fn is_video_extension(ext: &str) -> bool { VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) }
pub fn canonical_video_codec_name(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "vvc" | "h266" | "vvc1" => "H.266 / VVC".into(), "hevc" | "h265" | "hvc1" | "hev1" => "H.265 / HEVC".into(),
        "h264" | "avc" | "avc1" => "H.264 / AVC".into(), "av1" | "av01" => "AV1".into(), "vp9" => "VP9".into(),
        "mpeg4" | "xvid" | "divx" => "MPEG-4 / AVI".into(), other if !other.is_empty() => other.to_uppercase(), _ => "Video".into(),
    }
}
pub fn probe_video_file(path: &Path) -> VideoMetadata {
    let mut meta = VideoMetadata { codec: path.extension().and_then(|e| e.to_str()).map(canonical_video_codec_name).unwrap_or_else(|| "Video".into()), fps: 30.0, bit_depth: 8, audio_sample_rate: 48_000, ..Default::default() };
    let Ok(out) = hidden_command("ffprobe").args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams", path.to_str().unwrap_or("")]).stdout(Stdio::piped()).stderr(Stdio::null()).output() else { return meta; };
    if !out.status.success() { return meta; }
    let Ok(json) = serde_json::from_slice::<Value>(&out.stdout) else { return meta; };
    if let Some(dur) = json.pointer("/format/duration").and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok()) { meta.duration_secs = dur; }
    if let Some(streams) = json.get("streams").and_then(|v| v.as_array()) {
        for s in streams {
            let stype = s.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
            if stype == "video" && meta.width == 0 {
                meta.width = s.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                meta.height = s.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if let Some(c) = s.get("codec_name").and_then(|v| v.as_str()) { meta.codec = canonical_video_codec_name(c); }
                if let Some(rfr) = s.get("avg_frame_rate").or_else(|| s.get("r_frame_rate")).and_then(|v| v.as_str()) {
                    if let Some((num, den)) = rfr.split_once('/') { if let (Ok(n), Ok(d)) = (num.parse::<f32>(), den.parse::<f32>()) { if d > 0.0 { meta.fps = (n / d).clamp(1.0, 240.0); } } }
                }
                if s.get("pix_fmt").and_then(|v| v.as_str()).unwrap_or("").contains("10") { meta.bit_depth = 10; }
                let ctr = s.get("color_transfer").and_then(|v| v.as_str()).unwrap_or("");
                if ctr.contains("smpte2084") || ctr.contains("arib-std-b67") { meta.is_hdr = true; }
            } else if stype == "audio" && meta.audio_codec.is_empty() {
                meta.audio_codec = s.get("codec_name").and_then(|v| v.as_str()).unwrap_or("AAC").to_uppercase();
                if let Some(sr) = s.get("sample_rate").and_then(|v| v.as_str()).and_then(|x| x.parse::<u32>().ok()) { meta.audio_sample_rate = sr; }
            }
        }
    }
    meta
}
#[derive(Debug, Clone)]
pub struct DecodedVideoFrame { pub width: usize, pub height: usize, pub rgba: Vec<u8>, pub frame_seq: u64 }
pub struct VideoPlaybackEngine {
    pub active_path: Option<String>, pub metadata: VideoMetadata, pub is_playing: bool, pub status_message: String,
    pub latest_frame: Arc<RwLock<Option<DecodedVideoFrame>>>,
    position_ms: Arc<AtomicU64>, duration_ms: Arc<AtomicU64>, paused_flag: Arc<AtomicBool>, stop_flag: Arc<AtomicBool>, child_pid: Arc<AtomicU32>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Default for VideoPlaybackEngine { fn default() -> Self { Self::new() } }
impl VideoPlaybackEngine {
    pub fn new() -> Self {
        Self { active_path: None, metadata: VideoMetadata::default(), is_playing: false, status_message: "Idle".into(), latest_frame: Arc::new(RwLock::new(None)), position_ms: Arc::new(AtomicU64::new(0)), duration_ms: Arc::new(AtomicU64::new(0)), paused_flag: Arc::new(AtomicBool::new(false)), stop_flag: Arc::new(AtomicBool::new(false)), child_pid: Arc::new(AtomicU32::new(0)), worker: None }
    }
    pub fn is_active(&self) -> bool { self.active_path.is_some() }
    pub fn position_ms(&self) -> u64 { self.position_ms.load(Ordering::Relaxed) }
    pub fn duration_ms(&self) -> u64 { self.duration_ms.load(Ordering::Relaxed) }
    pub fn progress_01(&self) -> f32 { let d = self.duration_ms(); if d == 0 { 0.0 } else { (self.position_ms() as f32 / d as f32).clamp(0.0, 1.0) } }
    pub fn play_video(&mut self, path: &Path, start_secs: f64) { self.play_video_delayed(path, start_secs, 0); }
    pub fn play_video_delayed(&mut self, path: &Path, start_secs: f64, delay_ms: u64) {
        let path_key = path.to_string_lossy().to_string();
        let cached_meta = if self.active_path.as_deref() == Some(path_key.as_str()) && self.metadata.duration_secs > 0.0 && self.metadata.width > 0 { Some(self.metadata.clone()) } else { None };
        self.stop();
        let meta = cached_meta.unwrap_or_else(|| probe_video_file(path));
        self.duration_ms.store((meta.duration_secs * 1000.0) as u64, Ordering::Relaxed);
        self.position_ms.store((start_secs.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
        self.metadata = meta.clone(); self.active_path = Some(path_key.clone()); self.is_playing = true;
        self.paused_flag.store(false, Ordering::Relaxed); self.stop_flag.store(false, Ordering::Relaxed);
        self.status_message = format!("Playing {} · {} ({:.0} fps)", meta.codec, meta.resolution_label(), meta.fps);
        let (out_w, out_h) = if meta.width > 0 && meta.height > 0 {
            let scale = (1280.0 / meta.width as f32).min(720.0 / meta.height as f32).min(1.0);
            ((((meta.width as f32 * scale) as usize) & !1).max(320), (((meta.height as f32 * scale) as usize) & !1).max(180))
        } else { (960, 540) };
        let fps = meta.fps.clamp(15.0, 60.0);
        let (frame_arc, pos_arc, paused_arc, stop_arc, pid_arc) = (Arc::clone(&self.latest_frame), Arc::clone(&self.position_ms), Arc::clone(&self.paused_flag), Arc::clone(&self.stop_flag), Arc::clone(&self.child_pid));
        self.worker = Some(thread::spawn(move || {
            let is_network = path_key.starts_with("http://") || path_key.starts_with("https://");
            let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
            if is_network {
                // Smooth a jittery stream: reconnect instead of ending the decode,
                // buffer generously and keep a queue between demuxer and decoder.
                for a in ["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "5", "-rw_timeout", "15000000", "-thread_queue_size", "1024", "-fflags", "+genpts+discardcorrupt"] { args.push(a.into()); }
            }
            for a in ["-ss", &format!("{:.3}", start_secs.max(0.0)), "-i", &path_key, "-vf", &format!("scale={out_w}:{out_h},fps={fps:.2}"), "-pix_fmt", "rgba", "-f", "rawvideo", "-"] { args.push(a.into()); }
            let Ok(mut child) = hidden_command("ffmpeg").args(&args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return; };
            pid_arc.store(child.id(), Ordering::Relaxed);
            let Some(mut stdout) = child.stdout.take() else { let _ = child.kill(); pid_arc.store(0, Ordering::Relaxed); return; };
            if delay_ms > 0 {
                let until = Instant::now() + Duration::from_millis(delay_ms);
                while Instant::now() < until && !stop_arc.load(Ordering::Relaxed) { thread::sleep(Duration::from_millis(10)); }
                if stop_arc.load(Ordering::Relaxed) { let _ = child.kill(); let _ = child.wait(); pid_arc.store(0, Ordering::Relaxed); return; }
            }
            let (mut buf, frame_period, mut seq, mut next_tick) = (vec![0u8; out_w * out_h * 4], Duration::from_secs_f64(1.0 / fps as f64), 0u64, Instant::now());
            while !stop_arc.load(Ordering::Relaxed) {
                while paused_arc.load(Ordering::Relaxed) && !stop_arc.load(Ordering::Relaxed) { thread::sleep(Duration::from_millis(20)); next_tick = Instant::now(); }
                if stop_arc.load(Ordering::Relaxed) || stdout.read_exact(&mut buf).is_err() { break; }
                seq = seq.wrapping_add(1);
                pos_arc.store((start_secs * 1000.0) as u64 + ((seq as f64 / fps as f64) * 1000.0) as u64, Ordering::Relaxed);
                if let Ok(mut slot) = frame_arc.write() { *slot = Some(DecodedVideoFrame { width: out_w, height: out_h, rgba: buf.clone(), frame_seq: seq }); }
                next_tick += frame_period;
                let now = Instant::now(); if next_tick > now { thread::sleep(next_tick - now); } else { next_tick = now; }
            }
            let _ = child.kill(); let _ = child.wait(); pid_arc.store(0, Ordering::Relaxed);
        }));
    }
    pub fn toggle_pause(&mut self) { if !self.is_active() { return; } self.is_playing = !self.is_playing; self.paused_flag.store(!self.is_playing, Ordering::Relaxed); }
    pub fn seek_to_fraction(&mut self, frac_01: f32) {
        let dur_ms = self.duration_ms(); let Some(path_str) = self.active_path.clone() else { return; }; if dur_ms == 0 { return; }
        let was_playing = self.is_playing; self.play_video(Path::new(&path_str), (frac_01.clamp(0.0, 1.0) as f64 * dur_ms as f64) / 1000.0);
        if !was_playing { self.toggle_pause(); }
    }
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        let pid = self.child_pid.load(Ordering::Relaxed);
        if pid != 0 {
            #[cfg(windows)]
            {
                let _ = hidden_command("taskkill")
                    .args(["/PID", &pid.to_string(), "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(unix)]
            {
                let _ = std::process::Command::new("kill")
                    .args(["-TERM", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            self.child_pid.store(0, Ordering::Relaxed);
        }
        if let Some(h) = self.worker.take() { let _ = h.join(); }
        self.is_playing = false; self.active_path = None;
        if let Ok(mut slot) = self.latest_frame.write() { *slot = None; }
    }
}
impl Drop for VideoPlaybackEngine { fn drop(&mut self) { self.stop(); } }

pub fn extract_audio_to_cache(path: &Path, cache_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(cache_dir).map_err(|e| format!("cannot create audio cache dir: {e}"))?;
    let stem: String = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video").chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let dest = cache_dir.join(format!("{}.m4a", if stem.is_empty() { "video" } else { &stem }));
    if dest.exists() && dest.metadata().map(|m| m.len() > 1024).unwrap_or(false) { return Ok(dest); }
    let (src, dst) = (path.to_str().unwrap_or(""), dest.to_str().unwrap_or(""));
    if let Ok(st) = hidden_command("ffmpeg").args(["-y", "-hide_banner", "-loglevel", "error", "-i", src, "-vn", "-c:a", "copy", dst]).status() { if st.success() && dest.exists() { return Ok(dest); } }
    match hidden_command("ffmpeg").args(["-y", "-hide_banner", "-loglevel", "error", "-i", src, "-vn", "-c:a", "aac", "-b:a", "192k", dst]).status() {
        Ok(st) if st.success() && dest.exists() => Ok(dest), _ => Err("ffmpeg could not extract the video audio track (is ffmpeg on PATH?)".into()),
    }
}
