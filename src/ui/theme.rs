/// Set once per frame from the Theme setting: the Light theme paints a white
/// canvas and light egui chrome (cards stay dark so white type is readable).
pub static LIGHT_UI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn light_ui_active() -> bool { LIGHT_UI.load(std::sync::atomic::Ordering::Relaxed) }

pub const OBSIDIAN_CANVAS: Color32   = Color32::from_rgb(8, 9, 12);
pub const OBSIDIAN_RAIL: Color32     = Color32::from_rgb(13, 14, 18);
pub const OBSIDIAN_CARD: Color32     = Color32::from_rgb(18, 20, 26);
pub const OBSIDIAN_CARD_ALT: Color32 = Color32::from_rgb(24, 27, 34);
pub const OBSIDIAN_MEDIABAR: Color32 = Color32::from_rgb(11, 12, 16);
pub const OBSIDIAN_BORDER: Color32   = Color32::from_rgb(38, 42, 52);
pub const RECHORD_ORANGE: Color32    = Color32::from_rgb(230, 92, 40);

pub const TIDAL_MATTE_CANVAS: Color32 = Color32::from_rgb(8, 9, 12);

use egui::{Color32, CornerRadius, Stroke, Style, Visuals};

#[derive(Debug, Clone, Copy)]
pub struct AdaptivePalette {
    pub accent: Color32,
    pub accent_soft: Color32,
    pub button_fill: Color32,
    pub bg_top: Color32,
    pub bg_bottom: Color32,
    pub card_fill: Color32,
    pub card_stroke: Color32,
    pub vinyl_primary: [f32; 3],
    pub vinyl_secondary: [f32; 3],
    pub vinyl_highlight: [f32; 3],
}

impl AdaptivePalette {
    /// v1.04 "Disable blend effects": a neutral monochrome palette - player
    /// icons, text and dark menus stay plain white/grey instead of being
    /// tinted by the artwork colours.
    pub fn monochrome() -> Self {
        Self {
            accent: Color32::WHITE,
            accent_soft: Color32::from_gray(205),
            button_fill: Color32::from_rgba_unmultiplied(30, 44, 66, 178),
            bg_top: Color32::from_rgb(16, 24, 40),
            bg_bottom: Color32::from_rgb(6, 10, 20),
            card_fill: Color32::from_rgba_unmultiplied(22, 30, 46, 220),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            vinyl_primary: [0.55, 0.55, 0.57],
            vinyl_secondary: [0.30, 0.30, 0.32],
            vinyl_highlight: [0.92, 0.92, 0.94],
        }
    }
}

impl AdaptivePalette {
    /// Theme: Light - white paper. The backdrop is white; cards keep a dark
    /// translucent fill so the app's white type stays readable.
    pub fn light_paper() -> Self {
        Self {
            accent: Color32::from_rgb(30, 90, 200),
            accent_soft: Color32::from_rgb(96, 112, 140),
            button_fill: Color32::from_rgba_unmultiplied(212, 220, 234, 210),
            bg_top: Color32::from_rgb(252, 253, 255),
            bg_bottom: Color32::from_rgb(238, 240, 246),
            card_fill: Color32::from_rgba_unmultiplied(24, 32, 52, 235),
            card_stroke: Color32::from_rgba_unmultiplied(20, 30, 50, 60),
            vinyl_primary: [0.58, 0.66, 0.80],
            vinyl_secondary: [0.30, 0.38, 0.55],
            vinyl_highlight: [0.92, 0.95, 1.0],
        }
    }

    /// Theme: Dark - Tidal-style matte black with a muted silver accent (kept
    /// distinct from System's navy + cyan).
    pub fn tidal_black() -> Self {
        Self {
            accent: Color32::from_rgb(196, 196, 202),
            accent_soft: Color32::from_rgb(150, 150, 156),
            button_fill: Color32::from_rgba_unmultiplied(34, 34, 38, 210),
            bg_top: Color32::from_rgb(8, 8, 9),
            bg_bottom: Color32::from_rgb(0, 0, 0),
            card_fill: Color32::from_rgba_unmultiplied(18, 18, 20, 232),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            vinyl_primary: [0.20, 0.20, 0.22],
            vinyl_secondary: [0.55, 0.55, 0.60],
            vinyl_highlight: [0.90, 0.90, 0.92],
        }
    }
}

