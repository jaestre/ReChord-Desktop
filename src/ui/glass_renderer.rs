//! OpenGL 3.3 Core Real-Time Backdrop Blur & Liquid-Glass Material Renderer.
//! Identical visual output on Windows 10 and Windows 11 (zero DWM/Mica/Acrylic dependency).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Painter, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassTier {
    /// Subtle clear smoked-glass enclosure for the Classic Central Stage.
    StageContainer,
    /// Left Classic Nav Rail & Right Lyrics/Queue Drawers.
    ShellPanel,
    /// Persistent Bottom Bar, Mobile Header/Tabs, Search Pill, Circular Rail/Nav Buttons.
    FloatingChrome,
    /// Home, Library, Explore, Equalizer, Search, Add-on, and Settings cards.
    Card,
    /// Active nav pill, Listening Room card, WASAPI chip, and active accents.
    AccentPill,
    /// Foreground modals, sheets, and dropdown popups (triggers live Tier-2 blur).
    Modal,
    /// Inner cards inside foreground modals (samples live Tier-2 blur).
    ModalCard,
}

#[derive(Debug, Clone, Copy)]
pub struct GlassMaterial {
    pub tint_rgba: [f32; 4],
    pub rim_strength: f32,
    pub refraction_px: f32,
    pub shadow_px: f32,
    pub frost_lift: f32,
    pub tier_index: usize,
}

impl GlassTier {
    pub fn material(self, hovered: bool, custom_tint: Option<[f32; 3]>) -> GlassMaterial {
        let base = match self {
            Self::StageContainer => GlassMaterial {
                tint_rgba: [0.038, 0.058, 0.118, 0.22],
                rim_strength: 0.24,
                refraction_px: 1.4,
                shadow_px: 10.0,
                frost_lift: 0.012,
                tier_index: 0,
            },
            Self::ShellPanel => GlassMaterial {
                tint_rgba: [0.045, 0.070, 0.142, 0.36],
                rim_strength: 0.34,
                refraction_px: 2.8,
                shadow_px: 14.0,
                frost_lift: 0.026,
                tier_index: 0,
            },
            Self::FloatingChrome => GlassMaterial {
                tint_rgba: [
                    0.055,
                    0.086,
                    0.168,
                    if hovered { 0.28 } else { 0.35 },
                ],
                rim_strength: if hovered { 0.54 } else { 0.40 },
                refraction_px: 3.2,
                shadow_px: 12.0,
                frost_lift: if hovered { 0.052 } else { 0.034 },
                tier_index: 0,
            },
            Self::Card => GlassMaterial {
                tint_rgba: if hovered {
                    [0.095, 0.142, 0.260, 0.26]
                } else {
                    [0.064, 0.098, 0.190, 0.32]
                },
                rim_strength: if hovered { 0.52 } else { 0.34 },
                refraction_px: 2.6,
                shadow_px: 7.0,
                frost_lift: if hovered { 0.054 } else { 0.032 },
                tier_index: 0,
            },
            Self::AccentPill => GlassMaterial {
                tint_rgba: [
                    0.125,
                    0.185,
                    0.340,
                    if hovered { 0.28 } else { 0.34 },
                ],
                rim_strength: if hovered { 0.58 } else { 0.46 },
                refraction_px: 2.4,
                shadow_px: 6.0,
                frost_lift: 0.046,
                tier_index: 0,
            },
            Self::Modal => GlassMaterial {
                tint_rgba: [0.042, 0.064, 0.130, 0.46],
                rim_strength: 0.46,
                refraction_px: 3.8,
                shadow_px: 24.0,
                frost_lift: 0.034,
                tier_index: 1,
            },
            Self::ModalCard => GlassMaterial {
                tint_rgba: [
                    0.082,
                    0.118,
                    0.215,
                    if hovered { 0.24 } else { 0.30 },
                ],
                rim_strength: if hovered { 0.44 } else { 0.30 },
                refraction_px: 2.0,
                shadow_px: 4.0,
                frost_lift: 0.040,
                tier_index: 1,
            },
        };

        if let Some(rgb) = custom_tint {
            let mut m = base;
            m.tint_rgba[0] = rgb[0];
            m.tint_rgba[1] = rgb[1];
            m.tint_rgba[2] = rgb[2];
            m
        } else {
            base
        }
    }
}

