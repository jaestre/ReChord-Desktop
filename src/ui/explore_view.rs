//! Rich TIDAL + YouTube Music Hybrid Explore Page (v0.095).
//! - Renders real cover artwork thumbnails across Featured, Forgotten Favorites, Song Mixes,
//!   and New Releases (eliminates the old solid color blocks!).
//! - Supports direct TIDAL lossless streaming & YTM fallback on every card.

use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use crate::integrations::youtube_music::YtmSearchItem;
use crate::library::{MediaLibrary, TrackEntry};
use crate::ui::badges::HiResBadges;
use crate::ui::round_glass_button;
use crate::ui::theme::AdaptivePalette;
use crate::ui::NavHeader;

#[derive(Debug, Clone)]
pub struct LiveFeaturedItem {
    pub title: String,
    pub artist: String,
    pub thumb_url: Option<String>,
    pub video_id: String,
    pub query: String,
    pub tag: String,
}

pub struct ExploreUiState {
    pub featured_offset: usize,
    pub genres_offset: usize,
    pub genres_expanded: bool,
    pub moods_offset: usize,
    pub moods_expanded: bool,
    pub forgotten_offset: usize,
    pub mixes_page: usize,
    pub active_curated_label: String,
    pub results: Vec<YtmSearchItem>,
    pub searching: bool,
    pub caching_video_id: Option<String>,
    pub status_text: String,
    pub spotify_playlist_url: String,
    pub spotify_status: String,
    pub live_featured: Vec<LiveFeaturedItem>,
    pub featured_fetched: bool,
    pub featured_loading: bool,
    pub featured_auth_key: String,
    pub card_textures: std::collections::HashMap<String, egui::TextureHandle>,
    pub ytm_link_pending: bool,
}

