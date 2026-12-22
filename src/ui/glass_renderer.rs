//! OpenGL 3.3 Core Real-Time Backdrop Blur & Liquid-Glass Material Renderer
//! (v1.14 Crash-Hardened / Zero-Realloc / Fence-Paced Edition).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Painter, Rect};

/// Maximum Tier-0 offscreen ambient/blur width & height (pixels). Total Tier-0 VRAM <= ~750 KB.
pub const GLASS_TIER0_MAX_W: i32 = 384;
pub const GLASS_TIER0_MAX_H: i32 = 216;
/// Maximum Tier-1 modal live-capture width & height (pixels). Total Tier-1 VRAM <= ~650 KB.
pub const GLASS_TIER1_MAX_W: i32 = 480;
pub const GLASS_TIER1_MAX_H: i32 = 270;
/// Minimum interval (seconds) between ambient aurora drift re-renders when track/palette is static.
/// Locked to ~6.25 Hz (>= 0.15s spec) so offscreen FBO passes never thrash P-states at 60 Hz.
pub const AMBIENT_DRIFT_INTERVAL_SECS: f32 = 0.16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassTier {
    StageContainer,
    ShellPanel,
    FloatingChrome,
    Card,
    AccentPill,
    Modal,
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
                tint_rgba: [0.055, 0.058, 0.068, 0.20],
                rim_strength: 0.24,
                refraction_px: 1.4,
                shadow_px: 10.0,
                frost_lift: 0.014,
                tier_index: 0,
            },
            Self::ShellPanel => GlassMaterial {
                tint_rgba: [0.058, 0.062, 0.072, 0.34],
                rim_strength: 0.34,
                refraction_px: 2.8,
                shadow_px: 14.0,
                frost_lift: 0.028,
                tier_index: 0,
            },
            Self::FloatingChrome => GlassMaterial {
                tint_rgba: [0.072, 0.076, 0.088, if hovered { 0.28 } else { 0.36 }],
                rim_strength: if hovered { 0.56 } else { 0.42 },
                refraction_px: 3.2,
                shadow_px: 12.0,
                frost_lift: if hovered { 0.056 } else { 0.036 },
                tier_index: 0,
            },
            Self::Card => GlassMaterial {
                tint_rgba: if hovered {
                    [0.105, 0.110, 0.128, 0.26]
                } else {
                    [0.074, 0.078, 0.092, 0.32]
                },
                rim_strength: if hovered { 0.52 } else { 0.34 },
                refraction_px: 2.6,
                shadow_px: 7.0,
                frost_lift: if hovered { 0.054 } else { 0.032 },
                tier_index: 0,
            },
            Self::AccentPill => GlassMaterial {
                tint_rgba: [0.128, 0.134, 0.156, if hovered { 0.28 } else { 0.34 }],
                rim_strength: if hovered { 0.60 } else { 0.46 },
                refraction_px: 2.4,
                shadow_px: 6.0,
                frost_lift: 0.048,
                tier_index: 0,
            },
            Self::Modal => GlassMaterial {
                tint_rgba: [0.056, 0.060, 0.072, 0.52],
                rim_strength: 0.46,
                refraction_px: 3.8,
                shadow_px: 24.0,
                frost_lift: 0.034,
                tier_index: 1,
            },
            Self::ModalCard => GlassMaterial {
                tint_rgba: [0.088, 0.094, 0.110, if hovered { 0.24 } else { 0.30 }],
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

pub fn capped_fbo_dims(sw: i32, sh: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    let sw = sw.max(8);
    let sh = sh.max(8);
    let scale = (max_w as f32 / sw as f32)
        .min(max_h as f32 / sh as f32)
        .min(0.5);
    let w = ((sw as f32 * scale).round() as i32).clamp(8, max_w);
    let h = ((sh as f32 * scale).round() as i32).clamp(8, max_h);
    (w, h)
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
    cap_w: i32,
    cap_h: i32,
    complete: bool,
}

/// GL fence handle for frame pacing. `glow::Fence` is a raw `GLsync` pointer
/// and therefore not `Send`; the renderer only ever touches it on the GL
/// thread, so the wrapper is marked `Send` to let it live inside the
/// Mutex-protected renderer state.
#[derive(Clone, Copy)]
struct SendFence(glow::Fence);
unsafe impl Send for SendFence {}

struct FrameFenceRing {
    fences: [Option<SendFence>; 2],
    cursor: usize,
}

impl FrameFenceRing {
    fn new() -> Self {
        Self {
            fences: [None, None],
            cursor: 0,
        }
    }

    unsafe fn pace_and_advance(&mut self, gl: &glow::Context) {
        if let Some(old_fence) = self.fences[self.cursor].take() {
            let _ = gl.client_wait_sync(old_fence.0, glow::SYNC_FLUSH_COMMANDS_BIT, 25_000_000);
            gl.delete_sync(old_fence.0);
        }
        if let Ok(new_fence) = gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0) {
            self.fences[self.cursor] = Some(SendFence(new_fence));
        }
        self.cursor = (self.cursor + 1) % self.fences.len();
    }

    unsafe fn destroy(&mut self, gl: &glow::Context) {
        for slot in &mut self.fences {
            if let Some(f) = slot.take() {
                gl.delete_sync(f.0);
            }
        }
    }
}

