//! Faithful 1:1 port of ReChord v1.18's Player Faces (Vinyl, Tape Reel, Speaker),
//! Photorealistic rendering, 3 live-preview Appearance modals, and 8-button vertical
//! Liquid Glass Now Playing side rail — renderer-agnostic (works identically on both
//! OpenGL and wgpu in BitChord 4.0.0 / `egui 0.37`).

use std::f32::consts::TAU;

use egui::{
    Align2, Color32, ColorImage, CornerRadius, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2,
};

use crate::model::Track;
use crate::rechord_phase1::PlaybackFace;
use crate::theme::{self, icon};

use super::{Action, App, NpTab, pages, rechord_ui, widgets};

const TONEARM_PNG: &[u8] = include_bytes!("../../assets/quality/tonearm_flat.png");
const FLANGES_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");
const SPEAKER_PAPER_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_paper.png");
const SPEAKER_WOVEN_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_woven.png");
const SPEAKER_ALU_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_aluminum.png");

/// Exact v1.18 16 vinyl / reel flange finish labels (`vinyl_renderer.rs`).
pub const VINYL_FINISH_LABELS: [&str; 16] = [
    "Plain",
    "Translucent",
    "Smoked",
    "Marbled",
    "Swirl",
    "Galaxy",
    "Splatter",
    "Split",
    "Color-in-color",
    "Shimmer",
    "Metallic",
    "Glitter",
    "Picture disc",
    "Pinwheel",
    "Tri-Color",
    "Gold Record",
];

pub const SPEAKER_FINISH_LABELS: [&str; 3] = ["Paper", "Woven", "Brushed aluminum"];

pub const COLOR_SWATCHES: [[u8; 3]; 8] = [
    [244, 184, 218],
    [122, 134, 180],
    [52, 62, 84],
    [132, 92, 108],
    [126, 72, 88],
    [108, 128, 108],
    [74, 72, 68],
    [164, 162, 166],
];

// Exact v1.18 tonearm kinematics (`src/ui/vinyl_renderer.rs`)
const PIVOT_OFFSET_X: f32 = 0.96;
const PIVOT_OFFSET_Y: f32 = -0.82;
const ARM_ELBOW_U: f32 = 1.06;
const ARM_COLLAR_U: f32 = 1.22;
const ARM_COLLAR_V: f32 = 0.075;
const ARM_TIP_U: f32 = 1.38;
const ARM_TIP_V: f32 = 0.140;
const STYLUS_CANTILEVER: f32 = 0.030;
const TONEARM_PARK_DEG: f32 = 83.0;
const TONEARM_OUTER_DEG: f32 = 90.5;
const TONEARM_INNER_DEG: f32 = 116.31;

// Exact v1.18 cassette asset dimensions (`src/ui/now_playing_layout.rs`)
const CASSETTE_SRC_W: f32 = 2720.0;
const CASSETTE_SRC_H: f32 = 1530.0;

fn hash2(x: f32, y: f32) -> f32 {
    let n = (x * 127.1 + y * 311.7).sin() * 43_758.547;
    n - n.floor()
}

fn value_noise(x: f32, y: f32) -> f32 {
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1.0, iy);
    let c = hash2(ix, iy + 1.0);
    let d = hash2(ix + 1.0, iy + 1.0);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

fn fbm(x: f32, y: f32) -> f32 {
    let mut v = 0.0;
    let mut amp = 0.5;
    let mut fx = x;
    let mut fy = y;
    for _ in 0..4 {
        v += amp * value_noise(fx, fy);
        fx = fx * 2.03 + 11.7;
        fy = fy * 2.03 + 7.3;
        amp *= 0.5;
    }
    v
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn rgb_u8_to_f32(c: [u8; 3]) -> [f32; 3] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}

fn complementary_rgb(c: [f32; 3]) -> [f32; 3] {
    // Warm rose/coral complement matching v1.18 swatch previews
    [
        (1.0 - c[0] * 0.55 + 0.35).clamp(0.18, 0.96),
        (c[1] * 0.62 + 0.22).clamp(0.18, 0.92),
        (c[2] * 0.65 + 0.28).clamp(0.18, 0.96),
    ]
}

fn third_rgb(c: [f32; 3]) -> [f32; 3] {
    [
        (c[2] * 0.85 + 0.12).clamp(0.15, 0.95),
        (c[0] * 0.85 + 0.15).clamp(0.15, 0.95),
        (c[1] * 0.85 + 0.12).clamp(0.15, 0.95),
    ]
}

/// Resolves the primary vinyl/flange base color for `(color_mode, accent, custom_rgb)`.
pub fn resolve_vinyl_base_rgb(color_mode: usize, accent: Color32, custom: [u8; 3]) -> [u8; 3] {
    match color_mode {
        0 => [26, 28, 34],
        1 => {
            // Brightened/desaturated slightly like v1.18's adaptive album-art vinyl pressing
            let r = ((accent.r() as f32 * 0.78) + 38.0).clamp(42.0, 235.0) as u8;
            let g = ((accent.g() as f32 * 0.78) + 46.0).clamp(48.0, 235.0) as u8;
            let b = ((accent.b() as f32 * 0.82) + 56.0).clamp(58.0, 242.0) as u8;
            [r, g, b]
        }
        _ => custom,
    }
}

/// Resolves speaker cone tint for `(color_mode, accent, custom_rgb)`.
pub fn resolve_speaker_base_rgb(color_mode: usize, accent: Color32, custom: [u8; 3]) -> [u8; 3] {
    match color_mode {
        0 => [74, 78, 86],
        1 => [
            ((accent.r() as f32 * 0.72) + 44.0).clamp(48.0, 224.0) as u8,
            ((accent.g() as f32 * 0.72) + 52.0).clamp(54.0, 228.0) as u8,
            ((accent.b() as f32 * 0.78) + 60.0).clamp(64.0, 236.0) as u8,
        ],
        _ => custom,
    }
}

