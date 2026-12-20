//! ReChord Android 1:1 "Your Listening Experience" Wallet Cards, Replay '26 Story
//! Dashboard, and Taste-Ranked "Top Picks for You" Recommendation Engine.
//!
//! Zero-stutter design (mirrors Android `ReplayCard.kt` `animated = false`):
//! - Every card background is a pure static artwork-tinted gradient + scrim mesh
//!   with zero offscreen FBO passes and zero continuous repaint requests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Align2, Color32, CornerRadius, FontId, Margin, Painter, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2};
use serde::{Deserialize, Serialize};

use crate::library::{primary_artist_name, AlbumGroup, MediaLibrary, TrackEntry};
use crate::storage::persistence::data_root_dir;
use crate::ui::glass_shell::{paint_sleeve, truncate_to_width};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::{AdaptivePalette, RECHORD_ORANGE};

pub const REPLAY_CARD_RATIO: f32 = 1.586;
pub const CURRENT_REPLAY_YEAR: i32 = 2026;
const REPLAY_SUMMARY_CTX_ID: &str = "rechord_cached_replay_summary";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayEvent {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_secs: f64,
    pub epoch_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListeningHistoryStore {
    pub events: Vec<PlayEvent>,
    #[serde(default)]
    pub seeded_from_library: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListeningPersonality {
    NightOwl,
    EarlyBird,
    GoldenHour,
    Daytime,
    AllDay,
}

impl ListeningPersonality {
    pub fn label(self) -> &'static str {
        match self {
            Self::NightOwl => "Night Owl (Late-Night Audiophile)",
            Self::EarlyBird => "Early Bird (Morning Sessions)",
            Self::GoldenHour => "Golden Hour (Evening Wind-Down)",
            Self::Daytime => "Daytime Groover",
            Self::AllDay => "All-Day Listener",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RankedEntry {
    pub key: String,
    pub subtitle: String,
    pub plays: u32,
    pub minutes: u64,
    pub sample_track_id: String,
}

#[derive(Debug, Clone)]
pub struct ReplayAnalyticsSummary {
    pub total_minutes: u64,
    pub total_plays: u32,
    pub year_2026_minutes: u64,
    pub year_2026_plays: u32,
    pub member_since_mm_yy: String,
    pub holder_name: String,
    pub top_songs: Vec<RankedEntry>,
    pub top_artists: Vec<RankedEntry>,
    pub top_albums: Vec<RankedEntry>,
    pub top_genres: Vec<(String, u32)>,
    pub monthly_2026_minutes: [u64; 12],
    pub hourly_plays: [u32; 24],
    pub personality: ListeningPersonality,
}

#[derive(Debug, Clone)]
pub struct TopPickRecommendation {
    pub badge: String,
    pub match_percent: u32,
    pub title: String,
    pub subtitle: String,
    pub reason: String,
    pub cover_key: String,
    pub tracks: Vec<TrackEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct ReplayModalState {
    pub open: bool,
    pub active_slide: usize,
}

#[derive(Debug, Default)]
pub struct ReplayUiActions {
    pub open_replay_slide: Option<usize>,
    pub play_tracks: Option<(Vec<TrackEntry>, bool)>,
    pub queue_tracks: Option<Vec<TrackEntry>>,
    pub cover_requests: Vec<(String, TrackEntry)>,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_797_700_000)
}

pub fn listening_history_path() -> PathBuf {
    data_root_dir().join("listening_history.json")
}

/// Caches the computed `ReplayAnalyticsSummary` in `egui::Context` keyed by
/// `(tracks.len(), events.len(), holder)` so both Home and Library render at 0 alloc/frame!
pub fn cached_replay_summary(
    ctx: &egui::Context,
    library: &MediaLibrary,
    history: &ListeningHistoryStore,
    holder_override: &str,
) -> Arc<ReplayAnalyticsSummary> {
    let key_sig = (
        library.tracks.len(),
        history.events.len(),
        library.tracks.iter().map(|t| u64::from(t.play_count)).sum::<u64>(),
        holder_override.trim().to_string(),
    );
    let id = egui::Id::new(REPLAY_SUMMARY_CTX_ID);
    if let Some((prev_sig, arc)) =
        ctx.data(|d| d.get_temp::<((usize, usize, u64, String), Arc<ReplayAnalyticsSummary>)>(id))
    {
        if prev_sig == key_sig {
            return arc;
        }
    }
    let built = Arc::new(compute_replay_summary(library, history, holder_override));
    ctx.data_mut(|d| d.insert_temp(id, (key_sig, Arc::clone(&built))));
    built
}

pub fn active_replay_summary(ctx: &egui::Context) -> Option<Arc<ReplayAnalyticsSummary>> {
    let id = egui::Id::new(REPLAY_SUMMARY_CTX_ID);
    ctx.data(|d| {
        d.get_temp::<((usize, usize, u64, String), Arc<ReplayAnalyticsSummary>)>(id)
            .map(|(_, arc)| arc)
    })
}

pub fn epoch_to_ymh(epoch_secs: u64) -> (i32, usize, usize) {
    let days = (epoch_secs / 86_400) as i64;
    let hour = ((epoch_secs % 86_400) / 3600) as usize;
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, (m as usize).clamp(1, 12), hour.min(23))
}

impl ListeningHistoryStore {
    pub fn load_or_seed(library: &MediaLibrary) -> Self {
        let path = listening_history_path();
        let mut store: Self = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();

        if !store.seeded_from_library {
            store.seed_from_library(library);
            let _ = store.save();
        }
        store
    }

    pub fn seed_from_library(&mut self, library: &MediaLibrary) {
        if !self.events.is_empty() {
            self.seeded_from_library = true;
            return;
        }
        let fallback_ts = now_epoch();
        for t in &library.tracks {
            if t.play_count == 0 {
                continue;
            }
            let base_ts = if t.last_played_epoch_secs > 0 {
                t.last_played_epoch_secs
            } else if t.added_epoch_secs > 0 {
                t.added_epoch_secs
            } else {
                fallback_ts
            };
            let copies = t.play_count.min(40);
            for k in 0..copies {
                self.events.push(PlayEvent {
                    track_id: t.id.clone(),
                    title: t.title.clone(),
                    artist: primary_artist_name(&t.artist).to_string(),
                    album: t.album.clone(),
                    genre: t.genre.clone(),
                    duration_secs: t.duration_secs.max(150.0),
                    epoch_secs: base_ts.saturating_sub(u64::from(k) * 3_700),
                });
            }
        }
        self.events.sort_by_key(|e| e.epoch_secs);
        self.seeded_from_library = true;
    }

    pub fn record_play(&mut self, track: &TrackEntry) {
        self.events.push(PlayEvent {
            track_id: track.id.clone(),
            title: track.title.clone(),
            artist: primary_artist_name(&track.artist).to_string(),
            album: track.album.clone(),
            genre: track.genre.clone(),
            duration_secs: if track.duration_secs > 5.0 { track.duration_secs } else { 195.0 },
            epoch_secs: now_epoch(),
        });
        if self.events.len() > 25_000 {
            let drop_n = self.events.len() - 25_000;
            self.events.drain(0..drop_n);
        }
        let _ = self.save();
    }

    pub fn save(&self) -> Result<(), String> {
        let path = listening_history_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let raw = serde_json::to_string(&self).map_err(|e| e.to_string())?;
        fs::write(path, raw).map_err(|e| e.to_string())
    }
}

pub fn compute_replay_summary(
    library: &MediaLibrary,
    history: &ListeningHistoryStore,
    holder_override: &str,
) -> ReplayAnalyticsSummary {
    let holder_name = if !holder_override.trim().is_empty()
        && !holder_override.eq_ignore_ascii_case("ReChord Listener")
    {
        holder_override.trim().to_uppercase()
    } else {
        std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "LISTENER".into())
            .trim()
            .to_uppercase()
    };

    let earliest_epoch = history
        .events
        .iter()
        .map(|e| e.epoch_secs)
        .filter(|&ts| ts > 946_684_800)
        .chain(
            library
                .tracks
                .iter()
                .map(|t| t.added_epoch_secs)
                .filter(|&ts| ts > 946_684_800),
        )
        .min()
        .unwrap_or_else(now_epoch);
    let (ey, em, _) = epoch_to_ymh(earliest_epoch);
    let member_since_mm_yy = format!("{em:02}/{:02}", ey.rem_euclid(100));

    let mut total_secs = 0.0_f64;
    let mut total_plays = 0_u32;
    let mut y26_secs = 0.0_f64;
    let mut y26_plays = 0_u32;
    let mut monthly_2026_secs = [0.0_f64; 12];
    let mut hourly_plays = [0_u32; 24];

    let mut by_song: HashMap<String, (String, String, u32, f64, String)> = HashMap::new();
    let mut by_artist: HashMap<String, (String, u32, f64, String)> = HashMap::new();
    let mut by_album: HashMap<String, (String, String, u32, f64, String)> = HashMap::new();
    let mut by_genre: BTreeMap<String, u32> = BTreeMap::new();

    if !history.events.is_empty() {
        for ev in &history.events {
            let dur = ev.duration_secs.max(30.0);
            total_plays += 1;
            total_secs += dur;
            let (yr, mo, hr) = epoch_to_ymh(ev.epoch_secs);
            hourly_plays[hr] += 1;
            if yr == CURRENT_REPLAY_YEAR {
                y26_plays += 1;
                y26_secs += dur;
                monthly_2026_secs[(mo - 1).min(11)] += dur;
            }
            let artist_clean = if ev.artist.trim().is_empty() {
                "Unknown Artist".to_string()
            } else {
                primary_artist_name(&ev.artist).to_string()
            };
            if !ev.title.trim().is_empty() {
                let skey = format!("{}|{}", ev.title.trim().to_lowercase(), artist_clean.to_lowercase());
                let entry = by_song.entry(skey).or_insert_with(|| {
                    (ev.title.trim().to_string(), artist_clean.clone(), 0, 0.0, ev.track_id.clone())
                });
                entry.2 += 1;
                entry.3 += dur;
            }
            let akey = artist_clean.to_lowercase();
            let a_entry = by_artist
                .entry(akey)
                .or_insert_with(|| (artist_clean.clone(), 0, 0.0, ev.track_id.clone()));
            a_entry.1 += 1;
            a_entry.2 += dur;

            if !ev.album.trim().is_empty()
                && !ev.album.eq_ignore_ascii_case("YouTube Music")
                && !ev.album.eq_ignore_ascii_case("ReChord PC")
            {
                let alb_key = ev.album.trim().to_lowercase();
                let alb_entry = by_album.entry(alb_key).or_insert_with(|| {
                    (ev.album.trim().to_string(), artist_clean.clone(), 0, 0.0, ev.track_id.clone())
                });
                alb_entry.2 += 1;
                alb_entry.3 += dur;
            }
            if !ev.genre.trim().is_empty() {
                *by_genre.entry(ev.genre.trim().to_string()).or_insert(0) += 1;
            }
        }
    } else {
        for t in &library.tracks {
            if t.play_count == 0 {
                continue;
            }
            let pc = t.play_count;
            let secs = t.duration_secs.max(150.0) * f64::from(pc);
            total_plays += pc;
            total_secs += secs;
            y26_plays += pc;
            y26_secs += secs;
            let artist_clean = primary_artist_name(&t.artist).to_string();
            by_song.insert(
                t.id.clone(),
                (t.title.clone(), artist_clean.clone(), pc, secs, t.id.clone()),
            );
            let ae = by_artist
                .entry(artist_clean.to_lowercase())
                .or_insert_with(|| (artist_clean.clone(), 0, 0.0, t.id.clone()));
            ae.1 += pc;
            ae.2 += secs;
            if !t.album.trim().is_empty() {
                let ale = by_album
                    .entry(t.album.to_lowercase())
                    .or_insert_with(|| (t.album.clone(), artist_clean, 0, 0.0, t.id.clone()));
                ale.2 += pc;
                ale.3 += secs;
            }
        }
    }

    let mut top_songs: Vec<RankedEntry> = by_song
        .into_values()
        .map(|(title, art, plays, secs, tid)| RankedEntry {
            key: title,
            subtitle: format!("{art} · {plays} play{}", if plays == 1 { "" } else { "s" }),
            plays,
            minutes: (secs / 60.0).round().max(1.0) as u64,
            sample_track_id: tid,
        })
        .collect();
    top_songs.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.cmp(&a.minutes)));
    top_songs.truncate(15);

    let mut top_artists: Vec<RankedEntry> = by_artist
        .into_values()
        .map(|(art, plays, secs, tid)| {
            let mins = (secs / 60.0).round().max(1.0) as u64;
            RankedEntry {
                key: art,
                subtitle: format!("{mins} min · {plays} play{}", if plays == 1 { "" } else { "s" }),
                plays,
                minutes: mins,
                sample_track_id: tid,
            }
        })
        .collect();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.cmp(&a.minutes)));
    top_artists.truncate(15);

    let mut top_albums: Vec<RankedEntry> = by_album
        .into_values()
        .map(|(alb, art, plays, secs, tid)| {
            let mins = (secs / 60.0).round().max(1.0) as u64;
            RankedEntry {
                key: alb,
                subtitle: format!("{art} · {mins} min"),
                plays,
                minutes: mins,
                sample_track_id: tid,
            }
        })
        .collect();
    top_albums.sort_by(|a, b| b.minutes.cmp(&a.minutes).then_with(|| b.plays.cmp(&a.plays)));
    top_albums.truncate(15);

    let mut top_genres: Vec<(String, u32)> = by_genre.into_iter().collect();
    top_genres.sort_by(|a, b| b.1.cmp(&a.1));
    top_genres.truncate(8);

    let night: u32 = hourly_plays[22..24].iter().sum::<u32>() + hourly_plays[0..5].iter().sum::<u32>();
    let morning: u32 = hourly_plays[5..11].iter().sum();
    let day: u32 = hourly_plays[11..17].iter().sum();
    let evening: u32 = hourly_plays[17..22].iter().sum();
    let tot_h = (night + morning + day + evening).max(1);
    let personality = if night * 100 / tot_h >= 38 {
        ListeningPersonality::NightOwl
    } else if morning * 100 / tot_h >= 36 {
        ListeningPersonality::EarlyBird
    } else if evening * 100 / tot_h >= 38 {
        ListeningPersonality::GoldenHour
    } else if day * 100 / tot_h >= 42 {
        ListeningPersonality::Daytime
    } else {
        ListeningPersonality::AllDay
    };

    let mut monthly_2026_minutes = [0_u64; 12];
    for i in 0..12 {
        monthly_2026_minutes[i] = (monthly_2026_secs[i] / 60.0).round() as u64;
    }

    ReplayAnalyticsSummary {
        total_minutes: (total_secs / 60.0).round() as u64,
        total_plays,
        year_2026_minutes: (y26_secs / 60.0).round() as u64,
        year_2026_plays: y26_plays,
        member_since_mm_yy,
        holder_name,
        top_songs,
        top_artists,
        top_albums,
        top_genres,
        monthly_2026_minutes,
        hourly_plays,
        personality,
    }
}