impl AdaptivePalette {
    /// Cyan-tinted dark palette matching ReChord Android screenshots (Sources 4 & 5).
    pub fn cyan_ocean() -> Self {
        Self {
            accent: Color32::from_rgb(94, 231, 255),
            accent_soft: Color32::from_rgb(110, 178, 214),
            button_fill: Color32::from_rgba_unmultiplied(30, 52, 76, 175),
            bg_top: Color32::from_rgb(14, 24, 40),
            bg_bottom: Color32::from_rgb(7, 11, 20),
            card_fill: Color32::from_rgba_unmultiplied(20, 28, 44, 220),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            vinyl_primary: [0.16, 0.45, 0.58],
            vinyl_secondary: [0.76, 0.20, 0.25],
            vinyl_highlight: [0.85, 0.91, 0.94],
        }
    }

    /// Deep violet DAP palette matching Source 8.
    pub fn royal_violet() -> Self {
        Self {
            accent: Color32::from_rgb(194, 186, 245),
            accent_soft: Color32::from_rgb(154, 146, 204),
            button_fill: Color32::from_rgba_unmultiplied(92, 82, 146, 175),
            bg_top: Color32::from_rgb(56, 42, 118),
            bg_bottom: Color32::from_rgb(14, 13, 24),
            card_fill: Color32::from_rgba_unmultiplied(34, 32, 48, 228),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            vinyl_primary: [0.35, 0.24, 0.72],
            vinyl_secondary: [0.78, 0.40, 0.76],
            vinyl_highlight: [0.92, 0.90, 0.98],
        }
    }

    /// Warm charcoal / rose Poster palette matching Source 9.
    pub fn bitxact_studio() -> Self {
        Self {
            accent: Color32::from_rgb(104, 152, 245),
            accent_soft: Color32::from_rgb(164, 172, 188),
            button_fill: Color32::from_rgba_unmultiplied(54, 56, 62, 190),
            bg_top: Color32::from_rgb(38, 36, 36),
            bg_bottom: Color32::from_rgb(16, 16, 18),
            card_fill: Color32::from_rgba_unmultiplied(34, 34, 38, 232),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            vinyl_primary: [0.88, 0.62, 0.64],
            vinyl_secondary: [0.22, 0.26, 0.34],
            vinyl_highlight: [0.95, 0.93, 0.92],
        }
    }