/// Generates & caches a crisp procedural RGBA vinyl / flange texture for any of the 16 finishes.
pub fn vinyl_finish_texture(
    ctx: &egui::Context,
    finish_idx: usize,
    base_rgb: [u8; 3],
    dim: usize,
    for_flange: bool,
) -> TextureHandle {
    let fin = finish_idx % 16;
    // Quantize color to 4-step buckets so live accent fades don't thrash texture uploads
    let q = [base_rgb[0] & 0xFC, base_rgb[1] & 0xFC, base_rgb[2] & 0xFC];
    let key = egui::Id::new(("rechord-vinyl-tex-v2", fin, q, dim, for_flange));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }

    let c1 = rgb_u8_to_f32(q);
    let c2 = complementary_rgb(c1);
    let c3 = third_rgb(c1);
    let mut pixels = vec![0u8; dim * dim * 4];
    let inv = 2.0 / (dim as f32);

    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r > 1.0 {
                continue;
            }
            let edge_aa = ((1.0 - r) * (dim as f32 * 0.45)).clamp(0.0, 1.0);
            let ang = ny.atan2(nx); // -PI..PI

            let mut col = c1;
            let mut alpha = 1.0f32;

            match fin {
                0 => {
                    // Plain
                    col = c1;
                }
                1 => {
                    // Translucent
                    let glow = 0.85 + 0.25 * (1.0 - r);
                    col = [c1[0] * glow, c1[1] * glow, c1[2] * glow];
                    alpha = if r > 0.34 { 0.74 + 0.14 * (1.0 - r) } else { 0.92 };
                }
                2 => {
                    // Smoked
                    let n = fbm(nx * 3.1 + 1.4, ny * 3.1 + 2.7);
                    let wisp = ((n - 0.36) * 2.4).clamp(0.0, 1.0);
                    let dark = [c1[0] * 0.28, c1[1] * 0.30, c1[2] * 0.34];
                    col = lerp3(dark, c2, wisp);
                }
                3 => {
                    // Marbled
                    let warp = fbm(nx * 4.5, ny * 4.5);
                    let vein = ((nx * 4.0 + ny * 3.0 + warp * 4.2).sin() * 0.5 + 0.5).powf(2.6);
                    let speck = if hash2((px as f32 * 0.5).floor(), (py as f32 * 0.5).floor()) > 0.975 { 0.85 } else { 0.0 };
                    col = lerp3(c1, [0.92, 0.96, 1.0], (vein * 0.45 + speck).clamp(0.0, 1.0));
                }
                4 => {
                    // Swirl
                    let sw = ((ang * 3.0 + r * 9.5).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    let band = smoothstep(0.32, 0.68, sw);
                    col = lerp3(c1, c2, band);
                }
                5 => {
                    // Galaxy
                    let neb = fbm(nx * 3.5 + ang * 0.4, ny * 3.5 - r * 1.2);
                    let deep = [c1[0] * 0.22 + 0.06, c1[1] * 0.24 + 0.08, c1[2] * 0.42 + 0.18];
                    let bright = [c2[0] * 0.85 + 0.15, c2[1] * 0.65 + 0.25, 0.98];
                    col = lerp3(deep, bright, smoothstep(0.36, 0.74, neb));
                    let star = hash2((px as f32 * 0.7).floor(), (py as f32 * 0.7).floor());
                    if star > 0.988 {
                        col = [1.0, 1.0, 1.0];
                    }
                }
                6 => {
                    // Splatter
                    let ray = hash2(((ang + std::f32::consts::PI) * 14.0).floor(), (r * 6.0).floor());
                    let streak = ((ang * 19.0 + fbm(nx * 5.0, ny * 5.0) * 3.0).sin() * 0.5 + 0.5).powf(5.0);
                    let dot = if ray > 0.84 && r > 0.30 { 0.72 } else { 0.0 };
                    col = lerp3(c1, [0.95, 0.98, 1.0], (streak * 0.65 + dot).clamp(0.0, 1.0));
                }
                7 => {
                    // Split
                    let s = smoothstep(-0.02, 0.02, nx * 0.85 + ny * 0.52);
                    col = lerp3(c1, c2, s);
                }
                8 => {
                    // Color-in-color
                    let ring = smoothstep(0.56, 0.60, r);
                    col = lerp3(c2, c1, ring);
                }
                9 => {
                    // Shimmer
                    let wave = ((ang * 4.0 + r * 18.0).sin() * 0.5 + 0.5) * 0.45;
                    let iri = [
                        (0.5 + 0.5 * (ang * 2.0 + r * 6.0).sin()),
                        (0.5 + 0.5 * (ang * 2.0 + r * 6.0 + 2.1).sin()),
                        (0.5 + 0.5 * (ang * 2.0 + r * 6.0 + 4.2).sin()),
                    ];
                    col = lerp3(c1, iri, wave);
                }
                10 => {
                    // Metallic
                    let lobe = (ang * 2.0 - 0.7).cos().abs().powf(2.2);
                    let base = lerp3([c1[0] * 0.55, c1[1] * 0.58, c1[2] * 0.62], [0.92, 0.95, 0.99], lobe * 0.78);
                    col = base;
                }
                11 => {
                    // Glitter
                    let g1 = hash2((px as f32 * 0.65).floor(), (py as f32 * 0.65).floor());
                    let g2 = hash2((px as f32 * 0.65).floor() + 31.0, (py as f32 * 0.65).floor() + 17.0);
                    if g1 > 0.955 {
                        col = lerp3([0.96, 0.97, 1.0], c2, g2);
                    } else {
                        col = [c1[0] * 0.86, c1[1] * 0.86, c1[2] * 0.88];
                    }
                }
                12 => {
                    // Picture disc (anisotropic brushed metallic platter base under art)
                    let lobe = (ang * 2.0 - 0.6).cos().abs().powf(1.8);
                    col = lerp3(
                        [c1[0] * 0.74, c1[1] * 0.80, c1[2] * 0.86],
                        [0.88, 0.94, 0.98],
                        lobe * 0.55,
                    );
                }
                13 => {
                    // Pinwheel (8 alternating blades)
                    let blade = ((ang * 4.0 + r * 2.2).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    col = lerp3(c1, c2, smoothstep(0.42, 0.58, blade));
                }
                14 => {
                    // Tri-Color (3 clean 120-degree sectors)
                    let a = (ang + std::f32::consts::PI) / TAU;
                    col = if a < 1.0 / 3.0 {
                        c1
                    } else if a < 2.0 / 3.0 {
                        c2
                    } else {
                        c3
                    };
                }
                _ => {
                    // Gold Record (15)
                    let lobe = (ang * 2.0 - 0.5).cos().abs().powf(1.9);
                    col = lerp3([0.64, 0.48, 0.14], [1.0, 0.91, 0.54], lobe * 0.82);
                }
            }

            // Realistic concentric micro-grooves + anisotropic radial highlight (matches v1.18 screenshots!)
            let aniso = (ang * 2.0 - 0.85).cos().abs().powf(3.2) * 0.24;
            let groove_freq = if for_flange { 44.0 } else { 72.0 };
            let groove = if r > 0.34 && r < 0.97 {
                ((r * groove_freq * TAU).sin() * 0.045) + ((r * 14.0 * TAU).sin() * 0.018)
            } else {
                0.0
            };
            // Subtle darker lead-out ring around center label & outer lip bevel
            let label_rim = if !for_flange && (r - 0.36).abs() < 0.012 { -0.18 } else { 0.0 };
            let outer_bevel = if r > 0.955 { (r - 0.955) * 3.5 } else { 0.0 };

            for ch in &mut col {
                *ch = (*ch + aniso + groove + label_rim + outer_bevel).clamp(0.0, 1.0);
            }

            let i = (py * dim + px) * 4;
            pixels[i] = (col[0] * 255.0) as u8;
            pixels[i + 1] = (col[1] * 255.0) as u8;
            pixels[i + 2] = (col[2] * 255.0) as u8;
            pixels[i + 3] = (alpha * edge_aa * 255.0) as u8;
        }
    }

    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tex = ctx.load_texture(format!("rechord_vinyl_{fin}_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

/// Generates & caches a crisp procedural speaker woofer texture (Paper / Woven / Brushed aluminum)
/// with 6 Phillips mounting screws, rubber surround roll, radial cone texture, and shaded dome cap.
pub fn speaker_cone_texture(
    ctx: &egui::Context,
    finish_idx: usize,
    base_rgb: [u8; 3],
    dim: usize,
) -> TextureHandle {
    let fin = finish_idx % 3;
    let q = [base_rgb[0] & 0xFC, base_rgb[1] & 0xFC, base_rgb[2] & 0xFC];
    let key = egui::Id::new(("rechord-speaker-tex-v2", fin, q, dim));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }

    let tint = rgb_u8_to_f32(q);
    let mut pixels = vec![0u8; dim * dim * 4];
    let inv = 2.0 / (dim as f32);

    // 6 mounting screw positions around outer flange
    let mut screws = [(0.0f32, 0.0f32); 6];
    for (k, sc) in screws.iter_mut().enumerate() {
        let a = (k as f32) * (TAU / 6.0) + std::f32::consts::FRAC_PI_6;
        *sc = (a.cos() * 0.925, a.sin() * 0.925);
    }

    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r > 1.0 {
                continue;
            }
            let edge_aa = ((1.0 - r) * (dim as f32 * 0.45)).clamp(0.0, 1.0);
            let ang = ny.atan2(nx);
            let light = (1.0 - ((nx + 0.25).powi(2) + (ny + 0.35).powi(2)).sqrt() * 0.42).clamp(0.25, 1.15);

            let col: [f32; 3] = if r > 0.855 {
                // Outer matte-black aluminum basket flange + 6 silver Phillips screws
                let rim_spec = (1.0 - ((r - 0.93).abs() / 0.08)).clamp(0.0, 1.0) * 0.08;
                let mut c = [0.06 + rim_spec, 0.065 + rim_spec, 0.075 + rim_spec];
                for &(sx, sy) in &screws {
                    let dx = nx - sx;
                    let dy = ny - sy;
                    let sd = (dx * dx + dy * dy).sqrt();
                    if sd < 0.036 {
                        let s_lit = (0.72 - sd * 8.0).clamp(0.18, 0.86);
                        let cross = dx.abs() < 0.007 || dy.abs() < 0.007;
                        let v = if cross && sd < 0.022 { 0.14 } else { s_lit };
                        c = [v, v * 1.02, v * 1.05];
                    }
                }
                c
            } else if r > 0.72 {
                // Half-roll rubber surround
                let u = (r - 0.72) / 0.135; // 0..1 across roll
                let arch = (u * std::f32::consts::PI).sin();
                let spec = arch.powf(3.0) * (0.20 + 0.14 * (-ny).max(0.0));
                let v = 0.055 + spec;
                [v, v * 1.02, v * 1.06]
            } else if r > 0.30 {
                // Woofer cone (Paper / Woven / Brushed aluminum)
                let depth = (r - 0.30) / 0.42; // 0 near cap, 1 near surround
                let cone_shade = (0.52 + 0.48 * depth) * light;
                let ribs = ((r * 34.0 * TAU).sin() * 0.035) + ((r * 7.0 * TAU).sin() * 0.012);
                match fin {
                    0 => {
                        // Paper: subtle organic fibrous paper grain + radial ripples
                        let grain = (fbm(nx * 14.0, ny * 14.0) - 0.5) * 0.14;
                        let s = (cone_shade + ribs + grain).clamp(0.12, 1.15);
                        [tint[0] * s, tint[1] * s, tint[2] * s]
                    }
                    1 => {
                        // Woven Kevlar/carbon cross-hatch weave
                        let w1 = ((nx * 24.0).sin() * (ny * 24.0).cos()).abs();
                        let w2 = (((nx + ny) * 18.0).sin() * ((nx - ny) * 18.0).cos()).abs();
                        let weave = (w1 * 0.55 + w2 * 0.45 - 0.35) * 0.28;
                        let s = (cone_shade + ribs * 0.5 + weave).clamp(0.10, 1.18);
                        [tint[0] * s, tint[1] * s, tint[2] * s]
                    }
                    _ => {
                        // Brushed aluminum: strong anisotropic radial brushed sheen
                        let lobe = (ang * 2.0 - 0.78).cos().abs().powf(2.0);
                        let brush = ((r * 64.0 * TAU).sin() * 0.03) + lobe * 0.42;
                        let s = (cone_shade * 0.86 + brush).clamp(0.16, 1.25);
                        [
                            (tint[0] * 0.78 + 0.22) * s,
                            (tint[1] * 0.80 + 0.22) * s,
                            (tint[2] * 0.84 + 0.24) * s,
                        ]
                    }
                }
            } else {
                // Shaded matte dome dust cap
                let cap_r = r / 0.30;
                let dome = (1.0 - cap_r * cap_r).max(0.0).sqrt();
                let hl = ((1.0 - ((nx + 0.08).powi(2) + (ny + 0.10).powi(2)).sqrt() * 3.8).clamp(0.0, 1.0)).powf(2.5) * 0.22;
                let rim_ao = smoothstep(0.86, 1.0, cap_r) * 0.05;
                let v = (0.065 + dome * 0.10 + hl - rim_ao).clamp(0.03, 0.38);
                [v, v * 1.02, v * 1.06]
            };

            let i = (py * dim + px) * 4;
            pixels[i] = (col[0].clamp(0.0, 1.0) * 255.0) as u8;
            pixels[i + 1] = (col[1].clamp(0.0, 1.0) * 255.0) as u8;
            pixels[i + 2] = (col[2].clamp(0.0, 1.0) * 255.0) as u8;
            pixels[i + 3] = (edge_aa * 255.0) as u8;
        }
    }

    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tex = ctx.load_texture(format!("rechord_spk_{fin}_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn paint_rotated_quad(painter: &egui::Painter, tex_id: TextureId, center: Pos2, radius: f32, angle: f32, tint: Color32) {
    let (s, c) = angle.sin_cos();
    let rot = |dx: f32, dy: f32| pos2(center.x + dx * c - dy * s, center.y + dx * s + dy * c);
    let mut mesh = Mesh::with_texture(tex_id);
    for (dx, dy, u, v) in [
        (-radius, -radius, 0.0, 0.0),
        (radius, -radius, 1.0, 0.0),
        (radius, radius, 1.0, 1.0),
        (-radius, radius, 0.0, 1.0),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: rot(dx, dy),
            uv: pos2(u, v),
            color: tint,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

fn stylus_disc_coords_normalized(angle_deg: f32) -> (f32, f32) {
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let tip_u = ARM_TIP_U;
    let tip_v = ARM_TIP_V;
    let col_u = ARM_COLLAR_U;
    let col_v = ARM_COLLAR_V;
    let du = tip_u - col_u;
    let dv = tip_v - col_v;
    let len = (du * du + dv * dv).sqrt().max(1e-5);
    let sty_u = tip_u + (du / len) * STYLUS_CANTILEVER;
    let sty_v = tip_v + (dv / len) * STYLUS_CANTILEVER;
    let wx = PIVOT_OFFSET_X + sty_u * cos_t - sty_v * sin_t;
    let wy = PIVOT_OFFSET_Y + sty_u * sin_t + sty_v * cos_t;
    (wx, wy)
}

/// Paints exact v1.18 turntable tonearm (photorealistic `tonearm_flat.png` rotated at native 2048×1152
/// aspect ratio, OR stylized brushed-aluminum curved tonearm with counterweight and headshell).
pub fn paint_tonearm(
    painter: &egui::Painter,
    ctx: &egui::Context,
    disc_center: Pos2,
    disc_radius: f32,
    angle_deg: f32,
    photorealistic: bool,
) {
    let r = disc_radius;
    let pivot = pos2(disc_center.x + PIVOT_OFFSET_X * r, disc_center.y + PIVOT_OFFSET_Y * r);

    if photorealistic
        && let Some(tex) = rechord_ui::embedded_tex(ctx, "tonearm_flat", TONEARM_PNG)
    {
        let (wx, wy) = stylus_disc_coords_normalized(angle_deg);
        let stylus = pos2(disc_center.x + wx * r, disc_center.y + wy * r);
        const IMG_W: f32 = 2048.0;
        const IMG_H: f32 = 1152.0;
        let pivot_img = pos2(1349.0 * (IMG_W / CASSETTE_SRC_W), 320.0 * (IMG_H / CASSETTE_SRC_H));
        let stylus_img = pos2(1203.0 * (IMG_W / CASSETTE_SRC_W), 1447.0 * (IMG_H / CASSETTE_SRC_H));
        let img_v = stylus_img - pivot_img;
        let world_v = stylus - pivot;
        let scale = world_v.length() / img_v.length().max(1.0);
        let rot = world_v.angle() - img_v.angle();
        let (sin_r, cos_r) = rot.sin_cos();
        let map = |x: f32, y: f32| -> Pos2 {
            let d = vec2(x - pivot_img.x, y - pivot_img.y) * scale;
            pivot + vec2(d.x * cos_r - d.y * sin_r, d.x * sin_r + d.y * cos_r)
        };
        let mut mesh = Mesh::with_texture(tex.id());
        for (x, y, u, v) in [
            (0.0, 0.0, 0.0, 0.0),
            (IMG_W, 0.0, 1.0, 0.0),
            (IMG_W, IMG_H, 1.0, 1.0),
            (0.0, IMG_H, 0.0, 1.0),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: map(x, y),
                uv: pos2(u, v),
                color: Color32::WHITE,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
        return;
    }

    // Stylized v1.18 curved brushed-aluminum tonearm (`vinyl_renderer.rs::paint_rigid_tonearm`)
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let to_world = |u: f32, v: f32| pos2(pivot.x + u * cos_t - v * sin_t, pivot.y + u * sin_t + v * cos_t);

    let base_top = pivot + vec2(-0.02 * r, -0.04 * r);
    let base_bot = pivot + vec2(-0.08 * r, 0.16 * r);
    painter.line_segment([base_top, base_bot], Stroke::new(0.22 * r, Color32::from_rgb(28, 29, 34)));
    painter.circle_filled(pivot, 0.145 * r, Color32::from_rgb(218, 222, 228));
    painter.circle_stroke(pivot, 0.145 * r, Stroke::new(1.4, Color32::from_rgb(130, 134, 142)));
    painter.circle_filled(pivot, 0.045 * r, Color32::from_rgb(48, 50, 56));

    // Rear counterweight
    painter.line_segment([to_world(-0.05 * r, 0.0), to_world(-0.19 * r, 0.0)], Stroke::new(0.085 * r, Color32::from_rgb(188, 192, 200)));
    painter.line_segment([to_world(-0.15 * r, 0.0), to_world(-0.19 * r, 0.0)], Stroke::new(0.095 * r, Color32::from_rgb(235, 238, 242)));

    let elbow = to_world(ARM_ELBOW_U * r, 0.0);
    let collar = to_world(ARM_COLLAR_U * r, ARM_COLLAR_V * r);
    let tip = to_world(ARM_TIP_U * r, ARM_TIP_V * r);

    // Drop shadow
    let sh = vec2(3.0, 5.0);
    let tube_w = (0.034 * r).max(2.6);
    painter.line_segment([pivot + sh, elbow + sh], Stroke::new(tube_w, Color32::from_black_alpha(95)));
    painter.line_segment([elbow + sh, collar + sh], Stroke::new(tube_w * 0.94, Color32::from_black_alpha(95)));

    // Brushed aluminum arm tube + highlight
    painter.line_segment([pivot, elbow], Stroke::new(tube_w, Color32::from_rgb(214, 218, 225)));
    painter.line_segment([elbow, collar], Stroke::new(tube_w * 0.94, Color32::from_rgb(214, 218, 225)));
    painter.line_segment([to_world(0.08 * r, -0.008 * r), to_world(1.04 * r, -0.008 * r)], Stroke::new((tube_w * 0.30).max(1.0), Color32::from_rgb(248, 250, 255)));

    // Angled black headshell + dual silver screws + stylus tip
    let hs_dir = (tip - collar).normalized();
    let hs_perp = vec2(-hs_dir.y, hs_dir.x);
    let hw = 0.055 * r;
    let hs_pts = vec![
        collar + hs_perp * (hw * 0.80),
        collar - hs_perp * (hw * 0.80),
        tip - hs_perp * hw,
        tip + hs_perp * hw,
    ];
    painter.add(Shape::convex_polygon(hs_pts, Color32::from_rgb(24, 25, 29), Stroke::new(1.0, Color32::from_rgb(80, 84, 92))));
    let lift_a = collar + hs_dir * (0.05 * r) - hs_perp * (hw * 0.85);
    let lift_b = lift_a - hs_perp * (0.065 * r) + hs_dir * (0.04 * r);
    painter.line_segment([lift_a, lift_b], Stroke::new((0.012 * r).max(1.2), Color32::from_rgb(210, 214, 220)));
    let screw_mid = collar + hs_dir * ((tip - collar).length() * 0.45);
    for sign in [-1.0f32, 1.0] {
        painter.circle_filled(screw_mid + hs_perp * (hw * 0.38 * sign), (0.012 * r).max(1.2), Color32::from_rgb(220, 224, 232));
    }
    painter.circle_filled(tip + hs_dir * (STYLUS_CANTILEVER * r), (0.016 * r).max(1.5), Color32::from_rgb(235, 238, 244));
}

fn paint_reel_flange(
    painter: &egui::Painter,
    ctx: &egui::Context,
    center: Pos2,
    spool_r: f32,
    spin: f32,
    finish_idx: usize,
    base_rgb: [u8; 3],
    full_art: bool,
    brown_tape: bool,
    wound_01: f32,
) {
    let tape_col = if brown_tape {
        Color32::from_rgb(92, 54, 34)
    } else {
        Color32::from_rgb(20, 21, 26)
    };
    // Back chamber + live wound magnetic tape pack
    painter.circle_filled(center, spool_r, Color32::from_rgb(13, 14, 18));
    let flange_tex = vinyl_finish_texture(ctx, finish_idx, base_rgb, 256, true);
    paint_rotated_quad(painter, flange_tex.id(), center, spool_r, spin, Color32::WHITE);

    if !full_art {
        // 3 cutout windows showing the magnetic tape wound around the core (v1.18 Reel mode)
        let core_r = spool_r * 0.455;
        let rim_inner_r = spool_r * 0.935;
        let tape_r = spool_r * (0.455 + (0.905 - 0.455) * wound_01.clamp(0.0, 1.0));
        let gap_half = 0.46f32;
        for k in 0..3 {
            let gc = spin + k as f32 * (TAU / 3.0) + std::f32::consts::FRAC_PI_3;
            let steps = 10;
            // Empty chamber outside tape_r
            if tape_r < rim_inner_r - 0.5 {
                let mut pts = Vec::with_capacity((steps + 1) * 2);
                for s in 0..=steps {
                    let a = gc - gap_half + (2.0 * gap_half) * (s as f32 / steps as f32);
                    pts.push(center + vec2(a.cos(), a.sin()) * rim_inner_r);
                }
                for s in (0..=steps).rev() {
                    let a = gc - gap_half + (2.0 * gap_half) * (s as f32 / steps as f32);
                    pts.push(center + vec2(a.cos(), a.sin()) * tape_r);
                }
                painter.add(Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(10, 11, 15, 225), Stroke::NONE));
            }
            // Magnetic tape pack between core_r and tape_r
            if tape_r > core_r + 0.5 {
                let mut pts = Vec::with_capacity((steps + 1) * 2);
                for s in 0..=steps {
                    let a = gc - gap_half + (2.0 * gap_half) * (s as f32 / steps as f32);
                    pts.push(center + vec2(a.cos(), a.sin()) * tape_r);
                }
                for s in (0..=steps).rev() {
                    let a = gc - gap_half + (2.0 * gap_half) * (s as f32 / steps as f32);
                    pts.push(center + vec2(a.cos(), a.sin()) * core_r);
                }
                painter.add(Shape::convex_polygon(pts, tape_col, Stroke::new(0.8, Color32::from_white_alpha(20))));
            }
        }
    }

    // Metallic rim & 3-prong NAB hub
    painter.circle_stroke(center, spool_r, Stroke::new(1.6, Color32::from_white_alpha(95)));
    painter.circle_filled(center, spool_r * 0.145, Color32::from_rgb(200, 206, 216));
    painter.circle_filled(center, spool_r * 0.088, Color32::from_rgb(20, 22, 26));
    for k in 0..3 {
        let a = spin + k as f32 * (TAU / 3.0);
        let p0 = center + vec2(a.cos(), a.sin()) * (spool_r * 0.05);
        let p1 = center + vec2(a.cos(), a.sin()) * (spool_r * 0.14);
        painter.line_segment([p0, p1], Stroke::new((spool_r * 0.032).max(1.6), Color32::from_rgb(16, 18, 22)));
    }
}

/// Paints the active custom Now Playing face (`Vinyl`, `TapeReel`, `Speaker`) at full stage scale.
/// Returns `true` when painted, or `false` when `PlaybackFace::Poster` should draw BitChord's native cover.
#[allow(clippy::too_many_arguments)]
pub fn paint_now_playing_face(
    app: &mut App,
    ui: &mut Ui,
    stage: Rect,
    track: &Track,
    is_playing: bool,
    progress_01: f32,
    px: u32,
) -> bool {
    let face = app.rechord.active_face;
    if face == PlaybackFace::Poster {
        app.rechord.speaker_listening = None;
        return false;
    }

    let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
    let reduce = app.reduce_motion;
    if is_playing && !reduce {
        app.rechord.reel_angle = (app.rechord.reel_angle + dt as f64 * (6.0 / 60.0) * std::f64::consts::TAU) % std::f64::consts::TAU;
        ui.ctx().request_repaint();
    }

    // Smoothly sweep tonearm between parked (83 deg) and playing (90.5..116.31 deg)
    let target_deg = if is_playing {
        TONEARM_OUTER_DEG + (TONEARM_INNER_DEG - TONEARM_OUTER_DEG) * progress_01.clamp(0.0, 1.0)
    } else {
        TONEARM_PARK_DEG
    };
    let arm_rate = if reduce { 1.0 } else { (dt * 6.0).min(1.0) };
    app.rechord.vinyl_tonearm_deg += (target_deg - app.rechord.vinyl_tonearm_deg) * arm_rate;
    if (target_deg - app.rechord.vinyl_tonearm_deg).abs() > 0.05 {
        ui.ctx().request_repaint();
    }

    let angle = app.rechord.reel_angle as f32;
    let photo = app.rechord.face_config.enabled;
    let accent = app.accent_color();
    let p = ui.painter().clone();

    match face {
        PlaybackFace::Poster => return false,
        PlaybackFace::Vinyl => {
            app.rechord.speaker_listening = None;
            // Shift disc slightly left so the tonearm on the right has full clearance (v1.18 geometry)
            let radius = (stage.width() * 0.42).min(stage.height() * 0.46).max(80.0);
            let center = pos2(stage.center().x - radius * 0.14, stage.center().y);

            // Soft circular drop shadow beneath vinyl (zero square box!)
            p.circle_filled(center + vec2(4.0, 10.0), radius * 1.01, Color32::from_black_alpha(105));

            let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
            let fin = app.rechord.face_config.vinyl_finish_index % 16;
            let disc_tex = vinyl_finish_texture(ui.ctx(), fin, base_rgb, 256, false);
            paint_rotated_quad(&p, disc_tex.id(), center, radius, angle, Color32::WHITE);

            // Center label (full picture disc on finish #12 "Picture disc", classic 36% label otherwise)
            let label_r = if fin == 12 { radius * 0.90 } else { radius * 0.36 };
            widgets::paint_disc(ui, egui::Id::unique("rechord-vinyl-lbl"), center, label_r, &track.thumbs, angle, Color32::WHITE, px);
            if fin == 12 {
                // Re-overlay delicate concentric grooves over picture disc art
                for i in 1..7 {
                    p.circle_stroke(center, radius * (0.38 + i as f32 * 0.085), Stroke::new(0.8, Color32::from_white_alpha(26)));
                }
            }
            // Center spindle hole + chrome rim
            p.circle_filled(center, radius * 0.042, Color32::from_rgb(12, 13, 16));
            p.circle_stroke(center, radius * 0.042, Stroke::new(1.2, Color32::from_white_alpha(95)));

            // Exact v1.18 tonearm (rotated native-aspect PNG or curved stylized aluminum arm)
            paint_tonearm(&p, ui.ctx(), center, radius, app.rechord.vinyl_tonearm_deg, photo);
        }
        PlaybackFace::TapeReel => {
            app.rechord.speaker_listening = None;
            let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
            let fin = app.rechord.face_config.vinyl_finish_index % 16;
            let full_art = app.rechord.cassette_full_art;
            let brown = app.rechord.cassette_brown_tape;
            let reel_spin = angle * 2.2;
            let left_w = 1.0 - progress_01.clamp(0.0, 1.0);
            let right_w = progress_01.clamp(0.0, 1.0);

            if photo {
                // Exact 2720x1530 (16:9) aspect fit for `flanges_mechanism.png`!
                let aspect = CASSETTE_SRC_W / CASSETTE_SRC_H;
                let w = stage.width().min(stage.height() * aspect);
                let h = w / aspect;
                let img_rect = Rect::from_center_size(stage.center(), vec2(w, h));
                if let Some(tex) = rechord_ui::embedded_tex(ui.ctx(), "flanges_mechanism", FLANGES_PNG) {
                    p.image(tex.id(), img_rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                }
                let src = w / CASSETTE_SRC_W;
                let spool_r = 470.0 * src;
                let left_c = pos2(img_rect.left() + 745.0 / CASSETTE_SRC_W * w, img_rect.top() + 747.0 / CASSETTE_SRC_H * h);
                let right_c = pos2(img_rect.left() + 1934.0 / CASSETTE_SRC_W * w, img_rect.top() + 745.0 / CASSETTE_SRC_H * h);
                paint_reel_flange(&p, ui.ctx(), left_c, spool_r, reel_spin, fin, base_rgb, full_art, brown, left_w);
                paint_reel_flange(&p, ui.ctx(), right_c, spool_r, reel_spin, fin, base_rgb, full_art, brown, right_w);
            } else {
                // Exact v1.18 stylized diagonal open-reel deck (`vinyl_now_playing.rs::paint_stylized_mobile_cassette`)
                let reel_r = (stage.height() / 3.44).min(stage.width() / 3.64).max(56.0);
                let mid = stage.center();
                let supply_c = mid + vec2(-0.82 * reel_r, 0.72 * reel_r);
                let takeup_c = mid + vec2(0.82 * reel_r, -0.72 * reel_r);
                let r1 = mid + vec2(-1.56 * reel_r, -0.26 * reel_r);
                let r2 = mid + vec2(-0.86 * reel_r, -0.54 * reel_r);
                let r3 = mid + vec2(-0.44 * reel_r, -1.48 * reel_r);
                let roller_r = (reel_r * 0.112).max(8.0);
                let tape_stroke = Stroke::new((reel_r * 0.036).max(2.4), if brown { Color32::from_rgb(108, 64, 40) } else { Color32::from_rgb(24, 26, 32) });

                // Magnetic tape ribbon path beneath reels
                p.line_segment([supply_c + vec2(-reel_r * 0.72, -reel_r * 0.15), r1], tape_stroke);
                p.line_segment([r1, r2], tape_stroke);
                p.line_segment([r2, r3], tape_stroke);
                p.line_segment([r3, takeup_c + vec2(-reel_r * 0.20, -reel_r * 0.78)], tape_stroke);

                // Tilted metallic head block + glowing playing/paused LED
                let head_c = r2 + vec2(0.18 * reel_r, -0.34 * reel_r);
                let head_r = Rect::from_center_size(head_c, vec2(reel_r * 0.42, reel_r * 0.24));
                p.rect_filled(head_r, CornerRadius::same(5), Color32::from_rgb(148, 156, 168));
                p.rect_stroke(head_r, CornerRadius::same(5), Stroke::new(1.2, Color32::from_rgb(218, 224, 232)), StrokeKind::Inside);
                let led_c = pos2(head_r.right() - 10.0, head_r.center().y);
                let led_col = if is_playing { Color32::from_rgb(56, 235, 128) } else { Color32::from_rgb(235, 72, 72) };
                p.circle_filled(led_c, 6.0, theme::with_alpha(led_col, 0.28));
                p.circle_filled(led_c, 3.0, led_col);

                // 3 silver pinholed guide rollers
                for rc in [r1, r2, r3] {
                    p.circle_filled(rc, roller_r, Color32::from_rgb(186, 194, 206));
                    p.circle_stroke(rc, roller_r, Stroke::new(1.2, Color32::from_rgb(66, 72, 82)));
                    p.circle_filled(rc, roller_r * 0.36, Color32::from_rgb(36, 40, 48));
                }

                // Soft shadows + dual 16-finish rotating reel flanges
                for rc in [supply_c, takeup_c] {
                    p.circle_filled(rc + vec2(4.0, 7.0), reel_r * 1.01, Color32::from_black_alpha(90));
                }
                paint_reel_flange(&p, ui.ctx(), supply_c, reel_r, reel_spin, fin, base_rgb, full_art, brown, left_w);
                paint_reel_flange(&p, ui.ctx(), takeup_c, reel_r, reel_spin, fin, base_rgb, full_art, brown, right_w);
            }
        }
        PlaybackFace::Speaker => {
            // Attach real audio::spectrum tap while Speaker is visible & playing!
            let active_motion = is_playing && app.rechord.speaker_move_with_music && !reduce;
            if active_motion {
                if app.rechord.speaker_listening.is_none() {
                    app.rechord.speaker_listening = Some(app.audio.status.spectrum.listen());
                }
                let left = app.audio.status.spectrum.left();
                let right = app.audio.status.spectrum.right();
                // Low-end bass bands (0..5) drive woofer excursion
                let bass_l = left.iter().take(5).copied().fold(0.0f32, f32::max);
                let bass_r = right.iter().take(5).copied().fold(0.0f32, f32::max);
                let raw_bass = ((bass_l + bass_r) * 0.5).clamp(0.0, 1.0);
                let attack = (dt * 26.0).min(1.0);
                let decay = (dt * 9.0).min(1.0);
                let prev = app.rechord.speaker_bass_env;
                app.rechord.speaker_bass_env += (raw_bass - prev) * if raw_bass > prev { attack } else { decay };
                app.rechord.speaker_cap_env += (raw_bass - app.rechord.speaker_cap_env) * (dt * 18.0).min(1.0);
                // Trigger expanding boom ring on strong bass onset
                if raw_bass > 0.42 && raw_bass - prev > 0.08 {
                    if let Some(slot) = app.rechord.speaker_rings.iter_mut().find(|(prog, _)| *prog < 0.0) {
                        *slot = (0.0, (raw_bass * 0.55).clamp(0.18, 0.55));
                    }
                }
                for (prog, _) in &mut app.rechord.speaker_rings {
                    if *prog >= 0.0 {
                        *prog += dt * 2.1;
                        if *prog >= 1.0 {
                            *prog = -1.0;
                        }
                    }
                }
                ui.ctx().request_repaint();
            } else {
                app.rechord.speaker_listening = None;
                let settle = (dt * 10.0).min(1.0);
                app.rechord.speaker_bass_env *= 1.0 - settle;
                app.rechord.speaker_cap_env *= 1.0 - settle;
                for (prog, _) in &mut app.rechord.speaker_rings {
                    *prog = -1.0;
                }
            }

            let base_rgb = resolve_speaker_base_rgb(app.rechord.speaker_color_mode, accent, app.rechord.speaker_custom_rgb);
            let fin = app.rechord.face_config.speaker_cone_finish_index % 3;
            let dual = app.rechord.speaker_dual_output;
            let zoom_scale = if app.rechord.speaker_whole_view { 0.47 } else { 0.54 };
            let count = if dual { 2 } else { 1 };
            let exc = app.rechord.speaker_bass_env * 0.075;

            for i in 0..count {
                let (center, base_r) = if count == 2 {
                    let r = (stage.width() * 0.24).min(stage.height() * 0.44).max(68.0);
                    let sep = r * 1.12;
                    let cx = stage.center().x + if i == 0 { -sep } else { sep };
                    (pos2(cx, stage.center().y), r)
                } else {
                    let r = stage.width().min(stage.height()) * zoom_scale;
                    (stage.center(), r.max(84.0))
                };

                // Expanding white acoustic boom circles on real bass hits
                for &(prog, peak_a) in &app.rechord.speaker_rings {
                    if prog >= 0.0 {
                        let rr = base_r * (0.98 + prog * 0.30);
                        let a = ((1.0 - prog) * peak_a).clamp(0.0, 1.0);
                        p.circle_stroke(center, rr, Stroke::new(2.2 * (1.0 - prog * 0.5), Color32::from_white_alpha((a * 255.0) as u8)));
                    }
                }

                // Soft circular drop shadow (no square background!)
                p.circle_filled(center + vec2(0.0, 10.0), base_r * 1.01, Color32::from_black_alpha(115));

                let draw_r = base_r * (1.0 + exc);
                if photo {
                    let (key, bytes) = match fin {
                        1 => ("speaker_woven", SPEAKER_WOVEN_PNG),
                        2 => ("speaker_alu", SPEAKER_ALU_PNG),
                        _ => ("speaker_paper", SPEAKER_PAPER_PNG),
                    };
                    if let Some(tex) = rechord_ui::embedded_tex(ui.ctx(), key, bytes) {
                        let tint_col = if app.rechord.speaker_color_mode == 0 {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(
                                ((base_rgb[0] as u16 + 255) / 2) as u8,
                                ((base_rgb[1] as u16 + 255) / 2) as u8,
                                ((base_rgb[2] as u16 + 255) / 2) as u8,
                            )
                        };
                        let srect = Rect::from_center_size(center, Vec2::splat(draw_r * 2.0));
                        p.image(tex.id(), srect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint_col);
                    }
                } else {
                    let spk_tex = speaker_cone_texture(ui.ctx(), fin, base_rgb, 256);
                    let srect = Rect::from_center_size(center, Vec2::splat(draw_r * 2.0));
                    p.image(spk_tex.id(), srect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                }

                // Subtle outer progress arc matching v1.18 Speaker face
                if progress_01 > 0.005 {
                    let arc_r = base_r * 1.035;
                    let segs = ((progress_01 * 72.0).ceil() as usize).max(2);
                    let pts: Vec<Pos2> = (0..=segs)
                        .map(|s| {
                            let a = -std::f32::consts::FRAC_PI_2 + (progress_01 * TAU) * (s as f32 / segs as f32);
                            center + vec2(a.cos(), a.sin()) * arc_r
                        })
                        .collect();
                    p.add(Shape::Path(egui::epaint::PathShape::line(
                        pts,
                        egui::epaint::PathStroke::new(2.2, theme::with_alpha(accent, 0.78)),
                    )));
                }
            }
        }
    }
    true
}

/// Renders v1.18's 8-button vertical circular glass action rail along the right side of Now Playing (#9, #10).
pub fn paint_now_playing_side_rail(
    app: &mut App,
    ui: &mut Ui,
    rail_center_x: f32,
    stage_center_y: f32,
    heard: &Track,
    is_playing: bool,
) {
    let accent = app.accent_color();
    let liked = app.song_is_liked(&heard.id);
    let btn_d = 40.0f32;
    let gap = 10.0f32;
    let count = 8usize;
    let total_h = count as f32 * btn_d + (count - 1) as f32 * gap;
    let top_y = stage_center_y - total_h * 0.5 + btn_d * 0.5;

    let items: [(&str, char, &str, bool, bool); 8] = [
        ("rail-face", icon::DISC_3, "Cycle Player Face (Right-click: Customize)", app.rechord.active_face != PlaybackFace::Poster, false),
        ("rail-custom", icon::SPARKLES, "Customize Player Face Appearance", app.rechord.show_customize_modal, false),
        ("rail-like", icon::HEART, if liked { "Remove from favourites" } else { "Add to favourites" }, liked, false),
        ("rail-prev", icon::SKIP_BACK, "Previous track", false, false),
        ("rail-play", if is_playing { icon::PAUSE } else { icon::PLAY }, if is_playing { "Pause" } else { "Play" }, true, true),
        ("rail-next", icon::SKIP_FORWARD, "Next track", false, false),
        ("rail-eq", icon::HEADPHONES, "Open Equalizer (Settings › Playback)", false, false),
        ("rail-share", icon::UPLOAD, "Share 15s Audio Clip (Current Face)", app.rechord.show_share_clip_modal, false),
    ];

    for (idx, (id_key, glyph, tip, active, primary)) in items.into_iter().enumerate() {
        let cy = top_y + idx as f32 * (btn_d + gap);
        let diam = if primary { btn_d + 6.0 } else { btn_d };
        let rect = Rect::from_center_size(pos2(rail_center_x, cy), Vec2::splat(diam));
        let resp = ui
            .interact(rect, egui::Id::new(("np-side-rail", id_key)), Sense::click())
            .on_hover_text(tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.14);
        let fill = if primary {
            theme::lerp_color(accent, Color32::WHITE, 0.14 * h)
        } else if active {
            theme::with_alpha(accent, 0.28 + 0.12 * h)
        } else {
            theme::glass(0.11 + 0.09 * h)
        };
        let stroke = if primary {
            Stroke::new(1.2, Color32::from_white_alpha(120))
        } else if active {
            Stroke::new(1.1, theme::with_alpha(accent, 0.80))
        } else {
            Stroke::new(1.0, Color32::from_white_alpha(38))
        };
        ui.painter().circle_filled(rect.center(), diam * 0.5, fill);
        ui.painter().circle_stroke(rect.center(), diam * 0.5, stroke);
        let fg = if primary {
            Color32::WHITE
        } else if active {
            accent
        } else {
            Color32::from_white_alpha((210.0 + 45.0 * h) as u8)
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph.to_string(),
            theme::icon_font(if primary { 18.0 } else { 15.5 }),
            fg,
        );

        let right_clicked = resp.clicked_by(egui::PointerButton::Secondary) || resp.secondary_clicked();
        match idx {
            0 => {
                if right_clicked {
                    open_appearance_for_active_face(app);
                } else if resp.clicked() {
                    app.rechord.active_face = app.rechord.active_face.cycle_next();
                }
            }
            1 if resp.clicked() => open_appearance_for_active_face(app),
            2 if resp.clicked() => app.actions.push(Action::Like(heard.clone(), !liked)),
            3 if resp.clicked() => app.prev(),
            4 if resp.clicked() => app.toggle(),
            5 if resp.clicked() => app.next(),
            6 if resp.clicked() => {
                app.np_open = false;
                app.settings_open = true;
                pages::settings_open(app, pages::SettingsTab::Playback);
            }
            7 if resp.clicked() => {
                app.rechord.show_share_clip_modal = true;
            }
            _ => {}
        }
    }
}

pub fn open_appearance_for_active_face(app: &mut App) {
    app.rechord.customize_tab = match app.rechord.active_face {
        PlaybackFace::TapeReel => PlaybackFace::TapeReel,
        PlaybackFace::Speaker => PlaybackFace::Speaker,
        _ => PlaybackFace::Vinyl,
    };
    app.rechord.show_customize_modal = true;
}

/// Renders v1.18's 3 dedicated live-preview Appearance modals (`Vinyl appearance`,
/// `Tape reel appearance`, `Speaker appearance`) matching the reference screenshots! (#11)
pub fn show_appearance_modal(app: &mut App, ctx: &egui::Context) {
    if !app.rechord.show_customize_modal {
        return;
    }
    let mut open = true;
    let tab = app.rechord.customize_tab;
    let title = match tab {
        PlaybackFace::TapeReel => "Tape reel appearance",
        PlaybackFace::Speaker => "Speaker appearance",
        _ => "Vinyl appearance",
    };

    egui::Area::new(egui::Id::new("rechord_appearance_scrim"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::ZERO)
        .show(ctx, |ui| {
            let screen = ctx.viewport_rect();
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            if resp.clicked() {
                app.rechord.show_customize_modal = false;
            }
        });

    let accent = app.accent_color();
    let photo = app.rechord.face_config.enabled;

    egui::Window::new(title)
        .id(egui::Id::new("rechord_appearance_modal"))
        .title_bar(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .fixed_size(vec2(470.0, 620.0))
        .order(egui::Order::Foreground)
        .frame(
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(22, 25, 34, 246))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(36)))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(egui::Margin::same(18)),
        )
        .open(&mut open)
        .show(ctx, |ui| {
            // Header row: Title + Done pill
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(theme::semibold(21.0)).color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::pill(ui, "Done", None, false).clicked() {
                        app.rechord.show_customize_modal = false;
                    }
                });
            });
            ui.add_space(8.0);

            // Switch between the 3 appearance sheets + live Photorealistic toggle
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (f, lbl) in [
                    (PlaybackFace::Vinyl, "Vinyl"),
                    (PlaybackFace::TapeReel, "Tape Reel"),
                    (PlaybackFace::Speaker, "Speaker"),
                ] {
                    if widgets::pill(ui, lbl, None, app.rechord.customize_tab == f).clicked() {
                        app.rechord.customize_tab = f;
                        app.rechord.active_face = f;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut app.rechord.face_config.enabled, "Photorealistic");
                });
            });
            ui.add_space(10.0);

            match app.rechord.customize_tab {
                PlaybackFace::TapeReel => show_tape_appearance_body(app, ui, accent, photo),
                PlaybackFace::Speaker => show_speaker_appearance_body(app, ui, accent, photo),
                _ => show_vinyl_appearance_body(app, ui, accent, photo),
            }
        });

    if !open {
        app.rechord.show_customize_modal = false;
    }
}

