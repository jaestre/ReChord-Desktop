//! First-run account setup gate.
//!
//! v0.096/v0.097 pre-final builds ship with no add-ons and no linked accounts.
//! When neither YouTube Music nor Spotify is linked at launch, this page
//! prompts the user to sign in. It is a modal so the rest of the app cannot be
//! used until an account is linked (there is intentionally no "skip").
use crate::ui::theme::AdaptivePalette;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, TextureHandle, Vec2};

const SETUP_LOGO_PNG: &[u8] = include_bytes!("../../assets/rechord_icon.png");

#[derive(Default)]
pub struct SetupUiState {
    pub pending_google: bool,
    pub status: String,
    pub show_spotify: bool,
    pub spotify_input: String,
}

#[derive(Default)]
pub struct SetupActions {
    pub open_google_login: bool,
    pub finish_google_login: bool,
    pub save_spotify_token: Option<String>,
    pub downloads_folder_changed: bool,
}

fn setup_logo_texture(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::new("rechord_setup_logo_texture");
    if let Some(handle) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return handle;
    }
    let img = image::load_from_memory(SETUP_LOGO_PNG)
        .expect("embedded ReChord setup logo must decode")
        .to_rgba8();
    let (w, h) = img.dimensions();
    let handle = ctx.load_texture(
        "rechord_setup_logo",
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| data.insert_temp(id, handle.clone()));
    handle
}

pub fn show_setup_page(
    ctx: &egui::Context,
    palette: &AdaptivePalette,
    state: &mut SetupUiState,
    has_ytm: bool,
    has_spotify: bool,
    config: &mut crate::storage::persistence::AppConfig,
    watched_folders: &[String],
) -> SetupActions {
    let mut actions = SetupActions::default();
    let logo = setup_logo_texture(ctx);
    egui::Modal::new(egui::Id::new("rechord_first_run_setup"))
        .backdrop_color(Color32::from_black_alpha(248))
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(18, 20, 26))
                .corner_radius(CornerRadius::same(22))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(28)))
                .inner_margin(Margin::same(28)),
        )
        .show(ctx, |ui| {
            ui.set_width(640.0);
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Image::new((logo.id(), Vec2::splat(76.0)))
                        .corner_radius(CornerRadius::same(18)),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Welcome to ReChord")
                        .size(27.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(
                        "This pre-final build starts with no add-ons and no linked accounts. \
                         Sign in with your Google account for YouTube Music to unlock search, \
                         streaming, Explore, lyrics and Listen Together.",
                    )
                    .size(13.0)
                    .color(Color32::from_gray(172)),
                );
            });
            ui.add_space(16.0);

            egui::Frame::new()
                .fill(Color32::from_rgb(30, 34, 42))
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0, palette.accent.gamma_multiply(0.55)))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("YouTube Music").size(16.0).strong().color(Color32::WHITE));
                        if has_ytm {
                            ui.label(RichText::new("Linked").color(Color32::from_rgb(92, 224, 148)));
                        } else {
                            ui.label(RichText::new("Not linked").size(12.0).color(Color32::from_gray(155)));
                        }
                    });
                    ui.label(
                        RichText::new("Log in with your Google account. ReChord opens music.youtube.com, then imports the browser session into the Windows DPAPI vault.")
                            .size(12.0)
                            .color(Color32::from_gray(165)),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Sign in with Google")
                                        .strong()
                                        .color(Color32::from_rgb(14, 16, 20)),
                                )
                                .fill(palette.accent)
                                .corner_radius(CornerRadius::same(9)),
                            )
                            .clicked()
                        {
                            state.pending_google = true;
                            state.status = "Sign in to YouTube Music in your browser, then click Finish linking.".into();
                            actions.open_google_login = true;
                        }
                        if state.pending_google
                            && ui
                                .add(
                                    egui::Button::new("Finish linking")
                                        .corner_radius(CornerRadius::same(9)),
                                )
                                .clicked()
                        {
                            state.status = "Importing the YouTube cookie from your browser...".into();
                            actions.finish_google_login = true;
                        }
                    });
                });

            ui.add_space(10.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(30, 34, 42))
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(18)))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Spotify").size(16.0).strong().color(Color32::WHITE));
                        if has_spotify {
                            ui.label(RichText::new("Linked").color(Color32::from_rgb(30, 215, 96)));
                        } else {
                            ui.label(RichText::new("Not linked").size(12.0).color(Color32::from_gray(155)));
                        }
                    });
                    ui.label(
                        RichText::new("Optional alternative: paste a Spotify OAuth access token instead of linking YouTube Music.")
                            .size(12.0)
                            .color(Color32::from_gray(165)),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new("Link Spotify").corner_radius(CornerRadius::same(9)))
                            .clicked()
                        {
                            state.show_spotify = !state.show_spotify;
                        }
                        if state.show_spotify {
                            ui.add(
                                egui::TextEdit::singleline(&mut state.spotify_input)
                                    .hint_text("Spotify access token")
                                    .password(true)
                                    .desired_width(330.0),
                            );
                            if ui
                                .add(egui::Button::new("Save").corner_radius(CornerRadius::same(9)))
                                .clicked()
                                && !state.spotify_input.trim().is_empty()
                            {
                                actions.save_spotify_token = Some(state.spotify_input.trim().to_string());
                            }
                        }
                    });
                });

            ui.add_space(10.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(30, 34, 42))
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(18)))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.label(RichText::new("Downloads folder").size(16.0).strong().color(Color32::WHITE));
                    ui.label(
                        RichText::new(format!(
                            "Songs download to: {}",
                            config.effective_downloads_dir_for(watched_folders).display()
                        ))
                        .size(12.0)
                        .color(Color32::from_gray(165)),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::TextEdit::singleline(&mut config.downloads_folder).hint_text("Leave empty for Downloads\\Music\\ReChord").desired_width(340.0)).changed() {
                            actions.downloads_folder_changed = true;
                        }
                        if ui.add(egui::Button::new("Choose folder...").corner_radius(CornerRadius::same(9))).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                config.downloads_folder = dir.to_string_lossy().to_string();
                                actions.downloads_folder_changed = true;
                            }
                        }
                        if !config.downloads_folder.trim().is_empty() && ui.add(egui::Button::new("Use default").corner_radius(CornerRadius::same(9))).clicked() {
                            config.downloads_folder.clear();
                            actions.downloads_folder_changed = true;
                        }
                    });
                });

            ui.add_space(12.0);
            let (msg, col) = if !state.status.is_empty() {
                (state.status.as_str(), palette.accent_soft)
            } else if has_ytm || has_spotify {
                ("Account linked - continuing...", Color32::from_rgb(92, 224, 148))
            } else {
                ("Link YouTube Music or Spotify to continue.", Color32::from_gray(160))
            };
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(msg).size(12.0).color(col));
            });
        });
    actions
}