pub fn compute_top_picks(
    library: &MediaLibrary,
    albums: &[AlbumGroup],
    summary: &ReplayAnalyticsSummary,
) -> Vec<TopPickRecommendation> {
    if albums.is_empty() && library.tracks.is_empty() {
        return Vec::new();
    }

    let mut artist_rank_weight: HashMap<String, f32> = HashMap::new();
    for (idx, a) in summary.top_artists.iter().enumerate() {
        artist_rank_weight.insert(a.key.to_lowercase(), (18.0 - idx as f32 * 1.4).max(3.0));
    }
    let dom_genre = summary
        .top_genres
        .first()
        .map(|(g, _)| g.to_lowercase())
        .unwrap_or_default();

    let mut scored: Vec<(f32, bool, &AlbumGroup)> = albums
        .iter()
        .map(|g| {
            let art_key = primary_artist_name(&g.artist).to_lowercase();
            let art_w = artist_rank_weight.get(&art_key).copied().unwrap_or(0.0);
            let group_plays: u32 = g.tracks.iter().map(|t| t.play_count).sum();
            let fav_cnt = g.tracks.iter().filter(|t| t.favorite || t.star_rating >= 4).count() as f32;
            let hires_bonus = if g.tracks.iter().any(|t| t.is_hi_res_audio()) { 3.5 } else { 0.0 };
            let genre_bonus = if !dom_genre.is_empty()
                && g.tracks.iter().any(|t| t.genre.trim().to_lowercase() == dom_genre)
            {
                5.0
            } else {
                0.0
            };
            let is_discovery = group_plays == 0 && (art_w > 0.0 || genre_bonus > 0.0 || fav_cnt > 0.0);
            let disc_bonus = if is_discovery { 9.5 } else { 0.0 };
            let score = art_w * 2.4 + (group_plays as f32).sqrt() * 4.2 + fav_cnt * 6.0 + genre_bonus + hires_bonus + disc_bonus;
            (score, is_discovery, g)
        })
        .collect();

    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let max_score = scored.first().map(|s| s.0).unwrap_or(1.0).max(1.0);
    let mut picks = Vec::new();
    let mut seen_keys = HashSet::new();

    for (sc, is_disc, g) in scored.into_iter().take(10) {
        if !seen_keys.insert(g.cover_key()) {
            continue;
        }
        let pct = if summary.total_plays == 0 {
            88
        } else {
            (68.0 + 31.0 * (sc / max_score).clamp(0.0, 1.0)).round() as u32
        };
        let badge = if is_disc {
            "DISCOVERY PICK".to_string()
        } else if g.tracks.iter().any(|t| t.is_hi_res_audio()) {
            format!("{pct}% HI-RES TASTE MATCH")
        } else {
            format!("{pct}% TASTE MATCH")
        };
        let reason = if is_disc {
            format!("Unheard tracks matched to your {} affinity", primary_artist_name(&g.artist))
        } else if summary.total_plays > 0 {
            format!("Ranked from your {} plays & top artist taste", summary.total_plays)
        } else {
            "Curated from your local Hi-Res & Lossless library".into()
        };
        picks.push(TopPickRecommendation {
            badge,
            match_percent: pct,
            title: g.name.clone(),
            subtitle: format!("{} · {} tracks", g.artist, g.tracks.len()),
            reason,
            cover_key: g.cover_key(),
            tracks: g.tracks.clone(),
        });
    }
    picks
}

