use std::sync::{Arc, Mutex};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, Ui};

use crate::audio::beat_tracker::BeatTrackProfile;

const SPEAKER_PHOTO_PAPER_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_paper.png");
const SPEAKER_PHOTO_WOVEN_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_woven.png");
const SPEAKER_PHOTO_ALU_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_aluminum.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SpeakerConeFinish { Paper = 0, Woven = 1, BrushedAluminum = 2 }
impl SpeakerConeFinish {
    pub const ALL: [Self; 3] = [Self::Paper, Self::Woven, Self::BrushedAluminum];
    pub fn from_index(idx: usize) -> Self { Self::ALL.get(idx).copied().unwrap_or(Self::Paper) }
    pub fn label(self) -> &'static str { match self { Self::Paper => "Paper", Self::Woven => "Woven", Self::BrushedAluminum => "Brushed aluminum" } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SpeakerColorMode { Graphite = 0, MatchAlbumArt = 1, Custom = 2 }
impl SpeakerColorMode {
    pub const ALL: [Self; 3] = [Self::Graphite, Self::MatchAlbumArt, Self::Custom];
    pub fn from_index(idx: usize) -> Self { Self::ALL.get(idx).copied().unwrap_or(Self::MatchAlbumArt) }
    pub fn label(self) -> &'static str { match self { Self::Graphite => "Graphite", Self::MatchAlbumArt => "Match album art", Self::Custom => "Custom" } }
}

pub const SPEAKER_PRESET_SWATCHES: [[f32; 3]; 8] = [
    [0.957, 0.722, 0.855], [0.478, 0.525, 0.706], [0.204, 0.243, 0.329], [0.518, 0.361, 0.424],
    [0.494, 0.282, 0.345], [0.424, 0.502, 0.424], [0.290, 0.282, 0.267], [0.643, 0.635, 0.651],
];

pub struct SpeakerEngine {
    pub cone_finish: SpeakerConeFinish,
    pub color_mode: SpeakerColorMode,
    pub custom_color: [f32; 3],
    pub whole_view: bool,
    pub move_with_music: bool,
    pub dual_output: bool,
    pub photorealistic: bool,
    pub bass_env: f32,
    pub boom_wave_prog: f32,
    pub boom_wave_strength: f32,
    pub phase_secs: f32,
    gl_shader: Arc<Mutex<SpeakerGlShader>>,
}

impl SpeakerEngine {
    pub fn new(gl: &Arc<glow::Context>) -> Self {
        Self {
            cone_finish: SpeakerConeFinish::Paper,
            color_mode: SpeakerColorMode::MatchAlbumArt,
            custom_color: SPEAKER_PRESET_SWATCHES[1],
            whole_view: true,
            move_with_music: true,
            dual_output: false,
            photorealistic: false,
            bass_env: 0.0,
            boom_wave_prog: -1.0,
            boom_wave_strength: 0.0,
            phase_secs: 0.0,
            gl_shader: Arc::new(Mutex::new(SpeakerGlShader::new(gl))),
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        if let Ok(mut sh) = self.gl_shader.lock() { sh.destroy(gl); }
    }

    /// Updates woofer excursion and expanding white boom circle synchronized to the
    /// live song's real low-passed bass envelope and detected BPM beat onsets.
    /// Completely settles to 0.0 (zero motion) whenever playback is paused or stopped.
    pub fn update_physics_with_audio(
        &mut self,
        dt_secs: f32,
        is_playing: bool,
        pos_secs: f32,
        beat_track: Option<&BeatTrackProfile>,
    ) {
        let dt = dt_secs.clamp(0.0, 0.05);
        if !is_playing || !self.move_with_music {
            // Smoothly return cone & boom wave to dead rest when no music is playing.
            let decay = (dt * 14.0).min(1.0);
            self.bass_env += (0.0 - self.bass_env) * decay;
            if self.bass_env.abs() < 0.002 {
                self.bass_env = 0.0;
            }
            self.boom_wave_strength = (self.boom_wave_strength - dt * 5.0).max(0.0);
            if self.boom_wave_strength <= 0.002 {
                self.boom_wave_strength = 0.0;
                self.boom_wave_prog = -1.0;
            }
            return;
        }

        self.phase_secs = (self.phase_secs + dt) % 1000.0;

        if let Some(bt) = beat_track {
            // Real audio-driven woofer excursion from 140 Hz low-passed bass energy at live timestamp!
            let raw_bass = bt.sample_bass(pos_secs);
            let shaped_bass = if raw_bass < 0.07 {
                0.0
            } else {
                ((raw_bass - 0.07) / 0.93).powf(1.25).clamp(0.0, 1.0)
            };

            // Add punchy transient kick lift & launch expanding white boom circle on real detected beats!
            let beat_info = bt.recent_beat_age(pos_secs).or_else(|| {
                let p = (60.0 / bt.bpm.clamp(70.0, 172.0)).clamp(0.35, 0.85);
                Some((pos_secs % p, p))
            });
            if let Some((age, period)) = beat_info {
                let wave_dur = (period * 0.82).clamp(0.28, 0.56);
                let kick_attack = if age < 0.055 {
                    (age / 0.055).powf(0.6)
                } else {
                    (-((age - 0.055) / (period * 0.42).max(0.14)) * 2.8).exp()
                };
                let target_exc = (shaped_bass * 0.65 + kick_attack * (0.35 + 0.35 * shaped_bass)).clamp(0.0, 1.0);
                let rate = if target_exc > self.bass_env { 30.0 } else { 12.0 };
                self.bass_env += (target_exc - self.bass_env) * (dt * rate).min(1.0);

                if age <= wave_dur {
                    let wp = (age / wave_dur).clamp(0.0, 1.0);
                    let fade_in = (wp / 0.10).min(1.0);
                    let fade_out = (1.0 - ((wp - 0.24) / 0.76).max(0.0)).powf(1.35);
                    self.boom_wave_prog = wp;
                    self.boom_wave_strength = (fade_in * fade_out * (0.55 + 0.45 * shaped_bass)).clamp(0.0, 1.0);
                } else {
                    self.boom_wave_prog = -1.0;
                    self.boom_wave_strength = 0.0;
                }
            } else {
                let rate = if shaped_bass > self.bass_env { 24.0 } else { 10.0 };
                self.bass_env += (shaped_bass * 0.75 - self.bass_env) * (dt * rate).min(1.0);
                self.boom_wave_strength = (self.boom_wave_strength - dt * 4.5).max(0.0);
                if self.boom_wave_strength <= 0.002 {
                    self.boom_wave_prog = -1.0;
                }
            }
        } else {
            // Fallback for streams without a local beat profile: rhythmic 120 BPM pulse
            // matching vinyl/tape-reel playback motion (0.50s/beat).
            let period = 0.50_f32;
            let beat_t = (self.phase_secs % period) / period;
            let target = if beat_t < 0.20 {
                (beat_t / 0.20).powf(0.65)
            } else if beat_t < 0.76 {
                (-((beat_t - 0.20) / 0.56) * 2.8).exp()
            } else {
                0.0
            };
            let rate = if target > self.bass_env { 22.0 } else { 10.0 };
            self.bass_env += (target * 0.78 - self.bass_env) * (dt * rate).min(1.0);
            if beat_t <= 0.80 {
                let wp = (beat_t / 0.80).clamp(0.0, 1.0);
                let fade_in = (wp / 0.10).min(1.0);
                let fade_out = (1.0 - ((wp - 0.24) / 0.76).max(0.0)).powf(1.35);
                self.boom_wave_prog = wp;
                self.boom_wave_strength = (fade_in * fade_out * 0.65).clamp(0.0, 1.0);
            } else {
                self.boom_wave_prog = -1.0;
                self.boom_wave_strength = 0.0;
            }
        }
    }

    pub fn update_physics(&mut self, dt_secs: f32, is_playing: bool) {
        self.update_physics_with_audio(dt_secs, is_playing, self.phase_secs, None);
    }

    pub fn resolved_cone_tint(&self, album_palette: [[f32; 3]; 3]) -> [f32; 3] {
        match self.color_mode {
            SpeakerColorMode::Graphite => [0.28, 0.29, 0.31],
            SpeakerColorMode::MatchAlbumArt => {
                let c = album_palette[0];
                if (c[0] + c[1] + c[2]) / 3.0 < 0.08 {
                    [0.36, 0.37, 0.41]
                } else {
                    [
                        (c[0] * 0.74 + 0.14).clamp(0.14, 0.90),
                        (c[1] * 0.74 + 0.14).clamp(0.14, 0.90),
                        (c[2] * 0.74 + 0.16).clamp(0.14, 0.92),
                    ]
                }
            }
            SpeakerColorMode::Custom => self.custom_color,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_speaker_in_rect(
        &self,
        ui: &mut Ui,
        rect: Rect,
        finish_override: Option<SpeakerConeFinish>,
        tint_override: Option<[f32; 3]>,
        album_palette: [[f32; 3]; 3],
        album_gl_tex: Option<glow::Texture>,
        excursion_override: Option<f32>,
        boom_override: Option<(f32, f32)>,
        show_dust_cap_art: bool,
    ) {
        let finish = finish_override.unwrap_or(self.cone_finish) as i32;
        let color_mode = self.color_mode as i32;
        let tint = tint_override.unwrap_or_else(|| self.resolved_cone_tint(album_palette));
        let excursion = excursion_override.unwrap_or(self.bass_env);
        let (boom_p, boom_s) = boom_override.unwrap_or((self.boom_wave_prog, self.boom_wave_strength));
        let photo_flag = if self.photorealistic { 1 } else { 0 };
        let has_art_flag = if show_dust_cap_art { 1 } else { 0 };
        let shader = Arc::clone(&self.gl_shader);
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                shader.lock().unwrap().paint(
                    painter.gl(),
                    finish,
                    color_mode,
                    photo_flag,
                    has_art_flag,
                    excursion,
                    boom_p,
                    boom_s,
                    tint,
                    album_gl_tex,
                );
            })),
        });
    }

    /// Outer-rim-blended 280° circular status bar at `r = 0.8857` (`0.915 * R_rim`).
    /// Draws a subtle, rim-blended unplayed track groove across the full 130°..410° sweep
    /// so the user can see where the track will finish, overlaid by the glowing adaptive elapsed arc.

    /// Cached smooth Gaussian 2.5D drop shadow (avoids stacked hard circle_filled rings).
    pub fn paint_feathered_drop_shadow(painter: &egui::Painter, center: Pos2, rim_radius: f32) {
        let ctx = painter.ctx();
        let key = egui::Id::new("rechord_speaker_25d_shadow_v2");
        let tex_id = if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
            handle.id()
        } else {
            let side = 256usize;
            let half = side as f32 * 0.5;
            let mut pixels = vec![Color32::TRANSPARENT; side * side];
            for y in 0..side {
                let ny = (y as f32 + 0.5 - half) / half;
                for x in 0..side {
                    let nx = (x as f32 + 0.5 - half) / half;
                    let r = nx.hypot(ny * 1.03);
                    let body = if r <= 0.76 { 1.0 } else { (-((r - 0.76) / 0.125).powi(2)).exp() };
                    let dir_weight = ((ny + 0.72) / 1.45).clamp(0.0, 1.0).powf(0.85);
                    let dither = (((x * 73 + y * 151) & 15) as f32 / 15.0 - 0.5) * (1.2 / 255.0);
                    let alpha = ((body * dir_weight * 0.62 + dither).clamp(0.0, 1.0) * 255.0).round() as u8;
                    pixels[y * side + x] = Color32::from_black_alpha(alpha);
                }
            }
            let img = egui::ColorImage { size: [side, side], pixels };
            let handle = ctx.load_texture("rechord_speaker_25d_shadow_v2", img, egui::TextureOptions::LINEAR);
            let id = handle.id();
            ctx.data_mut(|d| d.insert_temp(key, handle));
            id
        };
        let shadow_rect = Rect::from_center_size(
            center + egui::vec2(0.0, rim_radius * 0.055),
            egui::Vec2::splat(rim_radius * 2.32),
        );
        painter.image(tex_id, shadow_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }

    pub fn paint_surround_progress_arc(
        painter: &egui::Painter,
        center: Pos2,
        rim_radius: f32,
        progress_01: f32,
        track_accent: Color32,
    ) {
        let r_arc = rim_radius * 0.8857;
        let (start_deg, sweep_deg) = (130.0_f32, 280.0_f32);
        let p = progress_01.clamp(0.0, 1.0);
        let end_deg = start_deg + p * sweep_deg;

        let blended_tint = Color32::from_rgb(
            ((track_accent.r() as u16 * 82 + 46 * 18) / 100).min(255) as u8,
            ((track_accent.g() as u16 * 82 + 46 * 18) / 100).min(255) as u8,
            ((track_accent.b() as u16 * 82 + 54 * 18) / 100).min(255) as u8,
        );
        let core_tint = Color32::from_rgb(
            (track_accent.r() as u16 * 65 / 100 + 92).min(255) as u8,
            (track_accent.g() as u16 * 65 / 100 + 92).min(255) as u8,
            (track_accent.b() as u16 * 65 / 100 + 92).min(255) as u8,
        );

        // 1. Subtle rim-blended full 280° track bar (clearly shows start at 130° and stop at 410°!).
        let full_pts: Vec<Pos2> = (0..=96)
            .map(|i| {
                let a = (start_deg + sweep_deg * (i as f32 / 96.0)).to_radians();
                Pos2::new(center.x + a.cos() * r_arc, center.y + a.sin() * r_arc)
            })
            .collect();
        let track_w = (rim_radius * 0.011).max(2.0);
        // Soft dark recessed channel + subtle muted rim-blended track line
        painter.add(egui::Shape::line(
            full_pts.clone(),
            Stroke::new(track_w + 2.5, Color32::from_rgba_unmultiplied(8, 10, 14, 110)),
        ));
        let unplayed_col = Color32::from_rgba_unmultiplied(
            ((blended_tint.r() as u16 + 150) / 2).min(255) as u8,
            ((blended_tint.g() as u16 + 150) / 2).min(255) as u8,
            ((blended_tint.b() as u16 + 160) / 2).min(255) as u8,
            56,
        );
        painter.add(egui::Shape::line(full_pts, Stroke::new(track_w, unplayed_col)));
        // Subtle rounded end-cap markers at 130° (start) and 410° (end) so stop point is crisp.
        for cap_deg in [start_deg, start_deg + sweep_deg] {
            let ca = cap_deg.to_radians();
            let cp = Pos2::new(center.x + ca.cos() * r_arc, center.y + ca.sin() * r_arc);
            painter.circle_filled(cp, track_w * 0.58, unplayed_col);
        }

        // 2. Active track-adaptive played arc (`130° .. end_deg`).
        if p > 0.004 {
            let steps = ((p * 96.0).ceil() as usize).max(4);
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = (start_deg + (end_deg - start_deg) * (i as f32 / steps as f32)).to_radians();
                    Pos2::new(center.x + a.cos() * r_arc, center.y + a.sin() * r_arc)
                })
                .collect();
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new((rim_radius * 0.028).max(4.0), Color32::from_rgba_unmultiplied(blended_tint.r(), blended_tint.g(), blended_tint.b(), 88)),
            ));
            painter.add(egui::Shape::line(
                pts,
                Stroke::new((rim_radius * 0.012).max(2.2), Color32::from_rgba_unmultiplied(core_tint.r(), core_tint.g(), core_tint.b(), 225)),
            ));
        }

        // 3. Leading white circular scrubber bead.
        let ea = end_deg.to_radians();
        let bead = Pos2::new(center.x + ea.cos() * r_arc, center.y + ea.sin() * r_arc);
        let br = (rim_radius * 0.028).max(4.5);
        painter.circle_filled(bead + egui::vec2(0.0, 1.5), br * 1.15, Color32::from_black_alpha(140));
        painter.circle_filled(bead, br, Color32::from_rgb(248, 246, 255));
        painter.circle_stroke(bead, br, Stroke::new(1.5, Color32::from_rgba_unmultiplied(track_accent.r(), track_accent.g(), track_accent.b(), 190)));
    }
}