struct BackdropLocs {
    u_time: Option<glow::UniformLocation>,
    u_aspect: Option<glow::UniformLocation>,
    u_has_tex: Option<glow::UniformLocation>,
    u_monochrome: Option<glow::UniformLocation>,
    u_album_tex: Option<glow::UniformLocation>,
    u_col0: Option<glow::UniformLocation>,
    u_col1: Option<glow::UniformLocation>,
    u_col2: Option<glow::UniformLocation>,
}

struct BlitLocs {
    u_src: Option<glow::UniformLocation>,
    u_uv_scale: Option<glow::UniformLocation>,
}

struct KawaseLocs {
    u_src: Option<glow::UniformLocation>,
    u_halfpixel: Option<glow::UniformLocation>,
    u_offset: Option<glow::UniformLocation>,
    u_uv_max: Option<glow::UniformLocation>,
}

struct CompositeLocs {
    u_blur_tex: Option<glow::UniformLocation>,
    u_uv_scale: Option<glow::UniformLocation>,
    u_screen_px: Option<glow::UniformLocation>,
    u_rect_px: Option<glow::UniformLocation>,
    u_radius_px: Option<glow::UniformLocation>,
    u_tint: Option<glow::UniformLocation>,
    u_rim_strength: Option<glow::UniformLocation>,
    u_refraction_px: Option<glow::UniformLocation>,
    u_shadow_px: Option<glow::UniformLocation>,
    u_frost_lift: Option<glow::UniformLocation>,
}

#[derive(PartialEq)]
struct BackdropCacheKey {
    album_tex: Option<glow::Texture>,
    cols_bits: [u32; 9],
    monochrome: bool,
    raw_w: i32,
    raw_h: i32,
}

struct GlassGlState {
    vao: glow::VertexArray,
    backdrop_prog: glow::Program,
    backdrop_locs: BackdropLocs,
    blit_prog: glow::Program,
    blit_locs: BlitLocs,
    kawase_down_prog: glow::Program,
    kawase_down_locs: KawaseLocs,
    kawase_up_prog: glow::Program,
    kawase_up_locs: KawaseLocs,
    composite_prog: glow::Program,
    composite_locs: CompositeLocs,

    tier0_raw: Option<FboTarget>,
    tier0_half: Option<FboTarget>,
    tier0_blur: Option<FboTarget>,
    tier0_active_dims: (i32, i32),
    tier0_uv_scale: [f32; 2],
    tier0_key: Option<BackdropCacheKey>,
    tier0_last_time: f32,
    tier0_last_offset: f32,
    tier0_blur_dirty: bool,

    tier1: Vec<FboTarget>,
    tier1_active_dims: (i32, i32),
    tier1_uv_scale: [f32; 2],
    tier1_captured_this_frame: bool,

    fence_ring: FrameFenceRing,
    fence_armed_this_frame: bool,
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

const BLIT_TEX_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_src;
uniform vec2 u_uv_scale;
void main() {
    vec2 uv = clamp(v_uv * u_uv_scale, vec2(0.001), max(u_uv_scale - vec2(0.001), vec2(0.001)));
    vec3 c = texture(u_src, uv).rgb;
    float n = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    frag_color = vec4(clamp(c + (n - 0.5) * (1.0 / 255.0), 0.0, 1.0), 1.0);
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
    float t = mod(u_time, 3600.0) * 0.16;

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
    frag_color = vec4(base, 1.0);
}
"#;

const KAWASE_DOWN_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_src;
uniform vec2 u_halfpixel;
uniform float u_offset;
uniform vec2 u_uv_max;
void main() {
    vec2 uv = v_uv * u_uv_max;
    vec2 lim = max(u_uv_max - u_halfpixel * 0.5, vec2(0.001));
    vec2 lo = min(u_halfpixel * 0.5, lim);
    vec2 o = u_halfpixel * clamp(u_offset, 0.2, 4.0);
    vec4 sum = texture(u_src, clamp(uv, lo, lim)) * 4.0;
    sum += texture(u_src, clamp(uv - o, lo, lim));
    sum += texture(u_src, clamp(uv + o, lo, lim));
    sum += texture(u_src, clamp(uv + vec2(o.x, -o.y), lo, lim));
    sum += texture(u_src, clamp(uv - vec2(o.x, -o.y), lo, lim));
    frag_color = sum / 8.0;
}
"#;

const KAWASE_UP_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_src;
uniform vec2 u_halfpixel;
uniform float u_offset;
uniform vec2 u_uv_max;
void main() {
    vec2 uv = v_uv * u_uv_max;
    vec2 lim = max(u_uv_max - u_halfpixel * 0.5, vec2(0.001));
    vec2 lo = min(u_halfpixel * 0.5, lim);
    vec2 o = u_halfpixel * clamp(u_offset, 0.2, 4.0);
    vec4 sum = texture(u_src, clamp(uv + vec2(-o.x * 2.0, 0.0), lo, lim));
    sum += texture(u_src, clamp(uv + vec2(-o.x,  o.y), lo, lim)) * 2.0;
    sum += texture(u_src, clamp(uv + vec2( 0.0,  o.y * 2.0), lo, lim));
    sum += texture(u_src, clamp(uv + vec2( o.x,  o.y), lo, lim)) * 2.0;
    sum += texture(u_src, clamp(uv + vec2( o.x * 2.0, 0.0), lo, lim));
    sum += texture(u_src, clamp(uv + vec2( o.x, -o.y), lo, lim)) * 2.0;
    sum += texture(u_src, clamp(uv + vec2( 0.0, -o.y * 2.0), lo, lim));
    sum += texture(u_src, clamp(uv + vec2(-o.x, -o.y), lo, lim)) * 2.0;
    frag_color = sum / 12.0;
}
"#;

const GLASS_COMPOSITE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform sampler2D u_blur_tex;
uniform vec2  u_uv_scale;
uniform vec2  u_screen_px;
uniform vec4  u_rect_px;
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

