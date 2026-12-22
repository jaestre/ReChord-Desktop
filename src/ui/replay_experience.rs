//! ReChord Android 1:1 "Your Listening Experience" Wallet Cards, Replay '26 Story
//! Dashboard, and Taste-Ranked "Top Picks for You" Recommendation Engine.
//!
//! Zero-stutter design (mirrors Android `ReplayCard.kt` `animated = false`):
//! - Every card background is a pure static artwork-tinted gradient + scrim mesh
//!   with zero offscreen FBO passes and zero continuous repaint requests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
    pub slide_elapsed_secs: f32,
    pub paused: bool,
    pub selected_year: i32,
    pub muted: bool,
    pub share_feedback: Option<(String, f64)>,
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

#[derive(Debug)]
struct TrustedClockState {
    anchor_net_utc: Option<u64>,
    anchor_instant: Instant,
    fetch_started: bool,
}

static TRUSTED_CLOCK: OnceLock<Mutex<TrustedClockState>> = OnceLock::new();

fn trusted_clock_lock() -> &'static Mutex<TrustedClockState> {
    TRUSTED_CLOCK.get_or_init(|| {
        let persisted = crate::storage::secure_vault::load_vault().last_verified_net_utc;
        Mutex::new(TrustedClockState {
            anchor_net_utc: if persisted > 1_700_000_000 { Some(persisted) } else { None },
            anchor_instant: Instant::now(),
            fetch_started: false,
        })
    })
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Parses an RFC-7231 HTTP `Date` header (e.g. `"Tue, 22 Dec 2026 19:23:00 GMT"`) into UTC Unix seconds.
pub fn parse_http_date_to_epoch(raw: &str) -> Option<u64> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let day: u32 = parts[1].parse().ok()?;
    let month: u32 = match parts[2] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i32 = parts[3].parse().ok()?;
    let hms: Vec<&str> = parts[4].split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let hr: u64 = hms[0].parse().ok()?;
    let mn: u64 = hms[1].parse().ok()?;
    let sc: u64 = hms[2].parse().ok()?;
    if !(1..=31).contains(&day) || !(2020..=2100).contains(&year) || hr > 23 || mn > 59 || sc > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hr * 3600 + mn * 60 + sc)
}

fn fetch_trusted_network_utc() -> Option<u64> {
    let endpoints = [
        "https://www.google.com/generate_204",
        "https://1.1.1.1/",
        "https://music.youtube.com/",
    ];
    for url in endpoints {
        let resp_opt = match ureq::head(url).timeout(Duration::from_secs(3)).call() {
            Ok(r) => Some(r),
            Err(ureq::Error::Status(_, r)) => Some(r),
            Err(_) => None,
        };
        if let Some(resp) = resp_opt {
            if let Some(date_hdr) = resp.header("Date").or_else(|| resp.header("date")) {
                if let Some(ts) = parse_http_date_to_epoch(date_hdr) {
                    return Some(ts);
                }
            }
        }
    }
    None
}

/// Spawns a one-shot non-blocking HTTPS `Date` header check per session to anchor UTC time
/// inside the OS-protected vault (`SecureSecrets::last_verified_net_utc`), preventing local
/// clock-roll-forward exploits from prematurely unlocking future Recap years.
pub fn ensure_network_clock_verified() {
    let should_spawn = {
        let mut st = trusted_clock_lock().lock().unwrap_or_else(|e| e.into_inner());
        if st.fetch_started {
            false
        } else {
            st.fetch_started = true;
            true
        }
    };
    if !should_spawn {
        return;
    }
    std::thread::spawn(|| {
        if let Some(net_utc) = fetch_trusted_network_utc() {
            let mut should_save = false;
            {
                let mut st = trusted_clock_lock().lock().unwrap_or_else(|e| e.into_inner());
                let prev = st.anchor_net_utc.unwrap_or(0);
                if net_utc >= prev {
                    st.anchor_net_utc = Some(net_utc);
                    st.anchor_instant = Instant::now();
                    if net_utc.saturating_sub(prev) >= 3600 {
                        should_save = true;
                    }
                }
            }
            if should_save {
                let mut vault = crate::storage::secure_vault::load_vault();
                if net_utc > vault.last_verified_net_utc {
                    vault.last_verified_net_utc = net_utc;
                    let _ = crate::storage::secure_vault::save_vault(&vault);
                }
            }
        }
    });
}

/// Pure, testable tamper-resistant year resolution:
/// 1. Device system time (`local_utc`) is checked first.
/// 2. If `local_utc` claims a year `> CURRENT_REPLAY_YEAR` (`>= 2027`), unlocking that year
///    requires a trusted HTTPS/vault UTC anchor (`verified_net_utc`) that has actually reached
///    that year (within a 12-hour timezone/skew tolerance); advancing the OS clock forward
///    online or offline cannot bypass this gate.
pub fn resolve_tamper_resistant_year(local_utc: u64, verified_net_utc: Option<u64>) -> i32 {
    let (local_yr, _, _) = epoch_to_ymh(local_utc);
    let clamped_local = local_yr.max(CURRENT_REPLAY_YEAR);
    if clamped_local <= CURRENT_REPLAY_YEAR {
        return CURRENT_REPLAY_YEAR;
    }
    let Some(net_utc) = verified_net_utc else {
        return CURRENT_REPLAY_YEAR;
    };
    let trusted_ceiling = net_utc.saturating_add(43_200);
    let effective_utc = local_utc.min(trusted_ceiling);
    let (trusted_yr, _, _) = epoch_to_ymh(effective_utc);
    trusted_yr.max(CURRENT_REPLAY_YEAR)
}

/// Resolves the verified live Replay year (checks system clock first, defended against
/// OS clock roll-forward spoofing via HTTPS `Date` header + DPAPI-sealed monotonic anchor).
pub fn active_replay_year() -> i32 {
    let local_utc = now_epoch();
    let verified_net = {
        let st = trusted_clock_lock().lock().unwrap_or_else(|e| e.into_inner());
        st.anchor_net_utc
            .map(|a| a.saturating_add(st.anchor_instant.elapsed().as_secs()))
    };
    resolve_tamper_resistant_year(local_utc, verified_net)
}

/// Returns all Replay years legitimately unlocked up to today (never includes future years).
pub fn available_replay_years() -> Vec<i32> {
    let max_yr = active_replay_year();
    (CURRENT_REPLAY_YEAR..=max_yr).collect()
}

