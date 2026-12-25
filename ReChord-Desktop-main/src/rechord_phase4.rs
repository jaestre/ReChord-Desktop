//! ReChord-on-BitChord 4.0.0 Phase 4 Module.

use crate::rechord_phase1::{PhotorealisticFaceConfig, PlaybackFace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceTrackRole {
    Lead,
    BackingSecond,
    BackingThird,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KaraokeVoiceFadeSpec {
    pub fade_in_secs: f64,
    pub fade_out_secs: f64,
    pub backing_vanish_grace_secs: f64,
    pub backing_max_alpha: f32,
}

impl Default for KaraokeVoiceFadeSpec {
    fn default() -> Self {
        Self {
            fade_in_secs: 0.25,
            fade_out_secs: 0.45,
            backing_vanish_grace_secs: 0.12,
            backing_max_alpha: 0.72,
        }
    }
}

pub fn compute_voice_fade_alpha(
    role: VoiceTrackRole,
    t_secs: f64,
    start_secs: f64,
    end_secs: f64,
    spec: KaraokeVoiceFadeSpec,
) -> f32 {
    let effective_end = match role {
        VoiceTrackRole::Lead => end_secs + spec.fade_out_secs,
        VoiceTrackRole::BackingSecond | VoiceTrackRole::BackingThird => {
            end_secs + spec.backing_vanish_grace_secs
        }
    };
    if t_secs < start_secs - spec.fade_in_secs || t_secs > effective_end {
        return 0.0;
    }
    let in_alpha = if t_secs < start_secs {
        ((t_secs - (start_secs - spec.fade_in_secs)) / spec.fade_in_secs.max(0.001)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let out_alpha = if t_secs > end_secs {
        let denom = match role {
            VoiceTrackRole::Lead => spec.fade_out_secs,
            VoiceTrackRole::BackingSecond | VoiceTrackRole::BackingThird => spec.backing_vanish_grace_secs,
        };
        ((effective_end - t_secs) / denom.max(0.001)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let cap = match role {
        VoiceTrackRole::Lead => 1.0,
        VoiceTrackRole::BackingSecond => spec.backing_max_alpha,
        VoiceTrackRole::BackingThird => spec.backing_max_alpha * 0.82,
    };
    ((in_alpha * out_alpha) as f32 * cap).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CjkScriptKind {
    LatinOnly,
    Japanese,
    Korean,
    ChineseCjk,
}

pub fn detect_cjk_script(text: &str) -> CjkScriptKind {
    let mut has_hangul = false;
    let mut has_kana = false;
    let mut has_han = false;
    for ch in text.chars() {
        let u = ch as u32;
        if (0xAC00..=0xD7AF).contains(&u) || (0x1100..=0x11FF).contains(&u) {
            has_hangul = true;
        } else if (0x3040..=0x30FF).contains(&u) || (0x31F0..=0x31FF).contains(&u) {
            has_kana = true;
        } else if (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u) {
            has_han = true;
        }
    }
    if has_hangul {
        CjkScriptKind::Korean
    } else if has_kana {
        CjkScriptKind::Japanese
    } else if has_han {
        CjkScriptKind::ChineseCjk
    } else {
        CjkScriptKind::LatinOnly
    }
}

pub fn sanitize_romanization_candidate(source_line: &str, candidate: &str) -> Option<String> {
    if detect_cjk_script(source_line) == CjkScriptKind::LatinOnly {
        return None;
    }
    let cleaned = candidate.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case(source_line.trim()) {
        return None;
    }
    if detect_cjk_script(&cleaned) != CjkScriptKind::LatinOnly {
        return None;
    }
    Some(cleaned)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NowPlayingFaceController {
    pub active_face: PlaybackFace,
    pub face_config: PhotorealisticFaceConfig,
    pub show_customize_sheet: bool,
}

impl Default for NowPlayingFaceController {
    fn default() -> Self {
        Self {
            active_face: PlaybackFace::Poster,
            face_config: PhotorealisticFaceConfig::default(),
            show_customize_sheet: false,
        }
    }
}

impl NowPlayingFaceController {
    pub fn cycle_face(&mut self) -> PlaybackFace {
        self.active_face = self.active_face.cycle_next();
        self.active_face
    }

    pub fn is_photorealistic_active(&self) -> bool {
        self.face_config.enabled && self.active_face.supports_photorealistic()
    }
}
