use egui::{Color32, CornerRadius, Margin, Stroke, Ui};
use crate::addons::AddonRegistry;
use crate::integrations::discord_rpc::is_valid_discord_client_id;
use crate::storage::persistence::AppConfig;
use crate::storage::secure_vault::{save_vault, SecureSecrets};
use crate::ui::addons_view::paint_addon_toggle_switch;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;
use crate::ui::NavHeader;

#[derive(Debug, Default)]
pub struct SettingsUiState {
    pub linking_service: Option<LinkServiceKind>,
    pub temp_secret_input: String,
    pub temp_secondary_input: String,
    pub status_notice: String,
    pub pending_ytm_link: bool,
    pub pending_spotify_link: bool,
    pub confirming_discord_link: bool,
    /// v1.06 rebuild: Spotify playlist import now lives in Settings.
    pub spotify_playlist_url: String,
    pub spotify_status: String,
    /// v1.07: pending Classic/Mobile choice (Apply safeguards the switch).
    pub pending_ui_mode: Option<bool>,
    /// Cached availability of bundled/PATH streaming tools (`ffmpeg`, `ffprobe`, `yt-dlp`, `deno`).
    pub tools_status: Option<crate::platform::process_utils::BundledToolsStatus>,
    pub updating_tools: bool,
    pub tools_update_notice: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkServiceKind { Discord }
impl LinkServiceKind {
    pub fn title(self) -> &'static str { "Custom Discord App ID (Optional)" }
    pub fn prompt(self) -> &'static str { "Optional: enter a 17-20 digit Discord Application Client ID (leave blank for built-in default):" }
}

#[derive(Debug, Default)]
pub struct SettingsActions {
    pub open_vinyl_appearance: bool,
    pub open_tape_appearance: bool,
    pub open_speaker_appearance: bool,
    pub open_listen_together: bool, pub open_addons: bool,
    pub config_changed: bool, pub vault_changed: bool, pub link_youtube_browser: bool,
    pub finish_youtube_link: bool, pub reconnect_discord: bool, pub link_discord_instant: bool,
    pub logout_discord: bool, pub add_music_folder: bool, pub rescan_folders: bool,
    pub remove_music_folder: Option<String>,
    pub import_spotify_url: Option<String>,
    pub apply_ui_mode: Option<bool>,
    pub open_addons_page: bool,
    pub link_spotify_browser: bool,
    pub finish_spotify_link: bool,
    pub update_streaming_tools: bool,
    pub refresh_tools_status: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_settings_view(
    ui: &mut Ui, config: &mut AppConfig, vault: &mut SecureSecrets, watched_folders: &[String],
    ui_state: &mut SettingsUiState, discord_status: &str, listen_status: &str, _any_addon_downloads: bool,
    palette: &AdaptivePalette, nav: &mut NavHeader, addons: &mut AddonRegistry,
) -> SettingsActions {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let mut actions = SettingsActions::default();
    // v1.08b: the scroll bar runs at the outer edge of the full-width tiles.
    egui::ScrollArea::vertical().auto_shrink([false, false])
        .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .show(ui, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            nav.show(ui);
        });
        ui.add_space(6.0);

