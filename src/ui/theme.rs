use egui::{Color32, CornerRadius, Stroke, Style, Visuals};
use crate::storage::persistence::ThemeMode;

pub static LIGHT_UI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn light_ui_active() -> bool { LIGHT_UI.load(std::sync::atomic::Ordering::Relaxed) }

pub const OBSIDIAN_CANVAS: Color32   = Color32::from_rgb(11, 16, 32);
pub const OBSIDIAN_RAIL: Color32     = Color32::from_rgb(13, 19, 37);
pub const OBSIDIAN_CARD: Color32     = Color32::from_rgb(18, 26, 48);
pub const OBSIDIAN_CARD_ALT: Color32 = Color32::from_rgb(23, 33, 59);
pub const OBSIDIAN_MEDIABAR: Color32 = Color32::from_rgb(10, 15, 29);
pub const OBSIDIAN_BORDER: Color32   = Color32::from_rgb(36, 50, 84);
pub const RECHORD_ORANGE: Color32    = Color32::from_rgb(230, 92, 40);
pub const TIDAL_MATTE_CANVAS: Color32 = Color32::from_rgb(0, 0, 0);

const THEME_TOKENS_CTX_ID: &str = "rechord_ui_theme_tokens";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiThemeTokens {
    pub mode: ThemeMode,
    pub is_light: bool,
    pub is_glass: bool,
    pub canvas: Color32,
    pub surface_shell: Color32,
    pub surface_card: Color32,
    pub surface_card_hover: Color32,
    pub surface_modal: Color32,
    pub control_fill: Color32,
    pub control_hover: Color32,
    pub border: Color32,
    pub border_hover: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_ink: Color32,
    pub track_bg: Color32,
    pub status_ok: Color32,
    pub status_warn: Color32,
    pub status_err: Color32,
}

impl Default for UiThemeTokens {
    fn default() -> Self { Self::for_mode(ThemeMode::System, &AdaptivePalette::cyan_ocean(), false) }
}

fn relative_luminance(c: Color32) -> f32 {
    let ch = |v: u8| { let s = v as f32 / 255.0; if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) } };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

fn contrast_ink_for(bg: Color32) -> Color32 {
    if relative_luminance(bg) > 0.36 { Color32::from_rgb(12, 14, 20) } else { Color32::from_rgb(248, 250, 252) }
}

fn ensure_light_readable_accent(c: Color32) -> Color32 {
    if relative_luminance(c) > 0.42 { Color32::from_rgb(30, 90, 200) } else { c }
}