#[derive(Clone)]
pub struct GlassRenderer {
    inner: Arc<Mutex<GlassGlState>>,
    tier0_ready: Arc<AtomicBool>,
    tier1_ready: Arc<AtomicBool>,
}

struct FboTarget {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    w: i32,
    h: i32,
}

struct GlassGlState {
    vao: glow::VertexArray,
    backdrop_prog: glow::Program,
    kawase_down_prog: glow::Program,
    kawase_up_prog: glow::Program,
    composite_prog: glow::Program,
    tiers: [Vec<FboTarget>; 2],
    screen_w: i32,
    screen_h: i32,
    destroyed: bool,
}

const FULLSCREEN_VERT: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID & 1) * 2 - 1, (gl_VertexID & 2) - 1);
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const AMBIENT_BACKDROP_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform float u_time;
uniform vec2  u_aspect;
uniform int   u_has_tex;
uniform int   u_monochrome;
uniform sampler2D u_album_tex;
uniform vec3  u_col0;
uniform vec3  u_col1;
uniform vec3  u_col2;

void main() {
    vec2 uv = v_uv;
    vec3 base = mix(vec3(0.026, 0.042, 0.088), vec3(0.045, 0.072, 0.145), uv.y * 0.85 + (1.0 - uv.x) * 0.15);

    vec2 p = (uv - 0.5) * u_aspect;
    float t = u_time * 0.16;

    float wave1 = sin(p.x * 2.6 + p.y * 1.9 + t * 1.7) + 0.55 * cos(p.y * 3.8 - t * 1.3);
    float ribbon1 = smoothstep(0.42, 0.02, abs(wave1 - 0.35));

    float wave2 = cos(p.x * 2.2 - p.y * 2.7 - t * 1.4) + 0.50 * sin(p.x * 4.1 + t * 1.1);
    float ribbon2 = smoothstep(0.46, 0.03, abs(wave2 + 0.25));

    vec2 orb_a = vec2(-0.42 + 0.16 * sin(t * 1.3),  0.24 + 0.12 * cos(t * 1.1));
    vec2 orb_b = vec2( 0.46 + 0.14 * cos(t * 0.9), -0.20 + 0.15 * sin(t * 1.2));
    vec2 orb_c = vec2( 0.06 + 0.20 * sin(t * 0.8),  0.32 + 0.10 * cos(t * 1.5));

    float glow_a = exp(-length(p - orb_a) * 2.1);
    float glow_b = exp(-length(p - orb_b) * 2.2);
    float glow_c = exp(-length(p - orb_c) * 2.5);

    vec3 c_ember  = (u_monochrome == 1) ? vec3(0.26, 0.34, 0.48) : vec3(0.90, 0.36, 0.16);
    vec3 c_cyan   = (u_monochrome == 1) ? vec3(0.30, 0.38, 0.52) : vec3(0.20, 0.68, 0.96);
    vec3 c_indigo = (u_monochrome == 1) ? vec3(0.20, 0.26, 0.38) : vec3(0.44, 0.32, 0.88);

    if (u_has_tex == 1 && u_monochrome == 0) {
        vec2 drift1 = vec2(0.5 + (uv.x - 0.5) * 0.78 + 0.05 * sin(t), 0.5 - (uv.y - 0.5) * 0.78 + 0.04 * cos(t * 0.9));
        vec2 drift2 = vec2(0.5 - (uv.x - 0.5) * 0.62 - 0.06 * cos(t * 0.8), 0.5 + (uv.y - 0.5) * 0.62 + 0.05 * sin(t * 1.1));
        vec3 art1 = texture(u_album_tex, clamp(drift1, 0.02, 0.98)).rgb;
        vec3 art2 = texture(u_album_tex, clamp(drift2, 0.02, 0.98)).rgb;

        float l1 = dot(art1, vec3(0.2126, 0.7152, 0.0722));
        float l2 = dot(art2, vec3(0.2126, 0.7152, 0.0722));
        art1 = mix(vec3(l1), art1, 1.38);
        art2 = mix(vec3(l2), art2, 1.32);

        base += art1 * (0.28 * glow_a + 0.22 * ribbon1);
        base += art2 * (0.26 * glow_b + 0.18 * ribbon2);
        base += mix(mix(u_col0, u_col1, 0.35), u_col2, 0.5) * (0.20 * glow_c);
    } else {
        base += c_ember  * (0.24 * glow_a + 0.17 * ribbon1);
        base += c_cyan   * (0.24 * glow_b + 0.16 * ribbon2);
        base += c_indigo * (0.22 * glow_c);
    }

    float filament = smoothstep(0.022, 0.0, abs(fract((p.x * 0.85 + p.y * 0.55) * 2.4 - t * 0.25) - 0.5)) * 0.075;
    base += mix(c_cyan, c_ember, uv.x) * filament;

    base = clamp(base, vec3(0.020, 0.032, 0.068), vec3(0.36, 0.38, 0.46));

    float n = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    frag_color = vec4(clamp(base + (n - 0.5) * (1.0 / 255.0), 0.0, 1.0), 1.0);
}
"#;