        if let Some(warn) = crate::storage::persistence::portable_storage_status().fallback_warning() {
            crate::ui::glass_shell::show_glass_frame(
                ui,
                12,
                crate::ui::glass_renderer::GlassTier::AccentPill,
                Margin::same(12),
                Some(Stroke::new(1.0, Color32::from_rgb(245, 178, 72))),
                |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(warn)
                            .size(12.0)
                            .strong()
                            .color(Color32::from_rgb(255, 214, 138)),
                    );
                },
            );
            ui.add_space(10.0);
        }

        settings_card(ui, "Manage Media Library", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::Button::new(egui::RichText::new("Add Folder to library").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() { actions.add_music_folder = true; }
                if ui.add(egui::Button::new("Rescan Folders").corner_radius(CornerRadius::same(10))).clicked() { actions.rescan_folders = true; }
            });
            if watched_folders.is_empty() {
                ui.add_space(4.0); ui.label(egui::RichText::new("No local music or video folders added yet.").size(11.5).color(theme_t.text_muted));
            } else {
                ui.add_space(6.0);
                for folder in watched_folders {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(folder).size(12.0).color(theme_t.text_primary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if ui.small_button("×").on_hover_text("Remove folder from Media Library").clicked() { actions.remove_music_folder = Some(folder.clone()); } });
                    });
                }
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Spotify Playlist Import").strong().color(Color32::from_rgb(30, 215, 96)));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut ui_state.spotify_playlist_url).hint_text("https://open.spotify.com/playlist/...").desired_width(300.0));
                if ui.button("Import").clicked() && !ui_state.spotify_playlist_url.trim().is_empty() {
                    actions.import_spotify_url = Some(ui_state.spotify_playlist_url.clone());
                }
            });
            if !ui_state.spotify_status.is_empty() {
                ui.label(egui::RichText::new(&ui_state.spotify_status).size(11.5).color(theme_t.text_secondary));
            }
            ui.add_space(8.0);
            // Queue auto-fill source: decide where the Play Queue pulls from.
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Select source to auto-fill Play Queue").strong().color(theme_t.text_primary));
                egui::ComboBox::from_id_salt("queue_autofill_combo")
                    .selected_text(config.queue_autofill_source.label())
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for src in [crate::storage::persistence::QueueAutofillSource::LocalFiles, crate::storage::persistence::QueueAutofillSource::Streaming] {
                            if ui.selectable_value(&mut config.queue_autofill_source, src, src.label()).clicked() {
                                actions.config_changed = true;
                            }
                        }
                    });
            });
            ui.label(egui::RichText::new("Local files fills the queue only from your Media Library; Streaming mixes YouTube Music with local songs.").size(11.0).color(theme_t.text_muted));
        });

        ui.add_space(10.0);
        settings_card(ui, "Appearance", |ui| {
            // Theme first: the Android-style segmented slider that replaced the
            // smoked-glass / liquid-glass toggles (System, Light, Dark, Glass).
            ui.label(egui::RichText::new("Theme").size(12.5).strong().color(theme_t.text_primary));
            ui.add_space(3.0);
            if theme_slider(ui, &mut config.theme_mode, palette) {
                config.glass_ui_enabled = matches!(config.theme_mode, crate::storage::persistence::ThemeMode::Glass);
                actions.config_changed = true;
            }
            if config.theme_mode == crate::storage::persistence::ThemeMode::Glass {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Glass frost intensity:").size(12.0).color(theme_t.text_secondary));
                    if ui.add(egui::Slider::new(&mut config.glass_blur_intensity, 0.6..=3.4).show_value(true)).changed() {
                        actions.config_changed = true;
                    }
                });
            }

            ui.add_space(4.0);
            if ui.checkbox(&mut config.romanize_cjk_lyrics, "Romanize Japanese / Korean / CJK lyrics (Romaji & Romaja)").changed() {
                actions.config_changed = true;
            }
            if ui.checkbox(&mut config.blur_unfocused_lyrics, "Blur unfocused lyrics").changed() {
                actions.config_changed = true;
            }
            ui.label(egui::RichText::new("Keeps the spotlight on the currently active line and frosts inactive lines.").size(11.0).color(theme_t.text_muted));
            ui.add_space(4.0);
            if ui.checkbox(&mut config.disable_blend_effects, "Disable artwork blend effects").changed() {
                actions.config_changed = true;
            }
            ui.label(egui::RichText::new("Shows player icons, text, and dark menus in plain white instead of tinting them with the artwork.").size(11.0).color(theme_t.text_muted));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let gold_btn = |label: &str| {
                    egui::Button::new(egui::RichText::new(label).color(theme_t.accent_ink).strong())
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(10))
                };
                if ui.add(gold_btn("Customize Vinyl")).clicked() {
                    actions.open_vinyl_appearance = true;
                }
                if ui.add(gold_btn("Customize Tape reel")).clicked() {
                    actions.open_tape_appearance = true;
                }
                if ui.add(gold_btn("Customize Speakers")).clicked() {
                    actions.open_speaker_appearance = true;
                }
            });
        });

        ui.add_space(10.0);
        settings_card(ui, "Desktop only features", |ui| {
            ui.label(
                egui::RichText::new(
                    "Catalog of features exclusive to ReChord Desktop (not present in ReChord Android). Parametric EQ remains untouched in its dedicated Equalizer tab."
                )
                .size(11.5)
                .color(theme_t.text_secondary),
            );
            ui.add_space(8.0);

            // 1. Photorealistic playback (FIRST item in Desktop only features)
            if ui.checkbox(&mut config.photorealistic_playback, "Photorealistic playback").changed() {
                actions.config_changed = true;
            }
            ui.label(
                egui::RichText::new("Replaces the Android-matched simplified tonearm and OpenGL tape reels with photographic turntable tonearm and overhead reel-to-reel deck renders.")
                    .size(11.0)
                    .color(theme_t.text_muted),
            );
            ui.add_space(6.0);

            // 2. Unfolding vinyl sleeves on album & song artwork
            if ui.checkbox(&mut config.unfolding_vinyl_sleeves, "Unfolding vinyl sleeves on album & song artwork").changed() {
                actions.config_changed = true;
            }
            ui.label(
                egui::RichText::new("Unfolds a vinyl record out of album and song sleeves across Home, Library, and Explore (Off = Android 1:1 clean rounded-square covers).")
                    .size(11.0)
                    .color(theme_t.text_muted),
            );
            ui.add_space(6.0);

            // 3. Interface shell: Windows (desktop rail) vs Android (bottom tabs)
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Interface shell:").size(12.5).strong().color(theme_t.text_secondary));
                let mut choice = ui_state.pending_ui_mode.unwrap_or(config.android_ui);
                egui::ComboBox::from_id_salt("ui_mode_combo")
                    .selected_text(if choice { "Android" } else { "Windows" })
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut choice, false, "Windows");
                        ui.selectable_value(&mut choice, true, "Android");
                    });
                ui_state.pending_ui_mode = Some(choice);
                if ui.add_enabled(choice != config.android_ui, egui::Button::new("Apply")).on_hover_text("Relaunch the UI shell without interrupting playback").clicked() {
                    actions.apply_ui_mode = Some(choice);
                    ui_state.pending_ui_mode = None;
                }
            });
            ui.add_space(6.0);

            // 4. Full Unclipped Vinyl Platter & Gimbal Framing
            if ui.checkbox(&mut config.vinyl_full_disc_mode, "Show full unclipped vinyl disc & tonearm gimbal on desktop stage").changed() {
                actions.config_changed = true;
            }
            ui.add_space(4.0);

            // 5. Inline 1-5 Star Rating Row on Now Playing
            if ui.checkbox(&mut config.desktop_star_rating_bar, "Show 1–5 star rating row on Now Playing").changed() {
                actions.config_changed = true;
            }
            ui.add_space(6.0);

            // 6. (retired) Smoked glass chrome / animated glass toggles now live
            // under Appearance > Theme.
            ui.add_space(6.0);

            // 7. Windows WASAPI Exclusive Bit-Perfect USB DAC Transport (master toggle + nested options)
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("WASAPI Exclusive").size(13.0).strong().color(theme_t.text_primary));
                ui.add_space(6.0);
                if paint_addon_toggle_switch(ui, config.wasapi_exclusive_enabled) {
                    config.wasapi_exclusive_enabled = !config.wasapi_exclusive_enabled;
                    actions.config_changed = true;
                }
                ui.add_space(6.0);
                let mode_note = if config.wasapi_exclusive_enabled {
                    "Enabled · Bit-Perfect USB DAC Exclusive available"
                } else {
                    "Disabled · Using Windows Shared OS Mixer"
                };
                ui.label(egui::RichText::new(mode_note).size(11.5).color(if config.wasapi_exclusive_enabled { palette.accent_soft } else { theme_t.text_muted }));
            });
            if config.wasapi_exclusive_enabled {
                ui.add_space(4.0);
                ui.indent("wasapi_exclusive_nested_opts", |ui| {
                    if ui.checkbox(&mut config.prefer_exclusive_usb, "Prefer WASAPI Exclusive Bit-Perfect Mode for External USB DACs").changed() {
                        actions.config_changed = true;
                    }
                    if ui.checkbox(&mut config.release_exclusive_on_pause, "Auto-Release Exclusive USB DAC Lock When Paused/Stopped").changed() {
                        actions.config_changed = true;
                    }
                });
            }
            ui.add_space(4.0);
            if ui
                .checkbox(
                    &mut config.strict_lossless_streaming,
                    "Strict Lossless / 24-bit Hi-Res Only (TIDAL · Qobuz · Deezer — never fall back to MP3/AAC)",
                )
                .changed()
            {
                actions.config_changed = true;
            }
            ui.horizontal(|ui| {
                ui.label("USB DAC Sample-Rate Switch Lead-in Silence:");
                if ui.add(egui::Slider::new(&mut config.dac_lead_in_silence_ms, 0..=1500).suffix(" ms")).changed() {
                    actions.config_changed = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("DSD64–DSD1024 Mode:");
                for &m in &crate::audio::dsd::DsdTransitionMode::ALL {
                    if ui.selectable_label(config.dsd_transition_mode == m, m.label()).clicked() {
                        config.dsd_transition_mode = m;
                        actions.config_changed = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("DSD→PCM LPF:");
                for &c in &crate::audio::dsd::DsdLowPassCutoff::ALL {
                    if ui.selectable_label(config.dsd_lpf_cutoff == c, c.label()).clicked() {
                        config.dsd_lpf_cutoff = c;
                        actions.config_changed = true;
                    }
                }
                ui.add_space(10.0);
                ui.label("DSD Gain:");
                for &g in &crate::audio::dsd::DsdGainDb::ALL {
                    if ui.selectable_label(config.dsd_gain_db == g, g.label()).clicked() {
                        config.dsd_gain_db = g;
                        actions.config_changed = true;
                    }
                }
            });
            if ui.checkbox(&mut config.dsp_intersample_headroom_3db, "Apply −3 dB Pre-DSP Headroom on DSD→PCM (prevents intersample clipping)").changed() {
                actions.config_changed = true;
            }
            ui.add_space(6.0);

            // 8. Music Video Playback (ON/OFF switch; 720p cap is now a rule)
            ui.horizontal(|ui| {
                let mut on = config.video_playback_enabled;
                if ui.add(egui::Checkbox::without_text(&mut on)).changed() {
                    config.video_playback_enabled = on;
                    actions.config_changed = true;
                }
                ui.label(egui::RichText::new("Music Video Playback").size(12.5).strong().color(theme_t.text_primary));
                ui.label(egui::RichText::new(if config.video_playback_enabled { "ON" } else { "OFF" }).size(12.0).strong().color(if config.video_playback_enabled { egui::Color32::from_rgb(92, 224, 148) } else { theme_t.text_muted }));
            });
            ui.label(
                egui::RichText::new("Off = video results play their audio track only. Video downloads are always capped at 720p.")
                    .size(11.0)
                    .color(theme_t.text_muted),
            );
            ui.add_space(6.0);

            // 9. Portable Mode (`portable.txt`) Status
            let port_msg = if crate::storage::persistence::is_portable_active() {
                format!("Portable storage: ACTIVE (\"{}\")", crate::storage::persistence::data_root_dir().display())
            } else {
                format!("Portable storage: Standard profile (\"{}\") — place portable.txt beside executable to enable", crate::storage::persistence::data_root_dir().display())
            };
            ui.label(egui::RichText::new(port_msg).size(11.5).color(palette.accent_soft));
        });

        ui.add_space(10.0);
        settings_card(ui, "Linked Accounts", |ui| {
            ui.label(egui::RichText::new("Native sign-in secures a session directly into Windows DPAPI (no manual token paste or developer IDs). Native accounts are stream-only; downloading requires a download-capable add-on.").size(11.5).color(theme_t.text_muted));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ytm_ok = vault.has_ytm();
                ui.label(egui::RichText::new("YouTube Music").strong().color(theme_t.text_primary));
                ui.label(egui::RichText::new(if ytm_ok { "● Signed in · Stream" } else { "Not linked" }).size(12.0).color(if ytm_ok { Color32::from_rgb(235, 78, 82) } else { theme_t.text_muted }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ytm_ok {
                        if ui.small_button("Logout").clicked() { vault.ytm_cookie_header.clear(); let _ = save_vault(vault); ui_state.pending_ytm_link = false; actions.vault_changed = true; ui_state.status_notice = "YouTube Music logged out.".into(); }
                        if ui.small_button("Relink...").clicked() { actions.link_youtube_browser = true; }
                    } else if ui_state.pending_ytm_link {
                        if ui.small_button("Finish sign-in").clicked() { actions.finish_youtube_link = true; }
                    } else if ui.small_button("Sign in...").clicked() { actions.link_youtube_browser = true; }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let sp_ok = vault.has_spotify();
                ui.label(egui::RichText::new("Spotify").strong().color(theme_t.text_primary));
                ui.label(egui::RichText::new(if sp_ok { "● Signed in · Stream" } else { "Not linked" }).size(12.0).color(if sp_ok { Color32::from_rgb(30, 215, 96) } else { theme_t.text_muted }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if sp_ok {
                        if ui.small_button("Logout").clicked() { vault.spotify_access_token.clear(); let _ = save_vault(vault); ui_state.pending_spotify_link = false; actions.vault_changed = true; ui_state.status_notice = "Spotify logged out.".into(); }
                        if ui.small_button("Relink...").clicked() { actions.link_spotify_browser = true; }
                    } else if ui_state.pending_spotify_link {
                        if ui.small_button("Finish sign-in").clicked() { actions.finish_spotify_link = true; }
                    } else if ui.small_button("Sign in...").clicked() { actions.link_spotify_browser = true; }
                });
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let linked_cnt = [vault.has_qobuz(), vault.has_tidal(), vault.has_deezer()].iter().filter(|&&x| x).count();
                ui.label(egui::RichText::new("Qobuz · TIDAL · Deezer").strong().color(theme_t.text_primary));
                let sum = if linked_cnt == 0 {
                    "Managed in Sources & Add-ons".to_string()
                } else {
                    format!("● {linked_cnt} active add-on{} (Streaming + FLAC Downloads)", if linked_cnt == 1 { "" } else { "s" })
                };
                ui.label(egui::RichText::new(sum).size(12.0).color(if linked_cnt > 0 { Color32::from_rgb(86, 178, 255) } else { theme_t.text_muted }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Manage in Sources & Add-ons →").clicked() {
                        actions.open_addons_page = true;
                    }
                });
            });
            ui.add_space(6.0);

            // Security-hardened Discord Rich Presence (v0.095): BOTH checkbox AND button require explicit consent!
            ui.horizontal(|ui| {
                let mut rpc_checked = config.discord_rpc_enabled;
                if ui.checkbox(&mut rpc_checked, "Discord Rich Presence").changed() {
                    if rpc_checked {
                        ui_state.confirming_discord_link = true;
                        ui_state.linking_service = None;
                    } else {
                        config.discord_rpc_enabled = false;
                        ui_state.confirming_discord_link = false;
                        actions.config_changed = true;
                        actions.logout_discord = true;
                    }
                }
                ui.label(egui::RichText::new(format!("({discord_status})")).size(11.5).color(palette.accent_soft));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if config.discord_rpc_enabled {
                        if ui.small_button("Logout").clicked() { config.discord_rpc_enabled = false; ui_state.confirming_discord_link = false; actions.config_changed = true; actions.logout_discord = true; ui_state.linking_service = None; ui_state.status_notice = "Discord Rich Presence logged out.".into(); }
                        if ui.small_button("Reconnect").clicked() { actions.reconnect_discord = true; }
                        if ui.small_button("Custom ID").on_hover_text("Optional: override built-in Discord App Client ID").clicked() { ui_state.linking_service = Some(LinkServiceKind::Discord); ui_state.temp_secret_input = vault.discord_client_id.clone(); ui_state.confirming_discord_link = false; }
                    } else if ui.small_button("Link Discord").clicked() {
                        ui_state.confirming_discord_link = true;
                        ui_state.linking_service = None;
                    }
                });
            });

            if ui_state.confirming_discord_link {
                ui.add_space(8.0);
                egui::Frame::new().fill(theme_t.surface_card).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, Color32::from_rgb(104, 118, 255).gamma_multiply(0.6))).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(egui::RichText::new("Connect Discord Rich Presence?").strong().color(theme_t.text_primary));
                    ui.label(egui::RichText::new("Uses local Discord Desktop IPC only — never asks for or reads your Discord password, OAuth token, or messages. Shares only track title, artist, and audio quality tier (no local DAC hardware names or private video filenames).").size(11.5).color(theme_t.text_secondary));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Connect").clicked() {
                            config.discord_rpc_enabled = true;
                            ui_state.confirming_discord_link = false;
                            actions.config_changed = true;
                            actions.link_discord_instant = true;
                            ui_state.status_notice = "Connecting to Discord Rich Presence via desktop IPC…".into();
                        }
                        if ui.button("Cancel").clicked() { ui_state.confirming_discord_link = false; }
                    });
                });
            }

            if let Some(svc) = ui_state.linking_service {
                ui.add_space(8.0);
                egui::Frame::new().fill(theme_t.surface_card).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0, palette.accent.gamma_multiply(0.5))).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(egui::RichText::new(svc.title()).strong().color(theme_t.text_primary));
                    ui.label(egui::RichText::new(svc.prompt()).size(11.5).color(theme_t.text_secondary));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut ui_state.temp_secret_input).desired_width(320.0));
                        if ui.button("Save").clicked() {
                            let val = ui_state.temp_secret_input.trim().to_string();
                            if !val.is_empty() && !is_valid_discord_client_id(&val) {
                                ui_state.status_notice = "Invalid Discord App ID — must be 17-20 digits (or leave blank for default).".into();
                                return;
                            }
                            vault.discord_client_id = val;
                            config.discord_rpc_enabled = true;
                            actions.config_changed = true;
                            actions.reconnect_discord = true;
                            let _ = save_vault(vault);
                            actions.vault_changed = true;
                            ui_state.status_notice = "Discord App ID saved securely to OS-encrypted vault.".into();
                            ui_state.temp_secret_input.clear();
                            ui_state.linking_service = None;
                        }
                        if ui.button("Cancel").clicked() { ui_state.temp_secret_input.clear(); ui_state.linking_service = None; }
                    });
                });
            }
            if !ui_state.status_notice.is_empty() { ui.add_space(6.0); ui.label(egui::RichText::new(&ui_state.status_notice).size(11.5).color(Color32::from_rgb(92, 224, 148))); }
        });

        ui.add_space(10.0);
        settings_card(ui, "Listen Together", |ui| {
            if ui.checkbox(&mut config.listen_together_enabled, "Auto-host Listen Together room on startup").changed() { actions.config_changed = true; }
            ui.horizontal(|ui| { ui.label("Host Display Name:"); if ui.add(egui::TextEdit::singleline(&mut config.listen_together_nickname).desired_width(180.0)).changed() { actions.config_changed = true; } if ui.button("Open Listen Together Room").clicked() { actions.open_listen_together = true; } });
            ui.add_space(4.0);
            ui.horizontal(|ui| { ui.label("Relay Server URL:"); if ui.add(egui::TextEdit::singleline(&mut config.listen_together_relay_url).desired_width(300.0)).changed() { actions.config_changed = true; } });
            ui.label(egui::RichText::new(format!("Status: {listen_status}")).size(12.0).color(palette.accent_soft));
        });

        ui.add_space(10.0);
        settings_card(ui, "Downloads Location", |ui| {
            let effective = config.effective_downloads_dir_for(watched_folders);
            let snippets_dir = config.effective_snippets_dir_for(watched_folders);
            ui.label(egui::RichText::new(format!("Saving downloads to: {}", effective.display())).size(12.0).color(palette.accent_soft));
            ui.label(egui::RichText::new(format!("Story snippets (9:16 MP4): {}", snippets_dir.display())).size(11.5).color(theme_t.text_secondary));
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::TextEdit::singleline(&mut config.downloads_folder).hint_text(r"Leave empty for Downloads\Music\ReChord").desired_width(340.0)).changed() { actions.config_changed = true; }
                if ui.button("Choose folder...").clicked() { if let Some(dir) = rfd::FileDialog::new().pick_folder() { config.downloads_folder = dir.to_string_lossy().to_string(); actions.config_changed = true; } }
                if !config.downloads_folder.is_empty() && ui.button("Use default").clicked() { config.downloads_folder.clear(); actions.config_changed = true; }
            });

            if crate::storage::persistence::is_portable_active() {
                ui.label(
                    egui::RichText::new(format!(
                        "Portable mode active: settings, library, PEQ presets, and caches live in \"{}\".",
                        crate::storage::persistence::data_root_dir().display()
                    ))
                    .size(11.0)
                    .color(Color32::from_rgb(140, 230, 170)),
                );
            } else if config.downloads_folder.trim().is_empty() {
                ui.label(egui::RichText::new("No folder nominated: downloads go to your first Media Library folder, or Downloads/Music/ReChord.").size(11.0).color(theme_t.text_muted));
            }
        });

        ui.add_space(10.0);
        settings_card(ui, "Add-Ons", |ui| {
            addons.normalize_priorities();
            ui.label(egui::RichText::new("Top-to-bottom order decides which add-on loads and resolves streams first. Toggle ON/OFF and reorder here.").size(11.0).color(theme_t.text_muted));
            ui.add_space(4.0);
            let (mut move_up, mut move_down, mut toggled): (Option<String>, Option<String>, Option<String>) = (None, None, None);
            let total = addons.addons.len();
            for (idx, addon) in addons.addons.iter().enumerate() {
                ui.horizontal(|ui| {
                    if paint_addon_toggle_switch(ui, addon.enabled) { toggled = Some(addon.id.clone()); }
                    if addon.icon.eq_ignore_ascii_case("tidal") {
                        let (ir, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
                        draw_icon(ui.painter(), IconKind::Tidal, ir.center(), 5.5, theme_t.text_primary);
                    }
                    ui.label(egui::RichText::new(format!("#{} {} v{}", idx + 1, addon.name, addon.version)).size(12.0).color(if addon.enabled { theme_t.text_primary } else { theme_t.text_muted }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(idx + 1 < total, egui::Button::new("↓")).on_hover_text("Load later").clicked() { move_down = Some(addon.id.clone()); }
                        if ui.add_enabled(idx > 0, egui::Button::new("↑")).on_hover_text("Load earlier").clicked() { move_up = Some(addon.id.clone()); }
                    });
                });
            }
            if let Some(id) = toggled {
                if let Some(a) = addons.addons.iter_mut().find(|a| a.id == id) { a.enabled = !a.enabled; }
                addons.normalize_priorities();
                let _ = addons.save();
            }
            if let Some(id) = move_up { if addons.move_addon_up(&id) { let _ = addons.save(); } }
            if let Some(id) = move_down { if addons.move_addon_down(&id) { let _ = addons.save(); } }
            ui.add_space(4.0);
            if ui.button("Open full Add-ons manager").clicked() { actions.open_addons_page = true; }
        });

        ui.add_space(10.0);
        settings_card(ui, "Bundled Streaming Tools & Updates", |ui| {
            let status = *ui_state.tools_status.get_or_insert_with(crate::platform::process_utils::detect_bundled_tools);
            ui.label(
                egui::RichText::new("Portable ZIP and Windows Installer releases bundle FFmpeg, FFprobe, yt-dlp, and Deno in bin\\. Updates to yt-dlp install into your writable data\\bin\\ folder without UAC prompts.")
                    .size(11.5)
                    .color(theme_t.text_muted),
            );
            ui.add_space(6.0);
            for (name, origin) in [
                ("FFmpeg (24-bit DASH FLAC & Tagging)", status.ffmpeg),
                ("FFprobe (Stream Metadata)", status.ffprobe),
                ("yt-dlp (YouTube Fallback & Video)", status.yt_dlp),
                ("JS Runtime (Deno / QuickJS)", status.js_runtime),
            ] {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(name).size(12.0).color(theme_t.text_primary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let col = if origin.is_ready() {
                            Color32::from_rgb(76, 214, 134)
                        } else {
                            Color32::from_rgb(245, 178, 72)
                        };
                        ui.label(egui::RichText::new(origin.label()).size(11.5).strong().color(col));
                    });
                });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let btn_lbl = if ui_state.updating_tools {
                    "Updating yt-dlp..."
                } else {
                    "Update yt-dlp Now (No UAC)"
                };
                if ui
                    .add_enabled(
                        !ui_state.updating_tools,
                        egui::Button::new(egui::RichText::new(btn_lbl).strong().color(theme_t.accent_ink))
                            .fill(palette.accent)
                            .corner_radius(CornerRadius::same(8)),
                    )
                    .clicked()
                {
                    ui_state.updating_tools = true;
                    ui_state.tools_update_notice = "Downloading latest yt-dlp into data/bin...".into();
                    actions.update_streaming_tools = true;
                }
                if ui.button("Re-check Tools").clicked() {
                    ui_state.tools_status = Some(crate::platform::process_utils::detect_bundled_tools());
                    actions.refresh_tools_status = true;
                }
            });
            if !ui_state.tools_update_notice.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&ui_state.tools_update_notice).size(11.5).color(palette.accent_soft));
            }
        });
    });
    actions
}