    /// Extracts an adaptive palette from an RGB8 album-art buffer (downsampled average + dominant chroma).
    pub fn from_rgb_pixels(rgb: &[u8]) -> Self {
        if rgb.len() < 3 {
            return Self::cyan_ocean();
        }
        let mut r_sum = 0.0_f64;
        let mut g_sum = 0.0_f64;
        let mut b_sum = 0.0_f64;
        let mut count = 0.0_f64;

        let mut best_sat = -1.0_f32;
        let mut dom = [0.32_f32, 0.72, 0.92];

        for chunk in rgb.chunks_exact(3).step_by(7) {
            let r = chunk[0] as f32 / 255.0;
            let g = chunk[1] as f32 / 255.0;
            let b = chunk[2] as f32 / 255.0;
            r_sum += r as f64;
            g_sum += g as f64;
            b_sum += b as f64;
            count += 1.0;

            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 0.01 { (max_c - min_c) / max_c } else { 0.0 };
            let lum = 0.299 * r + 0.587 * g + 0.114 * b;
            let score = sat * (1.0 - (lum - 0.55).abs());
            if score > best_sat {
                best_sat = score;
                dom = [r, g, b];
            }
        }

        let avg = [
            (r_sum / count.max(1.0)) as f32,
            (g_sum / count.max(1.0)) as f32,
            (b_sum / count.max(1.0)) as f32,
        ];

        let lift = |v: f32, min_v: f32| ((v * 0.85 + 0.15).max(min_v).min(1.0) * 255.0) as u8;
        let dark = |v: f32, scale: f32| ((v * scale).clamp(0.04, 0.24) * 255.0) as u8;

        Self {
            accent: Color32::from_rgb(lift(dom[0], 0.35), lift(dom[1], 0.35), lift(dom[2], 0.35)),
            accent_soft: Color32::from_rgb(lift(dom[0] * 0.8, 0.30), lift(dom[1] * 0.8, 0.30), lift(dom[2] * 0.8, 0.30)),
            button_fill: Color32::from_rgba_unmultiplied(
                dark(dom[0], 1.1).saturating_add(24),
                dark(dom[1], 1.1).saturating_add(24),
                dark(dom[2], 1.1).saturating_add(24),
                178,
            ),
            bg_top: Color32::from_rgb(dark(avg[0], 0.35), dark(avg[1], 0.35), dark(avg[2], 0.35)),
            bg_bottom: Color32::from_rgb(13, 15, 19),
            card_fill: Color32::from_rgba_unmultiplied(32, 34, 38, 232),
            card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            vinyl_primary: dom,
            vinyl_secondary: [avg[0] * 0.55, avg[1] * 0.55, avg[2] * 0.55],
            vinyl_highlight: [
                (dom[0] * 0.6 + 0.4).min(1.0),
                (dom[1] * 0.6 + 0.4).min(1.0),
                (dom[2] * 0.6 + 0.4).min(1.0),
            ],
        }
    }
}


pub fn install_multiscript_fonts(ctx: &egui::Context) {
    // Essential low-RAM multiscript set (Latin/Arabic/Hebrew/Thai/Indic/Korean/CJK/Symbols)
    // without loading 17 overlapping system TTFs into egui's font atlas.
    const CANDIDATES: &[(&str, &str, u32)] = &[
        ("ReChord Tahoma", "tahoma.ttf", 0),
        ("ReChord Malgun Gothic", "malgun.ttf", 0),
        ("ReChord Microsoft YaHei", "msyh.ttc", 0),
        ("ReChord Nirmala UI", "Nirmala.ttf", 0),
        ("ReChord Segoe UI Symbol", "seguisym.ttf", 0),
    ];
    let font_dir = std::env::var("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Windows")).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let mut any = false;
    for (name, file, index) in CANDIDATES {
        let Ok(bytes) = std::fs::read(font_dir.join(file)) else { continue };
        let mut data = egui::FontData::from_owned(bytes); data.index = *index;
        fonts.font_data.insert((*name).to_owned(), std::sync::Arc::new(data));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] { fonts.families.entry(family).or_default().push((*name).to_owned()); }
        any = true;
    }
    if any { ctx.set_fonts(fonts); }
}

