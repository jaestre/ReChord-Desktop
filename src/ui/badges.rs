use egui::{Align2, Color32, CornerRadius, FontId, Image, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2};

const HIRES_AUDIO_PNG: &[u8] = include_bytes!("../../assets/hires_audio.png");
const DSD_AUDIO_PNG: &[u8]   = include_bytes!("../../assets/dsd_audio.png");
const HIRES_VIDEO_PNG: &[u8] = include_bytes!("../../assets/hires_video.png");
const LOSSLESS_PNG: &[u8]    = include_bytes!("../../assets/quality/lossless.png");
const ATMOS_PNG: &[u8]       = include_bytes!("../../assets/quality/atmos.png");

const BADGE_BACKDROP: Color32 = Color32::from_rgb(18, 26, 48);

pub struct HiResBadges {
    pub audio_tex: TextureHandle,
    pub dsd_tex: TextureHandle,
    pub video_tex: TextureHandle,
    pub lossless_tex: TextureHandle,
    pub atmos_tex: TextureHandle,
}

impl HiResBadges {
    pub fn load(ctx: &egui::Context) -> Self {
        let audio_tex = load_embedded_png(ctx, "rechord_badge_hires_audio", HIRES_AUDIO_PNG);
        let dsd_tex = load_embedded_png(ctx, "rechord_badge_dsd_audio", DSD_AUDIO_PNG);
        let video_tex = load_embedded_png(ctx, "rechord_badge_hires_video", HIRES_VIDEO_PNG);
        let lossless_tex = load_embedded_png(ctx, "rechord_badge_lossless", LOSSLESS_PNG);
        let atmos_tex = load_embedded_png(ctx, "rechord_badge_atmos", ATMOS_PNG);
        Self { audio_tex, dsd_tex, video_tex, lossless_tex, atmos_tex }
    }
    pub fn show_audio(&self, ui: &mut Ui, side: f32) -> egui::Response {
        ui.add(Image::new((self.audio_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same(3)))
            .on_hover_text("Hi-Res AUDIO (Lossless >= 24-bit or > 48 kHz)")
    }
    pub fn show_dsd(&self, ui: &mut Ui, side: f32) -> egui::Response {
        ui.add(Image::new((self.dsd_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same(3)))
            .on_hover_text("DSD · Direct Stream Digital (1-bit High-Resolution Audio)")
    }
    pub fn show_video(&self, ui: &mut Ui, side: f32) -> egui::Response {
        ui.add(Image::new((self.video_tex.id(), Vec2::splat(side))).corner_radius(CornerRadius::same(3)))
            .on_hover_text("Hi-Res VIDEO (>= 1080p HD / 4K / HDR / 60fps)")
    }
    pub fn put_audio_at(&self, ui: &mut Ui, rect: Rect) {
        let side = rect.width().min(rect.height());
        let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
        ui.put(r, Image::new((self.audio_tex.id(), r.size())).corner_radius(CornerRadius::same(3)));
    }
    pub fn put_dsd_at(&self, ui: &mut Ui, rect: Rect) {
        let side = rect.width().min(rect.height());
        let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
        ui.put(r, Image::new((self.dsd_tex.id(), r.size())).corner_radius(CornerRadius::same(3)));
    }
    pub fn put_video_at(&self, ui: &mut Ui, rect: Rect) {
        let side = rect.width().min(rect.height());
        let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
        ui.put(r, Image::new((self.video_tex.id(), r.size())).corner_radius(CornerRadius::same(3)));
    }
}

pub fn is_dsd_format(format: &str, bit_depth: Option<u8>, sample_rate: u32) -> bool {
    let f = format.trim().to_ascii_uppercase();
    f.starts_with("DSD")
        || matches!(f.as_str(), "DSF" | "DFF")
        || bit_depth == Some(1)
        || sample_rate >= 2_700_000
}

fn load_embedded_png(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = image::load_from_memory(bytes).expect("embedded badge PNG must decode").to_rgba8();
    let (w, h) = img.dimensions();
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img), TextureOptions::LINEAR)
}

pub struct StreamBadge;
impl egui::Widget for StreamBadge {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(48.0, 16.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(18, 26, 48));
        painter.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, Color32::from_rgb(36, 50, 84)), egui::StrokeKind::Inside);
        painter.text(rect.center(), Align2::CENTER_CENTER, "STREAM", FontId::proportional(9.5), Color32::from_rgb(148, 163, 196));
        resp.on_hover_text("Streamed audio (YouTube Music / add-on)")
    }
}

