//! Wave 3 UI:
//! - Your Listening Experience + dynamic `REPLAY '26` / `'27` pill + 11-slide interactive Story Mode
//! - 1080×1920 Replay Story PNG Summary Card export
//! - Search by Add-on (`TIDAL`, `Qobuz`, `Deezer`) and Search in `Local Music` with one-click Stream & Download FLAC

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{
    Align2, Color32, CornerRadius, Key, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};

use crate::model::{Link, Track};
use crate::rechord_addons::{AddonProvider, AddonSearchTrack};
use crate::rechord_phase1::{AudioFormatSticker, classify_format_sticker};
use crate::rechord_phase5::build_recap_summary;
use crate::theme::{self, icon};
use crate::video_clip::{ReplayCardSpec, export_replay_story_png};

use super::{Action, App, pages, rechord_ui, widgets};

pub const SLIDE_COUNT: usize = 11;
const SLIDE_DURATIONS: [f64; SLIDE_COUNT] = [5.5, 5.5, 6.0, 6.5, 6.0, 6.5, 6.0, 6.0, 5.5, 5.5, 12.0];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchModeTab {
    #[default]
    YouTube,
    LocalMusic,
    Addons,
    Servers,
}

/// Computes the current UTC calendar year from `UNIX_EPOCH` without requiring `chrono`.
/// Automatically rolls from `2026` (`REPLAY '26`) -> `2027` (`REPLAY '27`) on Jan 1, 2027.
pub fn active_replay_year() -> i32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_767_225_600);
    year_from_unix_secs(secs).max(2025)
}

pub fn year_from_unix_secs(secs: u64) -> i32 {
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm)
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2)) as i32
}

struct ReplayViewData {
    year: i32,
    total_plays: u64,
    total_minutes: u64,
    unique_artists: usize,
    local_count: usize,
    hires_count: usize,
    dsd_count: usize,
    lossless_count: usize,
    top_tracks: Vec<(String, String, String, u64)>, // (id, title, artist, plays)
    top_artists: Vec<(String, u64)>,
    top_album: String,
    aura_label: &'static str,
}

fn gather_replay_data(app: &App, year: i32, cutoff: u64) -> ReplayViewData {
    let stream_events: Vec<(String, String, String, u64)> = app
        .listening
        .events
        .iter()
        .filter(|e| e.at >= cutoff)
        .map(|e| (e.track.id.clone(), e.track.title.clone(), e.track.artist_line(), e.played as u64))
        .collect();
    let local_meta = if app.rechord.cached_local_rev == crate::local::revision() {
        app.rechord.cached_local_meta.clone()
    } else {
        crate::local::entries_meta()
    };
    let local_counts: Vec<(String, String, String, u64)> = local_meta
        .iter()
        .filter(|e| e.last_played_epoch >= cutoff && e.play_count > 0)
        .map(|e| (e.track.id.clone(), e.track.title.clone(), e.album_artist.clone(), e.play_count))
        .collect();

    let summary = build_recap_summary(&year.to_string(), &stream_events, &local_counts);

    let mut artist_counts: HashMap<String, u64> = HashMap::new();
    let mut album_counts: HashMap<String, u64> = HashMap::new();
    for e in &app.listening.events {
        if e.at >= cutoff {
            let a = e.track.artist_line();
            if !a.is_empty() {
                *artist_counts.entry(a).or_insert(0) += 1;
            }
            if let Some(al) = &e.track.album
                && !al.name.is_empty()
            {
                *album_counts.entry(al.name.clone()).or_insert(0) += 1;
            }
        }
    }
    for e in &local_meta {
        if e.last_played_epoch >= cutoff && e.play_count > 0 {
            if !e.album_artist.is_empty() {
                *artist_counts.entry(e.album_artist.clone()).or_insert(0) += e.play_count;
            }
            if let Some(al) = &e.track.album
                && !al.name.is_empty()
            {
                *album_counts.entry(al.name.clone()).or_insert(0) += e.play_count;
            }
        }
    }

    let mut top_artists: Vec<(String, u64)> = artist_counts.into_iter().collect();
    top_artists.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_artists.truncate(5);

    let top_album = album_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(n, _)| n)
        .unwrap_or_else(|| "Your Library Crate".to_owned());

    let mut hires_count = 0usize;
    let mut dsd_count = 0usize;
    let mut lossless_count = 0usize;
    for e in &local_meta {
        match classify_format_sticker(&e.format_ext, e.sample_rate, e.bit_depth) {
            AudioFormatSticker::Dsd => dsd_count += 1,
            AudioFormatSticker::HiRes => hires_count += 1,
            AudioFormatSticker::Lossless => lossless_count += 1,
            AudioFormatSticker::Lossy => {}
        }
    }

    let aura_label = if dsd_count > 0 || hires_count > 20 {
        "Master Tape Purist"
    } else if summary.unique_artists > 80 {
        "Genre Explorer"
    } else if summary.total_plays > 150 {
        "Deep-Cut Devotee"
    } else {
        "Late-Night Listener"
    };

    ReplayViewData {
        year,
        total_plays: summary.total_plays,
        total_minutes: summary.total_listened_secs / 60,
        unique_artists: summary.unique_artists,
        local_count: local_meta.len(),
        hires_count,
        dsd_count,
        lossless_count,
        top_tracks: summary
            .top_tracks
            .into_iter()
            .map(|t| (t.track_id, t.title, t.artist, t.play_count))
            .collect(),
        top_artists,
        top_album,
        aura_label,
    }
}