struct SpeakerGlShader {
    program: glow::Program,
    vao: glow::VertexArray,
    photo_texs: [glow::Texture; 3],
    u_finish: Option<glow::UniformLocation>,
    u_color_mode: Option<glow::UniformLocation>,
    u_photo: Option<glow::UniformLocation>,
    u_has_art: Option<glow::UniformLocation>,
    u_excursion: Option<glow::UniformLocation>,
    u_boom_p: Option<glow::UniformLocation>,
    u_boom_s: Option<glow::UniformLocation>,
    u_tint: Option<glow::UniformLocation>,
    u_album_tex: Option<glow::UniformLocation>,
    u_has_tex: Option<glow::UniformLocation>,
    u_photo_tex: Option<glow::UniformLocation>,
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

uniform int u_finish;
uniform int u_color_mode;
uniform int u_photo;
uniform int u_has_art;
uniform float u_excursion;
uniform float u_boom_p;
uniform float u_boom_s;
uniform vec3 u_tint;
uniform int u_has_tex;
uniform sampler2D u_album_tex;
uniform sampler2D u_photo_tex;

const float PI = 3.14159265359;
const float TAU = 6.28318530718;

void main() {
    vec2 uv_d = vec2(v_uv.x, -v_uv.y);
    float r_base = length(uv_d);
    if (r_base > 1.02) discard;

    float r_rim = 0.968;
    float r_ring_in = 0.892;
    float r_lock = 0.868;
    float r_cone_out = 0.708;
    float r_cone_in = 0.332;
    float r_dc = 0.318;

    float exc_pos = max(u_excursion, 0.0);
    float flex_w = smoothstep(r_lock, r_cone_out, r_base);
    vec2 uv_s = uv_d / max(1.0 + 0.115 * u_excursion * flex_w, 0.78);
    float r = length(uv_s);
    float ang = atan(uv_s.y, uv_s.x);
    vec2 uv_dc = uv_s - vec2(0.0, 0.010 - 0.005 * exc_pos);
    float r_dc_l = length(uv_dc);

    vec3 col = vec3(0.0);
    float alpha = 1.0 - smoothstep(r_rim - 0.010, r_rim + 0.005, r_base);

    if (u_photo != 0) {
        vec2 p_uv = clamp(uv_s * 0.5 + 0.5, 0.0, 1.0);
        vec4 p_sample = texture(u_photo_tex, p_uv);
        col = p_sample.rgb;
        alpha = min(alpha, p_sample.a);
        if (u_color_mode != 0) {
            float c_mask = smoothstep(r_cone_in - 0.010, r_cone_in + 0.014, r_dc_l)
                         * (1.0 - smoothstep(r_cone_out - 0.014, r_cone_out + 0.008, r));
            float lum = dot(col, vec3(0.299, 0.587, 0.114));
            vec3 raw_tint = (u_finish == 2)
                ? (lum / 0.54) * (u_tint * 0.44 + vec3(0.45))
                : (lum / 0.30) * u_tint * 0.78;
            vec3 soft_tint = raw_tint / (vec3(1.0) + max(raw_tint - vec3(0.82), vec3(0.0)) * 1.4);
            col = mix(col, clamp(soft_tint, 0.0, 1.0), c_mask * 0.86);
        }
    } else {
        vec2 dir_b = uv_d / max(r_base, 0.0001);
        vec2 dir_s = uv_s / max(r, 0.0001);
        float cone_t = clamp((r - r_dc) / max(r_cone_out - r_dc, 0.001), 0.0, 1.0);
        float cone_u = pow(cone_t, 0.80);
        float top_lip = clamp(-dir_s.y * 0.90 - dir_s.x * 0.24, 0.0, 1.0);
        float bot_bowl = clamp(dir_s.y * 0.88 + dir_s.x * 0.22, 0.0, 1.0);
        float overhang_sh = 1.0 - (0.46 - 0.06 * exc_pos) * smoothstep(0.42, 0.98, cone_t) * pow(top_lip, 1.30);
        float lower_lift = 1.0 + 0.24 * smoothstep(0.22, 0.85, cone_t) * pow(bot_bowl, 1.25);
        vec2 d_dc = uv_dc / max(r_dc_l, 0.0001);
        float dc_down = clamp(d_dc.y * 0.92 + d_dc.x * 0.24, 0.0, 1.0);
        float dc_up = clamp(-d_dc.y * 0.78 - d_dc.x * 0.52, 0.0, 1.0);
        float dc_cast = 1.0 - 0.62 * exp(-pow(max(r_dc_l - r_dc, 0.0) / 0.056, 2.0)) * pow(dc_down, 1.35);
        float dc_lift = 1.0 + 0.26 * exp(-pow(max(r_dc_l - (r_dc + 0.024), 0.0) / 0.048, 2.0)) * pow(dc_up, 1.40);
        float throat_dp = (0.68 + 0.05 * exc_pos) + (0.32 - 0.05 * exc_pos) * pow(cone_t, 0.52);
        vec3 L_key = normalize(vec3(-0.22, -0.68, 0.70));
        float slp = 0.36 + 0.22 * cone_t;
        vec3 cn_n = vec3(-dir_s * slp, sqrt(max(1.0 - slp * slp, 0.0)));
        float cn_ndl = clamp(dot(cn_n, L_key), 0.0, 1.0);
        float dish_shade = (0.50 + 0.82 * pow(cn_ndl, 1.12))
                         * overhang_sh * lower_lift * dc_lift * throat_dp * dc_cast;

        if (r_base >= r_ring_in) {
            float t_fl = clamp((r_base - r_ring_in) / max(r_rim - r_ring_in, 0.001), 0.0, 1.0);
            float prof = (t_fl < 0.15) ? mix(0.42, 0.92, t_fl / 0.15)
                : (t_fl < 0.80 ? (0.90 + 0.10 * sin((t_fl - 0.15) / 0.65 * PI)) : mix(1.06, 0.56, (t_fl - 0.80) / 0.20));
            float top_bias = clamp(0.66 + 0.34 * (-dir_b.y * 0.85 - dir_b.x * 0.28), 0.36, 1.24);
            col = vec3(0.11, 0.115, 0.13) * prof * top_bias * 1.45;
            float lip_hi = exp(-pow((r_base - (r_rim - 0.011)) / 0.0055, 2.0))
                         * pow(clamp(-dir_b.y * 0.88 - dir_b.x * 0.30, 0.0, 1.0), 1.4) * 0.16;
            float in_hi  = exp(-pow((r_base - (r_ring_in + 0.008)) / 0.0050, 2.0))
                         * pow(clamp(-dir_b.y * 0.88 - dir_b.x * 0.30, 0.0, 1.0), 1.5) * 0.12;
            col += vec3(lip_hi + in_hi);
        } else if (r_base >= r_lock) {
            float t_gv = clamp(abs(r_base - 0.882) / 0.014, 0.0, 1.0);
            float gv_sh = 0.65 + 0.35 * clamp(dir_b.y * 0.8 + 0.3, 0.0, 1.0);
            col = vec3(0.028, 0.030, 0.040) * (0.68 + 0.60 * t_gv) * gv_sh;
        } else if (r >= r_cone_out) {
            float t_sr = clamp((r - r_cone_out) / max(r_lock - r_cone_out, 0.001), 0.0, 1.0);
            float sin_sr = max(sin(t_sr * PI), 0.0);
            float torus = sqrt(max(1.0 - pow(t_sr * 2.0 - 1.0, 2.0), 0.0));
            float k_ang = clamp(-dir_s.y * 0.88 - dir_s.x * 0.32, 0.0, 1.0);
            float b_env = 0.28 + 0.72 * clamp(0.50 - 0.44 * dir_s.y - 0.18 * dir_s.x, 0.0, 1.0);
            float top_sp = (0.25 * pow(k_ang, 1.65) + 0.11 * pow(k_ang, 5.0)) * exp(-pow((t_sr - 0.52) / 0.22, 2.0));
            float bot_bn = 0.043 * pow(clamp(dir_s.y * 0.90 + dir_s.x * 0.18, 0.0, 1.0), 2.0) * exp(-pow((t_sr - 0.32) / 0.18, 2.0));
            float trench = 1.0 - 0.84 * (exp(-pow(t_sr / 0.070, 2.0)) + exp(-pow((1.0 - t_sr) / 0.070, 2.0)));
            col = vec3((0.052 + 0.11 * torus * b_env) * pow(sin_sr, 0.45) + top_sp + bot_bn) * clamp(trench, 0.10, 1.0);
        } else if (r_dc_l >= r_dc) {
            vec3 base_c = (u_color_mode == 0) ? vec3(0.33, 0.34, 0.36) : u_tint;
            vec3 cone_col;
            if (u_finish == 0) {
                float rp = cone_u * 17.5 * TAU;
                float r3 = 0.88 + 0.14 * sin(rp) + 0.10 * cos(rp) * top_lip;
                cone_col = base_c * r3 * dish_shade * 0.94;
            } else if (u_finish == 1) {
                float rw = r_dc + (r_cone_out - r_dc) * pow(cone_t, 0.84);
                float wu = (dir_s.x * rw + dir_s.y * rw) / 0.035;
                float wv = (dir_s.x * rw - dir_s.y * rw) / 0.035;
                float wr = (sin(wu * PI) * sin(wv * PI) > 0.0)
                    ? (0.62 + 0.52 * pow(0.5 + 0.5 * cos(wu * TAU), 0.70))
                    : (0.52 + 0.46 * pow(0.5 + 0.5 * cos(wv * TAU), 0.70));
                float sg = smoothstep(0.0, 0.15, min(fract(wu), 1.0 - fract(wu)))
                         * smoothstep(0.0, 0.15, min(fract(wv), 1.0 - fract(wv)));
                float an = 0.88 + 0.20 * pow(abs(cos(ang * 2.0 - 0.52)), 2.2);
                cone_col = base_c * wr * (0.64 + 0.36 * sg) * an * dish_shade * 0.96;
            } else {
                float spun = 0.93 + 0.065 * sin(cone_u * 210.0) + 0.025 * sin(cone_u * 82.0);
                float bow = pow(abs(cos(ang * 2.0 + 0.56)), 2.6) * 0.66 + pow(abs(cos(ang - 2.35)), 2.0) * 0.15;
                vec3 mt = (u_color_mode == 0) ? vec3(0.60, 0.61, 0.64) : mix(base_c, vec3(0.75, 0.76, 0.80), 0.54);
                cone_col = mt * spun * (0.54 * dish_shade + 0.66 * bow * overhang_sh * dc_cast) + vec3(0.12 * bow * dish_shade);
            }
            float cap_ao = 1.0 - 0.60 * exp(-pow((r_dc_l - r_dc) / 0.015, 2.0));
            float out_ao = 1.0 - 0.60 * exp(-pow((r_cone_out - r) / 0.018, 2.0));
            col = cone_col * cap_ao * out_ao;
        } else {
            vec2 dn = (uv_dc / max(r_dc, 0.001)) * 0.84;
            float nz = sqrt(max(1.0 - dot(dn, dn), 0.0));
            float ndl = clamp(dot(vec3(dn, nz), L_key), 0.0, 1.0);
            float dv = 0.055 + 0.12 * pow(ndl, 1.45) + 0.11 * pow(ndl, 11.0);
            col = vec3(dv, dv * 1.01, dv * 1.04);
        }

        for (int k = 0; k < 8; k++) {
            float sa = radians(22.5 + float(k) * 45.0);
            vec2 sp = vec2(cos(sa), sin(sa)) * 0.932;
            vec2 dv = uv_d - sp;
            float sd = length(dv);
            if (sd < 0.035) {
                float cs = cos(sa + 0.35);
                float sn = sin(sa + 0.35);
                vec2 rd = vec2(dv.x * cs + dv.y * sn, -dv.x * sn + dv.y * cs);
                float head_m = 1.0 - smoothstep(0.019, 0.024, sd);
                float rim_m = 1.0 - smoothstep(0.026, 0.033, sd);
                float pocket_rim = exp(-pow((sd - 0.025) / 0.0035, 2.0)) * max(dv.y / max(sd, 0.0001), 0.0) * 0.15;
                vec2 sn_xy = (dv / 0.021) * 0.72;
                float sn_z = sqrt(max(1.0 - dot(sn_xy, sn_xy), 0.0));
                float sndl = clamp(dot(vec3(sn_xy, sn_z), L_key), 0.0, 1.0);
                float head_v = 0.21 + 0.38 * pow(sndl, 1.4) + 0.25 * pow(sndl, 10.0);
                float slot_h = (1.0 - smoothstep(0.0024, 0.0044, abs(rd.y))) * (1.0 - smoothstep(0.012, 0.016, abs(rd.x)));
                float slot_v = (1.0 - smoothstep(0.0024, 0.0044, abs(rd.x))) * (1.0 - smoothstep(0.012, 0.016, abs(rd.y)));
                vec3 head_col = vec3(head_v * 0.98, head_v, head_v * 1.04) * (1.0 - max(slot_h, slot_v) * 0.86);
                vec3 sc_col = mix(vec3(0.04 + pocket_rim), head_col, head_m);
                col = mix(col, sc_col, rim_m);
            }
        }
    }

    if (u_has_art != 0 && r_dc_l < r_dc + 0.009) {
        vec2 t_uv = clamp(uv_dc / (r_dc * 2.0) + 0.5, 0.0, 1.0);
        vec2 dn = (uv_dc / max(r_dc, 0.001)) * 0.84;
        float nz = sqrt(max(1.0 - dot(dn, dn), 0.0));
        vec3 L_key = normalize(vec3(-0.22, -0.68, 0.70));
        vec3 H_key = normalize(L_key + vec3(0.0, 0.0, 1.0));
        float ndl = clamp(dot(vec3(dn, nz), L_key), 0.0, 1.0);
        float ndh = clamp(dot(vec3(dn, nz), H_key), 0.0, 1.0);
        vec3 art = (u_has_tex != 0)
            ? (texture(u_album_tex, t_uv).rgb * (0.58 + 0.42 * (0.35 + 0.65 * ndl)) + vec3(pow(ndh, 11.0) * 0.16))
            : vec3(0.06 + 0.10 * pow(ndl, 1.5));
        float collar = smoothstep(r_dc - 0.014, r_dc - 0.002, r_dc_l);
        art = mix(art, vec3(0.047, 0.047, 0.062), collar * 0.90);
        float seam = smoothstep(r_dc - 0.002, r_dc + 0.007, r_dc_l);
        col = mix(art, col, seam);
        float rim_g = exp(-pow((r_dc_l - (r_dc + 0.002)) / 0.004, 2.0))
                    * max(-uv_dc.y / max(r_dc_l, 0.0001), 0.0) * 0.14;
        col += vec3(rim_g);
    }

    col *= 1.0 + 0.075 * exc_pos * flex_w;

    if (u_boom_p >= 0.0 && u_boom_p <= 1.0 && u_boom_s > 0.0) {
        float ease = 1.0 - pow(1.0 - u_boom_p, 1.65);
        float wr = mix(r_dc * 0.98, r_lock * 1.01, ease);
        float sig = 0.021 + ease * 0.030;
        float core = exp(-pow((r_base - wr) / (sig * 0.45), 2.0));
        float halo = exp(-pow((r_base - wr) / (sig * 1.35), 2.0)) * 0.45;
        float rclip = smoothstep(r_ring_in + 0.010, r_ring_in - 0.016, r_base);
        float wa = clamp((core * 0.82 + halo * 0.42) * u_boom_s * rclip, 0.0, 0.88);
        col = mix(col, vec3(1.0), wa);
    }

    frag_color = vec4(clamp(col, 0.0, 1.0), alpha);
}
"#;

unsafe fn upload_embedded_png(gl: &glow::Context, png_bytes: &[u8]) -> glow::Texture {
    let tex = gl.create_texture().expect("Speaker photo GL tex");
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    if let Ok(img) = image::load_from_memory(png_bytes) {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w as i32,
            h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(rgba.as_raw())),
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
    }
    gl.bind_texture(glow::TEXTURE_2D, None);
    tex
}

