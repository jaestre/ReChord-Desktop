use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2};

/// Flat top-down tonearm asset (`assets/quality/tonearm_flat.png`, 1360x765 -
/// half of the 2720x1530 source). True gimbal pivot at (674.5, 160) and the
/// left-side cartridge stylus tip at (601.5, 723.5) (not the finger lift).
const TONEARM_PNG: &[u8] = include_bytes!("../../assets/quality/tonearm_flat.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VinylColorMode {
    Black,
    MatchAlbumArt,
    Custom,
}

impl VinylColorMode {
    pub const ALL: [VinylColorMode; 3] = [
        VinylColorMode::Black,
        VinylColorMode::MatchAlbumArt,
        VinylColorMode::Custom,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Black)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Black => "Black",
            Self::MatchAlbumArt => "Match album art",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VinylFinish {
    Plain = 0,
    Translucent = 1,
    Smoked = 2,
    Marbled = 3,
    Swirl = 4,
    Galaxy = 5,
    Splatter = 6,
    Split = 7,
    ColorInColor = 8,
    Shimmer = 9,
    Metallic = 10,
    Glitter = 11,
    PictureDisc = 12,
    Pinwheel = 13,
    TriColor = 14,
    GoldRecord = 15,
}

impl VinylFinish {
    pub const ALL: [VinylFinish; 16] = [
        VinylFinish::Plain,
        VinylFinish::Translucent,
        VinylFinish::Smoked,
        VinylFinish::Marbled,
        VinylFinish::Swirl,
        VinylFinish::Galaxy,
        VinylFinish::Splatter,
        VinylFinish::Split,
        VinylFinish::ColorInColor,
        VinylFinish::Shimmer,
        VinylFinish::Metallic,
        VinylFinish::Glitter,
        VinylFinish::PictureDisc,
        VinylFinish::Pinwheel,
        VinylFinish::TriColor,
        VinylFinish::GoldRecord,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::PictureDisc)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Translucent => "Translucent",
            Self::Smoked => "Smoked",
            Self::Marbled => "Marbled",
            Self::Swirl => "Swirl",
            Self::Galaxy => "Galaxy",
            Self::Splatter => "Splatter",
            Self::Split => "Split",
            Self::ColorInColor => "Color-in-color",
            Self::Shimmer => "Shimmer",
            Self::Metallic => "Metallic",
            Self::Glitter => "Glitter",
            Self::PictureDisc => "Picture disc",
            Self::Pinwheel => "Pinwheel",
            Self::TriColor => "Tri-Color",
            Self::GoldRecord => "Gold Record",
        }
    }
}

/// GPU vinyl shader + calm slow 6.0 RPM (10 s/rev) platter inertia + mathematically verified rigid outer-edge tonearm.
pub const PLATTER_RPM: f32 = 6.0;
pub const PLATTER_RPS: f32 = PLATTER_RPM / 60.0;
pub const PLATTER_RAD_PER_SEC: f32 = PLATTER_RPS * TAU;

pub struct VinylEngine {
    pub color_mode: VinylColorMode,
    pub finish: VinylFinish,
    pub custom_color: [f32; 3],
    pub angle_rad: f32,
    pub angular_velocity: f32,
    /// Continuous (never wrapped) platter angle: `angle_rad` wraps at TAU,
    /// and any multiplier of a wrapped angle jumps backwards once a
    /// revolution - this accumulator keeps the cassette spools spinning
    /// smoothly forever instead of resetting every 10 seconds.
    pub spin_accum_rad: f32,
    pub tonearm_angle_deg: f32,
    gl_shader: Arc<Mutex<VinylGlShader>>,
}

impl VinylEngine {
    /// Fixed turntable pivot offset relative to disc center `(cx + PIVOT_X * R, cy + PIVOT_Y * R)`.
    pub const PIVOT_OFFSET_X: f32 = 0.96;
    pub const PIVOT_OFFSET_Y: f32 = -0.82;