impl UiThemeTokens {
    pub fn for_mode(mode: ThemeMode, palette: &AdaptivePalette, disable_blend: bool) -> Self {
        match mode {
            ThemeMode::Light => {
                let accent = if disable_blend { Color32::from_rgb(24, 27, 34) } else { ensure_light_readable_accent(palette.accent) };
                Self {
                    mode, is_light: true, is_glass: false,
                    canvas: Color32::from_rgb(245, 246, 248), surface_shell: Color32::from_rgb(255, 255, 255),
                    surface_card: Color32::from_rgb(255, 255, 255), surface_card_hover: Color32::from_rgb(238, 242, 247),
                    surface_modal: Color32::from_rgb(255, 255, 255), control_fill: Color32::from_rgb(232, 236, 242),
                    control_hover: Color32::from_rgb(220, 226, 236), border: Color32::from_rgb(212, 218, 228),
                    border_hover: Color32::from_rgb(156, 168, 186), text_primary: Color32::from_rgb(18, 21, 28),
                    text_secondary: Color32::from_rgb(74, 85, 104), text_muted: Color32::from_rgb(113, 128, 150),
                    accent, accent_soft: Color32::from_rgb(56, 98, 174), accent_ink: contrast_ink_for(accent),
                    track_bg: Color32::from_rgb(210, 217, 228),
                    status_ok: Color32::from_rgb(20, 136, 78), status_warn: Color32::from_rgb(186, 118, 12), status_err: Color32::from_rgb(198, 46, 56),
                }
            }
            ThemeMode::Dark => {
                let accent = if disable_blend { Color32::WHITE } else { Color32::from_rgb(226, 226, 232) };
                Self {
                    mode, is_light: false, is_glass: false,
                    canvas: Color32::from_rgb(0, 0, 0), surface_shell: Color32::from_rgb(10, 10, 12),
                    surface_card: Color32::from_rgb(18, 18, 21), surface_card_hover: Color32::from_rgb(28, 28, 33),
                    surface_modal: Color32::from_rgb(14, 14, 17), control_fill: Color32::from_rgb(30, 30, 35),
                    control_hover: Color32::from_rgb(42, 42, 49), border: Color32::from_rgb(38, 38, 44),
                    border_hover: Color32::from_rgb(84, 84, 96), text_primary: Color32::from_rgb(245, 245, 247),
                    text_secondary: Color32::from_rgb(162, 162, 170), text_muted: Color32::from_rgb(112, 112, 120),
                    accent, accent_soft: Color32::from_rgb(182, 182, 190), accent_ink: contrast_ink_for(accent),
                    track_bg: Color32::from_rgb(38, 38, 44),
                    status_ok: Color32::from_rgb(76, 214, 138), status_warn: Color32::from_rgb(235, 174, 68), status_err: Color32::from_rgb(235, 82, 92),
                }
            }
            ThemeMode::Glass => {
                let accent = if disable_blend { Color32::from_rgb(236, 240, 248) } else { palette.accent };
                Self {
                    mode, is_light: false, is_glass: true,
                    canvas: Color32::from_rgb(8, 9, 12),
                    surface_shell: Color32::from_rgba_unmultiplied(16, 17, 22, 168),
                    surface_card: Color32::from_rgba_unmultiplied(20, 21, 27, 138),
                    surface_card_hover: Color32::from_rgba_unmultiplied(34, 36, 44, 168),
                    surface_modal: Color32::from_rgba_unmultiplied(16, 17, 22, 218),
                    control_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                    control_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                    border: Color32::from_rgba_unmultiplied(255, 255, 255, 34),
                    border_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 76),
                    text_primary: Color32::from_rgb(250, 252, 255),
                    text_secondary: Color32::from_rgb(204, 210, 224),
                    text_muted: Color32::from_rgb(154, 162, 178),
                    accent, accent_soft: palette.accent_soft, accent_ink: contrast_ink_for(accent),
                    track_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                    status_ok: Color32::from_rgb(92, 224, 148), status_warn: Color32::from_rgb(245, 178, 72), status_err: Color32::from_rgb(238, 86, 98),
                }
            }
            ThemeMode::System => {
                let accent = if disable_blend { Color32::WHITE } else { palette.accent };
                Self {
                    mode, is_light: false, is_glass: false,
                    canvas: OBSIDIAN_CANVAS, surface_shell: OBSIDIAN_RAIL, surface_card: OBSIDIAN_CARD,
                    surface_card_hover: OBSIDIAN_CARD_ALT, surface_modal: Color32::from_rgb(15, 22, 40),
                    control_fill: Color32::from_rgba_unmultiplied(32, 46, 78, 166),
                    control_hover: Color32::from_rgba_unmultiplied(48, 68, 112, 206),
                    border: OBSIDIAN_BORDER, border_hover: Color32::from_rgb(76, 102, 156),
                    text_primary: Color32::from_rgb(244, 247, 255),
                    text_secondary: Color32::from_rgb(168, 182, 212),
                    text_muted: Color32::from_rgb(118, 134, 168),
                    accent, accent_soft: palette.accent_soft, accent_ink: contrast_ink_for(accent),
                    track_bg: Color32::from_rgb(40, 56, 88),
                    status_ok: Color32::from_rgb(92, 224, 148), status_warn: Color32::from_rgb(245, 178, 72), status_err: Color32::from_rgb(238, 86, 98),
                }
            }
        }
    }
}