fn draw_segmented_color_bar(
    ui: &mut Ui,
    labels: [&str; 3],
    mode: &mut usize,
    custom_rgb: &mut [u8; 3],
) {
    let w = ui.available_width();
    let item_w = ((w - 12.0) / 3.0).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (idx, lbl) in labels.iter().enumerate() {
            let active = *mode == idx;
            let (r, resp) = ui.allocate_exact_size(vec2(item_w, 32.0), Sense::click());
            let fill = if active { Color32::from_white_alpha(28) } else { Color32::from_white_alpha(8) };
            let stroke = if active { Color32::from_white_alpha(150) } else { Color32::from_white_alpha(38) };
            ui.painter().rect_filled(r, CornerRadius::same(10), fill);
            ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, stroke), StrokeKind::Inside);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, *lbl, theme::regular(13.0), if active { Color32::WHITE } else { theme::text_dim() });
            if resp.clicked() {
                *mode = idx;
            }
        }
    });
    if *mode == 2 {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Custom tint:").size(12.0).color(theme::text_dim()));
            for sw in COLOR_SWATCHES {
                let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                let sel = *custom_rgb == sw;
                ui.painter().circle_filled(r.center(), 9.0, Color32::from_rgb(sw[0], sw[1], sw[2]));
                if sel {
                    ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(1.8, Color32::WHITE));
                }
                if resp.clicked() {
                    *custom_rgb = sw;
                }
            }
            let mut c32 = Color32::from_rgb(custom_rgb[0], custom_rgb[1], custom_rgb[2]);
            if ui.color_edit_button_srgba(&mut c32).changed() {
                *custom_rgb = [c32.r(), c32.g(), c32.b()];
            }
        });
    }
}

