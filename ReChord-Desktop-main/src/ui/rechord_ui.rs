//! ReChord Drop 1 Live UI inside BitChord 4.0.0's Liquid Glass (`egui 0.37`).
//!
//! Covers Drop 1:
//! - 11-category Local Music Library with recursive subfolder scanning & DSD/Hi-Res/Lossless/Lossy stickers
//! - Unfolding sleeved vinyl album cards (`Local Music › Albums` and `Library › Albums`)
//! - My Listening Experience & ReChord Recap aggregating streaming history + live local play counts
//! - Media Library vs. Streaming Play Queue Auto-Fill state & DSD playback prefs

use std::collections::BTreeMap;

use egui::{Align2, Color32, ColorImage, CornerRadius, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};

use crate::audio::dsd::{DsdGainDb, DsdLowPassCutoff};
use crate::model::{Link, Track};
use crate::rechord_phase1::{AudioFormatSticker, LocalLibrarySection, sleeve_slide_fraction};
use crate::rechord_phase3::{DsdPlaybackMode, QueueAutofillSource};
use crate::rechord_phase5::build_recap_summary;
use crate::theme;

use super::{Action, App, pages, widgets};

const DSD_BADGE_PNG: &[u8] = include_bytes!("../../assets/dsd_audio.png");
const HIRES_BADGE_PNG: &[u8] = include_bytes!("../../assets/hires_audio.png");
const LOSSLESS_BADGE_PNG: &[u8] = include_bytes!("../../assets/quality/lossless.png");

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum RecapPeriod {
    #[default]
    AllTime,
    ThisMonth,
    ThisWeek,
}

impl RecapPeriod {
    pub const ALL: [Self; 3] = [Self::AllTime, Self::ThisMonth, Self::ThisWeek];
    pub fn label(self) -> &'static str {
        match self {
            Self::AllTime => "All Time",
            Self::ThisMonth => "This Month",
            Self::ThisWeek => "This Week",
        }
    }
    pub fn cutoff_epoch(self, now_secs: u64) -> u64 {
        match self {
            Self::AllTime => 0,
            Self::ThisMonth => now_secs.saturating_sub(30 * 86_400),
            Self::ThisWeek => now_secs.saturating_sub(7 * 86_400),
        }
    }
}

pub struct ReChordState {
    pub unfolding_vinyl_sleeves: bool,
    pub local_section: LocalLibrarySection,
    pub local_search: String,
    pub local_selected_group: Option<String>,
    pub recap_period: RecapPeriod,
    pub queue_autofill: QueueAutofillSource,
    pub dsd_mode: DsdPlaybackMode,
    pub dsd_cutoff: DsdLowPassCutoff,
    pub dsd_gain: DsdGainDb,
}

impl Default for ReChordState {
    fn default() -> Self {
        Self {
            unfolding_vinyl_sleeves: true,
            local_section: LocalLibrarySection::Songs,
            local_search: String::new(),
            local_selected_group: None,
            recap_period: RecapPeriod::AllTime,
            queue_autofill: QueueAutofillSource::Streaming,
            dsd_mode: DsdPlaybackMode::PcmFir,
            dsd_cutoff: DsdLowPassCutoff::Hz30k,
            dsd_gain: DsdGainDb::Db6,
        }
    }
}

impl ReChordState {
    pub fn load_from(get: &impl Fn(&str) -> Option<String>) -> Self {
        let mut s = Self::default();
        if let Some(v) = get("rechord_unfolding_sleeves") {
            s.unfolding_vinyl_sleeves = v == "1";
        }
        if let Some(v) = get("rechord_queue_autofill") {
            s.queue_autofill = match v.as_str() {
                "local" => QueueAutofillSource::LocalLibrary,
                "mixed" => QueueAutofillSource::Mixed,
                _ => QueueAutofillSource::Streaming,
            };
        }
        if let Some(v) = get("rechord_dsd_cutoff") {
            s.dsd_cutoff = if v == "50k" { DsdLowPassCutoff::Hz50k } else { DsdLowPassCutoff::Hz30k };
        }
        if let Some(v) = get("rechord_dsd_gain") {
            s.dsd_gain = match v.as_str() {
                "0" => DsdGainDb::Db0,
                "3" => DsdGainDb::Db3,
                _ => DsdGainDb::Db6,
            };
        }
        crate::local::set_dsd_prefs(s.dsd_cutoff, s.dsd_gain);
        s
    }