pub fn install_theme_tokens(ctx: &egui::Context, tokens: UiThemeTokens) {
    LIGHT_UI.store(tokens.is_light, std::sync::atomic::Ordering::Relaxed);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(THEME_TOKENS_CTX_ID), tokens));
}

pub fn theme_tokens(ctx: &egui::Context) -> UiThemeTokens {
    ctx.data(|d| d.get_temp::<UiThemeTokens>(egui::Id::new(THEME_TOKENS_CTX_ID))).unwrap_or_default()
}

#[derive(Debug, Clone, Copy)]
pub struct AdaptivePalette {
    pub accent: Color32, pub accent_soft: Color32, pub button_fill: Color32,
    pub bg_top: Color32, pub bg_bottom: Color32, pub card_fill: Color32, pub card_stroke: Color32,
    pub vinyl_primary: [f32; 3], pub vinyl_secondary: [f32; 3], pub vinyl_highlight: [f32; 3],
}

impl AdaptivePalette {
    pub fn monochrome() -> Self { Self { accent: Color32::WHITE, accent_soft: Color32::from_gray(205), button_fill: Color32::from_rgba_unmultiplied(30, 32, 38, 190), bg_top: Color32::from_rgb(18, 20, 26), bg_bottom: Color32::from_rgb(6, 7, 10), card_fill: Color32::from_rgba_unmultiplied(22, 24, 30, 220), card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 26), vinyl_primary: [0.55, 0.55, 0.57], vinyl_secondary: [0.30, 0.30, 0.32], vinyl_highlight: [0.92, 0.92, 0.94] } }
    pub fn light_paper() -> Self { let t = UiThemeTokens::for_mode(ThemeMode::Light, &Self::cyan_ocean(), false); Self { accent: t.accent, accent_soft: t.accent_soft, button_fill: t.control_fill, bg_top: t.canvas, bg_bottom: Color32::from_rgb(236, 239, 245), card_fill: t.surface_card, card_stroke: t.border, vinyl_primary: [0.58, 0.66, 0.80], vinyl_secondary: [0.30, 0.38, 0.55], vinyl_highlight: [0.92, 0.95, 1.0] } }
    pub fn tidal_black() -> Self { let t = UiThemeTokens::for_mode(ThemeMode::Dark, &Self::cyan_ocean(), false); Self { accent: t.accent, accent_soft: t.accent_soft, button_fill: t.control_fill, bg_top: Color32::from_rgb(10, 10, 12), bg_bottom: Color32::from_rgb(0, 0, 0), card_fill: t.surface_card, card_stroke: t.border, vinyl_primary: [0.20, 0.20, 0.22], vinyl_secondary: [0.55, 0.55, 0.60], vinyl_highlight: [0.90, 0.90, 0.92] } }
    pub fn cyan_ocean() -> Self { Self { accent: Color32::from_rgb(94, 231, 255), accent_soft: Color32::from_rgb(110, 178, 214), button_fill: Color32::from_rgba_unmultiplied(30, 52, 76, 175), bg_top: Color32::from_rgb(14, 24, 40), bg_bottom: Color32::from_rgb(7, 11, 20), card_fill: Color32::from_rgba_unmultiplied(20, 28, 44, 220), card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 24), vinyl_primary: [0.16, 0.45, 0.58], vinyl_secondary: [0.76, 0.20, 0.25], vinyl_highlight: [0.85, 0.91, 0.94] } }
    pub fn royal_violet() -> Self { Self { accent: Color32::from_rgb(194, 186, 245), accent_soft: Color32::from_rgb(154, 146, 204), button_fill: Color32::from_rgba_unmultiplied(92, 82, 146, 175), bg_top: Color32::from_rgb(56, 42, 118), bg_bottom: Color32::from_rgb(14, 13, 24), card_fill: Color32::from_rgba_unmultiplied(34, 32, 48, 228), card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 24), vinyl_primary: [0.35, 0.24, 0.72], vinyl_secondary: [0.78, 0.40, 0.76], vinyl_highlight: [0.92, 0.90, 0.98] } }
    pub fn bitxact_studio() -> Self { Self { accent: Color32::from_rgb(104, 152, 245), accent_soft: Color32::from_rgb(164, 172, 188), button_fill: Color32::from_rgba_unmultiplied(54, 56, 62, 190), bg_top: Color32::from_rgb(38, 36, 36), bg_bottom: Color32::from_rgb(16, 16, 18), card_fill: Color32::from_rgba_unmultiplied(34, 34, 38, 232), card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 22), vinyl_primary: [0.88, 0.62, 0.64], vinyl_secondary: [0.22, 0.26, 0.34], vinyl_highlight: [0.95, 0.93, 0.92] } }
    pub fn from_rgb_pixels(rgb: &[u8]) -> Self {
        if rgb.len() < 3 { return Self::cyan_ocean(); }
        let (mut r_sum, mut g_sum, mut b_sum, mut count) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
        let mut best_sat = -1.0_f32;
        let mut dom = [0.32_f32, 0.72, 0.92];
        for chunk in rgb.chunks_exact(3).step_by(7) {
            let (r, g, b) = (chunk[0] as f32 / 255.0, chunk[1] as f32 / 255.0, chunk[2] as f32 / 255.0);
            r_sum += r as f64; g_sum += g as f64; b_sum += b as f64; count += 1.0;
            let max_c = r.max(g).max(b); let min_c = r.min(g).min(b);
            let sat = if max_c > 0.01 { (max_c - min_c) / max_c } else { 0.0 };
            let lum = 0.299 * r + 0.587 * g + 0.114 * b;
            let score = sat * (1.0 - (lum - 0.55).abs());
            if score > best_sat { best_sat = score; dom = [r, g, b]; }
        }
        let avg = [(r_sum / count.max(1.0)) as f32, (g_sum / count.max(1.0)) as f32, (b_sum / count.max(1.0)) as f32];
        let lift = |v: f32, min_v: f32| ((v * 0.85 + 0.15).max(min_v).min(1.0) * 255.0) as u8;
        let dark = |v: f32, scale: f32| ((v * scale).clamp(0.04, 0.24) * 255.0) as u8;
        Self { accent: Color32::from_rgb(lift(dom[0], 0.35), lift(dom[1], 0.35), lift(dom[2], 0.35)), accent_soft: Color32::from_rgb(lift(dom[0] * 0.8, 0.30), lift(dom[1] * 0.8, 0.30), lift(dom[2] * 0.8, 0.30)), button_fill: Color32::from_rgba_unmultiplied(dark(dom[0], 1.1).saturating_add(24), dark(dom[1], 1.1).saturating_add(24), dark(dom[2], 1.1).saturating_add(24), 178), bg_top: Color32::from_rgb(dark(avg[0], 0.35), dark(avg[1], 0.35), dark(avg[2], 0.35)), bg_bottom: Color32::from_rgb(13, 15, 19), card_fill: Color32::from_rgba_unmultiplied(32, 34, 38, 232), card_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 22), vinyl_primary: dom, vinyl_secondary: [avg[0] * 0.55, avg[1] * 0.55, avg[2] * 0.55], vinyl_highlight: [(dom[0] * 0.6 + 0.4).min(1.0), (dom[1] * 0.6 + 0.4).min(1.0), (dom[2] * 0.6 + 0.4).min(1.0)] }
    }
}

