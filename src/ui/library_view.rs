use std::collections::HashMap;
use egui::{Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2};
use crate::library::{artist_key, primary_artist_name, AlbumGroup, ArtistSummary, LibrarySortMode, MediaLibrary, SmartPlaylistKind, TrackEntry};
use crate::ui::badges::{source_quality_badge, source_tag_badge, HiResBadges};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::{mix_color, AdaptivePalette, OBSIDIAN_BORDER, OBSIDIAN_CARD, OBSIDIAN_CARD_ALT, RECHORD_ORANGE};
use crate::ui::glass_shell::paint_sleeve;
use crate::ui::NavHeader;

/// v1.05 rebuild: Media Library sub-sections shown in the nav rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySection {
    Songs, Artists, Albums, AlbumArtists, Genres, Years, Folders, Playlists,
    RecentlyAdded, RecentlyPlayed, MostPlayed, Videos,
}
impl LibrarySection {
    pub const ALL: [LibrarySection; 12] = [
        Self::Songs, Self::Artists, Self::Albums, Self::AlbumArtists, Self::Genres,
        Self::Years, Self::Folders, Self::Playlists, Self::RecentlyAdded,
        Self::RecentlyPlayed, Self::MostPlayed, Self::Videos,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Songs => "Songs", Self::Artists => "Artists", Self::Albums => "Albums",
            Self::AlbumArtists => "Album Artists", Self::Genres => "Genres", Self::Years => "Years",
            Self::Folders => "Folders", Self::Playlists => "Playlists",
            Self::RecentlyAdded => "Recently Added", Self::RecentlyPlayed => "Recently Played",
            Self::MostPlayed => "Most Played", Self::Videos => "Videos",
        }
    }
}

/// v1.08b: the three rule-based category views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartFilter { RecentlyAdded, RecentlyPlayed, MostPlayed }

/// Snapshot of the Media Library sub-navigation for Back/Forward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubNav {
    pub section: LibrarySection,
    pub open_album: Option<String>,
    pub open_artist: Option<String>,
    pub selected_playlist: Option<String>,
}

/// Editable buffer for the "Edit information" dialog.
#[derive(Debug, Clone, Default)]
pub struct EditTrackBuffer {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: String,
    pub genre: String,
    pub year: String,
}

pub struct LibraryUiState {
    pub search_query: String, pub favorites_only: bool, pub hi_res_only: bool,
    pub min_stars: u8, pub sort_mode: LibrarySortMode, pub selected_playlist: Option<String>,
    pub new_playlist_name: String, pub status_message: String, pub editing_playlist: Option<String>,
    pub edit_filter: String, pub renaming_playlist: Option<String>, pub rename_buf: String,
    pub pending_delete_playlist: Option<String>,
    // v1.05 rebuild: nav sections + album/artist pages + track context menu.
    pub section: LibrarySection,
    pub open_album: Option<String>,
    pub open_artist: Option<String>,
    pub selected_track_id: Option<String>,
    pub editing_track: Option<String>,
    pub properties_track: Option<String>,
    pub edit_buf: EditTrackBuffer,
    /// Sub-menu Back/Forward history (takes priority over tab history).
    pub back_stack: Vec<SubNav>,
    pub forward_stack: Vec<SubNav>,
    /// v1.08b: the Media Library opens on a category browser.
    pub browse_landing: bool,
    pub browse_genres: bool,
    pub browse_years: bool,
    pub browse_folders: bool,
    pub genre_filter: Option<String>,
    pub year_filter: Option<String>,
    pub folder_filter: Option<String>,
    pub smart_filter: Option<SmartFilter>,
}
impl Default for LibraryUiState {
    fn default() -> Self {
        Self { search_query: String::new(), favorites_only: false, hi_res_only: false, min_stars: 0, sort_mode: LibrarySortMode::TitleAsc, selected_playlist: None, new_playlist_name: String::new(), status_message: String::new(), editing_playlist: None, edit_filter: String::new(), renaming_playlist: None, rename_buf: String::new(), pending_delete_playlist: None, section: LibrarySection::Songs, open_album: None, open_artist: None, selected_track_id: None, editing_track: None, properties_track: None, edit_buf: EditTrackBuffer::default(), back_stack: Vec::new(), forward_stack: Vec::new(), browse_landing: true, browse_genres: false, browse_years: false, browse_folders: false, genre_filter: None, year_filter: None, folder_filter: None, smart_filter: None }
    }
}
impl LibraryUiState {
    pub fn begin_edit(&mut self, t: &TrackEntry) {
        self.editing_track = Some(t.id.clone());
        self.edit_buf = EditTrackBuffer {
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            track_number: t.track_number.map(|n| n.to_string()).unwrap_or_default(),
            genre: t.genre.clone(),
            year: t.year.clone().unwrap_or_default(),
        };
    }
    /// Nav-rail entry point: every section starts at its first page.
    pub fn open_section(&mut self, section: LibrarySection) {
        let playlist = if section == LibrarySection::Playlists { None } else { self.selected_playlist.clone() };
        self.nav_to(section, None, None, playlist);
    }

    fn nav_snapshot(&self) -> SubNav {
        SubNav { section: self.section, open_album: self.open_album.clone(), open_artist: self.open_artist.clone(), selected_playlist: self.selected_playlist.clone() }
    }
    fn nav_apply(&mut self, s: SubNav) {
        self.section = s.section;
        self.open_album = s.open_album;
        self.open_artist = s.open_artist;
        self.selected_playlist = s.selected_playlist;
    }
    /// Records a sub-navigation step (Back can undo it, Forward redo it).
    pub fn nav_to(&mut self, section: LibrarySection, album: Option<String>, artist: Option<String>, playlist: Option<String>) {
        let prev = self.nav_snapshot();
        let target = SubNav { section, open_album: album, open_artist: artist, selected_playlist: playlist };
        if prev == target { return; }
        self.back_stack.push(prev);
        self.forward_stack.clear();
        self.nav_apply(target);
    }
    pub fn open_album_page(&mut self, key: String) { let s = self.section; self.nav_to(s, Some(key), None, self.selected_playlist.clone()); }
    pub fn open_artist_page(&mut self, artist: String) { let s = self.section; self.nav_to(s, None, Some(artist), self.selected_playlist.clone()); }
    pub fn open_playlist_page(&mut self, name: String) { let s = self.section; self.nav_to(s, None, None, Some(name)); }
    /// Sub-menu Back: returns false when there is no sub-navigation left.
    pub fn sub_back(&mut self) -> bool {
        if let Some(prev) = self.back_stack.pop() {
            self.forward_stack.push(self.nav_snapshot());
            self.nav_apply(prev);
            true
        } else { false }
    }
    /// Sub-menu Forward: returns false when there is no redo left.
    pub fn sub_forward(&mut self) -> bool {
        if let Some(next) = self.forward_stack.pop() {
            self.back_stack.push(self.nav_snapshot());
            self.nav_apply(next);
            true
        } else { false }
    }
}

#[derive(Debug, Default)]
pub struct LibraryActions {
    pub play_tracks_at: Option<(Vec<TrackEntry>, usize)>, pub play_next: Option<TrackEntry>, pub add_to_queue: Option<TrackEntry>,
    pub library_modified: bool, pub sort_mode_changed: Option<LibrarySortMode>,
    pub playlist_play_now: Option<String>, pub playlist_play_next: Option<String>,
    pub playlist_rename: Option<(String, String)>, pub playlist_delete: Option<String>,
    pub download_track: Option<TrackEntry>,
    pub cover_requests: Vec<(String, TrackEntry)>,
    /// Album keys whose covers are on screen right now - their textures are
    /// pinned in memory so they never blink out and re-request.
    pub pinned_covers: Vec<String>,
    pub queue_tracks: Vec<TrackEntry>,
    pub play_album_shuffled: Option<Vec<TrackEntry>>,
    pub artist_photo_requests: Vec<String>,
    pub open_search: bool,
    pub open_replay_slide: Option<usize>,
    pub request_genre_automap: bool,
    pub write_genre_file_tag: Option<(String, String)>,
}

fn paint_vertical_dots(painter: &egui::Painter, center: Pos2, color: Color32) {
    for dy in [-4.5_f32, 0.0, 4.5] {
        painter.circle_filled(Pos2::new(center.x, center.y + dy), 1.5, color);
    }
}

fn album_initials(name: &str) -> String {
    let mut out = String::new();
    for word in name.split_whitespace().take(2) {
        if let Some(c) = word.chars().next() { out.extend(c.to_uppercase()); }
    }
    if out.is_empty() { "#".into() } else { out }
}

fn fmt_total(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") }
}

/// Opens Windows Explorer at the file, with the file selected.
fn reveal_in_explorer(track: &TrackEntry) {
    if let Some(path) = &track.file_path {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,\"{}\"", path.replace('/', "\\")))
            .spawn();
    }
}

fn paint_cover(ui: &Ui, rect: Rect, group: &AlbumGroup, covers: &HashMap<String, TextureHandle>, palette: &AdaptivePalette, actions: &mut LibraryActions) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    if let Some(tex) = covers.get(&group.cover_key()) {
        ui.painter().image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    } else {
        ui.painter().rect_filled(rect, CornerRadius::same(10), palette.button_fill);
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, theme_t.border), egui::StrokeKind::Inside);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, album_initials(&group.name), egui::FontId::proportional(rect.width() * 0.22), Color32::from_white_alpha(190));
        // Only visible albums request a cover, so scrolling never spawns hundreds of downloads.
        if rect.intersects(ui.clip_rect()) && actions.cover_requests.len() < 12 {
            if let Some(t) = group.cover_track() {
                if (t.cover_url.is_some() || t.file_path.is_some()) && !actions.cover_requests.iter().any(|(k, _)| k == &group.cover_key()) {
                    actions.cover_requests.push((group.cover_key(), t.clone()));
                }
            }
        }
    }
}

fn track_context_menu(resp: &egui::Response, track: &TrackEntry, ui_state: &mut LibraryUiState) {
    let (mut edit, mut props, mut artist, mut reveal) = (false, false, false, false);
    resp.context_menu(|ui| {
        ui.set_min_width(170.0);
        if ui.button("Edit information").clicked() { edit = true; ui.close_menu(); }
        if ui.button("Properties").clicked() { props = true; ui.close_menu(); }
        if ui.button("See Artist").clicked() { artist = true; ui.close_menu(); }
        if track.file_path.is_some() {
            if ui.button("Go to file").clicked() { reveal = true; ui.close_menu(); }
        }
    });
    if edit { ui_state.begin_edit(track); }
    if props { ui_state.properties_track = Some(track.id.clone()); }
    if artist { ui_state.open_artist = Some(primary_artist_name(&track.artist).to_string()); }
    if reveal { reveal_in_explorer(track); }
}