    /// Rigid-body local coordinates of the arm collar, headshell tip, and actual stylus needle point.
    pub const ARM_ELBOW_U: f32 = 1.06;
    pub const ARM_COLLAR_U: f32 = 1.22;
    pub const ARM_COLLAR_V: f32 = 0.075;
    pub const ARM_TIP_U: f32 = 1.38;
    pub const ARM_TIP_V: f32 = 0.140;
    pub const STYLUS_CANTILEVER: f32 = 0.030;

    /// Exact solved angles (accounting for J-bend + cantilever):
    /// - Parked (paused/stopped): `77.0°` -> the whole arm clears the disc,
    ///   stylus off to the side at `(1.129 R, 0.586 R)` (~`1.272 R` from centre),
    ///   so the resting arm never encroaches on the media buttons.
    pub const TONEARM_PARK_DEG: f32 = 77.0;
    /// - Track start (`0:00`): `90.5°` -> stylus drops just inside the very outer edge at `0.989 R`,
    ///   so the needle tip (not its side) starts the sweep on the outer groove.
    pub const TONEARM_OUTER_DEG: f32 = 90.5;
    /// - Track end (`100%`): `116.31°` -> sweeps to inner run-out groove at `0.425 R` (outside `0.37 R` label).
    pub const TONEARM_INNER_DEG: f32 = 116.31;
    /// Whole-arm downward nudge so the gimbal base never infringes the page search bar.
    pub const TONEARM_Y_NUDGE: f32 = 5.0;

    pub fn new(gl: &Arc<glow::Context>) -> Self {
        Self {
            color_mode: VinylColorMode::Black,
            finish: VinylFinish::PictureDisc,
            custom_color: [0.35, 0.24, 0.72],
            angle_rad: 0.0,
            angular_velocity: 0.0,
            spin_accum_rad: 0.0,
            tonearm_angle_deg: Self::TONEARM_PARK_DEG,
            gl_shader: Arc::new(Mutex::new(VinylGlShader::new(gl))),
        }
    }

    /// Computes exact stylus needle position in disc-normalized coordinates `(x/R, y/R)` for a given `theta_deg`.
    pub fn stylus_disc_coords_normalized(theta_deg: f32) -> (f32, f32) {
        let du = Self::ARM_TIP_U - Self::ARM_COLLAR_U;
        let dv = Self::ARM_TIP_V - Self::ARM_COLLAR_V;
        let dlen = du.hypot(dv);
        let u_s = Self::ARM_TIP_U + (du / dlen) * Self::STYLUS_CANTILEVER;
        let v_s = Self::ARM_TIP_V + (dv / dlen) * Self::STYLUS_CANTILEVER;

        let (sin_t, cos_t) = theta_deg.to_radians().sin_cos();
        let wx = Self::PIVOT_OFFSET_X + u_s * cos_t - v_s * sin_t;
        let wy = Self::PIVOT_OFFSET_Y + u_s * sin_t + v_s * cos_t;
        (wx, wy)
    }

    /// Calm visual vinyl revolution speed: 6.0 RPM = 1 full revolution every 10.0 seconds (36 deg/s).
    pub const VINYL_VISUAL_RPM: f32 = 6.0;
    pub const VINYL_TARGET_RAD_PER_SEC: f32 = (Self::VINYL_VISUAL_RPM / 60.0) * TAU;

    pub fn update_physics(&mut self, dt_secs: f32, is_playing: bool, track_progress_01: f32) {
        let dt = dt_secs.clamp(0.0, 0.1);
        let target_vel = if is_playing {
            Self::VINYL_TARGET_RAD_PER_SEC
        } else {
            0.0
        };
        let vel_rate = if is_playing { 4.2 } else { 2.6 };
        self.angular_velocity += (target_vel - self.angular_velocity) * (vel_rate * dt).min(1.0);
        self.angle_rad = (self.angle_rad + self.angular_velocity * dt) % TAU;
        // Unwrapped twin of angle_rad for the cassette spools (no jump at TAU).
        self.spin_accum_rad += self.angular_velocity * dt;

        let target_arm_deg = if is_playing {
            let p = track_progress_01.clamp(0.0, 1.0);
            Self::TONEARM_OUTER_DEG + (Self::TONEARM_INNER_DEG - Self::TONEARM_OUTER_DEG) * p
        } else {
            Self::TONEARM_PARK_DEG
        };
        self.tonearm_angle_deg += (target_arm_deg - self.tonearm_angle_deg) * (7.0 * dt).min(1.0);
    }

