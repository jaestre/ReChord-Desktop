//! Shared drawing helpers for the v1.08b glass shells (Classic + Mobile).
//! Small, self-contained painters so the shell layouts stay readable.

use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, TextureId, Ui, Vec2};

use crate::ui::glass_renderer::{GlassRenderer, GlassTier};
use crate::ui::theme::{mix_color, AdaptivePalette};

/// The photographic vinyl record shipped in `assets/quality/vinyl_record.png`
/// (571x578, disc centred at 286/283 with a 264px radius, red label ~0.34R).
const VINYL_RECORD_PNG: &[u8] = include_bytes!("../../assets/quality/vinyl_record.png");

/// Loads an embedded PNG once per egui context and caches the texture handle.
pub fn embedded_texture(ctx: &egui::Context, id: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let key = egui::Id::new(id);
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(tex);
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let tex = ctx.load_texture(id, color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    Some(tex)
}

/// Paints the photographic record with album artwork stuck to its label.
pub fn paint_photo_record(p: &Painter, center: Pos2, radius: f32, cover: Option<TextureId>) {
    let Some(tex) = embedded_texture(p.ctx(), "vinyl_record_asset", VINYL_RECORD_PNG) else {
        p.circle_filled(center, radius, Color32::from_rgb(15, 13, 22));
        return;
    };
    let mut mesh = egui::Mesh::default();
    mesh.texture_id = tex.id();
    let n = 96usize;
    let (uc, vc) = (286.0 / 571.0, 283.0 / 578.0);
    let (urx, ury) = (264.0 / 571.0, 264.0 / 578.0);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: Pos2::new(uc, vc),
        color: Color32::WHITE,
    });
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + Vec2::new(c * radius, s * radius),
            uv: Pos2::new(uc + c * urx, vc + s * ury),
            color: Color32::WHITE,
        });
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
    }
    p.add(egui::Shape::mesh(mesh));
    if let Some(cov) = cover {
        paint_circular_texture(p, center, radius * 0.335, cov, Color32::WHITE);
    }
    p.circle_stroke(center, radius, Stroke::new(1.0, Color32::from_white_alpha(20)));
    p.circle_filled(center, (radius * 0.012).max(1.5), Color32::from_rgb(12, 12, 16));
}

#[derive(Clone)]
struct ActiveGlassCtx {
    renderer: GlassRenderer,
    enabled: bool,
    blur_intensity: f32,
}

const GLASS_CTX_ID: &str = "rechord_opengl_glass_ctx";

pub fn install_glass_renderer(
    ctx: &egui::Context,
    renderer: &GlassRenderer,
    enabled: bool,
    blur_intensity: f32,
) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(GLASS_CTX_ID),
            ActiveGlassCtx {
                renderer: renderer.clone(),
                enabled,
                blur_intensity: blur_intensity.clamp(0.4, 3.6),
            },
        );
    });
}

fn active_glass(ctx: &egui::Context) -> Option<ActiveGlassCtx> {
    ctx.data(|d| d.get_temp::<ActiveGlassCtx>(egui::Id::new(GLASS_CTX_ID)))
        .filter(|g| g.enabled)
}

pub fn is_glass_enabled(ctx: &egui::Context) -> bool {
    active_glass(ctx).is_some()
}

pub fn capture_live_glass_tier(p: &Painter) {
    if let Some(g) = active_glass(p.ctx()) {
        g.renderer
            .capture_and_blur(p, p.ctx().screen_rect(), 1, g.blur_intensity);
    }
}

pub fn paint_glass_painter(
    p: &Painter,
    rect: Rect,
    radius: f32,
    tier: GlassTier,
    hovered: bool,
) {
    paint_glass_painter_tinted(p, rect, radius, tier, hovered, None);
}

