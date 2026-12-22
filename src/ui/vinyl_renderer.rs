use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2};

/// Flat top-down tonearm asset (`assets/quality/tonearm_flat.png`, 2048x1152 RGBA),
/// used ONLY when `VinylEngine::photorealistic` is enabled in Settings.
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

/// GPU vinyl/cassette shader + calm slow 6.0 RPM (10 s/rev) platter inertia + rigid outer-edge tonearm.
pub const PLATTER_RPM: f32 = 6.0;
pub const PLATTER_RPS: f32 = PLATTER_RPM / 60.0;
pub const PLATTER_RAD_PER_SEC: f32 = PLATTER_RPS * TAU;

pub struct VinylEngine {
    pub color_mode: VinylColorMode,
    pub finish: VinylFinish,
    pub custom_color: [f32; 3],
    /// `false` (default) = simplified mobile-matched vector tonearm + OpenGL stylized cassette reels.
    /// `true` = photographic `tonearm_flat.png` + `flanges_mechanism.png`.
    pub photorealistic: bool,
    /// `false` (default) = Reel (3-spoke flange with visible tape spools).
    /// `true` = Full Mode Art (continuous 360-degree spun-metal reel art).
    pub cassette_full_art: bool,
    /// Tape colour: `false` (default) = black, `true` = brown.
    pub cassette_tape_brown: bool,
    pub angle_rad: f32,
    pub angular_velocity: f32,
    /// Continuous (never wrapped) platter angle so multiplied cassette spool angles never jump at TAU.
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
    /// - Parked (paused/stopped): `83.0°` -> the whole arm clears the disc and
    ///   never encroaches on the media buttons.
    pub const TONEARM_PARK_DEG: f32 = 83.0;
    /// - Track start (`0:00`): `90.5°` -> stylus drops just inside the very outer edge at `0.989 R`.
    pub const TONEARM_OUTER_DEG: f32 = 90.5;
    /// - Track end (`100%`): `116.31°` -> sweeps to inner run-out groove at `0.425 R` (outside `0.37 R` label).
    pub const TONEARM_INNER_DEG: f32 = 116.31;
    pub const TONEARM_Y_NUDGE: f32 = 0.0;

    pub fn destroy(&self, gl: &glow::Context) {
        if let Ok(mut sh) = self.gl_shader.lock() {
            sh.destroy(gl);
        }
    }