const KAWASE_DOWN_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_src;
uniform vec2 u_halfpixel;
uniform float u_offset;
void main() {
    vec2 o = u_halfpixel * u_offset;
    vec4 sum = texture(u_src, v_uv) * 4.0;
    sum += texture(u_src, v_uv - o);
    sum += texture(u_src, v_uv + o);
    sum += texture(u_src, v_uv + vec2(o.x, -o.y));
    sum += texture(u_src, v_uv - vec2(o.x, -o.y));
    frag_color = sum / 8.0;
}
"#;

const KAWASE_UP_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_src;
uniform vec2 u_halfpixel;
uniform float u_offset;
void main() {
    vec2 o = u_halfpixel * u_offset;
    vec4 sum = texture(u_src, v_uv + vec2(-o.x * 2.0, 0.0));
    sum += texture(u_src, v_uv + vec2(-o.x,  o.y)) * 2.0;
    sum += texture(u_src, v_uv + vec2( 0.0,  o.y * 2.0));
    sum += texture(u_src, v_uv + vec2( o.x,  o.y)) * 2.0;
    sum += texture(u_src, v_uv + vec2( o.x * 2.0, 0.0));
    sum += texture(u_src, v_uv + vec2( o.x, -o.y)) * 2.0;
    sum += texture(u_src, v_uv + vec2( 0.0, -o.y * 2.0));
    sum += texture(u_src, v_uv + vec2(-o.x, -o.y)) * 2.0;
    frag_color = sum / 12.0;
}
"#;

const GLASS_COMPOSITE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform sampler2D u_blur_tex;
uniform vec2  u_screen_px;
uniform vec4  u_rect_px;      // (center_x, center_y, half_w, half_h) in GL bottom-left coords
uniform float u_radius_px;
uniform vec4  u_tint;
uniform float u_rim_strength;
uniform float u_refraction_px;
uniform float u_shadow_px;
uniform float u_frost_lift;