    pub fn resolved_colors(&self, album_palette: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
        match self.color_mode {
            VinylColorMode::Black => [
                [0.055, 0.055, 0.062],
                [0.24, 0.24, 0.26],
                [0.52, 0.52, 0.56],
            ],
            VinylColorMode::MatchAlbumArt => album_palette,
            VinylColorMode::Custom => {
                let c = self.custom_color;
                [
                    c,
                    [c[0] * 0.45, c[1] * 0.45, c[2] * 0.45],
                    [
                        (c[0] * 0.6 + 0.4).min(1.0),
                        (c[1] * 0.6 + 0.4).min(1.0),
                        (c[2] * 0.6 + 0.4).min(1.0),
                    ],
                ]
            }
        }
    }

    pub fn paint_disc_in_rect(
        &self,
        ui: &mut Ui,
        disc_rect: Rect,
        finish_override: Option<VinylFinish>,
        angle_override: Option<f32>,
        album_palette: [[f32; 3]; 3],
        album_gl_tex: Option<glow::Texture>,
    ) {
        let angle = angle_override.unwrap_or(self.angle_rad);
        let finish_id = finish_override.unwrap_or(self.finish) as i32;
        let colors = self.resolved_colors(album_palette);
        let shader = Arc::clone(&self.gl_shader);

        let cb = egui::PaintCallback {
            rect: disc_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                shader.lock().unwrap().paint(
                    painter.gl(),
                    angle,
                    finish_id,
                    colors,
                    album_gl_tex,
                );
            })),
        };
        ui.painter().add(cb);
    }

    /// Paints the photographic tonearm asset rotated about its gimbal pivot.
    /// Returns false when the texture cannot be loaded (procedural fallback).
    fn paint_asset_tonearm(&self, painter: &egui::Painter, disc_center: Pos2, disc_radius: f32) -> bool {
        let Some(tex) = crate::ui::glass_shell::embedded_texture(painter.ctx(), "tonearm_asset", TONEARM_PNG) else {
            return false;
        };
        let r = disc_radius;
        let nudge = Vec2::new(0.0, Self::TONEARM_Y_NUDGE);
        let pivot = Pos2::new(
            disc_center.x + Self::PIVOT_OFFSET_X * r,
            disc_center.y + Self::PIVOT_OFFSET_Y * r,
        ) + nudge;
        let (wx, wy) = Self::stylus_disc_coords_normalized(self.tonearm_angle_deg);
        let stylus = Pos2::new(disc_center.x + wx * r, disc_center.y + wy * r) + nudge;

        const IMG_W: f32 = 1360.0;
        const IMG_H: f32 = 765.0;
        // True circular gimbal base centre and the LEFT-side cartridge stylus
        // tip (the right-side point is the finger-lift lever, not the needle).
        let pivot_img = Pos2::new(674.5, 160.0);
        let stylus_img = Pos2::new(601.5, 723.5);

        let img_v = stylus_img - pivot_img;
        let world_v = stylus - pivot;
        let scale = world_v.length() / img_v.length();
        let rot = world_v.angle() - img_v.angle();
        let (sin_r, cos_r) = rot.sin_cos();
        let map = |x: f32, y: f32| -> Pos2 {
            let d = Vec2::new(x - pivot_img.x, y - pivot_img.y) * scale;
            pivot + Vec2::new(d.x * cos_r - d.y * sin_r, d.x * sin_r + d.y * cos_r)
        };

        let mut mesh = egui::Mesh::default();
        mesh.texture_id = tex.id();
        for (x, y, u, v) in [
            (0.0, 0.0, 0.0, 0.0),
            (IMG_W, 0.0, 1.0, 0.0),
            (IMG_W, IMG_H, 1.0, 1.0),
            (0.0, IMG_H, 0.0, 1.0),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: map(x, y),
                uv: Pos2::new(u, v),
                color: Color32::WHITE,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(mesh));
        true
    }

    /// Draws the strictly RIGID, FIXED-LENGTH turntable tonearm starting from the very outer vinyl edge (`0.945 R`).
    pub fn paint_rigid_tonearm(&self, painter: &egui::Painter, disc_center: Pos2, disc_radius: f32) {
        if self.paint_asset_tonearm(painter, disc_center, disc_radius) {
            return;
        }
        let r = disc_radius;
        let pivot = Pos2::new(
            disc_center.x + Self::PIVOT_OFFSET_X * r,
            disc_center.y + Self::PIVOT_OFFSET_Y * r,
        ) + Vec2::new(0.0, Self::TONEARM_Y_NUDGE);
        let (sin_t, cos_t) = self.tonearm_angle_deg.to_radians().sin_cos();

        let to_world = |u: f32, v: f32| -> Pos2 {
            Pos2::new(
                pivot.x + u * cos_t - v * sin_t,
                pivot.y + u * sin_t + v * cos_t,
            )
        };

        // 1. Turntable plinth gimbal base (fixed)
        let base_top = pivot + Vec2::new(-0.02 * r, -0.04 * r);
        let base_bot = pivot + Vec2::new(-0.08 * r, 0.16 * r);
        painter.line_segment(
            [base_top, base_bot],
            Stroke::new(0.24 * r, Color32::from_rgb(28, 29, 34)),
        );
        painter.circle_filled(pivot, 0.145 * r, Color32::from_rgb(218, 222, 228));
        painter.circle_stroke(
            pivot,
            0.145 * r,
            Stroke::new(1.5, Color32::from_rgb(130, 134, 142)),
        );
        painter.circle_filled(pivot, 0.045 * r, Color32::from_rgb(48, 50, 56));

        // 2. Rear counterweight cylinder (rigidly behind pivot)
        painter.line_segment(
            [to_world(-0.05 * r, 0.0), to_world(-0.19 * r, 0.0)],
            Stroke::new(0.085 * r, Color32::from_rgb(188, 192, 200)),
        );
        painter.line_segment(
            [to_world(-0.15 * r, 0.0), to_world(-0.19 * r, 0.0)],
            Stroke::new(0.095 * r, Color32::from_rgb(235, 238, 242)),
        );

        // 3. Soft drop shadow beneath rigid arm
        let shadow_off = Vec2::new(3.0, 5.0);
        let elbow = to_world(Self::ARM_ELBOW_U * r, 0.0);
        let collar = to_world(Self::ARM_COLLAR_U * r, Self::ARM_COLLAR_V * r);
        let tip = to_world(Self::ARM_TIP_U * r, Self::ARM_TIP_V * r);

        let shadow_color = Color32::from_black_alpha(95);
        painter.line_segment(
            [pivot + shadow_off, elbow + shadow_off],
            Stroke::new((0.036 * r).max(3.0), shadow_color),
        );
        painter.line_segment(
            [elbow + shadow_off, collar + shadow_off],
            Stroke::new((0.034 * r).max(2.8), shadow_color),
        );

        // 4. Fixed-length brushed aluminum arm tube
        let tube_w = (0.034 * r).max(2.8);
        painter.line_segment([pivot, elbow], Stroke::new(tube_w, Color32::from_rgb(214, 218, 225)));
        painter.line_segment(
            [elbow, collar],
            Stroke::new(tube_w * 0.94, Color32::from_rgb(214, 218, 225)),
        );
        painter.line_segment(
            [to_world(0.08 * r, -0.008 * r), to_world(1.04 * r, -0.008 * r)],
            Stroke::new((tube_w * 0.30).max(1.0), Color32::from_rgb(248, 250, 255)),
        );

        // 5. Angled black headshell + dual silver screws + stylus needle tip
        let hs_dir = (tip - collar).normalized();
        let hs_perp = Vec2::new(-hs_dir.y, hs_dir.x);
        let hw = 0.055 * r;
        let hs_pts = vec![
            collar + hs_perp * (hw * 0.80),
            collar - hs_perp * (hw * 0.80),
            tip - hs_perp * hw,
            tip + hs_perp * hw,
        ];
        painter.add(egui::Shape::convex_polygon(
            hs_pts,
            Color32::from_rgb(24, 25, 29),
            Stroke::new(1.0, Color32::from_rgb(80, 84, 92)),
        ));

        let lift_a = collar + hs_dir * (0.05 * r) - hs_perp * (hw * 0.85);
        let lift_b = lift_a - hs_perp * (0.065 * r) + hs_dir * (0.04 * r);
        painter.line_segment(
            [lift_a, lift_b],
            Stroke::new((0.014 * r).max(1.5), Color32::from_rgb(210, 214, 222)),
        );

        let mid_hs = collar + hs_dir * (0.085 * r);
        let screw_r = (0.013 * r).max(1.4);
        painter.circle_stroke(
            mid_hs + hs_perp * (hw * 0.38),
            screw_r,
            Stroke::new(1.1, Color32::from_rgb(210, 214, 222)),
        );
        painter.circle_stroke(
            mid_hs - hs_perp * (hw * 0.38),
            screw_r,
            Stroke::new(1.1, Color32::from_rgb(210, 214, 222)),
        );

        let stylus = tip + hs_dir * (Self::STYLUS_CANTILEVER * r);
        painter.line_segment(
            [tip, stylus],
            Stroke::new((0.014 * r).max(1.4), Color32::from_rgb(235, 238, 245)),
        );
        painter.circle_filled(stylus, (0.011 * r).max(1.5), Color32::WHITE);
    }
}