pub fn install_multiscript_fonts(ctx: &egui::Context) {
    const CANDIDATES: &[(&str, &str, u32)] = &[("ReChord Tahoma", "tahoma.ttf", 0), ("ReChord Malgun Gothic", "malgun.ttf", 0), ("ReChord Microsoft YaHei", "msyh.ttc", 0), ("ReChord Nirmala UI", "Nirmala.ttf", 0), ("ReChord Segoe UI Symbol", "seguisym.ttf", 0)];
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

pub fn apply_rechord_theme(ctx: &egui::Context, light: bool) {
    let mode = if light { ThemeMode::Light } else { ThemeMode::System };
    let tokens = UiThemeTokens::for_mode(mode, &AdaptivePalette::cyan_ocean(), false);
    apply_theme_tokens(ctx, &tokens);
}

pub fn apply_theme_tokens(ctx: &egui::Context, tokens: &UiThemeTokens) {
    install_theme_tokens(ctx, *tokens);
    let mut style = Style::default();
    let mut visuals = if tokens.is_light { Visuals::light() } else { Visuals::dark() };
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = tokens.surface_modal;
    visuals.window_corner_radius = CornerRadius::same(20);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, tokens.border);
    visuals.extreme_bg_color = tokens.canvas;
    visuals.faint_bg_color = tokens.surface_card_hover;
    visuals.widgets.noninteractive.bg_fill = tokens.surface_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, tokens.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    visuals.widgets.inactive.bg_fill = tokens.control_fill;
    visuals.widgets.inactive.weak_bg_fill = tokens.control_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, tokens.border);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(12);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text_secondary);
    visuals.widgets.hovered.bg_fill = tokens.control_hover;
    visuals.widgets.hovered.weak_bg_fill = tokens.control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, tokens.border_hover);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(12);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    visuals.widgets.active.bg_fill = tokens.accent;
    visuals.widgets.active.weak_bg_fill = tokens.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, tokens.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(12);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, tokens.accent_ink);
    visuals.selection.bg_fill = tokens.accent.gamma_multiply(0.28);
    visuals.selection.stroke = Stroke::new(1.0, tokens.accent);
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [(TextStyle::Heading, FontId::new(24.0, FontFamily::Proportional)), (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)), (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)), (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)), (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional))].into();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    ctx.set_style(style);
}