/// Paints a smooth vertical gradient strictly clipped to a rounded rectangle (zero corner bleed).
fn paint_rounded_vertical_gradient(
    p: &Painter,
    rect: Rect,
    radius: f32,
    top_col: Color32,
    bot_col: Color32,
) {
    let r = radius.clamp(0.0, (rect.width() * 0.5).min(rect.height() * 0.5));
    let h = rect.height().max(1.0);
    let color_at_y = |y: f32| -> Color32 {
        let t = ((y - rect.top()) / h).clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
        };
        Color32::from_rgba_unmultiplied(
            lerp(top_col.r(), bot_col.r()),
            lerp(top_col.g(), bot_col.g()),
            lerp(top_col.b(), bot_col.b()),
            lerp(top_col.a(), bot_col.a()),
        )
    };

    const ARC_STEPS: usize = 12;
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -std::f32::consts::FRAC_PI_2, 0.0_f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0_f32, std::f32::consts::FRAC_PI_2),
        (Pos2::new(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (Pos2::new(rect.left() + r, rect.top() + r), std::f32::consts::PI, 1.5 * std::f32::consts::PI),
    ];

    let mut mesh = egui::Mesh::default();
    let center = rect.center();
    mesh.colored_vertex(center, color_at_y(center.y));

    for (cc, a0, a1) in corners {
        for step in 0..=ARC_STEPS {
            let frac = step as f32 / ARC_STEPS as f32;
            let ang = a0 + (a1 - a0) * frac;
            let pt = Pos2::new(cc.x + ang.cos() * r, cc.y + ang.sin() * r);
            mesh.colored_vertex(pt, color_at_y(pt.y));
        }
    }

    let perimeter_count = (mesh.vertices.len().saturating_sub(1)) as u32;
    if perimeter_count >= 3 {
        for i in 0..perimeter_count {
            let v1 = 1 + i;
            let v2 = 1 + ((i + 1) % perimeter_count);
            mesh.add_triangle(0, v1, v2);
        }
        p.add(egui::Shape::mesh(mesh));
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month_1_to_12: usize) -> usize {
    match month_1_to_12 {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(year) { 29 } else { 28 },
        _ => 30,
    }
}

fn epoch_to_ymd_h(epoch_secs: u64) -> (i32, usize, usize, usize) {
    let days = (epoch_secs / 86_400) as i64;
    let hr = ((epoch_secs % 86_400) / 3600) as usize;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as usize;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as usize;
    let yr = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (yr, m.clamp(1, 12), d.clamp(1, 31), hr.min(23))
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
    ensure_network_clock_verified();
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
    let yr_short = active_replay_year().rem_euclid(100);
    let pill_label = format!("REPLAY'{yr_short:02}");
    p.text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        &pill_label,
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

fn cached_wallet_aura_tex(ctx: &egui::Context) -> egui::TextureId {
    let key = egui::Id::new("rechord_wallet_aura_tex_v2");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex.id();
    }
    // 160x100 smooth upper-right Gaussian radial aura strictly masked to rounded corners (zero bleed, zero flat discs!).
    let (w, h) = (160usize, 100usize);
    let cr_px = 10.0_f32;
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    for y in 0..h {
        let ny = (y as f32 + 0.5) / h as f32;
        for x in 0..w {
            let nx = (x as f32 + 0.5) / w as f32;
            // Signed distance to rounded rectangle so aura NEVER bleeds outside rounded corners.
            let qx = (x as f32 + 0.5 - w as f32 * 0.5).abs() - (w as f32 * 0.5 - cr_px);
            let qy = (y as f32 + 0.5 - h as f32 * 0.5).abs() - (h as f32 * 0.5 - cr_px);
            let sdf = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - cr_px;
            let corner_aa = (0.5 - sdf).clamp(0.0, 1.0);
            if corner_aa <= 0.001 {
                continue;
            }
            // Exact smooth off-center atmospheric wash matching `preview_ListeningExperience_v2_HiFiPass.png`.
            let dx = (nx - 0.84) / 0.70;
            let dy = (ny - 0.22) / 0.85;
            let glow = (-(dx * dx + dy * dy) * 1.9).exp();
            let sweep = (nx * 0.55 + (1.0 - ny) * 0.45).clamp(0.0, 1.0);
            let intensity = (glow * 0.82 + sweep * 0.18).clamp(0.0, 1.0) * corner_aa;
            let a = (intensity * 255.0).round().clamp(0.0, 255.0) as u8;
            pixels[y * w + x] = Color32::from_rgba_unmultiplied(255, 255, 255, a);
        }
    }
    let img = egui::ColorImage { size: [w, h], pixels };
    let handle = ctx.load_texture("rechord_wallet_aura_v2", img, egui::TextureOptions::LINEAR);
    let id = handle.id();
    ctx.data_mut(|d| d.insert_temp(key, handle));
    id
}

#[allow(clippy::too_many_arguments)]
fn paint_replay_wallet_card(
    p: &Painter,
    rect: Rect,
    hovered: bool,
    card_accent: Color32,
    theme_t: crate::ui::theme::UiThemeTokens,
    kicker: &str,
    motif_kind: u8,
    headline_value: &str,
    metric_label: &str,
    holder_name: &str,
    detail_line: &str,
    member_since: &str,
) {
    let cr_f = 18.0_f32;
    let cr = CornerRadius::same(18);
    let is_amoled = matches!(theme_t.mode, crate::storage::persistence::ThemeMode::Dark);

    // 1. Theme-native base card surface (matches `preview_ListeningExperience_v2_HiFiPass.png` for all 4 themes).
    let base_fill = if theme_t.is_glass {
        Color32::from_rgba_unmultiplied(18, 21, 29, 174)
    } else if theme_t.is_light {
        Color32::from_rgb(255, 255, 255)
    } else if is_amoled {
        Color32::from_rgb(17, 17, 20)
    } else {
        Color32::from_rgb(15, 23, 41)
    };
    p.rect_filled(rect, cr, base_fill);

    // 2. Silky GPU-filtered upper-right Gaussian radial aura (strictly inside rounded rect, ZERO flat circles, ZERO bleed!).
    let aura_tex = cached_wallet_aura_tex(p.ctx());
    let aura_alpha: u8 = if theme_t.is_light {
        40
    } else if is_amoled {
        48
    } else if theme_t.is_glass {
        86
    } else {
        70
    };
    p.image(
        aura_tex,
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::from_rgba_unmultiplied(card_accent.r(), card_accent.g(), card_accent.b(), aura_alpha),
    );

    // 3. Recessed footer geometry & upper-body-only clip rect (so motifs NEVER overlap the footer or leak past rounded edges!).
    let foot_h = 48.0_f32.min(rect.height() * 0.30);
    let foot = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - foot_h), rect.max);
    let upper_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.top() + 4.0),
        Pos2::new(rect.right() - 4.0, foot.top() - 1.0),
    );
    let motif_p = p.with_clip_rect(upper_clip);
    let motif_col = Color32::from_rgba_unmultiplied(
        card_accent.r(),
        card_accent.g(),
        card_accent.b(),
        if theme_t.is_light { 58 } else if is_amoled { 48 } else { 64 },
    );
    let motif_soft = Color32::from_rgba_unmultiplied(
        card_accent.r(),
        card_accent.g(),
        card_accent.b(),
        if theme_t.is_light { 26 } else { 24 },
    );
    match motif_kind {
        0 => {
            // 01 · LISTENING TIME: rising acoustic EQ spectrum bars.
            let bars = [0.22_f32, 0.38, 0.62, 0.45, 0.78, 0.92, 0.58, 0.72, 0.42, 0.65, 0.32, 0.48];
            let base_y = foot.top() - 7.0;
            let bar_w = 4.2_f32;
            let step = 8.4_f32;
            let start_x = rect.right() - 16.0 - bars.len() as f32 * step;
            for (i, hf) in bars.iter().enumerate() {
                let bx = start_x + i as f32 * step;
                let bh = (rect.height() * 0.40) * hf;
                let fade = 0.25 + 0.75 * (i as f32 / (bars.len() - 1) as f32);
                let col = Color32::from_rgba_unmultiplied(
                    motif_col.r(),
                    motif_col.g(),
                    motif_col.b(),
                    (motif_col.a() as f32 * fade) as u8,
                );
                motif_p.rect_filled(
                    Rect::from_min_max(Pos2::new(bx, base_y - bh), Pos2::new(bx + bar_w, base_y)),
                    CornerRadius::same(2),
                    col,
                );
            }
        }
        1 => {
            // 02 · TOP SONG: cropped vinyl grooves + minimal tonearm line.
            let vc = Pos2::new(rect.right() - 10.0, rect.top() + (foot.top() - rect.top()) * 0.56);
            for (rr, hi) in [(16.0_f32, true), (34.0, true), (48.0, false), (62.0, false), (76.0, true)] {
                motif_p.circle_stroke(vc, rr, Stroke::new(if hi { 1.4 } else { 1.0 }, if hi { motif_col } else { motif_soft }));
            }
            let tip = Pos2::new(rect.right() - 42.0, rect.top() + 86.0);
            motif_p.line_segment([Pos2::new(rect.right() - 20.0, rect.top() + 26.0), tip], Stroke::new(1.5, motif_col));
            motif_p.circle_filled(tip, 2.2, motif_col);
        }
        2 => {
            // 03 · TOP ARTIST: twin interlocking tape-reel spools.
            for (ox, oy, rr) in [(-20.0_f32, -16.0, 42.0), (-68.0, 22.0, 36.0)] {
                let rc = Pos2::new(rect.right() + ox, rect.top() + (foot.top() - rect.top()) * 0.52 + oy);
                motif_p.circle_stroke(rc, rr, Stroke::new(1.4, motif_col));
                motif_p.circle_stroke(rc, rr * 0.68, Stroke::new(1.0, motif_soft));
                motif_p.circle_stroke(rc, rr * 0.22, Stroke::new(1.3, motif_col));
            }
        }
        _ => {
            // 04 · TOP ALBUM: minimalist album sleeve with peeking vinyl disc.
            let sz = (rect.height() * 0.36).clamp(48.0, 66.0);
            let sr = Rect::from_min_size(Pos2::new(rect.right() - sz - 28.0, rect.top() + 44.0), Vec2::splat(sz));
            let dc = Pos2::new(sr.right() - sz * 0.06, sr.center().y);
            motif_p.circle_stroke(dc, sz * 0.44, Stroke::new(1.4, motif_col));
            motif_p.circle_stroke(dc, sz * 0.26, Stroke::new(1.0, motif_soft));
            motif_p.rect_filled(sr, CornerRadius::same(7), Color32::from_rgba_unmultiplied(motif_soft.r(), motif_soft.g(), motif_soft.b(), 14));
            motif_p.rect_stroke(sr, CornerRadius::same(7), Stroke::new(1.4, motif_col), egui::StrokeKind::Inside);
        }
    }

    // 4. Clean subtle recessed footer band + crisp divider hairline.
    let foot_fill = if theme_t.is_light {
        Color32::from_rgba_unmultiplied(238, 242, 248, 210)
    } else if theme_t.is_glass {
        Color32::from_rgba_unmultiplied(8, 10, 16, 86)
    } else if is_amoled {
        Color32::from_rgba_unmultiplied(255, 255, 255, 9)
    } else {
        Color32::from_rgba_unmultiplied(8, 14, 26, 95)
    };
    let div_col = if theme_t.is_light {
        Color32::from_rgba_unmultiplied(210, 217, 228, 200)
    } else if theme_t.is_glass {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    } else if is_amoled {
        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
    } else {
        Color32::from_rgba_unmultiplied(120, 150, 210, 38)
    };
    p.rect_filled(foot, CornerRadius { nw: 0, ne: 0, sw: 18, se: 18 }, foot_fill);
    p.line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, div_col));

    // 5. Tactile top-left theme-accent spine + top-right circular ReChord emblem badge.
    p.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.top() + 17.0), Vec2::new(3.5, 22.0)),
        CornerRadius::same(2),
        card_accent,
    );
    let badge_c = Pos2::new(rect.right() - 24.0, rect.top() + 26.0);
    let badge_bg = if theme_t.is_light {
        Color32::from_rgb(234, 239, 247)
    } else if theme_t.is_glass {
        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
    } else if is_amoled {
        Color32::from_rgb(32, 32, 38)
    } else {
        Color32::from_rgba_unmultiplied(28, 42, 72, 235)
    };
    p.circle_filled(badge_c, 13.0, badge_bg);
    p.circle_stroke(badge_c, 13.0, Stroke::new(1.0, theme_t.border));
    draw_icon(p, IconKind::ReChordLogoMark, badge_c, 8.0, theme_t.text_primary);

    // 6. Outer border + subtle theme-tinted top rim highlight.
    p.rect_stroke(
        rect,
        cr,
        Stroke::new(if hovered { 1.6 } else { 1.0 }, if hovered { card_accent } else { theme_t.border }),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [Pos2::new(rect.left() + cr_f, rect.top() + 1.0), Pos2::new(rect.right() - cr_f, rect.top() + 1.0)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(card_accent.r(), card_accent.g(), card_accent.b(), if is_amoled { 64 } else { 115 })),
    );

    let pad_x = 18.0_f32;
    let max_val_w = (rect.width() - pad_x * 2.0).max(40.0);
    p.text(
        Pos2::new(rect.left() + 22.0, rect.top() + 21.0),
        Align2::LEFT_TOP,
        kicker,
        FontId::proportional(9.5),
        theme_t.text_muted,
    );

    let val_font = FontId::proportional((rect.height() * 0.185).clamp(20.0, 28.0));
    let val_str = truncate_to_width(p, headline_value, val_font.clone(), max_val_w);
    let val_y = rect.top() + rect.height() * 0.38;
    p.text(Pos2::new(rect.left() + pad_x, val_y), Align2::LEFT_TOP, val_str, val_font, theme_t.text_primary);
    p.text(
        Pos2::new(rect.left() + pad_x, val_y + (rect.height() * 0.20).clamp(22.0, 30.0)),
        Align2::LEFT_TOP,
        metric_label,
        FontId::proportional(10.0),
        theme_t.text_muted,
    );

    let foot_bot = rect.bottom() - 11.0;
    p.text(
        Pos2::new(rect.left() + pad_x, foot_bot - 15.0),
        Align2::LEFT_BOTTOM,
        truncate_to_width(p, holder_name, FontId::monospace(11.5), max_val_w * 0.62),
        FontId::monospace(11.5),
        theme_t.text_primary,
    );
    p.text(
        Pos2::new(rect.left() + pad_x, foot_bot),
        Align2::LEFT_BOTTOM,
        truncate_to_width(p, detail_line, FontId::proportional(10.5), max_val_w * 0.66),
        FontId::proportional(10.5),
        theme_t.text_secondary,
    );
    p.text(
        Pos2::new(rect.right() - pad_x, foot_bot - 15.0),
        Align2::RIGHT_BOTTOM,
        "MEMBER SINCE",
        FontId::proportional(7.5),
        theme_t.text_muted,
    );
    p.text(
        Pos2::new(rect.right() - pad_x, foot_bot),
        Align2::RIGHT_BOTTOM,
        member_since,
        FontId::monospace(11.5),
        theme_t.text_primary,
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

    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let base_ac = theme_t.accent;
    let is_amoled = matches!(theme_t.mode, crate::storage::persistence::ThemeMode::Dark);
    let shift_accent = |deg_shift: f32| -> Color32 {
        let (r, g, b) = (base_ac.r() as f32 / 255.0, base_ac.g() as f32 / 255.0, base_ac.b() as f32 / 255.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let d = max_c - min_c;
        let mut h = if d < 1e-4 {
            0.0
        } else if (max_c - r).abs() < 1e-4 {
            ((g - b) / d).rem_euclid(6.0) / 6.0
        } else if (max_c - g).abs() < 1e-4 {
            ((b - r) / d + 2.0) / 6.0
        } else {
            ((r - g) / d + 4.0) / 6.0
        };
        let mut s = if max_c > 1e-4 { d / max_c } else { 0.0 };
        let v = if theme_t.is_light { (max_c * 0.88).clamp(0.32, 0.86) } else { max_c.clamp(0.45, 0.96) };
        h = (h + deg_shift / 360.0).rem_euclid(1.0);
        if is_amoled {
            s *= 0.28;
        }
        let h6 = h * 6.0;
        let i = h6.floor() as i32;
        let f = h6 - i as f32;
        let p_c = v * (1.0 - s);
        let q_c = v * (1.0 - f * s);
        let t_c = v * (1.0 - (1.0 - f) * s);
        let (nr, ng, nb) = match i.rem_euclid(6) {
            0 => (v, t_c, p_c),
            1 => (q_c, v, p_c),
            2 => (p_c, v, t_c),
            3 => (p_c, q_c, v),
            4 => (t_c, p_c, v),
            _ => (v, p_c, q_c),
        };
        Color32::from_rgb((nr * 255.0).round() as u8, (ng * 255.0).round() as u8, (nb * 255.0).round() as u8)
    };

    let cards = [
        (0usize, "01 · LISTENING TIME", 0u8, summary.total_minutes.to_string(), "MINUTES LISTENED", format!("{} plays · All time", summary.total_plays), shift_accent(-18.0)),
        (1usize, "02 · TOP SONG",       1u8, top_song_val.to_string(),          "TOP SONG",         top_song_det,                                       shift_accent(0.0)),
        (2usize, "03 · TOP ARTIST",     2u8, top_art_val.to_string(),           "TOP ARTIST",       top_art_det,                                        shift_accent(18.0)),
        (3usize, "04 · TOP ALBUM",      3u8, top_alb_val.to_string(),           "TOP ALBUM",        top_alb_det,                                        shift_accent(34.0)),
    ];

    for row_chunk in cards.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (ci, (slide_idx, kicker, motif, val, lbl, det, ca)) in row_chunk.iter().enumerate() {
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
                        theme_t,
                        kicker,
                        *motif,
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
            egui::RichText::new("TOP PICKS FOR YOU")
                .size(12.0)
                .strong()
                .color(Color32::from_gray(175)),
        );
        if max_off > 0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(crate::ui::SCROLLBAR_GUTTER);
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

/// Computes year-filtered Replay analytics + daily listening calendar for any target year (2026, 2027, etc.).
#[derive(Debug, Clone)]
pub struct YearReplayView {
    pub year: i32,
    pub total_minutes: u64,
    pub total_plays: u32,
    pub biggest_month: usize,
    pub biggest_day: usize,
    pub biggest_day_minutes: u64,
    pub biggest_day_song: String,
    pub biggest_day_track_id: String,
    pub daily_minutes: [[u32; 31]; 12],
    pub peak_hour: usize,
    pub personality: ListeningPersonality,
    pub top_songs: Vec<RankedEntry>,
    pub top_artists: Vec<RankedEntry>,
    pub top_albums: Vec<RankedEntry>,
    pub top_genres: Vec<(String, u32)>,
}

pub fn compute_year_replay_view(
    library: &MediaLibrary,
    history: &ListeningHistoryStore,
    fallback_summary: &ReplayAnalyticsSummary,
    target_year: i32,
) -> YearReplayView {
    let mut daily_secs = [[0.0_f64; 31]; 12];
    let mut day_song_secs: HashMap<(usize, usize, String), (f64, String)> = HashMap::new();
    let mut hourly = [0_u32; 24];
    let mut total_secs = 0.0_f64;
    let mut total_plays = 0_u32;
    let mut by_song: HashMap<String, (String, String, u32, f64, String)> = HashMap::new();
    let mut by_artist: HashMap<String, (String, u32, f64, String)> = HashMap::new();
    let mut by_album: HashMap<String, (String, String, u32, f64, String)> = HashMap::new();
    let mut by_genre: BTreeMap<String, u32> = BTreeMap::new();

    for ev in &history.events {
        let (yr, mo, dy, hr) = epoch_to_ymd_h(ev.epoch_secs);
        if yr != target_year {
            continue;
        }
        let dur = ev.duration_secs.max(30.0);
        total_plays += 1;
        total_secs += dur;
        hourly[hr] += 1;
        let mi = (mo - 1).min(11);
        let di = (dy - 1).min(30);
        daily_secs[mi][di] += dur;
        if !ev.title.trim().is_empty() {
            let ds = day_song_secs
                .entry((mi, di, ev.title.trim().to_string()))
                .or_insert_with(|| (0.0, ev.track_id.clone()));
            ds.0 += dur;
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
        let a_entry = by_artist
            .entry(artist_clean.to_lowercase())
            .or_insert_with(|| (artist_clean.clone(), 0, 0.0, ev.track_id.clone()));
        a_entry.1 += 1;
        a_entry.2 += dur;
        if !ev.album.trim().is_empty()
            && !ev.album.eq_ignore_ascii_case("YouTube Music")
            && !ev.album.eq_ignore_ascii_case("ReChord PC")
        {
            let alb_entry = by_album
                .entry(ev.album.trim().to_lowercase())
                .or_insert_with(|| {
                    (ev.album.trim().to_string(), artist_clean.clone(), 0, 0.0, ev.track_id.clone())
                });
            alb_entry.2 += 1;
            alb_entry.3 += dur;
        }
        if !ev.genre.trim().is_empty() {
            *by_genre.entry(ev.genre.trim().to_string()).or_insert(0) += 1;
        }
    }

    // Fallback to library play_count if history has no timestamped events for 2026
    if total_plays == 0 && target_year == CURRENT_REPLAY_YEAR && fallback_summary.total_plays > 0 {
        let mut dm = [[0u32; 31]; 12];
        dm[11][15] = (fallback_summary.total_minutes as u32).max(1);
        let peak_hr = fallback_summary
            .hourly_plays
            .iter()
            .enumerate()
            .max_by_key(|(_, &v)| v)
            .map(|(i, _)| i)
            .unwrap_or(1);
        return YearReplayView {
            year: target_year,
            total_minutes: fallback_summary.total_minutes,
            total_plays: fallback_summary.total_plays,
            biggest_month: 12,
            biggest_day: 16,
            biggest_day_minutes: fallback_summary.total_minutes.max(1),
            biggest_day_song: fallback_summary
                .top_songs
                .first()
                .map(|s| s.key.clone())
                .unwrap_or_else(|| "Music".into()),
            biggest_day_track_id: fallback_summary
                .top_songs
                .first()
                .map(|s| s.sample_track_id.clone())
                .unwrap_or_default(),
            daily_minutes: dm,
            peak_hour: peak_hr,
            personality: fallback_summary.personality,
            top_songs: fallback_summary.top_songs.clone(),
            top_artists: fallback_summary.top_artists.clone(),
            top_albums: fallback_summary.top_albums.clone(),
            top_genres: fallback_summary.top_genres.clone(),
        };
    }

    let mut daily_minutes = [[0u32; 31]; 12];
    let mut best_mi = 11usize;
    let mut best_di = 15usize;
    let mut best_sec = 0.0_f64;
    for mi in 0..12 {
        for di in 0..31 {
            let s = daily_secs[mi][di];
            if s > 0.0 {
                daily_minutes[mi][di] = ((s / 60.0).ceil() as u32).max(1);
            }
            if s > best_sec {
                best_sec = s;
                best_mi = mi;
                best_di = di;
            }
        }
    }
    let (biggest_day_song, biggest_day_track_id) = day_song_secs
        .into_iter()
        .filter(|((m, d, _), _)| *m == best_mi && *d == best_di)
        .max_by(|a, b| a.1 .0.partial_cmp(&b.1 .0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|((_, _, title), (_, tid))| (title, tid))
        .unwrap_or_else(|| ("Music".into(), String::new()));

    let mut top_songs: Vec<RankedEntry> = by_song
        .into_values()
        .map(|(title, art, plays, secs, tid)| RankedEntry {
            key: title,
            subtitle: art,
            plays,
            minutes: ((secs / 60.0).round() as u64).max(1),
            sample_track_id: tid,
        })
        .collect();
    top_songs.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.cmp(&a.minutes)));

    let mut top_artists: Vec<RankedEntry> = by_artist
        .into_values()
        .map(|(art, plays, secs, tid)| RankedEntry {
            key: art,
            subtitle: format!("{plays} play{}", if plays == 1 { "" } else { "s" }),
            plays,
            minutes: ((secs / 60.0).round() as u64).max(1),
            sample_track_id: tid,
        })
        .collect();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.cmp(&a.minutes)));

    let mut top_albums: Vec<RankedEntry> = by_album
        .into_values()
        .map(|(alb, art, plays, secs, tid)| RankedEntry {
            key: alb,
            subtitle: art,
            plays,
            minutes: ((secs / 60.0).round() as u64).max(1),
            sample_track_id: tid,
        })
        .collect();
    top_albums.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.cmp(&a.minutes)));

    let mut top_genres: Vec<(String, u32)> = by_genre.into_iter().collect();
    top_genres.sort_by(|a, b| b.1.cmp(&a.1));
    if top_genres.is_empty() && total_plays > 0 {
        for tr in &library.tracks {
            if tr.play_count > 0 && !tr.genre.trim().is_empty() {
                top_genres.push((tr.genre.trim().to_string(), tr.play_count));
                break;
            }
        }
    }

    let night: u32 = hourly[22..24].iter().sum::<u32>() + hourly[0..5].iter().sum::<u32>();
    let morning: u32 = hourly[5..11].iter().sum();
    let day: u32 = hourly[11..17].iter().sum();
    let evening: u32 = hourly[17..22].iter().sum();
    let max_bucket = night.max(morning).max(day).max(evening);
    let personality = if max_bucket == 0 {
        ListeningPersonality::AllDay
    } else if night == max_bucket {
        ListeningPersonality::NightOwl
    } else if morning == max_bucket {
        ListeningPersonality::EarlyBird
    } else if evening == max_bucket {
        ListeningPersonality::GoldenHour
    } else {
        ListeningPersonality::Daytime
    };
    let peak_hour = hourly
        .iter()
        .enumerate()
        .max_by_key(|(_, &v)| v)
        .map(|(i, _)| i)
        .unwrap_or(1);

    YearReplayView {
        year: target_year,
        total_minutes: (total_secs / 60.0).round() as u64,
        total_plays,
        biggest_month: best_mi + 1,
        biggest_day: best_di + 1,
        biggest_day_minutes: ((best_sec / 60.0).round() as u64).max(if total_plays > 0 { 1 } else { 0 }),
        biggest_day_song,
        biggest_day_track_id,
        daily_minutes,
        peak_hour,
        personality,
        top_songs,
        top_artists,
        top_albums,
        top_genres,
    }
}