pub fn show_replay_26_pill(ui: &mut Ui, palette: &AdaptivePalette) -> bool {
    let (w, h) = (114.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let p = ui.painter();
    let ac = palette.accent;
    let fill = if resp.hovered() {
        Color32::from_rgba_unmultiplied(
            (u16::from(ac.r()) * 3 / 4).min(255) as u8,
            (u16::from(ac.g()) * 3 / 4).min(255) as u8,
            (u16::from(ac.b()) * 3 / 4).min(255) as u8,
            235,
        )
    } else {
        Color32::from_rgba_unmultiplied(ac.r() / 2 + 18, ac.g() / 2 + 22, ac.b() / 2 + 28, 220)
    };
    p.rect_filled(rect, CornerRadius::same(14), fill);
    p.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, Color32::from_white_alpha(if resp.hovered() { 95 } else { 48 })),
        egui::StrokeKind::Inside,
    );
    p.text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        "REPLAY'26",
        FontId::proportional(11.5),
        Color32::WHITE,
    );
    draw_icon(
        p,
        IconKind::Play,
        Pos2::new(rect.right() - 15.0, rect.center().y),
        5.5,
        Color32::WHITE,
    );
    resp.on_hover_text("Open Your ReChord Replay '26 Story & Listening Analytics")
        .clicked()
}