/// Helper to upload decoded RGBA8 cover artwork into an OpenGL 2D texture for the Vinyl shader.
pub fn upload_rgba_to_gl_texture(
    gl: &glow::Context,
    existing: Option<glow::Texture>,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> glow::Texture {
    unsafe {
        if let Some(old) = existing {
            gl.delete_texture(old);
        }
        let tex = gl.create_texture().expect("create album GL texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            width as i32,
            height as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(rgba)),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        tex
    }
}

struct VinylGlShader {
    program: glow::Program,
    vao: glow::VertexArray,
}

const VERT_SRC: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID & 1) * 2 - 1, (gl_VertexID & 2) - 1);
    v_uv = pos;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform float u_angle;
uniform int u_finish;      // 0..15 matching VinylFinish enum (all 16 finishes from Vinyl.zip)
uniform vec3 u_col0;       // Primary vinyl color
uniform vec3 u_col1;       // Secondary vinyl color
uniform vec3 u_col2;       // Accent / highlight color
uniform int u_has_tex;
uniform sampler2D u_album_tex;

const float PI = 3.14159265359;
const float TAU = 6.28318530718;

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float noise2(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + vec2(1.0, 0.0));
    float c = hash21(i + vec2(0.0, 1.0));
    float d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        v += a * noise2(p);
        p = mat2(1.6, 1.2, -1.2, 1.6) * p;
        a *= 0.5;
    }
    return v;
}