fn format_hour_12(hr: usize) -> String {
    let h = hr % 24;
    if h == 0 {
        "12 AM".into()
    } else if h < 12 {
        format!("{h} AM")
    } else if h == 12 {
        "12 PM".into()
    } else {
        format!("{} PM", h - 12)
    }
}

fn month_full_name(m: usize) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

fn personality_short_headline(p: ListeningPersonality) -> (&'static str, &'static str) {
    match p {
        ListeningPersonality::NightOwl => ("Night Owl", "So much of your listening happened after 10 pm."),
        ListeningPersonality::EarlyBird => ("Early Bird", "Your mornings always started with music."),
        ListeningPersonality::GoldenHour => ("Golden Hour", "Your peak sessions unfolded as the sun went down."),
        ListeningPersonality::Daytime => ("Daytime Groover", "You kept the soundtrack rolling all afternoon."),
        ListeningPersonality::AllDay => ("All-Day Listener", "Your music stayed with you around the clock."),
    }
}

fn track_cover_key(track: &TrackEntry) -> String {
    format!(
        "{}|{}|{}",
        track.album.trim().to_lowercase(),
        primary_artist_name(&track.artist).trim().to_lowercase(),
        track.year.clone().unwrap_or_default()
    )
}

fn resolve_track_cover_tex<'a>(
    track_id: &str,
    fallback_title: &str,
    library: &'a MediaLibrary,
    covers: &'a HashMap<String, TextureHandle>,
    cover_reqs: &mut Vec<(String, TrackEntry)>,
) -> Option<(egui::TextureId, &'a TrackEntry)> {
    let tr = library
        .tracks
        .iter()
        .find(|t| (!track_id.is_empty() && t.id == track_id))
        .or_else(|| {
            library
                .tracks
                .iter()
                .find(|t| !fallback_title.is_empty() && t.title.eq_ignore_ascii_case(fallback_title))
        })?;
    let key = track_cover_key(tr);
    if let Some(tex) = covers.get(&key) {
        return Some((tex.id(), tr));
    }
    // Also try matching by album name prefix in case year differed in AlbumGroup::cover_key
    let alb_prefix = format!("{}|", tr.album.trim().to_lowercase());
    if !tr.album.trim().is_empty() {
        if let Some((_, tex)) = covers.iter().find(|(k, _)| k.starts_with(&alb_prefix)) {
            return Some((tex.id(), tr));
        }
    }
    if cover_reqs.len() < 12 && !cover_reqs.iter().any(|(k, _)| k == &key) {
        cover_reqs.push((key, tr.clone()));
    }
    None
}