/// Full **Your Listening Experience** page containing the dynamic **`REPLAY '26 ▶`** (rolling to `'27`)
/// Story launcher, period filters, Audiophile Quality DNA, Top Artists, and Top Tracks (#4, #13, #17).
pub fn your_listening_experience_page(app: &mut App, ui: &mut Ui) {
    let cur_year = active_replay_year();
    if app.rechord.replay_year < 2025 || app.rechord.replay_year > cur_year {
        app.rechord.replay_year = cur_year;
    }
    let yr_short = app.rechord.replay_year % 100;
    let accent = app.accent_color();

    pages::page_title(ui, "Your Listening Experience");
    ui.add_space(10.0);

    // Hero Replay Banner with prominent animated `REPLAY 'XX ▶` Story Pill!
    let banner_w = ui.available_width().min(960.0);
    let (banner_r, banner_resp) = ui.allocate_exact_size(vec2(banner_w, 108.0), Sense::click());
    let bh = theme::anim_bool(ui.ctx(), banner_resp.id.with("bh"), banner_resp.hovered(), 0.16);
    ui.painter().rect_filled(
        banner_r,
        CornerRadius::same(16),
        theme::lerp_color(theme::with_alpha(accent, 0.24), theme::with_alpha(accent, 0.36), bh),
    );
    ui.painter().rect_stroke(
        banner_r,
        CornerRadius::same(16),
        Stroke::new(1.2, theme::with_alpha(accent, 0.65)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pos2(banner_r.left() + 22.0, banner_r.top() + 22.0),
        Align2::LEFT_TOP,
        format!("REPLAY '{yr_short:02} · STORY MODE"),
        theme::bold(12.5),
        accent,
    );
    ui.painter().text(
        pos2(banner_r.left() + 22.0, banner_r.top() + 44.0),
        Align2::LEFT_TOP,
        format!("Your {} in ReChord", app.rechord.replay_year),
        theme::bold(22.0),
        Color32::WHITE,
    );
    ui.painter().text(
        pos2(banner_r.left() + 22.0, banner_r.top() + 74.0),
        Align2::LEFT_TOP,
        "11 interactive story slides · Top tracks, artists, audio quality DNA & 1080×1920 PNG card",
        theme::regular(12.5),
        Color32::from_white_alpha(200),
    );
    // Right-hand glowing `REPLAY '26 ▶` pill CTA
    let pill_r = Rect::from_center_size(pos2(banner_r.right() - 108.0, banner_r.center().y), vec2(174.0, 44.0));
    ui.painter().rect_filled(pill_r, CornerRadius::same(22), accent);
    ui.painter().text(
        pill_r.center(),
        Align2::CENTER_CENTER,
        format!("REPLAY '{yr_short:02}  ▶"),
        theme::bold(14.5),
        Color32::WHITE,
    );
    if banner_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.rechord.replay_story_open = true;
        app.rechord.replay_slide = 0;
        app.rechord.replay_paused = false;
        app.rechord.replay_slide_started = ui.input(|i| i.time);
        app.rechord.replay_share_msg.clear();
    }

    ui.add_space(12.0);
    // Period & Year selector row
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for per in rechord_ui::RecapPeriod::ALL {
            if widgets::pill(ui, per.label(), None, app.rechord.recap_period == per).clicked() {
                app.rechord.recap_period = per;
            }
        }
        ui.separator();
        for y in (2025..=cur_year).rev() {
            if widgets::pill(ui, &format!("Replay '{:02}", y % 100), None, app.rechord.replay_year == y).clicked() {
                app.rechord.replay_year = y;
            }
        }
    });
    ui.add_space(14.0);

    let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let cutoff = app.rechord.recap_period.cutoff_epoch(now_secs);
    let data = gather_replay_data(app, app.rechord.replay_year, cutoff);

    // 4 Stat cards (full totals before top-10 truncation!)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        for (title, val) in [
            ("Total Plays", data.total_plays.to_string()),
            ("Listening Time", format!("{} min", data.total_minutes)),
            ("Unique Artists", data.unique_artists.to_string()),
            ("Local Library", data.local_count.to_string()),
            ("Hi-Res / DSD", format!("{} / {}", data.hires_count, data.dsd_count)),
        ] {
            let (r, _) = ui.allocate_exact_size(vec2(174.0, 82.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(12), theme::glass(0.08));
            ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, theme::glass(0.14)), StrokeKind::Inside);
            ui.painter().text(pos2(r.left() + 14.0, r.top() + 14.0), Align2::LEFT_TOP, title, theme::regular(12.0), theme::text_dim());
            ui.painter().text(pos2(r.left() + 14.0, r.top() + 36.0), Align2::LEFT_TOP, val, theme::bold(23.0), theme::text());
        }
    });

    if !data.top_artists.is_empty() {
        ui.add_space(16.0);
        ui.label(RichText::new("Top Artists").font(theme::bold(17.0)).color(theme::text()));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (idx, (artist, plays)) in data.top_artists.iter().enumerate() {
                let txt = format!("#{} {} ({} plays)", idx + 1, artist, plays);
                let _ = widgets::pill(ui, &txt, None, idx == 0);
            }
        });
    }

    ui.add_space(18.0);
    ui.label(RichText::new("Top Tracks").font(theme::bold(17.0)).color(theme::text()));
    ui.add_space(8.0);
    if data.top_tracks.is_empty() {
        ui.label(RichText::new("Play songs from Streaming or Local Music to build your ReChord Recap.").color(theme::text_dim()));
        return;
    }
    for (idx, (id, title, artist, plays)) in data.top_tracks.iter().enumerate() {
        let dsd_declined = crate::local::is_dsd_declined(id);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
        let resp = if dsd_declined { resp.on_hover_cursor(egui::CursorIcon::NotAllowed) } else { resp };
        ui.painter().rect_filled(r, CornerRadius::same(8), if !dsd_declined && resp.hovered() { theme::glass(0.10) } else { theme::glass(0.04) });
        ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, format!("#{}", idx + 1), theme::bold(14.0), accent);
        ui.painter().text(pos2(r.left() + 50.0, r.top() + 8.0), Align2::LEFT_TOP, title, theme::semibold(13.5), theme::text());
        ui.painter().text(pos2(r.left() + 50.0, r.top() + 26.0), Align2::LEFT_TOP, artist, theme::regular(11.5), theme::text_dim());
        ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, format!("{plays} plays"), theme::regular(12.0), theme::text_dim());
        if dsd_declined {
            ui.painter().rect_filled(r, CornerRadius::same(8), theme::shade(0.58));
        } else if resp.clicked() {
            let tr = Track {
                id: id.clone(),
                title: title.clone(),
                artists: vec![Link { id: None, name: artist.clone() }],
                ..Default::default()
            };
            app.actions.push(Action::Play(vec![tr], 0));
        }
        ui.add_space(4.0);
    }
}