impl SpeakerGlShader {
    fn new(gl: &glow::Context) -> Self {
        unsafe {
            let program = gl.create_program().expect("Speaker GL program");
            let vs = compile_shader(gl, glow::VERTEX_SHADER, VERT_SRC);
            let fs = compile_shader(gl, glow::FRAGMENT_SHADER, FRAG_SRC);
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            assert!(gl.get_program_link_status(program), "Speaker shader link error: {}", gl.get_program_info_log(program));
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            let vao = gl.create_vertex_array().expect("Speaker GL VAO");
            let photo_texs = [
                upload_embedded_png(gl, SPEAKER_PHOTO_PAPER_PNG),
                upload_embedded_png(gl, SPEAKER_PHOTO_WOVEN_PNG),
                upload_embedded_png(gl, SPEAKER_PHOTO_ALU_PNG),
            ];
            Self {
                program,
                vao,
                photo_texs,
                u_finish: gl.get_uniform_location(program, "u_finish"),
                u_color_mode: gl.get_uniform_location(program, "u_color_mode"),
                u_photo: gl.get_uniform_location(program, "u_photo"),
                u_has_art: gl.get_uniform_location(program, "u_has_art"),
                u_excursion: gl.get_uniform_location(program, "u_excursion"),
                u_boom_p: gl.get_uniform_location(program, "u_boom_p"),
                u_boom_s: gl.get_uniform_location(program, "u_boom_s"),
                u_tint: gl.get_uniform_location(program, "u_tint"),
                u_album_tex: gl.get_uniform_location(program, "u_album_tex"),
                u_has_tex: gl.get_uniform_location(program, "u_has_tex"),
                u_photo_tex: gl.get_uniform_location(program, "u_photo_tex"),
                destroyed: false,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        gl: &glow::Context,
        finish: i32,
        color_mode: i32,
        photo: i32,
        has_art: i32,
        excursion: f32,
        boom_p: f32,
        boom_s: f32,
        tint: [f32; 3],
        album_tex: Option<glow::Texture>,
    ) {
        if self.destroyed { return; }
        unsafe {
            gl.use_program(Some(self.program));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.uniform_1_i32(self.u_finish.as_ref(), finish);
            gl.uniform_1_i32(self.u_color_mode.as_ref(), color_mode);
            gl.uniform_1_i32(self.u_photo.as_ref(), photo);
            gl.uniform_1_i32(self.u_has_art.as_ref(), has_art);
            gl.uniform_1_f32(self.u_excursion.as_ref(), excursion);
            gl.uniform_1_f32(self.u_boom_p.as_ref(), boom_p);
            gl.uniform_1_f32(self.u_boom_s.as_ref(), boom_s);
            gl.uniform_3_f32_slice(self.u_tint.as_ref(), &tint);

            gl.active_texture(glow::TEXTURE0);
            if let Some(tex) = album_tex {
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(self.u_album_tex.as_ref(), 0);
                gl.uniform_1_i32(self.u_has_tex.as_ref(), 1);
            } else {
                gl.uniform_1_i32(self.u_has_tex.as_ref(), 0);
            }

            gl.active_texture(glow::TEXTURE1);
            let p_idx = (finish.clamp(0, 2)) as usize;
            gl.bind_texture(glow::TEXTURE_2D, Some(self.photo_texs[p_idx]));
            gl.uniform_1_i32(self.u_photo_tex.as_ref(), 1);

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE_MINUS_DST_ALPHA, glow::ONE);
        }
    }

    fn destroy(&mut self, gl: &glow::Context) {
        if !self.destroyed {
            self.destroyed = true;
            unsafe {
                for t in self.photo_texs {
                    gl.delete_texture(t);
                }
                gl.delete_program(self.program);
                gl.delete_vertex_array(self.vao);
            }
        }
    }
}

unsafe fn compile_shader(gl: &glow::Context, kind: u32, src: &str) -> glow::Shader {
    let shader = gl.create_shader(kind).expect("Speaker GL shader");
    gl.shader_source(shader, src);
    gl.compile_shader(shader);
    assert!(gl.get_shader_compile_status(shader), "Speaker shader compile error: {}", gl.get_shader_info_log(shader));
    shader
}