/// v1.9 one row of a category drill-down list.
fn browse_row(ui: &mut Ui, icon: IconKind, label: &str, sub: &str, palette: &AdaptivePalette) -> egui::Response {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
    let p = ui.painter();
    crate::ui::glass_shell::paint_glass_painter(p, rect, 10.0, crate::ui::glass_renderer::GlassTier::Card, resp.hovered());
    let boxr = Rect::from_center_size(Pos2::new(rect.left() + 28.0, rect.center().y), Vec2::splat(32.0));
    p.rect_filled(boxr, CornerRadius::same(8), Color32::from_rgba_unmultiplied(44, 64, 112, 118));
    draw_icon(p, icon, boxr.center(), 8.0, theme_t.text_primary);
    p.text(Pos2::new(rect.left() + 54.0, rect.center().y - 7.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(14.5), theme_t.text_primary);
    p.text(Pos2::new(rect.left() + 54.0, rect.center().y + 10.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(10.5), theme_t.text_muted);
    draw_icon(p, IconKind::ChevronRight, Pos2::new(rect.right() - 20.0, rect.center().y), 6.5, theme_t.text_muted);
    resp
}

/// v1.9 category tile: icon chip, label and count in a rounded obsidian card.
fn category_tile(ui: &mut Ui, icon: IconKind, label: &str, sub: &str) -> egui::Response {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::click());
    let p = ui.painter();
    crate::ui::glass_shell::paint_glass_painter(p, rect, 10.0, crate::ui::glass_renderer::GlassTier::Card, resp.hovered());
    let chip = Rect::from_center_size(Pos2::new(rect.left() + 30.0, rect.center().y), Vec2::splat(34.0));
    p.rect_filled(chip, CornerRadius::same(9), Color32::from_rgba_unmultiplied(44, 64, 112, 118));
    draw_icon(p, icon, chip.center(), 8.0, theme_t.text_primary);
    p.text(Pos2::new(rect.left() + 56.0, rect.center().y - 8.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(14.5), theme_t.text_primary);
    p.text(Pos2::new(rect.left() + 56.0, rect.center().y + 10.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(10.5), theme_t.text_muted);
    resp
}

/// Fast structural fingerprint of `MediaLibrary::tracks` so `album_groups()` and
/// `artist_summaries()` are cached in `egui::Context` instead of re-cloning thousands
/// of `TrackEntry` structs multiple times per frame!
fn library_tracks_fingerprint(tracks: &[TrackEntry]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tracks.len().hash(&mut h);
    if let Some(first) = tracks.first() {
        first.id.hash(&mut h);
        first.album.hash(&mut h);
        first.artist.hash(&mut h);
    }
    if let Some(last) = tracks.last() {
        last.id.hash(&mut h);
        last.album.hash(&mut h);
        last.artist.hash(&mut h);
    }
    let play_sum: u64 = tracks.iter().map(|t| t.play_count as u64 + u64::from(t.favorite) * 100_000).sum();
    play_sum.hash(&mut h);
    h.finish()
}

pub fn cached_album_groups(ctx: &egui::Context, library: &MediaLibrary) -> std::sync::Arc<Vec<AlbumGroup>> {
    let fp = library_tracks_fingerprint(&library.tracks);
    let key = egui::Id::new("rechord_cached_album_groups");
    if let Some((cached_fp, groups)) = ctx.data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<AlbumGroup>>)>(key)) {
        if cached_fp == fp {
            return groups;
        }
    }
    let groups = std::sync::Arc::new(library.album_groups());
    ctx.data_mut(|d| d.insert_temp(key, (fp, std::sync::Arc::clone(&groups))));
    groups
}

pub fn cached_artist_summaries(ctx: &egui::Context, library: &MediaLibrary) -> std::sync::Arc<Vec<ArtistSummary>> {
    let fp = library_tracks_fingerprint(&library.tracks);
    let key = egui::Id::new("rechord_cached_artist_summaries");
    if let Some((cached_fp, artists)) = ctx.data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<ArtistSummary>>)>(key)) {
        if cached_fp == fp {
            return artists;
        }
    }
    let artists = std::sync::Arc::new(library.artist_summaries());
    ctx.data_mut(|d| d.insert_temp(key, (fp, std::sync::Arc::clone(&artists))));
    artists
}

