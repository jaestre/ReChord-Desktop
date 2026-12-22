use std::sync::{Arc, Mutex};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, Ui};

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

    pub fn update_physics(&mut self, dt_secs: f32, is_playing: bool) {
        let dt = dt_secs.clamp(0.0, 0.05);
        self.phase_secs = (self.phase_secs + dt) % 1000.0;
        if !self.move_with_music {
            self.bass_env = (self.bass_env - dt * 4.0).max(0.0);
            self.boom_wave_prog = -1.0;
            self.boom_wave_strength = 0.0;
            return;
        }
        // 136 BPM kick cadence (0.44s/beat) with punchy outward piston excursion & white boom circle.
        let beat_period = 0.44_f32;
        let beat_t = (self.phase_secs % beat_period) / beat_period;
        let target = if beat_t < 0.22 {
            (beat_t / 0.22).powf(0.65)
        } else if beat_t < 0.72 {
            (-((beat_t - 0.22) / 0.50) * 3.1).exp()
        } else if beat_t < 0.90 {
            -0.10 * (((beat_t - 0.72) / 0.18) * std::f32::consts::PI).sin()
        } else {
            0.0
        };
        let active_scale = if is_playing { 1.0 } else { 0.22 };
        let desired = (target * active_scale).clamp(-0.12, 1.0);
        let rate = if desired > self.bass_env { 26.0 } else { 11.0 };
        self.bass_env += (desired - self.bass_env) * (dt * rate).min(1.0);

        if beat_t <= 0.85 {
            self.boom_wave_prog = (beat_t / 0.85).clamp(0.0, 1.0);
            let fade_in = (self.boom_wave_prog / 0.10).min(1.0);
            let fade_out = (1.0 - ((self.boom_wave_prog - 0.24) / 0.76).max(0.0)).powf(1.35);
            self.boom_wave_strength = fade_in * fade_out * active_scale;
        } else {
            self.boom_wave_prog = -1.0;
            self.boom_wave_strength = 0.0;
        }
    }

    pub fn resolved_cone_tint(&self, album_palette: [[f32; 3]; 3]) -> [f32; 3] {
        match self.color_mode {
            SpeakerColorMode::Graphite => [0.27, 0.28, 0.30],
            SpeakerColorMode::MatchAlbumArt => {
                let c = album_palette[0];
                if (c[0] + c[1] + c[2]) / 3.0 < 0.08 {
                    [0.36, 0.36, 0.40]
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

    /// Outer-rim-blended circular status bar at `r = 0.8857` (`0.915 * R_rim`).
    /// Never draws a conspicuous unlit line ahead of the leading white dot.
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
                Stroke::new((rim_radius * 0.028).max(4.0), Color32::from_rgba_unmultiplied(blended_tint.r(), blended_tint.g(), blended_tint.b(), 82)),
            ));
            painter.add(egui::Shape::line(
                pts,
                Stroke::new((rim_radius * 0.011).max(2.0), Color32::from_rgba_unmultiplied(core_tint.r(), core_tint.g(), core_tint.b(), 205)),
            ));
        }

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

void main() {
    float r_base = length(v_uv);
    if (r_base > 1.02) discard;

    float ang = atan(v_uv.y, v_uv.x);
    float r_rim = 0.968;
    float r_ring_in = 0.900;
    float r_lock = 0.876;
    float r_cone_out = 0.714;
    float r_cone_in = 0.336;
    float r_dc = 0.319;

    float flex_w = smoothstep(r_lock, r_cone_out, r_base);
    vec2 uv_s = v_uv / max(1.0 + 0.075 * u_excursion * flex_w, 0.80);
    float r = length(uv_s);

    vec3 col = vec3(0.0);
    float alpha = 1.0 - smoothstep(r_rim - 0.012, r_rim + 0.006, r_base);

    if (u_photo != 0) {
        vec2 p_uv = clamp(uv_s * 0.5 + 0.5, 0.0, 1.0);
        p_uv.y = 1.0 - p_uv.y;
        vec4 p_sample = texture(u_photo_tex, p_uv);
        col = p_sample.rgb;
        alpha = min(alpha, p_sample.a);
        // Graphite (u_color_mode == 0) keeps the pure neutral studio photograph untouched.
        if (u_color_mode != 0) {
            float c_mask = smoothstep(r_cone_in - 0.008, r_cone_in + 0.014, r)
                         * (1.0 - smoothstep(r_cone_out - 0.014, r_cone_out + 0.008, r));
            float lum = dot(col, vec3(0.299, 0.587, 0.114));
            vec3 raw_tint = (u_finish == 2)
                ? (lum / 0.54) * (u_tint * 0.44 + vec3(0.45))
                : (lum / 0.28) * u_tint * 0.74;
            // Soft highlight roll-off so pressed-paper ribs & woven threads never blow out.
            vec3 soft_tint = raw_tint / (vec3(1.0) + max(raw_tint - vec3(0.82), vec3(0.0)) * 1.4);
            col = mix(col, clamp(soft_tint, 0.0, 1.0), c_mask * 0.86);
        }
    } else {
        float key = 0.74 + 0.26 * cos(ang + 2.18);
        float cone_t = clamp((r - r_dc) / max(r_cone_out - r_dc, 0.001), 0.0, 1.0);
        float shade = mix(0.66, 1.08, pow(cone_t, 0.72)) * (1.0 - 0.20 * cos(ang + 2.18) * cone_t);
        if (r_base >= r_ring_in) {
            col = vec3(0.16, 0.165, 0.18) * key;
        } else if (r_base >= r_lock) {
            col = vec3(0.05, 0.055, 0.07);
        } else if (r >= r_cone_out) {
            float t_sr = clamp((r - r_cone_out) / max(r_lock - r_cone_out, 0.001), 0.0, 1.0);
            float torus = sqrt(max(1.0 - pow(t_sr * 2.0 - 1.0, 2.0), 0.0));
            col = vec3(0.08 + 0.14 * torus * key);
        } else if (r >= r_dc) {
            vec3 cone_col = (u_finish == 0)
                ? u_tint * (0.86 + 0.16 * (0.5 + 0.5 * sin(r * 260.0))) * shade
                : (u_finish == 1)
                    ? u_tint * mix(0.60, 1.06, 0.5 * (0.5 + 0.5 * cos((uv_s.x * 34.0 + uv_s.y * 34.0) * PI) + 0.5 + 0.5 * cos((uv_s.x * 34.0 - uv_s.y * 34.0) * PI))) * shade
                    : mix(u_tint, vec3(0.74, 0.75, 0.78), 0.55) * (0.92 + 0.08 * sin(r * 420.0)) * (0.45 * shade + 0.75 * pow(abs(cos(ang * 2.0 + 0.58)), 2.8) * 0.65);
            col = cone_col;
        } else {
            col = vec3(0.10, 0.105, 0.125);
        }
        for (int k = 0; k < 8; k++) {
            float sa = radians(22.5 + float(k) * 45.0);
            vec2 sp = vec2(cos(sa), sin(sa)) * 0.930;
            float sd = length(v_uv - sp);
            if (sd < 0.036) {
                float cap = 1.0 - smoothstep(0.022, 0.030, sd);
                col = mix(col, mix(vec3(0.06), vec3(0.58, 0.60, 0.65), cap), 1.0 - smoothstep(0.026, 0.035, sd));
            }
        }
    }

    if (u_has_art != 0 && r < r_dc + 0.008) {
        vec2 t_uv = clamp(uv_s / (r_dc * 2.0) + 0.5, 0.0, 1.0);
        t_uv.y = 1.0 - t_uv.y;
        vec3 art = (u_has_tex != 0) ? texture(u_album_tex, t_uv).rgb : vec3(0.12, 0.12, 0.15);
        float nz = sqrt(max(1.0 - pow(r / max(r_dc, 0.001), 2.0), 0.0));
        art *= 0.68 + 0.32 * nz;
        float seam = smoothstep(r_dc - 0.010, r_dc + 0.006, r);
        col = mix(art, col, seam);
    }

    col *= 1.0 + 0.06 * max(u_excursion, 0.0) * flex_w;

    if (u_boom_p >= 0.0 && u_boom_p <= 1.0 && u_boom_s > 0.0) {
        float ease = 1.0 - pow(1.0 - u_boom_p, 1.65);
        float wr = mix(r_dc * 0.98, r_lock * 1.01, ease);
        float sig = 0.021 + ease * 0.030;
        float core = exp(-pow((r_base - wr) / (sig * 0.45), 2.0));
        float halo = exp(-pow((r_base - wr) / (sig * 1.35), 2.0)) * 0.45;
        float rclip = smoothstep(r_ring_in + 0.012, r_ring_in - 0.018, r_base);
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