    pub fn save_to(&self, storage: &mut dyn eframe::Storage) {
        let b = |v: bool| if v { "1" } else { "0" }.to_owned();
        storage.set_string("rechord_unfolding_sleeves", b(self.unfolding_vinyl_sleeves));
        let af = match self.queue_autofill {
            QueueAutofillSource::Streaming => "streaming",
            QueueAutofillSource::LocalLibrary => "local",
            QueueAutofillSource::Mixed => "mixed",
        };
        storage.set_string("rechord_queue_autofill", af.to_owned());
        storage.set_string("rechord_dsd_cutoff", if self.dsd_cutoff == DsdLowPassCutoff::Hz50k { "50k" } else { "30k" }.to_owned());
        let g = match self.dsd_gain {
            DsdGainDb::Db0 => "0",
            DsdGainDb::Db3 => "3",
            DsdGainDb::Db6 => "6",
        };
        storage.set_string("rechord_dsd_gain", g.to_owned());
    }
}

pub fn embedded_tex(ctx: &egui::Context, key: &'static str, bytes: &[u8]) -> Option<TextureHandle> {
    let id = egui::Id::new(("rechord-emb-tex", key));
    if let Some(h) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(h);
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let handle = ctx.load_texture(key, color, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    Some(handle)
}

pub fn paint_format_sticker(ui: &Ui, rect: Rect, sticker: AudioFormatSticker) {
    let p = ui.painter();
    match sticker {
        AudioFormatSticker::Dsd => {
            if let Some(tex) = embedded_tex(ui.ctx(), "dsd_badge", DSD_BADGE_PNG) {
                p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                return;
            }
            paint_badge_pill(p, rect, "DSD", Color32::from_rgb(235, 192, 66), Color32::BLACK);
        }
        AudioFormatSticker::HiRes => {
            if let Some(tex) = embedded_tex(ui.ctx(), "hires_badge", HIRES_BADGE_PNG) {
                p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                return;
            }
            paint_badge_pill(p, rect, "Hi-Res", Color32::from_rgb(245, 200, 62), Color32::BLACK);
        }
        AudioFormatSticker::Lossless => {
            if let Some(tex) = embedded_tex(ui.ctx(), "lossless_badge", LOSSLESS_BADGE_PNG) {
                p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                return;
            }
            paint_badge_pill(p, rect, "FLAC", Color32::from_rgb(76, 200, 240), Color32::BLACK);
        }
        AudioFormatSticker::Lossy => {
            paint_badge_pill(p, rect, "LOSSY", Color32::from_rgba_unmultiplied(140, 150, 168, 70), theme::text_dim());
        }
    }
}

fn paint_badge_pill(p: &egui::Painter, rect: Rect, text: &str, fill: Color32, fg: Color32) {
    p.rect_filled(rect, CornerRadius::same(4), fill);
    p.text(rect.center(), Align2::CENTER_CENTER, text, theme::semibold(9.5), fg);
}

/// Unfolding sleeved vinyl disc rendered behind an album jacket on hover (#9).
pub fn paint_unfolding_vinyl_sleeve(ui: &Ui, cover_rect: Rect, hover_t: f32, enabled: bool) {
    let frac = sleeve_slide_fraction(enabled, hover_t > 0.02) * hover_t.clamp(0.0, 1.0);
    if frac <= 0.005 {
        return;
    }
    let r = cover_rect.height() * 0.46;
    let cx = cover_rect.right() - r * 0.55 + cover_rect.width() * frac * 0.65;
    let cy = cover_rect.center().y;
    let p = ui.painter();
    p.circle_filled(pos2(cx, cy), r, Color32::from_rgb(18, 19, 24));
    p.circle_stroke(pos2(cx, cy), r, Stroke::new(1.0, Color32::from_white_alpha(38)));
    for ring in [0.85, 0.72, 0.58] {
        p.circle_stroke(pos2(cx, cy), r * ring, Stroke::new(0.8, Color32::from_white_alpha(20)));
    }
    p.circle_filled(pos2(cx, cy), r * 0.30, Color32::from_rgb(208, 68, 76));
    p.circle_filled(pos2(cx, cy), r * 0.07, Color32::from_rgb(12, 12, 15));
}

/// 11-Category Local Music Library page (#4 + recursive subfolder scanning + sleeved vinyl albums #9).
pub fn local_music_page(app: &mut App, ui: &mut Ui) {
    pages::page_title(ui, "Local Music");
    let entries = crate::local::entries_meta();
    let folders = crate::local::watched_folders();
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!(
            "{} local tracks · {} watched folder{} · Recursive subfolder scan active (FLAC, DSD64–DSD1024, ALAC, WAV, MP3, M4A)",
            entries.len(),
            folders.len(),
            if folders.len() == 1 { "" } else { "s" }
        ))
        .font(theme::regular(13.0))
        .color(theme::text_dim()),
    );
    ui.add_space(10.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if widgets::pill(ui, "Add folder (recursive)", Some(theme::icon::FOLDER_OPEN), true).clicked() {
            app.pick_local_folder(ui.ctx());
        }
        if widgets::pill(ui, "Add files", Some(theme::icon::MUSIC), false).clicked() {
            app.pick_local(ui.ctx());
        }
        if !folders.is_empty() && widgets::pill(ui, "Rescan folders", None, false).clicked() {
            let ctx = ui.ctx().clone();
            let added = app.local_added.clone();
            std::thread::spawn(move || {
                *added.lock().unwrap() = Some(crate::local::rescan_watched_folders());
                ctx.request_repaint();
            });
        }
        if !entries.is_empty() {
            if widgets::pill(ui, "Play all", Some(theme::icon::PLAY), false).clicked() {
                let tracks: Vec<Track> = entries.iter().map(|e| e.track.clone()).collect();
                app.actions.push(Action::Play(tracks, 0));
            }
            if widgets::pill(ui, "Shuffle", Some(theme::icon::SHUFFLE), false).clicked() {
                let mut tracks: Vec<Track> = entries.iter().map(|e| e.track.clone()).collect();
                super::shuffle(&mut tracks);
                app.actions.push(Action::Play(tracks, 0));
            }
        }
    });

    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for sec in LocalLibrarySection::ALL {
            let active = app.rechord.local_section == sec;
            if widgets::pill(ui, sec.label(), None, active).clicked() {
                app.rechord.local_section = sec;
                app.rechord.local_selected_group = None;
            }
        }
    });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Filter:").color(theme::text_dim()));
        ui.add(
            egui::TextEdit::singleline(&mut app.rechord.local_search)
                .hint_text("Search local songs, artists, albums, genres, folders...")
                .desired_width(320.0),
        );
        if app.rechord.local_selected_group.is_some() && widgets::pill(ui, "← All groups", None, false).clicked() {
            app.rechord.local_selected_group = None;
        }
    });

    ui.add_space(12.0);
    if entries.is_empty() {
        ui.label(
            RichText::new("No local music imported yet. Click \"Add folder (recursive)\" to import an entire music folder and all nested subfolders.")
                .color(theme::text_dim()),
        );
        return;
    }

    let q = app.rechord.local_search.trim().to_ascii_lowercase();
    let filtered: Vec<&crate::local::LocalMeta> = entries
        .iter()
        .filter(|e| {
            if q.is_empty() {
                return true;
            }
            e.track.title.to_ascii_lowercase().contains(&q)
                || e.track.artist_line().to_ascii_lowercase().contains(&q)
                || e.album_artist.to_ascii_lowercase().contains(&q)
                || e.track.album.as_ref().is_some_and(|a| a.name.to_ascii_lowercase().contains(&q))
                || e.genre.to_ascii_lowercase().contains(&q)
                || e.year.to_ascii_lowercase().contains(&q)
                || e.path.to_string_lossy().to_ascii_lowercase().contains(&q)
        })
        .collect();

    let sec = app.rechord.local_section;
    match sec {
        LocalLibrarySection::Songs
        | LocalLibrarySection::RecentlyAdded
        | LocalLibrarySection::RecentlyPlayed
        | LocalLibrarySection::MostPlayed => {
            let mut list: Vec<&crate::local::LocalMeta> = filtered;
            match sec {
                LocalLibrarySection::RecentlyAdded => list.sort_by(|a, b| b.added_epoch.cmp(&a.added_epoch)),
                LocalLibrarySection::RecentlyPlayed => {
                    list.retain(|e| e.last_played_epoch > 0);
                    list.sort_by(|a, b| b.last_played_epoch.cmp(&a.last_played_epoch));
                }
                LocalLibrarySection::MostPlayed => {
                    list.retain(|e| e.play_count > 0);
                    list.sort_by(|a, b| b.play_count.cmp(&a.play_count));
                }
                _ => {}
            }
            render_local_track_rows(app, ui, &list);
        }
        _ => {
            let mut groups: BTreeMap<String, Vec<&crate::local::LocalMeta>> = BTreeMap::new();
            for e in &filtered {
                let key = match sec {
                    LocalLibrarySection::Artists => {
                        let a = e.track.artist_line();
                        if a.is_empty() { "Unknown Artist".into() } else { a }
                    }
                    LocalLibrarySection::Albums => e
                        .track
                        .album
                        .as_ref()
                        .map(|a| a.name.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "Unknown Album".into()),
                    LocalLibrarySection::AlbumArtists => {
                        if e.album_artist.is_empty() { "Unknown Album Artist".into() } else { e.album_artist.clone() }
                    }
                    LocalLibrarySection::Genres => e.genre.clone(),
                    LocalLibrarySection::Years => {
                        if e.year.is_empty() { "Unknown Year".into() } else { e.year.clone() }
                    }
                    LocalLibrarySection::Folders => e
                        .path
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Root".into()),
                    LocalLibrarySection::Playlists => format!("{} Mix", e.genre),
                    _ => "All".into(),
                };
                groups.entry(key).or_default().push(*e);
            }

            if let Some(selected) = app.rechord.local_selected_group.clone()
                && let Some(items) = groups.get(&selected)
            {
                ui.label(RichText::new(format!("{selected} ({} tracks)", items.len())).font(theme::bold(16.0)).color(theme::text()));
                ui.add_space(6.0);
                render_local_track_rows(app, ui, items);
                return;
            }

            if sec == LocalLibrarySection::Albums {
                let sleeve_on = app.rechord.unfolding_vinyl_sleeves;
                let cols = ((ui.available_width() / 195.0).floor() as usize).max(2);
                let items: Vec<(String, Vec<&crate::local::LocalMeta>)> = groups.into_iter().collect();
                for chunk in items.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 18.0;
                        for (album_name, tracks) in chunk {
                            let (rect, resp) = ui.allocate_exact_size(vec2(172.0, 210.0), Sense::click());
                            let h = theme::anim_bool(ui.ctx(), resp.id.with("sl"), resp.hovered(), 0.20);
                            let cover_r = Rect::from_min_size(rect.min, vec2(150.0, 150.0));
                            paint_unfolding_vinyl_sleeve(ui, cover_r, h, sleeve_on);
                            if let Some(first) = tracks.first() {
                                widgets::paint_cover(ui, cover_r, &first.track.thumbs, 10.0, 1.0);
                            } else {
                                ui.painter().rect_filled(cover_r, CornerRadius::same(10), theme::glass(0.12));
                            }
                            ui.painter().text(
                                pos2(rect.left(), cover_r.bottom() + 8.0),
                                Align2::LEFT_TOP,
                                album_name,
                                theme::semibold(13.5),
                                theme::text(),
                            );
                            ui.painter().text(
                                pos2(rect.left(), cover_r.bottom() + 26.0),
                                Align2::LEFT_TOP,
                                format!("{} tracks", tracks.len()),
                                theme::regular(11.5),
                                theme::text_dim(),
                            );
                            if resp.clicked() {
                                app.rechord.local_selected_group = Some(album_name.clone());
                            }
                        }
                    });
                    ui.add_space(12.0);
                }
            } else {
                for (name, items) in groups {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                    let bg = if resp.hovered() { theme::glass(0.12) } else { theme::glass(0.05) };
                    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
                    ui.painter().text(
                        pos2(rect.left() + 14.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        theme::semibold(14.0),
                        theme::text(),
                    );
                    ui.painter().text(
                        pos2(rect.right() - 14.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{} tracks", items.len()),
                        theme::regular(12.5),
                        theme::text_dim(),
                    );
                    if resp.clicked() {
                        app.rechord.local_selected_group = Some(name);
                    }
                    ui.add_space(4.0);
                }
            }
        }
    }
}