impl Default for ExploreUiState {
    fn default() -> Self {
        Self {
            featured_offset: 0, genres_offset: 0, genres_expanded: false, moods_offset: 0, moods_expanded: false,
            forgotten_offset: 0, mixes_page: 0, active_curated_label: String::new(), results: Vec::new(),
            searching: false, caching_video_id: None, status_text: String::new(), spotify_playlist_url: String::new(),
            spotify_status: String::new(), live_featured: Vec::new(), featured_fetched: false, featured_loading: false,
            featured_auth_key: String::new(), card_textures: std::collections::HashMap::new(), ytm_link_pending: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct ExploreActions {
    pub trigger_curated_search: Option<(String, String)>,
    pub play_ytm_item: Option<YtmSearchItem>,
    pub play_all_ytm_results: bool,
    pub save_ytm_item: Option<YtmSearchItem>,
    pub play_local_track: Option<TrackEntry>,
    pub import_spotify_url: Option<String>,
    pub open_account_security: bool,
    pub auto_sign_in: bool,
    pub refresh_featured: bool,
}

const GENRES: &[&str] = &["Hip-Hop", "Pop", "R&B / Soul", "Rock / Indie", "Dance & Electronic", "K-Pop", "J-Pop", "OPM", "Jazz", "Classical", "Latin", "Country", "Metal", "Reggae", "Lo-Fi", "Soundtracks"];
const MOODS: &[&str] = &["Chill", "Commute", "Energize", "Feel good", "Focus", "Gaming", "Workout", "Late Night", "For Audiophiles", "Best of 2026", "For DJs", "Sleep"];
const DECADES: &[&str] = &["1950s", "1960s", "1970s", "1980s", "1990s", "2000s", "2010s", "2020s"];

#[allow(clippy::too_many_arguments)]
pub fn show_explore_view(
    ui: &mut Ui, state: &mut ExploreUiState, library: &MediaLibrary,
    ytm_linked: bool, spotify_linked: bool, discord_linked: bool,
    badges: &HiResBadges, palette: &AdaptivePalette, nav: &mut NavHeader,
) -> ExploreActions {
    let mut actions = ExploreActions::default();
    egui::ScrollArea::vertical().id_salt("explore_rich_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            nav.show(ui);
            if !(ytm_linked && spotify_linked && discord_linked) {
                status_chip(ui, "YouTube Music", ytm_linked, Color32::from_rgb(235, 78, 82), &mut actions.open_account_security);
                status_chip(ui, "Spotify", spotify_linked, Color32::from_rgb(30, 215, 96), &mut actions.open_account_security);
                status_chip(ui, "Discord", discord_linked, Color32::from_rgb(104, 118, 255), &mut actions.open_account_security);
            }
            if !ytm_linked && ui.button(if state.ytm_link_pending { "Finish linking from browser" } else { "Link YouTube Music..." }).clicked() {
                actions.auto_sign_in = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if round_glass_button(ui, "refresh_featured", !state.featured_loading, "↻", if state.featured_loading { "Loading..." } else { "Refresh" }) {
                    actions.refresh_featured = true;
                }
            });
        });
        ui.add_space(14.0);

        // 1. FEATURED CAROUSEL (TIDAL + YTM Live Artwork — ZERO garish solid color blocks!)
        let feat_max = state.live_featured.len().saturating_sub(4);
        section_header_with_arrows(ui, "Featured", &mut state.featured_offset, feat_max, None);
        ui.add_space(8.0);

        if state.live_featured.is_empty() {
            // Subtle dark glass loading cards (never garish 2-tone color blocks)
            ui.columns(4, |cols| {
                for slot in 0..4 {
                    let col_ui = &mut cols[slot];
                    let w = col_ui.available_width();
                    let (rect, resp) = col_ui.allocate_exact_size(Vec2::new(w, w + 48.0), Sense::click());
                    let art_rect = Rect::from_min_size(rect.min, Vec2::splat(w));
                    let p = col_ui.painter();
                    p.rect_filled(art_rect, CornerRadius::same(12), Color32::from_rgb(24, 27, 34));
                    p.rect_stroke(art_rect, CornerRadius::same(12), Stroke::new(1.0, Color32::from_white_alpha(14)), egui::StrokeKind::Inside);
                    p.text(art_rect.center(), Align2::CENTER_CENTER, if state.featured_loading { "Loading live artwork…" } else { "Click Refresh for live picks" }, FontId::proportional(12.0), Color32::from_gray(140));
                    if resp.clicked() { actions.refresh_featured = true; }
                }
            });
        } else {
            let count = state.live_featured.len();
            let visible = 4.min(count);
            let start = state.featured_offset % count;
            ui.columns(visible, |cols| {
                for slot in 0..visible {
                    let idx = (start + slot) % count;
                    let it = &state.live_featured[idx];
                    let col_ui = &mut cols[slot];
                    let w = col_ui.available_width();
                    let (rect, resp) = col_ui.allocate_exact_size(Vec2::new(w, w + 56.0), Sense::click());
                    let painter = col_ui.painter().clone();
                    let art_rect = Rect::from_min_size(rect.min, Vec2::splat(w));
                    if let Some(tex) = state.card_textures.get(&it.title) {
                        col_ui.put(art_rect, egui::Image::new((tex.id(), art_rect.size())).corner_radius(CornerRadius::same(12)));
                    } else {
                        painter.rect_filled(art_rect, CornerRadius::same(12), Color32::from_rgb(26, 30, 38));
                        let initial = it.title.chars().next().unwrap_or('♪').to_uppercase().next().unwrap_or('♪');
                        painter.text(art_rect.center(), Align2::CENTER_CENTER, initial.to_string(), FontId::proportional(38.0), Color32::from_white_alpha(90));
                    }
                    let tag_label = if it.tag.is_empty() { "FEATURED".to_string() } else { it.tag.clone() };
                    painter.text(Pos2::new(rect.left() + 2.0, art_rect.bottom() + 6.0), Align2::LEFT_TOP, tag_label, FontId::proportional(9.5), palette.accent);
                    painter.text(Pos2::new(rect.left() + 2.0, art_rect.bottom() + 20.0), Align2::LEFT_TOP, truncate_ex(&it.title, 26), FontId::proportional(13.0), Color32::WHITE);
                    painter.text(Pos2::new(rect.left() + 2.0, art_rect.bottom() + 38.0), Align2::LEFT_TOP, truncate_ex(&it.artist, 30), FontId::proportional(11.0), Color32::from_gray(155));
                    if resp.hovered() { painter.rect_stroke(art_rect, CornerRadius::same(12), Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Inside); }
                    if resp.clicked() {
                        if !it.video_id.is_empty() && !it.video_id.starts_with("browse:") {
                            actions.play_ytm_item = Some(YtmSearchItem { video_id: it.video_id.clone(), title: it.title.clone(), artist: it.artist.clone(), album: String::new(), duration_str: String::new(), duration_secs: 0.0, thumbnail_url: it.thumb_url.clone(), is_video: false });
                        } else {
                            actions.trigger_curated_search = Some((it.title.clone(), it.query.clone()));
                        }
                    }
                }
            });
        }

        ui.add_space(18.0);
        // 2. GENRES PILL CAROUSEL
        section_header_with_arrows(ui, "Genres", &mut state.genres_offset, GENRES.len().saturating_sub(8), Some(&mut state.genres_expanded));
        ui.add_space(6.0);
        if let Some(picked) = pill_carousel_row(ui, GENRES, state.genres_offset, state.genres_expanded, &state.active_curated_label, palette) {
            actions.trigger_curated_search = Some((picked.to_string(), format!("{picked} top songs mix")));
        }

        ui.add_space(14.0);
        // 3. MOODS & ACTIVITIES
        section_header_with_arrows(ui, "Moods & Activities", &mut state.moods_offset, MOODS.len().saturating_sub(7), Some(&mut state.moods_expanded));
        ui.add_space(6.0);
        if let Some(picked) = pill_carousel_row(ui, MOODS, state.moods_offset, state.moods_expanded, &state.active_curated_label, palette) {
            actions.trigger_curated_search = Some((picked.to_string(), format!("{picked} music playlist mix")));
        }

        ui.add_space(14.0);
        // 4. DECADES
        ui.label(egui::RichText::new("Decades").size(16.0).strong().color(Color32::WHITE));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for &dec in DECADES {
                if pill_btn(ui, dec, state.active_curated_label == dec, palette) {
                    actions.trigger_curated_search = Some((dec.to_string(), format!("{dec} greatest hits classic songs")));
                }
            }
        });

        ui.add_space(16.0);
        // 5. CURATED LISTS BAR (New | Top | Videos [Hi-Res VIDEO] | HiRes [Hi-Res AUDIO] | Clean Content)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            if curated_quick_tile(ui, "New", None, badges, false) { actions.trigger_curated_search = Some(("New Releases".into(), "new music releases 2026 official".into())); }
            if curated_quick_tile(ui, "Top", None, badges, false) { actions.trigger_curated_search = Some(("Top Charts".into(), "top global songs chart hits".into())); }
            if curated_quick_tile(ui, "Videos", Some(false), badges, false) { actions.trigger_curated_search = Some(("Music Videos".into(), "official 4k music video live performance".into())); }
            if curated_quick_tile(ui, "HiRes", Some(true), badges, true) { actions.trigger_curated_search = Some(("Hi-Res Lossless".into(), "audiophile hi-res lossless acoustic jazz rock".into())); }
            if curated_quick_tile(ui, "Clean Content", None, badges, false) { actions.trigger_curated_search = Some(("Clean Content".into(), "clean radio edit pop chill hits".into())); }
        });

        ui.add_space(20.0);
        // 6. FORGOTTEN FAVORITES / YOUR LIBRARY MIXES - album-art vinyl discs
        // at the Albums-view square size, each with an always-visible centre
        // play button (the whole disc is clickable).
        let lib_favorites: Vec<TrackEntry> = library.tracks.iter().filter(|t| t.favorite || t.star_rating >= 4 || t.play_count > 0).take(15).cloned().collect();
        if !lib_favorites.is_empty() {
            const MIX_SIDE: f32 = 108.0;
            let n_show = (((ui.available_width() + 12.0) / (MIX_SIDE + 12.0)).floor() as usize).clamp(1, 5).min(lib_favorites.len());
            section_header_with_arrows(ui, "Forgotten favorites & Your Library Mixes", &mut state.forgotten_offset, lib_favorites.len().saturating_sub(n_show), None);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for slot in 0..n_show {
                    let idx = (state.forgotten_offset + slot) % lib_favorites.len();
                    let t = &lib_favorites[idx];
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(MIX_SIDE, MIX_SIDE + 46.0), Sense::click());
                    let c = rect.center_top() + Vec2::new(MIX_SIDE * 0.5, MIX_SIDE * 0.5);
                    let r = MIX_SIDE * 0.5;
                    let painter = ui.painter().clone();
                    // Full album art across the whole vinyl disc face.
                    if let Some(tex) = state.card_textures.get(&t.id).or_else(|| state.card_textures.get(&t.title)) {
                        crate::ui::glass_shell::paint_circular_texture(&painter, c, r, tex.id(), Color32::WHITE);
                        for i in 1..=8 {
                            painter.circle_stroke(c, r * (0.28 + i as f32 * 0.085), Stroke::new(1.0, Color32::from_white_alpha(if i % 2 == 0 { 10 } else { 5 })));
                        }
                    } else {
                        painter.circle_filled(c, r, palette.button_fill.gamma_multiply(0.7));
                        painter.circle_filled(c, r * 0.55, palette.accent.gamma_multiply(0.25));
                    }
                    painter.circle_stroke(c, r, Stroke::new(1.0, Color32::from_white_alpha(24)));
                    painter.circle_stroke(c, r - 1.5, Stroke::new(1.0, Color32::from_black_alpha(60)));
                    // Centre play button: big enough that it cannot be missed.
                    let hot = resp.hovered();
                    let br = if hot { 20.0 } else { 18.0 };
                    painter.circle_filled(c, br, Color32::from_black_alpha(if hot { 190 } else { 145 }));
                    painter.circle_stroke(c, br, Stroke::new(1.4, Color32::from_white_alpha(if hot { 240 } else { 195 })));
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            c + Vec2::new(-4.5, -8.0),
                            c + Vec2::new(-4.5, 8.0),
                            c + Vec2::new(9.0, 0.0),
                        ],
                        Color32::WHITE,
                        Stroke::NONE,
                    ));
                    if t.is_hi_res_video() {
                        badges.put_video_at(ui, Rect::from_min_size(Pos2::new(rect.left() + MIX_SIDE - 26.0, rect.top() + MIX_SIDE - 26.0), Vec2::splat(22.0)));
                    } else if t.is_hi_res_audio() {
                        badges.put_audio_at(ui, Rect::from_min_size(Pos2::new(rect.left() + MIX_SIDE - 26.0, rect.top() + MIX_SIDE - 26.0), Vec2::splat(22.0)));
                    }
                    ui.painter().text(Pos2::new(rect.left() + 2.0, rect.top() + MIX_SIDE + 6.0), Align2::LEFT_TOP, truncate_ex(&t.title, 14), FontId::proportional(13.0), Color32::WHITE);
                    ui.painter().text(Pos2::new(rect.left() + 2.0, rect.top() + MIX_SIDE + 24.0), Align2::LEFT_TOP, truncate_ex(&format!("{} · {}", t.artist, t.quality_short()), 15), FontId::proportional(11.0), Color32::from_gray(155));
                    if resp.clicked() { actions.play_local_track = Some(t.clone()); }
                }
            });
            ui.add_space(18.0);
        }

        // 7. SONG MIXES & RECOMMENDATIONS (3 Columns × 4 Rows WITH real square thumbnails!)
        ui.horizontal(|ui| {
            let heading = if state.active_curated_label.is_empty() { "Song mixes & Recommendations".to_string() } else { format!("Song mixes · {}", state.active_curated_label) };
            ui.label(egui::RichText::new(heading).size(18.0).strong().color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let total_pages = (state.results.len().max(1) + 11) / 12;
                if round_glass_button(ui, "mixes_next", total_pages > 1, "›", "Next page") { state.mixes_page = (state.mixes_page + 1) % total_pages; }
                ui.add_space(3.0);
                if round_glass_button(ui, "mixes_prev", total_pages > 1, "‹", "Previous page") { state.mixes_page = (state.mixes_page + total_pages - 1) % total_pages; }
                if !state.results.is_empty() && ui.add(
                    egui::Button::new(egui::RichText::new("Play all").size(11.5)),
                ).clicked() { actions.play_all_ytm_results = true; }
            });
        });
        if !state.status_text.is_empty() { ui.label(egui::RichText::new(&state.status_text).size(12.0).color(palette.accent_soft)); }
        ui.add_space(8.0);
        if state.results.is_empty() {
            ui.label(egui::RichText::new("Click any Featured card, Genre, Mood, Decade, or HiRes/New/Videos list above to load live Add-on & YouTube Music Song Mixes.").size(13.0).color(Color32::from_gray(155)));
        } else {
            let page_start = (state.mixes_page * 12).min(state.results.len());
            let page_slice = &state.results[page_start..(page_start + 12).min(state.results.len())];
            ui.columns(3, |cols| {
                for (local_idx, item) in page_slice.iter().enumerate() {
                    let col_idx = local_idx / 4; if col_idx >= 3 { break; }
                    let col_ui = &mut cols[col_idx];
                    let is_buffering = state.caching_video_id.as_deref() == Some(item.video_id.as_str());
                    egui::Frame::new().fill(Color32::from_rgb(20, 23, 29)).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, Color32::from_white_alpha(12))).inner_margin(Margin::symmetric(8, 6)).show(col_ui, |ui| {
                        ui.horizontal(|ui| {
                            let (thumb_rect, thumb_resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
                            if let Some(tex) = state.card_textures.get(&item.video_id).or_else(|| state.card_textures.get(&item.title)) {
                                ui.put(thumb_rect, egui::Image::new((tex.id(), thumb_rect.size())).corner_radius(CornerRadius::same(6)));
                            } else {
                                ui.painter().rect_filled(thumb_rect, CornerRadius::same(6), Color32::from_rgb(32, 36, 46));
                                ui.painter().text(thumb_rect.center(), Align2::CENTER_CENTER, if is_buffering { "…" } else { "▶" }, FontId::proportional(13.0), Color32::WHITE);
                            }
                            if thumb_resp.clicked() && !is_buffering { actions.play_ytm_item = Some(item.clone()); }
                            ui.vertical(|ui| {
                                if ui.add(egui::Label::new(egui::RichText::new(truncate_ex(&item.title, 24)).size(12.5).strong().color(Color32::WHITE)).sense(Sense::click())).clicked() && !is_buffering {
                                    actions.play_ytm_item = Some(item.clone());
                                }
                                ui.label(egui::RichText::new(truncate_ex(&format!("{} · {}", item.artist, item.duration_str), 28)).size(10.5).color(Color32::from_gray(155)));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("+").on_hover_text("Save to Library").clicked() { actions.save_ytm_item = Some(item.clone()); }
                            });
                        });
                    });
                    col_ui.add_space(6.0);
                }
            });
        }
    });
    actions
}