pub fn show_library_view(ui: &mut Ui, library: &mut MediaLibrary, ui_state: &mut LibraryUiState, active_track_id: Option<&str>, badges: &HiResBadges, palette: &AdaptivePalette, covers: &HashMap<String, TextureHandle>, android_tabs: bool, nav: &mut NavHeader, artist_photos: &HashMap<String, TextureHandle>, downloads_enabled: bool) -> LibraryActions {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let mut actions = LibraryActions::default();
    if !android_tabs {
        ui.horizontal(|ui| {
            nav.show(ui);
            if !ui_state.browse_landing {
                ui.label(egui::RichText::new(format!("Library / {}", ui_state.section.label())).size(15.0).color(theme_t.text_primary));
            }
            ui.add_space(10.0);
            let cached_albums_hdr = cached_album_groups(ui.ctx(), library);
            ui.label(egui::RichText::new(format!("{} tracks · {} albums", library.tracks.len(), cached_albums_hdr.len())).size(12.5).color(theme_t.text_muted));
        });
    }
    if !ui_state.status_message.is_empty() { ui.label(egui::RichText::new(&ui_state.status_message).size(12.0).color(Color32::from_rgb(92, 224, 148))); }
    ui.add_space(8.0);

    // Full-width sub-pages first.
    if let Some(album_key) = ui_state.open_album.clone() {
        let groups = cached_album_groups(ui.ctx(), library);
        let group = groups.iter().find(|g| g.cover_key() == album_key).cloned();
        match group {
            Some(g) => show_album_page(ui, &g, ui_state, covers, palette, badges, &mut actions),
            None => { ui_state.open_album = None; }
        }
        draw_edit_and_properties_windows(ui.ctx(), library, ui_state, &mut actions, palette);
        return actions;
    }
    if let Some(artist) = ui_state.open_artist.clone() {
        show_artist_page(ui, &artist, library, ui_state, covers, palette, badges, &mut actions, artist_photos);
        draw_edit_and_properties_windows(ui.ctx(), library, ui_state, &mut actions, palette);
        return actions;
    }

    // v1.9 category browser: all 12 categories and the featured vinyl shelf.
    if ui_state.browse_landing && ui_state.open_album.is_none() && ui_state.open_artist.is_none() {
        ui.add_space(2.0);
        let drill_title = if ui_state.browse_genres { Some("Genres") }
            else if ui_state.browse_years { Some("Years") }
            else if ui_state.browse_folders { Some("Folders") }
            else { None };
        if let Some(title) = drill_title {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(egui::RichText::new("‹  All categories").size(13.0)).fill(Color32::TRANSPARENT)).clicked() {
                    ui_state.browse_genres = false;
                    ui_state.browse_years = false;
                    ui_state.browse_folders = false;
                }
                ui.label(egui::RichText::new(title).size(20.0).strong().color(theme_t.text_primary));
                if ui_state.browse_genres {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(egui::RichText::new("Classify").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() {
                            actions.request_genre_automap = true;
                        }
                    });
                }
            });
            ui.add_space(4.0);
            let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
            for tr in &library.tracks {
                let key = if ui_state.browse_genres {
                    tr.genre.trim().to_string()
                } else if ui_state.browse_years {
                    tr.year.clone().unwrap_or_default().trim().to_string()
                } else {
                    tr.file_path.as_deref()
                        .and_then(|p| std::path::Path::new(p).parent())
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default()
                };
                if !key.is_empty() { *counts.entry(key).or_insert(0) += 1; }
            }
            if counts.is_empty() {
                ui.label(egui::RichText::new("Nothing tagged here yet.").size(13.0).color(theme_t.text_muted));
            }
            let salt = if ui_state.browse_genres { "browse_genres" } else if ui_state.browse_years { "browse_years" } else { "browse_folders" };
            egui::ScrollArea::vertical().id_salt(salt).show(ui, |ui| {
                for (key, n) in counts {
                    if browse_row(ui, IconKind::LibraryGrid, &key, &format!("{n} track{}", if n == 1 { "" } else { "s" }), palette).clicked() {
                        let target_sec = if ui_state.browse_genres {
                            ui_state.genre_filter = Some(key.clone());
                            LibrarySection::Genres
                        } else if ui_state.browse_years {
                            ui_state.year_filter = Some(key.clone());
                            LibrarySection::Years
                        } else {
                            ui_state.folder_filter = Some(key);
                            LibrarySection::Folders
                        };
                        ui_state.hi_res_only = false;
                        ui_state.smart_filter = None;
                        ui_state.browse_genres = false;
                        ui_state.browse_years = false;
                        ui_state.browse_folders = false;
                        ui_state.browse_landing = false;
                        ui_state.section = target_sec;
                    }
                    ui.add_space(6.0);
                }
            });
        } else {
            if let Some(summary) = crate::ui::replay_experience::active_replay_summary(ui.ctx()) {
                if let Some(slide) = crate::ui::replay_experience::show_listening_experience_shelf(
                    ui,
                    &summary,
                    palette,
                    true,
                ) {
                    actions.open_replay_slide = Some(slide);
                }
                ui.add_space(12.0);
            }
            ui.label(egui::RichText::new("MEDIA LIBRARY · ALL 12 CATEGORIES").size(11.0).strong().color(theme_t.text_muted));
            ui.add_space(6.0);
            let albums = cached_album_groups(ui.ctx(), library).len();
            let artists = cached_artist_summaries(ui.ctx(), library).len();
            let genres = library.tracks.iter().filter(|tr| !tr.genre.trim().is_empty())
                .map(|tr| tr.genre.trim().to_lowercase()).collect::<std::collections::HashSet<_>>().len();
            let years = library.tracks.iter().filter_map(|tr| tr.year.as_deref()).filter(|y| !y.trim().is_empty())
                .collect::<std::collections::HashSet<_>>().len();
            let mut folder_set: std::collections::BTreeSet<String> = library.watched_folders.iter().cloned().collect();
            for tr in &library.tracks {
                if let Some(f) = tr.file_path.as_deref().and_then(|p| std::path::Path::new(p).parent()) {
                    folder_set.insert(f.to_string_lossy().to_string());
                }
            }
            let hires = library.tracks.iter().filter(|tr| tr.is_hi_res_audio()).count();
            let cats: [(&str, String, IconKind); 12] = [
                ("Local Music / Songs", format!("{} songs", library.tracks.len()), IconKind::LocalMusic),
                ("Hi-Res", format!("{hires} songs"), IconKind::Waveform),
                ("Albums", format!("{albums} albums"), IconKind::Disc),
                ("Artists", format!("{artists} artists"), IconKind::Person),
                ("Album Artists", format!("{artists} artists"), IconKind::AlbumArtist),
                ("Genres", format!("{genres} genres"), IconKind::GenreCluster),
                ("Years", format!("{years} years"), IconKind::Calendar),
                ("Folders", format!("{} folders", folder_set.len()), IconKind::Folder),
                ("Playlists", format!("{} playlists", library.playlists.len()), IconKind::PlaylistLines),
                ("Recently Added", format!("{} songs", library.recently_added_tracks().len()), IconKind::BadgeSeal),
                ("Recently Played", format!("{} songs", library.recently_played_tracks().len()), IconKind::Clock),
                ("Most Played", format!("{} songs", library.most_played_tracks().len()), IconKind::TrendUp),
            ];
            let sb_edge = Rect::from_min_max(
                Pos2::new(ui.max_rect().right() - 10.0, ui.max_rect().top()),
                Pos2::new(ui.max_rect().right(), ui.max_rect().bottom()),
            );
            egui::ScrollArea::vertical().id_salt("v19_browse_categories").auto_shrink([false, false]).scroll_bar_rect(sb_edge).show(ui, |ui| {
                let gap = 10.0;
                let tile_w = ((ui.available_width() - gap * 2.0) / 3.0).max(180.0);
                let mut picked: Option<usize> = None;
                for (row_idx, chunk) in cats.chunks(3).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (col, (label, sub, icon)) in chunk.iter().enumerate() {
                            let idx = row_idx * 3 + col;
                            let (cell, _) = ui.allocate_exact_size(Vec2::new(tile_w, 64.0), Sense::hover());
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cell));
                            if category_tile(&mut child, *icon, label, sub).clicked() { picked = Some(idx); }
                            if idx == 1 { // Hi-Res sticker, painted only (no layout shift)
                                let br = Rect::from_center_size(Pos2::new(cell.right() - 26.0, cell.center().y), Vec2::splat(24.0));
                                ui.painter().image(badges.audio_tex.id(), br, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            }
                        }
                    });
                    ui.add_space(gap);
                }
                if let Some(idx) = picked {
                    match idx {
                        0 => { ui_state.section = LibrarySection::Songs; ui_state.hi_res_only = false; ui_state.smart_filter = None; ui_state.folder_filter = None; ui_state.year_filter = None; ui_state.browse_landing = false; }
                        1 => { ui_state.section = LibrarySection::Songs; ui_state.hi_res_only = true; ui_state.smart_filter = None; ui_state.folder_filter = None; ui_state.year_filter = None; ui_state.browse_landing = false; }
                        2 => { ui_state.section = LibrarySection::Albums; ui_state.hi_res_only = false; ui_state.browse_landing = false; }
                        3 => { ui_state.section = LibrarySection::Artists; ui_state.hi_res_only = false; ui_state.browse_landing = false; }
                        4 => { ui_state.section = LibrarySection::AlbumArtists; ui_state.hi_res_only = false; ui_state.browse_landing = false; }
                        5 => { ui_state.section = LibrarySection::Genres; ui_state.hi_res_only = false; ui_state.browse_landing = false; }
                        6 => { ui_state.hi_res_only = false; ui_state.browse_years = true; }
                        7 => { ui_state.hi_res_only = false; ui_state.browse_folders = true; }
                        8 => { ui_state.section = LibrarySection::Playlists; ui_state.hi_res_only = false; ui_state.browse_landing = false; }
                        9 => { ui_state.section = LibrarySection::RecentlyAdded; ui_state.hi_res_only = false; ui_state.smart_filter = Some(SmartFilter::RecentlyAdded); ui_state.browse_landing = false; }
                        10 => { ui_state.section = LibrarySection::RecentlyPlayed; ui_state.hi_res_only = false; ui_state.smart_filter = Some(SmartFilter::RecentlyPlayed); ui_state.browse_landing = false; }
                        _ => { ui_state.section = LibrarySection::MostPlayed; ui_state.hi_res_only = false; ui_state.smart_filter = Some(SmartFilter::MostPlayed); ui_state.browse_landing = false; }
                    }
                }
                ui.add_space(10.0);
                ui.label(egui::RichText::new("FEATURED VINYL ALBUMS").size(11.0).strong().color(theme_t.text_muted));
                ui.add_space(6.0);
                let all_albums_feat = cached_album_groups(ui.ctx(), library);
                let featured: Vec<AlbumGroup> = all_albums_feat.iter().take(2).cloned().collect();
                let gap = 12.0;
                let card_w = ((ui.available_width() - gap) / 2.0).max(240.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (fi, g) in featured.iter().enumerate() {
                        if fi > 0 { ui.add_space(gap); }
                        let (card, resp) = ui.allocate_exact_size(Vec2::new(card_w, 118.0), Sense::click());
                        let p = ui.painter();
                        crate::ui::glass_shell::paint_glass_painter(p, card, 10.0, crate::ui::glass_renderer::GlassTier::Card, resp.hovered());
                        let sleeve = Rect::from_min_size(card.min + Vec2::new(14.0, 14.0), Vec2::splat(90.0));
                        let cover = covers.get(&g.cover_key()).map(|tex| tex.id());
                        paint_sleeve(p, sleeve, cover, &g.name.chars().next().unwrap_or('R').to_string(), RECHORD_ORANGE.gamma_multiply(0.8), Color32::from_rgb(70, 40, 130), palette);
                        let unfolding_feat = crate::ui::glass_shell::are_unfolding_sleeves_enabled(ui.ctx());
                        let tx = if unfolding_feat { sleeve.right() + sleeve.height() * 0.5 + 16.0 } else { sleeve.right() + 16.0 };
                        p.text(Pos2::new(tx, card.top() + 26.0), egui::Align2::LEFT_CENTER, truncate_lib(&g.name, 22), egui::FontId::proportional(14.5), theme_t.text_primary);
                        p.text(Pos2::new(tx, card.top() + 46.0), egui::Align2::LEFT_CENTER, truncate_lib(&g.artist, 24), egui::FontId::proportional(10.5), theme_t.text_muted);
                        let meta = g.tracks.first().map(|tr| format!("{} · {} tracks", tr.quality_short(), g.tracks.len())).unwrap_or_default();
                        p.text(Pos2::new(tx, card.top() + 66.0), egui::Align2::LEFT_CENTER, meta, egui::FontId::proportional(10.0), theme_t.text_muted);
                        if resp.clicked() { ui_state.open_album_page(g.cover_key()); }
                    }
                });
            });
        }
        draw_edit_and_properties_windows(ui.ctx(), library, ui_state, &mut actions, palette);
        return actions;
    }

    // Toolbar: search + sort + filters (filters only where they apply).
    if android_tabs {
        // Android-style pill segmented control for the library sections.
        egui::Frame::new().fill(Color32::from_rgb(26, 29, 35)).corner_radius(CornerRadius::same(16)).inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                for sec in LibrarySection::ALL {
                    let sel = ui_state.section == sec;
                    if ui.add(egui::Button::new(egui::RichText::new(sec.label()).size(11.5).color(if sel { theme_t.text_primary } else { theme_t.text_secondary })).fill(if sel { palette.accent.gamma_multiply(0.28) } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(12))).clicked() {
                        ui_state.open_section(sec);
                    }
                }
            });
        });
        ui.add_space(4.0);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new(egui::RichText::new("‹ Browse").size(12.5)).fill(Color32::TRANSPARENT)).clicked() {
            ui_state.browse_landing = true;
            ui_state.browse_genres = false;
            ui_state.browse_years = false;
            ui_state.browse_folders = false;
            ui_state.genre_filter = None;
            ui_state.year_filter = None;
            ui_state.folder_filter = None;
            ui_state.smart_filter = None;
            ui_state.hi_res_only = false;
        }
        egui::Frame::new()
            .fill(theme_t.control_fill)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0_f32, theme_t.border))
            .inner_margin(Margin::symmetric(10, 3))
            .show(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut ui_state.search_query).hint_text("Search song, artist, album, FLAC...").frame(false).desired_width(200.0));
            });
        if matches!(ui_state.section, LibrarySection::Songs | LibrarySection::Videos) {
            ui.label(egui::RichText::new("Sort by:").size(12.0).color(theme_t.text_secondary));
            let prev_sort = ui_state.sort_mode;
            egui::ComboBox::from_id_salt("library_sort_combo").selected_text(ui_state.sort_mode.label()).width(172.0).show_ui(ui, |ui| { for mode in LibrarySortMode::ALL { ui.selectable_value(&mut ui_state.sort_mode, mode, mode.label()); } });
            if ui_state.sort_mode != prev_sort { actions.sort_mode_changed = Some(ui_state.sort_mode); }
            if ui.selectable_label(ui_state.favorites_only, "♥ Favorites").clicked() { ui_state.favorites_only = !ui_state.favorites_only; }
            if ui.selectable_label(ui_state.hi_res_only, "Hi-Res/DSD").clicked() { ui_state.hi_res_only = !ui_state.hi_res_only; }
            ui.label(egui::RichText::new("Min ★:").size(12.0).color(theme_t.text_secondary));
            for s in 0..=5_u8 { if ui.selectable_label(ui_state.min_stars == s, if s == 0 { "All".to_string() } else { format!("{s}★+") }).clicked() { ui_state.min_stars = s; } }
        }
    });

    if let Some(old_name) = ui_state.renaming_playlist.clone() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(format!("Rename \u{2018}{old_name}\u{2019}:"));
            let r = ui.add(egui::TextEdit::singleline(&mut ui_state.rename_buf).desired_width(220.0));
            if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Save").clicked() { actions.playlist_rename = Some((old_name.clone(), ui_state.rename_buf.clone())); ui_state.renaming_playlist = None; }
            if ui.button("Cancel").clicked() { ui_state.renaming_playlist = None; }
        });
    }
    if let Some(name) = ui_state.pending_delete_playlist.clone() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Delete playlist \u{2018}{name}\u{2019}? The songs stay in your library.")).color(Color32::from_rgb(232, 116, 116)));
            if ui.button(egui::RichText::new("Delete").color(Color32::from_rgb(232, 116, 116))).clicked() { actions.playlist_delete = Some(name.clone()); ui_state.pending_delete_playlist = None; }
            if ui.button("Cancel").clicked() { ui_state.pending_delete_playlist = None; }
        });
    }

    ui.add_space(6.0); ui.separator(); ui.add_space(6.0);
    let playlist_names: Vec<String> = library.playlists.iter().map(|p| p.name.clone()).collect();

    // Keep the album-art cache warm whatever section is open, so switching to
    // the Albums grid never opens on placeholder letters. Limited to the first
    // album window that fits the texture cache.
    if actions.cover_requests.len() < 12 {
        for g in cached_album_groups(ui.ctx(), library).iter().take(140) {
            if actions.cover_requests.len() >= 12 { break; }
            if !covers.contains_key(&g.cover_key()) {
                if let Some(tr) = g.cover_track() {
                    actions.cover_requests.push((g.cover_key(), tr.clone()));
                }
            }
        }
    }

    match ui_state.section {
        LibrarySection::Songs => {
            let mut filtered = library.filter_and_sort_tracks(&ui_state.search_query, ui_state.favorites_only, ui_state.hi_res_only, false, ui_state.min_stars, None, ui_state.sort_mode);
            if let Some(f) = ui_state.folder_filter.clone() {
                filtered.retain(|t| {
                    t.file_path
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).parent())
                        .map(|p| p.to_string_lossy().eq_ignore_ascii_case(&f))
                        .unwrap_or(false)
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Folder: {f} ({} tracks)", filtered.len())).size(13.0).color(palette.accent));
                    if ui.small_button("Clear").clicked() { ui_state.folder_filter = None; }
                });
            }
            if let Some(y) = ui_state.year_filter.clone() {
                filtered.retain(|t| t.year.as_deref().unwrap_or("").trim() == y.trim());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Year: {y} ({} tracks)", filtered.len())).size(13.0).color(palette.accent));
                    if ui.small_button("Clear").clicked() { ui_state.year_filter = None; }
                });
            }
            if let Some(g) = ui_state.genre_filter.clone() {
                if g == "__UNTAGGED__" {
                    filtered.retain(|t| t.genre.trim().is_empty());
                } else {
                    filtered.retain(|t| t.genre.eq_ignore_ascii_case(&g));
                }
                ui.horizontal(|ui| {
                    let lbl = if g == "__UNTAGGED__" { "Untagged".to_string() } else { format!("Genre: {g}") };
                    ui.label(egui::RichText::new(lbl).size(13.0).color(palette.accent));
                    if ui.small_button("Clear").clicked() { ui_state.genre_filter = None; }
                });
            }
            show_track_list(ui, &filtered, active_track_id, ui_state, badges, palette, &mut actions, &playlist_names, library, true, downloads_enabled);
        }
        LibrarySection::Genres => {
            if let Some(g) = ui_state.genre_filter.clone() {
                let is_untagged_view = g == "__UNTAGGED__";
                let mut filtered = library.filter_and_sort_tracks(&ui_state.search_query, ui_state.favorites_only, ui_state.hi_res_only, false, ui_state.min_stars, None, ui_state.sort_mode);
                if is_untagged_view {
                    filtered.retain(|t| !t.is_video() && t.genre.trim().is_empty());
                } else {
                    filtered.retain(|t| t.genre.trim().eq_ignore_ascii_case(g.trim()));
                }
                ui.horizontal(|ui| {
                    if ui.small_button("‹ All Genres").clicked() { ui_state.genre_filter = None; }
                    let heading = if is_untagged_view {
                        format!("Untagged ({} songs)", filtered.len())
                    } else {
                        format!("Genre: {g} ({} songs)", filtered.len())
                    };
                    ui.label(egui::RichText::new(heading).size(14.0).strong().color(palette.accent));
                    if is_untagged_view && !filtered.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(
                                egui::Button::new(egui::RichText::new(format!("Classify ({})", filtered.len())).strong().color(theme_t.accent_ink))
                                    .fill(palette.accent)
                                    .corner_radius(CornerRadius::same(10)),
                            ).clicked() {
                                actions.request_genre_automap = true;
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                show_track_list(ui, &filtered, active_track_id, ui_state, badges, palette, &mut actions, &playlist_names, library, false, downloads_enabled);
            } else {
                let mut counts: std::collections::BTreeMap<String, (usize, std::collections::HashSet<String>)> = std::collections::BTreeMap::new();
                let mut untagged = 0usize;
                for t in &library.tracks {
                    if t.is_video() { continue; }
                    let g = t.genre.trim();
                    if g.is_empty() { untagged += 1; } else {
                        let entry = counts.entry(g.to_string()).or_default();
                        entry.0 += 1;
                        entry.1.insert(primary_artist_name(&t.artist).to_lowercase());
                    }
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{} genres", counts.len())).size(14.0).strong().color(theme_t.text_primary));
                    if untagged > 0 {
                        if ui.small_button(format!("View {untagged} untagged")).on_hover_text("Inspect all songs missing a genre tag").clicked() {
                            ui_state.genre_filter = Some("__UNTAGGED__".to_string());
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn_label = if untagged > 0 { format!("Classify ({untagged})") } else { "Classify".to_string() };
                        if ui.add(
                            egui::Button::new(egui::RichText::new(btn_label).strong().color(theme_t.accent_ink))
                                .fill(palette.accent)
                                .corner_radius(CornerRadius::same(10)),
                        ).on_hover_text("Scan untagged songs, look up genres online (iTunes, Deezer, MusicBrainz), and write tags losslessly.").clicked() {
                            actions.request_genre_automap = true;
                        }
                    });
                });
                ui.add_space(6.0);
                if counts.is_empty() && untagged == 0 {
                    ui.label(egui::RichText::new("No genres tagged yet — click \"Classify\" to look up and tag untagged songs in your Manage Media Library folders.").size(13.0).color(theme_t.text_muted));
                } else {
                    egui::ScrollArea::vertical().id_salt("library_genres_list").show(ui, |ui| {
                        if untagged > 0 {
                            if browse_row(ui, IconKind::GenreCluster, "Untagged Songs", &format!("{untagged} songs awaiting classification"), palette).clicked() {
                                ui_state.genre_filter = Some("__UNTAGGED__".to_string());
                            }
                            ui.add_space(6.0);
                        }
                        let mut sorted: Vec<(String, usize, usize)> = counts.into_iter().map(|(k, (n, arts))| (k, n, arts.len())).collect();
                        sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                        for (g, n, arts) in sorted {
                            if browse_row(ui, IconKind::GenreCluster, &g, &format!("{n} songs · {arts} artists"), palette).clicked() {
                                ui_state.genre_filter = Some(g);
                            }
                            ui.add_space(6.0);
                        }
                    });
                }
            }
        }
        LibrarySection::Years | LibrarySection::Folders
        | LibrarySection::RecentlyAdded | LibrarySection::RecentlyPlayed | LibrarySection::MostPlayed => {
            let active_smart = ui_state.smart_filter.or(match ui_state.section {
                LibrarySection::RecentlyAdded => Some(SmartFilter::RecentlyAdded),
                LibrarySection::RecentlyPlayed => Some(SmartFilter::RecentlyPlayed),
                LibrarySection::MostPlayed => Some(SmartFilter::MostPlayed),
                _ => None,
            });
            let mut filtered = if let Some(sf) = active_smart {
                // Preserve exact chronological / play-count order of the smart list!
                let mut list = match sf {
                    SmartFilter::RecentlyAdded => library.recently_added_tracks(),
                    SmartFilter::RecentlyPlayed => library.recently_played_tracks(),
                    SmartFilter::MostPlayed => library.most_played_tracks(),
                };
                let q = ui_state.search_query.trim().to_ascii_lowercase();
                if !q.is_empty() {
                    list.retain(|t| {
                        t.title.to_ascii_lowercase().contains(&q)
                            || t.artist.to_ascii_lowercase().contains(&q)
                            || t.album.to_ascii_lowercase().contains(&q)
                    });
                }
                if ui_state.favorites_only {
                    list.retain(|t| t.favorite);
                }
                if ui_state.hi_res_only {
                    list.retain(|t| t.is_hi_res_audio());
                }
                if ui_state.min_stars > 0 {
                    list.retain(|t| t.star_rating >= ui_state.min_stars);
                }
                list
            } else {
                library.filter_and_sort_tracks(&ui_state.search_query, ui_state.favorites_only, ui_state.hi_res_only, false, ui_state.min_stars, None, ui_state.sort_mode)
            };
            if let Some(y) = ui_state.year_filter.clone() {
                filtered.retain(|t| t.year.as_deref().unwrap_or("").trim() == y.trim());
            }
            if let Some(f) = ui_state.folder_filter.clone() {
                filtered.retain(|t| t.file_path.as_deref()
                    .and_then(|p| std::path::Path::new(p).parent())
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default() == f);
            }
            if ui_state.year_filter.is_some() || ui_state.folder_filter.is_some() || active_smart.is_some() || ui_state.hi_res_only {
                ui.horizontal(|ui| {
                    let name = if let Some(sf) = active_smart {
                        match sf {
                            SmartFilter::RecentlyAdded => format!("Recently Added ({} songs)", filtered.len()),
                            SmartFilter::RecentlyPlayed => format!("Recently Played ({} songs)", filtered.len()),
                            SmartFilter::MostPlayed => format!("Most Played ({} songs)", filtered.len()),
                        }
                    } else if let Some(y) = &ui_state.year_filter {
                        y.clone()
                    } else if let Some(f) = &ui_state.folder_filter {
                        f.clone()
                    } else {
                        String::new()
                    };
                    ui.label(egui::RichText::new(name).size(13.0).strong().color(palette.accent));
                    if ui_state.hi_res_only {
                        if ui.small_button("Hi-Res/DSD only ×").on_hover_text("Show all 16-bit and Hi-Res songs").clicked() {
                            ui_state.hi_res_only = false;
                        }
                    }
                    if ui_state.year_filter.is_some() || ui_state.folder_filter.is_some() {
                        if ui.small_button("Clear").clicked() {
                            ui_state.year_filter = None;
                            ui_state.folder_filter = None;
                            ui_state.smart_filter = None;
                        }
                    }
                });
            }
            // Side A-Z index only applies to alphabetical sections, not chronological smart lists.
            let with_index = active_smart.is_none() && !matches!(ui_state.section, LibrarySection::Years | LibrarySection::Genres);
            show_track_list(ui, &filtered, active_track_id, ui_state, badges, palette, &mut actions, &playlist_names, library, with_index, downloads_enabled);
        }
        LibrarySection::Videos => {
            let filtered = library.filter_and_sort_tracks(&ui_state.search_query, ui_state.favorites_only, ui_state.hi_res_only, true, ui_state.min_stars, None, ui_state.sort_mode);
            show_track_list(ui, &filtered, active_track_id, ui_state, badges, palette, &mut actions, &playlist_names, library, true, downloads_enabled);
        }
        LibrarySection::Albums => {
            let filtered = library.filter_and_sort_tracks(&ui_state.search_query, ui_state.favorites_only, ui_state.hi_res_only, false, ui_state.min_stars, None, ui_state.sort_mode);
            let albums = MediaLibrary::group_albums(&filtered);
            show_album_grid(ui, &albums, ui_state, covers, palette, &mut actions);
        }
        LibrarySection::Artists | LibrarySection::AlbumArtists => {
            let search = ui_state.search_query.clone();
            show_artists_list(ui, library, ui_state, palette, &search, covers, artist_photos, &mut actions);
        }
        LibrarySection::Playlists => {
            show_playlists_page(ui, library, ui_state, badges, palette, &mut actions);
        }
    }

    // Playlist editing window
    if let Some(pl_name) = ui_state.editing_playlist.clone() {
        let (mut close_clicked, mut to_add, mut to_remove) = (false, Vec::new(), Vec::new());
        egui::Window::new(format!("Edit Playlist \u{2014} {pl_name}")).collapsible(false).resizable(false).fixed_size(Vec2::new(540.0, 480.0)).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ui.ctx(), |ui| {
            let current = library.playlist_tracks(&pl_name);
            let current_ids: std::collections::HashSet<String> = current.iter().map(|t| t.id.clone()).collect();
            ui.horizontal(|ui| { ui.label(egui::RichText::new(format!("{} song{} in this playlist", current.len(), if current.len() == 1 { "" } else { "s" })).strong()); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if ui.button("Done").clicked() { close_clicked = true; } }); });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("pl_edit_current").max_height(165.0).show(ui, |ui| {
                if current.is_empty() { ui.label(egui::RichText::new("This playlist is empty.").color(theme_t.text_secondary)); }
                for t in &current { ui.horizontal(|ui| { ui.label(egui::RichText::new(truncate_lib(&format!("{} \u{2014} {}", t.title, t.artist), 62))); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if ui.small_button("Remove").clicked() { to_remove.push(t.id.clone()); } }); }); }
            });
            ui.separator(); ui.label(egui::RichText::new("Add songs from your library:").strong());
            ui.add(egui::TextEdit::singleline(&mut ui_state.edit_filter).hint_text("Filter by title, artist or album\u{2026}").desired_width(500.0));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("pl_edit_add").max_height(185.0).show(ui, |ui| {
                let q = ui_state.edit_filter.trim().to_ascii_lowercase();
                if q.is_empty() { ui.label(egui::RichText::new("Type above to search your library.").color(theme_t.text_secondary)); }
                else {
                    let cands: Vec<TrackEntry> = library.tracks.iter().filter(|t| !current_ids.contains(&t.id) && format!("{} {} {}", t.title, t.artist, t.album).to_ascii_lowercase().contains(&q)).take(60).cloned().collect();
                    if cands.is_empty() { ui.label(egui::RichText::new("No matching songs to add.").color(theme_t.text_secondary)); }
                    for t in &cands { ui.horizontal(|ui| { ui.label(egui::RichText::new(truncate_lib(&format!("{} \u{2014} {}", t.title, t.artist), 62))); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if ui.small_button("Add").clicked() { to_add.push(t.id.clone()); } }); }); }
                }
            });
        });
        if close_clicked { ui_state.editing_playlist = None; }
        let mut changed = false;
        for id in &to_remove { library.remove_from_playlist(&pl_name, id); changed = true; }
        for id in &to_add { library.add_to_playlist(&pl_name, id); changed = true; }
        if changed { let _ = library.save(); actions.library_modified = true; }
    }

    draw_edit_and_properties_windows(ui.ctx(), library, ui_state, &mut actions, palette);
    actions
}

