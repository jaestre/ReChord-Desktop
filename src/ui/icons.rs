use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use crate::audio::player_controller::RepeatMode;

/// Loads an image file as an icon texture, keying out `key`-coloured pixels
/// connected to the image border (so white/black backdrops become
/// transparent without punching holes in enclosed artwork). Cached per egui
/// context. The bitmap is downscaled first, which keeps the flood fill cheap.
pub fn icon_image_texture(
    ctx: &egui::Context,
    id: &str,
    bytes: &[u8],
    key: [u8; 3],
) -> Option<egui::TextureHandle> {
    let cache_key = egui::Id::new(("icon_img", id));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(cache_key)) {
        return Some(tex);
    }
    let src = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (src.width(), src.height());
    let scale = 128.0 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
    let mut img = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle);
    // Artwork with its own alpha channel needs no keying.
    let has_alpha = img.pixels().any(|p| p[3] < 250);
    if !has_alpha {
        // Flood fill the key colour from the border.
        let tol2 = 42i32 * 42i32 * 3;
        let dist2 = |p: &image::Rgba<u8>| -> i32 {
            let d = |a: u8, b: u8| (a as i32 - b as i32) * (a as i32 - b as i32);
            d(p[0], key[0]) + d(p[1], key[1]) + d(p[2], key[2])
        };
        let mut stack: Vec<(u32, u32)> = Vec::new();
        for x in 0..nw {
            stack.push((x, 0));
            stack.push((x, nh - 1));
        }
        for y in 0..nh {
            stack.push((0, y));
            stack.push((nw - 1, y));
        }
        while let Some((x, y)) = stack.pop() {
            let px = img.get_pixel_mut(x, y);
            if px[3] == 0 || dist2(px) > tol2 {
                continue;
            }
            px[3] = 0;
            if x > 0 { stack.push((x - 1, y)); }
            if y > 0 { stack.push((x, y - 1)); }
            if x + 1 < nw { stack.push((x + 1, y)); }
            if y + 1 < nh { stack.push((x, y + 1)); }
        }
    }
    // Icon sheets stack several sizes vertically: keep the first (largest) band.
    let row_has = |img: &image::RgbaImage, y: u32| (0..nw).any(|x| img.get_pixel(x, y)[3] > 8);
    if let Some(first) = (0..nh).find(|&y| row_has(&img, y)) {
        let mut end = first;
        while end + 1 < nh && row_has(&img, end + 1) { end += 1; }
        if end + 1 < nh && (end + 1..nh).any(|y| row_has(&img, y)) {
            img = image::imageops::crop(&mut img, 0, first, nw, end - first + 1).to_image();
        }
    }
    // Crop to the visible artwork so the glyph fills the slot it is drawn in.
    let (iw, ih) = img.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (iw, ih, 0u32, 0u32);
    for y in 0..ih {
        for x in 0..iw {
            if img.get_pixel(x, y)[3] > 8 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let img = image::imageops::crop(&mut img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    let tex = ctx.load_texture(id, color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(cache_key, tex.clone()));
    Some(tex)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    LayoutSwitch,
    MoreDots,
    ShareArrow,
    HeartOutline,
    HeartFilled,
    PrevTrack,
    NextTrack,
    Play,
    Pause,
    StopSquare,
    LyricsBubble,
    Cast,
    Headphones,
    UsbDac,
    QueueList,
    PlayNext,
    AddQueue,
    SpeakerLow,
    SpeakerHigh,
    Waveform,
    SlidersEq,
    Shuffle,
    RepeatOff,
    RepeatAll,
    RepeatOne,
    InfoCircle,
    Sparkles,
    Check,
    ChevronRight,
    PhonePc,
    PeopleGroup,
    SpatialSpeaker,
    StarFilled,
    StarOutline,
    LibraryGrid,
    LibraryAdd,
    Download,
    GlobeMusic,
    AddonPlug,
    SettingsGear,
    SearchGlass,
    Home,
    Binoculars,
    Telescope,
    RecordCrate,
    Microphone,
    Tidal,
    MusicNote,
    Disc,
    Person,
    Calendar,
    Folder,
    PlaylistLines,
    BadgeSeal,
    Clock,
    TrendUp,
    ExploreGrid,
    AlbumArtist,
    GenreCluster,
    LocalMusic,
    ReChordLogoMark,
}

impl IconKind {
    pub fn from_repeat_mode(mode: RepeatMode) -> Self {
        match mode {
            RepeatMode::Off => Self::RepeatOff,
            RepeatMode::All => Self::RepeatAll,
            RepeatMode::One => Self::RepeatOne,
        }
    }
}

/// Complete ReChord Android icon renderer (`BitChordIcons.kt` + `SfIcons.kt` + `ic_widget_*.xml` + `ic_logo.xml`).
pub fn draw_icon(painter: &Painter, kind: IconKind, c: Pos2, r: f32, color: Color32) {
    let sw = (r * (2.2 / 12.0)).clamp(1.45, 2.65);
    let stroke = Stroke::new(sw, color);
    let p24 = |x: f32, y: f32| Pos2::new(c.x + (x - 12.0) * (r / 12.0), c.y + (y - 12.0) * (r / 12.0));
    let p256 = |x: f32, y: f32| Pos2::new(c.x + (x - 128.0) * (r / 100.0), c.y + (y - 132.0) * (r / 100.0));
    let p512 = |x: f32, y: f32| Pos2::new(c.x + (x - 256.0) * (r / 256.0), c.y + (y - 256.0) * (r / 256.0));

    match kind {
        IconKind::Play => {
            let pts = vec![p24(6.8, 4.8), p24(19.2, 12.0), p24(6.8, 19.2)];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::new(sw * 0.85, color)));
        }
        IconKind::Pause => {
            let bar_w = (r * (3.6 / 12.0)).max(2.2);
            let rad = (bar_w * 0.5).round().clamp(1.0, 12.0) as u8;
            for x in [8.2_f32, 15.8] {
                let top = p24(x, 6.8);
                let bot = p24(x, 17.2);
                let rect = Rect::from_min_max(
                    Pos2::new(top.x - bar_w * 0.5, top.y - bar_w * 0.25),
                    Pos2::new(bot.x + bar_w * 0.5, bot.y + bar_w * 0.25),
                );
                painter.rect_filled(rect, CornerRadius::same(rad), color);
            }
        }
        IconKind::StopSquare => {
            painter.rect_filled(
                Rect::from_min_max(p24(6.6, 6.6), p24(17.4, 17.4)),
                CornerRadius::same((r * 0.22).round().clamp(2.0, 8.0) as u8),
                color,
            );
        }
        IconKind::PrevTrack => {
            let bar_st = Stroke::new((r * (2.4 / 12.0)).max(1.6), color);
            painter.line_segment([p24(7.0, 7.4), p24(7.0, 16.6)], bar_st);
            let tri = vec![p24(16.6, 7.7), p24(16.6, 16.3), p24(10.7, 12.0)];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::new(sw * 0.80, color)));
        }
        IconKind::NextTrack => {
            let bar_st = Stroke::new((r * (2.4 / 12.0)).max(1.6), color);
            let tri = vec![p24(7.4, 7.7), p24(7.4, 16.3), p24(13.3, 12.0)];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::new(sw * 0.80, color)));
            painter.line_segment([p24(17.0, 7.4), p24(17.0, 16.6)], bar_st);
        }
        IconKind::MoreDots => {
            let dr = (r * (1.65 / 12.0)).max(1.3);
            for x in [6.2_f32, 12.0, 17.8] {
                painter.circle_filled(p24(x, 12.0), dr, color);
            }
        }
        IconKind::HeartOutline | IconKind::HeartFilled => {
            let mut pts = Vec::with_capacity(29);
            for i in 0..=28 {
                let t = (i as f32 / 28.0) * std::f32::consts::TAU;
                let x = 16.0 * t.sin().powi(3);
                let y = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                pts.push(p24(12.0 + x * 0.53, 12.3 + y * 0.53));
            }
            if kind == IconKind::HeartFilled {
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::new(sw * 0.45, color)));
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        IconKind::StarFilled | IconKind::StarOutline => {
            let pts = [
                p24(12.0, 3.86), p24(14.33, 9.66), p24(20.56, 10.08), p24(15.77, 14.08), p24(17.29, 20.14),
                p24(12.0, 16.82), p24(6.71, 20.14), p24(8.23, 14.08), p24(3.44, 10.08), p24(9.67, 9.66),
            ];
            if kind == IconKind::StarFilled {
                for i in 0..5 {
                    painter.add(egui::Shape::convex_polygon(
                        vec![c, pts[(i * 2 + 9) % 10], pts[i * 2], pts[(i * 2 + 1) % 10]],
                        color,
                        Stroke::new(sw * 0.55, color),
                    ));
                }
            } else {
                painter.add(egui::Shape::closed_line(pts.to_vec(), stroke));
            }
        }
        IconKind::Home => {
            // Roof + walls + door as simple outline strokes. (The previous
            // three-polygon design was non-convex and rendered as a giant X.)
            painter.add(egui::Shape::line(
                vec![p24(3.8, 11.2), p24(12.0, 4.2), p24(20.2, 11.2)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![p24(5.6, 10.1), p24(5.6, 19.7), p24(18.4, 19.7), p24(18.4, 10.1)],
                stroke,
            ));
            painter.rect_stroke(
                Rect::from_min_max(p24(9.9, 14.6), p24(14.1, 19.7)),
                CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        IconKind::LayoutSwitch => {
            let card = vec![p24(12.0, 5.0), p24(18.6, 11.6), p24(12.0, 18.6), p24(5.4, 12.0)];
            painter.add(egui::Shape::closed_line(card, stroke));
            for sign in [-1.0_f32, 1.0] {
                let mut arc = Vec::with_capacity(9);
                for i in 0..=8 {
                    let a = (if sign > 0.0 { -0.75 } else { 2.39 }) + (i as f32 / 8.0) * 1.15;
                    arc.push(p24(12.0 + a.cos() * 9.2, 12.0 + a.sin() * 9.2));
                }
                painter.add(egui::Shape::line(arc, Stroke::new(sw * 0.78, color.gamma_multiply(0.82))));
            }
        }
        IconKind::LyricsBubble => {
            let bubble = Rect::from_min_max(p24(3.0, 3.5), p24(21.0, 18.0));
            let cr = (r * (3.0 / 12.0)).round().clamp(2.0, 10.0) as u8;
            painter.rect_stroke(bubble, CornerRadius::same(cr), stroke, egui::StrokeKind::Middle);
            painter.add(egui::Shape::line(vec![p24(6.0, 17.8), p24(6.0, 21.0), p24(10.0, 17.8)], stroke));
            for qx in [7.6_f32, 12.8] {
                painter.rect_filled(Rect::from_min_max(p24(qx, 8.0), p24(qx + 3.0, 11.1)), CornerRadius::same(1), color);
                painter.line_segment([p24(qx + 2.4, 11.0), p24(qx + 0.7, 13.4)], Stroke::new(sw * 0.75, color));
            }
        }
        IconKind::Headphones => {
            let mut arc = Vec::with_capacity(19);
            for i in 0..=18 {
                let a = std::f32::consts::PI + (i as f32 / 18.0) * std::f32::consts::PI;
                arc.push(p24(12.0 + a.cos() * 7.6, 12.6 + a.sin() * 7.6));
            }
            painter.add(egui::Shape::line(arc, stroke));
            for cx_u in [5.3_f32, 18.7] {
                painter.rect_filled(
                    Rect::from_min_max(p24(cx_u - 1.8, 12.0), p24(cx_u + 1.8, 19.0)),
                    CornerRadius::same((r * 0.25).round().clamp(2.0, 6.0) as u8),
                    color,
                );
            }
        }
        IconKind::Cast => {
            let ap = |x: f32, y: f32| Pos2::new(c.x + (x - 12.8) * (r / 13.8), c.y + (y - 13.2) * (r / 13.8));
            let ring_st = Stroke::new((sw * 0.82).max(1.2), color);
            for rad_u in [12.1_f32, 8.45, 4.8] {
                let mut arc = Vec::with_capacity(25);
                for i in 0..=24 {
                    let a = -std::f32::consts::PI * 1.24 + (i as f32 / 24.0) * (std::f32::consts::PI * 1.48);
                    arc.push(ap(12.80 + a.cos() * rad_u, 12.81 + a.sin() * rad_u));
                }
                painter.add(egui::Shape::line(arc, ring_st));
            }
            let tri = vec![ap(12.78, 15.65), ap(20.55, 24.90), ap(5.02, 24.90)];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::new(sw * 0.65, color)));
        }
        IconKind::UsbDac => {
            let plug = Rect::from_min_max(p24(8.4, 3.6), p24(15.6, 8.0));
            painter.rect_stroke(plug, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
            let body = Rect::from_min_max(p24(6.8, 8.0), p24(17.2, 15.2));
            painter.rect_filled(body, CornerRadius::same((r * 0.2).round().clamp(2.0, 6.0) as u8), color);
            painter.line_segment([p24(12.0, 15.2), p24(12.0, 20.8)], Stroke::new(sw * 1.15, color));
        }
        IconKind::PlayNext => {
            let tri = vec![p24(3.4, 5.6), p24(8.2, 8.5), p24(3.4, 11.4)];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::new(sw * 0.5, color)));
            painter.line_segment([p24(10.6, 6.8), p24(20.4, 6.8)], stroke);
            painter.line_segment([p24(3.8, 12.6), p24(20.4, 12.6)], stroke);
            painter.line_segment([p24(3.8, 18.0), p24(16.8, 18.0)], stroke);
        }
        IconKind::AddQueue => {
            painter.line_segment([p24(3.8, 6.5), p24(20.2, 6.5)], stroke);
            painter.line_segment([p24(3.8, 12.0), p24(14.5, 12.0)], stroke);
            painter.line_segment([p24(3.8, 17.5), p24(12.5, 17.5)], stroke);
            painter.line_segment([p24(17.5, 13.5), p24(17.5, 19.9)], stroke);
            painter.line_segment([p24(14.3, 16.7), p24(20.7, 16.7)], stroke);
        }
        IconKind::QueueList => {
            let dot_r = (r * (1.25 / 12.0)).max(1.2);
            for y in [6.0_f32, 12.0, 18.0] {
                painter.circle_filled(p24(3.1, y), dot_r, color);
                painter.line_segment([p24(8.0, y), p24(21.0, y)], stroke);
            }
        }
        IconKind::SpeakerLow | IconKind::SpeakerHigh => {
            let cone = vec![p24(4.4, 9.4), p24(8.4, 9.4), p24(12.8, 5.6), p24(12.8, 18.4), p24(8.4, 14.6), p24(4.4, 14.6)];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::new(sw * 0.45, color)));
            let waves: &[f32] = if kind == IconKind::SpeakerHigh { &[4.2, 7.2] } else { &[4.2] };
            for &wr in waves {
                let mut arc = Vec::with_capacity(11);
                for i in 0..=10 {
                    let a = -0.66 + (i as f32 / 10.0) * 1.32;
                    arc.push(p24(12.4 + a.cos() * wr, 12.0 + a.sin() * wr));
                }
                painter.add(egui::Shape::line(arc, Stroke::new(sw * 0.88, color)));
            }
        }
        IconKind::Waveform => {
            for (x, y0, y1) in [(5.0, 15.5, 8.5), (9.7, 18.5, 5.5), (14.3, 16.5, 7.5), (19.0, 14.5, 9.5)] {
                painter.line_segment([p24(x, y0), p24(x, y1)], stroke);
            }
        }
        IconKind::SlidersEq => {
            for (x, ky) in [(6.2_f32, 15.4_f32), (12.0, 8.4), (17.8, 14.0)] {
                painter.line_segment([p24(x, 4.4), p24(x, 19.6)], stroke);
                painter.circle_filled(p24(x, ky), (r * (2.25 / 12.0)).max(1.8), color);
            }
        }
        IconKind::Shuffle => {
            painter.add(egui::Shape::line(vec![p24(3.4, 7.4), p24(7.0, 7.4), p24(16.6, 16.6), p24(20.6, 16.6)], stroke));
            painter.add(egui::Shape::line(vec![p24(18.1, 14.1), p24(20.6, 16.6), p24(18.1, 19.1)], stroke));
            painter.add(egui::Shape::line(vec![p24(3.4, 16.6), p24(7.0, 16.6), p24(9.8, 13.9)], stroke));
            painter.add(egui::Shape::line(vec![p24(13.9, 10.1), p24(16.6, 7.4), p24(20.6, 7.4)], stroke));
            painter.add(egui::Shape::line(vec![p24(18.1, 4.9), p24(20.6, 7.4), p24(18.1, 9.9)], stroke));
        }
        IconKind::RepeatOff | IconKind::RepeatAll | IconKind::RepeatOne => {
            let draw_col = if kind == IconKind::RepeatOff { color.gamma_multiply(0.55) } else { color };
            let st = Stroke::new(sw, draw_col);
            let mut loop_pts = Vec::with_capacity(28);
            for i in 0..=12 {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 12.0) * std::f32::consts::PI;
                loop_pts.push(p24(15.4 + a.cos() * 4.4, 12.0 + a.sin() * 4.4));
            }
            for i in 0..=12 {
                let a = std::f32::consts::FRAC_PI_2 + (i as f32 / 12.0) * std::f32::consts::PI;
                loop_pts.push(p24(8.6 + a.cos() * 4.4, 12.0 + a.sin() * 4.4));
            }
            painter.add(egui::Shape::closed_line(loop_pts, st));
            painter.add(egui::Shape::line(vec![p24(13.5, 5.7), p24(15.4, 7.6), p24(13.5, 9.5)], st));
            painter.add(egui::Shape::line(vec![p24(10.5, 14.5), p24(8.6, 16.4), p24(10.5, 18.3)], st));
            if kind == IconKind::RepeatOne {
                painter.circle_filled(p24(12.0, 12.0), r * (3.2 / 12.0), Color32::from_rgb(14, 16, 22));
                painter.text(p24(12.0, 12.0), Align2::CENTER_CENTER, "1", FontId::proportional((r * 0.68).clamp(8.5, 14.0)), color);
            }
        }
        IconKind::InfoCircle => {
            painter.circle_stroke(p24(12.0, 12.0), r * (8.6 / 12.0), stroke);
            painter.circle_filled(p24(12.0, 8.2), (r * (1.15 / 12.0)).max(1.2), color);
            painter.line_segment([p24(12.0, 11.2), p24(12.0, 16.4)], stroke);
        }
        IconKind::Sparkles => {
            let main_star = vec![
                p24(10.5, 3.8), p24(12.3, 8.7), p24(17.2, 10.5), p24(12.3, 12.3),
                p24(10.5, 17.2), p24(8.7, 12.3), p24(3.8, 10.5), p24(8.7, 8.7),
            ];
            painter.add(egui::Shape::convex_polygon(main_star, color, Stroke::NONE));
            for (cx_u, cy_u, rad_u) in [(18.4_f32, 6.2_f32, 2.4_f32), (17.6, 17.6, 2.8)] {
                painter.line_segment([p24(cx_u - rad_u, cy_u), p24(cx_u + rad_u, cy_u)], Stroke::new(sw * 0.78, color));
                painter.line_segment([p24(cx_u, cy_u - rad_u), p24(cx_u, cy_u + rad_u)], Stroke::new(sw * 0.78, color));
            }
        }
        IconKind::Check => {
            painter.add(egui::Shape::line(vec![p24(5.0, 12.8), p24(9.6, 17.4), p24(19.0, 6.9)], stroke));
        }
        IconKind::ChevronRight => {
            painter.add(egui::Shape::line(vec![p24(9.5, 6.2), p24(15.3, 12.0), p24(9.5, 17.8)], stroke));
        }
        IconKind::PhonePc => {
            let rect = Rect::from_min_max(p24(6.6, 3.4), p24(17.4, 20.6));
            painter.rect_stroke(rect, CornerRadius::same((r * 0.22).round().clamp(2.0, 6.0) as u8), stroke, egui::StrokeKind::Middle);
            painter.line_segment([p24(10.0, 18.0), p24(14.0, 18.0)], Stroke::new(sw * 0.85, color));
        }
        IconKind::PeopleGroup => {
            painter.circle_filled(p24(9.4, 8.6), r * (2.8 / 12.0), color);
            let mut body1 = Vec::with_capacity(15);
            for i in 0..=14 {
                let a = std::f32::consts::PI + (i as f32 / 14.0) * std::f32::consts::PI;
                body1.push(p24(9.4 + a.cos() * 5.2, 18.4 + a.sin() * 4.8));
            }
            painter.add(egui::Shape::convex_polygon(body1, color, Stroke::NONE));
            painter.circle_filled(p24(16.6, 9.5), r * (2.2 / 12.0), color.gamma_multiply(0.82));
            let mut body2 = Vec::with_capacity(13);
            for i in 0..=12 {
                let a = std::f32::consts::PI + (i as f32 / 12.0) * std::f32::consts::PI;
                body2.push(p24(16.6 + a.cos() * 4.0, 18.4 + a.sin() * 3.8));
            }
            painter.add(egui::Shape::convex_polygon(body2, color.gamma_multiply(0.82), Stroke::NONE));
        }
        IconKind::SpatialSpeaker => {
            let box_r = Rect::from_min_max(p24(6.2, 3.4), p24(17.8, 20.6));
            painter.rect_stroke(box_r, CornerRadius::same((r * 0.22).round().clamp(2.0, 6.0) as u8), stroke, egui::StrokeKind::Middle);
            painter.circle_filled(p24(12.0, 8.2), r * (1.5 / 12.0), color);
            painter.circle_stroke(p24(12.0, 14.8), r * (3.2 / 12.0), stroke);
            painter.circle_filled(p24(12.0, 14.8), r * (1.0 / 12.0), color);
        }
        IconKind::LibraryAdd => {
            painter.line_segment([p24(12.0, 5.0), p24(12.0, 19.0)], stroke);
            painter.line_segment([p24(5.0, 12.0), p24(19.0, 12.0)], stroke);
        }
        IconKind::Download => {
            painter.line_segment([p24(12.0, 4.5), p24(12.0, 15.5)], stroke);
            painter.add(egui::Shape::line(vec![p24(7.5, 11.0), p24(12.0, 15.5), p24(16.5, 11.0)], stroke));
            painter.line_segment([p24(4.5, 18.0), p24(19.5, 18.0)], stroke);
        }
        IconKind::LibraryGrid => {
            let c1 = Rect::from_min_max(p512(154.0, 4.0), p512(353.0, 34.0));
            let c2 = Rect::from_min_max(p512(116.0, 60.0), p512(390.0, 94.0));
            let c3 = Rect::from_min_max(p512(66.0, 122.0), p512(446.0, 500.0));
            let r_big = (r * (65.0 / 256.0)).round().clamp(2.0, 16.0) as u8;
            painter.rect_filled(c1, CornerRadius::same((r_big / 3).max(1)), color.gamma_multiply(0.78));
            painter.rect_filled(c2, CornerRadius::same((r_big / 2).max(1)), color.gamma_multiply(0.90));
            painter.rect_filled(c3, CornerRadius::same(r_big), color);
        }
        IconKind::Binoculars | IconKind::Telescope => {
            painter.circle_stroke(c, r * (8.6 / 12.0), stroke);
            let needle = vec![p24(15.4, 8.6), p24(13.6, 13.6), p24(8.6, 15.4), p24(10.4, 10.4)];
            painter.add(egui::Shape::closed_line(needle, stroke));
        }
        IconKind::RecordCrate => {
            for x in [4.6_f32, 9.2, 13.8] {
                painter.line_segment([p24(x, 4.8), p24(x, 19.2)], stroke);
            }
            painter.line_segment([p24(17.2, 5.6), p24(20.6, 18.9)], stroke);
        }
        IconKind::MusicNote => {
            painter.circle_filled(p24(7.1, 17.7), r * (2.65 / 12.0), color);
            painter.circle_filled(p24(17.1, 15.9), r * (2.65 / 12.0), color);
            painter.line_segment([p24(10.0, 17.7), p24(10.0, 6.7)], stroke);
            painter.line_segment([p24(20.0, 15.9), p24(20.0, 4.9)], stroke);
            painter.line_segment([p24(10.0, 6.7), p24(20.0, 4.9)], stroke);
        }
        IconKind::Disc => {
            painter.circle_stroke(p24(12.0, 12.0), r * (8.6 / 12.0), stroke);
            painter.circle_stroke(p24(12.0, 12.0), r * (3.4 / 12.0), Stroke::new(sw * 0.85, color));
            painter.circle_filled(p24(12.0, 12.0), r * (1.2 / 12.0), color);
        }
        IconKind::Person => {
            painter.circle_filled(p24(12.0, 8.2), r * (3.3 / 12.0), color);
            let mut arc = Vec::with_capacity(17);
            for i in 0..=16 {
                let a = std::f32::consts::PI + (i as f32 / 16.0) * std::f32::consts::PI;
                arc.push(p24(12.0 + a.cos() * 6.4, 19.2 + a.sin() * 5.6));
            }
            painter.add(egui::Shape::convex_polygon(arc, color, Stroke::NONE));
        }
        IconKind::Calendar => {
            let body = Rect::from_min_max(p24(4.0, 5.6), p24(20.0, 19.8));
            painter.rect_stroke(body, CornerRadius::same((r * 0.2).round().clamp(2.0, 5.0) as u8), stroke, egui::StrokeKind::Middle);
            painter.line_segment([p24(4.0, 9.8), p24(20.0, 9.8)], stroke);
            painter.line_segment([p24(8.2, 3.6), p24(8.2, 7.0)], stroke);
            painter.line_segment([p24(15.8, 3.6), p24(15.8, 7.0)], stroke);
        }
        IconKind::Folder => {
            let tab = Rect::from_min_max(p24(3.6, 5.4), p24(10.8, 8.6));
            let body = Rect::from_min_max(p24(3.6, 7.4), p24(20.4, 18.8));
            let cr = (r * 0.22).round().clamp(2.0, 6.0) as u8;
            painter.rect_filled(tab, CornerRadius::same(cr), color);
            painter.rect_filled(body, CornerRadius::same(cr), color);
        }
        IconKind::PlaylistLines => {
            painter.line_segment([p24(4.0, 6.8), p24(16.2, 6.8)], stroke);
            painter.line_segment([p24(4.0, 12.0), p24(14.2, 12.0)], stroke);
            painter.line_segment([p24(4.0, 17.2), p24(11.6, 17.2)], stroke);
            painter.line_segment([p24(18.6, 7.4), p24(18.6, 16.8)], stroke);
            painter.line_segment([p24(18.6, 7.4), p24(21.0, 8.4)], stroke);
            painter.circle_filled(p24(16.6, 17.2), r * (2.1 / 12.0), color);
        }
        IconKind::BadgeSeal => {
            let pts: Vec<Pos2> = (0..16).map(|i| {
                let a = i as f32 / 16.0 * std::f32::consts::TAU;
                let rr = if i % 2 == 0 { 8.6 } else { 7.0 };
                p24(12.0 + a.cos() * rr, 12.0 + a.sin() * rr)
            }).collect();
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.add(egui::Shape::line(vec![p24(8.8, 12.2), p24(11.0, 14.4), p24(15.4, 9.6)], stroke));
        }
        IconKind::Clock => {
            painter.circle_stroke(c, r * (8.6 / 12.0), stroke);
            painter.add(egui::Shape::line(vec![p24(12.0, 7.4), p24(12.0, 12.0), p24(15.4, 13.8)], stroke));
        }
        IconKind::TrendUp => {
            painter.add(egui::Shape::line(vec![p24(4.2, 16.8), p24(9.6, 11.6), p24(13.4, 14.4), p24(19.6, 7.4)], stroke));
            painter.add(egui::Shape::line(vec![p24(15.2, 7.4), p24(19.6, 7.4), p24(19.6, 11.8)], stroke));
        }
        IconKind::ExploreGrid => {
            let cr = (r * (41.0 / 256.0)).round().clamp(2.0, 14.0) as u8;
            for (x0, y0, x1, y1) in [
                (58.5, 51.24, 238.5, 230.24),
                (273.5, 51.24, 453.5, 230.24),
                (58.5, 266.24, 238.5, 445.24),
                (273.5, 266.24, 453.5, 445.24),
            ] {
                painter.rect_filled(Rect::from_min_max(p512(x0, y0), p512(x1, y1)), CornerRadius::same(cr), color);
            }
        }
        IconKind::AlbumArtist => {
            let card = Rect::from_min_max(p24(3.8, 4.8), p24(15.2, 16.2));
            painter.rect_stroke(card, CornerRadius::same((r * 0.2).round().clamp(2.0, 5.0) as u8), stroke, egui::StrokeKind::Middle);
            painter.circle_filled(p24(17.4, 13.0), r * (2.2 / 12.0), color);
            let mut arc = Vec::with_capacity(11);
            for i in 0..=10 {
                let a = std::f32::consts::PI + (i as f32 / 10.0) * std::f32::consts::PI;
                arc.push(p24(17.4 + a.cos() * 3.6, 19.6 + a.sin() * 3.2));
            }
            painter.add(egui::Shape::convex_polygon(arc, color, Stroke::NONE));
        }
        IconKind::GenreCluster => {
            let tag = vec![p24(4.4, 4.4), p24(12.2, 4.4), p24(19.8, 12.0), p24(12.0, 19.8), p24(4.4, 12.2)];
            painter.add(egui::Shape::closed_line(tag, stroke));
            painter.circle_filled(p24(8.4, 8.4), (r * (1.35 / 12.0)).max(1.2), color);
        }
        IconKind::Tidal => {
            let half = r * 0.34;
            for (dx, dy) in [(-half * 2.0, -half * 0.55), (0.0, -half * 0.55), (half * 2.0, -half * 0.55), (0.0, half * 1.45)] {
                let center = Pos2::new(c.x + dx, c.y + dy);
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(center.x, center.y - half),
                        Pos2::new(center.x + half, center.y),
                        Pos2::new(center.x, center.y + half),
                        Pos2::new(center.x - half, center.y),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        IconKind::Microphone => {
            let head = Rect::from_min_max(p24(9.2, 3.8), p24(14.8, 12.8));
            painter.rect_filled(head, CornerRadius::same((r * 0.30).round().clamp(3.0, 10.0) as u8), color);
            let mut cradle = Vec::with_capacity(13);
            for i in 0..=12 {
                let a = (i as f32 / 12.0) * std::f32::consts::PI;
                cradle.push(p24(12.0 + a.cos() * 5.4, 10.4 + a.sin() * 5.4));
            }
            painter.add(egui::Shape::line(cradle, stroke));
            painter.line_segment([p24(12.0, 15.8), p24(12.0, 19.8)], stroke);
            painter.line_segment([p24(8.6, 19.8), p24(15.4, 19.8)], stroke);
        }
        IconKind::GlobeMusic => {
            painter.circle_filled(c, r * (1.75 / 12.0), color);
            let arc_st = Stroke::new((sw * 0.82).max(1.2), color);
            for rad_u in [4.2_f32, 7.3, 10.4] {
                for sign in [-1.0_f32, 1.0] {
                    let mut pts = Vec::with_capacity(11);
                    for i in 0..=10 {
                        let a = -0.68 + (i as f32 / 10.0) * 1.36;
                        pts.push(Pos2::new(c.x + sign * a.cos() * (r * rad_u / 12.0), c.y + a.sin() * (r * rad_u / 12.0)));
                    }
                    painter.add(egui::Shape::line(pts, arc_st));
                }
            }
        }
        IconKind::AddonPlug => {
            let box_r = Rect::from_min_max(p24(5.2, 6.8), p24(17.2, 18.8));
            painter.rect_stroke(box_r, CornerRadius::same((r * 0.18).round().clamp(2.0, 5.0) as u8), stroke, egui::StrokeKind::Middle);
            painter.circle_filled(p24(11.2, 5.4), r * (2.0 / 12.0), color);
            painter.circle_filled(p24(18.6, 12.8), r * (2.0 / 12.0), color);
        }
        IconKind::SettingsGear => {
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (s, co) = a.sin_cos();
                painter.line_segment(
                    [p24(12.0 + co * 6.0, 12.0 + s * 6.0), p24(12.0 + co * 9.3, 12.0 + s * 9.3)],
                    Stroke::new(sw * 1.55, color),
                );
            }
            painter.circle_stroke(p24(12.0, 12.0), r * (6.1 / 12.0), Stroke::new(sw * 1.25, color));
            painter.circle_stroke(p24(12.0, 12.0), r * (2.6 / 12.0), Stroke::new(sw * 0.95, color));
        }
        IconKind::SearchGlass => {
            painter.circle_stroke(p24(11.0, 11.0), r * (6.4 / 12.0), stroke);
            painter.line_segment([p24(15.9, 15.9), p24(20.4, 20.4)], stroke);
        }
        IconKind::LocalMusic => {
            let card = Rect::from_min_max(p24(7.2, 3.8), p24(20.2, 16.8));
            let cr = (r * 0.24).round().clamp(2.0, 7.0) as u8;
            painter.rect_filled(card, CornerRadius::same(cr), color);
            let cut = Color32::from_rgb(12, 14, 18);
            painter.circle_filled(p24(12.4, 12.8), r * (1.85 / 12.0), cut);
            painter.line_segment([p24(13.9, 12.8), p24(13.9, 7.2)], Stroke::new(sw * 0.92, cut));
            painter.line_segment([p24(13.9, 7.2), p24(17.1, 6.4)], Stroke::new(sw * 0.95, cut));
            painter.add(egui::Shape::line(vec![p24(4.0, 8.2), p24(4.0, 18.4), p24(6.0, 20.0), p24(16.2, 20.0)], stroke));
        }
        IconKind::ReChordLogoMark => {
            let arc_st = Stroke::new((r * 0.14).max(1.3), color);
            let mut outer_arc = Vec::with_capacity(27);
            for i in 0..=26 {
                let a = std::f32::consts::PI + (i as f32 / 26.0) * (std::f32::consts::PI * 1.32);
                outer_arc.push(p256(128.0 + a.cos() * 68.0, 114.0 + a.sin() * 68.0));
            }
            painter.add(egui::Shape::line(outer_arc, arc_st));
            painter.circle_stroke(p256(128.0, 114.0), r * (41.0 / 100.0), Stroke::new((r * 0.12).max(1.1), color));
            painter.line_segment([p256(62.0, 112.0), p256(62.0, 196.0)], Stroke::new((r * 0.15).max(1.3), color));
            painter.line_segment([p256(85.0, 114.0), p256(85.0, 196.0)], Stroke::new((r * 0.13).max(1.1), color));
            painter.line_segment([p256(134.0, 156.0), p256(178.0, 196.0)], Stroke::new((r * 0.17).max(1.4), color));
            let eq_st = Stroke::new((r * 0.10).max(1.0), color);
            painter.line_segment([p256(112.0, 102.0), p256(112.0, 126.0)], eq_st);
            painter.line_segment([p256(128.0, 91.0), p256(128.0, 137.0)], eq_st);
            painter.line_segment([p256(144.0, 102.0), p256(144.0, 126.0)], eq_st);
        }
        IconKind::ShareArrow => {
            // Meta/Facebook-style 3-node share glyph (one left node linked to two right nodes).
            let sw = (r * 0.16).max(1.4);
            let st = Stroke::new(sw, color);
            let left = Pos2::new(c.x - r * 0.44, c.y + r * 0.04);
            let top_r = Pos2::new(c.x + r * 0.44, c.y - r * 0.44);
            let bot_r = Pos2::new(c.x + r * 0.44, c.y + r * 0.46);
            painter.line_segment([left, top_r], st);
            painter.line_segment([left, bot_r], st);
            let nr = (r * 0.24).max(2.1);
            painter.circle_filled(left, nr, color);
            painter.circle_filled(top_r, nr, color);
            painter.circle_filled(bot_r, nr, color);
        }
    }
}