#[allow(clippy::too_many_arguments)]
fn paint_replay_wallet_card(
    p: &Painter,
    rect: Rect,
    hovered: bool,
    tint_a: Color32,
    tint_b: Color32,
    headline_value: &str,
    metric_label: &str,
    holder_name: &str,
    detail_line: &str,
    member_since: &str,
) {
    let cr = CornerRadius::same(16);
    p.rect_filled(rect, cr, tint_b);

    let glow_origin = Pos2::new(rect.left() + rect.width() * 0.68, rect.top() + rect.height() * 0.36);
    let (rx, ry) = (rect.width() * 0.78, rect.height() * 0.85);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(glow_origin, tint_a);
    let steps = 24usize;
    for i in 0..=steps {
        let a = i as f32 / steps as f32 * std::f32::consts::TAU;
        let pt = Pos2::new(
            (glow_origin.x + a.cos() * rx).clamp(rect.left() + 2.0, rect.right() - 2.0),
            (glow_origin.y + a.sin() * ry).clamp(rect.top() + 2.0, rect.bottom() - 2.0),
        );
        mesh.colored_vertex(pt, Color32::TRANSPARENT);
    }
    for i in 0..steps {
        mesh.add_triangle(0, 1 + i as u32, 2 + i as u32);
    }
    p.add(egui::Shape::mesh(mesh));

    let foot = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + rect.height() * 0.54),
        rect.max,
    );
    p.rect_filled(
        foot,
        CornerRadius { nw: 0, ne: 0, sw: 16, se: 16 },
        Color32::from_black_alpha(76),
    );
    p.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, Color32::from_white_alpha(if hovered { 68 } else { 26 })),
        egui::StrokeKind::Inside,
    );

    let (pad_x, pad_y) = (16.0, 14.0);
    p.text(
        Pos2::new(rect.left() + pad_x, rect.top() + pad_y),
        Align2::LEFT_TOP,
        "YOUR LISTENING EXPERIENCE",
        FontId::proportional(9.5),
        Color32::from_white_alpha(186),
    );
    draw_icon(
        p,
        IconKind::ReChordLogoMark,
        Pos2::new(rect.right() - pad_x - 8.0, rect.top() + pad_y + 6.0),
        8.5,
        Color32::from_white_alpha(235),
    );

    let max_val_w = (rect.width() - pad_x * 2.0).max(40.0);
    let val_font = FontId::proportional((rect.height() * 0.185).clamp(20.0, 28.0));
    let val_str = truncate_to_width(p, headline_value, val_font.clone(), max_val_w);
    let val_y = rect.top() + rect.height() * 0.41;
    p.text(
        Pos2::new(rect.left() + pad_x, val_y + 1.5),
        Align2::LEFT_TOP,
        &val_str,
        val_font.clone(),
        Color32::from_black_alpha(130),
    );
    p.text(Pos2::new(rect.left() + pad_x, val_y), Align2::LEFT_TOP, val_str, val_font, Color32::WHITE);
    p.text(
        Pos2::new(rect.left() + pad_x, val_y + (rect.height() * 0.20).clamp(22.0, 30.0)),
        Align2::LEFT_TOP,
        metric_label,
        FontId::proportional(10.0),
        Color32::from_white_alpha(168),
    );

    let foot_bot = rect.bottom() - pad_y;
    let holder_str = truncate_to_width(p, holder_name, FontId::monospace(11.5), max_val_w * 0.62);
    p.text(
        Pos2::new(rect.left() + pad_x, foot_bot - 15.0),
        Align2::LEFT_BOTTOM,
        holder_str,
        FontId::monospace(11.5),
        Color32::from_white_alpha(238),
    );
    let det_str = truncate_to_width(p, detail_line, FontId::proportional(10.5), max_val_w * 0.66);
    p.text(
        Pos2::new(rect.left() + pad_x, foot_bot),
        Align2::LEFT_BOTTOM,
        det_str,
        FontId::proportional(10.5),
        Color32::from_white_alpha(158),
    );
    p.text(
        Pos2::new(rect.right() - pad_x, foot_bot - 15.0),
        Align2::RIGHT_BOTTOM,
        "MEMBER SINCE",
        FontId::proportional(7.5),
        Color32::from_white_alpha(145),
    );
    p.text(
        Pos2::new(rect.right() - pad_x, foot_bot),
        Align2::RIGHT_BOTTOM,
        member_since,
        FontId::monospace(11.5),
        Color32::from_white_alpha(235),
    );
}