// ---------------------------------------------------------------------------
// Track list (Songs / Videos) - full width, no side playlist column.
// ---------------------------------------------------------------------------
#[allow(clippy::too_many_arguments)]
fn show_track_list(ui: &mut Ui, filtered: &[TrackEntry], active_track_id: Option<&str>, ui_state: &mut LibraryUiState, badges: &HiResBadges, palette: &AdaptivePalette, actions: &mut LibraryActions, playlist_names: &[String], library: &mut MediaLibrary, with_index: bool, downloads_enabled: bool) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    if filtered.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("No matching songs in your Media Library yet.").size(16.0).color(theme_t.text_secondary));
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Add folders (audio + video) in Settings > Manage Media Library to import.", ).size(13.0).color(theme_t.text_muted));
        });
        return;
    }
    let (mut fav_toggle_id, mut star_set, mut add_pl): (Option<String>, Option<(String, u8)>, Option<(String, String)>) = (None, None, None);
    let row_h = 56.0;
    // Right-side first-letter index: click a letter/script to jump to the
    // first song whose title starts with it. Works for Latin, Cyrillic,
    // Greek... (their own letters) and groups CJK by script (あ 漢 한).
    let mut index = build_title_index(filtered);
    // Organised order: A-Z, other alphabets, East Asian scripts, # last.
    index.sort_by_key(|(g, _)| index_rank(g));
    // Per-list jump state: the exact ROW of the clicked group, so a letter can
    // never land on a neighbouring group.
    let jump_key = ui.make_persistent_id("library_title_jump");
    let pending_jump = ui.data(|d| d.get_temp::<Option<usize>>(jump_key)).flatten();
    let show_strip = with_index && filtered.len() > 30 && index.len() > 1;
    // Scale with the window: the strip fills the whole right edge (up to a
    // readable cap), like the vinyl/cassette heroes scale with their stage.
    let letter_h = if show_strip { ((ui.available_height() - 8.0) / index.len() as f32).clamp(10.0, 40.0) } else { 0.0 };
    let strip_w = if show_strip { (letter_h * 1.5).max(16.0) } else { 0.0 };
    ui.horizontal_top(|ui| {
    let list_w = (ui.available_width() - if strip_w > 0.0 { strip_w + 4.0 } else { 0.0 }).max(120.0);
    ui.allocate_ui_with_layout(
    Vec2::new(list_w, ui.available_height()),
    egui::Layout::top_down(egui::Align::LEFT),
    |ui| {
    let mut sa = egui::ScrollArea::vertical().id_salt("library_virtual_scroll").auto_shrink([false, false]);
    // show_rows lays rows out with pitch `row_h + item_spacing.y`, so the jump
    // offset must use the same pitch or it lands short of the target group.
    let row_pitch = row_h + ui.spacing().item_spacing.y;
    if let Some(row) = pending_jump {
    sa = sa.vertical_scroll_offset(row as f32 * row_pitch);
    ui.data_mut(|d| d.insert_temp(jump_key, None::<usize>));
    }
    sa.show_rows(ui, row_h, filtered.len(), |ui, row_range| {
        for idx in row_range {
            let track = &filtered[idx];
            let is_playing_this = active_track_id == Some(track.id.as_str());
            let is_selected = ui_state.selected_track_id.as_deref() == Some(track.id.as_str());
            let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
            let row_hovered = ui.ctx().input(|i| i.pointer.hover_pos().map(|p| row_rect.contains(p)).unwrap_or(false));
            // v1.9: zebra stripes like the reference, orange rail on the playing row.
            if idx % 2 == 1 { ui.painter().rect_filled(row_rect, CornerRadius::ZERO, Color32::from_white_alpha(4)); }
            if is_playing_this {
                ui.painter().rect_filled(row_rect, CornerRadius::ZERO, RECHORD_ORANGE.gamma_multiply(0.10));
                ui.painter().rect_filled(Rect::from_min_size(row_rect.left_top(), Vec2::new(3.0, row_rect.height())), CornerRadius::ZERO, RECHORD_ORANGE);
            } else if is_selected { ui.painter().rect_filled(row_rect, CornerRadius::same(6), palette.accent.gamma_multiply(0.14)); }
            else if row_hovered { ui.painter().rect_filled(row_rect, CornerRadius::same(6), theme_t.control_hover); }

            let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(row_rect.shrink(4.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let play_clicked = {
                let (pic_rect, pic_resp) = row_ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                if is_playing_this || row_hovered { draw_icon(row_ui.painter(), IconKind::Play, pic_rect.center(), 9.0, theme_t.text_primary); }
                else { row_ui.painter().text(pic_rect.center(), egui::Align2::CENTER_CENTER, format!("{}", idx + 1), egui::FontId::proportional(12.0), theme_t.text_muted); }
                pic_resp.clicked()
            };
            if play_clicked { actions.play_tracks_at = Some((filtered.to_vec(), idx)); }
            row_ui.add_space(8.0);
            row_ui.vertical(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(truncate_lib(&track.title, 44)).size(13.5).strong().color(theme_t.text_primary)).sense(Sense::click()));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{} \u{00b7} {}", truncate_lib(&track.artist, 26), truncate_lib(&track.album, 26))).size(11.0).color(theme_t.text_muted));
                    if let Some(tag) = track.source_tag() { source_tag_badge(ui, tag); } else { ui.label(egui::RichText::new(track.quality_short()).size(11.0).color(theme_t.text_muted)); }
                    if track.play_count > 0 { ui.label(egui::RichText::new(format!("\u{00b7} {} plays", track.play_count)).size(11.0).color(theme_t.text_muted)); }
                });
            });

            let mut action_clicked = false;
            row_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if (track.is_stream() || track.file_path.is_none())
                    && (track.youtube_video_id.is_some() || track.id.starts_with("ytm::"))
                {
                    let (dr, dresp) = ui.allocate_exact_size(Vec2::splat(24.0), if downloads_enabled { Sense::click() } else { Sense::hover() });
                    let dcol = if downloads_enabled { Color32::from_rgb(78, 198, 240) } else { Color32::from_white_alpha(58) };
                    draw_icon(ui.painter(), IconKind::Download, dr.center(), 8.0, dcol);
                    let dtip = if downloads_enabled { "Download as FLAC" } else { "Download disabled — load a download-capable add-on in Add-ons" };
                    if dresp.on_hover_text(dtip).clicked() && downloads_enabled {
                        action_clicked = true;
                        actions.download_track = Some(track.clone());
                    }
                }
                let (hr, hresp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                draw_icon(ui.painter(), if track.favorite { IconKind::HeartFilled } else { IconKind::HeartOutline }, hr.center(), 10.0, if track.favorite { Color32::from_rgb(245, 92, 118) } else { theme_t.text_secondary });
                if hresp.on_hover_text("Toggle Favorite").clicked() { action_clicked = true; fav_toggle_id = Some(track.id.clone()); }
                let (pr, presp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                draw_icon(ui.painter(), IconKind::PlayNext, pr.center(), 11.0, theme_t.text_primary);
                if presp.on_hover_text("Play Next").clicked() { action_clicked = true; actions.play_next = Some(track.clone()); }
                let (ar, aresp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                draw_icon(ui.painter(), IconKind::AddQueue, ar.center(), 11.0, theme_t.text_primary);
                if aresp.on_hover_text("Add to Queue").clicked() { action_clicked = true; actions.add_to_queue = Some(track.clone()); }
                if !playlist_names.is_empty() {
                    egui::ComboBox::from_id_salt(("pl_add", idx)).selected_text("+").width(32.0).show_ui(ui, |ui| {
                        for pl in playlist_names { if ui.selectable_label(false, pl).clicked() { action_clicked = true; add_pl = Some((pl.clone(), track.id.clone())); } }
                    });
                }
                for s in (1..=5_u8).rev() {
                    let (sr, sresp) = ui.allocate_exact_size(Vec2::new(16.0, 22.0), Sense::click());
                    let filled = s <= track.star_rating;
                    ui.painter().text(sr.center(), egui::Align2::CENTER_CENTER, if filled { "\u{2605}" } else { "\u{2606}" }, egui::FontId::proportional(12.0), if filled { Color32::from_rgb(245, 200, 74) } else { theme_t.text_muted });
                    if sresp.on_hover_text(format!("Rate {s} stars")).clicked() { action_clicked = true; star_set = Some((track.id.clone(), if track.star_rating == s { 0 } else { s })); }
                }
                if track.is_hi_res_video() { badges.show_video(ui, 22.0); } else { source_quality_badge(ui, &track.format, track.bit_depth, track.sample_rate, badges); }
                ui.label(egui::RichText::new(track.duration_mm_ss()).size(11.5).color(theme_t.text_muted));
            });

            // v1.05 rebuild: double click plays, single click only highlights,
            // right click opens the track menu.
            track_context_menu(&row_resp, track, ui_state);
            if row_resp.double_clicked() {
                actions.play_tracks_at = Some((filtered.to_vec(), idx));
            } else if row_resp.clicked() && !action_clicked && !play_clicked {
                ui_state.selected_track_id = Some(track.id.clone());
            }
        }
    });
    },
    );
    // The index strip itself, pinned to the right edge of the list.
    if strip_w > 0.0 {
    ui.vertical(|ui| {
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let font = egui::FontId::proportional((letter_h * 0.70).clamp(8.0, 26.0));
    for (grp, first_row) in &index {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(strip_w, letter_h), Sense::click());
    let p = ui.painter();
    let hot = resp.hovered();
    if hot { p.rect_filled(r, CornerRadius::same(4), theme_t.control_hover); }
    p.text(r.center(), egui::Align2::CENTER_CENTER, grp, font.clone(), if hot { palette.accent } else { theme_t.text_secondary });
    if resp.clicked() { ui.data_mut(|d| d.insert_temp(jump_key, Some(*first_row))); }
    }
    });
    }
    });
    if let Some(id) = fav_toggle_id { library.toggle_favorite(&id); let _ = library.save(); actions.library_modified = true; }
    if let Some((id, stars)) = star_set { library.set_star_rating(&id, stars); let _ = library.save(); actions.library_modified = true; }
    if let Some((pl, id)) = add_pl { library.add_to_playlist(&pl, &id); let _ = library.save(); actions.library_modified = true; }
}

