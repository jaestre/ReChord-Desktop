//! Shared drawing helpers for the v1.08b glass shells (Classic + Mobile).
//! Small, self-contained painters so the shell layouts stay readable.

use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, TextureId, Ui, Vec2};

use crate::ui::theme::{mix_color, AdaptivePalette};

/// Dim glass tile: the toned-down shine from the approved render.
pub fn paint_glass_card(ui: &Ui, rect: Rect, hovered: bool, radius: u8) {
    let p = ui.painter();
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
    p.rect_filled(rect, CornerRadius::same(radius), fill);
    p.rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.0, border), egui::StrokeKind::Inside);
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

    // Centre label: real album artwork stuck to the record, or a brand tint.
    let lr = radius * 0.37;
    p.circle_filled(center, lr, mix_color(palette.button_fill, palette.accent, 0.45));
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
    p.circle_filled(center, radius * 0.035, Color32::from_rgb(8, 6, 14));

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
    let mid = Color32::from_rgba_unmultiplied(
        ((a.r() as u16 + b.r() as u16) / 2) as u8,
        ((a.g() as u16 + b.g() as u16) / 2) as u8,
        ((a.b() as u16 + b.b() as u16) / 2) as u8,
        255,
    );
    p.rect_filled(rect, CornerRadius::same(14), a);
    p.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + rect.height() * 0.55)),
        CornerRadius::same(14),
        mid,
    );
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y + rect.height() * 0.45),
            rect.max,
        ),
        CornerRadius::same(14),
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

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