pub fn show_listening_experience_shelf(
    ui: &mut Ui,
    summary: &ReplayAnalyticsSummary,
    palette: &AdaptivePalette,
    show_header: bool,
) -> Option<usize> {
    let mut clicked_slide = None;

    if show_header {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("YOUR LISTENING EXPERIENCE")
                    .size(12.0)
                    .strong()
                    .color(Color32::from_gray(175)),
            );
            ui.add_space(8.0);
            if show_replay_26_pill(ui, palette) {
                clicked_slide = Some(0);
            }
        });
        ui.add_space(8.0);
    }

    let avail_w = ui.available_width().max(320.0);
    let gap = 12.0;
    let cols = if avail_w >= 860.0 { 4 } else { 2 };
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(180.0, 330.0);
    let card_h = (card_w / REPLAY_CARD_RATIO).clamp(114.0, 208.0);

    let top_song_val = summary.top_songs.first().map(|s| s.key.as_str()).unwrap_or("Start Listening");
    let top_song_det = summary
        .top_songs
        .first()
        .map(|s| s.subtitle.clone())
        .unwrap_or_else(|| "Play any track to begin".into());

    let top_art_val = summary.top_artists.first().map(|a| a.key.as_str()).unwrap_or("No Top Artist Yet");
    let top_art_det = summary
        .top_artists
        .first()
        .map(|a| a.subtitle.clone())
        .unwrap_or_else(|| "0 min · 0 plays".into());

    let top_alb_val = summary.top_albums.first().map(|a| a.key.as_str()).unwrap_or("No Top Album Yet");
    let top_alb_det = summary
        .top_albums
        .first()
        .map(|a| a.subtitle.clone())
        .unwrap_or_else(|| "All time".into());

    let ac = palette.accent;
    let cards = [
        (
            0usize,
            summary.total_minutes.to_string(),
            "MINUTES LISTENED",
            format!("{} plays · All time", summary.total_plays),
            Color32::from_rgba_unmultiplied(104, 128, 52, 205),
            Color32::from_rgb(24, 30, 18),
        ),
        (
            1usize,
            top_song_val.to_string(),
            "TOP SONG",
            top_song_det,
            Color32::from_rgba_unmultiplied(52, 112, 74, 205),
            Color32::from_rgb(17, 29, 22),
        ),
        (
            2usize,
            top_art_val.to_string(),
            "TOP ARTIST",
            top_art_det,
            Color32::from_rgba_unmultiplied(
                (u16::from(ac.r()) / 2 + 34).min(255) as u8,
                (u16::from(ac.g()) / 2 + 36).min(255) as u8,
                (u16::from(ac.b()) / 2 + 42).min(255) as u8,
                195,
            ),
            Color32::from_rgb(22, 24, 29),
        ),
        (
            3usize,
            top_alb_val.to_string(),
            "TOP ALBUM",
            top_alb_det,
            Color32::from_rgba_unmultiplied(84, 118, 58, 205),
            Color32::from_rgb(19, 28, 19),
        ),
    ];

    for row_chunk in cards.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (ci, (slide_idx, val, lbl, det, ca, cb)) in row_chunk.iter().enumerate() {
                if ci > 0 {
                    ui.add_space(gap);
                }
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                if rect.intersects(ui.clip_rect()) {
                    paint_replay_wallet_card(
                        ui.painter(),
                        rect,
                        resp.hovered(),
                        *ca,
                        *cb,
                        val,
                        lbl,
                        &summary.holder_name,
                        det,
                        &summary.member_since_mm_yy,
                    );
                }
                if resp.on_hover_text("Click to open ReChord Replay '26 breakdown").clicked() {
                    clicked_slide = Some(*slide_idx);
                }
            }
        });
        if cols == 2 {
            ui.add_space(gap);
        }
    }

    clicked_slide
}