pub fn paint_glass_painter_tinted(
    p: &Painter,
    rect: Rect,
    radius: f32,
    tier: GlassTier,
    hovered: bool,
    custom_tint: Option<[f32; 3]>,
) {
    // Viewport clip-cull: never emit GPU draw commands for off-screen ScrollArea cards!
    if !rect.expand(4.0).intersects(p.clip_rect()) {
        return;
    }
    if let Some(g) = active_glass(p.ctx()) {
        // Dense inner cards (Card / ModalCard) sit directly on top of the real OpenGL
        // blurred StageContainer or Modal surface. Drawing them as batched translucent
        // frosted surfaces lets the live Dual-Kawase backdrop shine through with ZERO
        // extra OpenGL PaintCallback flushes (cutting 30-100 callbacks/frame down to 0!).
        if matches!(tier, GlassTier::Card | GlassTier::ModalCard) {
            let r_u8 = radius.round().clamp(0.0, 255.0) as u8;
            let (fill, rim) = if let Some(rgb) = custom_tint {
                (
                    Color32::from_rgba_unmultiplied(
                        (rgb[0] * 255.0).clamp(0.0, 255.0) as u8,
                        (rgb[1] * 255.0).clamp(0.0, 255.0) as u8,
                        (rgb[2] * 255.0).clamp(0.0, 255.0) as u8,
                        if hovered { 132 } else { 102 },
                    ),
                    Color32::from_rgba_unmultiplied(186, 214, 255, if hovered { 88 } else { 44 }),
                )
            } else if matches!(tier, GlassTier::ModalCard) {
                (
                    if hovered {
                        Color32::from_rgba_unmultiplied(36, 52, 88, 128)
                    } else {
                        Color32::from_rgba_unmultiplied(24, 36, 66, 108)
                    },
                    Color32::from_rgba_unmultiplied(178, 206, 252, if hovered { 80 } else { 38 }),
                )
            } else {
                (
                    if hovered {
                        Color32::from_rgba_unmultiplied(32, 48, 84, 126)
                    } else {
                        Color32::from_rgba_unmultiplied(20, 32, 60, 96)
                    },
                    Color32::from_rgba_unmultiplied(172, 202, 250, if hovered { 78 } else { 36 }),
                )
            };
            p.rect_filled(rect, CornerRadius::same(r_u8), fill);
            p.rect_stroke(rect, CornerRadius::same(r_u8), Stroke::new(1.0, rim), egui::StrokeKind::Inside);
            return;
        }
        let mat = tier.material(hovered, custom_tint);
        if g.renderer.is_tier_ready(mat.tier_index) {
            p.add(g.renderer.glass_shape(p.ctx().screen_rect(), rect, radius, mat));
            return;
        }
    }
    let r_u8 = radius.round().clamp(0.0, 255.0) as u8;
    let fill = if hovered {
        Color32::from_rgb(23, 33, 59)
    } else {
        Color32::from_rgb(18, 26, 48)
    };
    let border = if hovered {
        Color32::from_rgb(62, 86, 142)
    } else {
        Color32::from_rgb(36, 50, 84)
    };
    p.rect_filled(rect, CornerRadius::same(r_u8), fill);
    p.rect_stroke(rect, CornerRadius::same(r_u8), Stroke::new(1.0, border), egui::StrokeKind::Inside);
}

pub fn paint_glass_circle(
    p: &Painter,
    center: Pos2,
    radius: f32,
    active: bool,
    hovered: bool,
    accent: Color32,
) {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    if !rect.expand(4.0).intersects(p.clip_rect()) {
        return;
    }
    let custom = if active {
        Some([
            accent.r() as f32 / 255.0 * 0.55,
            accent.g() as f32 / 255.0 * 0.55,
            accent.b() as f32 / 255.0 * 0.55,
        ])
    } else {
        None
    };
    // Sample Tier 0 (cached ambient blur) directly — rail/nav circles never overlap the vinyl!
    let mut mat = GlassTier::FloatingChrome.material(hovered || active, custom);
    mat.tier_index = 0;
    if let Some(g) = active_glass(p.ctx()) {
        if g.renderer.is_tier_ready(0) {
            p.add(g.renderer.glass_shape(p.ctx().screen_rect(), rect, radius, mat));
            if active {
                p.circle_stroke(center, (radius - 0.5).max(1.0), Stroke::new(1.2, accent));
            }
            return;
        }
    }
    p.circle_filled(
        center,
        radius,
        if active {
            accent.gamma_multiply(0.28)
        } else {
            Color32::from_rgba_unmultiplied(30, 48, 76, 180)
        },
    );
    p.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, if active { accent } else { Color32::from_white_alpha(28) }),
    );
}