fn show_vinyl_appearance_body(app: &mut App, ui: &mut Ui, accent: Color32, photo: bool) {
    let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
    let fin = app.rechord.face_config.vinyl_finish_index % 16;

    // 1. Live preview card
    let (prev_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 184.0), Sense::hover());
    ui.painter().rect_filled(prev_r, CornerRadius::same(14), Color32::from_rgb(20, 23, 30));
    ui.painter().rect_stroke(prev_r, CornerRadius::same(14), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    let disc_r = 62.0;
    let disc_c = pos2(prev_r.center().x - 16.0, prev_r.center().y - 8.0);
    let tex = vinyl_finish_texture(ui.ctx(), fin, base_rgb, 220, false);
    paint_rotated_quad(ui.painter(), tex.id(), disc_c, disc_r, app.rechord.reel_angle as f32, Color32::WHITE);
    ui.painter().circle_stroke(disc_c, disc_r * 0.36, Stroke::new(1.0, Color32::from_black_alpha(120)));
    ui.painter().circle_filled(disc_c, 3.0, Color32::from_rgb(12, 13, 16));
    paint_tonearm(ui.painter(), ui.ctx(), disc_c, disc_r, 98.0, photo);
    ui.painter().text(
        pos2(prev_r.center().x, prev_r.bottom() - 14.0),
        Align2::CENTER_CENTER,
        format!("Vinyl + Tonearm · {}", VINYL_FINISH_LABELS[fin]),
        theme::regular(12.0),
        theme::text_dim(),
    );

    ui.add_space(10.0);
    draw_segmented_color_bar(ui, ["Black", "Match album art", "Custom"], &mut app.rechord.vinyl_color_mode, &mut app.rechord.vinyl_custom_rgb);
    ui.add_space(10.0);
    ui.label(RichText::new("Surface finish (all 16 vinyl styles)").font(theme::semibold(13.5)).color(theme::text()));
    ui.add_space(6.0);

    // 2. Scrollable 3-column rendered 16-finish swatch grid
    let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
    egui::ScrollArea::vertical().id_salt("vinyl-finishes-grid").auto_shrink([false, false]).show(ui, |ui| {
        let card_w = ((ui.available_width() - 24.0) / 3.0).max(110.0);
        for row in 0..6 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for col in 0..3 {
                    let idx = row * 3 + col;
                    if idx >= 16 {
                        break;
                    }
                    let selected = app.rechord.face_config.vinyl_finish_index == idx;
                    let (r, resp) = ui.allocate_exact_size(vec2(card_w, 108.0), Sense::click());
                    let fill = if selected { Color32::from_white_alpha(20) } else { Color32::from_white_alpha(7) };
                    let stroke = if selected { Color32::WHITE } else { Color32::from_white_alpha(30) };
                    ui.painter().rect_filled(r, CornerRadius::same(12), fill);
                    ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(if selected { 1.6 } else { 1.0 }, stroke), StrokeKind::Inside);
                    let sw_tex = vinyl_finish_texture(ui.ctx(), idx, base_rgb, 96, false);
                    let c = pos2(r.center().x, r.top() + 44.0);
                    paint_rotated_quad(ui.painter(), sw_tex.id(), c, 30.0, 0.0, Color32::WHITE);
                    ui.painter().circle_filled(c, 10.5, Color32::from_rgb(232, 236, 242));
                    ui.painter().circle_filled(c, 2.2, Color32::from_rgb(16, 18, 22));
                    ui.painter().text(pos2(r.center().x, r.bottom() - 15.0), Align2::CENTER_CENTER, VINYL_FINISH_LABELS[idx], theme::regular(12.0), Color32::WHITE);
                    if resp.clicked() {
                        app.rechord.face_config.vinyl_finish_index = idx;
                    }
                }
            });
            ui.add_space(8.0);
        }
    });
}