pub fn show_top_picks_shelf(
    ui: &mut Ui,
    picks: &[TopPickRecommendation],
    offset: &mut usize,
    covers: &HashMap<String, TextureHandle>,
    palette: &AdaptivePalette,
    actions: &mut ReplayUiActions,
) {
    if picks.is_empty() {
        return;
    }
    let avail_w = ui.available_width().max(320.0);
    let gap = 12.0;
    let card_w = 276.0_f32;
    let n_fit = (((avail_w + gap) / (card_w + gap)).floor() as usize).max(1).min(picks.len());
    let max_off = picks.len().saturating_sub(n_fit);
    *offset = (*offset).min(max_off);

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("TOP PICKS FOR YOU · TASTE ENGINE")
                .size(12.0)
                .strong()
                .color(Color32::from_gray(175)),
        );
        if max_off > 0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::ui::round_glass_button(ui, "tp_next", true, "›", "Next picks") {
                    *offset = if *offset < max_off { *offset + 1 } else { 0 };
                }
                ui.add_space(4.0);
                if crate::ui::round_glass_button(ui, "tp_prev", true, "‹", "Previous picks") {
                    *offset = if *offset > 0 { *offset - 1 } else { max_off };
                }
            });
        }
    });
    ui.add_space(6.0);

    let unfolding = crate::ui::glass_shell::are_unfolding_sleeves_enabled(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, pick) in picks.iter().skip(*offset).take(n_fit).enumerate() {
            if i > 0 {
                ui.add_space(gap);
            }
            let (card, resp) = ui.allocate_exact_size(Vec2::new(card_w, 116.0), Sense::click());
            let p = ui.painter();
            crate::ui::glass_shell::paint_glass_painter(
                p,
                card,
                12.0,
                crate::ui::glass_renderer::GlassTier::Card,
                resp.hovered(),
            );
            let art_side = 92.0;
            let sleeve = Rect::from_min_size(card.min + Vec2::new(12.0, 12.0), Vec2::splat(art_side));
            let cov_id = covers.get(&pick.cover_key).map(|t| t.id());
            if cov_id.is_none() {
                if let Some(first_tr) = pick.tracks.first() {
                    if actions.cover_requests.len() < 8
                        && !actions.cover_requests.iter().any(|(k, _)| k == &pick.cover_key)
                    {
                        actions.cover_requests.push((pick.cover_key.clone(), first_tr.clone()));
                    }
                }
            }
            paint_sleeve(
                p,
                sleeve,
                cov_id,
                &pick.title.chars().next().unwrap_or('R').to_string(),
                RECHORD_ORANGE.gamma_multiply(0.85),
                Color32::from_rgb(38, 46, 68),
                palette,
            );

            let tx = if unfolding {
                sleeve.right() + art_side / 3.0 + 10.0
            } else {
                sleeve.right() + 12.0
            };
            let text_w = (card.right() - 10.0 - tx).max(32.0);

            let badge_galley = p.layout_no_wrap(
                pick.badge.clone(),
                FontId::proportional(8.5),
                Color32::from_rgb(150, 236, 178),
            );
            let pill_r = Rect::from_min_size(
                Pos2::new(tx, card.top() + 12.0),
                Vec2::new((badge_galley.size().x + 12.0).min(text_w), 18.0),
            );
            p.rect_filled(pill_r, CornerRadius::same(9), Color32::from_rgba_unmultiplied(24, 54, 38, 220));
            p.rect_stroke(pill_r, CornerRadius::same(9), Stroke::new(1.0, Color32::from_rgb(64, 138, 96)), egui::StrokeKind::Inside);
            p.text(
                pill_r.center(),
                Align2::CENTER_CENTER,
                truncate_to_width(p, &pick.badge, FontId::proportional(8.5), pill_r.width() - 6.0),
                FontId::proportional(8.5),
                Color32::from_rgb(150, 236, 178),
            );

            p.text(
                Pos2::new(tx, card.top() + 36.0),
                Align2::LEFT_TOP,
                truncate_to_width(p, &pick.title, FontId::proportional(14.0), text_w),
                FontId::proportional(14.0),
                Color32::WHITE,
            );
            p.text(
                Pos2::new(tx, card.top() + 56.0),
                Align2::LEFT_TOP,
                truncate_to_width(p, &pick.subtitle, FontId::proportional(11.0), text_w),
                FontId::proportional(11.0),
                Color32::from_gray(185),
            );
            p.text(
                Pos2::new(tx, card.top() + 76.0),
                Align2::LEFT_TOP,
                truncate_to_width(p, &pick.reason, FontId::proportional(10.0), text_w),
                FontId::proportional(10.0),
                Color32::from_gray(140),
            );

            if resp.clicked() {
                actions.play_tracks = Some((pick.tracks.clone(), false));
            }
        }
    });
}