    vec2 q = abs(p) - b + vec2(r);
    vec2 sgn = vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    vec2 grad_raw = (q.x > 0.0 || q.y > 0.0)
        ? max(q, vec2(0.0))
        : (q.x > q.y ? vec2(1.0, 0.0) : vec2(0.0, 1.0));
    vec2 grad = normalize(grad_raw * sgn + vec2(1e-5));

    float rim_band = smoothstep(-14.0, 0.0, d);
    vec2 inv_scr = 1.0 / max(u_screen_px, vec2(1.0));
    vec2 shift = grad * rim_band * clamp(u_refraction_px, 0.0, 12.0);
    vec2 uv_lim = max(u_uv_scale - vec2(0.002), vec2(0.002));
    vec2 uv_g = clamp(((gl_FragCoord.xy - shift) * inv_scr) * u_uv_scale, vec2(0.002), uv_lim);

    vec3 bg;
    if (rim_band > 0.02 && u_refraction_px > 0.5) {
        vec2 uv_r = clamp(((gl_FragCoord.xy - shift * 1.16) * inv_scr) * u_uv_scale, vec2(0.002), uv_lim);
        vec2 uv_b = clamp(((gl_FragCoord.xy - shift * 0.84) * inv_scr) * u_uv_scale, vec2(0.002), uv_lim);
        bg = vec3(
            texture(u_blur_tex, uv_r).r,
            texture(u_blur_tex, uv_g).g,
            texture(u_blur_tex, uv_b).b
        );
    } else {
        bg = texture(u_blur_tex, uv_g).rgb;
    }

    float luma = dot(bg, vec3(0.2126, 0.7152, 0.0722));
    bg = mix(vec3(luma), bg, 1.22) + vec3(u_frost_lift);

    vec3 col = mix(bg, u_tint.rgb, clamp(u_tint.a, 0.0, 0.90));

    float sheen_y = clamp((p.y / b.y) * 0.5 + 0.5, 0.0, 1.0);
    float sheen_diag = clamp((-p.x / b.x * 0.35 + p.y / b.y * 0.65) * 0.5 + 0.5, 0.0, 1.0);
    col += vec3(0.036, 0.044, 0.062) * (sheen_y * sheen_y) + vec3(0.018) * sheen_diag;

    float border = smoothstep(-2.1, -0.35, d) * mask;
    float key_dir = clamp((-grad.x * 0.55 + grad.y * 0.85) * 0.5 + 0.5, 0.0, 1.0);
    vec3 rim_col = mix(vec3(0.36, 0.62, 0.98) * 0.45, vec3(0.96, 0.98, 1.0), key_dir * sqrt(key_dir));
    col += rim_col * border * u_rim_strength;

    float n = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    col = clamp(col + (n - 0.5) * (1.0 / 255.0), 0.0, 1.0);

    frag_color = vec4(col * mask, mask);
}
"#;

struct FboPassGuard<'a> {
    gl: &'a glow::Context,
    draw_fbo: Option<glow::Framebuffer>,
    read_fbo: Option<glow::Framebuffer>,
    viewport: [i32; 4],
    scissor_on: bool,
    active_tex: u32,
    tex0_2d: Option<glow::Texture>,
}

impl<'a> FboPassGuard<'a> {
    unsafe fn capture(gl: &'a glow::Context) -> Self {
        let mut viewport = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
        let nz_fbo = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeFramebuffer);
        let nz_tex = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeTexture);
        let active_tex = gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
        gl.active_texture(glow::TEXTURE0);
        let tex0_2d = nz_tex(gl.get_parameter_i32(glow::TEXTURE_BINDING_2D));
        Self {
            gl,
            draw_fbo: nz_fbo(gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING)),
            read_fbo: nz_fbo(gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING)),
            viewport,
            scissor_on: gl.is_enabled(glow::SCISSOR_TEST),
            active_tex,
            tex0_2d,
        }
    }
}