fn show_tape_appearance_body(app: &mut App, ui: &mut Ui, accent: Color32, _photo: bool) {
    let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
    let fin = app.rechord.face_config.vinyl_finish_index % 16;

    // 1. Live dual-flange preview card
    let (prev_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 176.0), Sense::hover());
    ui.painter().rect_filled(prev_r, CornerRadius::same(14), Color32::from_rgb(20, 23, 30));
    ui.painter().rect_stroke(prev_r, CornerRadius::same(14), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    let r = 52.0;
    let c1 = pos2(prev_r.center().x - 66.0, prev_r.center().y - 2.0);
    let c2 = pos2(prev_r.center().x + 66.0, prev_r.center().y - 12.0);
    paint_reel_flange(ui.painter(), ui.ctx(), c1, r, app.rechord.reel_angle as f32, fin, base_rgb, app.rechord.cassette_full_art, app.rechord.cassette_brown_tape, 0.72);
    paint_reel_flange(ui.painter(), ui.ctx(), c2, r, app.rechord.reel_angle as f32, fin, base_rgb, app.rechord.cassette_full_art, app.rechord.cassette_brown_tape, 0.35);
    ui.painter().text(
        pos2(prev_r.center().x, prev_r.bottom() - 13.0),
        Align2::CENTER_CENTER,
        format!(
            "Tape reel · {} · {}",
            if app.rechord.cassette_full_art { "Full Art" } else { "Reel" },
            if app.rechord.cassette_brown_tape { "Brown tape" } else { "Black tape" }
        ),
        theme::regular(12.0),
        theme::text_dim(),
    );

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Reel mode:").size(12.5).color(theme::text_dim()));
        if widgets::pill(ui, "Reel", None, !app.rechord.cassette_full_art).clicked() {
            app.rechord.cassette_full_art = false;
        }
        if widgets::pill(ui, "Full Art", None, app.rechord.cassette_full_art).clicked() {
            app.rechord.cassette_full_art = true;
        }
        ui.separator();
        if widgets::pill(ui, "Black tape", None, !app.rechord.cassette_brown_tape).clicked() {
            app.rechord.cassette_brown_tape = false;
        }
        if widgets::pill(ui, "Brown tape", None, app.rechord.cassette_brown_tape).clicked() {
            app.rechord.cassette_brown_tape = true;
        }
    });
    ui.add_space(8.0);
    draw_segmented_color_bar(ui, ["Black", "Match album art", "Custom"], &mut app.rechord.vinyl_color_mode, &mut app.rechord.vinyl_custom_rgb);
    ui.add_space(10.0);
    ui.label(RichText::new("Reel flange finish (all 16 styles)").font(theme::semibold(13.5)).color(theme::text()));
    ui.add_space(6.0);

    let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
    egui::ScrollArea::vertical().id_salt("tape-finishes-grid").auto_shrink([false, false]).show(ui, |ui| {
        let card_w = ((ui.available_width() - 24.0) / 3.0).max(110.0);
        for row in 0..6 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for col in 0..3 {
                    let idx = row * 3 + col;
                    if idx >= 16 {
                        break;
                    }
                    let selected = app.rechord.face_config.vinyl_finish_index == idx;
                    let (r, resp) = ui.allocate_exact_size(vec2(card_w, 104.0), Sense::click());
                    let fill = if selected { Color32::from_white_alpha(20) } else { Color32::from_white_alpha(7) };
                    let stroke = if selected { Color32::WHITE } else { Color32::from_white_alpha(30) };
                    ui.painter().rect_filled(r, CornerRadius::same(12), fill);
                    ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(if selected { 1.6 } else { 1.0 }, stroke), StrokeKind::Inside);
                    let sw_tex = vinyl_finish_texture(ui.ctx(), idx, base_rgb, 96, true);
                    let c = pos2(r.center().x, r.top() + 42.0);
                    paint_rotated_quad(ui.painter(), sw_tex.id(), c, 28.0, 0.0, Color32::WHITE);
                    ui.painter().circle_filled(c, 5.5, Color32::from_rgb(200, 206, 216));
                    ui.painter().circle_filled(c, 2.5, Color32::from_rgb(16, 18, 22));
                    ui.painter().text(pos2(r.center().x, r.bottom() - 14.0), Align2::CENTER_CENTER, VINYL_FINISH_LABELS[idx], theme::regular(12.0), Color32::WHITE);
                    if resp.clicked() {
                        app.rechord.face_config.vinyl_finish_index = idx;
                    }
                }
            });
            ui.add_space(8.0);
        }
    });
}

