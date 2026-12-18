use egui::{Align2, Color32, CornerRadius, FontId, Image, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2};

const HIRES_AUDIO_PNG: &[u8] = include_bytes!("../../assets/hires_audio.png");
const HIRES_VIDEO_PNG: &[u8] = include_bytes!("../../assets/hires_video.png");

/// The backdrop-coloured disc every source-quality sticker sits on. Keeping
/// one fixed circular shape stops the attached PNG from being stretched when
/// the hosting slot is wider than it is tall.
const BADGE_BACKDROP: Color32 = Color32::from_rgb(14, 34, 58);

pub struct HiResBadges {
    pub audio_tex: TextureHandle,
    pub video_tex: TextureHandle,
}

impl HiResBadges {
    pub fn load(ctx: &egui::Context) -> Self {
        let audio_tex = load_embedded_png(ctx, "rechord_badge_hires_audio", HIRES_AUDIO_PNG);
        let video_tex = load_embedded_png(ctx, "rechord_badge_hires_video", HIRES_VIDEO_PNG);
        Self { audio_tex, video_tex }
    }
    pub fn show_audio(&self, ui: &mut Ui, side: f32) -> egui::Response {
        ui.add(Image::new((self.audio_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same((side * 0.5) as u8)))
            .on_hover_text("Hi-Res AUDIO (Lossless >= 24-bit or > 48 kHz)")
    }
    pub fn show_video(&self, ui: &mut Ui, side: f32) -> egui::Response {
        ui.add(Image::new((self.video_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same((side * 0.5) as u8)))
            .on_hover_text("Hi-Res VIDEO (>= 1080p HD / 4K / HDR / 60fps)")
    }
    pub fn put_audio_at(&self, ui: &mut Ui, rect: Rect) {
        let side = rect.width().min(rect.height());
        let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
        ui.put(r, Image::new((self.audio_tex.id(), r.size())).corner_radius(CornerRadius::same((side * 0.5) as u8)));
    }
    pub fn put_video_at(&self, ui: &mut Ui, rect: Rect) {
        let side = rect.width().min(rect.height());
        let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
        ui.put(r, Image::new((self.video_tex.id(), r.size())).corner_radius(CornerRadius::same((side * 0.5) as u8)));
    }
}

fn load_embedded_png(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = image::load_from_memory(bytes).expect("embedded Hi-Res logo PNG must decode").to_rgba8();
    let (w, h) = img.dimensions();
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img), TextureOptions::LINEAR)
}

pub struct StreamBadge;
impl egui::Widget for StreamBadge {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(48.0, 16.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(16, 34, 54));
        painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, Color32::from_rgb(42, 92, 145)), egui::StrokeKind::Inside);
        painter.text(rect.center(), Align2::CENTER_CENTER, "STREAM", FontId::proportional(9.5), Color32::from_rgb(100, 180, 255));
        resp.on_hover_text("Streamed audio (YouTube Music / add-on)")
    }
}

fn paint_tag(ui: &mut Ui, label: &str, width: f32, fill: Color32, text_color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(9.5), text_color);
    resp
}

pub struct YoutubeBadge;
impl egui::Widget for YoutubeBadge {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        paint_tag(ui, "YOUTUBE", 58.0, Color32::from_rgb(205, 32, 32), Color32::WHITE).on_hover_text("Downloaded from YouTube Music")
    }
}

pub struct SpotifyBadge;
impl egui::Widget for SpotifyBadge {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        paint_tag(ui, "SPOTIFY", 58.0, Color32::from_rgb(24, 160, 70), Color32::WHITE).on_hover_text("Imported from Spotify")
    }
}

pub fn source_tag_badge(ui: &mut Ui, tag: crate::library::TrackTag) -> egui::Response {
    match tag {
        crate::library::TrackTag::Stream => ui.add(StreamBadge),
        crate::library::TrackTag::YouTube => ui.add(YoutubeBadge),
        crate::library::TrackTag::Spotify => ui.add(SpotifyBadge),
    }
}

/// Source-file quality marker for the slot where the Hi-Res AUDIO logo lives.
/// The Hi-Res logo for hi-res lossless, otherwise FLAC/MP3/AAC/WAV.
pub fn source_quality_badge(
    ui: &mut Ui,
    format: &str,
    bit_depth: Option<u8>,
    sample_rate: u32,
    badges: &HiResBadges,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
    paint_source_quality(ui, rect, format, bit_depth, sample_rate, badges)
}

pub fn paint_source_quality(
    ui: &mut Ui,
    rect: Rect,
    format: &str,
    bit_depth: Option<u8>,
    sample_rate: u32,
    badges: &HiResBadges,
) -> egui::Response {
    let f = format.trim().to_ascii_uppercase();
    let lossless = matches!(
        f.as_str(),
        "FLAC" | "ALAC" | "WAV" | "WAVE" | "AIFF" | "APE" | "WAVPACK" | "DSF" | "DFF" | "MQA"
    ) || f.contains("LOSSLESS");
    let bd = bit_depth.unwrap_or(0);
    let hi_res = lossless && (bd >= 24 || sample_rate > 48_000);

    // One circular, backdrop-coloured shape for every source quality. The
    // artwork is always fitted into a square inside it, never stretched.
    let side = rect.height().max(20.0).min(rect.width()).min(rect.height().max(20.0));
    let center = rect.center();
    let radius = side * 0.5;
    let p = ui.painter();
    p.circle_filled(center, radius, BADGE_BACKDROP);
    p.circle_stroke(center, radius, Stroke::new(1.0, Color32::from_white_alpha(52)));
    p.circle_stroke(center, radius * 0.86, Stroke::new(1.0, Color32::from_white_alpha(18)));

    let hover = if hi_res {
        let art = Rect::from_center_size(center, Vec2::splat(side * 0.74));
        p.image(
            badges.audio_tex.id(),
            art,
            Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        format!("Hi-Res AUDIO source ({}-bit · {} kHz)", if bd > 0 { bd.to_string() } else { "?".into() }, sample_rate / 1000)
    } else {
        let label = match f.as_str() {
            "FLAC" => "FLAC",
            "WAV" | "WAVE" => "WAV",
            "MP3" | "MPEG" => "MP3",
            "AAC" | "M4A" | "MP4" | "MPEG-4 AAC" => "AAC",
            "" => "AUDIO",
            other => other,
        };
        let text_col = match label {
            "FLAC" => Color32::from_rgb(160, 245, 196),
            "WAV" => Color32::from_rgb(158, 214, 255),
            "MP3" => Color32::from_rgb(255, 220, 150),
            "AAC" => Color32::from_rgb(230, 190, 255),
            _ => Color32::from_gray(220),
        };
        p.text(
            center,
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(if label.len() > 3 { 7.2 } else { 8.5 }),
            text_col,
        );
        format!("Source file: {label}")
    };
    ui.interact(rect, ui.id().with("src_quality"), Sense::hover()).on_hover_text(hover)
}