fn paint_tag(ui: &mut Ui, label: &str, width: f32, fill: Color32, text_color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), fill);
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

pub fn source_quality_badge(
    ui: &mut Ui,
    format: &str,
    bit_depth: Option<u8>,
    sample_rate: u32,
    badges: &HiResBadges,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::hover());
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
    let is_atmos = f.contains("ATMOS") || f.contains("SPATIAL");
    let is_dsd = is_dsd_format(&f, bit_depth, sample_rate);
    let lossless = is_dsd
        || matches!(
            f.as_str(),
            "FLAC" | "ALAC" | "WAV" | "WAVE" | "AIFF" | "APE" | "WAVPACK" | "DSF" | "DFF" | "MQA"
        )
        || f.contains("LOSSLESS");
    let bd = bit_depth.unwrap_or(0);
    let hi_res = lossless && (bd >= 24 || sample_rate > 48_000);
    let p = ui.painter();

    let hover = if is_atmos {
        // The Atmos asset with the "Dolby" half omitted (UV crop), unstretched.
        let h = (rect.height() * 0.62).clamp(10.0, 18.0);
        let w = h * 2.3;
        let badge = Rect::from_center_size(rect.center(), Vec2::new(w, h));
        p.image(badges.atmos_tex.id(), badge, Rect::from_min_max(egui::Pos2::new(0.47, 0.0), egui::Pos2::new(1.0, 1.0)), Color32::from_rgb(242, 246, 255));
        "Spatial audio (Atmos)".to_string()
    } else if is_dsd {
        // Official gold metallic DSD Direct Stream Digital sticker (square, same slot as Hi-Res AUDIO).
        let side = rect.height().min(rect.width()).max(14.0);
        let badge = Rect::from_center_size(rect.center(), Vec2::splat(side));
        p.image(badges.dsd_tex.id(), badge, Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::WHITE);
        let lbl = if f.starts_with("DSD") { f.clone() } else { "DSD".to_string() };
        if sample_rate >= 2_700_000 {
            format!("{lbl} · Direct Stream Digital (1-bit · {:.2} MHz)", sample_rate as f64 / 1_000_000.0)
        } else {
            format!("{lbl} · Direct Stream Digital (1-bit)")
        }
    } else if hi_res {
        // The Hi-Res sticker keeps its exact square shape in every slot.
        let side = rect.height().min(rect.width()).max(14.0);
        let badge = Rect::from_center_size(rect.center(), Vec2::splat(side));
        p.image(badges.audio_tex.id(), badge, Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::WHITE);
        format!("Hi-Res AUDIO source ({}-bit · {} kHz)", if bd > 0 { bd.to_string() } else { "?".into() }, sample_rate / 1000)
    } else if lossless {
        // The Lossless wave asset only - no "Lossless" word.
        let h = (rect.height() * 0.72).clamp(10.0, 20.0);
        let w = h * 1.4;
        let ic = Rect::from_center_size(rect.center(), Vec2::new(w, h));
        p.image(badges.lossless_tex.id(), ic, Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::from_rgb(226, 234, 250));
        format!("Lossless {}-bit · {} kHz", if bd > 0 { bd.to_string() } else { "?".into() }, sample_rate / 1000)
    } else {
        let label = match f.as_str() {
            "FLAC" => "FLAC",
            "WAV" | "WAVE" => "WAV",
            "MP3" | "MPEG" => "MP3",
            "AAC" | "M4A" | "MP4" | "MPEG-4 AAC" => "AAC",
            "" => "AUDIO",
            other => other,
        };
        let pill = Rect::from_center_size(rect.center(), Vec2::new(42.0, 20.0));
        p.rect_filled(pill, CornerRadius::same(4), Color32::from_rgb(24, 33, 56));
        p.rect_stroke(pill, CornerRadius::same(4), Stroke::new(1.0, Color32::from_rgb(56, 74, 114)), egui::StrokeKind::Inside);
        p.text(pill.center(), Align2::CENTER_CENTER, label, FontId::proportional(10.0), Color32::from_rgb(148, 163, 196));
        format!("Source file: {label}")
    };
    ui.interact(rect, ui.id().with("src_quality"), Sense::hover()).on_hover_text(hover)
}