pub fn paint_app_backdrop(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, egui::CornerRadius::ZERO, theme_tokens(painter.ctx()).canvas);
}

pub fn paint_tidal_matte_backdrop(painter: &egui::Painter, rect: egui::Rect, palette: &AdaptivePalette, subtle_track_aura: bool) {
    let tokens = theme_tokens(painter.ctx());
    painter.rect_filled(rect, egui::CornerRadius::ZERO, tokens.canvas);
    if subtle_track_aura && !tokens.is_light {
        let ac = tokens.accent;
        let aura = Color32::from_rgba_unmultiplied(ac.r(), ac.g(), ac.b(), 20);
        let center = egui::Pos2::new(rect.center().x, rect.top() + rect.height() * 0.42);
        let (rx, ry) = (rect.width() * 0.46, rect.height() * 0.46);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, aura);
        let steps = 28usize;
        for i in 0..=steps {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(egui::Pos2::new((center.x + a.cos() * rx).clamp(rect.left(), rect.right()), (center.y + a.sin() * ry).clamp(rect.top(), rect.bottom())), Color32::TRANSPARENT);
        }
        for i in 0..steps { mesh.add_triangle(0, 1 + i as u32, 2 + i as u32); }
        painter.add(egui::Shape::mesh(mesh));
    }
    let _ = palette;
}

pub fn apply_control_style(ui: &mut egui::Ui) {
    let tokens = theme_tokens(ui.ctx());
    ui.spacing_mut().button_padding = egui::Vec2::new(9.0, 3.0);
    ui.spacing_mut().interact_size.y = 24.0;
    let w = &mut ui.style_mut().visuals.widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] { state.corner_radius = egui::CornerRadius::same(8); }
    w.inactive.bg_fill = tokens.control_fill; w.inactive.weak_bg_fill = tokens.control_fill; w.inactive.bg_stroke = Stroke::new(1.0, tokens.border); w.inactive.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    w.hovered.bg_fill = tokens.control_hover; w.hovered.weak_bg_fill = tokens.control_hover; w.hovered.bg_stroke = Stroke::new(1.0, tokens.border_hover); w.hovered.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    w.active.bg_fill = tokens.accent; w.active.weak_bg_fill = tokens.accent; w.active.bg_stroke = Stroke::new(1.0, tokens.accent); w.active.fg_stroke = Stroke::new(1.0, tokens.accent_ink);
}