impl Drop for FboPassGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.draw_fbo);
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.read_fbo);
            self.gl.viewport(
                self.viewport[0],
                self.viewport[1],
                self.viewport[2].max(1),
                self.viewport[3].max(1),
            );
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, self.tex0_2d);
            self.gl.active_texture(self.active_tex);
            if self.scissor_on {
                self.gl.enable(glow::SCISSOR_TEST);
            } else {
                self.gl.disable(glow::SCISSOR_TEST);
            }
            restore_egui_gl_state(self.gl);
        }
    }
}

#[inline]
unsafe fn restore_egui_gl_state(gl: &glow::Context) {
    gl.bind_vertex_array(None);
    gl.use_program(None);
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, None);
    gl.enable(glow::BLEND);
    gl.blend_func_separate(
        glow::ONE,
        glow::ONE_MINUS_SRC_ALPHA,
        glow::ONE_MINUS_DST_ALPHA,
        glow::ONE,
    );
}

unsafe fn create_fbo_target(gl: &glow::Context, cap_w: i32, cap_h: i32) -> FboTarget {
    let nz_fbo = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeFramebuffer);
    let nz_tex = |v: i32| std::num::NonZeroU32::new(v as u32).map(glow::NativeTexture);
    let prev_draw = nz_fbo(gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING));
    let prev_read = nz_fbo(gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING));
    let prev_tex = nz_tex(gl.get_parameter_i32(glow::TEXTURE_BINDING_2D));

    let tex = gl.create_texture().expect("Glass FBO texture");
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    let zero_buf = vec![0u8; (cap_w.max(1) as usize) * (cap_h.max(1) as usize) * 4];
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        cap_w,
        cap_h,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(&zero_buf)),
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
    let complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;

    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_read);
    gl.bind_texture(glow::TEXTURE_2D, prev_tex);
    FboTarget {
        fbo,
        tex,
        cap_w,
        cap_h,
        complete,
    }
}