/// Applies the v1.9 Deep Obsidian Midnight-Navy interface style.
pub fn apply_rechord_theme(ctx: &egui::Context, light: bool) {
    let mut style = Style::default();
    let mut visuals = if light { Visuals::light() } else { Visuals::dark() };
    LIGHT_UI.store(light, std::sync::atomic::Ordering::Relaxed);

    // Transparent base: panels paint their own rounded glass, so no square
    // matte rectangle is left showing behind the rounded corners.
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = if light { Color32::from_rgb(250, 251, 253) } else { OBSIDIAN_CARD };
    visuals.window_corner_radius = CornerRadius::same(20);
    // Dropdown / popup menus share the rounded glass language (was 6).
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, if light { Color32::from_rgb(205, 210, 220) } else { OBSIDIAN_BORDER });
    visuals.extreme_bg_color = if light { Color32::WHITE } else { Color32::from_rgb(8, 12, 24) };
    visuals.faint_bg_color = if light { Color32::from_rgb(240, 242, 246) } else { OBSIDIAN_CARD_ALT };
    visuals.widgets.noninteractive.bg_fill = if light { Color32::from_rgb(244, 246, 250) } else { OBSIDIAN_CARD };
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, if light { Color32::from_rgb(40, 46, 58) } else { Color32::from_rgb(210, 218, 234) });
    visuals.widgets.inactive.bg_fill = if light { Color32::from_rgb(238, 241, 246) } else { OBSIDIAN_CARD_ALT };
    visuals.widgets.inactive.corner_radius = CornerRadius::same(12);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, if light { Color32::from_rgb(50, 56, 68) } else { Color32::from_rgb(190, 200, 220) });
    visuals.widgets.hovered.bg_fill = if light { Color32::from_rgb(226, 231, 240) } else { Color32::from_rgb(30, 43, 74) };
    visuals.widgets.hovered.corner_radius = CornerRadius::same(12);
    visuals.widgets.active.bg_fill = RECHORD_ORANGE;
    visuals.widgets.active.corner_radius = CornerRadius::same(12);
    visuals.selection.bg_fill = if light { Color32::from_rgba_unmultiplied(30, 90, 200, 70) } else { Color32::from_rgba_unmultiplied(230, 92, 40, 80) };
    visuals.selection.stroke = Stroke::new(1.0, if light { Color32::from_rgb(30, 90, 200) } else { RECHORD_ORANGE });

    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
        (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
    ]
    .into();

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    ctx.set_style(style);
}

/// The v1.9 canvas: flat deep obsidian navy (white paper in the Light theme).
pub fn paint_app_backdrop(painter: &egui::Painter, rect: egui::Rect) {
    let fill = if LIGHT_UI.load(std::sync::atomic::Ordering::Relaxed) {
        Color32::from_rgb(250, 251, 253)
    } else {
        TIDAL_MATTE_CANVAS
    };
    painter.rect_filled(rect, egui::CornerRadius::ZERO, fill);
}

/// Zero-stutter Tidal-style Matte Black canvas. On Now Playing (when blend effects
/// are enabled), adds one subtle static radial aura from the active track's palette
/// using a single lightweight CPU triangle fan (0 shaders, 0 FBO passes, 0 GPU spikes).
pub fn paint_tidal_matte_backdrop(
    painter: &egui::Painter,
    rect: egui::Rect,
    palette: &AdaptivePalette,
    subtle_track_aura: bool,
) {
    painter.rect_filled(rect, egui::CornerRadius::ZERO, TIDAL_MATTE_CANVAS);
    if subtle_track_aura {
        let ac = palette.accent;
        let aura = Color32::from_rgba_unmultiplied(ac.r(), ac.g(), ac.b(), 24);
        let center = egui::Pos2::new(rect.center().x, rect.top() + rect.height() * 0.42);
        let rx = rect.width() * 0.46;
        let ry = rect.height() * 0.46;
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, aura);
        let steps = 28usize;
        for i in 0..=steps {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            let p = egui::Pos2::new(
                (center.x + a.cos() * rx).clamp(rect.left(), rect.right()),
                (center.y + a.sin() * ry).clamp(rect.top(), rect.bottom()),
            );
            mesh.colored_vertex(p, Color32::TRANSPARENT);
        }
        for i in 0..steps {
            mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// v1.08b: the app-wide control style. Every menu (buttons, dropdowns, drag
/// values, text fields) uses this one pill so controls look identical from
/// Equalizer to Explore to Library.
pub fn apply_control_style(ui: &mut egui::Ui) {
    ui.spacing_mut().button_padding = egui::Vec2::new(9.0, 3.0);
    ui.spacing_mut().interact_size.y = 24.0;
    let w = &mut ui.style_mut().visuals.widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = egui::CornerRadius::same(8);
    }
    w.inactive.bg_fill = Color32::from_rgba_unmultiplied(32, 46, 78, 128);
    w.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(32, 46, 78, 128);
    w.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(26));
    w.inactive.fg_stroke = egui::Stroke::new(1.0, Color32::from_gray(215));
    w.hovered.bg_fill = Color32::from_rgba_unmultiplied(48, 68, 112, 168);
    w.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(48, 68, 112, 168);
    w.hovered.bg_stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(58));
    w.hovered.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
    w.active.bg_fill = RECHORD_ORANGE.gamma_multiply(0.85);
    w.active.weak_bg_fill = RECHORD_ORANGE.gamma_multiply(0.85);
}