pub fn paint_glass_card(ui: &Ui, rect: Rect, hovered: bool, radius: u8) {
    paint_glass_painter(ui.painter(), rect, radius as f32, GlassTier::Card, hovered);
}

pub fn show_glass_frame<R>(
    ui: &mut Ui,
    radius: u8,
    tier: GlassTier,
    inner_margin: egui::Margin,
    stroke_override: Option<Stroke>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let glass_opt = active_glass(ui.ctx()).filter(|g| g.renderer.is_tier_ready(0));
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let mut frame = egui::Frame::new()
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(inner_margin);
    if glass_opt.is_some() {
        frame = frame.fill(Color32::TRANSPARENT);
        if let Some(st) = stroke_override {
            frame = frame.stroke(st);
        }
    } else {
        frame = frame
            .fill(Color32::from_rgb(18, 26, 48))
            .stroke(stroke_override.unwrap_or_else(|| Stroke::new(1.0, Color32::from_rgb(36, 50, 84))));
    }
    let resp = frame.show(ui, add_contents);
    if let Some(g) = glass_opt {
        let r = resp.response.rect;
        if r.expand(4.0).intersects(ui.clip_rect()) {
            if matches!(tier, GlassTier::Card | GlassTier::ModalCard) {
                let fill = if matches!(tier, GlassTier::ModalCard) {
                    Color32::from_rgba_unmultiplied(24, 36, 66, 108)
                } else {
                    Color32::from_rgba_unmultiplied(20, 32, 60, 96)
                };
                let rim = stroke_override.unwrap_or_else(|| Stroke::new(1.0, Color32::from_rgba_unmultiplied(172, 202, 250, 36)));
                ui.painter().set(
                    bg_idx,
                    egui::Shape::rect_filled(r, CornerRadius::same(radius), fill),
                );
                ui.painter().rect_stroke(r, CornerRadius::same(radius), rim, egui::StrokeKind::Inside);
            } else {
                let mat = tier.material(false, None);
                let shape = g.renderer.glass_shape(ui.ctx().screen_rect(), r, radius as f32, mat);
                ui.painter().set(bg_idx, shape);
            }
        }
    }
    resp
}

pub fn show_modal_glass_body<R>(
    ui: &mut Ui,
    radius: u8,
    inner_margin: egui::Margin,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let glass_opt = active_glass(ui.ctx());
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let mut frame = egui::Frame::new()
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(inner_margin);
    if glass_opt.is_some() {
        frame = frame.fill(Color32::TRANSPARENT);
    } else {
        frame = frame
            .fill(Color32::from_rgba_unmultiplied(20, 26, 42, 240))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(28)));
    }
    let inner = frame.show(ui, add_contents);
    if let Some(g) = glass_opt {
        let mat = GlassTier::Modal.material(false, None);
        let shape = g.renderer.atomic_modal_glass_shape(
            ui.ctx().screen_rect(),
            inner.response.rect,
            radius as f32,
            g.blur_intensity * 1.15,
            mat,
        );
        ui.painter().set(bg_idx, shape);
    }
    inner.inner
}