pub fn show_replay_26_modal(
    ctx: &egui::Context,
    state: &mut ReplayModalState,
    summary: &ReplayAnalyticsSummary,
    library: &MediaLibrary,
    palette: &AdaptivePalette,
) -> Option<Vec<TrackEntry>> {
    if !state.open {
        return None;
    }
    let mut play_replay_mix: Option<Vec<TrackEntry>> = None;

    egui::Window::new("ReChord Replay '26")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(560.0, 620.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(22))
                .inner_margin(Margin::ZERO),
        )
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 22, Margin::same(20), |ui| {
                ui.horizontal(|ui| {
                    draw_icon(
                        ui.painter(),
                        IconKind::ReChordLogoMark,
                        Pos2::new(ui.cursor().min.x + 11.0, ui.cursor().min.y + 12.0),
                        10.0,
                        palette.accent,
                    );
                    ui.add_space(26.0);
                    ui.label(
                        egui::RichText::new(format!("ReChord Replay '{} · Your Listening Story", CURRENT_REPLAY_YEAR % 100))
                            .size(19.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("Done").corner_radius(CornerRadius::same(12))).clicked() {
                            state.open = false;
                        }
                    });
                });

                ui.add_space(10.0);
                let tabs = ["Overview '26", "Top Songs", "Top Artists", "Top Albums & Genres", "Clock & Months"];
                ui.horizontal_wrapped(|ui| {
                    for (idx, t_lbl) in tabs.iter().enumerate() {
                        let active = state.active_slide == idx;
                        let btn = egui::Button::new(
                            egui::RichText::new(*t_lbl)
                                .size(12.0)
                                .strong()
                                .color(if active { Color32::from_rgb(12, 14, 18) } else { Color32::from_gray(200) }),
                        )
                        .fill(if active { palette.accent } else { Color32::from_white_alpha(16) })
                        .corner_radius(CornerRadius::same(12));
                        if ui.add(btn).clicked() {
                            state.active_slide = idx;
                        }
                    }
                });

                ui.add_space(12.0);
                egui::ScrollArea::vertical().max_height(445.0).show(ui, |ui| {
                    match state.active_slide {
                        0 => {
                            let (card_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
                            paint_replay_wallet_card(
                                ui.painter(),
                                card_r,
                                false,
                                Color32::from_rgba_unmultiplied(92, 132, 56, 220),
                                Color32::from_rgb(20, 27, 18),
                                &format!("{} min · {} plays", summary.total_minutes, summary.total_plays),
                                &format!("REPLAY '{} SUMMARY · {}", CURRENT_REPLAY_YEAR % 100, summary.personality.label().to_uppercase()),
                                &summary.holder_name,
                                &format!(
                                    "#1 Artist: {} · #1 Song: {}",
                                    summary.top_artists.first().map(|a| a.key.as_str()).unwrap_or("—"),
                                    summary.top_songs.first().map(|s| s.key.as_str()).unwrap_or("—"),
                                ),
                                &summary.member_since_mm_yy,
                            );
                            ui.add_space(12.0);
                            crate::ui::glass_shell::show_glass_frame(ui, 14, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::same(14), None, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(egui::RichText::new(format!("Listening Personality: {}", summary.personality.label())).size(14.5).strong().color(palette.accent));
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(format!(
                                    "2026 Listening: {} minutes across {} plays · All-Time: {} minutes across {} plays.",
                                    summary.year_2026_minutes, summary.year_2026_plays, summary.total_minutes, summary.total_plays
                                )).size(12.5).color(Color32::from_gray(205)));
                            });
                        }
                        1 => {
                            if summary.top_songs.is_empty() {
                                ui.label(egui::RichText::new("Play songs from your library or YouTube Music to build your Replay '26 Top Songs chart.").color(Color32::from_gray(170)));
                            }
                            for (i, s) in summary.top_songs.iter().enumerate() {
                                crate::ui::glass_shell::show_glass_frame(ui, 10, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::symmetric(12, 8), None, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(format!("#{:02}", i + 1)).monospace().strong().color(palette.accent));
                                        ui.add_space(6.0);
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new(&s.key).size(13.5).strong().color(Color32::WHITE));
                                            ui.label(egui::RichText::new(format!("{} · {} min", s.subtitle, s.minutes)).size(11.0).color(Color32::from_gray(165)));
                                        });
                                    });
                                });
                                ui.add_space(5.0);
                            }
                        }
                        2 => {
                            if summary.top_artists.is_empty() {
                                ui.label(egui::RichText::new("No artist plays recorded yet.").color(Color32::from_gray(170)));
                            }
                            for (i, a) in summary.top_artists.iter().enumerate() {
                                crate::ui::glass_shell::show_glass_frame(ui, 10, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::symmetric(12, 8), None, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(format!("#{:02}", i + 1)).monospace().strong().color(palette.accent));
                                        ui.add_space(6.0);
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new(&a.key).size(14.0).strong().color(Color32::WHITE));
                                            ui.label(egui::RichText::new(&a.subtitle).size(11.0).color(Color32::from_gray(165)));
                                        });
                                    });
                                });
                                ui.add_space(5.0);
                            }
                        }
                        3 => {
                            ui.label(egui::RichText::new("Top Albums").size(14.0).strong().color(Color32::WHITE));
                            ui.add_space(4.0);
                            for (i, alb) in summary.top_albums.iter().take(8).enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format!("#{}", i + 1)).monospace().color(palette.accent));
                                    ui.label(egui::RichText::new(&alb.key).strong().color(Color32::WHITE));
                                    ui.label(egui::RichText::new(format!("— {}", alb.subtitle)).size(11.5).color(Color32::from_gray(165)));
                                });
                            }
                            if !summary.top_genres.is_empty() {
                                ui.add_space(12.0);
                                ui.label(egui::RichText::new("Top Genres").size(14.0).strong().color(Color32::WHITE));
                                ui.add_space(4.0);
                                let max_g = summary.top_genres.first().map(|g| g.1).unwrap_or(1).max(1);
                                for (g, cnt) in &summary.top_genres {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(format!("{g:<18}")).monospace().size(12.0).color(Color32::from_gray(210)));
                                        let bar_w = 220.0 * (*cnt as f32 / max_g as f32);
                                        let (br, _) = ui.allocate_exact_size(Vec2::new(bar_w.max(6.0), 10.0), Sense::hover());
                                        ui.painter().rect_filled(br, CornerRadius::same(5), palette.accent);
                                        ui.label(egui::RichText::new(format!("{cnt} plays")).size(11.0).color(Color32::from_gray(160)));
                                    });
                                }
                            }
                        }
                        _ => {
                            let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
                            ui.label(egui::RichText::new(format!("{CURRENT_REPLAY_YEAR} Month-by-Month Minutes")).size(14.0).strong().color(Color32::WHITE));
                            ui.add_space(6.0);
                            let max_m = summary.monthly_2026_minutes.iter().copied().max().unwrap_or(1).max(1);
                            for (mi, m_lbl) in months.iter().enumerate() {
                                let mins = summary.monthly_2026_minutes[mi];
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(*m_lbl).monospace().size(11.5).color(Color32::from_gray(190)));
                                    let bw = 280.0 * (mins as f32 / max_m as f32);
                                    let (br, _) = ui.allocate_exact_size(Vec2::new(bw.max(4.0), 10.0), Sense::hover());
                                    ui.painter().rect_filled(br, CornerRadius::same(5), palette.accent);
                                    ui.label(egui::RichText::new(format!("{mins} min")).size(11.0).color(Color32::from_gray(160)));
                                });
                            }
                        }
                    }
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let has_tracks = !library.tracks.is_empty();
                    if ui
                        .add_enabled(
                            has_tracks,
                            egui::Button::new(
                                egui::RichText::new(format!("▶  Play My Replay '{} Mix", CURRENT_REPLAY_YEAR % 100))
                                    .strong()
                                    .color(Color32::from_rgb(12, 14, 18)),
                            )
                            .fill(palette.accent)
                            .corner_radius(CornerRadius::same(12)),
                        )
                        .clicked()
                    {
                        let mut mix: Vec<TrackEntry> = library.tracks.clone();
                        mix.sort_by(|a, b| {
                            b.play_count
                                .cmp(&a.play_count)
                                .then_with(|| b.favorite.cmp(&a.favorite))
                                .then_with(|| b.last_played_epoch_secs.cmp(&a.last_played_epoch_secs))
                        });
                        mix.truncate(25);
                        if !mix.is_empty() {
                            play_replay_mix = Some(mix);
                            state.open = false;
                        }
                    }
                });
            });
        });

    play_replay_mix
}