/// Interactive 11-Slide Replay Story Deck Modal (`REPLAY '26` / `'27`) with progress segments,
/// floating particles, keyboard & click navigation, 1080×1920 PNG Share export, and Replay Mix CTA!
fn replay_rounded_gradient_tex(ctx: &egui::Context, top_col: Color32, bot_col: Color32, radius_frac_w: f32) -> egui::TextureHandle {
    let key = egui::Id::new((
        "rechord-replay-bg-v13",
        top_col.r() / 4,
        top_col.g() / 4,
        top_col.b() / 4,
        (radius_frac_w * 200.0) as u32,
    ));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return tex;
    }
    let (w, h) = (180usize, 320usize);
    let r = (radius_frac_w * w as f32).clamp(6.0, 26.0);
    let mut pixels = vec![0u8; w * h * 4];
    for py in 0..h {
        let fy = py as f32 + 0.5;
        let t = (py as f32 / (h - 1) as f32).clamp(0.0, 1.0);
        let top_mix = (1.0 - t) * 0.58;
        let cr = (bot_col.r() as f32 * (1.0 - top_mix) + top_col.r() as f32 * top_mix).clamp(0.0, 255.0) as u8;
        let cg = (bot_col.g() as f32 * (1.0 - top_mix) + top_col.g() as f32 * top_mix).clamp(0.0, 255.0) as u8;
        let cb = (bot_col.b() as f32 * (1.0 - top_mix) + top_col.b() as f32 * top_mix).clamp(0.0, 255.0) as u8;
        for px in 0..w {
            let fx = px as f32 + 0.5;
            let qx = (fx - w as f32 * 0.5).abs() - (w as f32 * 0.5 - r);
            let qy = (fy - h as f32 * 0.5).abs() - (h as f32 * 0.5 - r);
            let sdf = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            let cov = (0.5 - sdf).clamp(0.0, 1.0);
            let i = (py * w + px) * 4;
            pixels[i] = cr;
            pixels[i + 1] = cg;
            pixels[i + 2] = cb;
            pixels[i + 3] = (cov * 255.0) as u8;
        }
    }
    let ci = egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels);
    let tex = ctx.load_texture(format!("replay_bg_{}_{}_{}", top_col.r(), top_col.g(), top_col.b()), ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

pub fn show_replay_story_modal(app: &mut App, ctx: &egui::Context) {
    if !app.rechord.replay_story_open {
        return;
    }

    let now = ctx.input(|i| i.time);
    let slide = app.rechord.replay_slide.min(SLIDE_COUNT - 1);
    let slide_dur = SLIDE_DURATIONS[slide];
    let elapsed = (now - app.rechord.replay_slide_started).max(0.0);
    let prog = if app.rechord.replay_paused {
        0.5f32
    } else {
        (elapsed / slide_dur).clamp(0.0, 1.0) as f32
    };

    if !app.rechord.replay_paused {
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        if elapsed >= slide_dur && slide + 1 < SLIDE_COUNT {
            app.rechord.replay_slide += 1;
            app.rechord.replay_slide_started = now;
        }
    }

    // Keyboard shortcuts: Esc closes, Left/Right navigate, Space pauses
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.rechord.replay_story_open = false;
        return;
    }
    if ctx.input(|i| i.key_pressed(Key::ArrowRight)) && app.rechord.replay_slide + 1 < SLIDE_COUNT {
        app.rechord.replay_slide += 1;
        app.rechord.replay_slide_started = now;
    }
    if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) && app.rechord.replay_slide > 0 {
        app.rechord.replay_slide -= 1;
        app.rechord.replay_slide_started = now;
    }
    if ctx.input(|i| i.key_pressed(Key::Space)) {
        app.rechord.replay_paused = !app.rechord.replay_paused;
        app.rechord.replay_slide_started = now;
    }

    let data = gather_replay_data(app, app.rechord.replay_year, 0);
    let accent = app.accent_color();
    let yr = data.year;
    let yr_short = yr % 100;

    let story_id = egui::Id::new("rechord_replay_story_modal");
    ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, story_id));
    egui::Area::new(story_id)
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::ZERO)
        .constrain(false)
        .show(ctx, |ui| {
            let screen = ctx.viewport_rect();
            ui.allocate_rect(screen, Sense::hover());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(210));

            // Generously scaled 9:16 Story Stage (up to 88% viewport height, clamped cleanly) (W4-8)
            let stage_h = (screen.height() * 0.88).clamp(540.0, 1040.0).min(screen.height() - 28.0);
            let stage_w = (stage_h * (9.0 / 16.0)).clamp(340.0, 585.0).min(screen.width() - 32.0);
            let stage = Rect::from_center_size(screen.center(), vec2(stage_w, stage_h));

            let sp = ui.painter_at(stage);
            let hue_shift = (slide as f32 * 0.14).sin() * 28.0;
            let top_col = Color32::from_rgb(
                ((accent.r() as f32 * 0.48 + 26.0 + hue_shift).clamp(18.0, 215.0)) as u8,
                ((accent.g() as f32 * 0.42 + 20.0).clamp(18.0, 200.0)) as u8,
                ((accent.b() as f32 * 0.56 + 38.0 - hue_shift).clamp(26.0, 230.0)) as u8,
            );
            let bot_col = Color32::from_rgb(13, 16, 24);
            let bg_tex = replay_rounded_gradient_tex(ctx, top_col, bot_col, 22.0 / stage.width().max(1.0));
            sp.image(bg_tex.id(), stage, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            for k in 0..8 {
                let phase = now as f32 * 0.35 + k as f32 * 1.1;
                let rad = 18.0 + (k % 3) as f32 * 10.0;
                let px = stage.left() + (rad + 24.0) + (stage.width() - (rad + 24.0) * 2.0).max(1.0) * ((phase * 0.6 + k as f32).sin() * 0.5 + 0.5);
                let py = stage.top() + (rad + 28.0) + (stage.height() - (rad + 28.0) * 2.0).max(1.0) * ((phase * 0.4 + k as f32 * 1.7).cos() * 0.5 + 0.5);
                sp.circle_filled(pos2(px, py), rad, theme::with_alpha(accent, 0.12));
            }
            sp.rect_stroke(stage, CornerRadius::same(22), Stroke::new(1.2, Color32::from_white_alpha(58)), StrokeKind::Inside);

            // 11 segmented progress bars at top
            let pad = 16.0;
            let bar_gap = 4.0;
            let seg_w = (stage.width() - pad * 2.0 - bar_gap * (SLIDE_COUNT - 1) as f32) / SLIDE_COUNT as f32;
            let bar_y = stage.top() + 16.0;
            for s in 0..SLIDE_COUNT {
                let sx = stage.left() + pad + s as f32 * (seg_w + bar_gap);
                let full_r = Rect::from_min_size(pos2(sx, bar_y), vec2(seg_w, 3.5));
                ui.painter().rect_filled(full_r, CornerRadius::same(2), Color32::from_white_alpha(65));
                let fill_frac = if s < slide { 1.0 } else if s == slide { prog } else { 0.0 };
                if fill_frac > 0.0 {
                    ui.painter().rect_filled(
                        Rect::from_min_size(full_r.min, vec2(seg_w * fill_frac, 3.5)),
                        CornerRadius::same(2),
                        Color32::WHITE,
                    );
                }
            }

            // Top bar: REPLAY 'XX badge + Pause + Close
            ui.painter().text(
                pos2(stage.left() + pad, stage.top() + 34.0),
                Align2::LEFT_TOP,
                format!("RECHORD REPLAY '{yr_short:02}"),
                theme::bold(12.5),
                Color32::from_white_alpha(230),
            );
            let close_r = Rect::from_center_size(pos2(stage.right() - 28.0, stage.top() + 42.0), Vec2::splat(30.0));
            let close_resp = ui.interact(close_r, egui::Id::new("rp_close_btn"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            sp.circle_filled(close_r.center(), 15.0, Color32::from_white_alpha(if close_resp.hovered() { 58 } else { 30 }));
            super::rechord_faces::draw_vec_icon(&sp, super::rechord_faces::VecIcon::CloseX, close_r.center(), 8.5, Color32::WHITE);

            let pause_r = Rect::from_center_size(pos2(stage.right() - 66.0, stage.top() + 42.0), Vec2::splat(30.0));
            let pause_resp = ui.interact(pause_r, egui::Id::new("rp_pause_btn"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            sp.circle_filled(pause_r.center(), 15.0, Color32::from_white_alpha(if pause_resp.hovered() { 58 } else { 30 }));
            super::rechord_faces::draw_vec_icon(
                &sp,
                if app.rechord.replay_paused { super::rechord_faces::VecIcon::Play } else { super::rechord_faces::VecIcon::Pause },
                pause_r.center(),
                8.5,
                Color32::WHITE,
            );

            // Slide content body
            let body = Rect::from_min_max(pos2(stage.left() + 24.0, stage.top() + 80.0), pos2(stage.right() - 24.0, stage.bottom() - 88.0));
            let top_song = data.top_tracks.first().map(|(_, t, _, _)| t.as_str()).unwrap_or("Your Favorite Track");
            let top_song_art = data.top_tracks.first().map(|(_, _, a, _)| a.as_str()).unwrap_or("ReChord");
            let top_song_plays = data.top_tracks.first().map(|(_, _, _, p)| *p).unwrap_or(0);
            let top_artist = data.top_artists.first().map(|(a, _)| a.as_str()).unwrap_or(top_song_art);
            let top_artist_plays = data.top_artists.first().map(|(_, p)| *p).unwrap_or(top_song_plays);

            let p = &sp;
            let cx = body.center().x;
            let cy = body.center().y;
            let max_w = (body.width() - 16.0).max(160.0);
            let paint_centered = |y: f32, txt: &str, font: egui::FontId, col: Color32| {
                let g = widgets::galley(ui, txt, font, col, max_w);
                p.galley(pos2(cx - g.size().x * 0.5, y - g.size().y * 0.5), g, col);
            };
            let paint_left = |x: f32, y: f32, w: f32, txt: &str, font: egui::FontId, col: Color32| {
                let g = widgets::galley(ui, txt, font, col, w.max(60.0));
                p.galley(pos2(x, y), g, col);
            };
            match slide {
                0 => {
                    paint_centered(cy - 86.0, &format!("REPLAY '{yr_short:02}"), theme::bold(17.0), accent);
                    paint_centered(cy - 30.0, &format!("Your {yr}"), theme::bold(42.0), Color32::WHITE);
                    paint_centered(cy + 24.0, "in ReChord", theme::bold(38.0), Color32::WHITE);
                    paint_centered(cy + 88.0, "Tap right to explore your soundtrack", theme::regular(14.0), Color32::from_white_alpha(195));
                }
                1 => {
                    paint_centered(cy - 92.0, "TIME IN THE MUSIC", theme::bold(13.5), accent);
                    paint_centered(cy - 26.0, &format!("{} min", data.total_minutes), theme::bold(48.0), Color32::WHITE);
                    paint_centered(cy + 42.0, &format!("{} total plays across {} artists", data.total_plays, data.unique_artists), theme::regular(14.5), Color32::from_white_alpha(210));
                }
                2 => {
                    paint_centered(cy - 105.0, "YOUR #1 SONG", theme::bold(13.5), accent);
                    paint_centered(cy - 40.0, top_song, theme::bold(26.0), Color32::WHITE);
                    paint_centered(cy + 8.0, top_song_art, theme::regular(16.0), Color32::from_white_alpha(210));
                    paint_centered(cy + 60.0, &format!("Played {top_song_plays} times"), theme::semibold(15.5), accent);
                }
                3 => {
                    paint_centered(body.top() + 24.0, "TOP 5 SONGS", theme::bold(17.0), accent);
                    let row_w = (body.width() - 48.0).max(120.0);
                    let row_step = ((body.height() - 88.0) / 5.0).clamp(58.0, 92.0);
                    for (i, (_, t, a, c)) in data.top_tracks.iter().take(5).enumerate() {
                        let y = body.top() + 70.0 + i as f32 * row_step;
                        p.text(pos2(body.left(), y), Align2::LEFT_TOP, format!("#{}", i + 1), theme::bold(20.0), accent);
                        paint_left(body.left() + 42.0, y, row_w, t, theme::semibold(15.0), Color32::WHITE);
                        paint_left(body.left() + 42.0, y + 23.0, row_w, &format!("{a} · {c} plays"), theme::regular(12.5), Color32::from_white_alpha(190));
                    }
                }
                4 => {
                    paint_centered(cy - 95.0, "YOUR #1 ARTIST", theme::bold(13.5), accent);
                    paint_centered(cy - 28.0, top_artist, theme::bold(30.0), Color32::WHITE);
                    paint_centered(cy + 30.0, &format!("{top_artist_plays} plays this year"), theme::semibold(15.5), Color32::from_white_alpha(210));
                }
                5 => {
                    paint_centered(body.top() + 24.0, "TOP 5 ARTISTS", theme::bold(17.0), accent);
                    let row_w = (body.width() - 120.0).max(110.0);
                    let row_step = ((body.height() - 92.0) / 5.0).clamp(54.0, 86.0);
                    for (i, (a, c)) in data.top_artists.iter().take(5).enumerate() {
                        let y = body.top() + 74.0 + i as f32 * row_step;
                        p.text(pos2(body.left(), y), Align2::LEFT_TOP, format!("#{}", i + 1), theme::bold(19.0), accent);
                        paint_left(body.left() + 42.0, y, row_w, a, theme::semibold(16.0), Color32::WHITE);
                        p.text(pos2(body.right(), y + 3.0), Align2::RIGHT_TOP, format!("{c} plays"), theme::regular(13.0), Color32::from_white_alpha(190));
                    }
                }
                6 => {
                    paint_centered(cy - 115.0, "AUDIOPHILE QUALITY DNA", theme::bold(14.0), accent);
                    paint_centered(cy - 48.0, &format!("{} Hi-Res · {} DSD", data.hires_count, data.dsd_count), theme::bold(27.0), Color32::WHITE);
                    paint_centered(cy + 8.0, &format!("{} Lossless FLAC/ALAC/WAV tracks", data.lossless_count), theme::regular(15.0), Color32::from_white_alpha(215));
                    paint_centered(cy + 56.0, &format!("{} total tracks in your local crate", data.local_count), theme::regular(14.0), Color32::from_white_alpha(180));
                }
                7 => {
                    paint_centered(cy - 90.0, "FAVORITE ALBUM", theme::bold(14.0), accent);
                    paint_centered(cy - 24.0, &data.top_album, theme::bold(25.0), Color32::WHITE);
                    paint_centered(cy + 34.0, "The record you kept spinning back to", theme::regular(14.0), Color32::from_white_alpha(195));
                }
                8 => {
                    paint_centered(cy - 90.0, "LISTENING RHYTHM", theme::bold(14.0), accent);
                    let avg = if data.total_plays > 0 { (data.total_minutes * 60) / data.total_plays } else { 0 };
                    paint_centered(cy - 24.0, &format!("{}:{:02} avg", avg / 60, avg % 60), theme::bold(38.0), Color32::WHITE);
                    paint_centered(cy + 36.0, "Average uninterrupted listen per track", theme::regular(14.0), Color32::from_white_alpha(195));
                }
                9 => {
                    paint_centered(cy - 102.0, "YOUR MUSIC AURA", theme::bold(14.0), accent);
                    p.circle_filled(pos2(cx, cy), 76.0, theme::with_alpha(accent, 0.35));
                    p.circle_stroke(pos2(cx, cy), 76.0, Stroke::new(2.0, accent));
                    paint_centered(cy, data.aura_label, theme::bold(20.0), Color32::WHITE);
                }
                _ => {
                    paint_centered(body.top() + 18.0, &format!("YOUR {yr} SUMMARY"), theme::bold(17.0), accent);
                    paint_centered(body.top() + 58.0, &format!("{} Plays · {} Min", data.total_plays, data.total_minutes), theme::bold(23.0), Color32::WHITE);
                    paint_centered(body.top() + 96.0, &format!("#1 Song: {top_song}"), theme::semibold(14.5), Color32::from_white_alpha(230));
                    paint_centered(body.top() + 122.0, &format!("#1 Artist: {top_artist}"), theme::regular(14.0), Color32::from_white_alpha(200));
                    paint_centered(body.top() + 154.0, &format!("Aura: {}", data.aura_label), theme::semibold(14.0), accent);
                    let row_w = (body.width() - 62.0).max(120.0);
                    for (i, (_, t, _, c)) in data.top_tracks.iter().take(5).enumerate() {
                        let y = body.top() + 196.0 + i as f32 * 40.0;
                        paint_left(body.left(), y, row_w, &format!("#{}  {t}", i + 1), theme::regular(14.0), Color32::WHITE);
                        p.text(pos2(body.right(), y), Align2::RIGHT_TOP, format!("{c}"), theme::semibold(13.5), accent);
                    }
                }
            }

            // Bottom bar: Play My Replay Mix CTA (left) + Circular Share 1080x1920 PNG button (right)
            let mix_r = Rect::from_min_size(pos2(stage.left() + 20.0, stage.bottom() - 62.0), vec2(178.0, 38.0));
            let mix_resp = ui.interact(mix_r, egui::Id::new("rp_play_mix_btn"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(mix_r, CornerRadius::same(19), theme::with_alpha(accent, if mix_resp.hovered() { 0.95 } else { 0.80 }));
            ui.painter().text(mix_r.center(), Align2::CENTER_CENTER, "▶  Play My Replay Mix", theme::semibold(13.0), Color32::WHITE);

            let share_r = Rect::from_center_size(pos2(stage.right() - 38.0, stage.bottom() - 43.0), Vec2::splat(40.0));
            let share_resp = ui
                .interact(share_r, egui::Id::new("rp_share_png_btn"), Sense::click())
                .on_hover_text("Save 1080×1920 Replay Story PNG to Downloads\\Music\\Snippets")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            sp.circle_filled(share_r.center(), 20.0, Color32::from_white_alpha(if share_resp.hovered() { 64 } else { 34 }));
            sp.circle_stroke(share_r.center(), 20.0, Stroke::new(1.0, Color32::from_white_alpha(60)));
            super::rechord_faces::draw_vec_icon(&sp, super::rechord_faces::VecIcon::ShareArrow, share_r.center(), 10.5, Color32::WHITE);

            if !app.rechord.replay_share_msg.is_empty() {
                ui.painter().text(
                    pos2(stage.center().x, stage.bottom() - 80.0),
                    Align2::CENTER_CENTER,
                    &app.rechord.replay_share_msg,
                    theme::semibold(12.0),
                    accent,
                );
            }

            // Left / Right click navigation zones over the slide body
            let left_zone = Rect::from_min_max(body.min, pos2(body.left() + body.width() * 0.35, body.bottom()));
            let right_zone = Rect::from_min_max(pos2(body.left() + body.width() * 0.35, body.top()), body.max);
            let lr = ui.interact(left_zone, egui::Id::new("rp_prev_zone"), Sense::click());
            let rr = ui.interact(right_zone, egui::Id::new("rp_next_zone"), Sense::click());

            if close_resp.clicked() {
                app.rechord.replay_story_open = false;
            } else if pause_resp.clicked() {
                app.rechord.replay_paused = !app.rechord.replay_paused;
                app.rechord.replay_slide_started = now;
            } else if mix_resp.clicked() {
                let tracks: Vec<Track> = data
                    .top_tracks
                    .iter()
                    .map(|(id, title, artist, _)| Track {
                        id: id.clone(),
                        title: title.clone(),
                        artists: vec![Link { id: None, name: artist.clone() }],
                        ..Default::default()
                    })
                    .collect();
                if !tracks.is_empty() {
                    app.actions.push(Action::Play(tracks, 0));
                    app.rechord.replay_story_open = false;
                }
            } else if share_resp.clicked() {
                let spec = ReplayCardSpec {
                    year: data.year,
                    total_plays: data.total_plays,
                    total_minutes: data.total_minutes,
                    unique_artists: data.unique_artists,
                    top_song: top_song.to_owned(),
                    top_artist: top_artist.to_owned(),
                    top_5: data.top_tracks.iter().take(5).map(|(_, t, a, p)| (t.clone(), a.clone(), *p)).collect(),
                    accent_rgb: [accent.r(), accent.g(), accent.b()],
                };
                match export_replay_story_png(&spec, &crate::downloads::folder()) {
                    Ok(saved) => {
                        app.rechord.replay_share_msg = "Saved 1080×1920 PNG to Snippets!".into();
                        app.toast(format!("Saved Replay Story PNG: {}", saved.display()));
                        crate::downloads::show_file(&saved);
                    }
                    Err(e) => {
                        app.rechord.replay_share_msg = e;
                    }
                }
            } else if lr.clicked() && app.rechord.replay_slide > 0 {
                app.rechord.replay_slide -= 1;
                app.rechord.replay_slide_started = now;
            } else if rr.clicked() {
                if app.rechord.replay_slide + 1 < SLIDE_COUNT {
                    app.rechord.replay_slide += 1;
                    app.rechord.replay_slide_started = now;
                } else {
                    app.rechord.replay_story_open = false;
                }
            }
        });
}

/// Renders Search in **Local Music** or **Add-ons (Qobuz · TIDAL · Deezer)** inside `pages::search()` (#20).
pub fn search_extra_body(app: &mut App, ui: &mut Ui, q: &str) {
    // Poll completed async add-on search & download results
    let addon_search_res = app.rechord.addon_search_rx.lock().unwrap().take();
    if let Some((sq, report)) = addon_search_res {
        app.rechord.addon_search_busy = false;
        app.rechord.addon_search_last_q = sq;
        app.rechord.addon_search_results = report.tracks;
        app.rechord.addon_search_notices = report.notices;
    }
    let addon_dl_res = app.rechord.addon_dl_rx.lock().unwrap().take();
    if let Some(res) = addon_dl_res {
        app.rechord.addon_dl_busy = None;
        match res {
            Ok(p) => {
                app.read_downloads();
                app.toast(format!("Downloaded FLAC: {}", p.file_name().and_then(|s| s.to_str()).unwrap_or("track.flac")));
            }
            Err(e) => app.toast(format!("Add-on FLAC download failed: {e}")),
        }
    }

    let query = q.trim();
    if query.is_empty() {
        ui.add_space(20.0);
        let hint = match app.rechord.search_mode {
            SearchModeTab::LocalMusic => "Type above and press Enter to search your Local Music library (including DSD & Hi-Res).",
            SearchModeTab::Addons => "Type above and press Enter to search signed-in Qobuz, TIDAL (PKCE), and Deezer add-ons.",
            SearchModeTab::Servers => "Type above and press Enter to search your connected Jellyfin and Plex music servers.",
            SearchModeTab::YouTube => "",
        };
        ui.label(RichText::new(hint).color(theme::text_dim()));
        return;
    }

    match app.rechord.search_mode {
        SearchModeTab::LocalMusic => {
            let rev = crate::local::revision();
            if app.rechord.cached_local_rev != rev {
                app.rechord.cached_local_meta = crate::local::entries_meta();
                app.rechord.cached_local_rev = rev;
            }
            let ql = query.to_ascii_lowercase();
            let hits: Vec<crate::local::LocalMeta> = app
                .rechord
                .cached_local_meta
                .iter()
                .filter(|e| {
                    e.track.title.to_ascii_lowercase().contains(&ql)
                        || e.track.artist_line().to_ascii_lowercase().contains(&ql)
                        || e.album_artist.to_ascii_lowercase().contains(&ql)
                        || e.track.album.as_ref().is_some_and(|a| a.name.to_ascii_lowercase().contains(&ql))
                        || e.genre.to_ascii_lowercase().contains(&ql)
                })
                .cloned()
                .collect();
            ui.add_space(12.0);
            ui.label(RichText::new(format!("Local Music ({} matches)", hits.len())).font(theme::bold(16.0)).color(theme::text()));
            ui.add_space(8.0);
            if hits.is_empty() {
                ui.label(RichText::new("No local tracks match that query.").color(theme::text_dim()));
                return;
            }
            let all_tracks: Vec<Track> = hits.iter().map(|e| e.track.clone()).collect();
            for (idx, meta) in hits.iter().enumerate().take(200) {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
                ui.painter().rect_filled(rect, CornerRadius::same(8), if resp.hovered() { theme::glass(0.11) } else { theme::glass(0.03) });
                let art = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(40.0, 40.0));
                widgets::paint_cover(ui, art, &meta.track.thumbs, 6.0, 1.0);
                let text_max_w = (rect.width() - 165.0).max(80.0);
                widgets::text_at(ui, pos2(art.right() + 12.0, rect.top() + 10.0), &meta.track.title, theme::semibold(13.5), theme::text(), text_max_w);
                widgets::text_at(ui, pos2(art.right() + 12.0, rect.top() + 29.0), &format!("{} · {}", meta.track.artist_line(), meta.format_ext), theme::regular(11.5), theme::text_dim(), text_max_w);
                let stkr = classify_format_sticker(&meta.format_ext, meta.sample_rate, meta.bit_depth);
                rechord_ui::paint_format_sticker(ui, Rect::from_center_size(pos2(rect.right() - 78.0, rect.center().y), vec2(32.0, 22.0)), stkr);
                let dsd_declined = crate::local::is_dsd_declined(&meta.track.id);
                super::glass::popup(widgets::right_click_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside), |ui| {
                    widgets::song_menu(ui, &meta.track, None, meta.liked, None, None, &mut app.actions);
                });
                if dsd_declined {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), theme::shade(0.58));
                } else if resp.clicked() {
                    app.actions.push(Action::Play(all_tracks.clone(), idx));
                }
                ui.add_space(3.0);
            }
        }
        SearchModeTab::Addons => {
            // Trigger async concurrent Qobuz/TIDAL/Deezer search when query changes
            if app.rechord.addon_search_last_q != query && !app.rechord.addon_search_busy {
                app.rechord.addon_search_busy = true;
                app.rechord.addon_search_last_q = query.to_owned();
                let http = app.backend.http();
                let data_dir = app.backend.data_dir().to_path_buf();
                let q_owned = query.to_owned();
                let slot = app.rechord.addon_search_rx.clone();
                let ctx = ui.ctx().clone();
                app.backend.spawn(async move {
                    let res = crate::rechord_addons::search_all_signed_in(&http, &data_dir, &q_owned).await;
                    *slot.lock().unwrap() = Some((q_owned, res));
                    ctx.request_repaint();
                });
            }

            let any_signed = app.rechord.qobuz_enabled || app.rechord.tidal_enabled || app.rechord.deezer_enabled;
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Add-ons Search ({} results)", app.rechord.addon_search_results.len()))
                        .font(theme::bold(16.0))
                        .color(theme::text()),
                );
                if app.rechord.addon_search_busy {
                    ui.add_space(8.0);
                    ui.spinner();
                } else if any_signed && widgets::pill(ui, "Refresh", None, false).clicked() {
                    app.rechord.addon_search_last_q.clear();
                }
                if !any_signed {
                    ui.add_space(10.0);
                    if widgets::pill(ui, "Sign in to Qobuz / TIDAL / Deezer in Settings", Some(icon::SETTINGS), false).clicked() {
                        app.settings_open = true;
                        pages::settings_open(app, pages::SettingsTab::Sources);
                    }
                }
            });
            ui.add_space(8.0);

            if !any_signed {
                ui.label(RichText::new("Sign in to Qobuz, TIDAL (PKCE), or Deezer under Settings › Music sources to search, stream Hi-Res/FLAC, and download standardized FLAC files.").color(theme::text_dim()));
                return;
            }
            for note in &app.rechord.addon_search_notices {
                ui.label(RichText::new(format!("⚠ {note}")).size(12.5).color(Color32::from_rgb(245, 195, 78)));
            }
            if !app.rechord.addon_search_notices.is_empty() {
                ui.add_space(6.0);
            }
            if app.rechord.addon_search_results.is_empty() && !app.rechord.addon_search_busy {
                ui.label(RichText::new("No add-on tracks returned for this query.").color(theme::text_dim()));
                return;
            }

            let results = app.rechord.addon_search_results.clone();
            let dl_busy = app.rechord.addon_dl_busy.clone();
            for item in &results {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(8), theme::glass(0.05));
                let badge_col = match item.provider {
                    AddonProvider::Qobuz => Color32::from_rgb(76, 178, 255),
                    AddonProvider::Tidal => Color32::from_rgb(240, 240, 246),
                    AddonProvider::Deezer => Color32::from_rgb(184, 114, 255),
                };
                ui.painter().text(pos2(rect.left() + 14.0, rect.top() + 10.0), Align2::LEFT_TOP, &item.title, theme::semibold(13.5), theme::text());
                ui.painter().text(
                    pos2(rect.left() + 14.0, rect.top() + 30.0),
                    Align2::LEFT_TOP,
                    format!("{} · {} · {} · {}", item.artist, item.album, item.provider.label(), item.quality_label),
                    theme::regular(11.5),
                    theme::text_dim(),
                );
                // Provider pill tag
                let p_r = Rect::from_center_size(pos2(rect.right() - 255.0, rect.center().y), vec2(66.0, 22.0));
                ui.painter().rect_filled(p_r, CornerRadius::same(11), theme::with_alpha(badge_col, 0.22));
                ui.painter().text(p_r.center(), Align2::CENTER_CENTER, item.provider.label(), theme::semibold(11.0), badge_col);

                // Play & Download FLAC buttons
                let play_r = Rect::from_center_size(pos2(rect.right() - 170.0, rect.center().y), vec2(78.0, 30.0));
                let play_resp = ui.interact(play_r, egui::Id::new(("addon-play", &item.track_id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(play_r, CornerRadius::same(15), theme::with_alpha(app.accent_color(), if play_resp.hovered() { 0.95 } else { 0.78 }));
                ui.painter().text(play_r.center(), Align2::CENTER_CENTER, "▶ Play", theme::semibold(12.0), Color32::WHITE);
                if play_resp.clicked() {
                    app.actions.push(Action::Play(vec![item.to_track()], 0));
                }

                let is_this_dl = dl_busy.as_deref() == Some(item.track_id.as_str());
                let dl_r = Rect::from_center_size(pos2(rect.right() - 64.0, rect.center().y), vec2(114.0, 30.0));
                let dl_resp = ui.interact(dl_r, egui::Id::new(("addon-dl", &item.track_id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(dl_r, CornerRadius::same(15), theme::glass(if dl_resp.hovered() { 0.22 } else { 0.12 }));
                ui.painter().text(dl_r.center(), Align2::CENTER_CENTER, if is_this_dl { "Saving…" } else { "⬇ FLAC" }, theme::semibold(12.0), theme::text());
                if dl_resp.clicked() && dl_busy.is_none() {
                    app.rechord.addon_dl_busy = Some(item.track_id.clone());
                    let http = app.backend.http();
                    let data_dir = app.backend.data_dir().to_path_buf();
                    let dest_dir = crate::downloads::folder();
                    let strict = app.rechord.strict_lossless;
                    let item_clone = item.clone();
                    let slot = app.rechord.addon_dl_rx.clone();
                    let ctx = ui.ctx().clone();
                    app.backend.spawn(async move {
                        let res = crate::rechord_addons::download_addon_to_flac(&http, &data_dir, &item_clone, &dest_dir, strict)
                            .await
                            .map_err(|e| e.to_string());
                        *slot.lock().unwrap() = Some(res);
                        ctx.request_repaint();
                    });
                }
                ui.add_space(4.0);
            }
        }
        SearchModeTab::Servers => {
            super::rechord_ui::server_search_body(app, ui, query);
        }
        SearchModeTab::YouTube => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_year_rolls_over_from_2026_to_2027() {
        // 2026-12-31 23:59:59 UTC
        assert_eq!(year_from_unix_secs(1_798_761_599), 2026);
        // 2027-01-01 00:00:00 UTC
        assert_eq!(year_from_unix_secs(1_798_761_600), 2027);
    }
}