/// A stylised spinning record with a tonearm, used by the Now Playing rail.
pub fn paint_vinyl(
    p: &Painter,
    center: Pos2,
    radius: f32,
    label: &str,
    palette: &AdaptivePalette,
    cover: Option<TextureId>,
    parked: bool,
) {
    // Grooves: a stack of translucent rings instead of a heavy texture.
    p.circle_filled(center, radius, Color32::from_rgb(15, 13, 22));
    for i in 1..=9 {
        let r = radius * (0.42 + i as f32 * 0.062);
        p.circle_stroke(
            center,
            r,
            Stroke::new(1.0, Color32::from_white_alpha(if i % 2 == 0 { 9 } else { 5 })),
        );
    }
    p.circle_stroke(center, radius, Stroke::new(1.0, Color32::from_white_alpha(16)));
    // Natural reflected light: faint arcs along the upper-left rim instead
    // of the flat circular blob that used to sit on the record.
    for i in 0..10 {
        let a0 = -2.55 + i as f32 * 0.11;
        let rr = radius * 0.82;
        let arc: Vec<Pos2> = (0..=6)
            .map(|k| {
                let a = a0 + k as f32 * 0.013;
                center + Vec2::new(a.cos() * rr, a.sin() * rr)
            })
            .collect();
        p.add(egui::Shape::line(arc, Stroke::new(2.0, Color32::from_white_alpha(12u8.saturating_sub(i as u8)))));
    }

    // Centre label: real album artwork stuck to the record, or the classic
    // red label from the reference vinyl (black disc, red label, white spindle).
    let lr = radius * 0.37;
    p.circle_filled(center, lr, Color32::from_rgb(214, 46, 56));
    p.circle_filled(center, lr * 0.94, Color32::from_rgb(226, 54, 64));
    p.circle_stroke(center, lr * 0.94, Stroke::new(1.0, Color32::from_white_alpha(40)));
    if let Some(tex) = cover {
        let art = Rect::from_center_size(center, Vec2::splat(lr * 1.94));
        p.image(
            tex,
            art,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        p.circle_filled(
            center + Vec2::new(-lr * 0.25, -lr * 0.25),
            lr * 0.72,
            palette.accent.gamma_multiply(0.28),
        );
    }
    p.circle_stroke(center, lr, Stroke::new(1.0, Color32::from_white_alpha(30)));
    p.circle_stroke(center, lr * 0.80, Stroke::new(1.0, Color32::from_black_alpha(90)));
    if cover.is_none() && !label.trim().is_empty() {
        let text = truncate(label, 24);
        p.text(
            center + Vec2::new(0.0, -lr * 0.30),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional((lr * 0.17).clamp(7.0, 10.0)),
            Color32::from_white_alpha(235),
        );
    }
    // White spindle ring on the red label, like the reference photo.
    p.circle_stroke(center, radius * 0.045, Stroke::new(1.5, Color32::from_white_alpha(220)));
    p.circle_filled(center, radius * 0.018, Color32::from_rgb(14, 12, 18));

    // Tonearm: pivot at the top-right; parked to the side when paused.
    let pivot = center + Vec2::new(radius * 0.92, -radius * 0.90);
    let needle = if parked {
        center + Vec2::new(radius * 1.02, radius * 0.18)
    } else {
        center + Vec2::new(radius * 0.20, -radius * 0.10)
    };
    p.line_segment([pivot, needle], Stroke::new(3.0, Color32::from_gray(170)));
    p.line_segment([pivot, needle], Stroke::new(1.0, Color32::from_white_alpha(120)));
    p.circle_filled(pivot, radius * 0.085, Color32::from_gray(190));
    p.circle_filled(pivot, radius * 0.045, Color32::from_gray(110));
}

/// A soft two-tone gradient tile used for covers without downloaded artwork.
pub fn paint_gradient_cover(p: &Painter, rect: Rect, letter: &str, a: Color32, b: Color32) {
    paint_gradient_cover_radius(p, rect, letter, a, b, 14);
}

/// Same gradient tile with an explicit corner radius. `0` gives a crisp square
/// sleeve so a record painted behind it can never peek around rounded corners,
/// and each band only rounds its true outer corners (no mid-cover notches).
pub fn paint_gradient_cover_radius(
    p: &Painter,
    rect: Rect,
    letter: &str,
    a: Color32,
    b: Color32,
    radius: u8,
) {
    let mid = Color32::from_rgba_unmultiplied(
        ((a.r() as u16 + b.r() as u16) / 2) as u8,
        ((a.g() as u16 + b.g() as u16) / 2) as u8,
        ((a.b() as u16 + b.b() as u16) / 2) as u8,
        255,
    );
    let top_r = CornerRadius {
        nw: radius,
        ne: radius,
        sw: 0,
        se: 0,
    };
    let bot_r = CornerRadius {
        nw: 0,
        ne: 0,
        sw: radius,
        se: radius,
    };
    p.rect_filled(rect, CornerRadius::same(radius), a);
    p.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + rect.height() * 0.55)),
        top_r,
        mid,
    );
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y + rect.height() * 0.45),
            rect.max,
        ),
        bot_r,
        b,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::proportional((rect.width() * 0.42).min(54.0)),
        Color32::from_white_alpha(220),
    );
}