/// First-letter/character index for a track list: one entry per group in list
/// order, holding the group label and the first row it appears at.
fn build_title_index(tracks: &[TrackEntry]) -> Vec<(String, usize)> {
    build_name_index(tracks.iter().map(|t| t.title.as_str()))
}

/// Same index over any sequence of names (albums, artists...).
fn build_name_index<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for (row, n) in names.enumerate() {
        let Some(g) = title_index_group(n) else { continue };
        if !out.iter().any(|(k, _)| *k == g) {
            out.push((g, row));
        }
    }
    out
}

/// Draws the right-side letter index strip and returns the clicked group.
/// Entry height is passed in so the strip scales with its list.
fn letter_index_strip(ui: &mut Ui, index: &[(String, usize)], letter_h: f32, strip_w: f32, palette: &AdaptivePalette) -> Option<String> {
    let mut clicked = None;
    ui.vertical(|ui| {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let font = egui::FontId::proportional((letter_h * 0.70).clamp(8.0, 26.0));
        for (grp, _) in index {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(strip_w, letter_h), Sense::click());
            let p = ui.painter();
            let hot = resp.hovered();
            if hot { p.rect_filled(r, CornerRadius::same(4), Color32::from_white_alpha(24)); }
            p.text(r.center(), egui::Align2::CENTER_CENTER, grp, font.clone(), if hot { palette.accent } else { Color32::from_gray(170) });
            if resp.clicked() { clicked = Some(grp.clone()); }
        }
    });
    clicked
}