unsafe fn destroy_fbo_target(gl: &glow::Context, target: FboTarget) {
    gl.delete_framebuffer(target.fbo);
    gl.delete_texture(target.tex);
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

            let backdrop_prog = link(AMBIENT_BACKDROP_FRAG);
            let backdrop_locs = BackdropLocs {
                u_time: gl.get_uniform_location(backdrop_prog, "u_time"),
                u_aspect: gl.get_uniform_location(backdrop_prog, "u_aspect"),
                u_has_tex: gl.get_uniform_location(backdrop_prog, "u_has_tex"),
                u_monochrome: gl.get_uniform_location(backdrop_prog, "u_monochrome"),
                u_album_tex: gl.get_uniform_location(backdrop_prog, "u_album_tex"),
                u_col0: gl.get_uniform_location(backdrop_prog, "u_col0"),
                u_col1: gl.get_uniform_location(backdrop_prog, "u_col1"),
                u_col2: gl.get_uniform_location(backdrop_prog, "u_col2"),
            };

            let blit_prog = link(BLIT_TEX_FRAG);
            let blit_locs = BlitLocs {
                u_src: gl.get_uniform_location(blit_prog, "u_src"),
                u_uv_scale: gl.get_uniform_location(blit_prog, "u_uv_scale"),
            };

            let kawase_down_prog = link(KAWASE_DOWN_FRAG);
            let kawase_down_locs = KawaseLocs {
                u_src: gl.get_uniform_location(kawase_down_prog, "u_src"),
                u_halfpixel: gl.get_uniform_location(kawase_down_prog, "u_halfpixel"),
                u_offset: gl.get_uniform_location(kawase_down_prog, "u_offset"),
                u_uv_max: gl.get_uniform_location(kawase_down_prog, "u_uv_max"),
            };

            let kawase_up_prog = link(KAWASE_UP_FRAG);
            let kawase_up_locs = KawaseLocs {
                u_src: gl.get_uniform_location(kawase_up_prog, "u_src"),
                u_halfpixel: gl.get_uniform_location(kawase_up_prog, "u_halfpixel"),
                u_offset: gl.get_uniform_location(kawase_up_prog, "u_offset"),
                u_uv_max: gl.get_uniform_location(kawase_up_prog, "u_uv_max"),
            };

            let composite_prog = link(GLASS_COMPOSITE_FRAG);
            let composite_locs = CompositeLocs {
                u_blur_tex: gl.get_uniform_location(composite_prog, "u_blur_tex"),
                u_uv_scale: gl.get_uniform_location(composite_prog, "u_uv_scale"),
                u_screen_px: gl.get_uniform_location(composite_prog, "u_screen_px"),
                u_rect_px: gl.get_uniform_location(composite_prog, "u_rect_px"),
                u_radius_px: gl.get_uniform_location(composite_prog, "u_radius_px"),
                u_tint: gl.get_uniform_location(composite_prog, "u_tint"),
                u_rim_strength: gl.get_uniform_location(composite_prog, "u_rim_strength"),
                u_refraction_px: gl.get_uniform_location(composite_prog, "u_refraction_px"),
                u_shadow_px: gl.get_uniform_location(composite_prog, "u_shadow_px"),
                u_frost_lift: gl.get_uniform_location(composite_prog, "u_frost_lift"),
            };

            Self {
                inner: Arc::new(Mutex::new(GlassGlState {
                    vao,
                    backdrop_prog,
                    backdrop_locs,
                    blit_prog,
                    blit_locs,
                    kawase_down_prog,
                    kawase_down_locs,
                    kawase_up_prog,
                    kawase_up_locs,
                    composite_prog,
                    composite_locs,
                    tier0_raw: None,
                    tier0_half: None,
                    tier0_blur: None,
                    tier0_active_dims: (0, 0),
                    tier0_uv_scale: [1.0, 1.0],
                    tier0_key: None,
                    tier0_last_time: -100.0,
                    tier0_last_offset: -1.0,
                    tier0_blur_dirty: true,
                    tier1: Vec::new(),
                    tier1_active_dims: (0, 0),
                    tier1_uv_scale: [1.0, 1.0],
                    tier1_captured_this_frame: false,
                    fence_ring: FrameFenceRing::new(),
                    fence_armed_this_frame: false,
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
        if let Ok(mut st) = self.inner.lock() {
            st.tier1_captured_this_frame = false;
            st.fence_armed_this_frame = false;
        }
    }

    pub fn invalidate_album_texture(&self) {
        if let Ok(mut st) = self.inner.lock() {
            st.tier0_key = None;
            st.tier0_blur_dirty = true;
        }
    }

    pub fn enqueue_frame_fence(&self, painter: &Painter, screen_rect: Rect) {
        if screen_rect.width() < 8.0 || screen_rect.height() < 8.0 {
            return;
        }
        let state = Arc::clone(&self.inner);
        let cb = egui::PaintCallback {
            rect: screen_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, gl_painter| {
                if let Ok(mut st) = state.lock() {
                    if !st.destroyed && !st.fence_armed_this_frame {
                        st.fence_armed_this_frame = true;
                        unsafe {
                            st.fence_ring.pace_and_advance(gl_painter.gl());
                        }
                    }
                }
            })),
        };
        painter.add(cb);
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
        if screen_rect.width() < 8.0 || screen_rect.height() < 8.0 {
            return;
        }
        let state = Arc::clone(&self.inner);
        let cb = egui::PaintCallback {
            rect: screen_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, gl_painter| {
                let [sw, sh] = info.screen_size_px;
                if let Ok(mut st) = state.lock() {
                    st.draw_backdrop_cached(
                        gl_painter.gl(),
                        sw as i32,
                        sh as i32,
                        time_secs,
                        album_tex,
                        cols,
                        monochrome,
                    );
                }
            })),
        };
        painter.add(cb);
    }

    pub fn capture_and_blur(&self, painter: &Painter, screen_rect: Rect, tier: usize, blur_offset: f32) {
        if screen_rect.width() < 8.0 || screen_rect.height() < 8.0 {
            return;
        }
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
                if let Ok(mut st) = state.lock() {
                    if t_idx == 0 {
                        st.run_tier0_blur_if_dirty(gl_painter.gl(), sw as i32, sh as i32, blur_offset);
                    } else {
                        st.run_tier1_capture_and_blur(gl_painter.gl(), sw as i32, sh as i32, blur_offset);
                    }
                }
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
                if sw < 8 || sh < 8 {
                    return;
                }
                let cx = rect.center().x * ppp;
                let cy = (sh as f32) - rect.center().y * ppp;
                let hw = rect.width() * 0.5 * ppp;
                let hh = rect.height() * 0.5 * ppp;
                let eff_tier = if mat.tier_index == 1 && tier1_ok.load(Ordering::Relaxed) {
                    1
                } else {
                    0
                };
                if let Ok(st) = state.lock() {
                    st.paint_composite(
                        gl_painter.gl(),
                        eff_tier,
                        [sw as f32, sh as f32],
                        [cx, cy, hw, hh],
                        radius_pt * ppp,
                        mat,
                    );
                }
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
                if sw < 8 || sh < 8 {
                    return;
                }
                if let Ok(mut guard_state) = state.lock() {
                    guard_state.run_tier1_capture_and_blur(gl, sw as i32, sh as i32, blur_offset);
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
                }
            })),
        })
    }

    pub fn destroy(&self, gl: &glow::Context) {
        if let Ok(mut st) = self.inner.lock() {
            st.destroy(gl);
        }
    }
}