    pub fn new(gl: &Arc<glow::Context>) -> Self {
        Self {
            color_mode: VinylColorMode::Black,
            finish: VinylFinish::PictureDisc,
            custom_color: [0.35, 0.24, 0.72],
            photorealistic: false,
            cassette_full_art: false,
            cassette_tape_brown: false,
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
                    0,
                    0.0,
                    false,
                    colors,
                    album_gl_tex,
                );
            })),
        };
        ui.painter().add(cb);
    }

    /// Renders a stylized mobile-matched cassette reel in OpenGL 3.3 Core:
    /// - `full_art == false` (`u_mode = 1`): Partial Art 3-spoke spun-metal flange +
    ///   double-beveled inner collar + recessed dark chamber + live matte-black wound tape.
    /// - `full_art == true` (`u_mode = 2`): Full Mode Art (continuous 360-degree spun-metal
    ///   artwork / finish from the 3-slot center spindle hub to the outer machined bezel).
    #[allow(clippy::too_many_arguments)]
    pub fn paint_cassette_reel_in_rect(
        &self,
        ui: &mut Ui,
        reel_rect: Rect,
        finish_override: Option<VinylFinish>,
        spool_angle: f32,
        wound_norm_01: f32,
        full_art: bool,
        album_palette: [[f32; 3]; 3],
        album_gl_tex: Option<glow::Texture>,
    ) {
        let finish_id = finish_override.unwrap_or(self.finish) as i32;
        let mode = if full_art { 2 } else { 1 };
        let tape_r = cassette_shader_tape_radius(wound_norm_01);
        let tape_brown = self.cassette_tape_brown;
        let colors = self.resolved_colors(album_palette);
        let shader = Arc::clone(&self.gl_shader);

        let cb = egui::PaintCallback {
            rect: reel_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                shader.lock().unwrap().paint(
                    painter.gl(),
                    spool_angle,
                    finish_id,
                    mode,
                    tape_r,
                    tape_brown,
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

        const IMG_W: f32 = 2048.0;
        const IMG_H: f32 = 1152.0;
        let pivot_img = Pos2::new(1349.0 * (IMG_W / 2720.0), 320.0 * (IMG_H / 1530.0));
        let stylus_img = Pos2::new(1203.0 * (IMG_W / 2720.0), 1447.0 * (IMG_H / 1530.0));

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

    /// Draws the turntable tonearm: defaults to the unified simplified vector arm
    /// matching the mobile app (`photorealistic == false`), or uses `tonearm_flat.png`
    /// when `"Photorealistic playback"` is enabled in Settings.
    pub fn paint_rigid_tonearm(&self, painter: &egui::Painter, disc_center: Pos2, disc_radius: f32) {
        if self.photorealistic && self.paint_asset_tonearm(painter, disc_center, disc_radius) {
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

/// Maps normalized wound-tape fraction `0.0..=1.0` onto the OpenGL shader's
/// visible tape chamber radius `[0.472 R .. 0.908 R]`.
pub fn cassette_shader_tape_radius(wound_norm_01: f32) -> f32 {
    0.472 + (0.908 - 0.472) * wound_norm_01.clamp(0.0, 1.0)
}

/// Helper to upload decoded RGBA8 cover artwork into an OpenGL 2D texture for the Vinyl/Cassette shader.
pub fn upload_rgba_to_gl_texture(
    gl: &glow::Context,
    existing: Option<glow::Texture>,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> glow::Texture {
    let w = width.clamp(1, 2048) as i32;
    let h = height.clamp(1, 2048) as i32;
    let expected_len = (w as usize) * (h as usize) * 4;
    unsafe {
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, None);
        if let Some(old) = existing {
            gl.delete_texture(old);
        }
        let tex = gl.create_texture().expect("create album GL texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR_MIPMAP_LINEAR as i32,
        );
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

        let slice_opt = if rgba.len() >= expected_len {
            Some(&rgba[..expected_len])
        } else {
            None
        };
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w,
            h,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(slice_opt),
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.bind_texture(glow::TEXTURE_2D, None);
        tex
    }
}

struct VinylGlShader {
    program: glow::Program,
    vao: glow::VertexArray,
    u_angle: Option<glow::UniformLocation>,
    u_finish: Option<glow::UniformLocation>,
    u_mode: Option<glow::UniformLocation>,
    u_tape_r: Option<glow::UniformLocation>,
    u_tape_brown: Option<glow::UniformLocation>,
    u_col0: Option<glow::UniformLocation>,
    u_col1: Option<glow::UniformLocation>,
    u_col2: Option<glow::UniformLocation>,
    u_album_tex: Option<glow::UniformLocation>,
    u_has_tex: Option<glow::UniformLocation>,
    destroyed: bool,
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
uniform int   u_finish;       // 0..15 matching VinylFinish enum (all 16 finishes)
uniform int   u_mode;         // 0 = Vinyl Disc, 1 = Cassette Spools (Partial Art + Tape), 2 = Cassette Full Art
uniform float u_tape_r;       // Dynamic tape outer radius (0.472 .. 0.908) when u_mode == 1
uniform int   u_tape_brown;   // 0 = matte-black graphite tape, 1 = warm brown magnetic tape
uniform vec3  u_col0;         // Primary color
uniform vec3  u_col1;         // Secondary color
uniform vec3  u_col2;         // Accent / highlight color
uniform int   u_has_tex;
uniform sampler2D u_album_tex;

const float PI  = 3.14159265359;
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

void eval_surface_finish(
    float r,
    vec2 ruv,
    float theta,
    float screen_ang,
    vec3 art_full,
    out vec3 col,
    out float alpha,
    out float sheen_mult
) {
    float micro_groove = sin(r * 460.0) * 0.026 + sin(r * 195.0) * 0.012;
    float track_band = smoothstep(0.008, 0.0, abs(r - 0.58)) * 0.055
                     + smoothstep(0.008, 0.0, abs(r - 0.77)) * 0.055;
    col = u_col0;
    alpha = 1.0;
    sheen_mult = 1.0;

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
        vec3 nebula = mix(vec3(0.42, 0.20, 0.62), vec3(0.14, 0.44, 0.56), fbm(ruv * 4.5 + 3.0));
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
}

void main() {
    float r = length(v_uv);
    if (r > 0.992) discard;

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

    float bow_tie = pow(abs(cos(screen_ang * 2.0 - 0.65)), 8.0) * 0.22;
    float secondary_sheen = pow(abs(cos(screen_ang * 2.0 + 0.95)), 16.0) * 0.09;

    vec3 surf_col;
    float surf_alpha;
    float sheen_mult;
    eval_surface_finish(r, ruv, theta, screen_ang, art_full, surf_col, surf_alpha, sheen_mult);

    // =========================================================================
    // MODES 1 & 2: DEFAULT MOBILE-MATCHED STYLIZED CASSETTE REELS
    // u_mode == 1 -> Partial Art (3 Spokes + Visible Matte-Black Tape Spools)
    // u_mode == 2 -> Full Mode Art (Continuous 360-deg Spun-Metal Artwork)
    // =========================================================================
    if (u_mode == 1 || u_mode == 2) {
        float spun_rings = sin(r * 580.0) * 0.022 + sin(r * 240.0) * 0.011;
        float aniso_lobe = pow(abs(cos(screen_ang * 2.0 - 0.68)), 5.0) * 0.20
                         + pow(abs(cos(screen_ang + 2.30)), 3.0) * 0.11;
        vec3 flange_col = surf_col + vec3(spun_rings) + vec3((aniso_lobe + secondary_sheen) * sheen_mult);
        if (u_finish != 12 && r < 0.435) {
            flange_col = mix(flange_col, art_label, 0.72);
        }
        flange_col *= (1.0 - smoothstep(0.125, 0.086, r) * 0.28);

        vec3 col = flange_col;

        if (u_mode == 1) {
            // Three 40-deg solid spokes spaced every 120 deg -> three 80-deg open windows
            float sec = mod(theta + PI, TAU / 3.0) - (PI / 3.0);
            float half_spoke = 0.34906585; // 20 deg -> 40 deg spoke width
            float arc_dist = (abs(sec) - half_spoke) * max(r, 0.45);
            float win_ang = smoothstep(-0.008, 0.008, arc_dist);
            float win_rad = smoothstep(0.448, 0.460, r) * (1.0 - smoothstep(0.928, 0.940, r));
            float in_window = win_ang * win_rad;

            // Double-beveled metallic inner collar ring (0.422 .. 0.456 R)
            float collar_groove = smoothstep(0.007, 0.0, abs(r - 0.426));
            float collar_ridge  = smoothstep(0.009, 0.0, abs(r - 0.444));
            col -= vec3(collar_groove * 0.22);
            col = mix(col, col + vec3(0.24), collar_ridge * (1.0 - in_window));

            // Die-cut metallic chamfer along the 3 cutout window borders
            float spoke_bevel = smoothstep(0.018, 0.003, abs(arc_dist)) * win_rad;
            float inner_arc_bevel = smoothstep(0.014, 0.002, abs(r - 0.456)) * win_ang;
            float outer_arc_bevel = smoothstep(0.014, 0.002, abs(r - 0.934)) * win_ang;
            float key_light = 0.55 + 0.45 * cos(screen_ang + 2.30);
            vec3 bevel_tint = mix(vec3(0.68, 0.71, 0.76), u_col2 + vec3(0.25), 0.35) * key_light;

            // Pitch-black recessed tape chamber + live conserved MATTE-BLACK wound magnetic tape
            vec3 chamber_rgb = vec3(0.016, 0.018, 0.024) * (0.75 + 0.25 * smoothstep(0.94, 0.50, r));

            float in_tape = smoothstep(0.454, 0.462, r) * (1.0 - smoothstep(u_tape_r - 0.007, u_tape_r + 0.007, r));
            float layer_idx = floor((r - 0.455) * 115.0);
            float layer_hash = hash21(vec2(layer_idx, 7.3));
            float fine_windings = sin(r * 720.0) * 0.5 + 0.5;
            float tape_aniso = pow(abs(cos(screen_ang * 2.0 - 0.62)), 6.0) * 0.115
                             + pow(abs(cos(screen_ang + 2.25)), 4.0) * 0.055;
            float base_graphite = mix(0.055, 0.132, fine_windings * 0.65 + layer_hash * 0.35);
            vec3 tape_rgb;
            if (u_tape_brown != 0) {
                float base_brown = mix(0.115, 0.265, fine_windings * 0.65 + layer_hash * 0.35);
                tape_rgb = vec3(base_brown * 1.16, base_brown * 0.86, base_brown * 0.60)
                         + vec3(tape_aniso * 1.15, tape_aniso * 0.90, tape_aniso * 0.65);
            } else {
                tape_rgb = vec3(base_graphite, base_graphite * 1.02, base_graphite * 1.08) + vec3(tape_aniso);
            }

            // Crisp outer tape winding lip + rotating silver splice/leader tick
            float tape_lip = smoothstep(0.011, 0.001, abs(r - u_tape_r + 0.005)) * step(0.485, u_tape_r);
            vec3 lip_tint = (u_tape_brown != 0) ? vec3(0.32, 0.25, 0.17) : vec3(0.20, 0.21, 0.24);
            vec3 black_tape_rgb = tape_rgb + lip_tint * tape_lip;
            float splice_r = mix(0.47, u_tape_r, 0.68);
            float splice = smoothstep(0.010, 0.001, abs(r - splice_r))
                         * smoothstep(0.16, 0.02, abs(mod(theta + PI + 0.55, TAU) - PI))
                         * step(0.54, u_tape_r);
            black_tape_rgb = mix(black_tape_rgb, vec3(0.52, 0.55, 0.60), splice * 0.65);

            vec3 window_rgb = mix(chamber_rgb, black_tape_rgb, in_tape);
            col = mix(col, window_rgb, in_window);
            col = mix(col, bevel_tint, clamp((spoke_bevel + inner_arc_bevel + outer_arc_bevel) * 0.72, 0.0, 0.85));
        }

        // Outer machined metallic bezel rim (0.938 .. 0.992 R)
        float in_rim = smoothstep(0.934, 0.943, r);
        float rim_t = clamp((r - 0.938) / 0.052, 0.0, 1.0);
        float rim_prof = sin(rim_t * PI);
        float rim_light = 0.74 + 0.28 * cos(screen_ang + 2.30) + 0.04 * sin(screen_ang * 7.0);
        vec3 rim_metal = mix(vec3(0.66, 0.69, 0.74), u_col2 * 0.55 + vec3(0.45), 0.28)
                       * (0.52 + 0.68 * rim_prof) * rim_light;
        col = mix(col, rim_metal, in_rim);
        col *= (1.0 - smoothstep(0.006, 0.0, abs(r - 0.937)) * 0.45);

        // Center 3-slot machined steel spindle hub (0.000 .. 0.092 R)
        if (r < 0.096) {
            float hub_mask = 1.0 - smoothstep(0.086, 0.095, r);
            float hub_dome = 0.68 + 0.34 * cos(screen_ang + 2.25);
            vec3 hub_col = vec3(0.74, 0.77, 0.82) * hub_dome;
            hub_col *= (1.0 - smoothstep(0.080, 0.090, r) * 0.48);

            float slot_sec = mod(theta + PI, TAU / 3.0) - (PI / 3.0);
            float slot_arc = abs(slot_sec) * max(r, 0.03);
            float in_slot = (1.0 - smoothstep(0.007, 0.012, slot_arc))
                          * smoothstep(0.024, 0.030, r)
                          * (1.0 - smoothstep(0.072, 0.079, r));
            hub_col = mix(hub_col, vec3(0.10, 0.11, 0.14), in_slot);

            float center_pin = 1.0 - smoothstep(0.023, 0.029, r);
            hub_col = mix(hub_col, vec3(0.05, 0.06, 0.08), center_pin);
            col = mix(col, hub_col, hub_mask);
        }

        float edge_aa = 1.0 - smoothstep(0.978, 0.992, r);
        frag_color = vec4(col, edge_aa);
        return;
    }

    // =========================================================================
    // MODE 0: TURNTABLE VINYL PLATTER
    // =========================================================================
    if (r < 0.026) discard;

    vec3 col = surf_col;
    float alpha = surf_alpha;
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
            Self {
                program,
                vao,
                u_angle: gl.get_uniform_location(program, "u_angle"),
                u_finish: gl.get_uniform_location(program, "u_finish"),
                u_mode: gl.get_uniform_location(program, "u_mode"),
                u_tape_r: gl.get_uniform_location(program, "u_tape_r"),
                u_tape_brown: gl.get_uniform_location(program, "u_tape_brown"),
                u_col0: gl.get_uniform_location(program, "u_col0"),
                u_col1: gl.get_uniform_location(program, "u_col1"),
                u_col2: gl.get_uniform_location(program, "u_col2"),
                u_album_tex: gl.get_uniform_location(program, "u_album_tex"),
                u_has_tex: gl.get_uniform_location(program, "u_has_tex"),
                destroyed: false,
            }
        }
    }

    /// Zero-stall vinyl/cassette draw: uses cached uniform locations & zero `glGetIntegerv` queries!
    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        gl: &glow::Context,
        angle: f32,
        finish_id: i32,
        mode: i32,
        tape_r: f32,
        tape_brown: bool,
        colors: [[f32; 3]; 3],
        album_tex: Option<glow::Texture>,
    ) {
        if self.destroyed {
            return;
        }
        unsafe {
            gl.use_program(Some(self.program));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);

            gl.uniform_1_f32(self.u_angle.as_ref(), angle);
            gl.uniform_1_i32(self.u_finish.as_ref(), finish_id);
            gl.uniform_1_i32(self.u_mode.as_ref(), mode);
            gl.uniform_1_f32(self.u_tape_r.as_ref(), tape_r);
            gl.uniform_1_i32(self.u_tape_brown.as_ref(), if tape_brown { 1 } else { 0 });
            gl.uniform_3_f32_slice(self.u_col0.as_ref(), &colors[0]);
            gl.uniform_3_f32_slice(self.u_col1.as_ref(), &colors[1]);
            gl.uniform_3_f32_slice(self.u_col2.as_ref(), &colors[2]);

            gl.active_texture(glow::TEXTURE0);
            if let Some(tex) = album_tex {
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(self.u_album_tex.as_ref(), 0);
                gl.uniform_1_i32(self.u_has_tex.as_ref(), 1);
            } else {
                gl.uniform_1_i32(self.u_has_tex.as_ref(), 0);
            }

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );
        }
    }
}

impl VinylGlShader {
    fn destroy(&mut self, gl: &glow::Context) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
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
    while d < -std::f32::consts::PI { d -= TAU; }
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
/// exactly as the right one fills - the behaviour shown in `reference_assets/Spool.gif`.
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

/// Exact analytical 2D circle-to-circle tangent solver in screen coordinates (`+x` right, `+y` down).
/// `s1` and `s2` are wrap senses (`+1.0` = clockwise / increasing angle, `-1.0` = counter-clockwise).
/// Returns `(angle_on_c1, angle_on_c2, point_on_c1, point_on_c2)`.
pub fn solve_circle_tangent(
    c1: (f32, f32),
    r1: f32,
    s1: f32,
    c2: (f32, f32),
    r2: f32,
    s2: f32,
) -> (f32, f32, (f32, f32), (f32, f32)) {
    let dx = c2.0 - c1.0;
    let dy = c2.1 - c1.1;
    let d = dx.hypot(dy).max(1e-4);
    let phi = dy.atan2(dx);
    let same_sense = (s1 * s2) > 0.0;
    let r_eff = if same_sense { r1 - r2 } else { r1 + r2 };
    let ratio = (r_eff / d).clamp(-0.999, 0.999);
    let beta = ratio.acos();
    let a1 = phi - s1 * beta;
    let a2 = if same_sense {
        a1
    } else {
        a1 + std::f32::consts::PI
    };
    let p1 = (c1.0 + a1.cos() * r1, c1.1 + a1.sin() * r1);
    let p2 = (c2.0 + a2.cos() * r2, c2.1 + a2.sin() * r2);
    (a1, a2, p1, p2)
}

/// Appends points stepping smoothly around circle `(c, r)` from `a_start` to `a_end` in
/// wrap direction `sense` (`+1.0` CW, `-1.0` CCW).
pub fn append_tangent_wrap_arc(
    out: &mut Vec<(f32, f32)>,
    c: (f32, f32),
    r: f32,
    a_start: f32,
    a_end: f32,
    sense: f32,
    steps: usize,
) {
    let mut delta = (a_end - a_start).rem_euclid(TAU);
    if sense < 0.0 && delta > 0.0 {
        delta -= TAU;
    }
    let n = steps.max(2);
    for i in 0..=n {
        let a = a_start + delta * (i as f32 / n as f32);
        out.push((c.0 + a.cos() * r, c.1 + a.sin() * r));
    }
}

/// Complete mathematically tangent tape path from Supply reel -> R1 (CW) -> R2 (CCW) -> R3 (CW) -> Take-up reel.
/// Returns `(polyline_points, r2_exit_point, r3_entry_point)` so the magnetic head and LED strip
/// anchor cleanly to the exact `R2 -> R3` tape run.
pub fn compute_cassette_tape_path(
    supply_c: (f32, f32),
    supply_r: f32,
    r1: (f32, f32),
    r2: (f32, f32),
    r3: (f32, f32),
    roller_tape_r: f32,
    takeup_c: (f32, f32),
    takeup_r: f32,
) -> (Vec<(f32, f32)>, (f32, f32), (f32, f32)) {
    let (_a_sup, a_r1_in, p_sup, _p_r1_in) =
        solve_circle_tangent(supply_c, supply_r, 1.0, r1, roller_tape_r, 1.0);
    let (a_r1_out, a_r2_in, _p_r1_out, _p_r2_in) =
        solve_circle_tangent(r1, roller_tape_r, 1.0, r2, roller_tape_r, -1.0);
    let (a_r2_out, a_r3_in, p_r2_out, p_r3_in) =
        solve_circle_tangent(r2, roller_tape_r, -1.0, r3, roller_tape_r, 1.0);
    let (a_r3_out, _a_tak, _p_r3_out, p_tak) =
        solve_circle_tangent(r3, roller_tape_r, 1.0, takeup_c, takeup_r, 1.0);

    let mut pts = Vec::with_capacity(48);
    pts.push(p_sup);
    append_tangent_wrap_arc(&mut pts, r1, roller_tape_r, a_r1_in, a_r1_out, 1.0, 12);
    append_tangent_wrap_arc(&mut pts, r2, roller_tape_r, a_r2_in, a_r2_out, -1.0, 14);
    append_tangent_wrap_arc(&mut pts, r3, roller_tape_r, a_r3_in, a_r3_out, 1.0, 12);
    pts.push(p_tak);
    (pts, p_r2_out, p_r3_in)
}