fn render_local_track_rows(app: &mut App, ui: &mut Ui, list: &[&crate::local::LocalMeta]) {
    let tracks_all: Vec<Track> = list.iter().map(|e| e.track.clone()).collect();
    for (idx, meta) in list.iter().enumerate().take(400) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
        let bg = if resp.hovered() { theme::glass(0.11) } else { theme::glass(0.03) };
        ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
        let art = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(40.0, 40.0));
        widgets::paint_cover(ui, art, &meta.track.thumbs, 6.0, 1.0);
        ui.painter().text(
            pos2(art.right() + 12.0, rect.top() + 10.0),
            Align2::LEFT_TOP,
            &meta.track.title,
            theme::semibold(13.5),
            theme::text(),
        );
        let rate_str = if meta.sample_rate >= 1_000_000 {
            format!("{:.2} MHz", meta.sample_rate as f32 / 1_000_000.0)
        } else if meta.sample_rate > 0 {
            format!("{:.1} kHz", meta.sample_rate as f32 / 1000.0)
        } else {
            String::new()
        };
        let sub = format!(
            "{} · {} · {}{}",
            meta.track.artist_line(),
            meta.format_ext,
            rate_str,
            meta.bit_depth.map(|b| format!(" / {b}-bit")).unwrap_or_default()
        );
        ui.painter().text(
            pos2(art.right() + 12.0, rect.top() + 29.0),
            Align2::LEFT_TOP,
            sub,
            theme::regular(11.5),
            theme::text_dim(),
        );
        let sticker = crate::rechord_phase1::classify_format_sticker(&meta.format_ext, meta.sample_rate, meta.bit_depth);
        let badge_rect = Rect::from_center_size(pos2(rect.right() - 88.0, rect.center().y), vec2(46.0, 22.0));
        paint_format_sticker(ui, badge_rect, sticker);

        if let Some(d) = meta.track.duration {
            ui.painter().text(
                pos2(rect.right() - 14.0, rect.center().y),
                Align2::RIGHT_CENTER,
                format!("{}:{:02}", d / 60, d % 60),
                theme::regular(12.0),
                theme::text_dim(),
            );
        }
        if resp.clicked() {
            app.actions.push(Action::Play(tracks_all.clone(), idx));
        }
        ui.add_space(3.0);
    }
    if list.len() > 400 {
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Showing first 400 of {} matching tracks — narrow with Filter above.", list.len())).color(theme::text_dim()));
    }
}