impl GlassGlState {
    fn ensure_tier0_fbos(&mut self, gl: &glow::Context, sw: i32, sh: i32) -> (i32, i32) {
        let (rw, rh) = capped_fbo_dims(sw, sh, GLASS_TIER0_MAX_W, GLASS_TIER0_MAX_H);
        if self.tier0_raw.is_none() || self.tier0_half.is_none() || self.tier0_blur.is_none() {
            unsafe {
                if let Some(old) = self.tier0_raw.take() { destroy_fbo_target(gl, old); }
                if let Some(old) = self.tier0_half.take() { destroy_fbo_target(gl, old); }
                if let Some(old) = self.tier0_blur.take() { destroy_fbo_target(gl, old); }
                self.tier0_raw = Some(create_fbo_target(gl, GLASS_TIER0_MAX_W, GLASS_TIER0_MAX_H));
                self.tier0_half = Some(create_fbo_target(
                    gl,
                    (GLASS_TIER0_MAX_W / 2).max(4),
                    (GLASS_TIER0_MAX_H / 2).max(4),
                ));
                self.tier0_blur = Some(create_fbo_target(gl, GLASS_TIER0_MAX_W, GLASS_TIER0_MAX_H));
            }
            self.tier0_key = None;
            self.tier0_blur_dirty = true;
        }
        if self.tier0_active_dims != (rw, rh) {
            self.tier0_active_dims = (rw, rh);
            self.tier0_uv_scale = [
                rw as f32 / GLASS_TIER0_MAX_W as f32,
                rh as f32 / GLASS_TIER0_MAX_H as f32,
            ];
            self.tier0_key = None;
            self.tier0_blur_dirty = true;
        }
        (rw, rh)
    }

    fn ensure_tier1_fbos(&mut self, gl: &glow::Context, sw: i32, sh: i32) -> (i32, i32) {
        let (w0, h0) = capped_fbo_dims(sw, sh, GLASS_TIER1_MAX_W, GLASS_TIER1_MAX_H);
        if self.tier1.len() != 2 {
            unsafe {
                for lvl in self.tier1.drain(..) {
                    destroy_fbo_target(gl, lvl);
                }
                self.tier1.push(create_fbo_target(gl, GLASS_TIER1_MAX_W, GLASS_TIER1_MAX_H));
                self.tier1.push(create_fbo_target(
                    gl,
                    (GLASS_TIER1_MAX_W / 2).max(4),
                    (GLASS_TIER1_MAX_H / 2).max(4),
                ));
            }
        }
        self.tier1_active_dims = (w0, h0);
        self.tier1_uv_scale = [
            w0 as f32 / GLASS_TIER1_MAX_W as f32,
            h0 as f32 / GLASS_TIER1_MAX_H as f32,
        ];
        (w0, h0)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_backdrop_cached(
        &mut self,
        gl: &glow::Context,
        sw: i32,
        sh: i32,
        time_secs: f32,
        album_tex: Option<glow::Texture>,
        cols: [[f32; 3]; 3],
        monochrome: bool,
    ) {
        if self.destroyed || sw < 8 || sh < 8 {
            return;
        }
        let guard = unsafe { FboPassGuard::capture(gl) };
        let (rw, rh) = self.ensure_tier0_fbos(gl, sw, sh);
        let Some(ref raw) = self.tier0_raw else {
            return;
        };
        if !raw.complete {
            return;
        }

        let key = BackdropCacheKey {
            album_tex,
            cols_bits: [
                cols[0][0].to_bits(), cols[0][1].to_bits(), cols[0][2].to_bits(),
                cols[1][0].to_bits(), cols[1][1].to_bits(), cols[1][2].to_bits(),
                cols[2][0].to_bits(), cols[2][1].to_bits(), cols[2][2].to_bits(),
            ],
            monochrome,
            raw_w: rw,
            raw_h: rh,
        };
        let needs_redraw = self.tier0_key.as_ref() != Some(&key)
            || (time_secs - self.tier0_last_time).abs() >= AMBIENT_DRIFT_INTERVAL_SECS;

        if needs_redraw {
            let raw_fbo = raw.fbo;
            unsafe {
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(raw_fbo));
                gl.viewport(0, 0, rw, rh);
                gl.use_program(Some(self.backdrop_prog));

                let aspect_x = (sw as f32 / sh.max(1) as f32).max(1.0);
                let aspect_y = (sh as f32 / sw.max(1) as f32).max(1.0);
                gl.uniform_1_f32(self.backdrop_locs.u_time.as_ref(), time_secs);
                gl.uniform_2_f32(self.backdrop_locs.u_aspect.as_ref(), aspect_x, aspect_y);
                gl.uniform_1_i32(self.backdrop_locs.u_monochrome.as_ref(), if monochrome { 1 } else { 0 });
                gl.uniform_3_f32_slice(self.backdrop_locs.u_col0.as_ref(), &cols[0]);
                gl.uniform_3_f32_slice(self.backdrop_locs.u_col1.as_ref(), &cols[1]);
                gl.uniform_3_f32_slice(self.backdrop_locs.u_col2.as_ref(), &cols[2]);

                gl.active_texture(glow::TEXTURE0);
                if let Some(tex) = album_tex {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.uniform_1_i32(self.backdrop_locs.u_album_tex.as_ref(), 0);
                    gl.uniform_1_i32(self.backdrop_locs.u_has_tex.as_ref(), 1);
                } else {
                    gl.bind_texture(glow::TEXTURE_2D, None);
                    gl.uniform_1_i32(self.backdrop_locs.u_has_tex.as_ref(), 0);
                }

                gl.bind_vertex_array(Some(self.vao));
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            self.tier0_key = Some(key);
            self.tier0_last_time = time_secs;
            self.tier0_blur_dirty = true;
        }

        drop(guard);

        if let Some(ref raw) = self.tier0_raw {
            let uv_s = self.tier0_uv_scale;
            unsafe {
                gl.disable(glow::BLEND);
                gl.use_program(Some(self.blit_prog));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(raw.tex));
                gl.uniform_1_i32(self.blit_locs.u_src.as_ref(), 0);
                gl.uniform_2_f32(self.blit_locs.u_uv_scale.as_ref(), uv_s[0], uv_s[1]);
                gl.bind_vertex_array(Some(self.vao));
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                restore_egui_gl_state(gl);
            }
        }
    }

