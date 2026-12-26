//! Faithful 1:1 port of ReChord v1.18 + ReChord Android `SpeakerDriver.kt` Player Faces
//! (Vinyl, Tape Reel, 2.5D Multi-Layer Speaker with Center Cover Screen & Inside-Out Ripples),
//! 3 live-preview Appearance modals (single-layer Foreground, scrollable), pixel-centered
//! geometric vector icons, and proportionally scaled 8-button Liquid Glass side rail.

use std::f32::consts::TAU;

use egui::{
    Align2, Color32, ColorImage, CornerRadius, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2,
};

use crate::model::Track;
use crate::rechord_phase1::PlaybackFace;
use crate::theme;

use super::{Action, App, glass, pages, rechord_ui, widgets};

const TONEARM_PNG: &[u8] = include_bytes!("../../assets/quality/tonearm_flat.png");
const FLANGES_PNG: &[u8] = include_bytes!("../../assets/quality/flanges_mechanism.png");
const SPEAKER_PAPER_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_paper.png");
const SPEAKER_WOVEN_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_woven.png");
const SPEAKER_ALU_PNG: &[u8] = include_bytes!("../../assets/quality/speaker_photo_aluminum.png");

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

// Exact v1.18 tonearm kinematics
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

// Exact v1.18 cassette asset dimensions
const CASSETTE_SRC_W: f32 = 2720.0;
const CASSETTE_SRC_H: f32 = 1530.0;

// Exact Android `SpeakerDriver.kt` (`7944.mp4`) geometry & suspension constants
const SPEAKER_SCREW_FRACTION: f32 = 0.955;
const SPEAKER_ARC_FRACTION: f32 = 0.908;
// Simple speaker proportions matching v1.18 side-by-side references (slim outer frame, plump black rubber roll, bold cone).
// Photorealistic speaker keeps its own dedicated `PHOTO_CONE_FRACTION = 0.720` untouched!
const SPEAKER_SURROUND_OUTER: f32 = 0.892;
const SPEAKER_CONE_FRACTION: f32 = 0.745;
const PHOTO_CONE_FRACTION: f32 = 0.720;
const SPEAKER_CAP_FRACTION: f32 = 0.330;
const SPEAKER_BEZEL_MULT: f32 = 1.075;
const CONE_TRAVEL: f32 = 0.070;
const SCREEN_TRAVEL: f32 = 0.045;

/// True damped voice-coil suspension + adaptive beat onset detector + inertial center-cap follower
/// ported 1:1 from ReChord Android `SpeakerDriver.kt` (`SpeakerSpring` + `SpeakerBeat` + `SpeakerFollower`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SpeakerRipple {
    pub age: f32,
    pub strength: f32,
}

pub const RIPPLE_DUR_SECS: f32 = 0.60;

pub struct SpeakerPhysicsState {
    pub cone_pos: f32,
    pub cone_vel: f32,
    pub spring_push: f32,
    pub spring_draw: f32,
    pub cap_pos: f32,
    pub cap_vel: f32,
    pub cone_pos_vis: f32,
    pub cap_pos_vis: f32,
    pub ripples: [SpeakerRipple; 4],
    pub ripple_next: usize,
    pub beat_slow: f32,
    pub beat_peak: f32,
    pub beat_avg: f32,
    pub beat_level: f32,
    pub beat_last: f32,
    pub since_kick: f32,
    pub silent_secs: f32,
    pub fallback_beat_idx: i32,
    pub clock_secs: f32,
    pub rumble_amp: f32,
}

impl Default for SpeakerPhysicsState {
    fn default() -> Self {
        Self {
            cone_pos: 0.0,
            cone_vel: 0.0,
            spring_push: 0.0,
            spring_draw: 0.0,
            cap_pos: 0.0,
            cap_vel: 0.0,
            cone_pos_vis: 0.0,
            cap_pos_vis: 0.0,
            ripples: [SpeakerRipple { age: -1.0, strength: 0.0 }; 4],
            ripple_next: 0,
            beat_slow: 0.0,
            beat_peak: 0.15,
            beat_avg: 0.0,
            beat_level: 0.0,
            beat_last: 0.0,
            since_kick: 1.0,
            silent_secs: 0.0,
            fallback_beat_idx: -1,
            clock_secs: 0.0,
            rumble_amp: 0.0,
        }
    }
}

impl SpeakerPhysicsState {
    pub fn emit_ripple(&mut self, strength: f32) {
        self.ripples[self.ripple_next] = SpeakerRipple {
            age: 0.0,
            strength: strength.clamp(0.28, 1.0),
        };
        self.ripple_next = (self.ripple_next + 1) % self.ripples.len();
    }

    pub fn has_live_ripples(&self) -> bool {
        self.ripples.iter().any(|r| r.age >= 0.0 && r.age < RIPPLE_DUR_SECS)
    }

    pub fn step_active(&mut self, heard_bass: f32, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.clock_secs += dt;
        self.since_kick += dt;

        for r in &mut self.ripples {
            if r.age >= 0.0 {
                r.age += dt;
                if r.age >= RIPPLE_DUR_SECS {
                    r.age = -1.0;
                }
            }
        }

        if heard_bass > 0.015 {
            self.silent_secs = 0.0;
        } else {
            self.silent_secs += dt;
        }

        let kick = if self.silent_secs < 0.75 {
            self.beat_peak = heard_bass.max(self.beat_peak * (-dt / 8.0).exp());
            let bass = heard_bass / self.beat_peak.max(0.12);
            let rise = bass - self.beat_slow;
            let onset = rise > 0.085 && bass > self.beat_last && self.since_kick >= 0.11;
            self.beat_slow += rise * (1.0 - (-dt / 0.25).exp());
            self.beat_avg += (bass - self.beat_avg) * (1.0 - (-dt / 1.2).exp());
            let lvl_tau = if bass > self.beat_level { 0.06 } else { 0.24 };
            self.beat_level += (bass - self.beat_level) * (1.0 - (-dt / lvl_tau).exp());
            self.beat_last = bass;

            if onset {
                self.since_kick = 0.0;
                ((0.38 + 1.45 * rise) * (0.5 + 0.5 * bass * bass)).min(1.08)
            } else {
                0.0
            }
        } else {
            let beat_idx = (self.clock_secs * (116.0 / 60.0)).floor() as i32;
            self.beat_level += (0.52 - self.beat_level) * (dt * 4.0).min(1.0);
            self.beat_avg += (0.45 - self.beat_avg) * (dt * 2.0).min(1.0);
            if beat_idx != self.fallback_beat_idx {
                self.fallback_beat_idx = beat_idx;
                self.since_kick = 0.0;
                if beat_idx % 2 == 0 { 0.95 } else { 0.62 }
            } else {
                0.0
            }
        };

        if kick > 0.0 {
            self.spring_push = (self.spring_push + kick * 1.25).min(2.1);
            self.cone_vel += kick * 14.5;
            if kick >= 0.44 {
                self.emit_ripple(kick);
            }
        }

        let sway = 1.2 * (self.beat_level - 0.75 * self.beat_avg);
        let turn = TAU * self.clock_secs;
        let breath = 0.13 * (turn * 0.7).sin() + 0.06 * (turn * 1.9).sin();
        let rest = (sway + breath * self.beat_level.clamp(0.18, 1.0)).clamp(-0.55, 0.85);

        let w_cone = TAU * 9.0;
        let w_cap = TAU * 5.0;
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(0.004);
            self.spring_push *= (-h / 0.15).exp();
            self.spring_draw += (self.spring_push - self.spring_draw) * (h / 0.20);
            let target = rest + self.spring_push - 0.8 * self.spring_draw;
            self.cone_vel += (-w_cone * w_cone * (self.cone_pos - target) - 2.0 * 0.5 * w_cone * self.cone_vel) * h;
            self.cone_pos = (self.cone_pos + self.cone_vel * h).clamp(-0.7, 1.4);

            self.cap_vel += (w_cap * w_cap * (self.cone_pos - self.cap_pos) - w_cap * self.cap_vel) * h;
            self.cap_pos = (self.cap_pos + self.cap_vel * h).clamp(-1.0, 1.6);
            left -= h;
        }

        // Pure 1.18 `SpeakerDriver.kt` suspension motion (NO artificial 24/39 Hz buzzing sine wave!).
        self.rumble_amp = 0.0;
        self.cone_pos_vis = self.cone_pos;
        self.cap_pos_vis = self.cap_pos;
    }

    pub fn step_idle(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        for r in &mut self.ripples {
            if r.age >= 0.0 {
                r.age += dt;
                if r.age >= RIPPLE_DUR_SECS {
                    r.age = -1.0;
                }
            }
        }
        let decay = (dt * 10.0).min(1.0);
        self.cone_pos *= 1.0 - decay;
        self.cone_vel *= 1.0 - decay;
        self.spring_push *= 1.0 - decay;
        self.spring_draw *= 1.0 - decay;
        self.cap_pos *= 1.0 - decay;
        self.cap_vel *= 1.0 - decay;
        self.cone_pos_vis *= 1.0 - decay;
        self.cap_pos_vis *= 1.0 - decay;
        self.rumble_amp *= 1.0 - decay;
    }
}

// ============================================================================
// Pixel-centered geometric vector icons (exact v1.18 `src/ui/icons.rs` glyphs)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VecIcon {
    LayoutSwitch,
    HeartOutline,
    HeartFilled,
    PrevTrack,
    Play,
    Pause,
    NextTrack,
    SlidersEq,
    ShareArrow,
    LyricsBubble,
    Shuffle,
    Headphones,
    Repeat,
    RepeatOne,
    QueueList,
    CloseX,
}