fn settings_card(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui)) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    crate::ui::glass_shell::show_glass_frame(ui, 12, crate::ui::glass_renderer::GlassTier::Card, Margin::same(14), None, |ui| {
        // v1.08b: tiles fill the shell so the scroll bar sits at the edge.
        ui.set_min_width(ui.available_width());

        // Every card heading is bold.
        ui.label(egui::RichText::new(title).size(15.0).strong().color(theme_t.text_primary)); ui.add_space(6.0); add_contents(ui);
    });
}

/// Android-style segmented theme slider: System | Light | Dark | Glass.
fn theme_slider(ui: &mut Ui, mode: &mut crate::storage::persistence::ThemeMode, palette: &AdaptivePalette) -> bool {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    use crate::storage::persistence::ThemeMode;
    let mut changed = false;
    crate::ui::glass_shell::show_glass_frame(ui, 15, crate::ui::glass_renderer::GlassTier::Card, Margin::symmetric(5, 5), None, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = ((ui.available_width() - 12.0) / 4.0).max(40.0);
            for m in ThemeMode::ALL {
                let (r, resp) = ui.allocate_exact_size(egui::Vec2::new(w, 30.0), egui::Sense::click());
                let p = ui.painter();
                let active = *mode == m;
                if active {
                    p.rect_filled(r, egui::CornerRadius::same(11), palette.accent.gamma_multiply(0.30));
                    p.rect_stroke(r, egui::CornerRadius::same(11), egui::Stroke::new(1.0, palette.accent), egui::StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(r, egui::CornerRadius::same(11), theme_t.control_hover);
                }
                p.text(r.center(), egui::Align2::CENTER_CENTER, m.label(), egui::FontId::proportional(12.5), if active { theme_t.text_primary } else { theme_t.text_secondary });
                if resp.clicked() && !active {
                    *mode = m;
                    changed = true;
                }
            }
        });
    });
    changed
}