pub fn paint_glass_backdrop(painter: &egui::Painter, rect: egui::Rect, palette: &AdaptivePalette) {
    paint_vertical_backdrop(painter, rect, palette.bg_top, palette.bg_bottom);
    let blob = |center: egui::Pos2, radius: f32, color: Color32| {
        let mut mesh = egui::Mesh::default(); mesh.colored_vertex(center, color); let n = 48usize;
        for i in 0..=n { let a = i as f32 / n as f32 * std::f32::consts::TAU; mesh.colored_vertex(center + egui::vec2(a.cos() * radius, a.sin() * radius * 0.72), Color32::TRANSPARENT); }
        for i in 0..n { mesh.add_triangle(0, 1 + i as u32, 2 + i as u32); }
        painter.add(egui::Shape::mesh(mesh));
    };
    let (w, h) = (rect.width(), rect.height()); let a = palette.accent;
    blob(egui::Pos2::new(rect.left() + w * 0.18, rect.top() + h * 0.18), w * 0.52, a.gamma_multiply(0.20));
    blob(egui::Pos2::new(rect.right() - w * 0.08, rect.top() + h * 0.08), w * 0.46, Color32::from_rgba_unmultiplied(124, 92, 255, 44));
    blob(egui::Pos2::new(rect.right() - w * 0.04, rect.bottom() - h * 0.06), w * 0.48, Color32::from_rgba_unmultiplied(38, 208, 255, 38));
}

pub fn paint_vertical_backdrop(painter: &egui::Painter, rect: egui::Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default(); let tl = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top); mesh.colored_vertex(rect.right_top(), top); mesh.colored_vertex(rect.right_bottom(), bottom); mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(tl, tl + 1, tl + 2); mesh.add_triangle(tl, tl + 2, tl + 3);
    painter.add(egui::Shape::mesh(mesh));
}

pub fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn paint_r_logo(painter: &egui::Painter, center: egui::Pos2, radius: f32, palette: &AdaptivePalette) {
    let tokens = theme_tokens(painter.ctx());
    painter.circle_filled(center, radius, tokens.surface_modal);
    painter.circle_stroke(center, radius, Stroke::new(1.5, palette.accent.gamma_multiply(0.85)));
    painter.circle_stroke(center, radius * 0.80, Stroke::new(1.0, tokens.border));
    painter.text(center, egui::Align2::CENTER_CENTER, "R", egui::FontId::proportional(radius * 1.15), tokens.text_primary);
}

pub fn paint_rechord_logo(painter: &egui::Painter, center: egui::Pos2, radius: f32) {
    let tokens = theme_tokens(painter.ctx());
    painter.circle_filled(center, radius, tokens.surface_modal);
    painter.circle_stroke(center, radius, Stroke::new(1.5, tokens.border_hover));
    painter.circle_stroke(center, radius * 0.62, Stroke::new(1.0, tokens.border));
    let cols = [Color32::from_rgb(168, 85, 247), Color32::from_rgb(236, 72, 153), Color32::from_rgb(239, 68, 68)];
    let hs = [0.58_f32, 0.88, 0.70];
    for (i, (col, h)) in cols.iter().zip(hs.iter()).enumerate() {
        let x = center.x + (i as f32 - 1.0) * radius * 0.42;
        painter.rect_filled(egui::Rect::from_center_size(egui::Pos2::new(x, center.y), egui::Vec2::new(radius * 0.20, radius * *h)), egui::CornerRadius::same(1), *col);
    }
}

pub fn theme_tokens_current_or_default(painter: &egui::Painter) -> UiThemeTokens { theme_tokens(painter.ctx()) }