float sdRoundedBox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 p = gl_FragCoord.xy - u_rect_px.xy;
    vec2 b = max(u_rect_px.zw, vec2(1.0));
    float r = clamp(u_radius_px, 0.0, min(b.x, b.y));
    float d = sdRoundedBox(p, b, r);

    if (d > 0.75) {
        if (u_shadow_px <= 0.5) {
            discard;
        }
        float sh = exp(-max(d, 0.0) / max(u_shadow_px * 0.42, 1.0)) * 0.28;
        if (sh < 0.002) {
            discard;
        }
        frag_color = vec4(vec3(0.005, 0.010, 0.028) * sh, sh);
        return;
    }

    float mask = 1.0 - smoothstep(-0.75, 0.75, d);

    vec2 eps = vec2(1.0, 0.0);
    vec2 grad = normalize(vec2(
        sdRoundedBox(p + eps.xy, b, r) - sdRoundedBox(p - eps.xy, b, r),
        sdRoundedBox(p + eps.yx, b, r) - sdRoundedBox(p - eps.yx, b, r)
    ) + vec2(1e-5));

    float rim_band = smoothstep(-14.0, 0.0, d);
    vec2 inv_scr = 1.0 / max(u_screen_px, vec2(1.0));
    vec2 shift = grad * rim_band * u_refraction_px;
    vec2 uv_g = clamp((gl_FragCoord.xy - shift) * inv_scr, vec2(0.002), vec2(0.998));
    vec2 uv_r = clamp((gl_FragCoord.xy - shift * 1.16) * inv_scr, vec2(0.002), vec2(0.998));
    vec2 uv_b = clamp((gl_FragCoord.xy - shift * 0.84) * inv_scr, vec2(0.002), vec2(0.998));

    vec3 bg = vec3(
        texture(u_blur_tex, uv_r).r,
        texture(u_blur_tex, uv_g).g,
        texture(u_blur_tex, uv_b).b
    );

    float luma = dot(bg, vec3(0.2126, 0.7152, 0.0722));
    bg = mix(vec3(luma), bg, 1.22) + vec3(u_frost_lift);

    vec3 col = mix(bg, u_tint.rgb, clamp(u_tint.a, 0.0, 0.90));

    float sheen_y = clamp((p.y / b.y) * 0.5 + 0.5, 0.0, 1.0);
    float sheen_diag = clamp((-p.x / b.x * 0.35 + p.y / b.y * 0.65) * 0.5 + 0.5, 0.0, 1.0);
    col += vec3(0.036, 0.044, 0.062) * pow(sheen_y, 1.8) + vec3(0.018) * sheen_diag;

    float border = smoothstep(-2.1, -0.35, d) * mask;
    float key_dir = clamp((-grad.x * 0.55 + grad.y * 0.85) * 0.5 + 0.5, 0.0, 1.0);
    vec3 rim_col = mix(vec3(0.36, 0.62, 0.98) * 0.45, vec3(0.96, 0.98, 1.0), pow(key_dir, 1.45));
    col += rim_col * border * u_rim_strength;

    float n1 = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    float n2 = fract(sin(dot(gl_FragCoord.xy + vec2(4.7, 9.1), vec2(39.346, 11.135))) * 24634.6345);
    col = clamp(col + (n1 + n2 - 1.0) * (0.85 / 255.0), 0.0, 1.0);

    frag_color = vec4(col * mask, mask);
}
"#;

struct GlStateGuard<'a> {
    gl: &'a glow::Context,
    draw_fbo: Option<glow::Framebuffer>,
    read_fbo: Option<glow::Framebuffer>,
    viewport: [i32; 4],
    scissor_on: bool,
    blend_on: bool,
    blend_src_rgb: u32,
    blend_dst_rgb: u32,
    blend_src_a: u32,
    blend_dst_a: u32,
    active_tex: u32,
    tex0_2d: Option<glow::Texture>,
    program: Option<glow::Program>,
}