fn show_speaker_appearance_body(app: &mut App, ui: &mut Ui, accent: Color32, photo: bool) {
    let base_rgb = resolve_speaker_base_rgb(app.rechord.speaker_color_mode, accent, app.rechord.speaker_custom_rgb);
    let fin = app.rechord.face_config.speaker_cone_finish_index % 3;

    // 1. Live woofer preview card
    let (prev_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 176.0), Sense::hover());
    ui.painter().rect_filled(prev_r, CornerRadius::same(14), Color32::from_rgb(20, 23, 30));
    ui.painter().rect_stroke(prev_r, CornerRadius::same(14), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    let c = pos2(prev_r.center().x, prev_r.center().y - 10.0);
    let r = 64.0;
    if photo {
        let (key, bytes) = match fin {
            1 => ("speaker_woven", SPEAKER_WOVEN_PNG),
            2 => ("speaker_alu", SPEAKER_ALU_PNG),
            _ => ("speaker_paper", SPEAKER_PAPER_PNG),
        };
        if let Some(tex) = rechord_ui::embedded_tex(ui.ctx(), key, bytes) {
            ui.painter().image(tex.id(), Rect::from_center_size(c, Vec2::splat(r * 2.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else {
        let tex = speaker_cone_texture(ui.ctx(), fin, base_rgb, 220);
        ui.painter().image(tex.id(), Rect::from_center_size(c, Vec2::splat(r * 2.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    let color_lbl = match app.rechord.speaker_color_mode {
        0 => "Graphite",
        1 => "Match album art",
        _ => "Custom",
    };
    ui.painter().text(
        pos2(prev_r.center().x, prev_r.bottom() - 13.0),
        Align2::CENTER_CENTER,
        format!(
            "{} · {} · {}",
            SPEAKER_FINISH_LABELS[fin],
            color_lbl,
            if app.rechord.speaker_dual_output { "Dual" } else { "Single" }
        ),
        theme::regular(12.0),
        theme::text_dim(),
    );

    ui.add_space(10.0);
    ui.label(RichText::new("Cone finish").font(theme::semibold(13.5)).color(theme::text()));
    ui.add_space(6.0);

    let card_w = ((ui.available_width() - 16.0) / 3.0).max(110.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (idx, lbl) in SPEAKER_FINISH_LABELS.iter().enumerate() {
            let selected = fin == idx;
            let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 102.0), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::same(12), if selected { Color32::from_white_alpha(20) } else { Color32::from_white_alpha(7) });
            ui.painter().rect_stroke(rect, CornerRadius::same(12), Stroke::new(if selected { 1.6 } else { 1.0 }, if selected { Color32::WHITE } else { Color32::from_white_alpha(30) }), StrokeKind::Inside);
            let sw = speaker_cone_texture(ui.ctx(), idx, base_rgb, 96);
            let sc = pos2(rect.center().x, rect.top() + 42.0);
            ui.painter().image(sw.id(), Rect::from_center_size(sc, Vec2::splat(56.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            ui.painter().text(pos2(rect.center().x, rect.bottom() - 14.0), Align2::CENTER_CENTER, *lbl, theme::regular(12.0), Color32::WHITE);
            if resp.clicked() {
                app.rechord.face_config.speaker_cone_finish_index = idx;
            }
        }
    });

    ui.add_space(10.0);
    ui.label(RichText::new("Speaker color").font(theme::semibold(13.5)).color(theme::text()));
    ui.add_space(6.0);
    draw_segmented_color_bar(ui, ["Graphite", "Match album art", "Custom"], &mut app.rechord.speaker_color_mode, &mut app.rechord.speaker_custom_rgb);

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Speaker output:").size(13.0).color(theme::text_dim()));
        if widgets::pill(ui, "Single", None, !app.rechord.speaker_dual_output).clicked() {
            app.rechord.speaker_dual_output = false;
        }
        if widgets::pill(ui, "Dual", None, app.rechord.speaker_dual_output).clicked() {
            app.rechord.speaker_dual_output = true;
        }
        ui.label(RichText::new("(Share uses Single)").size(11.5).color(theme::text_dim()));
    });

    ui.add_space(10.0);
    egui::Frame::NONE
        .fill(Color32::from_white_alpha(8))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(28)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Show the whole speaker").font(theme::semibold(13.5)).color(Color32::WHITE));
                    ui.label(RichText::new("Fit all of it cleanly on screen & 9:16 Share output instead of a close-up").size(11.5).color(theme::text_dim()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut app.rechord.speaker_whole_view, "");
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Move with the music").font(theme::semibold(13.5)).color(Color32::WHITE));
                    ui.label(RichText::new("The cone pumps with real low-frequency bass & expanding boom circles").size(11.5).color(theme::text_dim()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut app.rechord.speaker_move_with_music, "");
                });
            });
        });
}
