use egui::{Align2, Color32, CornerRadius, FontId, Image, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2};

const HIRES_AUDIO_PNG: &[u8] = include_bytes!("../../assets/hires_audio.png");
const HIRES_VIDEO_PNG: &[u8] = include_bytes!("../../assets/hires_video.png");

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
        ui.add(Image::new((self.audio_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same(3)))
            .on_hover_text("Hi-Res AUDIO (Lossless >= 24-bit or > 48 kHz)")
    }
    pub fn show_video(&self, ui: &mut Ui, side: f32) -> egui::Response {
        ui.add(Image::new((self.video_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same(3)))
            .on_hover_text("Hi-Res VIDEO (>= 1080p HD / 4K / HDR / 60fps)")
    }
    pub fn put_audio_at(&self, ui: &mut Ui, rect: Rect) {
        ui.put(rect, Image::new((self.audio_tex.id(), rect.size())).corner_radius(CornerRadius::same(4)));
    }
    pub fn put_video_at(&self, ui: &mut Ui, rect: Rect) {
        ui.put(rect, Image::new((self.video_tex.id(), rect.size())).corner_radius(CornerRadius::same(4)));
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