void main() {
    float r = length(v_uv);
    if (r > 0.99) discard;
    if (r < 0.026) discard;

    // Clockwise spin on screen (OpenGL Y-up)
    float ca = cos(u_angle);
    float sa = sin(u_angle);
    vec2 ruv = mat2(ca, sa, -sa, ca) * v_uv;
    float theta = atan(ruv.y, ruv.x);
    float screen_ang = atan(v_uv.y, v_uv.x);

    // Flip V coordinate (1.0 - y) so top-down image textures NEVER appear mirrored/upside-down!
    vec2 full_uv = vec2(ruv.x * 0.5 + 0.5, 0.5 - ruv.y * 0.5);
    vec2 label_uv = vec2((ruv.x / 0.37) * 0.5 + 0.5, 0.5 - (ruv.y / 0.37) * 0.5);
    vec3 art_full = (u_has_tex == 1) ? texture(u_album_tex, full_uv).rgb : mix(u_col0, u_col2, 0.5);
    vec3 art_label = (u_has_tex == 1) ? texture(u_album_tex, label_uv).rgb : mix(u_col2, vec3(0.95), 0.35);

    float micro_groove = sin(r * 460.0) * 0.026 + sin(r * 195.0) * 0.012;
    float track_band = smoothstep(0.008, 0.0, abs(r - 0.58)) * 0.055
                     + smoothstep(0.008, 0.0, abs(r - 0.77)) * 0.055;
    float bow_tie = pow(abs(cos(screen_ang * 2.0 - 0.65)), 8.0) * 0.22;
    float secondary_sheen = pow(abs(cos(screen_ang * 2.0 + 0.95)), 16.0) * 0.09;

    vec3 col = u_col0;
    float alpha = 1.0;
    float sheen_mult = 1.0;

    if (u_finish == 0) {
        col = u_col0 + micro_groove - track_band;
    } else if (u_finish == 1) {
        col = mix(u_col0, u_col2, 0.14 + 0.16 * (1.0 - r)) + micro_groove;
        alpha = 0.78;
    } else if (u_finish == 2) {
        float smoke = fbm(ruv * 3.8 + vec2(1.7, 3.1));
        col = mix(u_col0 * 0.65, mix(u_col1, u_col2, 0.35), smoothstep(0.32, 0.78, smoke)) + micro_groove;
        alpha = mix(0.76, 0.96, smoke);
    } else if (u_finish == 3) {
        float warp = fbm(ruv * 3.2);
        float vein1 = abs(sin((ruv.y * 5.2 + warp * 4.5) * PI));
        float vein2 = abs(sin((ruv.x * 4.0 - ruv.y * 2.5 + warp * 3.8) * PI));
        float lines = smoothstep(0.09, 0.01, vein1) * 0.75 + smoothstep(0.07, 0.01, vein2) * 0.50;
        col = mix(u_col0, mix(u_col2, vec3(0.90), 0.45), clamp(lines, 0.0, 1.0)) + micro_groove;
    } else if (u_finish == 4) {
        float spiral = sin(theta * 3.0 + r * 11.5 + fbm(ruv * 3.0) * 2.2) * 0.5 + 0.5;
        col = mix(u_col0, mix(u_col1, u_col2, 0.45), smoothstep(0.2, 0.85, spiral)) + micro_groove;
    } else if (u_finish == 5) {
        float neb = fbm(ruv * 3.5 + vec2(0.4, -1.2));
        vec3 cosmic_a = vec3(0.42, 0.20, 0.62);
        vec3 cosmic_b = vec3(0.14, 0.44, 0.56);
        vec3 nebula = mix(cosmic_a, cosmic_b, fbm(ruv * 4.5 + 3.0));
        float stars = step(0.992, hash21(floor(ruv * 150.0)));
        col = mix(u_col0 * 0.7, nebula, smoothstep(0.30, 0.78, neb) * 0.72) + vec3(stars * 0.85) + micro_groove;
    } else if (u_finish == 6) {
        float sector = floor((theta + PI) / TAU * 44.0);
        float s_rnd = hash21(vec2(sector, 19.7));
        float streak_ang = fract((theta + PI) / TAU * 44.0) - 0.5;
        float streak = smoothstep(0.16, 0.02, abs(streak_ang))
                     * step(0.58, s_rnd)
                     * smoothstep(0.38, 0.44, r)
                     * smoothstep(0.95, 0.62, r + (s_rnd - 0.58) * 0.55);
        float dots = step(0.986, hash21(floor(ruv * 75.0))) * smoothstep(0.37, 0.42, r);
        col = mix(u_col0, mix(u_col2, vec3(0.88), 0.35), clamp(streak + dots, 0.0, 1.0)) + micro_groove;
    } else if (u_finish == 7) {
        float split_mask = smoothstep(-0.012, 0.012, ruv.x * 0.707 + ruv.y * 0.707);
        col = mix(u_col0, mix(u_col1, u_col2, 0.32), split_mask) + micro_groove;
    } else if (u_finish == 8) {
        float edge_wobble = (fbm(ruv * 5.0) - 0.5) * 0.04;
        float inner_ring = smoothstep(0.68 + edge_wobble, 0.64 + edge_wobble, r);
        col = mix(u_col0, mix(u_col1, u_col2, 0.40), inner_ring) + micro_groove;
    } else if (u_finish == 9) {
        float pearl = sin(screen_ang * 3.0 + r * 9.0) * 0.5 + 0.5;
        vec3 tint = mix(vec3(0.86, 0.88, 0.96), vec3(0.96, 0.88, 0.90), pearl);
        col = mix(u_col0, u_col0 + tint * 0.24, 0.65) + micro_groove;
        sheen_mult = 1.45;
    } else if (u_finish == 10) {
        float brush = pow(abs(cos(screen_ang * 2.0 - 0.55)), 4.0) * 0.42
                    + pow(abs(cos(screen_ang * 4.0 + 0.30)), 10.0) * 0.16;
        col = u_col0 + vec3(brush) + micro_groove * 1.4;
        sheen_mult = 1.6;
    } else if (u_finish == 11) {
        vec2 gcell = floor(ruv * 130.0);
        float rnd = hash21(gcell);
        float twinkle = 0.55 + 0.45 * sin(u_angle * 6.0 + rnd * 40.0);
        float flake = step(0.982, rnd) * twinkle;
        col = u_col0 + vec3(flake * 0.92) + micro_groove;
    } else if (u_finish == 12) {
        col = art_full + micro_groove * 0.72 - track_band * 0.65;
        sheen_mult = 0.85;
    } else if (u_finish == 13) {
        float wedge = floor(mod((theta + PI) / TAU * 12.0, 2.0));
        col = mix(u_col0, mix(u_col1, u_col2, 0.42), wedge) + micro_groove;
    } else if (u_finish == 14) {
        float sector = floor(mod((theta + PI) / TAU * 3.0, 3.0));
        vec3 s0 = u_col0;
        vec3 s1 = mix(u_col0, u_col1, 0.75) + vec3(0.08);
        vec3 s2 = mix(u_col1, u_col2, 0.55);
        col = (sector < 0.5) ? s0 : ((sector < 1.5) ? s1 : s2);
        col += micro_groove;
    } else {
        vec3 gold_dark = vec3(0.46, 0.34, 0.10);
        vec3 gold_mid  = vec3(0.78, 0.63, 0.24);
        vec3 gold_hi   = vec3(0.98, 0.90, 0.58);
        float gold_band = pow(abs(cos(screen_ang * 2.0 - 0.62)), 3.0);
        col = mix(gold_dark, gold_mid, 0.55 + 0.45 * sin(r * 16.0))
            + gold_hi * gold_band * 0.45
            + micro_groove * 1.3;
        sheen_mult = 1.2;
    }

    if (r > 0.38 && r < 0.96) {
        col += vec3((bow_tie + secondary_sheen) * sheen_mult);
    }

    float inner_ring_groove = smoothstep(0.39, 0.37, r) * smoothstep(0.35, 0.37, r);
    col -= vec3(inner_ring_groove * 0.14);

    if (u_finish != 12 && r < 0.37) {
        col = art_label;
        alpha = 1.0;
        float lbl_edge = smoothstep(0.355, 0.37, r);
        col *= (1.0 - lbl_edge * 0.18);
    } else if (u_finish == 12 && r < 0.37) {
        float ring = smoothstep(0.012, 0.0, abs(r - 0.365));
        col = mix(col, col + vec3(0.14), ring);
    }

    float rim = smoothstep(0.945, 0.975, r) * 0.16;
    float edge_aa = 1.0 - smoothstep(0.972, 0.988, r);
    float spindle_ring = smoothstep(0.042, 0.028, r);
    col = mix(col, vec3(0.14), spindle_ring * 0.7);

    frag_color = vec4(col + rim, alpha * edge_aa);
}
"#;

