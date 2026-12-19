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
    // v1.9 shell glyphs (match the sandbox renders).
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

/// Draws a crisp anti-aliased vector icon centered at `c` with visual radius `r`.
pub fn draw_icon(painter: &Painter, kind: IconKind, c: Pos2, r: f32, color: Color32) {
    let sw = (r * 0.16).clamp(1.4, 2.4);
    let stroke = Stroke::new(sw, color);

    match kind {
        IconKind::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.34, c.y - r * 0.48),
                Pos2::new(c.x + r * 0.50, c.y),
                Pos2::new(c.x - r * 0.34, c.y + r * 0.48),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Pause => {
            let w = r * 0.24;
            let h = r * 0.92;
            let gap = r * 0.22;
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - gap, c.y), Vec2::new(w, h)),
                CornerRadius::same(2),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + gap, c.y), Vec2::new(w, h)),
                CornerRadius::same(2),
                color,
            );
        }
        IconKind::StopSquare => {
            painter.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 0.88)),
                CornerRadius::same(2),
                color,
            );
        }
        IconKind::PrevTrack => {
            let tri1 = vec![
                Pos2::new(c.x - r * 0.58, c.y),
                Pos2::new(c.x - r * 0.04, c.y - r * 0.40),
                Pos2::new(c.x - r * 0.04, c.y + r * 0.40),
            ];
            let tri2 = vec![
                Pos2::new(c.x - r * 0.02, c.y),
                Pos2::new(c.x + r * 0.52, c.y - r * 0.40),
                Pos2::new(c.x + r * 0.52, c.y + r * 0.40),
            ];
            painter.add(egui::Shape::convex_polygon(tri1, color, Stroke::NONE));
            painter.add(egui::Shape::convex_polygon(tri2, color, Stroke::NONE));
        }
        IconKind::NextTrack => {
            let tri1 = vec![
                Pos2::new(c.x - r * 0.52, c.y - r * 0.40),
                Pos2::new(c.x + r * 0.02, c.y),
                Pos2::new(c.x - r * 0.52, c.y + r * 0.40),
            ];
            let tri2 = vec![
                Pos2::new(c.x + r * 0.04, c.y - r * 0.40),
                Pos2::new(c.x + r * 0.58, c.y),
                Pos2::new(c.x + r * 0.04, c.y + r * 0.40),
            ];
            painter.add(egui::Shape::convex_polygon(tri1, color, Stroke::NONE));
            painter.add(egui::Shape::convex_polygon(tri2, color, Stroke::NONE));
        }
        IconKind::MoreDots => {
            let d = r * 0.42;
            let dr = r * 0.14;
            painter.circle_filled(Pos2::new(c.x - d, c.y), dr, color);
            painter.circle_filled(c, dr, color);
            painter.circle_filled(Pos2::new(c.x + d, c.y), dr, color);
        }
        IconKind::HeartOutline | IconKind::HeartFilled => {
            let mut pts = Vec::with_capacity(28);
            for i in 0..=28 {
                let t = (i as f32 / 28.0) * std::f32::consts::TAU;
                let x = 16.0 * t.sin().powi(3);
                let y = -(13.0 * t.cos()
                    - 5.0 * (2.0 * t).cos()
                    - 2.0 * (3.0 * t).cos()
                    - (4.0 * t).cos());
                pts.push(Pos2::new(c.x + (x / 24.0) * r, c.y + (y / 24.0) * r));
            }
            if kind == IconKind::HeartFilled {
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        IconKind::StarFilled | IconKind::StarOutline => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * (std::f32::consts::TAU / 10.0);
                let rad = if i % 2 == 0 { r * 0.72 } else { r * 0.32 };
                pts.push(Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad));
            }
            if kind == IconKind::StarFilled {
                for i in 0..5 {
                    let o = pts[i * 2];
                    let n1 = pts[(i * 2 + 1) % 10];
                    let p1 = pts[(i * 2 + 9) % 10];
                    painter.add(egui::Shape::convex_polygon(
                        vec![c, p1, o, n1],
                        color,
                        Stroke::NONE,
                    ));
                }
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        IconKind::Home => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.50, c.y - r * 0.02),
                Pos2::new(c.x + r * 0.50, c.y + r * 0.56),
            );
            painter.rect_stroke(body, CornerRadius::same(3), stroke, egui::StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - r * 0.72, c.y + r * 0.04), Pos2::new(c.x, c.y - r * 0.62)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.62), Pos2::new(c.x + r * 0.72, c.y + r * 0.04)], stroke);
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x, c.y + r * 0.30), Vec2::new(r * 0.24, r * 0.46)),
                CornerRadius::same(1),
                color,
            );
        }
        IconKind::LayoutSwitch => {
            let corners = [
                Pos2::new(c.x - r * 0.10, c.y - r * 0.56),
                Pos2::new(c.x + r * 0.56, c.y + r * 0.10),
                Pos2::new(c.x + r * 0.10, c.y + r * 0.56),
                Pos2::new(c.x - r * 0.56, c.y - r * 0.10),
            ];
            painter.add(egui::Shape::closed_line(corners.to_vec(), stroke));
            painter.circle_stroke(
                c,
                r * 0.72,
                Stroke::new(sw * 0.75, color.gamma_multiply(0.55)),
            );
        }
        IconKind::LyricsBubble => {
            let rect = Rect::from_center_size(
                Pos2::new(c.x, c.y - r * 0.08),
                Vec2::new(r * 1.35, r * 1.05),
            );
            painter.rect_stroke(rect, CornerRadius::same(4), stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.28, c.y - r * 0.22),
                    Pos2::new(c.x - r * 0.28, c.y + r * 0.06),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x + r * 0.12, c.y - r * 0.22),
                    Pos2::new(c.x + r * 0.12, c.y + r * 0.06),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.25, rect.bottom()),
                    Pos2::new(c.x - r * 0.45, rect.bottom() + r * 0.30),
                ],
                stroke,
            );
        }
        IconKind::Headphones => {
            let mut arc = Vec::with_capacity(18);
            for i in 0..=18 {
                let a = std::f32::consts::PI + (i as f32 / 18.0) * std::f32::consts::PI;
                arc.push(Pos2::new(c.x + a.cos() * r * 0.65, c.y + a.sin() * r * 0.65));
            }
            painter.add(egui::Shape::line(arc, stroke));
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(c.x - r * 0.60, c.y + r * 0.28),
                    Vec2::new(r * 0.30, r * 0.56),
                ),
                CornerRadius::same(3),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(c.x + r * 0.60, c.y + r * 0.28),
                    Vec2::new(r * 0.30, r * 0.56),
                ),
                CornerRadius::same(3),
                color,
            );
        }
        IconKind::Cast => {
            let box_rect = Rect::from_center_size(c, Vec2::new(r * 1.45, r * 1.12));
            painter.rect_stroke(box_rect, CornerRadius::same(3), stroke, egui::StrokeKind::Middle);
            let bl = box_rect.left_bottom() + Vec2::new(2.0, -2.0);
            painter.circle_filled(bl, r * 0.12, color);
            for rad in [r * 0.34, r * 0.58] {
                let mut arc = Vec::with_capacity(10);
                for i in 0..=10 {
                    let a = -(i as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
                    arc.push(Pos2::new(bl.x + a.cos() * rad, bl.y + a.sin() * rad));
                }
                painter.add(egui::Shape::line(arc, Stroke::new(sw * 0.85, color)));
            }
        }
        IconKind::UsbDac => {
            painter.line_segment(
                [Pos2::new(c.x, c.y + r * 0.65), Pos2::new(c.x, c.y - r * 0.65)],
                stroke,
            );
            painter.circle_filled(Pos2::new(c.x, c.y + r * 0.65), r * 0.16, color);
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y + r * 0.18),
                    Pos2::new(c.x - r * 0.42, c.y - r * 0.18),
                ],
                stroke,
            );
            painter.circle_filled(Pos2::new(c.x - r * 0.42, c.y - r * 0.22), r * 0.12, color);
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y + r * 0.05),
                    Pos2::new(c.x + r * 0.42, c.y - r * 0.26),
                ],
                stroke,
            );
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(c.x + r * 0.42, c.y - r * 0.30),
                    Vec2::splat(r * 0.24),
                ),
                CornerRadius::same(1),
                color,
            );
        }
        IconKind::PlayNext => {
            for dy in [-0.45_f32, -0.05] { let y = c.y + dy * r; painter.line_segment([Pos2::new(c.x - r * 0.62, y), Pos2::new(c.x + r * 0.58, y)], stroke); }
            let y3 = c.y + r * 0.35; painter.line_segment([Pos2::new(c.x - r * 0.62, y3), Pos2::new(c.x + r * 0.04, y3)], stroke);
            painter.add(egui::Shape::convex_polygon(vec![Pos2::new(c.x + r * 0.22, c.y + r * 0.14), Pos2::new(c.x + r * 0.66, c.y + r * 0.38), Pos2::new(c.x + r * 0.22, c.y + r * 0.62)], color, Stroke::NONE));
        }
        IconKind::AddQueue => {
            for dy in [-0.45_f32, -0.05] { let y = c.y + dy * r; painter.line_segment([Pos2::new(c.x - r * 0.62, y), Pos2::new(c.x + r * 0.58, y)], stroke); }
            let y3 = c.y + r * 0.35; painter.line_segment([Pos2::new(c.x - r * 0.62, y3), Pos2::new(c.x + r * 0.02, y3)], stroke);
            let (px, py, arm) = (c.x + r * 0.42, c.y + r * 0.38, r * 0.24);
            painter.line_segment([Pos2::new(px - arm, py), Pos2::new(px + arm, py)], stroke); painter.line_segment([Pos2::new(px, py - arm), Pos2::new(px, py + arm)], stroke);
        }
        IconKind::QueueList => {
            for (idx, dy) in [-0.42_f32, 0.0, 0.42].iter().enumerate() {
                let y = c.y + dy * r;
                painter.circle_filled(Pos2::new(c.x - r * 0.55, y), r * 0.10, color);
                let end_x = if idx == 2 {
                    c.x + r * 0.42
                } else {
                    c.x + r * 0.62
                };
                painter.line_segment([Pos2::new(c.x - r * 0.26, y), Pos2::new(end_x, y)], stroke);
            }
        }
        IconKind::SpeakerLow | IconKind::SpeakerHigh => {
            let cone = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.22),
                Pos2::new(c.x - r * 0.20, c.y - r * 0.22),
                Pos2::new(c.x + r * 0.14, c.y - r * 0.52),
                Pos2::new(c.x + r * 0.14, c.y + r * 0.52),
                Pos2::new(c.x - r * 0.20, c.y + r * 0.22),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.22),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            let waves: &[f32] = if kind == IconKind::SpeakerHigh {
                &[0.36, 0.62]
            } else {
                &[0.36]
            };
            for &wr in waves {
                let mut arc = Vec::with_capacity(10);
                for i in 0..=10 {
                    let a = -0.65 + (i as f32 / 10.0) * 1.30;
                    arc.push(Pos2::new(
                        c.x + r * 0.10 + a.cos() * r * wr,
                        c.y + a.sin() * r * wr,
                    ));
                }
                painter.add(egui::Shape::line(arc, Stroke::new(sw * 0.85, color)));
            }
        }
        IconKind::Waveform => {
            let bars: &[(f32, f32)] = &[
                (-0.56, 0.25),
                (-0.28, 0.52),
                (0.0, 0.82),
                (0.28, 0.52),
                (0.56, 0.25),
            ];
            for &(dx, h) in bars {
                let x = c.x + dx * r;
                painter.line_segment(
                    [
                        Pos2::new(x, c.y - h * r * 0.55),
                        Pos2::new(x, c.y + h * r * 0.55),
                    ],
                    stroke,
                );
            }
        }
        IconKind::SlidersEq => {
            // Three vertical switches with rounded knobs - reads at glyph size.
            let xs = [-0.55_f32, 0.0, 0.55];
            let knobs = [0.30_f32, -0.32, 0.18];
            for (x, k) in xs.iter().zip(knobs.iter()) {
                let x = c.x + x * r;
                painter.line_segment([Pos2::new(x, c.y - r * 0.66), Pos2::new(x, c.y + r * 0.66)], stroke);
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(x, c.y + k * r), Vec2::new(r * 0.40, r * 0.22)),
                    CornerRadius::same(3),
                    color,
                );
            }
        }
        // TRUE SHUFFLE ICON: two intertwining horizontal-to-diagonal paths with two right-pointing arrowheads!
        IconKind::Shuffle => {
            let lx = c.x - r * 0.64;
            let mx1 = c.x - r * 0.22;
            let mx2 = c.x + r * 0.24;
            let rx = c.x + r * 0.62;
            let ty = c.y - r * 0.36;
            let by = c.y + r * 0.36;

            // Path 1: bottom-left -> sweeps up -> top-right arrow
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(lx, by),
                    Pos2::new(mx1, by),
                    Pos2::new(mx2, ty),
                    Pos2::new(rx, ty),
                ],
                stroke,
            ));
            // Path 2: top-left -> breaks cleanly around crossing -> bottom-right arrow
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(lx, ty),
                    Pos2::new(mx1, ty),
                    Pos2::new(c.x - r * 0.08, c.y - r * 0.14),
                ],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x + r * 0.08, c.y + r * 0.14),
                    Pos2::new(mx2, by),
                    Pos2::new(rx, by),
                ],
                stroke,
            ));
            // Top-right arrowhead (>)
            let ah = r * 0.22;
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(rx - ah, ty - ah * 0.85),
                    Pos2::new(rx + ah * 0.15, ty),
                    Pos2::new(rx - ah, ty + ah * 0.85),
                ],
                stroke,
            ));
            // Bottom-right arrowhead (>)
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(rx - ah, by - ah * 0.85),
                    Pos2::new(rx + ah * 0.15, by),
                    Pos2::new(rx - ah, by + ah * 0.85),
                ],
                stroke,
            ));
        }
        // 3 DISTINCT CYCLING REPEAT ICONS: RepeatOff (dimmed + slash) | RepeatAll (double-arrow loop) | RepeatOne (loop + bold '1')
        IconKind::RepeatOff | IconKind::RepeatAll | IconKind::RepeatOne => {
            let draw_col = if kind == IconKind::RepeatOff {
                color.gamma_multiply(0.55)
            } else {
                color
            };
            let st = Stroke::new(sw, draw_col);
            let lx = c.x - r * 0.56;
            let rx = c.x + r * 0.56;
            let ty = c.y - r * 0.36;
            let by = c.y + r * 0.36;
            let cr = r * 0.22;
            let ah = r * 0.22;

            // Top track: left-up-right -> arrowhead pointing right at top-right
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(lx, c.y - r * 0.02),
                    Pos2::new(lx, ty + cr),
                    Pos2::new(lx + cr, ty),
                    Pos2::new(rx, ty),
                ],
                st,
            ));
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(rx - ah, ty - ah * 0.85),
                    Pos2::new(rx + ah * 0.15, ty),
                    Pos2::new(rx - ah, ty + ah * 0.85),
                ],
                st,
            ));

            // Bottom track: right-down-left -> arrowhead pointing left at bottom-left
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(rx, c.y + r * 0.02),
                    Pos2::new(rx, by - cr),
                    Pos2::new(rx - cr, by),
                    Pos2::new(lx, by),
                ],
                st,
            ));
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(lx + ah, by - ah * 0.85),
                    Pos2::new(lx - ah * 0.15, by),
                    Pos2::new(lx + ah, by + ah * 0.85),
                ],
                st,
            ));

            if kind == IconKind::RepeatOne {
                // Bold "1" badge right inside the loop center!
                painter.circle_filled(c, r * 0.30, Color32::from_rgb(18, 22, 28));
                painter.text(
                    c,
                    Align2::CENTER_CENTER,
                    "1",
                    FontId::proportional((r * 0.72).clamp(9.0, 14.0)),
                    color,
                );
            } else if kind == IconKind::RepeatOff {
                // Subtle diagonal slash clearly indicating Repeat is OFF
                painter.line_segment(
                    [
                        Pos2::new(c.x - r * 0.52, c.y + r * 0.52),
                        Pos2::new(c.x + r * 0.52, c.y - r * 0.52),
                    ],
                    Stroke::new(sw * 0.9, draw_col),
                );
            }
        }
        IconKind::InfoCircle => {
            painter.circle_stroke(c, r * 0.68, stroke);
            painter.circle_filled(Pos2::new(c.x, c.y - r * 0.26), r * 0.09, color);
            painter.line_segment(
                [Pos2::new(c.x, c.y - r * 0.04), Pos2::new(c.x, c.y + r * 0.34)],
                stroke,
            );
        }
        IconKind::Sparkles => {
            let star = vec![
                Pos2::new(c.x, c.y - r * 0.62),
                Pos2::new(c.x + r * 0.16, c.y - r * 0.16),
                Pos2::new(c.x + r * 0.62, c.y),
                Pos2::new(c.x + r * 0.16, c.y + r * 0.16),
                Pos2::new(c.x, c.y + r * 0.62),
                Pos2::new(c.x - r * 0.16, c.y + r * 0.16),
                Pos2::new(c.x - r * 0.62, c.y),
                Pos2::new(c.x - r * 0.16, c.y - r * 0.16),
            ];
            painter.add(egui::Shape::closed_line(star, stroke));
        }
        IconKind::Check => {
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.48, c.y + r * 0.02),
                    Pos2::new(c.x - r * 0.12, c.y + r * 0.38),
                    Pos2::new(c.x + r * 0.54, c.y - r * 0.38),
                ],
                stroke,
            ));
        }
        IconKind::ChevronRight => {
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.22, c.y - r * 0.42),
                    Pos2::new(c.x + r * 0.28, c.y),
                    Pos2::new(c.x - r * 0.22, c.y + r * 0.42),
                ],
                stroke,
            ));
        }
        IconKind::PhonePc => {
            let rect = Rect::from_center_size(c, Vec2::new(r * 0.92, r * 1.35));
            painter.rect_stroke(rect, CornerRadius::same(3), stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.18, rect.bottom() - r * 0.18),
                    Pos2::new(c.x + r * 0.18, rect.bottom() - r * 0.18),
                ],
                stroke,
            );
        }
        IconKind::PeopleGroup => {
            painter.circle_filled(Pos2::new(c.x, c.y - r * 0.22), r * 0.22, color);
            painter.circle_filled(Pos2::new(c.x - r * 0.44, c.y - r * 0.10), r * 0.16, color);
            painter.circle_filled(Pos2::new(c.x + r * 0.44, c.y - r * 0.10), r * 0.16, color);
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(c.x, c.y + r * 0.34),
                    Vec2::new(r * 0.80, r * 0.36),
                ),
                CornerRadius::same(4),
                color,
            );
        }
        IconKind::SpatialSpeaker => {
            let rect = Rect::from_center_size(c, Vec2::new(r * 0.96, r * 1.35));
            painter.rect_stroke(rect, CornerRadius::same(3), stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(Pos2::new(c.x, c.y - r * 0.28), r * 0.14, stroke);
            painter.circle_stroke(Pos2::new(c.x, c.y + r * 0.24), r * 0.26, stroke);
        }
        IconKind::LibraryAdd => {
            let book = Rect::from_center_size(Pos2::new(c.x - r * 0.12, c.y), Vec2::new(r * 0.96, r * 1.24));
            painter.rect_stroke(book, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.line_segment([Pos2::new(book.left() + r * 0.24, book.top()), Pos2::new(book.left() + r * 0.24, book.bottom())], stroke);
            let (px, py, arm) = (c.x + r * 0.44, c.y + r * 0.34, r * 0.26);
            painter.circle_filled(Pos2::new(px, py), arm * 1.25, Color32::from_rgb(16, 20, 26));
            painter.line_segment([Pos2::new(px - arm, py), Pos2::new(px + arm, py)], stroke);
            painter.line_segment([Pos2::new(px, py - arm), Pos2::new(px, py + arm)], stroke);
        }
        IconKind::Download => {
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.56), Pos2::new(c.x, c.y + r * 0.28)], stroke);
            painter.add(egui::Shape::line(vec![Pos2::new(c.x - r * 0.34, c.y - r * 0.04), Pos2::new(c.x, c.y + r * 0.32), Pos2::new(c.x + r * 0.34, c.y - r * 0.04)], stroke));
            painter.line_segment([Pos2::new(c.x - r * 0.52, c.y + r * 0.56), Pos2::new(c.x + r * 0.52, c.y + r * 0.56)], stroke);
        }
        IconKind::LibraryGrid => {
            let s = r * 0.44;
            let g = r * 0.34;
            for (dx, dy) in [(-g, -g), (g, -g), (-g, g), (g, g)] {
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(s)),
                    CornerRadius::same(2),
                    color,
                );
            }
        }
        IconKind::Binoculars => {
            // Explore: binoculars (two lenses, bridge, eyepiece arcs).
            let rr = r * 0.42;
            let dx = r * 0.44;
            let (lc, rc) = (Pos2::new(c.x - dx, c.y + r * 0.10), Pos2::new(c.x + dx, c.y + r * 0.10));
            painter.circle_stroke(lc, rr, stroke);
            painter.circle_stroke(rc, rr, stroke);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.10, c.y - r * 0.10), Pos2::new(c.x + r * 0.10, c.y - r * 0.10)],
                stroke,
            );
            painter.circle_filled(Pos2::new(c.x, c.y - r * 0.26), r * 0.08, color);
            for lens in [lc, rc] {
                let mut arc = Vec::new();
                for i in 0..=10 {
                    let a = -1.25 + (i as f32 / 10.0) * 1.5;
                    arc.push(Pos2::new(lens.x + a.cos() * rr * 0.60, lens.y + a.sin() * rr * 0.60));
                }
                painter.add(egui::Shape::line(arc, stroke));
            }
        }
        IconKind::RecordCrate => {
            // Library: the reference's open crate of old records. 24x24 SVG
            // coordinates mapped into the icon square so the shape stays true.
            let pt = |x: f32, y: f32| Pos2::new(c.x + (x - 12.0) * r / 12.0, c.y + (y - 12.0) * r / 12.0);
            // Two sleeves leaning in the back.
            painter.rect_stroke(Rect::from_min_max(pt(4.6, 4.2), pt(16.6, 13.2)),
                CornerRadius::same(2), Stroke::new(stroke.width, color.gamma_multiply(0.55)), egui::StrokeKind::Middle);
            painter.rect_stroke(Rect::from_min_max(pt(6.4, 3.2), pt(18.4, 12.8)),
                CornerRadius::same(2), Stroke::new(stroke.width, color.gamma_multiply(0.85)), egui::StrokeKind::Middle);
            // Record peeking above the crate (upper half only).
            let rc = pt(14.5, 12.8);
            let rr = r * 4.9 / 12.0;
            let mut arc = Vec::new();
            for i in 0..=18 {
                let a = std::f32::consts::PI + i as f32 / 18.0 * std::f32::consts::PI;
                arc.push(Pos2::new(rc.x + a.cos() * rr, rc.y + a.sin() * rr));
            }
            arc.push(arc[0]);
            painter.add(egui::Shape::convex_polygon(arc, color.gamma_multiply(0.85), Stroke::NONE));
            painter.circle_filled(pt(14.5, 10.4), rr * 0.16, egui::Color32::from_rgb(13, 8, 25));
            // Crate body and front slat.
            painter.rect_stroke(Rect::from_min_max(pt(3.8, 12.6), pt(20.2, 20.4)),
                CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.line_segment([pt(3.8, 14.6), pt(20.2, 14.6)], stroke);
            // Stamped music note.
            painter.line_segment([pt(13.6, 15.0), pt(13.6, 17.8)], stroke);
            painter.line_segment([pt(13.6, 15.0), pt(15.6, 15.4)], stroke);
            painter.circle_filled(pt(12.6, 18.1), r * 0.09, color);
        }
        IconKind::Telescope => {
            // Explore: the reference's telescope tube and three-legged stand,
            // rotated -37 degrees around the icon centre.
            let rot = |x: f32, y: f32| {
                let ang = -37.0_f32.to_radians();
                let (s, c0) = (ang.sin(), ang.cos());
                let (dx, dy) = (x - 10.0, y - 10.0);
                (10.0 + dx * c0 - dy * s, 10.0 + dx * s + dy * c0)
            };
            let pt = |x: f32, y: f32| {
                let (rx, ry) = rot(x, y);
                Pos2::new(c.x + (rx - 12.0) * r / 12.0, c.y + (ry - 12.0) * r / 12.0)
            };
            let tube = [pt(3.6, 8.4), pt(16.0, 8.4), pt(16.0, 12.0), pt(3.6, 12.0)];
            painter.add(egui::Shape::convex_polygon(tube.to_vec(), Color32::TRANSPARENT, stroke));
            let lens = pt(16.2, 10.2);
            painter.circle_filled(lens, r * 0.16, color.gamma_multiply(0.20));
            painter.circle_stroke(lens, r * 0.16, stroke);
            let eye = [pt(2.4, 9.2), pt(4.0, 9.2), pt(4.0, 11.2), pt(2.4, 11.2)];
            painter.add(egui::Shape::convex_polygon(eye.to_vec(), color, Stroke::NONE));
            let stand = pt(9.2, 13.4);
            painter.line_segment([stand, pt(6.4, 20.6)], stroke);
            painter.line_segment([stand, pt(12.0, 20.6)], stroke);
            painter.line_segment([stand, pt(9.2, 20.6)], stroke);
        }
        IconKind::MusicNote => {
            painter.line_segment([Pos2::new(c.x + r * 0.30, c.y - r * 0.60), Pos2::new(c.x + r * 0.30, c.y + r * 0.28)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.22, c.y - r * 0.42), Pos2::new(c.x - r * 0.22, c.y + r * 0.40)], stroke);
            painter.line_segment([Pos2::new(c.x + r * 0.30, c.y - r * 0.60), Pos2::new(c.x - r * 0.22, c.y - r * 0.42)], stroke);
            painter.circle_filled(Pos2::new(c.x + r * 0.12, c.y + r * 0.34), r * 0.24, color);
            painter.circle_filled(Pos2::new(c.x - r * 0.40, c.y + r * 0.46), r * 0.24, color);
        }
        IconKind::Disc => {
            painter.circle_stroke(c, r * 0.72, stroke);
            painter.circle_stroke(c, r * 0.30, stroke);
            painter.circle_filled(c, r * 0.10, color);
        }
        IconKind::Person => {
            painter.circle_filled(Pos2::new(c.x, c.y - r * 0.34), r * 0.26, color);
            let mut arc = Vec::new();
            for i in 0..=16 {
                let a = std::f32::consts::PI + i as f32 / 16.0 * std::f32::consts::PI;
                arc.push(Pos2::new(c.x + a.cos() * r * 0.52, c.y + r * 0.22 + a.sin() * r * 0.42));
            }
            painter.add(egui::Shape::convex_polygon(arc, color, Stroke::NONE));
        }
        IconKind::Calendar => {
            let body = Rect::from_center_size(c, Vec2::new(r * 1.24, r * 1.12));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.line_segment([Pos2::new(body.left(), body.top() + r * 0.34), Pos2::new(body.right(), body.top() + r * 0.34)], stroke);
            painter.line_segment([Pos2::new(body.left() + r * 0.30, body.top() - r * 0.14), Pos2::new(body.left() + r * 0.30, body.top() + r * 0.12)], stroke);
            painter.line_segment([Pos2::new(body.right() - r * 0.30, body.top() - r * 0.14), Pos2::new(body.right() - r * 0.30, body.top() + r * 0.12)], stroke);
        }
        IconKind::Folder => {
            let body = Rect::from_min_max(Pos2::new(c.x - r * 0.66, c.y - r * 0.34), Pos2::new(c.x + r * 0.66, c.y + r * 0.52));
            painter.rect_filled(Rect::from_min_max(Pos2::new(body.left(), body.top() - r * 0.18), Pos2::new(body.left() + r * 0.56, body.top() + r * 0.06)), CornerRadius::same(2), color);
            painter.rect_filled(body, CornerRadius::same(2), color);
        }
        IconKind::PlaylistLines => {
            painter.circle_filled(Pos2::new(c.x - r * 0.42, c.y - r * 0.34), r * 0.13, color);
            painter.line_segment([Pos2::new(c.x - r * 0.16, c.y - r * 0.34), Pos2::new(c.x + r * 0.60, c.y - r * 0.34)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.60, c.y), Pos2::new(c.x + r * 0.44, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.60, c.y + r * 0.34), Pos2::new(c.x + r * 0.20, c.y + r * 0.34)], stroke);
            painter.line_segment([Pos2::new(c.x + r * 0.36, c.y + r * 0.18), Pos2::new(c.x + r * 0.36, c.y + r * 0.60)], stroke);
            painter.circle_filled(Pos2::new(c.x + r * 0.20, c.y + r * 0.62), r * 0.16, color);
        }
        IconKind::BadgeSeal => {
            let pts: Vec<Pos2> = (0..12).map(|i| {
                let a = i as f32 / 12.0 * std::f32::consts::TAU;
                let rr = if i % 2 == 0 { r * 0.72 } else { r * 0.56 };
                Pos2::new(c.x + a.cos() * rr, c.y + a.sin() * rr)
            }).collect();
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.circle_filled(c, r * 0.30, Color32::from_rgb(20, 26, 44));
        }
        IconKind::Clock => {
            painter.circle_stroke(c, r * 0.66, stroke);
            painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.34)], stroke);
            painter.line_segment([c, Pos2::new(c.x + r * 0.24, c.y + r * 0.14)], stroke);
        }
        IconKind::TrendUp => {
            painter.line_segment([Pos2::new(c.x - r * 0.56, c.y + r * 0.40), Pos2::new(c.x + r * 0.48, c.y - r * 0.40)], stroke);
            painter.line_segment([Pos2::new(c.x + r * 0.10, c.y - r * 0.40), Pos2::new(c.x + r * 0.48, c.y - r * 0.40)], stroke);
            painter.line_segment([Pos2::new(c.x + r * 0.48, c.y - r * 0.40), Pos2::new(c.x + r * 0.48, c.y - r * 0.02)], stroke);
        }
        IconKind::ExploreGrid => {
            let s = r * 0.52;
            for (dx, dy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let rr = Rect::from_center_size(Pos2::new(c.x + dx * s * 0.62, c.y + dy * s * 0.62), Vec2::splat(s));
                painter.rect_stroke(rr, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            }
        }
        IconKind::AlbumArtist => {
            let art = Rect::from_min_max(Pos2::new(c.x - r * 0.66, c.y - r * 0.52), Pos2::new(c.x + r * 0.26, c.y + r * 0.34));
            painter.rect_stroke(art, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.circle_filled(Pos2::new(c.x + r * 0.50, c.y + r * 0.10), r * 0.22, color);
            let mut arc = Vec::new();
            for i in 0..=12 {
                let a = std::f32::consts::PI + i as f32 / 12.0 * std::f32::consts::PI;
                arc.push(Pos2::new(c.x + r * 0.50 + a.cos() * r * 0.38, c.y + r * 0.44 + a.sin() * r * 0.32));
            }
            painter.add(egui::Shape::convex_polygon(arc, color, Stroke::NONE));
        }
        IconKind::GenreCluster => {
            painter.add(egui::Shape::convex_polygon(vec![
                Pos2::new(c.x - r * 0.62, c.y + r * 0.40),
                Pos2::new(c.x - r * 0.10, c.y - r * 0.50),
                Pos2::new(c.x + r * 0.34, c.y + r * 0.40),
            ], color, Stroke::NONE));
            painter.circle_filled(Pos2::new(c.x + r * 0.46, c.y + r * 0.12), r * 0.26, color.gamma_multiply(0.8));
            painter.circle_filled(Pos2::new(c.x + r * 0.46, c.y + r * 0.12), r * 0.10, Color32::from_rgb(20, 26, 44));
        }
        IconKind::Tidal => {
            // TIDAL mark: three diamonds in a row, one below the middle.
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
            // Capsule head, U-shaped cradle, stand and base.
            let head = Rect::from_center_size(Pos2::new(c.x, c.y - r * 0.20), Vec2::new(r * 0.40, r * 0.72));
            painter.rect_stroke(head, CornerRadius::same(5), stroke, egui::StrokeKind::Middle);
            let mut arc = Vec::new();
            for i in 0..=12 {
                let a = (i as f32 / 12.0) * std::f32::consts::PI;
                arc.push(Pos2::new(c.x + a.cos() * r * 0.38, c.y - r * 0.02 + a.sin() * r * 0.30));
            }
            painter.add(egui::Shape::line(arc, stroke));
            painter.line_segment([Pos2::new(c.x, c.y + r * 0.28), Pos2::new(c.x, c.y + r * 0.52)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.22, c.y + r * 0.52), Pos2::new(c.x + r * 0.22, c.y + r * 0.52)], stroke);
        }
        IconKind::GlobeMusic => {
            painter.circle_stroke(c, r * 0.66, stroke);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.64, c.y), Pos2::new(c.x + r * 0.64, c.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y - r * 0.64), Pos2::new(c.x, c.y + r * 0.64)],
                stroke,
            );
        }
        IconKind::AddonPlug => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(r * 0.90, r * 0.90)),
                CornerRadius::same(3),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.24, c.y), Pos2::new(c.x + r * 0.24, c.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y - r * 0.24), Pos2::new(c.x, c.y + r * 0.24)],
                stroke,
            );
        }
        IconKind::SettingsGear => {
            // Solid-toothed gear with a hub - no enclosing circle.
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (s, co) = a.sin_cos();
                painter.line_segment(
                    [
                        Pos2::new(c.x + co * r * 0.46, c.y + s * r * 0.46),
                        Pos2::new(c.x + co * r * 0.88, c.y + s * r * 0.88),
                    ],
                    Stroke::new(stroke.width * 2.1, color),
                );
            }
            painter.circle_stroke(c, r * 0.52, Stroke::new(stroke.width * 1.6, color));
            painter.circle_filled(c, r * 0.16, color);
        }
        IconKind::SearchGlass => {
            let center = Pos2::new(c.x - r * 0.14, c.y - r * 0.14);
            painter.circle_stroke(center, r * 0.44, stroke);
            painter.line_segment(
                [
                    Pos2::new(center.x + r * 0.30, center.y + r * 0.30),
                    Pos2::new(c.x + r * 0.60, c.y + r * 0.60),
                ],
                stroke,
            );
        }
    }
}