/// My Listening Experience & ReChord Recap page (#5).
pub fn recap_page(app: &mut App, ui: &mut Ui) {
    pages::page_title(ui, "My Listening Experience & Recap");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for per in RecapPeriod::ALL {
            if widgets::pill(ui, per.label(), None, app.rechord.recap_period == per).clicked() {
                app.rechord.recap_period = per;
            }
        }
    });
    ui.add_space(14.0);

    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cutoff = app.rechord.recap_period.cutoff_epoch(now_secs);

    let stream_events: Vec<(String, String, String, u64)> = app
        .listening
        .events
        .iter()
        .filter(|e| e.at >= cutoff)
        .map(|e| (e.track.id.clone(), e.track.title.clone(), e.track.artist_line(), e.played as u64))
        .collect();
    let local_counts: Vec<(String, String, String, u64)> = crate::local::entries_meta()
        .into_iter()
        .filter(|e| e.last_played_epoch >= cutoff && e.play_count > 0)
        .map(|e| (e.track.id, e.track.title, e.album_artist, e.play_count))
        .collect();

    let summary = build_recap_summary(app.rechord.recap_period.label(), &stream_events, &local_counts);
    let mins = summary.total_listened_secs / 60;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        for (title, val) in [
            ("Total Plays", summary.total_plays.to_string()),
            ("Listening Time", format!("{mins} min")),
            ("Unique Artists", summary.unique_artists.to_string()),
            ("Local Library", crate::local::tracks().len().to_string()),
        ] {
            let (r, _) = ui.allocate_exact_size(vec2(180.0, 82.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(12), theme::glass(0.08));
            ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, theme::glass(0.14)), egui::StrokeKind::Inside);
            ui.painter().text(pos2(r.left() + 14.0, r.top() + 14.0), Align2::LEFT_TOP, title, theme::regular(12.0), theme::text_dim());
            ui.painter().text(pos2(r.left() + 14.0, r.top() + 36.0), Align2::LEFT_TOP, val, theme::bold(24.0), theme::text());
        }
    });

    ui.add_space(18.0);
    ui.label(RichText::new("Top Tracks").font(theme::bold(17.0)).color(theme::text()));
    ui.add_space(8.0);
    if summary.top_tracks.is_empty() {
        ui.label(RichText::new("Play songs from Streaming or Local Music to build your ReChord Recap.").color(theme::text_dim()));
        return;
    }
    for (idx, t) in summary.top_tracks.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::same(8), if resp.hovered() { theme::glass(0.10) } else { theme::glass(0.04) });
        ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, format!("#{}", idx + 1), theme::bold(14.0), app.accent_color());
        ui.painter().text(pos2(r.left() + 50.0, r.top() + 8.0), Align2::LEFT_TOP, &t.title, theme::semibold(13.5), theme::text());
        ui.painter().text(pos2(r.left() + 50.0, r.top() + 26.0), Align2::LEFT_TOP, &t.artist, theme::regular(11.5), theme::text_dim());
        ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, format!("{} plays", t.play_count), theme::regular(12.0), theme::text_dim());
        if resp.clicked() {
            let tr = Track {
                id: t.track_id.clone(),
                title: t.title.clone(),
                artists: vec![Link { id: None, name: t.artist.clone() }],
                ..Default::default()
            };
            app.actions.push(Action::Play(vec![tr], 0));
        }
        ui.add_space(4.0);
    }
}
