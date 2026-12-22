use std::sync::{Arc, Mutex};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SpeakerConeFinish { Paper = 0, Woven = 1, BrushedAluminum = 2 }
impl SpeakerConeFinish {
    pub const ALL: [Self; 3] = [Self::Paper, Self::Woven, Self::BrushedAluminum];
    pub fn from_index(idx: usize) -> Self { Self::ALL.get(idx).copied().unwrap_or(Self::Paper) }
    pub fn label(self) -> &'static str { match self { Self::Paper => "Paper", Self::Woven => "Woven", Self::BrushedAluminum => "Brushed aluminum" } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    pub photorealistic: bool,
    pub bass_env: f32,
    pub phase_secs: f32,
    gl_shader: Arc<Mutex<SpeakerGlShader>>,
}
impl SpeakerEngine {
    pub fn new(gl: &Arc<glow::Context>) -> Self {
        Self { cone_finish: SpeakerConeFinish::Paper, color_mode: SpeakerColorMode::MatchAlbumArt, custom_color: SPEAKER_PRESET_SWATCHES[1], whole_view: true, move_with_music: true, photorealistic: false, bass_env: 0.0, phase_secs: 0.0, gl_shader: Arc::new(Mutex::new(SpeakerGlShader::new(gl))) }
    }
    pub fn destroy(&self, gl: &glow::Context) { if let Ok(mut sh) = self.gl_shader.lock() { sh.destroy(gl); } }
    pub fn update_physics(&mut self, dt_secs: f32, is_playing: bool) {
        let dt = dt_secs.clamp(0.0, 0.05);
        self.phase_secs = (self.phase_secs + dt) % 1000.0;
        if !self.move_with_music { self.bass_env = (self.bass_env - dt * 4.0).max(0.0); return; }
        let beat_t = (self.phase_secs % 0.56) / 0.56;
        let target = if beat_t < 0.18 { (beat_t / 0.18).powf(0.65) } else if beat_t < 0.72 { (-((beat_t - 0.18) / 0.54) * 3.1).exp() } else if beat_t < 0.88 { -0.11 * (((beat_t - 0.72) / 0.16) * std::f32::consts::PI).sin() } else { 0.0 };
        let desired = (target * if is_playing { 1.0 } else { 0.25 }).clamp(-0.12, 1.0);
        let rate = if desired > self.bass_env { 24.0 } else { 10.0 };
        self.bass_env += (desired - self.bass_env) * (dt * rate).min(1.0);
    }
    pub fn resolved_cone_tint(&self, album_palette: [[f32; 3]; 3]) -> [f32; 3] {
        match self.color_mode {
            SpeakerColorMode::Graphite => [0.24, 0.24, 0.27],
            SpeakerColorMode::MatchAlbumArt => {
                let c = album_palette[0];
                if (c[0] + c[1] + c[2]) / 3.0 < 0.08 { [0.34, 0.34, 0.38] }
                else { [(c[0] * 0.72 + 0.14).clamp(0.14, 0.92), (c[1] * 0.72 + 0.14).clamp(0.14, 0.92), (c[2] * 0.72 + 0.16).clamp(0.14, 0.94)] }
            }
            SpeakerColorMode::Custom => self.custom_color,
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn paint_speaker_in_rect(&self, ui: &mut Ui, rect: Rect, finish_override: Option<SpeakerConeFinish>, tint_override: Option<[f32; 3]>, album_palette: [[f32; 3]; 3], album_gl_tex: Option<glow::Texture>, excursion_override: Option<f32>) {
        let finish = finish_override.unwrap_or(self.cone_finish) as i32;
        let tint = tint_override.unwrap_or_else(|| self.resolved_cone_tint(album_palette));
        let excursion = excursion_override.unwrap_or(self.bass_env);
        let photo_flag = if self.photorealistic { 1 } else { 0 };
        let shader = Arc::clone(&self.gl_shader);
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| { shader.lock().unwrap().paint(painter.gl(), finish, photo_flag, excursion, tint, album_gl_tex); })) });
    }
    pub fn paint_surround_progress_arc(painter: &egui::Painter, center: Pos2, rim_radius: f32, progress_01: f32, accent: Color32) {
        let r_arc = rim_radius * 0.818;
        let (start_deg, sweep_deg) = (130.0_f32, 280.0_f32);
        let p = progress_01.clamp(0.0, 1.0);
        let end_deg = start_deg + p * sweep_deg;
        let bg_pts: Vec<Pos2> = (0..=72).map(|i| { let a = (start_deg + sweep_deg * (i as f32 / 72.0)).to_radians(); Pos2::new(center.x + a.cos() * r_arc, center.y + a.sin() * r_arc) }).collect();
        painter.add(egui::Shape::line(bg_pts, Stroke::new((rim_radius * 0.013).max(2.0), Color32::from_rgba_unmultiplied(210, 200, 228, 52))));
        if p > 0.004 {
            let steps = ((p * 72.0).ceil() as usize).max(3);
            let fg_pts: Vec<Pos2> = (0..=steps).map(|i| { let a = (start_deg + (end_deg - start_deg) * (i as f32 / steps as f32)).to_radians(); Pos2::new(center.x + a.cos() * r_arc, center.y + a.sin() * r_arc) }).collect();
            painter.add(egui::Shape::line(fg_pts.clone(), Stroke::new((rim_radius * 0.032).max(5.0), Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 88))));
            painter.add(egui::Shape::line(fg_pts, Stroke::new((rim_radius * 0.015).max(2.5), Color32::from_rgb(246, 240, 255))));
        }
        let ea = end_deg.to_radians();
        let bead = Pos2::new(center.x + ea.cos() * r_arc, center.y + ea.sin() * r_arc);
        let br = (rim_radius * 0.032).max(5.0);
        painter.circle_filled(bead + egui::vec2(0.0, 1.5), br * 1.12, Color32::from_black_alpha(135));
        painter.circle_filled(bead, br, Color32::from_rgb(250, 246, 255));
        painter.circle_stroke(bead, br, Stroke::new(1.5, accent.gamma_multiply(0.75)));
    }
}
struct SpeakerGlShader { program: glow::Program, vao: glow::VertexArray, u_finish: Option<glow::UniformLocation>, u_photo: Option<glow::UniformLocation>, u_excursion: Option<glow::UniformLocation>, u_tint: Option<glow::UniformLocation>, u_album_tex: Option<glow::UniformLocation>, u_has_tex: Option<glow::UniformLocation>, destroyed: bool }
const VERT_SRC: &str = r#"#version 330 core
out vec2 v_uv;
void main() { vec2 pos = vec2((gl_VertexID & 1) * 2 - 1, (gl_VertexID & 2) - 1); v_uv = pos; gl_Position = vec4(pos, 0.0, 1.0); }
"#;
const FRAG_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform int u_finish; uniform int u_photo; uniform float u_excursion; uniform vec3 u_tint; uniform int u_has_tex; uniform sampler2D u_album_tex;
const float PI = 3.14159265359;
void main() {
    float r_base = length(v_uv); if (r_base > 1.02) discard;
    float ang = atan(v_uv.y, v_uv.x);
    float r_rim = 0.968; float r_surr_out = 0.890; float r_cone_out = 0.714; float r_dc = 0.327;
    float flex_w = smoothstep(r_rim, r_cone_out, r_base);
    vec2 uv_s = v_uv / max(1.0 + 0.075 * u_excursion * flex_w, 0.80);
    float r = length(uv_s);
    float key = 0.72 + 0.28 * cos(ang + 2.18);
    float cone_t = clamp((r - r_dc) / max(r_cone_out - r_dc, 0.001), 0.0, 1.0);
    float shade = mix(0.60, 1.08, pow(cone_t, 0.72)) * (1.0 - 0.22 * cos(ang + 2.18) * cone_t);
    vec3 col = vec3(0.0);
    float alpha = 1.0 - smoothstep(r_rim - 0.012, r_rim + 0.006, r_base);
    if (r_base >= r_surr_out) {
        float t_fl = clamp((r_base - r_surr_out) / max(r_rim - r_surr_out, 0.001), 0.0, 1.0);
        float fl_v = (u_photo != 0) ? mix(0.11, 0.21, sin(t_fl * PI)) * key : (t_fl < 0.14 ? 0.10 : (t_fl < 0.86 ? 0.19 : 0.13));
        col = vec3(fl_v, fl_v * 1.02, fl_v * 1.08);
    } else if (r >= r_cone_out) {
        float t_sr = clamp((r - r_cone_out) / max(r_surr_out - r_cone_out, 0.001), 0.0, 1.0);
        float torus = sqrt(max(1.0 - pow(t_sr * 2.0 - 1.0, 2.0), 0.0));
        col = vec3((0.08 + 0.14 * torus * key) + pow(max(cos(ang + 2.10), 0.0), 3.0) * pow(torus, 4.0) * 0.22);
    } else if (r >= r_dc) {
        vec3 cone_col = (u_finish == 0) ? u_tint * (0.86 + 0.16 * (0.5 + 0.5 * sin(r * 260.0))) * shade
            : (u_finish == 1) ? u_tint * mix(0.60, 1.06, 0.5 * (0.5 + 0.5 * cos((uv_s.x * 34.0 + uv_s.y * 34.0) * PI) + 0.5 + 0.5 * cos((uv_s.x * 34.0 - uv_s.y * 34.0) * PI))) * shade
            : mix(u_tint, vec3(0.74, 0.75, 0.78), 0.55) * (0.92 + 0.08 * sin(r * 420.0)) * (0.45 * shade + 0.75 * pow(abs(cos(ang * 2.0 + 0.58)), 2.8) * 0.65);
        col = cone_col * (1.0 - 0.45 * exp(-pow((r - r_dc) / 0.022, 2.0))) * (1.0 - 0.42 * exp(-pow((r - r_cone_out) / 0.022, 2.0)));
    } else {
        vec2 t_uv = clamp(uv_s / (r_dc * 2.0) + 0.5, 0.0, 1.0); t_uv.y = 1.0 - t_uv.y;
        vec3 art = (u_has_tex != 0) ? texture(u_album_tex, t_uv).rgb : vec3(0.14, 0.14, 0.18);
        float nz = sqrt(max(1.0 - pow(r / max(r_dc, 0.001), 2.0), 0.0));
        col = art * (0.66 + 0.34 * nz) + vec3(pow(max(cos(ang + 2.25), 0.0), 6.0) * 0.18 * (1.0 - nz * 0.5));
    }
    for (int k = 0; k < 8; k++) {
        float sa = radians(22.5 + float(k) * 45.0); vec2 sp = vec2(cos(sa), sin(sa)) * 0.930; float sd = length(v_uv - sp);
        if (sd < 0.036) {
            float cap = 1.0 - smoothstep(0.022, 0.030, sd);
            float slot = max(1.0 - smoothstep(0.004, 0.008, abs((v_uv.x - sp.x) * cos(sa) + (v_uv.y - sp.y) * sin(sa))), 1.0 - smoothstep(0.004, 0.008, abs(-(v_uv.x - sp.x) * sin(sa) + (v_uv.y - sp.y) * cos(sa)))) * (1.0 - smoothstep(0.014, 0.020, sd));
            col = mix(col, mix(vec3(0.06), vec3(0.58, 0.60, 0.65), cap) * (1.0 - slot * 0.78), 1.0 - smoothstep(0.026, 0.035, sd));
        }
    }
    col *= 1.0 + 0.06 * max(u_excursion, 0.0) * flex_w;
    frag_color = vec4(clamp(col, 0.0, 1.0), alpha);
}
"#;
impl SpeakerGlShader {
    fn new(gl: &glow::Context) -> Self {
        unsafe {
            let program = gl.create_program().expect("Speaker GL program");
            let vs = compile_shader(gl, glow::VERTEX_SHADER, VERT_SRC);
            let fs = compile_shader(gl, glow::FRAGMENT_SHADER, FRAG_SRC);
            gl.attach_shader(program, vs); gl.attach_shader(program, fs); gl.link_program(program);
            assert!(gl.get_program_link_status(program), "Speaker shader link error: {}", gl.get_program_info_log(program));
            gl.delete_shader(vs); gl.delete_shader(fs);
            let vao = gl.create_vertex_array().expect("Speaker GL VAO");
            Self { program, vao, u_finish: gl.get_uniform_location(program, "u_finish"), u_photo: gl.get_uniform_location(program, "u_photo"), u_excursion: gl.get_uniform_location(program, "u_excursion"), u_tint: gl.get_uniform_location(program, "u_tint"), u_album_tex: gl.get_uniform_location(program, "u_album_tex"), u_has_tex: gl.get_uniform_location(program, "u_has_tex"), destroyed: false }
        }
    }
    fn paint(&self, gl: &glow::Context, finish: i32, photo: i32, excursion: f32, tint: [f32; 3], album_tex: Option<glow::Texture>) {
        if self.destroyed { return; }
        unsafe {
            gl.use_program(Some(self.program)); gl.enable(glow::BLEND); gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.uniform_1_i32(self.u_finish.as_ref(), finish); gl.uniform_1_i32(self.u_photo.as_ref(), photo); gl.uniform_1_f32(self.u_excursion.as_ref(), excursion); gl.uniform_3_f32_slice(self.u_tint.as_ref(), &tint);
            gl.active_texture(glow::TEXTURE0);
            if let Some(tex) = album_tex { gl.bind_texture(glow::TEXTURE_2D, Some(tex)); gl.uniform_1_i32(self.u_album_tex.as_ref(), 0); gl.uniform_1_i32(self.u_has_tex.as_ref(), 1); } else { gl.uniform_1_i32(self.u_has_tex.as_ref(), 0); }
            gl.bind_vertex_array(Some(self.vao)); gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_texture(glow::TEXTURE_2D, None); gl.bind_vertex_array(None); gl.use_program(None);
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE_MINUS_DST_ALPHA, glow::ONE);
        }
    }
    fn destroy(&mut self, gl: &glow::Context) { if !self.destroyed { self.destroyed = true; unsafe { gl.delete_program(self.program); gl.delete_vertex_array(self.vao); } } }
}
unsafe fn compile_shader(gl: &glow::Context, kind: u32, src: &str) -> glow::Shader {
    let shader = gl.create_shader(kind).expect("Speaker GL shader"); gl.shader_source(shader, src); gl.compile_shader(shader);
    assert!(gl.get_shader_compile_status(shader), "Speaker shader compile error: {}", gl.get_shader_info_log(shader)); shader
}