impl<'a> GlStateGuard<'a> {
    unsafe fn capture(gl: &'a glow::Context) -> Self {
        let mut viewport = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
        let nz_fbo = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeFramebuffer);
        let nz_tex = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeTexture);
        let nz_prg = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeProgram);
        let active_tex = gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
        gl.active_texture(glow::TEXTURE0);
        let tex0_2d = nz_tex(gl.get_parameter_i32(glow::TEXTURE_BINDING_2D));
        Self {
            gl,
            draw_fbo: nz_fbo(gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING)),
            read_fbo: nz_fbo(gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING)),
            viewport,
            scissor_on: gl.is_enabled(glow::SCISSOR_TEST),
            blend_on: gl.is_enabled(glow::BLEND),
            blend_src_rgb: gl.get_parameter_i32(glow::BLEND_SRC_RGB) as u32,
            blend_dst_rgb: gl.get_parameter_i32(glow::BLEND_DST_RGB) as u32,
            blend_src_a: gl.get_parameter_i32(glow::BLEND_SRC_ALPHA) as u32,
            blend_dst_a: gl.get_parameter_i32(glow::BLEND_DST_ALPHA) as u32,
            active_tex,
            tex0_2d,
            program: nz_prg(gl.get_parameter_i32(glow::CURRENT_PROGRAM)),
        }
    }
}

impl Drop for GlStateGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.gl.bind_vertex_array(None);
            self.gl.use_program(self.program);
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, self.tex0_2d);
            self.gl.active_texture(self.active_tex);
            self.gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.draw_fbo);
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.read_fbo);
            self.gl.viewport(
                self.viewport[0],
                self.viewport[1],
                self.viewport[2],
                self.viewport[3],
            );
            self.gl.blend_func_separate(
                self.blend_src_rgb,
                self.blend_dst_rgb,
                self.blend_src_a,
                self.blend_dst_a,
            );
            if self.scissor_on {
                self.gl.enable(glow::SCISSOR_TEST);
            } else {
                self.gl.disable(glow::SCISSOR_TEST);
            }
            if self.blend_on {
                self.gl.enable(glow::BLEND);
            } else {
                self.gl.disable(glow::BLEND);
            }
        }
    }
}

impl GlassRenderer {
    pub fn new(gl: &Arc<glow::Context>) -> Self {
        unsafe {
            let vao = gl.create_vertex_array().expect("Glass VAO");
            let link = |frag: &str| {
                let p = gl.create_program().expect("Glass program");
                let vs = compile_gl(gl, glow::VERTEX_SHADER, FULLSCREEN_VERT);
                let fs = compile_gl(gl, glow::FRAGMENT_SHADER, frag);
                gl.attach_shader(p, vs);
                gl.attach_shader(p, fs);
                gl.link_program(p);
                assert!(
                    gl.get_program_link_status(p),
                    "Glass shader link error: {}",
                    gl.get_program_info_log(p)
                );
                gl.delete_shader(vs);
                gl.delete_shader(fs);
                p
            };
            Self {
                inner: Arc::new(Mutex::new(GlassGlState {
                    vao,
                    backdrop_prog: link(AMBIENT_BACKDROP_FRAG),
                    kawase_down_prog: link(KAWASE_DOWN_FRAG),
                    kawase_up_prog: link(KAWASE_UP_FRAG),
                    composite_prog: link(GLASS_COMPOSITE_FRAG),
                    tiers: [Vec::new(), Vec::new()],
                    screen_w: 0,
                    screen_h: 0,
                    destroyed: false,
                })),
                tier0_ready: Arc::new(AtomicBool::new(false)),
                tier1_ready: Arc::new(AtomicBool::new(false)),
            }
        }
    }

    pub fn begin_frame(&self) {
        self.tier0_ready.store(false, Ordering::Relaxed);
        self.tier1_ready.store(false, Ordering::Relaxed);
    }

    pub fn is_tier_ready(&self, tier: usize) -> bool {
        if tier == 0 {
            self.tier0_ready.load(Ordering::Relaxed)
        } else {
            self.tier1_ready.load(Ordering::Relaxed) || self.tier0_ready.load(Ordering::Relaxed)
        }
    }

