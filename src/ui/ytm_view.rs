use egui::{Color32, CornerRadius, Margin, Stroke, Ui};

use crate::integrations::youtube_music::YtmSearchItem;
use crate::ui::theme::AdaptivePalette;

pub struct YtmUiState {
    pub search_input: String,
    pub results: Vec<YtmSearchItem>,
    pub searching: bool,
    pub caching_video_id: Option<String>,
    pub status_text: String,
    pub spotify_playlist_url: String,
    pub spotify_status: String,
}

impl Default for YtmUiState {
    fn default() -> Self {
        Self {
            search_input: String::new(),
            results: Vec::new(),
            searching: false,
            caching_video_id: None,
            status_text: "Search YouTube Music directly or import a Spotify playlist below.".into(),
            spotify_playlist_url: String::new(),
            spotify_status: String::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct YtmActions {
    pub trigger_search: Option<String>,
    pub play_item: Option<YtmSearchItem>,
    pub save_item_to_library: Option<YtmSearchItem>,
    pub import_spotify_url: Option<String>,
}

pub fn show_ytm_view(
    ui: &mut Ui,
    state: &mut YtmUiState,
    palette: &AdaptivePalette,
) -> YtmActions {
    let mut actions = YtmActions::default();

    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("YouTube Music & Spotify Transfer")
            .size(22.0)
            .strong()
            .color(Color32::WHITE),
    );
    ui.add_space(6.0);

    // YouTube Music Search Bar
    ui.horizontal(|ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut state.search_input)
                .hint_text("Search YouTube Music songs, artists, albums...")
                .desired_width(360.0),
        );
        let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui
            .add(
                egui::Button::new(
                    egui::RichText::new(if state.searching {
                        "Searching..."
                    } else {
                        "Search YouTube Music"
                    })
                    .strong()
                    .color(Color32::from_rgb(14, 16, 20)),
                )
                .fill(palette.accent)
                .corner_radius(CornerRadius::same(10)),
            )
            .clicked()
            || enter_pressed)
            && !state.searching
        {
            actions.trigger_search = Some(state.search_input.clone());
        }
    });

    ui.label(
        egui::RichText::new(&state.status_text)
            .size(12.0)
            .color(Color32::from_gray(170)),
    );
    ui.add_space(8.0);

    // Spotify Playlist Transfer Card
    egui::Frame::new()
        .fill(Color32::from_rgb(24, 28, 34))
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(18)))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Spotify Playlist Import:")
                        .strong()
                        .color(Color32::from_rgb(92, 224, 148)),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.spotify_playlist_url)
                        .hint_text("https://open.spotify.com/playlist/...")
                        .desired_width(300.0),
                );
                if ui.button("Import Playlist").clicked()
                    && !state.spotify_playlist_url.trim().is_empty()
                {
                    actions.import_spotify_url = Some(state.spotify_playlist_url.clone());
                }
            });
            if !state.spotify_status.is_empty() {
                ui.label(
                    egui::RichText::new(&state.spotify_status)
                        .size(11.5)
                        .color(Color32::from_gray(190)),
                );
            }
        });

    ui.add_space(10.0);
    ui.separator();

    // Search Results List
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in &state.results {
                let is_loading_this = state.caching_video_id.as_deref() == Some(item.video_id.as_str());
                egui::Frame::new()
                    .fill(Color32::from_rgb(22, 25, 31))
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(14)))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&item.title)
                                        .size(14.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {} · {}",
                                        item.artist, item.album, item.duration_str
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_gray(165)),
                                );
                            });

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("+ Save to Library").clicked() {
                                    actions.save_item_to_library = Some(item.clone());
                                }
                                if ui
                                    .add(
                                        egui::Button::new(if is_loading_this {
                                            "Buffering..."
                                        } else {
                                            "▶ Play (Addon / YTM)"
                                        })
                                        .corner_radius(CornerRadius::same(8)),
                                    )
                                    .clicked()
                                    && !is_loading_this
                                {
                                    actions.play_item = Some(item.clone());
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        });

    actions
}