/// Draws a pixel-centered geometric vector glyph inside a 24×24 coordinate frame scaled to `r`.
pub fn draw_vec_icon(painter: &egui::Painter, kind: VecIcon, c: Pos2, r: f32, color: Color32) {
    let p24 = |x: f32, y: f32| pos2(c.x + (x - 12.0) * (r / 12.0), c.y + (y - 12.0) * (r / 12.0));
    let sw = (r * 0.145).max(1.4);
    let stroke = Stroke::new(sw, color);

    match kind {
        VecIcon::LayoutSwitch => {
            let card = vec![p24(12.0, 5.2), p24(18.6, 12.0), p24(12.0, 18.8), p24(5.4, 12.0)];
            painter.add(Shape::closed_line(card, stroke));
            for sign in [-1.0_f32, 1.0] {
                let mut arc = Vec::with_capacity(9);
                for i in 0..=8 {
                    let a = (if sign > 0.0 { -0.72 } else { 2.42 }) + (i as f32 / 8.0) * 1.44;
                    arc.push(p24(12.0 + a.cos() * 9.2, 12.0 + a.sin() * 9.2));
                }
                painter.add(Shape::line(arc, Stroke::new(sw * 0.80, color.gamma_multiply(0.85))));
            }
        }

        VecIcon::HeartOutline | VecIcon::HeartFilled => {
            let mut pts = Vec::with_capacity(28);
            for i in 0..=27 {
                let t = (i as f32 / 27.0) * TAU;
                let hx = 16.0 * t.sin().powi(3);
                let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                pts.push(pos2(c.x + hx * (r / 20.5), c.y + (hy + 1.0) * (r / 20.5)));
            }
            if kind == VecIcon::HeartFilled {
                painter.add(Shape::convex_polygon(pts.clone(), color, Stroke::NONE));
            }
            painter.add(Shape::closed_line(pts, stroke));
        }
        VecIcon::PrevTrack => {
            let bar = Rect::from_min_max(p24(5.4, 6.0), p24(7.8, 18.0));
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let tri = vec![p24(8.6, 12.0), p24(18.2, 6.2), p24(18.2, 17.8)];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        VecIcon::NextTrack => {
            let bar = Rect::from_min_max(p24(16.2, 6.0), p24(18.6, 18.0));
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let tri = vec![p24(15.4, 12.0), p24(5.8, 6.2), p24(5.8, 17.8)];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        VecIcon::Play => {
            let tri = vec![p24(8.4, 5.6), p24(18.6, 12.0), p24(8.4, 18.4)];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        VecIcon::Pause => {
            let left = Rect::from_min_max(p24(7.0, 5.8), p24(10.2, 18.2));
            let right = Rect::from_min_max(p24(13.8, 5.8), p24(17.0, 18.2));
            painter.rect_filled(left, CornerRadius::same(1), color);
            painter.rect_filled(right, CornerRadius::same(1), color);
        }
        VecIcon::SlidersEq => {
            for (x, ky) in [(6.4_f32, 15.2_f32), (12.0, 8.6), (17.6, 13.8)] {
                painter.line_segment([p24(x, 4.6), p24(x, 19.4)], stroke);
                painter.circle_filled(p24(x, ky), (r * 0.19).max(1.8), color);
            }
        }
        VecIcon::ShareArrow => {
            let st = Stroke::new((r * 0.15).max(1.4), color);
            let left = pos2(c.x - r * 0.42, c.y + r * 0.03);
            let top_r = pos2(c.x + r * 0.42, c.y - r * 0.42);
            let bot_r = pos2(c.x + r * 0.42, c.y + r * 0.44);
            painter.line_segment([left, top_r], st);
            painter.line_segment([left, bot_r], st);
            let nr = (r * 0.22).max(2.1);
            painter.circle_filled(left, nr, color);
            painter.circle_filled(top_r, nr, color);
            painter.circle_filled(bot_r, nr, color);
        }
        VecIcon::LyricsBubble => {
            let bubble = Rect::from_min_max(p24(3.2, 3.8), p24(20.8, 17.6));
            painter.rect_stroke(bubble, CornerRadius::same(3), stroke, StrokeKind::Middle);
            painter.add(Shape::line(vec![p24(6.2, 17.5), p24(6.2, 20.8), p24(10.0, 17.5)], stroke));
            for qx in [7.8_f32, 13.0] {
                painter.rect_filled(Rect::from_min_max(p24(qx, 8.2), p24(qx + 2.8, 11.2)), CornerRadius::same(1), color);
                painter.line_segment([p24(qx + 2.2, 11.0), p24(qx + 0.6, 13.2)], Stroke::new(sw * 0.75, color));
            }
        }
        VecIcon::Shuffle => {
            painter.add(Shape::line(vec![p24(3.6, 7.6), p24(7.2, 7.6), p24(16.4, 16.4), p24(20.4, 16.4)], stroke));
            painter.add(Shape::line(vec![p24(18.0, 14.0), p24(20.4, 16.4), p24(18.0, 18.8)], stroke));
            painter.add(Shape::line(vec![p24(3.6, 16.4), p24(7.2, 16.4), p24(9.8, 13.8)], stroke));
            painter.add(Shape::line(vec![p24(14.0, 10.2), p24(16.4, 7.6), p24(20.4, 7.6)], stroke));
            painter.add(Shape::line(vec![p24(18.0, 5.2), p24(20.4, 7.6), p24(18.0, 10.0)], stroke));
        }
        VecIcon::Headphones => {
            let mut arc = Vec::with_capacity(19);
            for i in 0..=18 {
                let a = std::f32::consts::PI + (i as f32 / 18.0) * std::f32::consts::PI;
                arc.push(p24(12.0 + a.cos() * 7.6, 12.6 + a.sin() * 7.6));
            }
            painter.add(Shape::line(arc, stroke));
            painter.rect_filled(Rect::from_min_max(p24(3.6, 12.6), p24(6.8, 18.8)), CornerRadius::same(2), color);
            painter.rect_filled(Rect::from_min_max(p24(17.2, 12.6), p24(20.4, 18.8)), CornerRadius::same(2), color);
        }
        VecIcon::Repeat | VecIcon::RepeatOne => {
            painter.add(Shape::line(vec![p24(17.6, 4.8), p24(20.2, 7.4), p24(17.6, 10.0)], stroke));
            painter.add(Shape::line(vec![p24(4.2, 11.4), p24(4.2, 7.4), p24(20.0, 7.4)], stroke));
            painter.add(Shape::line(vec![p24(6.4, 19.2), p24(3.8, 16.6), p24(6.4, 14.0)], stroke));
            painter.add(Shape::line(vec![p24(19.8, 12.6), p24(19.8, 16.6), p24(4.0, 16.6)], stroke));
            if kind == VecIcon::RepeatOne {
                painter.circle_filled(p24(12.0, 12.0), (r * 0.16).max(1.8), color);
            }
        }
        VecIcon::QueueList => {
            for y in [7.2_f32, 12.0, 16.8] {
                painter.circle_filled(p24(5.0, y), (r * 0.11).max(1.2), color);
                painter.line_segment([p24(8.4, y), p24(19.6, y)], stroke);
            }
        }
        VecIcon::CloseX => {
            painter.line_segment([p24(6.6, 6.6), p24(17.4, 17.4)], stroke);
            painter.line_segment([p24(17.4, 6.6), p24(6.6, 17.4)], stroke);
        }
    }
}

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

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn resolve_vinyl_base_rgb(color_mode: usize, accent: Color32, custom: [u8; 3]) -> [u8; 3] {
    match color_mode {
        0 => [26, 28, 34],
        1 => [
            ((accent.r() as f32 * 0.78) + 38.0).clamp(42.0, 235.0) as u8,
            ((accent.g() as f32 * 0.78) + 46.0).clamp(48.0, 235.0) as u8,
            ((accent.b() as f32 * 0.82) + 56.0).clamp(58.0, 242.0) as u8,
        ],
        _ => custom,
    }
}

/// Seek gesture outcome returned by interactive Vinyl tonearm, Tape Reel spool, and Speaker arc.
#[derive(Clone, Copy, Default)]
pub struct FaceSeekOutcome {
    pub drawn: bool,
    pub dragging_frac: Option<f32>,
    pub commit_frac: Option<f32>,
}

pub fn resolve_speaker_base_rgb(color_mode: usize, finish_idx: usize, accent: Color32, custom: [u8; 3]) -> [u8; 3] {
    let fin = finish_idx % 3;
    let raw = match color_mode {
        0 => match fin {
            2 => [164, 170, 180],
            _ => [82, 86, 94],
        },
        1 => [
            (accent.r() as f32 * 0.84).clamp(18.0, 212.0) as u8,
            (accent.g() as f32 * 0.84).clamp(18.0, 212.0) as u8,
            (accent.b() as f32 * 0.88).clamp(20.0, 224.0) as u8,
        ],
        _ => custom,
    };
    if fin == 2 && color_mode != 0 {
        [
            ((169u16 * 58 + raw[0] as u16 * 42) / 100) as u8,
            ((171u16 * 58 + raw[1] as u16 * 42) / 100) as u8,
            ((182u16 * 58 + raw[2] as u16 * 42) / 100) as u8,
        ]
    } else {
        raw
    }
}

/// Generates raw RGBA pixels (`dim x dim`) for any of the 16 vinyl / reel flange finishes.
/// Shared by both the live Now Playing UI (`512x512`) and the 1080x1920 Share Clip exporter!
pub fn generate_vinyl_finish_rgba(
    finish_idx: usize,
    base_rgb: [u8; 3],
    dim: usize,
    for_flange: bool,
) -> Vec<u8> {
    let fin = finish_idx % 16;
    let q = [base_rgb[0] & 0xFC, base_rgb[1] & 0xFC, base_rgb[2] & 0xFC];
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
            let ang = ny.atan2(nx);

            let mut col = c1;
            let mut alpha = 1.0f32;

            match fin {
                0 => col = c1,
                1 => {
                    let glow = 0.85 + 0.25 * (1.0 - r);
                    col = [c1[0] * glow, c1[1] * glow, c1[2] * glow];
                    alpha = if r > 0.34 { 0.74 + 0.14 * (1.0 - r) } else { 0.92 };
                }
                2 => {
                    let n = fbm(nx * 3.1 + 1.4, ny * 3.1 + 2.7);
                    let wisp = ((n - 0.36) * 2.4).clamp(0.0, 1.0);
                    col = lerp3([c1[0] * 0.28, c1[1] * 0.30, c1[2] * 0.34], c2, wisp);
                }
                3 => {
                    let warp = fbm(nx * 4.5, ny * 4.5);
                    let vein = ((nx * 4.0 + ny * 3.0 + warp * 4.2).sin() * 0.5 + 0.5).powf(2.6);
                    let speck = if hash2((px as f32 * 0.5).floor(), (py as f32 * 0.5).floor()) > 0.975 { 0.85 } else { 0.0 };
                    col = lerp3(c1, [0.92, 0.96, 1.0], (vein * 0.45 + speck).clamp(0.0, 1.0));
                }
                4 => {
                    let sw = ((ang * 3.0 + r * 9.5).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    col = lerp3(c1, c2, smoothstep(0.32, 0.68, sw));
                }
                5 => {
                    let neb = fbm(nx * 3.5 + ang * 0.4, ny * 3.5 - r * 1.2);
                    let deep = [c1[0] * 0.22 + 0.06, c1[1] * 0.24 + 0.08, c1[2] * 0.42 + 0.18];
                    let bright = [c2[0] * 0.85 + 0.15, c2[1] * 0.65 + 0.25, 0.98];
                    col = lerp3(deep, bright, smoothstep(0.36, 0.74, neb));
                    if hash2((px as f32 * 0.7).floor(), (py as f32 * 0.7).floor()) > 0.988 {
                        col = [1.0, 1.0, 1.0];
                    }
                }
                6 => {
                    let ray = hash2(((ang + std::f32::consts::PI) * 14.0).floor(), (r * 6.0).floor());
                    let streak = ((ang * 19.0 + fbm(nx * 5.0, ny * 5.0) * 3.0).sin() * 0.5 + 0.5).powf(5.0);
                    let dot = if ray > 0.84 && r > 0.30 { 0.72 } else { 0.0 };
                    col = lerp3(c1, [0.95, 0.98, 1.0], (streak * 0.65 + dot).clamp(0.0, 1.0));
                }
                7 => col = lerp3(c1, c2, smoothstep(-0.02, 0.02, nx * 0.85 + ny * 0.52)),
                8 => col = lerp3(c2, c1, smoothstep(0.56, 0.60, r)),
                9 => {
                    let wave = ((ang * 4.0 + r * 18.0).sin() * 0.5 + 0.5) * 0.45;
                    let iri = [
                        0.5 + 0.5 * (ang * 2.0 + r * 6.0).sin(),
                        0.5 + 0.5 * (ang * 2.0 + r * 6.0 + 2.1).sin(),
                        0.5 + 0.5 * (ang * 2.0 + r * 6.0 + 4.2).sin(),
                    ];
                    col = lerp3(c1, iri, wave);
                }
                10 => {
                    let lobe = (ang * 2.0 - 0.7).cos().abs().powf(2.2);
                    col = lerp3([c1[0] * 0.55, c1[1] * 0.58, c1[2] * 0.62], [0.92, 0.95, 0.99], lobe * 0.78);
                }
                11 => {
                    let g1 = hash2((px as f32 * 0.65).floor(), (py as f32 * 0.65).floor());
                    let g2 = hash2((px as f32 * 0.65).floor() + 31.0, (py as f32 * 0.65).floor() + 17.0);
                    col = if g1 > 0.955 {
                        lerp3([0.96, 0.97, 1.0], c2, g2)
                    } else {
                        [c1[0] * 0.86, c1[1] * 0.86, c1[2] * 0.88]
                    };
                }
                12 => {
                    let lobe = (ang * 2.0 - 0.6).cos().abs().powf(1.8);
                    col = lerp3([c1[0] * 0.74, c1[1] * 0.80, c1[2] * 0.86], [0.88, 0.94, 0.98], lobe * 0.55);
                }
                13 => {
                    let blade = ((ang * 4.0 + r * 2.2).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    col = lerp3(c1, c2, smoothstep(0.42, 0.58, blade));
                }
                14 => {
                    let a = (ang + std::f32::consts::PI) / TAU;
                    col = if a < 1.0 / 3.0 { c1 } else if a < 2.0 / 3.0 { c2 } else { c3 };
                }
                _ => {
                    let lobe = (ang * 2.0 - 0.5).cos().abs().powf(1.9);
                    col = lerp3([0.64, 0.48, 0.14], [1.0, 0.91, 0.54], lobe * 0.82);
                }
            }

            // Keep cross-gloss and micro-grooves STRICTLY outside the center paper label (r > 0.365)
            // on Vinyl records so no jagged ring or cross-gloss bleeds across no-cover tracks (DFF)!
            let groove_mask = if for_flange { 1.0 } else { smoothstep(0.362, 0.392, r) };
            let aniso = (ang * 2.0 - 0.85).cos().abs().powf(3.2) * 0.24 * groove_mask;
            let groove_freq = if for_flange { 48.0 } else { 78.0 };
            let groove = if r < 0.97 {
                (((r * groove_freq * TAU).sin() * 0.040) + ((r * 14.0 * TAU).sin() * 0.015)) * groove_mask
            } else {
                0.0
            };
            let outer_bevel = if r > 0.958 { (r - 0.958) * 3.2 } else { 0.0 };
            for ch in &mut col {
                *ch = (*ch + aniso + groove + outer_bevel).clamp(0.0, 1.0);
            }

            let i = (py * dim + px) * 4;
            pixels[i] = (col[0] * 255.0) as u8;
            pixels[i + 1] = (col[1] * 255.0) as u8;
            pixels[i + 2] = (col[2] * 255.0) as u8;
            pixels[i + 3] = (alpha * edge_aa * 255.0) as u8;
        }
    }
    pixels
}

/// Generates & caches a crisp procedural RGBA vinyl / reel flange texture for all 16 finishes.
pub fn vinyl_finish_texture(
    ctx: &egui::Context,
    finish_idx: usize,
    base_rgb: [u8; 3],
    dim: usize,
    for_flange: bool,
) -> TextureHandle {
    let fin = finish_idx % 16;
    let q = [base_rgb[0] & 0xFC, base_rgb[1] & 0xFC, base_rgb[2] & 0xFC];
    let key = egui::Id::new(("rechord-vinyl-tex-v5", fin, q, dim, for_flange));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let pixels = generate_vinyl_finish_rgba(fin, q, dim, for_flange);
    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tex = ctx.load_texture(format!("rechord_vinyl_v5_{fin}_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

// ============================================================================
// Android `SpeakerDriver.kt` 1:1 2.5D Multi-Layer Speaker Renderer:
//   Layer 1: Stationary cast-metal frame (brushed aluminum ring, bevels, 8 countersunk screws)
//   Layer 2: Dynamic rubber half-roll surround (inner edge & crest move with cone push)
//   Layer 3: Moving 2.5D frustum cone (`Paper` / `Woven` / `Brushed aluminum`, 14 concentric
//            3D relief ridges, top-left directional lighting, deep bowl darkening)
//   Layer 4: INSIDE-OUT acoustic ripples (`cap_bezel -> cone_r`, strictly on the cone!)
//   Layer 5: Center circular glass ALBUM ART SCREEN with brushed bezel, accent glow,
//            push-reactive drop shadow, lagging excursion, glass reflection & specular glint!
// ============================================================================

/// Generates raw RGBA pixels (`dim x dim`) for the stationary 8-screw cast-metal speaker frame.
pub fn generate_speaker_frame_rgba(dim: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; dim * dim * 4];
    let inv = 2.0 / (dim as f32);
    let aa = 2.4 / (dim as f32);

    // 8 screws matching Android `SPEAKER_SCREWS`
    let mut screws = [(0.0f32, 0.0f32); 8];
    for (k, sc) in screws.iter_mut().enumerate() {
        let deg = -10.0_f32 + k as f32 * 45.0;
        let a = (deg - 90.0).to_radians();
        *sc = (a.cos() * SPEAKER_SCREW_FRACTION, a.sin() * SPEAKER_SCREW_FRACTION);
    }

    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            // Exact v1.18 slim dark cast-metal basket (`r = 0.882..1.00`, NOT wide bright grey ring!)
            if r > 1.0 || r < 0.882 {
                continue;
            }
            let outer_aa = ((1.0 - r) / aa).clamp(0.0, 1.0);
            let inner_aa = ((r - 0.882) / aa).clamp(0.0, 1.0);
            let alpha = outer_aa * inner_aa;
            let ang = ny.atan2(nx);

            let dir_lit = ((-nx * 0.707 - ny * 0.707) * 0.5 + 0.5).clamp(0.0, 1.0);
            let lobes = (ang * 2.0 - 0.785).cos().abs().powf(2.8) * 0.045;
            let brush = (r * 110.0 * TAU).sin() * 0.004;
            let outer_bevel = smoothstep(0.976, 0.994, r) * (0.11 * dir_lit - 0.04);
            let arc_groove = if (r - SPEAKER_ARC_FRACTION).abs() < 0.010 { -0.045 } else { 0.0 };
            let inner_bevel = smoothstep(0.900, 0.886, r) * (0.06 * (1.0 - dir_lit) - 0.025);

            let v = (0.042 + 0.068 * dir_lit + lobes + brush + outer_bevel + arc_groove + inner_bevel).clamp(0.016, 0.24);
            let mut c = [v, v * 1.02, v * 1.07];

            for &(sx, sy) in &screws {
                let dx = nx - sx;
                let dy = ny - sy;
                let sd = (dx * dx + dy * dy).sqrt();
                if sd < 0.028 {
                    let well = smoothstep(0.028, 0.022, sd);
                    let head = smoothstep(0.022, 0.017, sd);
                    let s_lit = (0.68 - sd * 14.0 + (-dx * 3.5 - dy * 4.2)).clamp(0.16, 0.88);
                    let slot = (dx.abs() < 0.0038 && dy.abs() < 0.013) || (dy.abs() < 0.0038 && dx.abs() < 0.013);
                    let sv = if slot { 0.07 } else { s_lit };
                    let sc_rgb = lerp3([0.02, 0.02, 0.025], [sv, sv * 1.02, sv * 1.05], head);
                    c = lerp3(c, sc_rgb, well);
                }
            }

            let i = (py * dim + px) * 4;
            pixels[i] = (c[0] * 255.0) as u8;
            pixels[i + 1] = (c[1] * 255.0) as u8;
            pixels[i + 2] = (c[2] * 255.0) as u8;
            pixels[i + 3] = (alpha * 255.0) as u8;
        }
    }

    pixels
}

/// Layer 1: Stationary cast-metal speaker frame (cached RGBA texture, transparent inside `0.84r`).
fn speaker_frame_texture(ctx: &egui::Context, dim: usize) -> TextureHandle {
    let key = egui::Id::new(("rechord-spk-frame-v15", dim));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let pixels = generate_speaker_frame_rgba(dim);
    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tex = ctx.load_texture(format!("rechord_spk_frame_v5_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

/// Layer 3: Moving 2.5D frustum woofer cone texture (`Paper` / `Woven` / `Brushed aluminum`)
/// with 14 concentric 3D relief ridges, radial bowl darkening (`coneDeep -> cone`), top-left
/// light + bottom-right surround shadow! Rendered independently so ONLY the cone moves on bass!
/// Generates raw RGBA pixels (`dim x dim`) for the 2.5D 14-ridge frustum woofer cone.
pub fn generate_speaker_cone_rgba(finish_idx: usize, base_rgb: [u8; 3], dim: usize) -> Vec<u8> {
    let fin = finish_idx % 3;
    let q = [base_rgb[0] & 0xFC, base_rgb[1] & 0xFC, base_rgb[2] & 0xFC];
    let cone_c = rgb_u8_to_f32(q);
    let cone_deep = lerp3(cone_c, [0.03, 0.035, 0.05], 0.62);
    let mut pixels = vec![0u8; dim * dim * 4];
    let inv = 2.0 / (dim as f32);
    let aa = 2.4 / (dim as f32);
    let cap_share = SPEAKER_CAP_FRACTION / SPEAKER_CONE_FRACTION;

    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r > 1.0 {
                continue;
            }
            let edge_aa = ((1.0 - r) / aa).clamp(0.0, 1.0);
            let ang = ny.atan2(nx);

            // Deep v1.18 conical frustum shading: rich dark throat, bright lower bowl, deep shadow under rubber lip
            let depth_t = ((r - cap_share) / (1.0 - cap_share)).clamp(0.0, 1.0);
            let base = lerp3(cone_deep, cone_c, depth_t.powf(0.68));
            let center_ao = smoothstep(cap_share + 0.24, cap_share, r) * 0.44;
            let dir_grad = (nx * 0.36 + ny * 0.92).clamp(-1.0, 1.0);
            let outer_ao = smoothstep(0.84, 1.0, r) * (0.48 + 0.26 * (-dir_grad).max(0.0));

            let mut col = match fin {
                0 => {
                    // Exact v1.18 Paper: 19 crisp corrugated pressed concentric ribs + fine organic pulp (ZERO milky washout!)
                    let rib = (depth_t * 19.0 * TAU).cos();
                    let rib_shade = rib * 0.21 + rib.max(0.0).powf(2.0) * 0.085;
                    let fine = (hash2(px as f32 * 0.75, py as f32 * 0.75) - 0.5) * 0.028;
                    let shade = (0.94 - center_ao - outer_ao + rib_shade + fine).clamp(0.06, 1.24);
                    let spec = rib.max(0.0).powf(3.0) * (0.030 + 0.045 * dir_grad.max(0.0));
                    [
                        base[0] * shade + spec * (0.45 + base[0] * 0.55),
                        base[1] * shade + spec * (0.45 + base[1] * 0.55),
                        base[2] * shade + spec * (0.45 + base[2] * 0.55),
                    ]
                }
                1 => {
                    // Exact v1.18 Woven: tight, fine 45° 2×2 carbon/Kevlar basketweave (`scale = 44.0`) + deep dark crevices!
                    let scale = 44.0;
                    let u = (nx * 0.7071 - ny * 0.7071) * scale;
                    let v = (nx * 0.7071 + ny * 0.7071) * scale;
                    let iu = u.floor() as i32;
                    let iv = v.floor() as i32;
                    let fu = u - u.floor();
                    let fv = v - v.floor();
                    let warp_top = (iu + iv).rem_euclid(4) < 2;
                    let (along, across) = if warp_top { (fu, fv) } else { (fv, fu) };
                    let bundle_h = (across * std::f32::consts::PI).sin().powf(0.60);
                    let edge_crevice = smoothstep(0.0, 0.18, across) * smoothstep(1.0, 0.82, across)
                        * smoothstep(0.0, 0.12, along) * smoothstep(1.0, 0.88, along);
                    let sheen_dir = if warp_top { 0.90 + 0.26 * dir_grad } else { 0.62 - 0.16 * dir_grad };
                    let thread_lit = (0.20 + 0.92 * bundle_h * sheen_dir) * (0.18 + 0.82 * edge_crevice);
                    let bowl = (1.02 - center_ao * 0.92 - outer_ao).clamp(0.10, 1.18);
                    let shade = (thread_lit * bowl).clamp(0.04, 1.26);
                    let gloss = (bundle_h.powf(4.0) * edge_crevice * (0.045 + 0.065 * dir_grad.max(0.0)))
                        * if warp_top { 1.0 } else { 0.40 };
                    [
                        base[0] * shade + gloss * (0.50 + base[0] * 0.50),
                        base[1] * shade + gloss * (0.50 + base[1] * 0.50),
                        base[2] * shade + gloss * (0.50 + base[2] * 0.50),
                    ]
                }
                _ => {
                    // Exact v1.18 Brushed aluminum: crisp fine concentric radial lathe grooves (`64` clear rings)
                    // + sharp anisotropic diagonal light/dark metallic wedges!
                    let lathe = (depth_t * 64.0 * TAU).sin() * 0.068 + (depth_t * 128.0 * TAU).cos() * 0.022;
                    let fan_hi = (ang * 2.0 - 0.95).cos().abs().powf(2.2);
                    let fan_lo = (ang * 2.0 + 0.62).cos().abs().powf(2.0);
                    let bowl = (0.72 - center_ao * 0.82 - outer_ao * 0.98 + lathe - fan_lo * 0.22).clamp(0.08, 1.05);
                    let metal_base = lerp3(base, [0.76, 0.80, 0.86], 0.22);
                    let metal_hi = lerp3(base, [0.95, 0.97, 1.0], 0.48);
                    let hi = (fan_hi * 0.46) * (1.0 - center_ao * 0.55 - outer_ao * 0.72);
                    [
                        metal_base[0] * bowl + metal_hi[0] * hi,
                        metal_base[1] * bowl + metal_hi[1] * hi,
                        metal_base[2] * bowl + metal_hi[2] * hi,
                    ]
                }
            };

            let bowl_lit = 1.0 + dir_grad * 0.14;
            for ch in &mut col {
                *ch = (*ch * bowl_lit).clamp(0.0, 1.0);
            }

            let i = (py * dim + px) * 4;
            pixels[i] = (col[0] * 255.0) as u8;
            pixels[i + 1] = (col[1] * 255.0) as u8;
            pixels[i + 2] = (col[2] * 255.0) as u8;
            pixels[i + 3] = (edge_aa * 255.0) as u8;
        }
    }

    pixels
}

pub fn speaker_cone_only_texture(
    ctx: &egui::Context,
    finish_idx: usize,
    base_rgb: [u8; 3],
    dim: usize,
) -> TextureHandle {
    let fin = finish_idx % 3;
    let q = [base_rgb[0] & 0xFC, base_rgb[1] & 0xFC, base_rgb[2] & 0xFC];
    let key = egui::Id::new(("rechord-spk-cone-v15", fin, q, dim));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let pixels = generate_speaker_cone_rgba(fin, q, dim);
    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tex = ctx.load_texture(format!("rechord_spk_cone_v5_{fin}_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

/// Generates raw RGBA pixels (`dim x dim`) for v1.18's smooth matte-black 3D spherical dome dust cap
/// (seamlessly seated in the cone center — ZERO floating center shadow, ZERO album-art screen!).
pub fn generate_speaker_dome_cap_rgba(dim: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; dim * dim * 4];
    let inv = 2.0 / (dim as f32);
    let aa = 2.5 / (dim as f32);
    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r > 1.0 {
                continue;
            }
            let edge_aa = ((1.0 - r) / aa).clamp(0.0, 1.0);
            let nz = (1.0 - (r * r).min(1.0)).sqrt();
            let diff = (-nx * 0.36 - ny * 0.44 + nz * 0.82).clamp(0.0, 1.0);
            let spec = diff.powf(10.0) * 0.085;
            let rim_ao = smoothstep(0.84, 1.0, r) * 0.045;
            let grain = (hash2(px as f32 * 0.7, py as f32 * 0.7) - 0.5) * 0.012;
            let v = (0.042 + diff * 0.082 + spec - rim_ao + grain).clamp(0.018, 0.24);
            let i = (py * dim + px) * 4;
            pixels[i] = (v * 255.0) as u8;
            pixels[i + 1] = ((v * 1.02) * 255.0) as u8;
            pixels[i + 2] = ((v * 1.06) * 255.0) as u8;
            pixels[i + 3] = (edge_aa * 255.0) as u8;
        }
    }
    pixels
}

fn speaker_dome_cap_texture(ctx: &egui::Context, dim: usize) -> TextureHandle {
    let key = egui::Id::new(("rechord-spk-dome-cap-v7", dim));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let pixels = generate_speaker_dome_cap_rgba(dim);
    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tex = ctx.load_texture(format!("rechord_spk_dome_v7_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SpeakerPhotoLayer {
    Surround,
    Cone,
    OuterFrame,
}

pub fn extract_speaker_photo_layer_rgba(src_bytes: &[u8], dim: usize, layer: SpeakerPhotoLayer) -> Option<Vec<u8>> {
    let rgba = image::load_from_memory(src_bytes).ok()?.to_rgba8();
    let resized = image::imageops::resize(&rgba, dim as u32, dim as u32, image::imageops::FilterType::Lanczos3);
    let mut pixels = resized.into_raw();
    let inv = 2.0 / (dim as f32);
    let rim_scale = 1.0 / 0.973_f32;
    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let rn = (nx * nx + ny * ny).sqrt() * rim_scale;
            let i = (py * dim + px) * 4;
            let orig_a = pixels[i + 3] as f32;
            let mask = match layer {
                SpeakerPhotoLayer::Surround => smoothstep(0.60, 0.66, rn) * smoothstep(0.928, 0.898, rn),
                SpeakerPhotoLayer::Cone => smoothstep(0.738, 0.714, rn),
                SpeakerPhotoLayer::OuterFrame => smoothstep(0.884, 0.908, rn),
            };
            pixels[i + 3] = (orig_a * mask).clamp(0.0, 255.0) as u8;
        }
    }
    Some(pixels)
}

pub fn extract_clean_tape_mechanism_rgba(upper_crop_only: bool) -> Option<(Vec<u8>, u32, u32)> {
    let mut rgba = image::load_from_memory(FLANGES_PNG).ok()?.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let sx = w as f32 / 2048.0;
    let sy = h as f32 / 1152.0;
    let (lx, ly, rx, ry) = (575.0 * sx, 562.0 * sy, 1454.0 * sx, 561.0 * sy);
    let (r_cut, r_soft) = (365.0 * sx, 357.0 * sx);
    for y in 0..h {
        let fy = y as f32;
        for x in 0..w {
            let fx = x as f32;
            let d = ((fx - lx).powi(2) + (fy - ly).powi(2))
                .sqrt()
                .min(((fx - rx).powi(2) + (fy - ry).powi(2)).sqrt());
            if d < r_cut {
                let p = rgba.get_pixel_mut(x, y);
                p[3] = (p[3] as f32 * smoothstep(r_soft, r_cut, d)) as u8;
            }
        }
    }
    if upper_crop_only {
        // Tight metal-roller bounding box (`x=796..1342, y=98..348`) trimming off the old horizontal
        // protruding tape tails so the diagonal Share tape strands connect cleanly to the rollers!
        let cx0 = (796.0 * sx).round() as u32;
        let cy0 = (98.0 * sy).round() as u32;
        let cw = (546.0 * sx).round().min((w - cx0) as f32) as u32;
        let ch = (250.0 * sy).round().min((h - cy0) as f32) as u32;
        let cropped = image::imageops::crop_imm(&rgba, cx0, cy0, cw, ch).to_image();
        let rw = 420u32;
        let rh = ((ch as f32 / cw as f32) * rw as f32).round().max(1.0) as u32;
        let resized = image::imageops::resize(&cropped, rw, rh, image::imageops::FilterType::Lanczos3);
        Some((resized.into_raw(), rw, rh))
    } else {
        Some((rgba.into_raw(), w, h))
    }
}

fn clean_tape_mechanism_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let key = egui::Id::new("rechord-clean-tape-mech-v13");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(tex);
    }
    let (raw, w, h) = extract_clean_tape_mechanism_rgba(false)?;
    let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &raw);
    let tex = ctx.load_texture("rechord_clean_tape_mech_v13", ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    Some(tex)
}

fn speaker_photo_layer_texture(ctx: &egui::Context, finish_idx: usize, dim: usize, layer: SpeakerPhotoLayer) -> Option<TextureHandle> {
    let fin = if layer == SpeakerPhotoLayer::Cone { finish_idx % 3 } else { 0 };
    let key = egui::Id::new(("rechord-spk-photo-layer-v13", fin, dim, layer));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return Some(tex);
    }
    let bytes = match fin {
        1 => SPEAKER_WOVEN_PNG,
        2 => SPEAKER_ALU_PNG,
        _ => SPEAKER_PAPER_PNG,
    };
    let pixels = extract_speaker_photo_layer_rgba(bytes, dim, layer)?;
    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &pixels);
    let tag = match layer {
        SpeakerPhotoLayer::Surround => "surr",
        SpeakerPhotoLayer::Cone => "cone",
        SpeakerPhotoLayer::OuterFrame => "frame",
    };
    let tex = ctx.load_texture(format!("rechord_spk_p_{tag}_v13_{fin}_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    Some(tex)
}

pub fn generate_speaker_surround_rgba(dim: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; dim * dim * 4];
    let inv = 2.0 / (dim as f32);
    let aa = 2.4 / (dim as f32);
    let inner = SPEAKER_CONE_FRACTION / SPEAKER_SURROUND_OUTER;
    for py in 0..dim {
        let ny = (py as f32 + 0.5) * inv - 1.0;
        for px in 0..dim {
            let nx = (px as f32 + 0.5) * inv - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            if r > 1.0 || r < inner * 0.86 {
                continue;
            }
            let outer_aa = ((1.0 - r) / aa).clamp(0.0, 1.0);
            let u = ((r - inner * 0.96) / (1.0 - inner * 0.96)).clamp(0.0, 1.0);
            let arch = (u * std::f32::consts::PI).sin();
            let dir_lit = ((-nx * 0.30 - ny * 0.95) * 0.5 + 0.5).clamp(0.0, 1.0);
            let spec_broad = arch.powf(2.2) * (0.022 + 0.19 * dir_lit.powf(2.0));
            let spec_tight = arch.powf(6.5) * (0.012 + 0.28 * dir_lit.powf(3.2));
            let trough_ao = (1.0 - arch) * 0.038;
            let v = (0.018 + spec_broad + spec_tight - trough_ao).clamp(0.008, 0.46);
            let i = (py * dim + px) * 4;
            pixels[i] = (v * 255.0) as u8;
            pixels[i + 1] = ((v * 1.02) * 255.0) as u8;
            pixels[i + 2] = ((v * 1.06) * 255.0) as u8;
            pixels[i + 3] = (outer_aa * 255.0) as u8;
        }
    }
    pixels
}

fn speaker_surround_texture(ctx: &egui::Context, dim: usize) -> TextureHandle {
    let key = egui::Id::new(("rechord-spk-surround-v15", dim));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let ci = ColorImage::from_rgba_unmultiplied([dim, dim], &generate_speaker_surround_rgba(dim));
    let tex = ctx.load_texture(format!("rechord_spk_surr_v9_{dim}"), ci, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

/// Paints a single unified 2.5D multi-layer Speaker Driver (`7944.mp4` + Part 1 Simple references):
/// zero outer shadow bands, stationary 8-screw frame, plump 360° glossy surround flexing with `cone_r`,
/// moving 2.5D cone (`Paper` / `2x2 Twill Woven` / `Brushed aluminum`), zero artificial shiny rings,
/// and lagging center cap (`Album art` glass screen or smooth `Matte dome`).
#[allow(clippy::too_many_arguments)]
fn paint_25d_speaker_driver(
    ui: &mut Ui,
    painter: &egui::Painter,
    center: Pos2,
    base_r: f32,
    fin: usize,
    base_rgb: [u8; 3],
    color_mode: usize,
    _accent: Color32,
    photo: bool,
    push: f32,
    cap_push: f32,
    ripples: &[SpeakerRipple],
    show_album_art_cap: bool,
    thumbs: Option<&[crate::model::Thumb]>,
    px: u32,
    salt: &str,
) {
    let cone_r_rest = base_r * if photo { PHOTO_CONE_FRACTION } else { SPEAKER_CONE_FRACTION };
    let cone_r = cone_r_rest * (1.0 + CONE_TRAVEL * push);
    let surr_outer = base_r * SPEAKER_SURROUND_OUTER;
    let cap_r = base_r * SPEAKER_CAP_FRACTION * (1.0 + (CONE_TRAVEL + SCREEN_TRAVEL) * cap_push);
    let bezel_r = cap_r * SPEAKER_BEZEL_MULT;

    if photo {
        // Exact 3-layer stack mimicking Simple Speaker 1:1 (ZERO shining ring on rubber!):
        let quad_rest = base_r * 2.0 * (1.0 / 0.973);
        painter.circle_filled(center, base_r * 0.992, Color32::from_rgb(12, 13, 17));
        if let Some(psurr) = speaker_photo_layer_texture(ui.ctx(), fin, 512, SpeakerPhotoLayer::Surround) {
            painter.image(psurr.id(), Rect::from_center_size(center, Vec2::splat(quad_rest)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        let p_scale = 1.0 + CONE_TRAVEL * push;
        let cone_tint = if color_mode == 0 {
            Color32::WHITE
        } else {
            Color32::from_rgb(
                ((base_rgb[0] as u16 * 65 + 255 * 35) / 100) as u8,
                ((base_rgb[1] as u16 * 65 + 255 * 35) / 100) as u8,
                ((base_rgb[2] as u16 * 65 + 255 * 35) / 100) as u8,
            )
        };
        if let Some(pcone) = speaker_photo_layer_texture(ui.ctx(), fin, 512, SpeakerPhotoLayer::Cone) {
            painter.image(pcone.id(), Rect::from_center_size(center, Vec2::splat(quad_rest * p_scale)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), cone_tint);
        }
        if push > 0.02 {
            painter.circle_filled(center, cone_r, Color32::from_white_alpha((push * 26.0).clamp(0.0, 32.0) as u8));
        } else if push < -0.02 {
            painter.circle_filled(center, cone_r, Color32::from_black_alpha((-push * 38.0).clamp(0.0, 44.0) as u8));
        }
        if let Some(pframe) = speaker_photo_layer_texture(ui.ctx(), fin, 512, SpeakerPhotoLayer::OuterFrame) {
            painter.image(pframe.id(), Rect::from_center_size(center, Vec2::splat(quad_rest)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else {
        painter.circle_filled(center, base_r * 0.995, Color32::from_rgb(14, 15, 19));
        let surr_tex = speaker_surround_texture(ui.ctx(), 512);
        painter.image(
            surr_tex.id(),
            Rect::from_center_size(center, Vec2::splat(surr_outer * 2.0)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if push.abs() > 0.015 {
            let crest_r = cone_r + (surr_outer - cone_r) * (0.50 - 0.18 * push).clamp(0.24, 0.68);
            let ring_w = ((surr_outer - cone_r) * 0.26).max(2.0);
            let col = if push > 0.0 {
                Color32::from_white_alpha((push * 24.0).clamp(0.0, 28.0) as u8)
            } else {
                Color32::from_black_alpha((-push * 36.0).clamp(0.0, 40.0) as u8)
            };
            painter.circle_stroke(center, crest_r, Stroke::new(ring_w, col));
        }

        let cone_tex = speaker_cone_only_texture(ui.ctx(), fin, base_rgb, 512);
        painter.image(
            cone_tex.id(),
            Rect::from_center_size(center, Vec2::splat(cone_r * 2.0)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if push > 0.02 {
            painter.circle_filled(center, cone_r, Color32::from_white_alpha((push * 26.0).clamp(0.0, 32.0) as u8));
        } else if push < -0.02 {
            painter.circle_filled(center, cone_r, Color32::from_black_alpha((-push * 38.0).clamp(0.0, 44.0) as u8));
        }

        let frame_tex = speaker_frame_texture(ui.ctx(), 512);
        painter.image(
            frame_tex.id(),
            Rect::from_center_size(center, Vec2::splat(base_r * 2.0)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    // 1.18 `SpeakerDriver.kt::drawRipple`: thin white lined sound-wave circles emanating outward
    // from the center cap across the cone on beats (ZERO fixed glowing ring around center!)
    for rip in ripples {
        if rip.age < 0.0 || rip.age >= RIPPLE_DUR_SECS {
            continue;
        }
        let age = (rip.age / RIPPLE_DUR_SECS).clamp(0.0, 1.0);
        let fade = 1.0 - age;
        let rr = bezel_r + (cone_r - bezel_r - 3.0).max(4.0) * age;
        let w_white = (2.5 * (1.0 - age * 0.5)).max(1.1);
        let w_dark = (2.0 * (1.0 - age * 0.5)).max(0.9);
        let a_w = (0.30 * rip.strength * fade * 255.0).clamp(0.0, 255.0) as u8;
        let a_b = (0.18 * rip.strength * fade * 255.0).clamp(0.0, 255.0) as u8;
        if a_w > 2 {
            painter.circle_stroke(center, rr, Stroke::new(w_white, Color32::from_white_alpha(a_w)));
            painter.circle_stroke(center, rr + 2.0, Stroke::new(w_dark, Color32::from_black_alpha(a_b)));
        }
    }

    if show_album_art_cap
        && let Some(th) = thumbs
        && !th.is_empty()
    {
        // Clean 1.18 `drawScreenBezel`: subtle offset drop shadow on cone + dark gunmetal bezel + crisp chrome lip
        let lift = cap_r * (0.05 + 0.06 * cap_push.clamp(-0.6, 1.2));
        painter.circle_filled(center + vec2(lift, lift * 1.2), bezel_r * 1.05, Color32::from_black_alpha(105));
        painter.circle_filled(center, bezel_r, Color32::from_rgb(20, 22, 28));
        painter.circle_stroke(center, bezel_r, Stroke::new((bezel_r * 0.030).max(1.2), Color32::from_white_alpha(64)));
        widgets::paint_disc(
            ui,
            egui::Id::unique(("rechord-spk-cap-art", salt)),
            center,
            cap_r,
            th,
            0.0,
            Color32::WHITE,
            px,
        );
        painter.circle_filled(center - vec2(cap_r * 0.28, cap_r * 0.30), cap_r * 0.42, Color32::from_white_alpha(14));
        painter.circle_stroke(center, cap_r, Stroke::new(1.1, Color32::from_white_alpha(58)));
    } else {
        let cap_tex = speaker_dome_cap_texture(ui.ctx(), 256);
        painter.image(
            cap_tex.id(),
            Rect::from_center_size(center, Vec2::splat(cap_r * 2.0)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        painter.circle_stroke(center, cap_r, Stroke::new(1.2, Color32::from_black_alpha(150)));
    }
}

/// Paints v1.18's recessed inner-bezel 280° progress arc (`130°..410°`, `r = SPEAKER_ARC_FRACTION`)
/// with glowing white seek knob (NO bottom timer pill!). Returns `(dragging_frac, commit_frac)`.
#[allow(clippy::too_many_arguments)]
fn paint_speaker_inner_progress_arc(
    ui: &mut Ui,
    painter: &egui::Painter,
    center: Pos2,
    rim_radius: f32,
    progress_01: f32,
    accent: Color32,
    id_salt: usize,
) -> (Option<f32>, Option<f32>) {
    let r_arc = rim_radius * SPEAKER_ARC_FRACTION;
    let (start_deg, sweep_deg) = (130.0_f32, 280.0_f32);
    let p = progress_01.clamp(0.0, 1.0);
    let end_deg = start_deg + p * sweep_deg;

    let full_pts: Vec<Pos2> = (0..=84)
        .map(|i| {
            let a = (start_deg + sweep_deg * (i as f32 / 84.0)).to_radians();
            pos2(center.x + a.cos() * r_arc, center.y + a.sin() * r_arc)
        })
        .collect();
    let track_w = (rim_radius * 0.012).max(2.2);
    painter.add(Shape::line(full_pts.clone(), Stroke::new(track_w + 2.4, Color32::from_rgba_unmultiplied(8, 10, 14, 120))));
    let unplayed = Color32::from_rgba_unmultiplied(
        ((accent.r() as u16 + 150) / 2).min(255) as u8,
        ((accent.g() as u16 + 150) / 2).min(255) as u8,
        ((accent.b() as u16 + 160) / 2).min(255) as u8,
        62,
    );
    painter.add(Shape::line(full_pts, Stroke::new(track_w, unplayed)));

    if p > 0.004 {
        let steps = ((p * 84.0).ceil() as usize).max(4);
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = (start_deg + (end_deg - start_deg) * (i as f32 / steps as f32)).to_radians();
                pos2(center.x + a.cos() * r_arc, center.y + a.sin() * r_arc)
            })
            .collect();
        painter.add(Shape::line(pts.clone(), Stroke::new(track_w + 2.8, theme::with_alpha(accent, 0.36))));
        painter.add(Shape::line(pts, Stroke::new(track_w, accent)));
    }

    let ka = end_deg.to_radians();
    let knob_c = pos2(center.x + ka.cos() * r_arc, center.y + ka.sin() * r_arc);
    let kr = (rim_radius * 0.032).clamp(4.5, 9.5);
    painter.circle_filled(knob_c, kr + 2.6, theme::with_alpha(accent, 0.55));
    painter.circle_filled(knob_c, kr, Color32::WHITE);

    let hit_rect = Rect::from_center_size(center, Vec2::splat(rim_radius * 2.02));
    let resp = ui.interact(hit_rect, egui::Id::new(("spk-inner-seek", id_salt)), Sense::click_and_drag());
    let ptr_to_frac = |ptr: Pos2| -> Option<f32> {
        let v = ptr - center;
        if (v.length() - r_arc).abs() <= (rim_radius * 0.16).max(24.0) {
            let mut deg = v.y.atan2(v.x).to_degrees();
            if deg < 0.0 {
                deg += 360.0;
            }
            if deg < start_deg - 40.0 {
                deg += 360.0;
            }
            Some(((deg - start_deg) / sweep_deg).clamp(0.0, 1.0))
        } else {
            None
        }
    };
    if let Some(ptr) = resp.interact_pointer_pos() {
        if resp.dragged() && let Some(f) = ptr_to_frac(ptr) {
            return (Some(f), None);
        } else if (resp.drag_stopped() || resp.clicked())
            && let Some(f) = ptr_to_frac(ptr)
        {
            return (None, Some(f));
        }
    }
    (None, None)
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
    let du = ARM_TIP_U - ARM_COLLAR_U;
    let dv = ARM_TIP_V - ARM_COLLAR_V;
    let len = (du * du + dv * dv).sqrt().max(1e-5);
    let sty_u = ARM_TIP_U + (du / len) * STYLUS_CANTILEVER;
    let sty_v = ARM_TIP_V + (dv / len) * STYLUS_CANTILEVER;
    let wx = PIVOT_OFFSET_X + sty_u * cos_t - sty_v * sin_t;
    let wy = PIVOT_OFFSET_Y + sty_u * sin_t + sty_v * cos_t;
    (wx, wy)
}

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

    // Exact approved 1.18 simple tonearm: dark angled plinth, silver gimbal, rectangular counterweight
    // + bright end cap, crisp angular elbow, flat trapezoidal headshell, finger lift, dual hollow screw
    // rings, and crisp white stylus tip.
    let (sin_t, cos_t) = angle_deg.to_radians().sin_cos();
    let to_world = |u: f32, v: f32| pos2(pivot.x + u * cos_t - v * sin_t, pivot.y + u * sin_t + v * cos_t);
    let base_top = pivot + vec2(-0.02 * r, -0.04 * r);
    let base_bot = pivot + vec2(-0.08 * r, 0.16 * r);
    painter.line_segment([base_top, base_bot], Stroke::new(0.22 * r, Color32::from_rgb(28, 29, 34)));
    painter.circle_filled(pivot, 0.145 * r, Color32::from_rgb(218, 222, 228));
    painter.circle_stroke(pivot, 0.145 * r, Stroke::new(1.4, Color32::from_rgb(130, 134, 142)));
    painter.circle_filled(pivot, 0.045 * r, Color32::from_rgb(48, 50, 56));
    painter.line_segment([to_world(-0.05 * r, 0.0), to_world(-0.19 * r, 0.0)], Stroke::new(0.085 * r, Color32::from_rgb(188, 192, 200)));
    painter.line_segment([to_world(-0.15 * r, 0.0), to_world(-0.19 * r, 0.0)], Stroke::new(0.095 * r, Color32::from_rgb(235, 238, 242)));

    let elbow = to_world(ARM_ELBOW_U * r, 0.0);
    let collar = to_world(ARM_COLLAR_U * r, ARM_COLLAR_V * r);
    let tip = to_world(ARM_TIP_U * r, ARM_TIP_V * r);
    let sh = vec2(3.0, 5.0);
    let tube_w = (0.034 * r).max(2.6);
    painter.line_segment([pivot + sh, elbow + sh], Stroke::new(tube_w, Color32::from_black_alpha(95)));
    painter.line_segment([elbow + sh, collar + sh], Stroke::new(tube_w * 0.94, Color32::from_black_alpha(95)));
    painter.line_segment([pivot, elbow], Stroke::new(tube_w, Color32::from_rgb(214, 218, 225)));
    painter.line_segment([elbow, collar], Stroke::new(tube_w * 0.94, Color32::from_rgb(214, 218, 225)));
    painter.line_segment([to_world(0.08 * r, -0.008 * r), to_world(1.04 * r, -0.008 * r)], Stroke::new((tube_w * 0.30).max(1.0), Color32::from_rgb(248, 250, 255)));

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
        let sc = screw_mid + hs_perp * (hw * 0.38 * sign);
        painter.circle_stroke(sc, (0.015 * r).max(1.6), Stroke::new((0.006 * r).max(1.0), Color32::from_rgb(225, 228, 236)));
    }
    painter.circle_filled(tip + hs_dir * (STYLUS_CANTILEVER * r), (0.016 * r).max(1.5), Color32::from_rgb(235, 238, 244));
}

#[allow(clippy::too_many_arguments)]
fn paint_reel_flange(
    ui: &Ui,
    painter: &egui::Painter,
    center: Pos2,
    spool_r: f32,
    spin: f32,
    finish_idx: usize,
    base_rgb: [u8; 3],
    full_art: bool,
    brown_tape: bool,
    wound_01: f32,
    thumbs: Option<&[crate::model::Thumb]>,
    px: u32,
    salt: &str,
) {
    let tape_col = if brown_tape {
        Color32::from_rgb(96, 56, 34)
    } else {
        Color32::from_rgb(20, 21, 26)
    };
    painter.circle_filled(center, spool_r * 1.03, Color32::from_rgb(48, 52, 60));
    painter.circle_stroke(center, spool_r * 1.03, Stroke::new(1.5, Color32::from_white_alpha(65)));
    painter.circle_filled(center, spool_r, Color32::from_rgb(13, 14, 18));

    let flange_tex = vinyl_finish_texture(ui.ctx(), finish_idx, base_rgb, 256, true);
    paint_rotated_quad(painter, flange_tex.id(), center, spool_r, spin, Color32::WHITE);

    if full_art
        && let Some(th) = thumbs
        && !th.is_empty()
    {
        widgets::paint_disc(
            ui,
            egui::Id::unique(("rechord-tape-art-disc", salt)),
            center,
            spool_r * 0.972,
            th,
            spin,
            Color32::WHITE,
            px,
        );
        for i in 1..6 {
            painter.circle_stroke(center, spool_r * (0.28 + i as f32 * 0.12), Stroke::new(0.8, Color32::from_white_alpha(22)));
        }
    }

    if !full_art {
        let core_r = spool_r * 0.455;
        let rim_inner_r = spool_r * 0.935;
        let tape_r = spool_r * (0.455 + (0.905 - 0.455) * wound_01.clamp(0.0, 1.0));
        let gap_half = 0.46f32;
        for k in 0..3 {
            let gc = spin + k as f32 * (TAU / 3.0) + std::f32::consts::FRAC_PI_3;
            let steps = 10;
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

    painter.circle_stroke(center, spool_r, Stroke::new(1.6, Color32::from_white_alpha(95)));
    painter.circle_filled(center, spool_r * 0.145, Color32::from_rgb(192, 198, 210));
    painter.circle_stroke(center, spool_r * 0.145, Stroke::new(1.1, Color32::from_rgb(50, 54, 62)));
    painter.circle_filled(center, spool_r * 0.082, Color32::from_rgb(18, 20, 24));
    for k in 0..3 {
        let a = spin + k as f32 * (TAU / 3.0);
        let p0 = center + vec2(a.cos(), a.sin()) * (spool_r * 0.045);
        let p1 = center + vec2(a.cos(), a.sin()) * (spool_r * 0.14);
        painter.line_segment([p0, p1], Stroke::new((spool_r * 0.032).max(1.6), Color32::from_rgb(16, 18, 22)));
    }
}

/// Paints the active custom Now Playing face (`Vinyl`, `TapeReel`, `Speaker`) strictly inside `stage`
/// with full tactile drag-to-seek on Vinyl tonearm/grooves, Tape Reel spools, and Speaker seek arc!
#[allow(clippy::too_many_arguments)]
pub fn paint_now_playing_face(
    app: &mut App,
    ui: &mut Ui,
    stage: Rect,
    track: &Track,
    is_playing: bool,
    progress_01: f32,
    px: u32,
) -> FaceSeekOutcome {
    let face = app.rechord.active_face;
    if face == PlaybackFace::Poster {
        app.rechord.speaker_listening = None;
        return FaceSeekOutcome::default();
    }

    let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
    let reduce = app.reduce_motion;
    let tape_dragging_id = egui::Id::new("rechord-tape-drag-state");
    let vinyl_dragging_id = egui::Id::new("rechord-vinyl-drag-active");
    let vinyl_is_dragged = ui.ctx().data(|d| d.get_temp::<bool>(vinyl_dragging_id)).unwrap_or(false);
    let tape_is_dragged = ui.ctx().data(|d| d.get_temp::<Option<(f32, f32, f32)>>(tape_dragging_id)).flatten().is_some();

    if is_playing && !reduce && !tape_is_dragged {
        app.rechord.reel_angle += dt as f64 * (6.0 / 60.0) * std::f64::consts::TAU;
        ui.ctx().request_repaint();
    }

    if !vinyl_is_dragged {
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
    }

    let angle = app.rechord.reel_angle.rem_euclid(std::f64::consts::TAU) as f32;
    let photo = app.rechord.face_config.enabled;
    let accent = app.accent_color();
    let p = ui.painter().clone();
    let mut outcome = FaceSeekOutcome { drawn: true, dragging_frac: None, commit_frac: None };

    match face {
        PlaybackFace::Poster => return FaceSeekOutcome::default(),
        PlaybackFace::Vinyl => {
            app.rechord.speaker_listening = None;
            let radius = (stage.width() * 0.41).min(stage.height() * 0.46).max(76.0);
            let center = pos2(stage.center().x - radius * 0.14, stage.center().y);

            // Interactive Tonearm & Groove Drag-to-Seek!
            let interact_rect = Rect::from_min_max(
                pos2(center.x - radius * 1.05, center.y - radius * 1.08),
                pos2(center.x + radius * 1.25, center.y + radius * 1.05),
            );
            let vresp = ui.interact(interact_rect, egui::Id::new("rechord-vinyl-seek"), Sense::click_and_drag());
            let pivot = pos2(center.x + PIVOT_OFFSET_X * radius, center.y + PIVOT_OFFSET_Y * radius);
            let ptr_to_vinyl_frac = |ptr: Pos2| -> Option<f32> {
                let d_disc = (ptr - center).length();
                let v_piv = ptr - pivot;
                let deg = v_piv.y.atan2(v_piv.x).to_degrees();
                let near_arm = v_piv.length() > radius * 0.25 && v_piv.length() < radius * 1.70 && (72.0..=132.0).contains(&deg);
                if near_arm {
                    Some(((deg - TONEARM_OUTER_DEG) / (TONEARM_INNER_DEG - TONEARM_OUTER_DEG)).clamp(0.0, 1.0))
                } else if d_disc >= radius * 0.34 && d_disc <= radius * 1.02 {
                    Some((1.0 - (d_disc - radius * 0.37) / (radius * 0.60)).clamp(0.0, 1.0))
                } else {
                    None
                }
            };
            if vresp.hovered()
                && let Some(hp) = ui.ctx().pointer_hover_pos()
                && ptr_to_vinyl_frac(hp).is_some()
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if vresp.dragged()
                && let Some(ptr) = vresp.interact_pointer_pos()
                && let Some(frac) = ptr_to_vinyl_frac(ptr)
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().data_mut(|d| d.insert_temp(vinyl_dragging_id, true));
                app.rechord.vinyl_tonearm_deg = TONEARM_OUTER_DEG + (TONEARM_INNER_DEG - TONEARM_OUTER_DEG) * frac;
                outcome.dragging_frac = Some(frac);
            } else if vresp.drag_stopped() || vresp.clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(vinyl_dragging_id, false));
                if let Some(ptr) = vresp.interact_pointer_pos()
                    && let Some(frac) = ptr_to_vinyl_frac(ptr)
                {
                    app.rechord.vinyl_tonearm_deg = TONEARM_OUTER_DEG + (TONEARM_INNER_DEG - TONEARM_OUTER_DEG) * frac;
                    outcome.commit_frac = Some(frac);
                }
            } else if !vresp.is_pointer_button_down_on() {
                ui.ctx().data_mut(|d| d.insert_temp(vinyl_dragging_id, false));
            }

            p.circle_filled(center + vec2(4.0, 10.0), radius * 1.01, Color32::from_black_alpha(105));
            let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
            let fin = app.rechord.face_config.vinyl_finish_index % 16;
            let disc_tex = vinyl_finish_texture(ui.ctx(), fin, base_rgb, 512, false);
            paint_rotated_quad(&p, disc_tex.id(), center, radius, angle, Color32::WHITE);

            // Picture Disc (#12) covers the WHOLE vinyl record (98.5% edge-to-edge)!
            let label_r = if fin == 12 { radius * 0.985 } else { radius * 0.365 };
            // Crisp matte paper record-label backing (visible cleanly on DFF/no-cover tracks with ZERO cross-gloss!)
            if fin != 12 {
                let lbl_fill = Color32::from_rgb(
                    ((base_rgb[0] as u16 * 30 + 26 * 70) / 100) as u8,
                    ((base_rgb[1] as u16 * 30 + 28 * 70) / 100) as u8,
                    ((base_rgb[2] as u16 * 30 + 34 * 70) / 100) as u8,
                );
                p.circle_filled(center, label_r, lbl_fill);
                p.circle_stroke(center, label_r * 0.88, Stroke::new(1.0, Color32::from_white_alpha(28)));
                p.circle_stroke(center, label_r * 0.56, Stroke::new(0.9, theme::with_alpha(accent, 0.38)));
                // Subtle rotating studio mark so spin is visible even without album art
                let m0 = center + vec2(angle.cos(), angle.sin()) * (label_r * 0.24);
                let m1 = center + vec2(angle.cos(), angle.sin()) * (label_r * 0.46);
                p.line_segment([m0, m1], Stroke::new(1.6, Color32::from_white_alpha(48)));
            }
            if !track.thumbs.is_empty() {
                widgets::paint_disc(ui, egui::Id::unique("rechord-vinyl-lbl"), center, label_r, &track.thumbs, angle, Color32::WHITE, px);
            }
            // Crisp anti-aliased vector label boundary ring
            p.circle_stroke(center, label_r, Stroke::new(1.5, Color32::from_black_alpha(150)));
            p.circle_stroke(center, label_r + 1.2, Stroke::new(0.9, Color32::from_white_alpha(42)));
            if fin == 12 {
                for i in 1..7 {
                    p.circle_stroke(center, radius * (0.38 + i as f32 * 0.085), Stroke::new(0.8, Color32::from_white_alpha(26)));
                }
            }
            p.circle_filled(center, radius * 0.042, Color32::from_rgb(12, 13, 16));
            p.circle_stroke(center, radius * 0.042, Stroke::new(1.2, Color32::from_white_alpha(95)));
            paint_tonearm(&p, ui.ctx(), center, radius, app.rechord.vinyl_tonearm_deg, photo);
        }
        PlaybackFace::TapeReel => {
            app.rechord.speaker_listening = None;
            let base_rgb = resolve_vinyl_base_rgb(app.rechord.vinyl_color_mode, accent, app.rechord.vinyl_custom_rgb);
            let fin = app.rechord.face_config.vinyl_finish_index % 16;
            let full_art = app.rechord.cassette_full_art;
            let brown = app.rechord.cassette_brown_tape;
            let left_w = 1.0 - progress_01.clamp(0.0, 1.0);
            let right_w = progress_01.clamp(0.0, 1.0);

            let (spool_a, spool_b, hit_r, photo_rect) = if photo {
                let aspect = 2048.0_f32 / 1152.0_f32;
                let w = stage.width().min(stage.height() * aspect);
                let h = w / aspect;
                let img_rect = Rect::from_center_size(stage.center(), vec2(w, h));
                let sr = (356.0 / 2048.0) * w;
                let lc = pos2(img_rect.left() + (575.0 / 2048.0) * w, img_rect.top() + (562.0 / 1152.0) * h);
                let rc = pos2(img_rect.left() + (1454.0 / 2048.0) * w, img_rect.top() + (561.0 / 1152.0) * h);
                (lc, rc, sr, Some(img_rect))
            } else {
                let rr = ((stage.height() - 16.0) / 3.58).min((stage.width() - 16.0) / 3.74).max(52.0);
                let mid = stage.center();
                (mid + vec2(-0.82 * rr, 0.72 * rr), mid + vec2(0.82 * rr, -0.72 * rr), rr, None)
            };

            // Interactive Spin-to-Seek on BOTH rotating tape reels!
            for (sidx, sc) in [spool_a, spool_b].into_iter().enumerate() {
                let sr = Rect::from_center_size(sc, Vec2::splat(hit_r * 2.04));
                let resp = ui.interact(sr, egui::Id::new(("rechord-tape-spool-seek", sidx)), Sense::click_and_drag());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if resp.drag_started()
                    && let Some(ptr) = resp.interact_pointer_pos()
                {
                    let a0 = (ptr.y - sc.y).atan2(ptr.x - sc.x);
                    ui.ctx().data_mut(|d| d.insert_temp(tape_dragging_id, Some((a0, progress_01, 0.0f32))));
                }
                if resp.dragged()
                    && let Some(ptr) = resp.interact_pointer_pos()
                    && let Some((prev_a, start_p, mut accum)) = ui.ctx().data(|d| d.get_temp::<Option<(f32, f32, f32)>>(tape_dragging_id)).flatten()
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    let cur_a = (ptr.y - sc.y).atan2(ptr.x - sc.x);
                    let mut da = cur_a - prev_a;
                    if da > std::f32::consts::PI { da -= TAU; }
                    if da < -std::f32::consts::PI { da += TAU; }
                    accum += da;
                    app.rechord.reel_angle += da as f64 / 2.2;
                    let next_frac = (start_p + (accum / TAU) * 0.22).clamp(0.0, 1.0);
                    ui.ctx().data_mut(|d| d.insert_temp(tape_dragging_id, Some((cur_a, start_p, accum))));
                    outcome.dragging_frac = Some(next_frac);
                } else if resp.drag_stopped() {
                    if let Some((_, start_p, accum)) = ui.ctx().data(|d| d.get_temp::<Option<(f32, f32, f32)>>(tape_dragging_id)).flatten() {
                        let final_frac = (start_p + (accum / TAU) * 0.22).clamp(0.0, 1.0);
                        outcome.commit_frac = Some(final_frac);
                    }
                    ui.ctx().data_mut(|d| d.insert_temp::<Option<(f32, f32, f32)>>(tape_dragging_id, None));
                }
            }
            let reel_spin = (app.rechord.reel_angle * 2.2).rem_euclid(std::f64::consts::TAU) as f32;
            let roller_spin = (app.rechord.reel_angle * 3.0).rem_euclid(std::f64::consts::TAU) as f32;

            if let Some(img_rect) = photo_rect {
                if let Some(tex) = clean_tape_mechanism_texture(ui.ctx()) {
                    p.image(tex.id(), img_rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                }
                paint_reel_flange(ui, &p, spool_a, hit_r, reel_spin, fin, base_rgb, full_art, brown, left_w, Some(&track.thumbs), px, "L");
                paint_reel_flange(ui, &p, spool_b, hit_r, reel_spin, fin, base_rgb, full_art, brown, right_w, Some(&track.thumbs), px, "R");
            } else {
                let reel_r = hit_r;
                let mid = stage.center();
                let supply_c = spool_a;
                let takeup_c = spool_b;
                let r1 = mid + vec2(-1.56 * reel_r, -0.26 * reel_r);
                let r2 = mid + vec2(-0.86 * reel_r, -0.54 * reel_r);
                let r3 = mid + vec2(-0.44 * reel_r, -1.48 * reel_r);
                let roller_r = (reel_r * 0.112).max(8.0);
                let tape_w = (reel_r * 0.022).clamp(2.2, 4.0);
                let tape_main = if brown { Color32::from_rgb(122, 82, 52) } else { Color32::from_rgb(18, 20, 25) };
                let tape_hl = if brown { Color32::from_rgba_unmultiplied(212, 170, 126, 175) } else { Color32::from_rgba_unmultiplied(178, 190, 208, 100) };

                let r_tape = roller_r + tape_w * 0.5;
                let p_sup = supply_c + vec2(-reel_r * 0.86, -reel_r * 0.14);
                let p_r1_in = r1 + vec2(-r_tape, 0.0);
                let p_r1_out = r1 + vec2(0.0, -r_tape);
                let p_r2_in = r2 + vec2(0.0, r_tape);
                let p_r2_out = r2 + vec2(r_tape * 0.88, -r_tape * 0.45);
                let p_r3_in = r3 + vec2(-r_tape * 0.88, r_tape * 0.45);
                let p_r3_out = r3 + vec2(0.0, -r_tape);
                let p_tak = takeup_c + vec2(-reel_r * 0.25, -reel_r * 0.84);
                let tape_pts = vec![p_sup, p_r1_in, p_r1_out, p_r2_in, p_r2_out, p_r3_in, p_r3_out, p_tak];
                p.add(Shape::line(tape_pts.iter().map(|pt| *pt + vec2(1.5, 2.5)).collect(), Stroke::new(tape_w + 1.5, Color32::from_black_alpha(110))));
                p.add(Shape::line(tape_pts.clone(), Stroke::new(tape_w, tape_main)));
                p.add(Shape::line(tape_pts, Stroke::new(0.9, tape_hl)));

                let run_dir = (p_r3_in - p_r2_out).normalized();
                let right_perp = vec2(-run_dir.y, run_dir.x);
                let poly = |center: Pos2, half_along: f32, r_min: f32, r_max: f32| -> Vec<Pos2> {
                    vec![
                        center - run_dir * half_along + right_perp * r_min,
                        center + run_dir * half_along + right_perp * r_min,
                        center + run_dir * half_along + right_perp * r_max,
                        center - run_dir * half_along + right_perp * r_max,
                    ]
                };
                let head_anchor = p_r2_out + (p_r3_in - p_r2_out) * 0.44;
                let hw = reel_r * 0.145;
                p.add(Shape::convex_polygon(poly(head_anchor, hw, -reel_r * 0.19, -tape_w * 0.5), Color32::from_rgb(132, 138, 150), Stroke::new(1.0, Color32::from_rgb(184, 192, 206))));
                for sd in [-0.075 * reel_r, 0.075 * reel_r] {
                    let sc = head_anchor + run_dir * sd - right_perp * (reel_r * 0.125);
                    p.circle_filled(sc, 2.1, Color32::from_rgb(28, 32, 38));
                    p.circle_stroke(sc, 2.1, Stroke::new(0.7, Color32::from_gray(205)));
                }
                p.add(Shape::convex_polygon(poly(head_anchor, hw * 0.96, tape_w * 0.4, reel_r * 0.115), Color32::from_rgb(24, 26, 32), Stroke::new(1.0, Color32::from_rgb(176, 184, 196))));
                p.add(Shape::convex_polygon(poly(head_anchor, hw * 0.68, -tape_w * 0.15, reel_r * 0.072), Color32::from_rgb(220, 186, 128), Stroke::new(0.9, Color32::from_rgb(150, 118, 70))));
                let led_anchor = p_r2_out + (p_r3_in - p_r2_out) * 0.80;
                p.add(Shape::convex_polygon(poly(led_anchor, reel_r * 0.062, -reel_r * 0.125, reel_r * 0.090), Color32::from_rgb(22, 24, 30), Stroke::new(1.0, Color32::from_rgb(176, 184, 198))));
                let g_led = led_anchor - right_perp * (reel_r * 0.055);
                let r_led = led_anchor + right_perp * (reel_r * 0.038);
                p.circle_filled(g_led, (reel_r * 0.032).max(2.6), if is_playing { Color32::from_rgb(46, 232, 118) } else { Color32::from_rgb(36, 92, 58) });
                p.circle_filled(r_led, (reel_r * 0.028).max(2.3), if is_playing { Color32::from_rgb(122, 36, 40) } else { Color32::from_rgb(235, 68, 68) });

                for rc in [r1, r2, r3] {
                    p.circle_filled(rc, roller_r, Color32::from_rgb(206, 212, 224));
                    p.circle_stroke(rc, roller_r, Stroke::new(1.3, Color32::from_rgb(56, 60, 70)));
                    p.circle_filled(rc, roller_r * 0.28, Color32::from_rgb(24, 26, 32));
                    for pk in 0..3 {
                        let pa = roller_spin + pk as f32 * (TAU / 3.0);
                        let pp = rc + vec2(pa.cos(), pa.sin()) * (roller_r * 0.58);
                        p.circle_filled(pp, (roller_r * 0.14).max(1.3), Color32::from_rgb(36, 40, 48));
                    }
                }
                for rc in [supply_c, takeup_c] {
                    p.circle_filled(rc + vec2(4.0, 7.0), reel_r * 1.03, Color32::from_black_alpha(95));
                }
                paint_reel_flange(ui, &p, supply_c, reel_r, reel_spin, fin, base_rgb, full_art, brown, left_w, Some(&track.thumbs), px, "L");
                paint_reel_flange(ui, &p, takeup_c, reel_r, reel_spin, fin, base_rgb, full_art, brown, right_w, Some(&track.thumbs), px, "R");
            }
        }
        PlaybackFace::Speaker => {
            let active_motion = is_playing && app.rechord.speaker_move_with_music && !reduce;
            if active_motion {
                if app.rechord.speaker_listening.is_none() {
                    app.rechord.speaker_listening = Some(app.audio.status.spectrum.listen());
                }
                let left = app.audio.status.spectrum.left();
                let right = app.audio.status.spectrum.right();
                let bass_l = left.iter().take(8).copied().fold(0.0f32, f32::max);
                let bass_r = right.iter().take(8).copied().fold(0.0f32, f32::max);
                let raw_bass = ((bass_l + bass_r) * 0.5).clamp(0.0, 1.0);
                app.rechord.speaker_phys.step_active(raw_bass, dt);
                ui.ctx().request_repaint();
            } else {
                app.rechord.speaker_listening = None;
                app.rechord.speaker_phys.step_idle(dt);
                if app.rechord.speaker_phys.cone_pos.abs() > 0.002
                    || app.rechord.speaker_phys.cap_pos.abs() > 0.002
                    || app.rechord.speaker_phys.has_live_ripples()
                {
                    ui.ctx().request_repaint();
                }
            }

            let fin = app.rechord.face_config.speaker_cone_finish_index % 3;
            let base_rgb = resolve_speaker_base_rgb(app.rechord.speaker_color_mode, fin, accent, app.rechord.speaker_custom_rgb);
            let dual = app.rechord.speaker_dual_output;
            let zoom_scale = if app.rechord.speaker_whole_view { 0.46 } else { 0.52 };
            let count = if dual { 2 } else { 1 };
            let push = app.rechord.speaker_phys.cone_pos_vis;
            let cap_push = app.rechord.speaker_phys.cap_pos_vis;
            let ripples = app.rechord.speaker_phys.ripples;
            let color_mode = app.rechord.speaker_color_mode;
            let album_cap = app.rechord.speaker_center_album_art;

            for i in 0..count {
                let (center, base_r) = if count == 2 {
                    let r = (stage.width() * 0.23).min(stage.height() * 0.45).max(68.0);
                    let sep = r * 1.10;
                    let cx = stage.center().x + if i == 0 { -sep } else { sep };
                    (pos2(cx, stage.center().y), r)
                } else {
                    let r = stage.width().min(stage.height()) * zoom_scale;
                    (stage.center(), r.max(84.0))
                };

                paint_25d_speaker_driver(
                    ui,
                    &p,
                    center,
                    base_r,
                    fin,
                    base_rgb,
                    color_mode,
                    accent,
                    photo,
                    push,
                    cap_push,
                    &ripples,
                    album_cap,
                    Some(&track.thumbs),
                    px,
                    if i == 0 { "L" } else { "R" },
                );

                let (drag_f, commit_f) = paint_speaker_inner_progress_arc(
                    ui,
                    &p,
                    center,
                    base_r,
                    progress_01,
                    accent,
                    i,
                );
                if drag_f.is_some() {
                    outcome.dragging_frac = drag_f;
                }
                if commit_f.is_some() {
                    outcome.commit_frac = commit_f;
                }
            }
        }
    }
    outcome
}

/// Renders v1.18's exact 8-button vertical circular glass side rail with pixel-centered geometric
/// vector icons, proportionally scaled via `ui_scale` (`0.88..1.75`) for crisp 1080p/1440p/4K parity!
#[allow(clippy::too_many_arguments)]
pub fn paint_now_playing_side_rail(
    app: &mut App,
    ui: &mut Ui,
    rail_center_x: f32,
    stage_center_y: f32,
    heard: &Track,
    is_playing: bool,
    ui_scale: f32,
) -> Rect {
    let s = ui_scale.clamp(0.88, 1.75);
    let accent = app.accent_color();
    let liked = app.song_is_liked(&heard.id);
    let btn_d = (42.0 * s).round();
    let gap = (10.0 * s).round();
    // Clean 7-button vertical glass side rail:
    // Player Face (Click: choose · Right-click: customize) > Favorite > Previous > Play > Next > PEQ > Share
    let count = 7usize;
    let total_h = count as f32 * btn_d + (count - 1) as f32 * gap;
    let top_y = stage_center_y - total_h * 0.5 + btn_d * 0.5;
    let rail_bounds = Rect::from_center_size(pos2(rail_center_x, stage_center_y), vec2(btn_d + 16.0 * s, total_h + 16.0 * s));

    let items: [(&str, VecIcon, &str, bool, bool); 7] = [
        ("rail-face", VecIcon::LayoutSwitch, "Player Face (Click: choose · Right-click: customize)", app.rechord.active_face != PlaybackFace::Poster, false),
        ("rail-like", if liked { VecIcon::HeartFilled } else { VecIcon::HeartOutline }, if liked { "Remove from favourites" } else { "Add to favourites" }, liked, false),
        ("rail-prev", VecIcon::PrevTrack, "Previous track", false, false),
        ("rail-play", if is_playing { VecIcon::Pause } else { VecIcon::Play }, if is_playing { "Pause" } else { "Play" }, true, true),
        ("rail-next", VecIcon::NextTrack, "Next track", false, false),
        ("rail-eq", VecIcon::SlidersEq, "Open Equalizer (Settings › Playback)", false, false),
        ("rail-share", VecIcon::ShareArrow, "Share 15s Story Clip (Current Face)", app.rechord.show_share_clip_modal, false),
    ];

    for (idx, (id_key, icon_kind, tip, active, primary)) in items.into_iter().enumerate() {
        let cy = top_y + idx as f32 * (btn_d + gap);
        let diam = if primary { btn_d + (5.0 * s).round() } else { btn_d };
        let rect = Rect::from_center_size(pos2(rail_center_x, cy), Vec2::splat(diam));
        let resp = ui
            .interact(rect, egui::Id::new(("np-side-rail", id_key)), Sense::click())
            .on_hover_text(tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.14);
        let fill = if primary {
            theme::lerp_color(theme::glass(0.20), theme::with_alpha(accent, 0.38), 0.55 + 0.35 * h)
        } else if active {
            theme::with_alpha(accent, 0.24 + 0.12 * h)
        } else {
            theme::glass(0.11 + 0.09 * h)
        };
        let stroke = if primary || active {
            Stroke::new(1.15, theme::with_alpha(accent, 0.72))
        } else {
            Stroke::new(1.0, Color32::from_white_alpha(44))
        };
        ui.painter().circle_filled(rect.center(), diam * 0.5, fill);
        ui.painter().circle_stroke(rect.center(), diam * 0.5, stroke);

        let fg = if primary || active {
            theme::lerp_color(accent, Color32::WHITE, if primary { 0.32 } else { 0.12 })
        } else {
            theme::lerp_color(theme::with_alpha(accent, 0.88), Color32::WHITE, h * 0.45)
        };
        let icon_r = if primary { 12.5 * s } else { 11.0 * s };
        draw_vec_icon(ui.painter(), icon_kind, rect.center(), icon_r, fg);

        let right_clicked = resp.clicked_by(egui::PointerButton::Secondary) || resp.secondary_clicked();
        match idx {
            0 => {
                if right_clicked {
                    egui::Popup::close_all(ui.ctx());
                    open_appearance_for_active_face(app);
                }
                if !app.rechord.show_customize_modal {
                    glass::popup(egui::Popup::menu(&resp), |ui| {
                        ui.set_width(164.0);
                        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                        ui.add_space(4.0);
                        for (face, label) in [
                            (PlaybackFace::Vinyl, "Vinyl"),
                            (PlaybackFace::Poster, "Poster"),
                            (PlaybackFace::TapeReel, "Tape Deck"),
                            (PlaybackFace::Speaker, "Speaker"),
                        ] {
                        let sel = app.rechord.active_face == face;
                        let (row_r, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                        let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let rh = theme::anim_bool(ui.ctx(), row_resp.id.with("h"), row_resp.hovered(), 0.12);
                        if sel {
                            ui.painter().rect_filled(row_r, CornerRadius::same(8), theme::with_alpha(accent, 0.22));
                            ui.painter().rect_stroke(row_r, CornerRadius::same(8), Stroke::new(1.1, theme::with_alpha(accent, 0.85)), StrokeKind::Inside);
                        } else if rh > 0.01 {
                            ui.painter().rect_filled(row_r, CornerRadius::same(8), theme::glass(0.10 * rh));
                        }
                        let txt_col = if sel {
                            theme::lerp_color(accent, Color32::WHITE, 0.22)
                        } else {
                            Color32::from_white_alpha(235)
                        };
                        ui.painter().text(pos2(row_r.left() + 12.0, row_r.center().y), Align2::LEFT_CENTER, label, theme::semibold(13.5), txt_col);
                        if sel {
                            ui.painter().circle_filled(pos2(row_r.right() - 14.0, row_r.center().y), 4.0, accent);
                        }
                            if row_resp.clicked() {
                                app.rechord.active_face = face;
                                ui.close();
                            }
                        }
                        ui.add_space(4.0);
                    });
                }
            }
            1 if resp.clicked() => app.actions.push(Action::Like(heard.clone(), !liked)),
            2 if resp.clicked() => app.prev(),
            3 if resp.clicked() => app.toggle(),
            4 if resp.clicked() => app.next(),
            5 if resp.clicked() => {
                app.np_open = false;
                app.settings_open = true;
                pages::settings_open(app, pages::SettingsTab::Playback);
            }
            6 if resp.clicked() => {
                egui::Popup::close_all(ui.ctx());
                app.rechord.show_share_clip_modal = true;
            }
            _ => {}
        }
    }
    rail_bounds
}

pub fn open_appearance_for_active_face(app: &mut App) {
    app.rechord.customize_tab = match app.rechord.active_face {
        PlaybackFace::TapeReel => PlaybackFace::TapeReel,
        PlaybackFace::Speaker => PlaybackFace::Speaker,
        _ => PlaybackFace::Vinyl,
    };
    app.rechord.show_customize_modal = true;
}

/// Single-layer `Order::Foreground` Appearance modal (never grayed out by a competing scrim!).
pub fn show_appearance_modal(app: &mut App, ctx: &egui::Context) {
    if !app.rechord.show_customize_modal {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.rechord.show_customize_modal = false;
        return;
    }

    let tab = app.rechord.customize_tab;
    let title = match tab {
        PlaybackFace::TapeReel => "Tape Deck appearance",
        PlaybackFace::Speaker => "Speaker appearance",
        _ => "Vinyl appearance",
    };
    let accent = app.accent_color();
    let photo = app.rechord.face_config.enabled;

    let area_id = egui::Id::new("rechord_appearance_unified");
    let any_popup_open = egui::Popup::is_any_open(ctx);
    // Never call `move_to_top` while a child popup (like the Custom Color picker wheel!) is open,
    // or the modal steals top Foreground z-order and hides the color wheel behind itself!
    if !any_popup_open {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
    }

    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::ZERO)
        .constrain(false)
        .show(ctx, |ui| {
            let screen = ctx.viewport_rect();
            let card_w = 486.0_f32.min(screen.width() - 32.0);
            let card_h = 680.0_f32.min(screen.height() - 32.0);
            let card_rect = Rect::from_center_size(screen.center(), vec2(card_w, card_h));

            let scrim_resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(155));
            if !any_popup_open
                && scrim_resp.clicked()
                && scrim_resp.interact_pointer_pos().is_none_or(|p| !card_rect.contains(p))
            {
                app.rechord.show_customize_modal = false;
                return;
            }

            ui.painter().rect_filled(card_rect, CornerRadius::same(18), Color32::from_rgba_unmultiplied(22, 25, 34, 250));
            ui.painter().rect_stroke(card_rect, CornerRadius::same(18), Stroke::new(1.0, Color32::from_white_alpha(44)), StrokeKind::Inside);

            let inner = card_rect.shrink(18.0);
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            cui.set_clip_rect(inner);

            cui.horizontal(|ui| {
                ui.label(RichText::new(title).font(theme::semibold(21.0)).color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::pill(ui, "Done", None, false).clicked() {
                        app.rechord.show_customize_modal = false;
                    }
                });
            });
            cui.add_space(8.0);

            cui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (f, lbl) in [
                    (PlaybackFace::Vinyl, "Vinyl"),
                    (PlaybackFace::TapeReel, "Tape Deck"),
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
            cui.add_space(10.0);

            match app.rechord.customize_tab {
                PlaybackFace::TapeReel => show_tape_appearance_body(app, &mut cui, accent, photo),
                PlaybackFace::Speaker => show_speaker_appearance_body(app, &mut cui, accent, photo),
                _ => show_vinyl_appearance_body(app, &mut cui, accent, photo),
            }
        });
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

    let (prev_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 184.0), Sense::hover());
    ui.painter().rect_filled(prev_r, CornerRadius::same(14), Color32::from_rgb(20, 23, 30));
    ui.painter().rect_stroke(prev_r, CornerRadius::same(14), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    let disc_r = 62.0;
    let disc_c = pos2(prev_r.center().x - 16.0, prev_r.center().y - 8.0);
    let prev_spin = app.rechord.reel_angle.rem_euclid(std::f64::consts::TAU) as f32;
    let tex = vinyl_finish_texture(ui.ctx(), fin, base_rgb, 220, false);
    paint_rotated_quad(ui.painter(), tex.id(), disc_c, disc_r, prev_spin, Color32::WHITE);
    let lbl_r = if fin == 12 { disc_r * 0.985 } else { disc_r * 0.365 };
    if let Some(th) = app.current().map(|t| t.thumbs.clone())
        && !th.is_empty()
    {
        widgets::paint_disc(ui, egui::Id::unique("rechord-vinyl-prev-lbl"), disc_c, lbl_r, &th, prev_spin, Color32::WHITE, 160);
    }
    ui.painter().circle_stroke(disc_c, lbl_r, Stroke::new(1.0, Color32::from_black_alpha(120)));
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
    let cur_thumbs = app.current().map(|t| t.thumbs.clone());

    let (prev_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 176.0), Sense::hover());
    ui.painter().rect_filled(prev_r, CornerRadius::same(14), Color32::from_rgb(20, 23, 30));
    ui.painter().rect_stroke(prev_r, CornerRadius::same(14), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    let r = 52.0;
    let c1 = pos2(prev_r.center().x - 66.0, prev_r.center().y - 2.0);
    let c2 = pos2(prev_r.center().x + 66.0, prev_r.center().y - 12.0);
    let p = ui.painter().clone();
    let prev_spin = (app.rechord.reel_angle * 2.2).rem_euclid(std::f64::consts::TAU) as f32;
    paint_reel_flange(ui, &p, c1, r, prev_spin, fin, base_rgb, app.rechord.cassette_full_art, app.rechord.cassette_brown_tape, 0.72, cur_thumbs.as_deref(), 160, "prevL");
    paint_reel_flange(ui, &p, c2, r, prev_spin, fin, base_rgb, app.rechord.cassette_full_art, app.rechord.cassette_brown_tape, 0.35, cur_thumbs.as_deref(), 160, "prevR");
    ui.painter().text(
        pos2(prev_r.center().x, prev_r.bottom() - 13.0),
        Align2::CENTER_CENTER,
        format!(
            "Tape Deck · {} · {}",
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
    let fin = app.rechord.face_config.speaker_cone_finish_index % 3;
    let base_rgb = resolve_speaker_base_rgb(app.rechord.speaker_color_mode, fin, accent, app.rechord.speaker_custom_rgb);
    egui::ScrollArea::vertical().id_salt("speaker-appearance-scroll").auto_shrink([false, false]).show(ui, |ui| {
        let (prev_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 176.0), Sense::hover());
        ui.painter().rect_filled(prev_r, CornerRadius::same(14), Color32::from_rgb(20, 23, 30));
        ui.painter().rect_stroke(prev_r, CornerRadius::same(14), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
        let c = pos2(prev_r.center().x, prev_r.center().y - 10.0);
        let p = ui.painter().clone();
        let cur_thumbs = app.current().map(|t| t.thumbs.clone());
        paint_25d_speaker_driver(
            ui,
            &p,
            c,
            62.0,
            fin,
            base_rgb,
            app.rechord.speaker_color_mode,
            accent,
            photo,
            0.0,
            0.0,
            &[],
            app.rechord.speaker_center_album_art,
            cur_thumbs.as_deref(),
            128,
            "spk-prev",
        );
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
                let sc = pos2(rect.center().x, rect.top() + 42.0);
                let sp = ui.painter().clone();
                let sw_rgb = resolve_speaker_base_rgb(app.rechord.speaker_color_mode, idx, accent, app.rechord.speaker_custom_rgb);
                paint_25d_speaker_driver(
                    ui,
                    &sp,
                    sc,
                    28.0,
                    idx,
                    sw_rgb,
                    app.rechord.speaker_color_mode,
                    accent,
                    false,
                    0.0,
                    0.0,
                    &[],
                    false,
                    None,
                    64,
                    "spk-sw",
                );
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

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Center cap:").size(13.0).color(theme::text_dim()));
            if widgets::pill(ui, "Album art", None, app.rechord.speaker_center_album_art).clicked() {
                app.rechord.speaker_center_album_art = true;
            }
            if widgets::pill(ui, "Matte dome", None, !app.rechord.speaker_center_album_art).clicked() {
                app.rechord.speaker_center_album_art = false;
            }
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
                        ui.label(RichText::new("The cone pumps in 2.5D with real bass & inside-out acoustic ripples").size(11.5).color(theme::text_dim()));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(&mut app.rechord.speaker_move_with_music, "");
                    });
                });
            });
    });
}