fn resolve_artist_tex(
    artist_name: &str,
    sample_track_id: &str,
    library: &MediaLibrary,
    covers: &HashMap<String, TextureHandle>,
    artist_photos: &HashMap<String, TextureHandle>,
    cover_reqs: &mut Vec<(String, TrackEntry)>,
    artist_reqs: &mut Vec<String>,
) -> Option<egui::TextureId> {
    let akey = crate::library::artist_key(artist_name);
    if !akey.is_empty() {
        if let Some(tex) = artist_photos.get(&akey) {
            return Some(tex.id());
        }
        if artist_reqs.len() < 6 && !artist_reqs.iter().any(|a| a.eq_ignore_ascii_case(artist_name)) {
            artist_reqs.push(artist_name.to_string());
        }
    }
    resolve_track_cover_tex(sample_track_id, "", library, covers, cover_reqs).map(|(id, _)| id)
}

fn paint_story_cover_tile(
    p: &Painter,
    rect: Rect,
    radius: u8,
    tex_opt: Option<egui::TextureId>,
    fallback_label: &str,
    tint_a: Color32,
    tint_b: Color32,
) {
    if let Some(tid) = tex_opt {
        let mut mesh = egui::Mesh::with_texture(tid);
        mesh.add_rect_with_uv(
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        p.add(egui::Shape::mesh(mesh));
        p.rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(1.0, Color32::from_white_alpha(28)),
            egui::StrokeKind::Inside,
        );
    } else {
        let ch = fallback_label
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "R".into());
        crate::ui::glass_shell::paint_gradient_cover_radius(p, rect, &ch, tint_a, tint_b, radius);
    }
}

/// Exports a clean 1080x1920 PNG Story Summary Card for `view` to `Downloads\Music\Snippets`.
fn export_replay_story_png(view: &YearReplayView) -> Result<PathBuf, String> {
    use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
    use image::{Rgba, RgbaImage};

    let out_dir = dirs::download_dir()
        .unwrap_or_else(|| data_root_dir().join("Downloads"))
        .join("Music")
        .join("Snippets");
    fs::create_dir_all(&out_dir).map_err(|e| format!("Cannot create Snippets dir: {e}"))?;

    let w = 1080u32;
    let h = 1920u32;
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        let fy = y as f32 / h as f32;
        let r = (138.0 * (1.0 - fy * 0.52) + 22.0).clamp(0.0, 255.0) as u8;
        let g = (32.0 * (1.0 - fy * 0.45) + 10.0).clamp(0.0, 255.0) as u8;
        let b = (18.0 * (1.0 - fy * 0.35) + 10.0).clamp(0.0, 255.0) as u8;
        for x in 0..w {
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }

    let bold = FontRef::try_from_slice(include_bytes!("../../assets/fonts/Inter-ExtraBold.ttf"))
        .map_err(|e| e.to_string())?;
    let semi = FontRef::try_from_slice(include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"))
        .map_err(|e| e.to_string())?;
    let reg = FontRef::try_from_slice(include_bytes!("../../assets/fonts/Inter-Regular.ttf"))
        .map_err(|e| e.to_string())?;

    let put_txt = |canvas: &mut RgbaImage, font: &FontRef<'_>, text: &str, x0: f32, y0: f32, px: f32, col: [u8; 4]| {
        let scale = PxScale::from(px);
        let sf = font.as_scaled(scale);
        let mut pen_x = x0;
        let base_y = y0 + sf.ascent();
        for ch in text.chars() {
            let gid = sf.glyph_id(ch);
            let gl = gid.with_scale_and_position(scale, point(pen_x, base_y));
            if let Some(out) = font.outline_glyph(gl) {
                let b = out.px_bounds();
                let bx = b.min.x.floor() as i32;
                let by = b.min.y.floor() as i32;
                out.draw(|gx, gy, cov| {
                    let px_x = bx + gx as i32;
                    let px_y = by + gy as i32;
                    if px_x >= 0 && px_y >= 0 && (px_x as u32) < w && (px_y as u32) < h {
                        let sa = (col[3] as f32 / 255.0) * cov;
                        if sa > 0.002 {
                            let dst = *canvas.get_pixel(px_x as u32, px_y as u32);
                            let inv = 1.0 - sa;
                            canvas.put_pixel(
                                px_x as u32,
                                px_y as u32,
                                Rgba([
                                    (col[0] as f32 * sa + dst[0] as f32 * inv).round() as u8,
                                    (col[1] as f32 * sa + dst[1] as f32 * inv).round() as u8,
                                    (col[2] as f32 * sa + dst[2] as f32 * inv).round() as u8,
                                    255,
                                ]),
                            );
                        }
                    }
                });
            }
            pen_x += sf.h_advance(gid);
        }
    };

    let yr = view.year;
    let yr_short = yr.rem_euclid(100);
    put_txt(&mut img, &semi, &format!("Replay {yr_short:02}"), 68.0, 96.0, 38.0, [255, 255, 255, 245]);
    put_txt(&mut img, &semi, "ReChord", 846.0, 96.0, 38.0, [255, 255, 255, 245]);
    put_txt(&mut img, &bold, &format!("Your {yr}"), 68.0, 260.0, 108.0, [255, 255, 255, 255]);

    put_txt(&mut img, &reg, "Top artists", 68.0, 520.0, 34.0, [248, 198, 184, 225]);
    for (i, a) in view.top_artists.iter().take(4).enumerate() {
        let y = 590.0 + i as f32 * 84.0;
        put_txt(&mut img, &semi, &format!("{}", i + 1), 68.0, y, 42.0, [255, 182, 146, 255]);
        let clipped: String = a.key.chars().take(18).collect();
        put_txt(&mut img, &semi, &clipped, 118.0, y, 42.0, [255, 255, 255, 255]);
    }

    put_txt(&mut img, &reg, "Top songs", 560.0, 520.0, 34.0, [248, 198, 184, 225]);
    for (i, s) in view.top_songs.iter().take(4).enumerate() {
        let y = 590.0 + i as f32 * 84.0;
        put_txt(&mut img, &semi, &format!("{}", i + 1), 560.0, y, 42.0, [255, 182, 146, 255]);
        let clipped: String = s.key.chars().take(18).collect();
        put_txt(&mut img, &semi, &clipped, 610.0, y, 42.0, [255, 255, 255, 255]);
    }

    put_txt(&mut img, &reg, "Minutes listened", 68.0, 1520.0, 34.0, [248, 198, 184, 225]);
    put_txt(&mut img, &bold, &format!("{}", view.total_minutes), 68.0, 1578.0, 86.0, [255, 255, 255, 255]);

    let top_genre = view
        .top_genres
        .first()
        .map(|(g, _)| g.as_str())
        .unwrap_or("Audiophile");
    put_txt(&mut img, &reg, "Top genre", 560.0, 1520.0, 34.0, [248, 198, 184, 225]);
    put_txt(&mut img, &bold, top_genre, 560.0, 1578.0, 86.0, [255, 255, 255, 255]);

    let out_path = out_dir.join(format!("ReChord Replay {yr}.png"));
    img.save(&out_path).map_err(|e| format!("Failed saving PNG: {e}"))?;
    Ok(out_path)
}

pub fn show_replay_26_modal(
    ctx: &egui::Context,
    state: &mut ReplayModalState,
    summary: &ReplayAnalyticsSummary,
    library: &MediaLibrary,
    palette: &AdaptivePalette,
) -> Option<Vec<TrackEntry>> {
    let empty_covers = HashMap::new();
    let empty_artists = HashMap::new();
    let empty_hist = ListeningHistoryStore::default();
    let (mix, _, _) = show_replay_26_modal_with_art(
        ctx,
        state,
        summary,
        &empty_hist,
        library,
        &empty_covers,
        &empty_artists,
        palette,
    );
    mix
}