/// Index group of a title's FIRST character. Punctuation and symbols fold
/// into `#` (a title opening with a quote is not a "P"); digits also fold
/// into `#`. Latin, Cyrillic, Greek and other alphabets keep their own
/// (uppercased) letter; East Asian scripts group per script so the strip
/// stays short.
fn title_index_group(title: &str) -> Option<String> {
    let c = title.trim_start().chars().next()?;
    if c.is_numeric() || !c.is_alphanumeric() {
        return Some("#".to_string());
    }
    let label = match c as u32 {
        0x3040..=0x30FF => "あ",
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => "漢",
        0x1100..=0x11FF | 0xAC00..=0xD7AF => "한",
        0x0E00..=0x0E7F => "ก",
        0x0600..=0x06FF => "ا",
        0x0590..=0x05FF => "א",
        0x0900..=0x097F => "अ",
        _ => return Some(c.to_uppercase().next().unwrap_or(c).to_string()),
    };
    Some(label.to_string())
}

/// Display order of the index: ASCII letters A-Z first, then other alphabets
/// (Cyrillic, Greek...), then East Asian scripts, with `#` last.
fn index_rank(g: &str) -> (u8, u32) {
    if g == "#" {
        return (3, 0);
    }
    let c = g.chars().next().unwrap_or(' ');
    let cp = c as u32;
    if c.is_ascii_alphabetic() {
        return (0, cp);
    }
    match cp {
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x1100..=0x11FF
        | 0xAC00..=0xD7AF | 0x0E00..=0x0E7F | 0x0600..=0x06FF | 0x0590..=0x05FF | 0x0900..=0x097F => (2, cp),
        _ => (1, cp),
    }
}

fn show_album_grid(ui: &mut Ui, albums: &[AlbumGroup], ui_state: &mut LibraryUiState, covers: &HashMap<String, TextureHandle>, palette: &AdaptivePalette, actions: &mut LibraryActions) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());    if albums.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| { ui.label(egui::RichText::new("No albums to show yet.").size(16.0).color(theme_t.text_secondary)); });
        return;
    }
    let (card_w, gap) = (168.0_f32, 12.0_f32);
    // Right-side letter index, the same strip as the Songs category.
    let mut index = build_name_index(albums.iter().map(|g| g.name.as_str()));
    index.sort_by_key(|(g, _)| index_rank(g));
    let jump_key = ui.make_persistent_id("album_letter_jump");
    let pending = ui.data(|d| d.get_temp::<Option<String>>(jump_key)).flatten();
    let show_strip = albums.len() > 30 && index.len() > 1;
    let letter_h = if show_strip { ((ui.available_height() - 10.0) / index.len() as f32).clamp(10.0, 40.0) } else { 0.0 };
    let strip_w = if show_strip { (letter_h * 1.5).max(16.0) } else { 0.0 };
    ui.horizontal_top(|ui| {
    let list_w = (ui.available_width() - if strip_w > 0.0 { strip_w + 4.0 } else { 0.0 }).max(160.0);
    ui.allocate_ui_with_layout(Vec2::new(list_w, ui.available_height()), egui::Layout::top_down(egui::Align::LEFT), |ui| {
    egui::ScrollArea::vertical().id_salt("album_grid_scroll").auto_shrink([false, false]).show(ui, |ui| {
        let cols = (((ui.available_width() + gap) / (card_w + gap)).floor() as usize).max(1);
        let mut last_letter = String::new();
        let mut jumped = false;
        for chunk in albums.chunks(cols) {
            if let Some(first) = chunk.first() {
                let letter = first.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "#".into());
                if letter != last_letter {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&letter).size(17.0).strong().color(theme_t.text_primary));
                    last_letter = letter;
                }
            }
            let row = ui.horizontal(|ui| {
                for g in chunk {
                    // Square cover with a third of a record out right must fit
                    // the tile: 12 + side + side/3 <= card_w.
                    let unfolding = crate::ui::glass_shell::are_unfolding_sleeves_enabled(ui.ctx());
                    let sleeve_side = if unfolding { ((card_w - 24.0) * 3.0 / 4.0).max(60.0) } else { (card_w - 24.0).max(60.0) };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, sleeve_side + 60.0), Sense::click());
                    // Viewport culling: skip off-screen album cards (cuts 2,000+ sleeve meshes & off-screen VRAM loads to ~24!)
                    if !rect.intersects(ui.clip_rect()) {
                        continue;
                    }
                    let p = ui.painter();
                    crate::ui::glass_shell::paint_glass_painter(p, rect, 10.0, crate::ui::glass_renderer::GlassTier::Card, resp.hovered());
                    let sleeve = Rect::from_min_size(rect.min + Vec2::new(12.0, 12.0), Vec2::splat(sleeve_side));
                    // On-screen covers are pinned so eviction can never blink them.
                    if rect.intersects(ui.clip_rect()) {
                        actions.pinned_covers.push(g.cover_key());
                    }
                    let cover = covers.get(&g.cover_key()).map(|t| t.id());
                    if cover.is_none() {
                        if let Some(tr) = g.cover_track() {
                            if actions.cover_requests.len() < 6 && !actions.cover_requests.iter().any(|(k, _)| k == &g.cover_key()) {
                                actions.cover_requests.push((g.cover_key(), tr.clone()));
                            }
                        }
                    }
                    paint_sleeve(p, sleeve, cover, &g.name.chars().next().unwrap_or('R').to_string(), RECHORD_ORANGE.gamma_multiply(0.8), Color32::from_rgb(70, 40, 130), palette);
                    let tokens = crate::ui::theme::theme_tokens(ui.ctx());
                    let text_left = rect.left() + 12.0;
                    let right_edge = if unfolding { (sleeve.right() + sleeve_side / 3.0).min(rect.right() - 10.0) } else { sleeve.right().min(rect.right() - 10.0) };
                    let name_max_w = (right_edge - text_left).max(30.0);
                    let clip_p = p.with_clip_rect(rect.shrink2(Vec2::new(8.0, 0.0)));
                    let title_font = egui::FontId::proportional(12.5);
                    let artist_font = egui::FontId::proportional(10.5);
                    clip_p.text(Pos2::new(text_left, sleeve.bottom() + 8.0), egui::Align2::LEFT_TOP, crate::ui::glass_shell::truncate_to_width(p, &g.name, title_font.clone(), name_max_w), title_font, tokens.text_primary);
                    clip_p.text(Pos2::new(text_left, sleeve.bottom() + 25.0), egui::Align2::LEFT_TOP, crate::ui::glass_shell::truncate_to_width(p, &g.artist, artist_font.clone(), name_max_w), artist_font, tokens.text_secondary);
                    if resp.clicked() { ui_state.open_album_page(g.cover_key()); }
                }
            });
            // Scroll to the clicked letter's first row (next frame).
            if !jumped {
                if let Some(grp) = &pending {
                    if chunk.first().and_then(|g| title_index_group(&g.name)).as_deref() == Some(grp.as_str()) {
                        ui.scroll_to_rect(row.response.rect, Some(egui::Align::Min));
                        jumped = true;
                    }
                }
            }
        }
    });
    if pending.is_some() {
        ui.data_mut(|d| d.insert_temp(jump_key, None::<String>));
    }
    });
    if strip_w > 0.0 {
        if let Some(grp) = letter_index_strip(ui, &index, letter_h, strip_w, palette) {
            ui.data_mut(|d| d.insert_temp(jump_key, Some(grp)));
        }
    }
    });
}