/// v1.08b: the vibrant wallpaper the translucent glass panels sit on.
pub fn paint_glass_backdrop(painter: &egui::Painter, rect: egui::Rect, palette: &AdaptivePalette) {
    paint_vertical_backdrop(painter, rect, palette.bg_top, palette.bg_bottom);
    let blob = |center: egui::Pos2, radius: f32, color: Color32| {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, color);
        let n = 48usize;
        for i in 0..=n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(
                center + egui::vec2(a.cos() * radius, a.sin() * radius * 0.72),
                Color32::TRANSPARENT,
            );
        }
        for i in 0..n {
            mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
        }
        painter.add(egui::Shape::mesh(mesh));
    };
    let (w, h) = (rect.width(), rect.height());
    let a = palette.accent;
    // v1.08b redesign: one gradient less + a dimmer shine. Three soft blobs
    // over the base gradient; the old fourth blue blob was removed.
    blob(egui::Pos2::new(rect.left() + w * 0.18, rect.top() + h * 0.18), w * 0.52, a.gamma_multiply(0.20));
    blob(egui::Pos2::new(rect.right() - w * 0.08, rect.top() + h * 0.08), w * 0.46, Color32::from_rgba_unmultiplied(124, 92, 255, 44));
    blob(egui::Pos2::new(rect.right() - w * 0.04, rect.bottom() - h * 0.06), w * 0.48, Color32::from_rgba_unmultiplied(38, 208, 255, 38));
}

/// Paints a smooth vertical dark gradient backdrop matching the Android Now Playing canvas.
pub fn paint_vertical_backdrop(painter: &egui::Painter, rect: egui::Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    let tl = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(tl, tl + 1, tl + 2);
    mesh.add_triangle(tl, tl + 2, tl + 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Linear blend between two colours (t = 0 -> a, t = 1 -> b), matching the
/// artwork-derived shading language of the mobile app.
pub fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// The new "R" mark used by the Classic rail (the old vinyl logo is retired).
pub fn paint_r_logo(painter: &egui::Painter, center: egui::Pos2, radius: f32, palette: &AdaptivePalette) {
    painter.circle_filled(center, radius, Color32::from_rgb(24, 22, 30));
    painter.circle_stroke(center, radius, Stroke::new(1.5, palette.accent.gamma_multiply(0.85)));
    painter.circle_stroke(center, radius * 0.80, Stroke::new(1.0, Color32::from_white_alpha(24)));
    painter.text(center, egui::Align2::CENTER_CENTER, "R", egui::FontId::proportional(radius * 1.15), Color32::WHITE);
}

/// The ReChord mark (vinyl disc + equalizer bars), drawn at any size.
pub fn paint_rechord_logo(painter: &egui::Painter, center: egui::Pos2, radius: f32) {
    painter.circle_filled(center, radius, Color32::from_rgb(22, 22, 28));
    painter.circle_stroke(center, radius, Stroke::new(1.5, Color32::from_rgb(90, 90, 105)));
    painter.circle_stroke(center, radius * 0.62, Stroke::new(1.0, Color32::from_white_alpha(40)));
    let cols = [Color32::from_rgb(168, 85, 247), Color32::from_rgb(236, 72, 153), Color32::from_rgb(239, 68, 68)];
    let hs = [0.58_f32, 0.88, 0.70];
    for (i, (col, h)) in cols.iter().zip(hs.iter()).enumerate() {
        let x = center.x + (i as f32 - 1.0) * radius * 0.42;
        painter.rect_filled(
            egui::Rect::from_center_size(egui::Pos2::new(x, center.y), egui::Vec2::new(radius * 0.20, radius * *h)),
            egui::CornerRadius::same(1),
            *col,
        );
    }
}