fn status_chip(ui: &mut Ui, name: &str, linked: bool, color: Color32, open_settings: &mut bool) {
    let text = if linked { format!("● {name} Linked") } else { format!("○ Link {name}") };
    let btn = egui::Button::new(egui::RichText::new(text).size(11.5).color(if linked { color } else { Color32::from_gray(175) })).fill(Color32::from_rgb(24, 27, 34)).stroke(Stroke::new(1.0, if linked { color.gamma_multiply(0.6) } else { Color32::from_white_alpha(16) })).corner_radius(CornerRadius::same(12));
    if ui.add(btn).on_hover_text("Manage encrypted linked accounts in Settings").clicked() { *open_settings = true; }
}
fn section_header_with_arrows(ui: &mut Ui, title: &str, offset: &mut usize, max_offset: usize, view_all: Option<&mut bool>) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).size(17.5).strong().color(Color32::WHITE));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(expanded) = view_all { if ui.add(egui::Button::new(egui::RichText::new(if *expanded { "Collapse" } else { "View all" }).size(11.5).color(Color32::from_gray(185))).frame(false)).clicked() { *expanded = !*expanded; } }
            if round_glass_button(ui, "sect_next", max_offset > 0, "›", "More") { if *offset < max_offset { *offset += 1; } else { *offset = 0; } }
            ui.add_space(3.0);
            if round_glass_button(ui, "sect_prev", max_offset > 0, "‹", "Previous") { if *offset > 0 { *offset -= 1; } else { *offset = max_offset; } }
        });
    });
}
fn pill_carousel_row<'a>(ui: &mut Ui, items: &'a [&'a str], offset: usize, expanded: bool, active_label: &str, palette: &AdaptivePalette) -> Option<&'a str> {
    let mut picked = None;
    if expanded { ui.horizontal_wrapped(|ui| { for &item in items { if pill_btn(ui, item, active_label == item, palette) { picked = Some(item); } } }); }
    else { let start = offset.min(items.len().saturating_sub(1)); let end = (start + 8).min(items.len()); ui.horizontal(|ui| { for &item in &items[start..end] { if pill_btn(ui, item, active_label == item, palette) { picked = Some(item); } } }); }
    picked
}
fn pill_btn(ui: &mut Ui, label: &str, active: bool, palette: &AdaptivePalette) -> bool {
    let btn = egui::Button::new(egui::RichText::new(label).size(12.0).color(if active { Color32::from_rgb(14, 16, 20) } else { Color32::WHITE })).fill(if active { palette.accent } else { Color32::from_rgb(30, 38, 56) }).stroke(Stroke::new(1.0, Color32::from_white_alpha(18)));
    ui.add_sized(Vec2::new(0.0, 34.0), btn).clicked()
}
fn curated_quick_tile(ui: &mut Ui, label: &str, hires_logo: Option<bool>, badges: &HiResBadges, accent_gold: bool) -> bool {
    let mut clicked = false;
    egui::Frame::new().fill(Color32::from_rgb(24, 27, 34)).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, if accent_gold { Color32::from_rgb(225, 186, 68).gamma_multiply(0.55) } else { Color32::from_white_alpha(16) })).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
        let resp = ui.horizontal(|ui| {
            match hires_logo { Some(true) => { badges.show_audio(ui, 20.0); } Some(false) => { badges.show_video(ui, 20.0); } None => {} }
            ui.label(egui::RichText::new(label).size(13.5).strong().color(Color32::WHITE));
        }).response.interact(Sense::click());
        if resp.clicked() { clicked = true; }
    });
    clicked
}
fn truncate_ex(s: &str, max_chars: usize) -> String { if s.chars().count() <= max_chars { s.to_string() } else { let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect(); out.push('…'); out } }