fn show_artists_list(ui: &mut Ui, library: &MediaLibrary, ui_state: &mut LibraryUiState, palette: &AdaptivePalette, search: &str, covers: &HashMap<String, TextureHandle>, artist_photos: &HashMap<String, TextureHandle>, actions: &mut LibraryActions) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let q = search.trim().to_lowercase();
    let cached_artists = cached_artist_summaries(ui.ctx(), library);
    let artists: Vec<&ArtistSummary> = cached_artists
        .iter()
        .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q))
        .collect();
    if artists.is_empty() {
        ui.label(egui::RichText::new("No artists in your library yet.").size(15.0).color(theme_t.text_secondary));
        return;
    }
    let cached_albums = cached_album_groups(ui.ctx(), library);
    let (card_w, gap) = (128.0_f32, 10.0_f32);
    // Right-side letter index, the same strip as the Songs category.
    let mut index = build_name_index(artists.iter().map(|a| a.name.as_str()));
    index.sort_by_key(|(g, _)| index_rank(g));
    let jump_key = ui.make_persistent_id("artists_letter_jump");
    let pending = ui.data(|d| d.get_temp::<Option<String>>(jump_key)).flatten();
    let show_strip = artists.len() > 30 && index.len() > 1;
    let letter_h = if show_strip { ((ui.available_height() - 10.0) / index.len() as f32).clamp(10.0, 40.0) } else { 0.0 };
    let strip_w = if show_strip { (letter_h * 1.5).max(16.0) } else { 0.0 };
    ui.horizontal_top(|ui| {
    let list_w = (ui.available_width() - if strip_w > 0.0 { strip_w + 4.0 } else { 0.0 }).max(160.0);
    ui.allocate_ui_with_layout(Vec2::new(list_w, ui.available_height()), egui::Layout::top_down(egui::Align::LEFT), |ui| {
    egui::ScrollArea::vertical().id_salt("artists_list_scroll").auto_shrink([false, false]).show(ui, |ui| {
        let cols = (((ui.available_width() + gap) / (card_w + gap)).floor() as usize).max(1);
        let mut jumped = false;
        for chunk in artists.chunks(cols) {
            let row = ui.horizontal(|ui| {
                for a in chunk {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, 158.0), Sense::click());
                    // Viewport culling: skip off-screen artist tiles completely!
                    if !rect.intersects(ui.clip_rect()) {
                        continue;
                    }
                    let photo_key = artist_key(&a.name);
                    if resp.hovered() { ui.painter().rect_filled(rect, CornerRadius::same(10), theme_t.control_hover); }
                    let circle = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 54.0), Vec2::splat(104.0));
                    let radius = CornerRadius::same((circle.width() / 2.0) as u8);
                    if let Some(tex) = artist_photos.get(&photo_key) {
                        ui.put(circle, egui::Image::new((tex.id(), circle.size())).corner_radius(radius));
                    } else if let Some(tex) = covers.get(&a.cover_key) {
                        ui.put(circle, egui::Image::new((tex.id(), circle.size())).corner_radius(radius));
                    } else {
                        ui.painter().circle_filled(circle.center(), circle.width() / 2.0, mix_color(palette.button_fill, palette.accent, 0.30));
                        ui.painter().text(circle.center(), egui::Align2::CENTER_CENTER, album_initials(&a.name), egui::FontId::proportional(28.0), theme_t.text_primary);
                    }
                    ui.painter().circle_stroke(circle.center(), circle.width() / 2.0, Stroke::new(1.0_f32, theme_t.border));
                    // On-screen photos are pinned so eviction never blinks them out.
                    actions.pinned_covers.push(format!("artistphoto:{photo_key}"));
                    // Only request photos/covers for VISIBLE artist tiles (using cached_albums -> O(1) lookup, no cloning!)
                    if !artist_photos.contains_key(&photo_key) && actions.artist_photo_requests.len() < 3 && !actions.artist_photo_requests.contains(&a.name) {
                        actions.artist_photo_requests.push(a.name.clone());
                    }
                    if !covers.contains_key(&a.cover_key) && actions.cover_requests.len() < 6 && !actions.cover_requests.iter().any(|(k, _)| k == &a.cover_key) {
                        if let Some(g) = cached_albums.iter().find(|g| g.cover_key() == a.cover_key) {
                            if let Some(t) = g.cover_track() { actions.cover_requests.push((a.cover_key.clone(), t.clone())); }
                        }
                    }
                    ui.painter().text(Pos2::new(rect.center().x, rect.top() + 116.0), egui::Align2::CENTER_TOP, truncate_lib(&a.name, 16), egui::FontId::proportional(12.5), theme_t.text_primary);
                    ui.painter().text(Pos2::new(rect.center().x, rect.top() + 134.0), egui::Align2::CENTER_TOP, format!("{} albums · {} songs", a.albums, a.songs), egui::FontId::proportional(9.5), theme_t.text_muted);
                    if resp.clicked() { ui_state.open_artist_page(a.name.clone()); }
                }
            });
            // Scroll to the clicked letter's first row (next frame).
            if !jumped {
                if let Some(grp) = &pending {
                    if chunk.first().and_then(|a| title_index_group(&a.name)).as_deref() == Some(grp.as_str()) {
                        ui.scroll_to_rect(row.response.rect, Some(egui::Align::Min));
                        jumped = true;
                    }
                }
            }
            ui.add_space(6.0);
        }
    });
    if pending.is_some() {
        ui.data_mut(|d| d.insert_temp(jump_key, None::<String>));
    }
    });
    if strip_w > 0.0 {
        if let Some(grp) = letter_index_strip(ui, &index, letter_h, strip_w, palette) {
            ui.data_mut(|d| d.insert_temp(jump_key, Some(grp)));
        }
    }
    });
}

fn show_playlists_page(ui: &mut Ui, library: &mut MediaLibrary, ui_state: &mut LibraryUiState, badges: &HiResBadges, palette: &AdaptivePalette, actions: &mut LibraryActions) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    // Detail page for the selected playlist / Smart Mix.
    if let Some(name) = ui_state.selected_playlist.clone() {
        if ui.button("◀ Playlists").clicked() { if !ui_state.sub_back() { ui_state.selected_playlist = None; } return; }
        let (tracks, is_smart) = match SmartPlaylistKind::ALL.iter().copied().find(|k| library.build_smart_playlist(*k).title == name) {
            Some(kind) => (library.build_smart_playlist(kind).tracks, true),
            None => (library.playlist_tracks(&name), false),
        };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(&name).size(22.0).strong().color(theme_t.text_primary));
                ui.label(egui::RichText::new(format!("{} songs \u{00b7} {}{}", tracks.len(), fmt_total(tracks.iter().map(|t| t.duration_secs).sum()), if is_smart { " \u{00b7} Smart Mix" } else { "" })).size(12.0).color(theme_t.text_muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("+ Queue").clicked() { actions.queue_tracks.extend(tracks.clone()); }
                if ui.button("⤨ Shuffle").clicked() { actions.play_album_shuffled = Some(tracks.clone()); }
                if ui.add(egui::Button::new(egui::RichText::new("▶ Play all").strong().color(theme_t.accent_ink)).fill(palette.accent)).clicked() { actions.play_tracks_at = Some((tracks.clone(), 0)); }
            });
        });
        ui.add_space(6.0); ui.separator(); ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("playlist_detail_tracks").auto_shrink([false, false]).show(ui, |ui| {
            for (i, t) in tracks.iter().enumerate() { show_simple_track_row(ui, t, i, ui_state, badges, palette, actions); }
        });
        return;
    }

    ui.horizontal(|ui| {
        let resp = ui.add(egui::TextEdit::singleline(&mut ui_state.new_playlist_name).hint_text("New playlist...").desired_width(220.0));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_sized(Vec2::new(26.0, 22.0), egui::Button::new("+").corner_radius(CornerRadius::same(6))).on_hover_text("Create playlist").clicked() || enter) && !ui_state.new_playlist_name.trim().is_empty() {
            library.create_playlist(&ui_state.new_playlist_name); let _ = library.save(); ui_state.new_playlist_name.clear(); actions.library_modified = true;
        }
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical().id_salt("playlists_page_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.label(egui::RichText::new("Smart Mixes").size(13.5).strong().color(theme_t.text_primary));
        ui.add_space(4.0);
        for kind in SmartPlaylistKind::ALL {
            if kind == SmartPlaylistKind::HiResAudiophileShowcase { continue; }
            let mix = library.build_smart_playlist(kind);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
            if resp.hovered() { ui.painter().rect_filled(rect, CornerRadius::same(8), theme_t.control_hover); }
            ui.painter().text(Pos2::new(rect.left() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, truncate_lib(&mix.title, 40), egui::FontId::proportional(12.5), theme_t.text_primary);
            ui.painter().text(Pos2::new(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, format!("{}", mix.tracks.len()), egui::FontId::proportional(11.0), theme_t.text_muted);
            if resp.clicked() { ui_state.open_playlist_page(mix.title.clone()); }
        }
        ui.add_space(8.0); ui.separator(); ui.add_space(4.0);
        ui.label(egui::RichText::new("Playlists").size(13.5).strong().color(theme_t.text_primary));
        ui.add_space(4.0);
        if library.playlists.is_empty() { ui.label(egui::RichText::new("No playlists yet - create one above.").size(12.0).color(theme_t.text_muted)); }
        for pl in &library.playlists {
            let pl_name = pl.name.clone();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let menu_slot_w = 30.0;
                let row_w = (ui.available_width() - menu_slot_w).max(60.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 30.0), Sense::click());
                if resp.hovered() { ui.painter().rect_filled(rect, CornerRadius::same(8), theme_t.control_hover); }
                ui.painter().text(Pos2::new(rect.left() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, truncate_lib(&pl.name, 30), egui::FontId::proportional(12.5), theme_t.text_primary);
                ui.painter().text(Pos2::new(rect.right() - 12.0, rect.center().y), egui::Align2::RIGHT_CENTER, format!("{}", pl.track_ids.len()), egui::FontId::proportional(10.5), theme_t.text_muted);
                if resp.clicked() { ui_state.open_playlist_page(pl_name.clone()); }

                ui.scope(|ui| {
                    ui.spacing_mut().button_padding = Vec2::new(4.0, 2.0);
                    let btn_id = ui.id().with(("pl_dots_page", &pl_name));
                    let (btn_rect, btn_resp) = ui.allocate_exact_size(Vec2::new(26.0, 28.0), Sense::click());
                    if btn_resp.hovered() { ui.painter().rect_filled(btn_rect, CornerRadius::same(6), theme_t.control_hover); }
                    paint_vertical_dots(ui.painter(), btn_rect.center(), theme_t.text_secondary);
                    if btn_resp.clicked() { ui.memory_mut(|m| m.toggle_popup(btn_id)); }
                    egui::popup_below_widget(ui, btn_id, &btn_resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                        ui.set_min_width(136.0);
                        if ui.button("Play Now").clicked() { actions.playlist_play_now = Some(pl_name.clone()); }
                        if ui.button("Play Next").clicked() { actions.playlist_play_next = Some(pl_name.clone()); }
                        if ui.button("Edit").clicked() { ui_state.editing_playlist = Some(pl_name.clone()); ui_state.edit_filter.clear(); }
                        if ui.button("Change Name").clicked() { ui_state.rename_buf = pl_name.clone(); ui_state.renaming_playlist = Some(pl_name.clone()); }
                        ui.separator();
                        if ui.button("Delete Playlist\u{2026}").clicked() { ui_state.pending_delete_playlist = Some(pl_name.clone()); }
                    });
                });
            });
            ui.add_space(3.0);
        }
    });
}

fn show_album_page(ui: &mut Ui, group: &AlbumGroup, ui_state: &mut LibraryUiState, covers: &HashMap<String, TextureHandle>, palette: &AdaptivePalette, badges: &HiResBadges, actions: &mut LibraryActions) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    if ui.button("◀ Albums").clicked() { if !ui_state.sub_back() { ui_state.open_album = None; } }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (cover_rect, _) = ui.allocate_exact_size(Vec2::splat(140.0), Sense::hover());
        paint_cover(ui, cover_rect, group, covers, palette, actions);
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(&group.name).size(24.0).strong().color(theme_t.text_primary));
            ui.label(egui::RichText::new(&group.artist).size(14.0).color(theme_t.text_secondary));
            ui.label(egui::RichText::new(format!("{} songs · {}", group.tracks.len(), fmt_total(group.total_duration_secs()))).size(12.0).color(theme_t.text_muted));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(egui::RichText::new("▶ Play all").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() {
                    actions.play_tracks_at = Some((group.tracks.clone(), 0));
                }
                if ui.button("⤨ Shuffle").clicked() { actions.play_album_shuffled = Some(group.tracks.clone()); }
                if ui.button("+ Queue").clicked() { actions.queue_tracks.extend(group.tracks.clone()); }
            });
        });
    });
    ui.add_space(10.0); ui.separator(); ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("album_page_tracks").auto_shrink([false, false]).show(ui, |ui| {
        for (i, t) in group.tracks.iter().enumerate() {
            show_simple_track_row(ui, t, i, ui_state, badges, palette, actions);
        }
    });
}