#[allow(clippy::too_many_arguments)]
pub fn show_replay_26_modal_with_art(
    ctx: &egui::Context,
    state: &mut ReplayModalState,
    summary: &ReplayAnalyticsSummary,
    history: &ListeningHistoryStore,
    library: &MediaLibrary,
    covers: &HashMap<String, TextureHandle>,
    artist_photos: &HashMap<String, TextureHandle>,
    palette: &AdaptivePalette,
) -> (Option<Vec<TrackEntry>>, Vec<(String, TrackEntry)>, Vec<String>) {
    let mut cover_reqs: Vec<(String, TrackEntry)> = Vec::new();
    let mut artist_reqs: Vec<String> = Vec::new();

    if !state.open {
        state.slide_elapsed_secs = 0.0;
        return (None, cover_reqs, artist_reqs);
    }

    const SLIDE_COUNT: usize = 11;
    const SLIDE_DURATIONS: [f32; SLIDE_COUNT] = [
        6.0, 6.0, 7.0, 6.5, 5.5, 7.0, 7.0, 7.5, 6.5, 6.5, 8.5,
    ];

    ensure_network_clock_verified();
    let live_year = active_replay_year();
    if state.selected_year < CURRENT_REPLAY_YEAR || state.selected_year > live_year {
        // Never allow future years (e.g. 2027 before verified Jan 1, 2027)
        state.selected_year = live_year;
    }
    let yr = state.selected_year;
    let yr_short = yr.rem_euclid(100);
    let view = compute_year_replay_view(library, history, summary, yr);
    let is_warming_up = view.total_plays == 0;

    state.active_slide = state.active_slide.min(SLIDE_COUNT - 1);
    let slide_dur = SLIDE_DURATIONS[state.active_slide];

    let allow_keys = !ctx.wants_keyboard_input();
    let dt = ctx.input(|i| i.unstable_dt).clamp(0.0, 0.05);
    let now_time = ctx.input(|i| i.time);
    let pointer_down = ctx.input(|i| i.pointer.primary_down());
    let space_down = allow_keys && ctx.input(|i| i.key_down(egui::Key::Space));
    let key_prev = allow_keys && ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft));
    let key_next = allow_keys && ctx.input(|i| i.key_pressed(egui::Key::ArrowRight));
    let key_mute = allow_keys && ctx.input(|i| i.key_pressed(egui::Key::M));
    let key_restart = allow_keys && ctx.input(|i| i.key_pressed(egui::Key::R));
    let key_esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));

    if key_esc {
        state.open = false;
        state.slide_elapsed_secs = 0.0;
        return (None, cover_reqs, artist_reqs);
    }
    if key_mute {
        state.muted = !state.muted;
    }
    if key_restart {
        state.active_slide = 0;
        state.slide_elapsed_secs = 0.0;
        state.paused = false;
    }
    if key_prev && !is_warming_up {
        state.active_slide = state.active_slide.saturating_sub(1);
        state.slide_elapsed_secs = 0.0;
    }
    if key_next && !is_warming_up {
        if state.active_slide + 1 < SLIDE_COUNT {
            state.active_slide += 1;
            state.slide_elapsed_secs = 0.0;
        }
    }

    let holding_pause = state.paused || space_down || pointer_down;
    if !holding_pause && !is_warming_up {
        state.slide_elapsed_secs += dt;
        if state.slide_elapsed_secs >= slide_dur {
            if state.active_slide + 1 < SLIDE_COUNT {
                state.active_slide += 1;
                state.slide_elapsed_secs = 0.0;
            } else {
                // Hold cleanly on Slide 11 (Your 2026 / Your 2027 summary) instead of looping
                state.slide_elapsed_secs = slide_dur;
            }
        }
    }

    // Proportional 9:16 Desktop Theater Stage (scales smoothly when maximized to 1080p/1440p/4K!)
    let screen = ctx.screen_rect();
    let max_h = (screen.height() * 0.91).max(460.0);
    let max_w = (screen.width() * 0.88).max(280.0);
    let (story_w, story_h) = if max_h * (9.0 / 16.0) <= max_w {
        (max_h * (9.0 / 16.0), max_h)
    } else {
        (max_w, max_w * (16.0 / 9.0))
    };
    let sc = (story_w / 390.0).clamp(0.70, 3.20);

    let (bg_top, bg_bot, accent_hi) = if is_warming_up {
        (
            Color32::from_rgb(28, 22, 68),
            Color32::from_rgb(12, 14, 30),
            Color32::from_rgb(164, 142, 255),
        )
    } else {
        match state.active_slide {
            0 => (Color32::from_rgb(12, 108, 114), Color32::from_rgb(8, 62, 74), Color32::from_rgb(132, 240, 232)),
            1 => (Color32::from_rgb(14, 20, 96), Color32::from_rgb(24, 32, 138), Color32::from_rgb(146, 152, 250)),
            2 => (Color32::from_rgb(46, 66, 48), Color32::from_rgb(22, 42, 28), Color32::from_rgb(144, 228, 168)),
            3 => (Color32::from_rgb(112, 12, 108), Color32::from_rgb(68, 10, 74), Color32::from_rgb(248, 132, 212)),
            4 => (Color32::from_rgb(116, 12, 36), Color32::from_rgb(128, 34, 18), Color32::from_rgb(255, 138, 122)),
            5 => (Color32::from_rgb(104, 62, 12), Color32::from_rgb(124, 88, 18), Color32::from_rgb(255, 214, 124)),
            6 => (Color32::from_rgb(56, 76, 16), Color32::from_rgb(76, 96, 28), Color32::from_rgb(196, 236, 108)),
            7 => (Color32::from_rgb(32, 86, 16), Color32::from_rgb(46, 116, 26), Color32::from_rgb(154, 242, 132)),
            8 => (Color32::from_rgb(28, 34, 116), Color32::from_rgb(42, 46, 126), Color32::from_rgb(148, 156, 246)),
            9 => (Color32::from_rgb(8, 86, 48), Color32::from_rgb(18, 112, 68), Color32::from_rgb(142, 238, 186)),
            _ => (Color32::from_rgb(108, 18, 12), Color32::from_rgb(138, 48, 22), Color32::from_rgb(255, 182, 146)),
        }
    };

    let card_rect = Rect::from_center_size(screen.center(), Vec2::new(story_w, story_h));
    let mut play_replay_mix: Option<Vec<TrackEntry>> = None;

    // 1. Full-Window Ambient Theater Backdrop + Outside Desktop Left/Right Chevrons
    egui::Area::new(egui::Id::new("rechord_replay_story_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            let p = ui.painter();
            p.rect_filled(
                r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(
                    bg_top.r() / 3 + 4,
                    bg_top.g() / 3 + 4,
                    bg_top.b() / 3 + 6,
                    244,
                ),
            );
            crate::ui::glass_shell::paint_radial_wash(
                p,
                r,
                Color32::from_rgba_unmultiplied(bg_bot.r(), bg_bot.g(), bg_bot.b(), 110),
                screen.center(),
                story_h * 0.85,
            );

            let mut nav_clicked = false;
            if !is_warming_up && screen.width() > story_w + 136.0 {
                let chev_r = (22.0 * sc).clamp(20.0, 32.0);
                let prev_rect = Rect::from_center_size(
                    Pos2::new(card_rect.left() - chev_r - 22.0, screen.center().y),
                    Vec2::splat(chev_r * 2.0),
                );
                let next_rect = Rect::from_center_size(
                    Pos2::new(card_rect.right() + chev_r + 22.0, screen.center().y),
                    Vec2::splat(chev_r * 2.0),
                );
                let pr = ui.interact(prev_rect, ui.id().with("rp_prev_desktop"), Sense::click());
                let nr = ui.interact(next_rect, ui.id().with("rp_next_desktop"), Sense::click());

                if state.active_slide > 0 {
                    p.circle_filled(
                        prev_rect.center(),
                        chev_r,
                        Color32::from_white_alpha(if pr.hovered() { 52 } else { 24 }),
                    );
                    p.circle_stroke(prev_rect.center(), chev_r, Stroke::new(1.0, Color32::from_white_alpha(48)));
                    p.text(prev_rect.center(), Align2::CENTER_CENTER, "‹", FontId::proportional(chev_r * 1.15), Color32::WHITE);
                    if pr.clicked() {
                        state.active_slide = state.active_slide.saturating_sub(1);
                        state.slide_elapsed_secs = 0.0;
                        nav_clicked = true;
                    }
                }
                if state.active_slide + 1 < SLIDE_COUNT {
                    p.circle_filled(
                        next_rect.center(),
                        chev_r,
                        Color32::from_white_alpha(if nr.hovered() { 52 } else { 24 }),
                    );
                    p.circle_stroke(next_rect.center(), chev_r, Stroke::new(1.0, Color32::from_white_alpha(48)));
                    p.text(next_rect.center(), Align2::CENTER_CENTER, "›", FontId::proportional(chev_r * 1.15), Color32::WHITE);
                    if nr.clicked() {
                        state.active_slide += 1;
                        state.slide_elapsed_secs = 0.0;
                        nav_clicked = true;
                    }
                }
            }

            if !nav_clicked && resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if !card_rect.expand(16.0).contains(pos) {
                        state.open = false;
                        state.slide_elapsed_secs = 0.0;
                    }
                }
            }
        });

    // 2. Proportional 9:16 Story Stage Card
    egui::Area::new(egui::Id::new("rechord_replay_story_stage"))
        .order(egui::Order::Foreground)
        .fixed_pos(card_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(card_rect);
            let (stage_r, stage_resp) = ui.allocate_exact_size(card_rect.size(), Sense::click());
            let p = ui.painter();

            // True rounded-rectangle vertical gradient fill (zero color bleed outside rounded corners)
            let cr = (22.0 * sc).round().clamp(14.0, 36.0) as u8;
            paint_rounded_vertical_gradient(p, stage_r, cr as f32, bg_top, bg_bot);
            p.rect_stroke(
                stage_r,
                CornerRadius::same(cr),
                Stroke::new(1.2, Color32::from_white_alpha(38)),
                egui::StrokeKind::Inside,
            );

            let pad_x = 22.0 * sc;
            let left_x = stage_r.left() + pad_x;
            let right_x = stage_r.right() - pad_x;
            let inner_w = (right_x - left_x).max(120.0);

            // Top utility icons: Speaker/Mute & Close (✕) matching Replay 26 screenshots
            let util_y = stage_r.top() + 20.0 * sc;
            let close_rect = Rect::from_center_size(Pos2::new(right_x - 8.0 * sc, util_y), Vec2::splat(26.0 * sc));
            let mute_rect = Rect::from_center_size(Pos2::new(right_x - 40.0 * sc, util_y), Vec2::splat(26.0 * sc));
            let close_resp = ui.interact(close_rect, ui.id().with("rp_close_btn"), Sense::click());
            let mute_resp = ui.interact(mute_rect, ui.id().with("rp_mute_btn"), Sense::click());

            draw_icon(
                p,
                if state.muted { IconKind::SpeakerLow } else { IconKind::SpeakerHigh },
                mute_rect.center(),
                7.5 * sc,
                Color32::from_white_alpha(if state.muted { 130 } else { 240 }),
            );
            if state.muted {
                p.line_segment(
                    [mute_rect.left_top() + Vec2::splat(5.0 * sc), mute_rect.right_bottom() - Vec2::splat(5.0 * sc)],
                    Stroke::new(1.6 * sc, Color32::from_white_alpha(220)),
                );
            }
            p.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "✕",
                FontId::proportional(15.5 * sc),
                Color32::from_white_alpha(if close_resp.hovered() { 255 } else { 225 }),
            );
            if mute_resp.clicked() {
                state.muted = !state.muted;
            }
            if close_resp.clicked() {
                state.open = false;
                state.slide_elapsed_secs = 0.0;
                return;
            }

            // 11-Segment Story Progress Bar
            let bar_y = stage_r.top() + 40.0 * sc;
            let bar_gap = 4.0 * sc;
            let seg_w = ((inner_w - bar_gap * (SLIDE_COUNT as f32 - 1.0)) / SLIDE_COUNT as f32).max(6.0);
            let bar_h = (3.2 * sc).max(2.5);
            let mut bar_clicked = false;
            for si in 0..SLIDE_COUNT {
                let sx = left_x + si as f32 * (seg_w + bar_gap);
                let seg_r = Rect::from_min_size(Pos2::new(sx, bar_y), Vec2::new(seg_w, bar_h));
                let hit_r = seg_r.expand2(Vec2::new(1.0, 6.0 * sc));
                let s_resp = ui.interact(hit_r, ui.id().with(("rp_seg", si)), Sense::click());
                p.rect_filled(seg_r, CornerRadius::same(2), Color32::from_white_alpha(72));
                let frac = if is_warming_up {
                    0.0
                } else if si < state.active_slide {
                    1.0
                } else if si == state.active_slide {
                    (state.slide_elapsed_secs / slide_dur).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if frac > 0.0 {
                    p.rect_filled(
                        Rect::from_min_size(seg_r.min, Vec2::new(seg_w * frac, bar_h)),
                        CornerRadius::same(2),
                        Color32::WHITE,
                    );
                }
                if !is_warming_up && s_resp.clicked() {
                    state.active_slide = si;
                    state.slide_elapsed_secs = 0.0;
                    bar_clicked = true;
                }
            }

            // Sub-header row: "Replay 26" + interactive [2026 | 2027] Year Switcher Pill on Left, ReChord Logo + "ReChord" on Right
            let sub_y = stage_r.top() + 62.0 * sc;
            p.text(
                Pos2::new(left_x, sub_y),
                Align2::LEFT_CENTER,
                format!("Replay {yr_short:02}"),
                FontId::proportional(14.0 * sc),
                Color32::WHITE,
            );

            // Verified Year Badge / Switcher Pill (future years like 2027 remain completely invisible until unlocked)
            let avail_years = available_replay_years();
            let mut year_clicked = false;
            if avail_years.len() <= 1 {
                let pill_rect = Rect::from_min_size(
                    Pos2::new(left_x + 72.0 * sc, sub_y - 10.5 * sc),
                    Vec2::new(46.0 * sc, 21.0 * sc),
                );
                p.rect_filled(
                    pill_rect,
                    CornerRadius::same((10.0 * sc).round() as u8),
                    Color32::from_white_alpha(26),
                );
                p.rect_stroke(
                    pill_rect,
                    CornerRadius::same((10.0 * sc).round() as u8),
                    Stroke::new(1.0, Color32::from_white_alpha(64)),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    pill_rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{yr}"),
                    FontId::proportional(10.5 * sc),
                    Color32::WHITE,
                );
            } else {
                let pill_rect = Rect::from_min_size(
                    Pos2::new(left_x + 72.0 * sc, sub_y - 10.5 * sc),
                    Vec2::new(54.0 * sc, 21.0 * sc),
                );
                let pill_resp = ui
                    .interact(pill_rect, ui.id().with("rp_year_toggle"), Sense::click())
                    .on_hover_text("Switch Replay Year");
                p.rect_filled(
                    pill_rect,
                    CornerRadius::same((10.0 * sc).round() as u8),
                    Color32::from_white_alpha(if pill_resp.hovered() { 48 } else { 26 }),
                );
                p.rect_stroke(
                    pill_rect,
                    CornerRadius::same((10.0 * sc).round() as u8),
                    Stroke::new(1.0, Color32::from_white_alpha(64)),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    pill_rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{yr} \u{25be}"),
                    FontId::proportional(10.5 * sc),
                    Color32::WHITE,
                );
                if pill_resp.clicked() {
                    let cur_idx = avail_years.iter().position(|&y| y == state.selected_year).unwrap_or(0);
                    state.selected_year = avail_years[(cur_idx + 1) % avail_years.len()];
                    state.active_slide = 0;
                    state.slide_elapsed_secs = 0.0;
                    year_clicked = true;
                }
            }

            // Right brand mark: dark rounded square + ReChordLogoMark + "ReChord"
            let brand_w = p
                .layout_no_wrap("ReChord".into(), FontId::proportional(14.0 * sc), Color32::WHITE)
                .size()
                .x;
            p.text(
                Pos2::new(right_x, sub_y),
                Align2::RIGHT_CENTER,
                "ReChord",
                FontId::proportional(14.0 * sc),
                Color32::WHITE,
            );
            let logo_box = Rect::from_center_size(
                Pos2::new(right_x - brand_w - 14.0 * sc, sub_y),
                Vec2::splat(19.0 * sc),
            );
            p.rect_filled(logo_box, CornerRadius::same((5.0 * sc).round() as u8), Color32::from_rgb(14, 16, 22));
            draw_icon(p, IconKind::ReChordLogoMark, logo_box.center(), 6.8 * sc, Color32::WHITE);

            // Bottom-Right Circular Share Story PNG Button (matches screenshots 65..75)
            let share_r = 21.0 * sc;
            let share_center = Pos2::new(right_x - share_r + 2.0 * sc, stage_r.bottom() - 36.0 * sc);
            let share_rect = Rect::from_center_size(share_center, Vec2::splat(share_r * 2.0));
            let share_resp = ui
                .interact(share_rect, ui.id().with("rp_share_png_btn"), Sense::click())
                .on_hover_text("Save 1080×1920 Replay Story PNG to Downloads\\Music\\Snippets");
            p.circle_filled(
                share_center,
                share_r,
                Color32::from_white_alpha(if share_resp.hovered() { 58 } else { 32 }),
            );
            p.circle_stroke(share_center, share_r, Stroke::new(1.0, Color32::from_white_alpha(52)));
            draw_icon(p, IconKind::ShareArrow, share_center, 9.5 * sc, Color32::WHITE);
            let mut share_clicked = false;
            if share_resp.clicked() {
                share_clicked = true;
                match export_replay_story_png(&view) {
                    Ok(saved) => {
                        crate::platform::process_utils::reveal_in_file_manager(&saved);
                        state.share_feedback = Some(("Saved to Downloads\\Music\\Snippets".into(), now_time));
                    }
                    Err(err) => {
                        state.share_feedback = Some((err, now_time));
                    }
                }
            }

            if let Some((ref msg, ts)) = state.share_feedback {
                if now_time - ts < 3.5 {
                    p.text(
                        Pos2::new(left_x, stage_r.bottom() - 18.0 * sc),
                        Align2::LEFT_CENTER,
                        msg,
                        FontId::proportional(10.5 * sc),
                        Color32::from_white_alpha(225),
                    );
                }
            }

            // Entrance ease factor `ease` (0.0 -> 1.0 over first 0.75s of each slide)
            let t_in = (state.slide_elapsed_secs / 0.75).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t_in).powi(3);
            let head_y = stage_r.top() + 98.0 * sc;

            // =========================================================================
            // NEW DEVICE / JANUARY 1 ZERO-PLAYS WARMING-UP EMPTY STATE
            // =========================================================================
            if is_warming_up {
                p.text(
                    Pos2::new(left_x, head_y),
                    Align2::LEFT_TOP,
                    format!("Your {yr} Recap\nis warming up"),
                    FontId::proportional(28.0 * sc),
                    Color32::WHITE,
                );
                let cx = stage_r.center().x;
                let cy = stage_r.center().y + 6.0 * sc;
                for ring in 0..3 {
                    let rr = (58.0 + ring as f32 * 26.0) * sc;
                    p.circle_stroke(cx_pos(cx, cy), rr, Stroke::new(1.4 * sc, accent_hi.gamma_multiply(0.35)));
                }
                p.circle_filled(cx_pos(cx, cy), 46.0 * sc, Color32::from_white_alpha(20));
                draw_icon(p, IconKind::ReChordLogoMark, cx_pos(cx, cy), 18.0 * sc, accent_hi);

                let meter_y = stage_r.bottom() - 156.0 * sc;
                p.text(
                    Pos2::new(left_x, meter_y),
                    Align2::LEFT_TOP,
                    "0 / 5 tracks played",
                    FontId::proportional(15.0 * sc),
                    accent_hi,
                );
                let bar_bg = Rect::from_min_size(Pos2::new(left_x, meter_y + 26.0 * sc), Vec2::new(inner_w, 8.0 * sc));
                p.rect_filled(bar_bg, CornerRadius::same(4), Color32::from_white_alpha(34));
                p.rect_filled(
                    Rect::from_min_size(bar_bg.min, Vec2::new(inner_w * 0.08, 8.0 * sc)),
                    CornerRadius::same(4),
                    accent_hi,
                );
                p.text(
                    Pos2::new(left_x, meter_y + 46.0 * sc),
                    Align2::LEFT_TOP,
                    format!("Play a few tracks in {yr} to unlock your animated\nReChord Replay '{yr_short:02} story."),
                    FontId::proportional(13.0 * sc),
                    Color32::from_white_alpha(205),
                );
                return;
            }

            // =========================================================================
            // ALL 11 ANIMATED STORY SLIDES (BOUND TO EXACT LIBRARY / ARTIST ARTWORK)
            // =========================================================================
            let mut mix_btn_clicked = false;
            match state.active_slide {
                0 => {
                    // SLIDE 1: "Your 2026 in ReChord" + Drifting Album Grid + Giant Year + Confetti
                    p.text(
                        Pos2::new(left_x, head_y + (1.0 - ease) * 14.0 * sc),
                        Align2::LEFT_TOP,
                        format!("Your {yr} in ReChord"),
                        FontId::proportional(26.5 * sc),
                        Color32::WHITE,
                    );

                    // 3x4 parallax drifting grid of the user's actual top album/song covers
                    let tile_sz = 92.0 * sc;
                    let gap = 12.0 * sc;
                    let grid_top = head_y + 78.0 * sc;
                    let drift = state.slide_elapsed_secs * 18.0 * sc;

                    let mut pool_tex: Vec<(Option<egui::TextureId>, String)> = Vec::new();
                    for s in view.top_songs.iter().take(6) {
                        let t_id = resolve_track_cover_tex(&s.sample_track_id, &s.key, library, covers, &mut cover_reqs)
                            .map(|(id, _)| id);
                        pool_tex.push((t_id, s.key.clone()));
                    }
                    for a in view.top_albums.iter().take(6) {
                        let t_id = resolve_track_cover_tex(&a.sample_track_id, "", library, covers, &mut cover_reqs)
                            .map(|(id, _)| id);
                        pool_tex.push((t_id, a.key.clone()));
                    }
                    if pool_tex.is_empty() {
                        pool_tex.push((None, "ReChord".into()));
                    }

                    for row in 0..3 {
                        let dir = if row % 2 == 0 { -1.0 } else { 1.0 };
                        let row_y = grid_top + row as f32 * (tile_sz + gap);
                        let x_shift = (dir * drift).rem_euclid(tile_sz + gap) - (tile_sz + gap);
                        for col in 0..5 {
                            let tx = stage_r.left() + x_shift + col as f32 * (tile_sz + gap);
                            let tr = Rect::from_min_size(Pos2::new(tx, row_y), Vec2::splat(tile_sz));
                            if tr.intersects(stage_r) {
                                let (tid, ref lbl) = pool_tex[(row * 4 + col) % pool_tex.len()];
                                paint_story_cover_tile(
                                    p,
                                    tr,
                                    (10.0 * sc).round() as u8,
                                    tid,
                                    lbl,
                                    bg_top,
                                    accent_hi,
                                );
                            }
                        }
                    }

                    // Rising confetti dots
                    for ci in 0..18 {
                        let seed = ci as f32 * 37.13;
                        let cx = left_x + ((seed.sin() * 0.5 + 0.5) * inner_w);
                        let cy = stage_r.bottom()
                            - 80.0 * sc
                            - ((state.slide_elapsed_secs * (24.0 + (ci % 5) as f32 * 7.0) + seed * 9.0)
                                .rem_euclid(240.0)
                                * sc);
                        p.circle_filled(
                            Pos2::new(cx, cy),
                            (2.8 + (ci % 3) as f32) * sc,
                            accent_hi.gamma_multiply(0.55),
                        );
                    }

                    // Giant spring-scaled Year centerpiece
                    let spring = 1.0 + (1.0 - ease) * 0.28;
                    p.text(
                        Pos2::new(stage_r.center().x, grid_top + tile_sz * 1.5 + 4.0 * sc),
                        Align2::CENTER_CENTER,
                        format!("{yr}"),
                        FontId::proportional(98.0 * sc * spring),
                        Color32::from_black_alpha(120),
                    );
                    p.text(
                        Pos2::new(stage_r.center().x, grid_top + tile_sz * 1.5),
                        Align2::CENTER_CENTER,
                        format!("{yr}"),
                        FontId::proportional(96.0 * sc * spring),
                        Color32::WHITE,
                    );

                    p.text(
                        Pos2::new(left_x, stage_r.bottom() - 82.0 * sc),
                        Align2::LEFT_TOP,
                        "Let’s look back at what you played.",
                        FontId::proportional(17.5 * sc),
                        Color32::from_white_alpha(235),
                    );
                }
                1 => {
                    // SLIDE 2: "This year you listened for" + Orbital Arcs + Rolling Minute Counter
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "This year you listened for",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );

                    let orb_c = Pos2::new(stage_r.center().x + 28.0 * sc, stage_r.center().y + 10.0 * sc);
                    for (ri, rad) in [105.0f32, 138.0, 172.0].iter().enumerate() {
                        let rr = rad * sc;
                        let a0 = state.slide_elapsed_secs * (0.35 + ri as f32 * 0.14) + ri as f32 * 1.2;
                        let span = 4.2 - ri as f32 * 0.7;
                        let pts: Vec<Pos2> = (0..=36)
                            .map(|k| {
                                let a = a0 + span * (k as f32 / 36.0) * ease;
                                orb_c + Vec2::new(a.cos() * rr, a.sin() * rr)
                            })
                            .collect();
                        p.add(egui::Shape::line(
                            pts,
                            Stroke::new((2.2 - ri as f32 * 0.4) * sc, accent_hi.gamma_multiply(0.55)),
                        ));
                    }

                    let shown_mins = ((view.total_minutes as f32) * ease).round() as u64;
                    let mid_y = stage_r.center().y - 34.0 * sc;
                    p.text(
                        Pos2::new(left_x, mid_y),
                        Align2::LEFT_TOP,
                        format!("{shown_mins}"),
                        FontId::proportional(88.0 * sc),
                        Color32::WHITE,
                    );
                    p.text(
                        Pos2::new(left_x, mid_y + 92.0 * sc),
                        Align2::LEFT_TOP,
                        "minutes",
                        FontId::proportional(34.0 * sc),
                        accent_hi,
                    );

                    let hours_line = if view.total_minutes >= 60 {
                        format!("That’s {:.1} hours of music.", view.total_minutes as f64 / 60.0)
                    } else {
                        format!("That’s {} plays of pure music.", view.total_plays)
                    };
                    p.text(
                        Pos2::new(left_x, stage_r.bottom() - 82.0 * sc),
                        Align2::LEFT_TOP,
                        hours_line,
                        FontId::proportional(18.0 * sc),
                        Color32::from_white_alpha(235),
                    );
                }
                2 => {
                    // SLIDE 3: "Your biggest day was 16 December" + Dynamic 12-Month Dot Matrix + Song Cover
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "Your biggest day was",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );
                    p.text(
                        Pos2::new(left_x, head_y + 38.0 * sc),
                        Align2::LEFT_TOP,
                        format!("{} {}", view.biggest_day, month_full_name(view.biggest_month)),
                        FontId::proportional(42.0 * sc),
                        accent_hi,
                    );

                    let months_lbl = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
                    let grid_top = head_y + 118.0 * sc;
                    let row_step = 24.5 * sc;
                    let col_x0 = left_x + 18.0 * sc;
                    let col_step = ((inner_w - 20.0 * sc) / 31.0).max(4.0);
                    let dot_r = (col_step * 0.34).clamp(1.8, 5.2 * sc);

                    for mi in 0..12 {
                        let row_appear = ((state.slide_elapsed_secs - mi as f32 * 0.045) * 4.0).clamp(0.0, 1.0);
                        if row_appear <= 0.0 {
                            continue;
                        }
                        let ry = grid_top + mi as f32 * row_step;
                        p.text(
                            Pos2::new(left_x, ry),
                            Align2::LEFT_CENTER,
                            months_lbl[mi],
                            FontId::proportional(10.5 * sc),
                            Color32::from_white_alpha((175.0 * row_appear) as u8),
                        );
                        let n_days = days_in_month(yr, mi + 1);
                        for di in 0..n_days {
                            let dx = col_x0 + di as f32 * col_step + dot_r;
                            let is_peak = (mi + 1) == view.biggest_month && (di + 1) == view.biggest_day;
                            let mins = view.daily_minutes[mi][di];
                            if is_peak {
                                let pulse = 1.0 + (state.slide_elapsed_secs * 5.0).sin().abs() * 0.45;
                                p.circle_filled(Pos2::new(dx, ry), dot_r * 1.9 * pulse, accent_hi.gamma_multiply(0.35));
                                p.circle_filled(Pos2::new(dx, ry), dot_r * 1.18, Color32::WHITE);
                            } else if mins > 0 {
                                p.circle_filled(Pos2::new(dx, ry), dot_r, accent_hi.gamma_multiply(0.82 * row_appear));
                            } else {
                                p.circle_filled(
                                    Pos2::new(dx, ry),
                                    dot_r * 0.86,
                                    Color32::from_white_alpha((32.0 * row_appear) as u8),
                                );
                            }
                        }
                    }

                    let foot_y = stage_r.bottom() - 122.0 * sc;
                    p.text(
                        Pos2::new(left_x, foot_y),
                        Align2::LEFT_TOP,
                        format!("{} minutes of music in one day", view.biggest_day_minutes),
                        FontId::proportional(16.5 * sc),
                        Color32::WHITE,
                    );
                    let thumb_r = Rect::from_min_size(Pos2::new(left_x, foot_y + 28.0 * sc), Vec2::splat(42.0 * sc));
                    let tid = resolve_track_cover_tex(
                        &view.biggest_day_track_id,
                        &view.biggest_day_song,
                        library,
                        covers,
                        &mut cover_reqs,
                    )
                    .map(|(id, _)| id);
                    paint_story_cover_tile(p, thumb_r, (6.0 * sc).round() as u8, tid, &view.biggest_day_song, bg_top, accent_hi);
                    let song_txt = truncate_to_width(
                        p,
                        &format!("Mostly {}", view.biggest_day_song),
                        FontId::proportional(15.5 * sc),
                        inner_w - 96.0 * sc,
                    );
                    p.text(
                        Pos2::new(thumb_r.right() + 12.0 * sc, thumb_r.center().y),
                        Align2::LEFT_CENTER,
                        song_txt,
                        FontId::proportional(15.5 * sc),
                        Color32::WHITE,
                    );
                }
                3 => {
                    // SLIDE 4: "You came alive around 1 AM" + 24-Hour Radial Clock + Personality
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "You came alive around",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );

                    let dial_c = Pos2::new(stage_r.center().x, stage_r.center().y - 18.0 * sc);
                    let dial_r = 76.0 * sc;
                    for hr in 0..24 {
                        let appear = ((state.slide_elapsed_secs * 32.0) - hr as f32).clamp(0.0, 1.0);
                        if appear <= 0.0 {
                            continue;
                        }
                        let ang = (hr as f32 / 24.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        let dir = Vec2::new(ang.cos(), ang.sin());
                        let is_peak = hr == view.peak_hour;
                        let is_sec = hr == (view.peak_hour + 21) % 24;
                        let len = if is_peak {
                            58.0 * sc * ease
                        } else if is_sec {
                            36.0 * sc * ease
                        } else {
                            10.0 * sc
                        };
                        let w = if is_peak { 5.0 * sc } else { 2.6 * sc };
                        let col = if is_peak {
                            accent_hi
                        } else {
                            Color32::from_white_alpha((155.0 * appear) as u8)
                        };
                        p.line_segment([dial_c + dir * dial_r, dial_c + dir * (dial_r + len)], Stroke::new(w, col));
                    }
                    p.text(
                        dial_c,
                        Align2::CENTER_CENTER,
                        format_hour_12(view.peak_hour),
                        FontId::proportional(28.0 * sc),
                        Color32::WHITE,
                    );

                    let (headline, subcopy) = personality_short_headline(view.personality);
                    let bot_y = stage_r.bottom() - 148.0 * sc;
                    p.text(
                        Pos2::new(left_x, bot_y),
                        Align2::LEFT_TOP,
                        headline,
                        FontId::proportional(44.0 * sc),
                        accent_hi,
                    );
                    p.text(
                        Pos2::new(left_x, bot_y + 56.0 * sc),
                        Align2::LEFT_TOP,
                        subcopy,
                        FontId::proportional(15.5 * sc),
                        Color32::from_white_alpha(232),
                    );
                }
                4 => {
                    // SLIDE 5: "Your sound this year" + Ranked Top Genres
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "Your sound this year",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );

                    let top_g = view
                        .top_genres
                        .first()
                        .map(|(g, _)| g.as_str())
                        .unwrap_or("Lossless Audio");
                    let pulse = 1.0 + (state.slide_elapsed_secs * 3.8).sin().abs() * 0.025;
                    let hero_y = stage_r.center().y - 36.0 * sc + (1.0 - ease) * 20.0 * sc;
                    p.text(
                        Pos2::new(left_x, hero_y + 26.0 * sc),
                        Align2::LEFT_TOP,
                        "1",
                        FontId::proportional(26.0 * sc),
                        accent_hi,
                    );
                    let g_clipped = truncate_to_width(p, top_g, FontId::proportional(56.0 * sc * pulse), inner_w - 28.0 * sc);
                    p.text(
                        Pos2::new(left_x + 26.0 * sc, hero_y),
                        Align2::LEFT_TOP,
                        g_clipped,
                        FontId::proportional(56.0 * sc * pulse),
                        accent_hi,
                    );

                    for (idx, (g_name, cnt)) in view.top_genres.iter().skip(1).take(3).enumerate() {
                        let ry = hero_y + 88.0 * sc + idx as f32 * 36.0 * sc;
                        p.text(
                            Pos2::new(left_x, ry),
                            Align2::LEFT_TOP,
                            format!("{}   {}  ·  {} plays", idx + 2, g_name, cnt),
                            FontId::proportional(16.0 * sc),
                            Color32::from_white_alpha(215),
                        );
                    }
                }
                5 => {
                    // SLIDE 6: "Your top artist this year was..." + Circular Artist Portrait + Concentric Rings
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "Your top artist this year\nwas...",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );

                    if let Some(top_a) = view.top_artists.first() {
                        let ac = Pos2::new(stage_r.center().x, stage_r.center().y + 4.0 * sc);
                        let ar = 96.0 * sc * (0.85 + 0.15 * ease);
                        for k in 1..=2 {
                            p.circle_stroke(
                                ac,
                                ar + (k as f32 * 22.0 * sc * ease),
                                Stroke::new(1.3 * sc, accent_hi.gamma_multiply(0.32)),
                            );
                        }
                        if let Some(tid) = resolve_artist_tex(
                            &top_a.key,
                            &top_a.sample_track_id,
                            library,
                            covers,
                            artist_photos,
                            &mut cover_reqs,
                            &mut artist_reqs,
                        ) {
                            crate::ui::glass_shell::paint_circular_texture(p, ac, ar, tid, Color32::WHITE);
                        } else {
                            p.circle_filled(ac, ar, bg_top.gamma_multiply(1.4));
                            let ch = top_a.key.chars().next().unwrap_or('A').to_string();
                            p.text(ac, Align2::CENTER_CENTER, ch, FontId::proportional(54.0 * sc), Color32::WHITE);
                        }

                        let bot_y = stage_r.bottom() - 134.0 * sc;
                        let name_clip = truncate_to_width(p, &top_a.key, FontId::proportional(38.0 * sc), inner_w - 50.0 * sc);
                        p.text(Pos2::new(left_x, bot_y), Align2::LEFT_TOP, name_clip, FontId::proportional(38.0 * sc), Color32::WHITE);
                        p.text(
                            Pos2::new(left_x, bot_y + 48.0 * sc),
                            Align2::LEFT_TOP,
                            format!(
                                "{} minutes together  ·  {} play{}",
                                top_a.minutes,
                                top_a.plays,
                                if top_a.plays == 1 { "" } else { "s" }
                            ),
                            FontId::proportional(15.5 * sc),
                            Color32::from_white_alpha(225),
                        );
                    }
                }
                6 => {
                    // SLIDE 7: "Your top artists" (#1 - #4 with circular portraits)
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "Your top artists",
                        FontId::proportional(26.0 * sc),
                        Color32::WHITE,
                    );

                    let mut cur_y = head_y + 66.0 * sc;
                    for (idx, art) in view.top_artists.iter().take(4).enumerate() {
                        let stagger = ((state.slide_elapsed_secs - idx as f32 * 0.11) * 3.5).clamp(0.0, 1.0);
                        if stagger <= 0.0 {
                            continue;
                        }
                        let av_r = if idx == 0 { 42.0 * sc } else { 29.0 * sc };
                        let row_cy = cur_y + av_r;
                        p.text(
                            Pos2::new(left_x + (1.0 - stagger) * 16.0 * sc, row_cy),
                            Align2::LEFT_CENTER,
                            format!("{}", idx + 1),
                            FontId::proportional(if idx == 0 { 32.0 * sc } else { 23.0 * sc }),
                            if idx == 0 { accent_hi } else { Color32::WHITE },
                        );
                        let av_c = Pos2::new(left_x + 36.0 * sc + av_r, row_cy);
                        if let Some(tid) = resolve_artist_tex(
                            &art.key,
                            &art.sample_track_id,
                            library,
                            covers,
                            artist_photos,
                            &mut cover_reqs,
                            &mut artist_reqs,
                        ) {
                            crate::ui::glass_shell::paint_circular_texture(p, av_c, av_r, tid, Color32::WHITE);
                        } else {
                            p.circle_filled(av_c, av_r, Color32::from_white_alpha(32));
                            p.text(
                                av_c,
                                Align2::CENTER_CENTER,
                                art.key.chars().next().unwrap_or('A').to_string(),
                                FontId::proportional(av_r * 0.8),
                                Color32::WHITE,
                            );
                        }
                        let name_x = av_c.x + av_r + 16.0 * sc;
                        let font_sz = if idx == 0 { 22.0 * sc } else { 17.5 * sc };
                        let clipped = truncate_to_width(p, &art.key, FontId::proportional(font_sz), right_x - name_x);
                        p.text(Pos2::new(name_x, row_cy), Align2::LEFT_CENTER, clipped, FontId::proportional(font_sz), Color32::WHITE);
                        cur_y += av_r * 2.0 + 20.0 * sc;
                    }
                }
                7 => {
                    // SLIDE 8: "And your song of the year..." + Exact Album Cover + Play Count
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "And your song of the\nyear...",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );

                    if let Some(top_s) = view.top_songs.first() {
                        let cov_side = 216.0 * sc * (0.88 + 0.12 * ease);
                        let cov_c = Pos2::new(stage_r.center().x, stage_r.center().y + 6.0 * sc);
                        p.circle_stroke(cov_c, cov_side * 0.64, Stroke::new(1.3 * sc, accent_hi.gamma_multiply(0.32)));
                        let cov_rect = Rect::from_center_size(cov_c, Vec2::splat(cov_side));
                        let tid = resolve_track_cover_tex(
                            &top_s.sample_track_id,
                            &top_s.key,
                            library,
                            covers,
                            &mut cover_reqs,
                        )
                        .map(|(id, _)| id);
                        paint_story_cover_tile(p, cov_rect, (12.0 * sc).round() as u8, tid, &top_s.key, bg_top, accent_hi);

                        let bot_y = stage_r.bottom() - 152.0 * sc;
                        let t_clip = truncate_to_width(p, &top_s.key, FontId::proportional(36.0 * sc), inner_w - 48.0 * sc);
                        let a_clip = truncate_to_width(p, &top_s.subtitle, FontId::proportional(20.0 * sc), inner_w - 48.0 * sc);
                        p.text(Pos2::new(left_x, bot_y), Align2::LEFT_TOP, t_clip, FontId::proportional(36.0 * sc), Color32::WHITE);
                        p.text(Pos2::new(left_x, bot_y + 44.0 * sc), Align2::LEFT_TOP, a_clip, FontId::proportional(20.0 * sc), accent_hi);
                        p.text(
                            Pos2::new(left_x, bot_y + 74.0 * sc),
                            Align2::LEFT_TOP,
                            format!("Played {} time{}", top_s.plays, if top_s.plays == 1 { "" } else { "s" }),
                            FontId::proportional(15.5 * sc),
                            Color32::from_white_alpha(230),
                        );
                    }
                }
                8 => {
                    // SLIDE 9: "The rest of your top songs" (#2 - #4)
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "The rest of your top songs",
                        FontId::proportional(24.5 * sc),
                        Color32::WHITE,
                    );

                    let mut cur_y = head_y + 76.0 * sc;
                    for (idx, s) in view.top_songs.iter().skip(1).take(3).enumerate() {
                        let rank = idx + 2;
                        let side = if idx == 0 { 82.0 * sc } else { 62.0 * sc };
                        let cy = cur_y + side * 0.5;
                        p.text(
                            Pos2::new(left_x, cy),
                            Align2::LEFT_CENTER,
                            format!("{rank}"),
                            FontId::proportional(if idx == 0 { 30.0 * sc } else { 23.0 * sc }),
                            if idx == 0 { accent_hi } else { Color32::WHITE },
                        );
                        let cr_box = Rect::from_min_size(Pos2::new(left_x + 36.0 * sc, cur_y), Vec2::splat(side));
                        let tid = resolve_track_cover_tex(&s.sample_track_id, &s.key, library, covers, &mut cover_reqs)
                            .map(|(id, _)| id);
                        paint_story_cover_tile(p, cr_box, (8.0 * sc).round() as u8, tid, &s.key, bg_top, accent_hi);

                        let tx = cr_box.right() + 14.0 * sc;
                        let t_sz = if idx == 0 { 20.5 * sc } else { 17.0 * sc };
                        let t_clip = truncate_to_width(p, &s.key, FontId::proportional(t_sz), right_x - tx);
                        let a_clip = truncate_to_width(p, &s.subtitle, FontId::proportional(13.5 * sc), right_x - tx);
                        p.text(Pos2::new(tx, cy - 10.0 * sc), Align2::LEFT_CENTER, t_clip, FontId::proportional(t_sz), Color32::WHITE);
                        p.text(
                            Pos2::new(tx, cy + 12.0 * sc),
                            Align2::LEFT_CENTER,
                            a_clip,
                            FontId::proportional(13.5 * sc),
                            Color32::from_white_alpha(195),
                        );
                        cur_y += side + 22.0 * sc;
                    }
                }
                9 => {
                    // SLIDE 10: "Albums you lived in" (#1 - #4)
                    p.text(
                        Pos2::new(left_x, head_y),
                        Align2::LEFT_TOP,
                        "Albums you lived in",
                        FontId::proportional(25.5 * sc),
                        Color32::WHITE,
                    );

                    let mut cur_y = head_y + 66.0 * sc;
                    for (idx, alb) in view.top_albums.iter().take(4).enumerate() {
                        let side = if idx == 0 { 82.0 * sc } else { 58.0 * sc };
                        let cy = cur_y + side * 0.5;
                        p.text(
                            Pos2::new(left_x, cy),
                            Align2::LEFT_CENTER,
                            format!("{}", idx + 1),
                            FontId::proportional(if idx == 0 { 30.0 * sc } else { 22.0 * sc }),
                            if idx == 0 { accent_hi } else { Color32::WHITE },
                        );
                        let cr_box = Rect::from_min_size(Pos2::new(left_x + 36.0 * sc, cur_y), Vec2::splat(side));
                        let tid = resolve_track_cover_tex(&alb.sample_track_id, "", library, covers, &mut cover_reqs)
                            .map(|(id, _)| id);
                        paint_story_cover_tile(p, cr_box, (8.0 * sc).round() as u8, tid, &alb.key, bg_top, accent_hi);

                        let tx = cr_box.right() + 14.0 * sc;
                        let t_sz = if idx == 0 { 19.5 * sc } else { 16.5 * sc };
                        let t_clip = truncate_to_width(p, &alb.key, FontId::proportional(t_sz), right_x - tx);
                        let a_clip = truncate_to_width(p, &alb.subtitle, FontId::proportional(13.0 * sc), right_x - tx);
                        p.text(Pos2::new(tx, cy - 9.0 * sc), Align2::LEFT_CENTER, t_clip, FontId::proportional(t_sz), Color32::WHITE);
                        p.text(
                            Pos2::new(tx, cy + 12.0 * sc),
                            Align2::LEFT_CENTER,
                            a_clip,
                            FontId::proportional(13.0 * sc),
                            Color32::from_white_alpha(195),
                        );
                        cur_y += side + 18.0 * sc;
                    }
                }
                _ => {
                    // SLIDE 11: "Your 2026 / Your 2027" Final Summary Poster (matches screenshot 75)
                    let av_r = 46.0 * sc;
                    let av_c = Pos2::new(left_x + av_r, head_y + av_r);
                    if let Some(top_a) = view.top_artists.first() {
                        if let Some(tid) = resolve_artist_tex(
                            &top_a.key,
                            &top_a.sample_track_id,
                            library,
                            covers,
                            artist_photos,
                            &mut cover_reqs,
                            &mut artist_reqs,
                        ) {
                            crate::ui::glass_shell::paint_circular_texture(p, av_c, av_r, tid, Color32::WHITE);
                        } else {
                            p.circle_filled(av_c, av_r, Color32::from_white_alpha(32));
                        }
                    } else {
                        p.circle_filled(av_c, av_r, Color32::from_white_alpha(32));
                    }
                    p.text(
                        Pos2::new(av_c.x + av_r + 16.0 * sc, av_c.y),
                        Align2::LEFT_CENTER,
                        format!("Your {yr}"),
                        FontId::proportional(34.0 * sc),
                        Color32::WHITE,
                    );

                    let cols_y = head_y + av_r * 2.0 + 32.0 * sc;
                    let col_w = (inner_w - 16.0 * sc) * 0.5;
                    let col2_x = left_x + col_w + 16.0 * sc;

                    p.text(Pos2::new(left_x, cols_y), Align2::LEFT_TOP, "Top artists", FontId::proportional(13.0 * sc), accent_hi);
                    for (i, a) in view.top_artists.iter().take(4).enumerate() {
                        let ry = cols_y + 24.0 * sc + i as f32 * 26.0 * sc;
                        p.text(Pos2::new(left_x, ry), Align2::LEFT_TOP, format!("{}", i + 1), FontId::proportional(15.0 * sc), accent_hi);
                        let cl = truncate_to_width(p, &a.key, FontId::proportional(15.0 * sc), col_w - 20.0 * sc);
                        p.text(Pos2::new(left_x + 18.0 * sc, ry), Align2::LEFT_TOP, cl, FontId::proportional(15.0 * sc), Color32::WHITE);
                    }

                    p.text(Pos2::new(col2_x, cols_y), Align2::LEFT_TOP, "Top songs", FontId::proportional(13.0 * sc), accent_hi);
                    for (i, s) in view.top_songs.iter().take(4).enumerate() {
                        let ry = cols_y + 24.0 * sc + i as f32 * 26.0 * sc;
                        p.text(Pos2::new(col2_x, ry), Align2::LEFT_TOP, format!("{}", i + 1), FontId::proportional(15.0 * sc), accent_hi);
                        let cl = truncate_to_width(p, &s.key, FontId::proportional(15.0 * sc), col_w - 20.0 * sc);
                        p.text(Pos2::new(col2_x + 18.0 * sc, ry), Align2::LEFT_TOP, cl, FontId::proportional(15.0 * sc), Color32::WHITE);
                    }

                    let stat_y = stage_r.bottom() - 154.0 * sc;
                    p.text(Pos2::new(left_x, stat_y), Align2::LEFT_TOP, "Minutes listened", FontId::proportional(13.0 * sc), accent_hi);
                    p.text(
                        Pos2::new(left_x, stat_y + 20.0 * sc),
                        Align2::LEFT_TOP,
                        format!("{}", view.total_minutes),
                        FontId::proportional(32.0 * sc),
                        Color32::WHITE,
                    );

                    let top_g = view.top_genres.first().map(|(g, _)| g.as_str()).unwrap_or("Lossless");
                    p.text(Pos2::new(col2_x, stat_y), Align2::LEFT_TOP, "Top genre", FontId::proportional(13.0 * sc), accent_hi);
                    let g_cl = truncate_to_width(p, top_g, FontId::proportional(32.0 * sc), col_w);
                    p.text(Pos2::new(col2_x, stat_y + 20.0 * sc), Align2::LEFT_TOP, g_cl, FontId::proportional(32.0 * sc), Color32::WHITE);

                    // Play My Replay Mix CTA button along bottom-left (clearing the Share circle on bottom-right)
                    if !library.tracks.is_empty() {
                        let btn_r = Rect::from_min_size(
                            Pos2::new(left_x, stage_r.bottom() - 56.0 * sc),
                            Vec2::new(inner_w - 58.0 * sc, 38.0 * sc),
                        );
                        let b_resp = ui.interact(btn_r, ui.id().with("rp_play_mix_btn"), Sense::click());
                        p.rect_filled(
                            btn_r,
                            CornerRadius::same((19.0 * sc).round() as u8),
                            if b_resp.hovered() { Color32::WHITE } else { accent_hi },
                        );
                        p.text(
                            btn_r.center(),
                            Align2::CENTER_CENTER,
                            format!("▶  Play Replay '{yr_short:02} Mix"),
                            FontId::proportional(13.5 * sc),
                            Color32::from_rgb(20, 14, 14),
                        );
                        if b_resp.clicked() {
                            mix_btn_clicked = true;
                            let mut mix: Vec<TrackEntry> = library.tracks.clone();
                            mix.sort_by(|a, b| b.play_count.cmp(&a.play_count).then_with(|| b.favorite.cmp(&a.favorite)));
                            mix.truncate(25);
                            if !mix.is_empty() {
                                play_replay_mix = Some(mix);
                                state.open = false;
                                state.slide_elapsed_secs = 0.0;
                            }
                        }
                    }
                }
            }

            // Story tap navigation (left 30% -> previous slide, right 70% -> next slide)
            if stage_resp.clicked()
                && !bar_clicked
                && !year_clicked
                && !share_clicked
                && !mix_btn_clicked
                && !close_resp.clicked()
                && !mute_resp.clicked()
            {
                if let Some(pos) = stage_resp.interact_pointer_pos() {
                    if pos.y > stage_r.top() + 78.0 * sc {
                        if pos.x < stage_r.left() + stage_r.width() * 0.30 {
                            state.active_slide = state.active_slide.saturating_sub(1);
                            state.slide_elapsed_secs = 0.0;
                        } else if state.active_slide + 1 < SLIDE_COUNT {
                            state.active_slide += 1;
                            state.slide_elapsed_secs = 0.0;
                        }
                    }
                }
            }
        });

    ctx.request_repaint_after(std::time::Duration::from_millis(16));
    (play_replay_mix, cover_reqs, artist_reqs)
}

#[inline]
fn cx_pos(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}