    fn run_tier0_blur_if_dirty(&mut self, gl: &glow::Context, sw: i32, sh: i32, offset: f32) {
        if self.destroyed || sw < 8 || sh < 8 {
            return;
        }
        if !self.tier0_blur_dirty
            && self.tier0_raw.is_some()
            && self.tier0_active_dims == capped_fbo_dims(sw, sh, GLASS_TIER0_MAX_W, GLASS_TIER0_MAX_H)
            && (offset - self.tier0_last_offset).abs() <= 0.01
        {
            return;
        }
        let _guard = unsafe { FboPassGuard::capture(gl) };
        let (rw, rh) = self.ensure_tier0_fbos(gl, sw, sh);
        if !self.tier0_blur_dirty && (offset - self.tier0_last_offset).abs() <= 0.01 {
            return;
        }
        let (Some(ref raw), Some(ref half), Some(ref blur)) =
            (&self.tier0_raw, &self.tier0_half, &self.tier0_blur)
        else {
            return;
        };
        if !raw.complete || !half.complete || !blur.complete {
            return;
        }
        let hw = (rw / 2).max(4);
        let hh = (rh / 2).max(4);
        let raw_uv_max = [rw as f32 / raw.cap_w as f32, rh as f32 / raw.cap_h as f32];
        let half_uv_max = [hw as f32 / half.cap_w as f32, hh as f32 / half.cap_h as f32];
        let eff_off = offset.clamp(0.4, 3.4);

        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);