    pub fn paint_ambient_backdrop(
        &self,
        painter: &Painter,
        screen_rect: Rect,
        time_secs: f32,
        album_tex: Option<glow::Texture>,
        cols: [[f32; 3]; 3],
        monochrome: bool,
    ) {
        let state = Arc::clone(&self.inner);
        let cb = egui::PaintCallback {
            rect: screen_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, gl_painter| {
                let [sw, sh] = info.screen_size_px;
                state.lock().unwrap().draw_backdrop(
                    gl_painter.gl(),
                    sw as f32,
                    sh as f32,
                    time_secs,
                    album_tex,
                    cols,
                    monochrome,
                );
            })),
        };
        painter.add(cb);
    }

    pub fn capture_and_blur(&self, painter: &Painter, screen_rect: Rect, tier: usize, blur_offset: f32) {
        let t_idx = tier.min(1);
        if t_idx == 0 {
            self.tier0_ready.store(true, Ordering::Relaxed);
        } else {
            self.tier1_ready.store(true, Ordering::Relaxed);
        }
        let state = Arc::clone(&self.inner);
        let cb = egui::PaintCallback {
            rect: screen_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, gl_painter| {
                let [sw, sh] = info.screen_size_px;
                state.lock().unwrap().run_capture_and_blur(
                    gl_painter.gl(),
                    sw as i32,
                    sh as i32,
                    t_idx,
                    blur_offset,
                );
            })),
        };
        painter.add(cb);
    }

    pub fn glass_shape(&self, screen_rect: Rect, rect: Rect, radius_pt: f32, mat: GlassMaterial) -> egui::Shape {
        let draw_rect = rect.expand(mat.shadow_px.max(1.0)).intersect(screen_rect);
        if draw_rect.width() <= 0.5 || draw_rect.height() <= 0.5 {
            return egui::Shape::Noop;
        }
        let state = Arc::clone(&self.inner);
        let tier1_ok = Arc::clone(&self.tier1_ready);
        egui::Shape::Callback(egui::PaintCallback {
            rect: draw_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, gl_painter| {
                let ppp = info.pixels_per_point;
                let [sw, sh] = info.screen_size_px;
                let cx = rect.center().x * ppp;
                let cy = (sh as f32) - rect.center().y * ppp;
                let hw = rect.width() * 0.5 * ppp;
                let hh = rect.height() * 0.5 * ppp;
                let eff_tier = if mat.tier_index == 1 && tier1_ok.load(Ordering::Relaxed) {
                    1
                } else {
                    0
                };
                state.lock().unwrap().paint_composite(
                    gl_painter.gl(),
                    eff_tier,
                    [sw as f32, sh as f32],
                    [cx, cy, hw, hh],
                    radius_pt * ppp,
                    mat,
                );
            })),
        })
    }

    pub fn atomic_modal_glass_shape(
        &self,
        screen_rect: Rect,
        rect: Rect,
        radius_pt: f32,
        blur_offset: f32,
        mat: GlassMaterial,
    ) -> egui::Shape {
        let draw_rect = rect.expand(mat.shadow_px.max(1.0)).intersect(screen_rect);
        if draw_rect.width() <= 0.5 || draw_rect.height() <= 0.5 {
            return egui::Shape::Noop;
        }
        self.tier1_ready.store(true, Ordering::Relaxed);
        let state = Arc::clone(&self.inner);
        egui::Shape::Callback(egui::PaintCallback {
            rect: draw_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, gl_painter| {
                let gl = gl_painter.gl();
                let ppp = info.pixels_per_point;
                let [sw, sh] = info.screen_size_px;
                let mut guard_state = state.lock().unwrap();
                guard_state.run_capture_and_blur(gl, sw as i32, sh as i32, 1, blur_offset);
                let cx = rect.center().x * ppp;
                let cy = (sh as f32) - rect.center().y * ppp;
                let hw = rect.width() * 0.5 * ppp;
                let hh = rect.height() * 0.5 * ppp;
                guard_state.paint_composite(
                    gl,
                    1,
                    [sw as f32, sh as f32],
                    [cx, cy, hw, hh],
                    radius_pt * ppp,
                    mat,
                );
            })),
        })
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.inner.lock().unwrap().destroy(gl);
    }
}