fn show_artist_page(ui: &mut Ui, artist: &str, library: &mut MediaLibrary, ui_state: &mut LibraryUiState, covers: &HashMap<String, TextureHandle>, palette: &AdaptivePalette, badges: &HiResBadges, actions: &mut LibraryActions, artist_photos: &HashMap<String, TextureHandle>) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    if ui.button("◀ Library").clicked() { if !ui_state.sub_back() { ui_state.open_artist = None; } }
    let groups = library.artist_album_groups(artist);
    let song_count: usize = groups.iter().map(|g| g.tracks.len()).sum();
    let total: f64 = groups.iter().map(|g| g.total_duration_secs()).sum();
    ui.add_space(6.0);
    // Hero card in the artwork's accent language (Android-style wash + photo).
    egui::Frame::new()
        .fill(mix_color(palette.card_fill, palette.accent, 0.20))
        .corner_radius(CornerRadius::same(16))
        .stroke(Stroke::new(1.0_f32, theme_t.border))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (av_rect, _) = ui.allocate_exact_size(Vec2::splat(100.0), Sense::hover());
                if let Some(tex) = artist_photos.get(&artist_key(artist)) {
                    ui.painter().image(tex.id(), av_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                } else {
                    ui.painter().rect_filled(av_rect, CornerRadius::same(14), palette.accent.gamma_multiply(0.30));
                    ui.painter().text(av_rect.center(), egui::Align2::CENTER_CENTER, album_initials(artist), egui::FontId::proportional(34.0), Color32::from_white_alpha(210));
                    actions.artist_photo_requests.push(artist.to_string());
                }
                ui.painter().rect_stroke(av_rect, CornerRadius::same(14), Stroke::new(1.0_f32, theme_t.border), egui::StrokeKind::Inside);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(artist).size(28.0).strong().color(theme_t.text_primary));
                    ui.label(egui::RichText::new(format!("{} albums · {} songs · {}", groups.len(), song_count, fmt_total(total))).size(12.5).color(theme_t.text_secondary));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(egui::RichText::new("▶ Play all").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() {
                            let all: Vec<TrackEntry> = groups.iter().flat_map(|g| g.tracks.clone()).collect();
                            actions.play_tracks_at = Some((all, 0));
                        }
                        if ui.button("⤨ Shuffle").clicked() {
                            let all: Vec<TrackEntry> = groups.iter().flat_map(|g| g.tracks.clone()).collect();
                            actions.play_album_shuffled = Some(all);
                        }
                    });
                });
            });
        });
    ui.add_space(8.0);
    ui.label(egui::RichText::new("In your library").size(16.0).strong().color(theme_t.text_primary));
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("artist_page_scroll").auto_shrink([false, false]).show(ui, |ui| {
        for g in &groups {
            ui.horizontal(|ui| {
                let (thumb, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                paint_cover(ui, thumb, g, covers, palette, actions);
                if ui.add(egui::Label::new(egui::RichText::new(&g.name).size(14.0).strong().color(theme_t.text_primary)).sense(Sense::click())).clicked() {
                    ui_state.open_album_page(g.cover_key());
                }
                ui.label(egui::RichText::new(g.year.clone().unwrap_or_default()).size(11.0).color(theme_t.text_muted));
            });
            for (i, t) in g.tracks.iter().enumerate() {
                show_simple_track_row(ui, t, i, ui_state, badges, palette, actions);
            }
            ui.add_space(8.0);
        }
    });
}

fn show_simple_track_row(ui: &mut Ui, track: &TrackEntry, index: usize, ui_state: &mut LibraryUiState, badges: &HiResBadges, palette: &AdaptivePalette, actions: &mut LibraryActions) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let is_selected = ui_state.selected_track_id.as_deref() == Some(track.id.as_str());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    if is_selected { ui.painter().rect_filled(rect, CornerRadius::same(6), palette.accent.gamma_multiply(0.18)); }
    else if resp.hovered() { ui.painter().rect_filled(rect, CornerRadius::same(6), theme_t.control_hover); }
    let num = track.track_number.map(|n| n.to_string()).unwrap_or_else(|| format!("{}", index + 1));
    ui.painter().text(Pos2::new(rect.left() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, num, egui::FontId::proportional(11.5), theme_t.text_muted);
    ui.painter().text(Pos2::new(rect.left() + 38.0, rect.center().y), egui::Align2::LEFT_CENTER, truncate_lib(&track.title, 48), egui::FontId::proportional(13.0), theme_t.text_primary);
    ui.painter().text(Pos2::new(rect.left() + rect.width() * 0.55, rect.center().y), egui::Align2::LEFT_CENTER, truncate_lib(&track.artist, 24), egui::FontId::proportional(11.0), theme_t.text_muted);
    ui.painter().text(Pos2::new(rect.right() - 50.0, rect.center().y), egui::Align2::RIGHT_CENTER, track.duration_mm_ss(), egui::FontId::proportional(11.0), theme_t.text_muted);
    let tag_rect = Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.center().y), Vec2::new(18.0, 18.0));
    if track.is_dsd() { badges.put_dsd_at(ui, tag_rect); } else if track.is_hi_res_audio() { badges.put_audio_at(ui, tag_rect); }
    track_context_menu(&resp, track, ui_state);
    if resp.double_clicked() {
        actions.play_tracks_at = Some((vec![track.clone()], 0));
    } else if resp.clicked() {
        ui_state.selected_track_id = Some(track.id.clone());
    }
}

fn draw_edit_and_properties_windows(ctx: &egui::Context, library: &mut MediaLibrary, ui_state: &mut LibraryUiState, actions: &mut LibraryActions, palette: &AdaptivePalette) {
    let theme_t = crate::ui::theme::theme_tokens(ctx);
    // Edit information
    if let Some(id) = ui_state.editing_track.clone() {
        if let Some(track) = library.tracks.iter().find(|t| t.id == id).cloned() {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Edit track information").collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
                egui::Grid::new("edit_track_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    ui.label("Title");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.edit_buf.title).desired_width(280.0));
                    ui.end_row();
                    ui.label("Artist");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.edit_buf.artist).desired_width(280.0));
                    ui.end_row();
                    ui.label("Album");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.edit_buf.album).desired_width(280.0));
                    ui.end_row();
                    ui.label("Track #");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.edit_buf.track_number).desired_width(80.0));
                    ui.end_row();
                    ui.label("Genre");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.edit_buf.genre).desired_width(280.0));
                    ui.end_row();
                    ui.label("Year");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.edit_buf.year).desired_width(80.0));
                    ui.end_row();
                });
                if let Some(path) = &track.file_path {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("File location").size(11.5).color(theme_t.text_muted));
                    ui.label(egui::RichText::new(path).size(11.0).color(theme_t.text_secondary));
                    if ui.link("Open file location").clicked() { reveal_in_explorer(&track); }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Save").strong().color(theme_t.accent_ink)).fill(palette.accent)).clicked() { save = true; }
                    if ui.button("Cancel").clicked() { cancel = true; }
                });
            });
            if save {
                if let Some(t) = library.tracks.iter_mut().find(|t| t.id == id) {
                    let b = &ui_state.edit_buf;
                    t.title = b.title.trim().to_string();
                    t.artist = b.artist.trim().to_string();
                    t.album = b.album.trim().to_string();
                    t.track_number = b.track_number.trim().parse::<u32>().ok();
                    let new_genre = b.genre.trim().to_string();
                    if !new_genre.is_empty() && new_genre != t.genre {
                        if let Some(ref fp) = t.file_path {
                            actions.write_genre_file_tag = Some((fp.clone(), new_genre.clone()));
                        }
                    }
                    t.genre = new_genre;
                    t.year = { let y = b.year.trim(); if y.is_empty() { None } else { Some(y.to_string()) } };
                }
                let _ = library.save();
                actions.library_modified = true;
                ui_state.status_message = "Track information updated in the Media Library.".into();
            }
            if save || cancel || !open { ui_state.editing_track = None; }
        } else {
            ui_state.editing_track = None;
        }
    }

    // Properties
    if let Some(id) = ui_state.properties_track.clone() {
        if let Some(t) = library.tracks.iter().find(|t| t.id == id).cloned() {
            let mut open = true;
            egui::Window::new("Properties").collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
                egui::Grid::new("props_track_grid").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                    let kv = |ui: &mut egui::Ui, k: &str, v: String| { ui.label(egui::RichText::new(k).size(11.5).color(theme_t.text_muted)); ui.label(egui::RichText::new(v).size(12.0).color(theme_t.text_primary)); ui.end_row(); };
                    kv(ui, "Title", t.title.clone());
                    kv(ui, "Artist", t.artist.clone());
                    kv(ui, "Album", t.album.clone());
                    kv(ui, "Track", t.track_number.map(|n| n.to_string()).unwrap_or_default());
                    kv(ui, "Genre", t.genre.clone());
                    kv(ui, "Year", t.year.clone().unwrap_or_default());
                    kv(ui, "Duration", t.duration_mm_ss());
                    kv(ui, "Bit rate", format!("{} Kbps", t.bitrate_kbps));
                    kv(ui, "Sample rate", format!("{} Hz", t.sample_rate));
                    kv(ui, "Bit depth", t.bit_depth.map(|b| format!("{b} bit")).unwrap_or_default());
                    kv(ui, "Item type", format!(".{}", t.format.to_lowercase()));
                    kv(ui, "Source", t.source_label.clone());
                    if let Some(p) = &t.file_path {
                        kv(ui, "File location", p.clone());
                        let emb = if crate::lyrics::read_embedded_lyrics(std::path::Path::new(p)).is_some() {
                            "Embedded in file"
                        } else {
                            "None (auto-embeds when fetched)"
                        };
                        kv(ui, "Embedded lyrics", emb.to_string());
                    }
                });
                if ui.link("Open file location").clicked() { reveal_in_explorer(&t); }
            });
            if !open { ui_state.properties_track = None; }
        } else {
            ui_state.properties_track = None;
        }
    }
}

fn truncate_lib(s: &str, max_chars: usize) -> String { if s.chars().count() <= max_chars { s.to_string() } else { let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect(); out.push('…'); out } }

#[cfg(test)]
mod index_tests {
    use super::*;

    #[test]
    fn index_groups_follow_the_first_character() {
        assert_eq!(title_index_group("\"Quote opener").as_deref(), Some("#"));
        assert_eq!(title_index_group("(Paren opener").as_deref(), Some("#"));
        assert_eq!(title_index_group("#3 Hash").as_deref(), Some("#"));
        assert_eq!(title_index_group("12. Numbered").as_deref(), Some("#"));
        assert_eq!(title_index_group("abc song").as_deref(), Some("A"));
        assert_eq!(title_index_group("Привет").as_deref(), Some("П"));
        assert_eq!(title_index_group("한글").as_deref(), Some("한"));
        assert_eq!(title_index_group("カナ").as_deref(), Some("あ"));
        assert_eq!(title_index_group("漢字").as_deref(), Some("漢"));
    }

    #[test]
    fn index_rank_orders_letters_then_scripts_then_hash() {
        let mut groups: Vec<String> = ["#", "한", "B", "А", "A"].iter().map(|s| s.to_string()).collect();
        groups.sort_by_key(|g| index_rank(g));
        assert_eq!(groups, vec!["A", "B", "А", "한", "#"]);
    }

    #[test]
    fn name_index_records_first_row_per_group_for_any_category() {
        // The same builder serves Albums and Artists, so they jump exactly
        // like Songs does.
        let names = ["Alpha", "\"Quoted", "Beta", "Another", "Борис", "가나"];
        let idx = build_name_index(names.iter().copied());
        assert_eq!(
            idx,
            vec![
                ("A".to_string(), 0),
                ("#".to_string(), 1),
                ("B".to_string(), 2),
                ("Б".to_string(), 4),
                ("한".to_string(), 5),
            ]
        );
    }
}