            gl.use_program(Some(self.kawase_down_prog));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(half.fbo));
            gl.viewport(0, 0, hw, hh);
            gl.bind_texture(glow::TEXTURE_2D, Some(raw.tex));
            gl.uniform_1_i32(self.kawase_down_locs.u_src.as_ref(), 0);
            gl.uniform_2_f32(
                self.kawase_down_locs.u_halfpixel.as_ref(),
                0.5 / raw.cap_w as f32,
                0.5 / raw.cap_h as f32,
            );
            gl.uniform_1_f32(self.kawase_down_locs.u_offset.as_ref(), eff_off);
            gl.uniform_2_f32(self.kawase_down_locs.u_uv_max.as_ref(), raw_uv_max[0], raw_uv_max[1]);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);

            gl.use_program(Some(self.kawase_up_prog));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(blur.fbo));
            gl.viewport(0, 0, rw, rh);
            gl.bind_texture(glow::TEXTURE_2D, Some(half.tex));
            gl.uniform_1_i32(self.kawase_up_locs.u_src.as_ref(), 0);
            gl.uniform_2_f32(
                self.kawase_up_locs.u_halfpixel.as_ref(),
                0.5 / half.cap_w as f32,
                0.5 / half.cap_h as f32,
            );
            gl.uniform_1_f32(self.kawase_up_locs.u_offset.as_ref(), eff_off);
            gl.uniform_2_f32(self.kawase_up_locs.u_uv_max.as_ref(), half_uv_max[0], half_uv_max[1]);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
        self.tier0_last_offset = offset;
        self.tier0_blur_dirty = false;
    }

    fn run_tier1_capture_and_blur(&mut self, gl: &glow::Context, sw: i32, sh: i32, offset: f32) {
        if self.destroyed || sw < 8 || sh < 8 || self.tier1_captured_this_frame {
            return;
        }
        self.tier1_captured_this_frame = true;

        unsafe {
            let guard = FboPassGuard::capture(gl);
            let (w0, h0) = self.ensure_tier1_fbos(gl, sw, sh);
            if self.tier1.len() < 2 || !self.tier1[0].complete || !self.tier1[1].complete {
                return;
            }
            let w1 = (w0 / 2).max(4);
            let h1 = (h0 / 2).max(4);
            let eff_off = offset.clamp(0.4, 3.6);

            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);

            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, guard.draw_fbo);
            let src_samples = gl.get_parameter_i32(glow::SAMPLE_BUFFERS);
            let src_ok = gl.check_framebuffer_status(glow::READ_FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;

            if src_ok && src_samples == 0 {
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.tier1[0].fbo));
                gl.blit_framebuffer(
                    0, 0, sw, sh,
                    0, 0, w0, h0,
                    glow::COLOR_BUFFER_BIT,
                    glow::LINEAR,
                );
            } else if let Some(ref raw0) = self.tier0_raw {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.tier1[0].fbo));
                gl.viewport(0, 0, w0, h0);
                gl.use_program(Some(self.blit_prog));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(raw0.tex));
                gl.uniform_1_i32(self.blit_locs.u_src.as_ref(), 0);
                gl.uniform_2_f32(
                    self.blit_locs.u_uv_scale.as_ref(),
                    self.tier0_uv_scale[0],
                    self.tier0_uv_scale[1],
                );
                gl.bind_vertex_array(Some(self.vao));
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            } else {
                return;
            }

            let t0_cap = (self.tier1[0].cap_w, self.tier1[0].cap_h);
            let t1_cap = (self.tier1[1].cap_w, self.tier1[1].cap_h);
            let uv0_max = [w0 as f32 / t0_cap.0 as f32, h0 as f32 / t0_cap.1 as f32];
            let uv1_max = [w1 as f32 / t1_cap.0 as f32, h1 as f32 / t1_cap.1 as f32];

            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);

            gl.use_program(Some(self.kawase_down_prog));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.tier1[1].fbo));
            gl.viewport(0, 0, w1, h1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tier1[0].tex));
            gl.uniform_1_i32(self.kawase_down_locs.u_src.as_ref(), 0);
            gl.uniform_2_f32(
                self.kawase_down_locs.u_halfpixel.as_ref(),
                0.5 / t0_cap.0 as f32,
                0.5 / t0_cap.1 as f32,
            );
            gl.uniform_1_f32(self.kawase_down_locs.u_offset.as_ref(), eff_off);
            gl.uniform_2_f32(self.kawase_down_locs.u_uv_max.as_ref(), uv0_max[0], uv0_max[1]);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);

            gl.use_program(Some(self.kawase_up_prog));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.tier1[0].fbo));
            gl.viewport(0, 0, w0, h0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tier1[1].tex));
            gl.uniform_1_i32(self.kawase_up_locs.u_src.as_ref(), 0);
            gl.uniform_2_f32(
                self.kawase_up_locs.u_halfpixel.as_ref(),
                0.5 / t1_cap.0 as f32,
                0.5 / t1_cap.1 as f32,
            );
            gl.uniform_1_f32(self.kawase_up_locs.u_offset.as_ref(), eff_off);
            gl.uniform_2_f32(self.kawase_up_locs.u_uv_max.as_ref(), uv1_max[0], uv1_max[1]);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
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
        let (blur_tex, uv_s) = if tier == 1 {
            if let Some(t1) = self.tier1.first().filter(|t| t.complete) {
                (Some(t1.tex), self.tier1_uv_scale)
            } else {
                (
                    self.tier0_blur.as_ref().filter(|t| t.complete).map(|t| t.tex),
                    self.tier0_uv_scale,
                )
            }
        } else {
            (
                self.tier0_blur.as_ref().filter(|t| t.complete).map(|t| t.tex),
                self.tier0_uv_scale,
            )
        };
        let Some(tex) = blur_tex else {
            return;
        };
        unsafe {
            gl.use_program(Some(self.composite_prog));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.uniform_1_i32(self.composite_locs.u_blur_tex.as_ref(), 0);
            gl.uniform_2_f32(self.composite_locs.u_uv_scale.as_ref(), uv_s[0], uv_s[1]);
            gl.uniform_2_f32(self.composite_locs.u_screen_px.as_ref(), screen_px[0], screen_px[1]);
            gl.uniform_4_f32_slice(self.composite_locs.u_rect_px.as_ref(), &rect_px);
            gl.uniform_1_f32(self.composite_locs.u_radius_px.as_ref(), radius_px);
            gl.uniform_4_f32_slice(self.composite_locs.u_tint.as_ref(), &mat.tint_rgba);
            gl.uniform_1_f32(self.composite_locs.u_rim_strength.as_ref(), mat.rim_strength);
            gl.uniform_1_f32(self.composite_locs.u_refraction_px.as_ref(), mat.refraction_px);
            gl.uniform_1_f32(self.composite_locs.u_shadow_px.as_ref(), mat.shadow_px);
            gl.uniform_1_f32(self.composite_locs.u_frost_lift.as_ref(), mat.frost_lift);

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            restore_egui_gl_state(gl);
        }
    }

    fn destroy(&mut self, gl: &glow::Context) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        unsafe {
            self.fence_ring.destroy(gl);
            if let Some(t) = self.tier0_raw.take() { destroy_fbo_target(gl, t); }
            if let Some(t) = self.tier0_half.take() { destroy_fbo_target(gl, t); }
            if let Some(t) = self.tier0_blur.take() { destroy_fbo_target(gl, t); }
            for lvl in self.tier1.drain(..) { destroy_fbo_target(gl, lvl); }
            gl.delete_program(self.backdrop_prog);
            gl.delete_program(self.blit_prog);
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