/// A soft radial colour wash fading into the card - the listening-experience
/// gradient the sandbox render uses.
pub fn paint_radial_wash(p: &Painter, rect: Rect, color: Color32, origin: Pos2, spread: f32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(origin, color);
    let n = 40usize;
    let clip = rect;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let v = origin + Vec2::new(a.cos() * spread, a.sin() * spread * 0.78);
        let clamped = Pos2::new(v.x.clamp(clip.left(), clip.right()), v.y.clamp(clip.top(), clip.bottom()));
        mesh.colored_vertex(clamped, Color32::TRANSPARENT);
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The ReChord "wave" mark (three stacked ripples) used on stat cards.
pub fn paint_wave_mark(p: &Painter, center: Pos2, size: f32, color: Color32) {
    for (i, dy) in [-0.34_f32, 0.0, 0.34].iter().enumerate() {
        let w = size * (0.52 - i as f32 * 0.10);
        let y = center.y + dy * size;
        let mut pts = Vec::new();
        for k in 0..=10 {
            let t = k as f32 / 10.0;
            let x = center.x - w + t * w * 2.0;
            pts.push(Pos2::new(x, y + (t * std::f32::consts::PI).sin() * size * 0.08));
        }
        p.add(egui::Shape::line(pts, Stroke::new(size * 0.07, color)));
    }
}

/// Draws a texture clipped to a circle by building a textured triangle fan.
pub fn paint_circular_texture(p: &Painter, center: Pos2, radius: f32, tex: TextureId, tint: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.texture_id = tex;
    let n = 64usize;
    mesh.vertices.push(egui::epaint::Vertex { pos: center, uv: Pos2::new(0.5, 0.5), color: tint });
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + Vec2::new(c * radius, s * radius),
            uv: Pos2::new(0.5 + c * 0.5, 0.5 + s * 0.5),
            color: tint,
        });
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// A vinyl sleeve: a square cover with exactly half of the record sticking
/// out to the right. The square is sized from the rect's height so it fully
/// covers the circle, and the disc's centre sits on the cover's right edge.
pub fn paint_sleeve(
    p: &Painter,
    rect: Rect,
    cover: Option<TextureId>,
    letter: &str,
    a: Color32,
    b: Color32,
    palette: &AdaptivePalette,
) {
    let side = rect.height().min(rect.width());
    let sleeve = Rect::from_min_size(rect.min, Vec2::splat(side));
    // Record behind the sleeve: about a third of it sticks out on the right,
    // leaving the label (and spindle) hidden behind the square cover.
    let disc_r = side * 0.5;
    let disc_c = Pos2::new(sleeve.right() - disc_r / 3.0, sleeve.center().y);
    paint_photo_record(p, disc_c, disc_r, None);
    // Sleeve: square in both cases so it fully covers the record behind it
    // (a rounded gradient cover used to expose the record at its corners).
    // 2px larger on all sides: the record's rim exactly touches the sleeve
    // edges, so anti-aliasing could peek at the top and bottom otherwise.
    let cover_rect = sleeve.expand(2.0);
    if let Some(tex) = cover {
        p.image(tex, cover_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    } else {
        paint_gradient_cover_radius(p, cover_rect, letter, a, b, 0);
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Truncates `text` with a trailing ellipsis so the rendered width never
/// exceeds `max_w` - the ellipsis ends exactly at the limit (binary search over
/// the character count, so wide CJK glyphs are handled too).
pub fn truncate_to_width(p: &Painter, text: &str, font: FontId, max_w: f32) -> String {
    let measure = |s: &str| p.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    if measure(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let ell_w = measure("…");
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let candidate: String = chars[..mid].iter().collect();
        if measure(&candidate) + ell_w <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}