impl VinylGlShader {
    fn new(gl: &glow::Context) -> Self {
        unsafe {
            let program = gl.create_program().expect("GL program");
            let vs = compile_shader(gl, glow::VERTEX_SHADER, VERT_SRC);
            let fs = compile_shader(gl, glow::FRAGMENT_SHADER, FRAG_SRC);
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            assert!(
                gl.get_program_link_status(program),
                "Vinyl shader link error: {}",
                gl.get_program_info_log(program)
            );
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            let vao = gl.create_vertex_array().expect("GL VAO");
            Self { program, vao }
        }
    }

    fn paint(
        &self,
        gl: &glow::Context,
        angle: f32,
        finish_id: i32,
        colors: [[f32; 3]; 3],
        album_tex: Option<glow::Texture>,
    ) {
        unsafe {
            gl.use_program(Some(self.program));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);

            let loc = |name: &str| gl.get_uniform_location(self.program, name);
            gl.uniform_1_f32(loc("u_angle").as_ref(), angle);
            gl.uniform_1_i32(loc("u_finish").as_ref(), finish_id);
            gl.uniform_3_f32_slice(loc("u_col0").as_ref(), &colors[0]);
            gl.uniform_3_f32_slice(loc("u_col1").as_ref(), &colors[1]);
            gl.uniform_3_f32_slice(loc("u_col2").as_ref(), &colors[2]);

            if let Some(tex) = album_tex {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(loc("u_album_tex").as_ref(), 0);
                gl.uniform_1_i32(loc("u_has_tex").as_ref(), 1);
            } else {
                gl.uniform_1_i32(loc("u_has_tex").as_ref(), 0);
            }

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}

unsafe fn compile_shader(gl: &glow::Context, kind: u32, src: &str) -> glow::Shader {
    let shader = gl.create_shader(kind).expect("GL shader");
    gl.shader_source(shader, src);
    gl.compile_shader(shader);
    assert!(
        gl.get_shader_compile_status(shader),
        "Vinyl shader compile error: {}",
        gl.get_shader_info_log(shader)
    );
    shader
}

/// Shortest signed angle from `a0` to `a1`, wrapping cleanly across -PI/+PI.
pub fn wrap_angle_delta(a0: f32, a1: f32) -> f32 {
    let mut d = a1 - a0;
    while d > std::f32::consts::PI { d -= TAU; }
    while d < -std::f32::consts::PI { d += TAU; }
    d
}

/// Rewinds the track when the left spool is spun by hand: one full
/// counter-clockwise turn = 25% of the track. Returns `(new_progress, delta)`.
pub fn apply_left_spool_drag_rewind(progress: f32, a0: f32, a1: f32) -> (f32, f32) {
    let d = wrap_angle_delta(a0, a1);
    ((progress + d / TAU * 0.25).clamp(0.0, 1.0), d)
}

/// Cassette spool geometry, in units of the spool's flange radius.
pub const CASSETTE_HUB_R: f32 = 0.34;
pub const CASSETTE_TAPE_MAX_R: f32 = 0.62;
pub const CASSETTE_TAPE_MIN_R: f32 = 0.36;

/// Wound-tape radii `(left, right)` for a track progress. Tape volume is
/// conserved (`left^2 + right^2` is constant), so the left spool empties
/// exactly as the right one fills - the behaviour shown in Spool.gif.
pub fn cassette_spool_radii(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    let t = p * std::f32::consts::FRAC_PI_2;
    let (s, c) = t.sin_cos();
    let (mx, mn) = (CASSETTE_TAPE_MAX_R, CASSETTE_TAPE_MIN_R);
    (
        (mx * mx * c * c + mn * mn * s * s).sqrt(),
        (mx * mx * s * s + mn * mn * c * c).sqrt(),
    )
}