impl GlassGlState {
    fn ensure_fbos(&mut self, gl: &glow::Context, sw: i32, sh: i32) {
        if self.screen_w == sw && self.screen_h == sh && self.tiers[0].len() == 3 && self.tiers[1].len() == 3 {
            return;
        }
        unsafe {
            for tier in &mut self.tiers {
                for lvl in tier.drain(..) {
                    gl.delete_framebuffer(lvl.fbo);
                    gl.delete_texture(lvl.tex);
                }
                for div in [2, 4, 8] {
                    let (w, h) = ((sw / div).max(4), (sh / div).max(4));
                    let tex = gl.create_texture().expect("Glass FBO texture");
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        w,
                        h,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    let fbo = gl.create_framebuffer().expect("Glass FBO");
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                    gl.framebuffer_texture_2d(
                        glow::FRAMEBUFFER,
                        glow::COLOR_ATTACHMENT0,
                        glow::TEXTURE_2D,
                        Some(tex),
                        0,
                    );
                    tier.push(FboTarget { fbo, tex, w, h });
                }
            }
        }
        self.screen_w = sw;
        self.screen_h = sh;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_backdrop(
        &self,
        gl: &glow::Context,
        sw: f32,
        sh: f32,
        time_secs: f32,
        album_tex: Option<glow::Texture>,
        cols: [[f32; 3]; 3],
        monochrome: bool,
    ) {
        if self.destroyed || sw < 4.0 || sh < 4.0 {
            return;
        }
        unsafe {
            let _guard = GlStateGuard::capture(gl);
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.backdrop_prog));

            let aspect_x = (sw / sh.max(1.0)).max(1.0);
            let aspect_y = (sh / sw.max(1.0)).max(1.0);
            let loc = |n: &str| gl.get_uniform_location(self.backdrop_prog, n);
            gl.uniform_1_f32(loc("u_time").as_ref(), time_secs);
            gl.uniform_2_f32(loc("u_aspect").as_ref(), aspect_x, aspect_y);
            gl.uniform_1_i32(loc("u_monochrome").as_ref(), if monochrome { 1 } else { 0 });
            gl.uniform_3_f32_slice(loc("u_col0").as_ref(), &cols[0]);
            gl.uniform_3_f32_slice(loc("u_col1").as_ref(), &cols[1]);
            gl.uniform_3_f32_slice(loc("u_col2").as_ref(), &cols[2]);

            gl.active_texture(glow::TEXTURE0);
            if let Some(tex) = album_tex {
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(loc("u_album_tex").as_ref(), 0);
                gl.uniform_1_i32(loc("u_has_tex").as_ref(), 1);
            } else {
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.uniform_1_i32(loc("u_has_tex").as_ref(), 0);
            }

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    fn run_capture_and_blur(&mut self, gl: &glow::Context, sw: i32, sh: i32, tier: usize, offset: f32) {
        if self.destroyed || sw < 8 || sh < 8 {
            return;
        }
        let t = tier.min(1);
        unsafe {
            let guard = GlStateGuard::capture(gl);
            self.ensure_fbos(gl, sw, sh);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);

            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, guard.draw_fbo);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.tiers[t][0].fbo));
            gl.blit_framebuffer(
                0,
                0,
                sw,
                sh,
                0,
                0,
                self.tiers[t][0].w,
                self.tiers[t][0].h,
                glow::COLOR_BUFFER_BIT,
                glow::LINEAR,
            );

            if offset <= 0.05 {
                return;
            }

            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);

            gl.use_program(Some(self.kawase_down_prog));
            for i in 0..2 {
                let (src_tex, dst_fbo, dw, dh) = (
                    self.tiers[t][i].tex,
                    self.tiers[t][i + 1].fbo,
                    self.tiers[t][i + 1].w,
                    self.tiers[t][i + 1].h,
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(dst_fbo));
                gl.viewport(0, 0, dw, dh);
                gl.bind_texture(glow::TEXTURE_2D, Some(src_tex));
                gl.uniform_1_i32(gl.get_uniform_location(self.kawase_down_prog, "u_src").as_ref(), 0);
                gl.uniform_2_f32(
                    gl.get_uniform_location(self.kawase_down_prog, "u_halfpixel").as_ref(),
                    0.5 / dw as f32,
                    0.5 / dh as f32,
                );
                gl.uniform_1_f32(
                    gl.get_uniform_location(self.kawase_down_prog, "u_offset").as_ref(),
                    offset,
                );
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }

            gl.use_program(Some(self.kawase_up_prog));
            for i in (0..2).rev() {
                let (src_tex, dst_fbo, dw, dh) = (
                    self.tiers[t][i + 1].tex,
                    self.tiers[t][i].fbo,
                    self.tiers[t][i].w,
                    self.tiers[t][i].h,
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(dst_fbo));
                gl.viewport(0, 0, dw, dh);
                gl.bind_texture(glow::TEXTURE_2D, Some(src_tex));
                gl.uniform_1_i32(gl.get_uniform_location(self.kawase_up_prog, "u_src").as_ref(), 0);
                gl.uniform_2_f32(
                    gl.get_uniform_location(self.kawase_up_prog, "u_halfpixel").as_ref(),
                    0.5 / dw as f32,
                    0.5 / dh as f32,
                );
                gl.uniform_1_f32(
                    gl.get_uniform_location(self.kawase_up_prog, "u_offset").as_ref(),
                    offset,
                );
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
        }
    }

    fn paint_composite(
        &self,
        gl: &glow::Context,
        tier: usize,
        screen_px: [f32; 2],
        rect_px: [f32; 4],
        radius_px: f32,
        mat: GlassMaterial,
    ) {
        if self.destroyed {
            return;
        }
        let Some(blur_lvl) = self.tiers[tier.min(1)].first() else {
            return;
        };
        unsafe {
            let _guard = GlStateGuard::capture(gl);
            gl.use_program(Some(self.composite_prog));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(blur_lvl.tex));
            let loc = |n: &str| gl.get_uniform_location(self.composite_prog, n);
            gl.uniform_1_i32(loc("u_blur_tex").as_ref(), 0);
            gl.uniform_2_f32(loc("u_screen_px").as_ref(), screen_px[0], screen_px[1]);
            gl.uniform_4_f32_slice(loc("u_rect_px").as_ref(), &rect_px);
            gl.uniform_1_f32(loc("u_radius_px").as_ref(), radius_px);
            gl.uniform_4_f32_slice(loc("u_tint").as_ref(), &mat.tint_rgba);
            gl.uniform_1_f32(loc("u_rim_strength").as_ref(), mat.rim_strength);
            gl.uniform_1_f32(loc("u_refraction_px").as_ref(), mat.refraction_px);
            gl.uniform_1_f32(loc("u_shadow_px").as_ref(), mat.shadow_px);
            gl.uniform_1_f32(loc("u_frost_lift").as_ref(), mat.frost_lift);

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    fn destroy(&mut self, gl: &glow::Context) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        unsafe {
            for tier in &mut self.tiers {
                for lvl in tier.drain(..) {
                    gl.delete_framebuffer(lvl.fbo);
                    gl.delete_texture(lvl.tex);
                }
            }
            gl.delete_program(self.backdrop_prog);
            gl.delete_program(self.kawase_down_prog);
            gl.delete_program(self.kawase_up_prog);
            gl.delete_program(self.composite_prog);
            gl.delete_vertex_array(self.vao);
        }
    }
}

unsafe fn compile_gl(gl: &glow::Context, kind: u32, src: &str) -> glow::Shader {
    let sh = gl.create_shader(kind).expect("GL shader");
    gl.shader_source(sh, src);
    gl.compile_shader(sh);
    assert!(
        gl.get_shader_compile_status(sh),
        "Glass shader compile error: {}",
        gl.get_shader_info_log(sh)
    );
    sh
}
