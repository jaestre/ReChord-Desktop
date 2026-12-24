use std::fs;
use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Sense, Stroke, Ui, Vec2};
use crate::addons::{AccountProvider, AddonRegistry, MAX_BULK_ADDON_URLS};
use crate::storage::persistence::AppConfig;
use crate::storage::secure_vault::{save_vault, SecureSecrets};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;

pub struct AddonsUiState {
    pub show_url_dialog: bool,
    pub show_bulk_dialog: bool,
    pub url_input: String,
    pub bulk_urls_input: String,
    pub key_input: String,
    pub banner: String,
    pub bulk_failures: Vec<String>,
    pub active_auth_modal: Option<AccountProvider>,
    pub email_input: String,
    pub password_input: String,
    pub advanced_tidal_client_id: String,
    pub show_advanced_pkce: bool,
    pub pending_deezer_browser: bool,
    pub auth_busy_label: Option<String>,
}

impl Default for AddonsUiState {
    fn default() -> Self {
        Self {
            show_url_dialog: false,
            show_bulk_dialog: false,
            url_input: String::new(),
            bulk_urls_input: String::new(),
            key_input: String::new(),
            banner: String::new(),
            bulk_failures: Vec::new(),
            active_auth_modal: None,
            email_input: String::new(),
            password_input: String::new(),
            advanced_tidal_client_id: String::new(),
            show_advanced_pkce: false,
            pending_deezer_browser: false,
            auth_busy_label: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct AddonsViewActions {
    pub config_changed: bool,
    pub registry_changed: bool,
    pub qobuz_sign_in: Option<(String, String)>,
    pub tidal_pkce_sign_in: Option<String>,
    pub deezer_browser_sign_in: bool,
    pub deezer_finish_sign_in: bool,
    pub sign_out_provider: Option<AccountProvider>,
}

pub fn paint_addon_toggle_switch(ui: &mut Ui, enabled: bool) -> bool {
    let (sw_rect, sw_resp) = ui.allocate_exact_size(Vec2::new(62.0, 26.0), Sense::click());
    let fill = if enabled { Color32::from_rgb(46, 204, 113) } else { Color32::from_rgb(52, 56, 64) };
    ui.painter().rect_filled(sw_rect, CornerRadius::same(13), fill);
    let knob_x = if enabled { sw_rect.right() - 13.0 } else { sw_rect.left() + 13.0 };
    ui.painter().circle_filled(Pos2::new(knob_x, sw_rect.center().y), 10.0, Color32::WHITE);
    ui.painter().text(
        Pos2::new(if enabled { sw_rect.left() + 18.0 } else { sw_rect.right() - 18.0 }, sw_rect.center().y),
        Align2::CENTER_CENTER,
        if enabled { "ON" } else { "OFF" },
        FontId::proportional(10.0),
        Color32::WHITE,
    );
    sw_resp
        .on_hover_text(if enabled { "Add-on is ON (click to disable)" } else { "Add-on is OFF (click to enable)" })
        .clicked()
}

pub fn show_addons_view(
    ui: &mut Ui,
    registry: &mut AddonRegistry,
    vault: &mut SecureSecrets,
    config: &mut AppConfig,
    state: &mut AddonsUiState,
    palette: &AdaptivePalette,
) -> AddonsViewActions {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let mut actions = AddonsViewActions::default();
    registry.normalize_priorities();
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Sources & Add-ons").size(22.0).strong().color(theme_t.text_primary));
        ui.add_space(12.0);
        if ui
            .add(
                egui::Button::new(
                    egui::RichText::new("+ Load Add-on File(s) (.json)...")
                        .strong()
                        .color(theme_t.accent_ink),
                )
                .fill(palette.accent)
                .corner_radius(CornerRadius::same(10)),
            )
            .clicked()
        {
            if let Some(paths) = rfd::FileDialog::new()
                .add_filter("Add-on Manifest / Bundle JSON", &["json"])
                .pick_files()
            {
                let mut total_added = 0usize;
                let mut total_skipped = 0usize;
                let mut errs = Vec::new();
                for path in paths {
                    match fs::read_to_string(&path) {
                        Ok(raw) => match registry.install_bulk_manifest_json(vault, &raw, None, "") {
                            Ok(rep) => {
                                total_added += rep.added_names.len();
                                total_skipped += rep.skipped_duplicates;
                                errs.extend(rep.failures);
                            }
                            Err(e) => errs.push(format!("{}: {e}", path.display())),
                        },
                        Err(e) => errs.push(format!("{}: {e}", path.display())),
                    }
                }
                let _ = registry.save();
                let _ = save_vault(vault);
                state.banner = format!(
                    "Added {total_added} · Skipped {total_skipped} duplicates · {} failed",
                    errs.len()
                );
                state.bulk_failures = errs;
                actions.registry_changed = total_added > 0;
            }
        }
        if ui
            .add(egui::Button::new("+ Import Add-ons in Bulk...").corner_radius(CornerRadius::same(10)))
            .clicked()
        {
            state.show_bulk_dialog = !state.show_bulk_dialog;
            if state.show_bulk_dialog {
                state.show_url_dialog = false;
            }
        }
        if ui
            .add(egui::Button::new("+ Load Single URL...").corner_radius(CornerRadius::same(10)))
            .clicked()
        {
            state.show_url_dialog = !state.show_url_dialog;
            if state.show_url_dialog {
                state.show_bulk_dialog = false;
            }
        }
    });
    ui.label(
        egui::RichText::new(
            "Top-to-bottom order determines which add-on loads and resolves streams first. Use the ON/OFF switch to enable or pause any add-on on demand.",
        )
        .size(12.0)
        .color(theme_t.text_muted),
    );

    if state.show_url_dialog {
        ui.add_space(8.0);
        crate::ui::glass_shell::show_glass_frame(
            ui,
            12,
            crate::ui::glass_renderer::GlassTier::Card,
            Margin::same(12),
            Some(Stroke::new(1.0, palette.accent.gamma_multiply(0.5))),
            |ui| {
                ui.label(egui::RichText::new("Load Sealed Add-on from Manifest URL").strong().color(theme_t.text_primary));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Manifest / Root URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.url_input)
                            .password(true)
                            .hint_text("https://.../manifest.json (masked)")
                            .desired_width(340.0),
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Optional Token:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.key_input)
                            .password(true)
                            .hint_text("Optional bearer token (masked)")
                            .desired_width(240.0),
                    );
                    if ui.button("Load & Encrypt").clicked() {
                        match registry.install_from_manifest_url(vault, &state.url_input, &state.key_input) {
                            Ok(name) => {
                                let _ = registry.save();
                                let _ = save_vault(vault);
                                state.banner = format!("Loaded \"{name}\" and sealed in encrypted vault.");
                                state.bulk_failures.clear();
                                state.url_input.clear();
                                state.key_input.clear();
                                state.show_url_dialog = false;
                                actions.registry_changed = true;
                            }
                            Err(e) => state.banner = e,
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        state.url_input.clear();
                        state.key_input.clear();
                        state.show_url_dialog = false;
                    }
                });
            },
        );
    }

    if state.show_bulk_dialog {
        let entry_cnt = state
            .bulk_urls_input
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .count();
        ui.add_space(8.0);
        crate::ui::glass_shell::show_glass_frame(
            ui,
            12,
            crate::ui::glass_renderer::GlassTier::Card,
            Margin::same(12),
            Some(Stroke::new(1.0, palette.accent.gamma_multiply(0.55))),
            |ui| {
                ui.label(egui::RichText::new("Import add-ons in bulk").size(15.0).strong().color(theme_t.text_primary));
                ui.label(
                    egui::RichText::new(
                        "Paste one add-on URL per line (# comments ignored). Each source is checked before it is added, existing add-ons are skipped, and paste order is preserved.",
                    )
                    .size(11.5)
                    .color(theme_t.text_secondary),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut state.bulk_urls_input)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY)
                        .hint_text("https://addon-one.example.com\nhttps://addon-two.example.com/manifest.json"),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{entry_cnt} URLs · Maximum {MAX_BULK_ADDON_URLS} per import"))
                            .size(11.5)
                            .color(theme_t.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            state.show_bulk_dialog = false;
                        }
                        if ui.add_enabled(entry_cnt > 0, egui::Button::new("Import")).clicked() {
                            let rep = registry.install_bulk_urls(vault, &state.bulk_urls_input, &state.key_input);
                            let _ = registry.save();
                            let _ = save_vault(vault);
                            state.banner = rep.summary_line();
                            state.bulk_failures = rep.failures;
                            if !rep.added_names.is_empty() {
                                actions.registry_changed = true;
                            }
                        }
                    });
                });
                for err in state.bulk_failures.iter().take(8) {
                    ui.label(egui::RichText::new(err).size(11.0).color(Color32::from_rgb(245, 158, 118)));
                }
                if state.bulk_failures.len() > 8 {
                    ui.label(
                        egui::RichText::new(format!("…and {} more", state.bulk_failures.len() - 8))
                            .size(11.0)
                            .color(theme_t.text_muted),
                    );
                }
            },
        );
    }

    if !state.banner.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(&state.banner).size(12.0).color(Color32::from_rgb(92, 224, 148)));
    }

    if registry.any_downloads_enabled_for_vault(vault) {
        ui.add_space(10.0);
        crate::ui::glass_shell::show_glass_frame(
            ui,
            12,
            crate::ui::glass_renderer::GlassTier::Card,
            Margin::same(12),
            None,
            |ui| {
                ui.label(egui::RichText::new("Add-on Downloads Location").strong().color(theme_t.text_primary));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Saving downloads to: {}", config.effective_downloads_dir().display()))
                            .size(12.0)
                            .color(palette.accent_soft),
                    );
                    if ui.button("Choose folder...").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            config.downloads_folder = dir.to_string_lossy().to_string();
                            actions.config_changed = true;
                        }
                    }
                    if !config.downloads_folder.is_empty() && ui.button("Use default").clicked() {
                        config.downloads_folder.clear();
                        actions.config_changed = true;
                    }
                });
            },
        );
    }

    ui.add_space(12.0);
    let active_cnt = registry.addons.iter().filter(|a| a.enabled).count();
    ui.label(
        egui::RichText::new(format!(
            "Loaded Add-ons ({} total · {} active in priority order)",
            registry.addons.len(),
            active_cnt
        ))
        .size(15.0)
        .strong()
        .color(theme_t.text_primary),
    );
    ui.add_space(6.0);

    let mut remove_id: Option<String> = None;
    let mut move_up_id: Option<String> = None;
    let mut move_down_id: Option<String> = None;
    let mut move_top_id: Option<String> = None;
    let mut dirty = false;
    let total_addons = registry.addons.len();

    egui::ScrollArea::vertical().show(ui, |ui| {
        for (idx, addon) in registry.addons.iter_mut().enumerate() {
            let is_on = addon.enabled;
            let card_stroke = if is_on {
                Some(Stroke::new(1.0, palette.accent.gamma_multiply(0.35)))
            } else {
                None
            };
            crate::ui::glass_shell::show_glass_frame(
                ui,
                12,
                crate::ui::glass_renderer::GlassTier::Card,
                Margin::same(12),
                card_stroke,
                |ui| {
                    ui.horizontal(|ui| {
                        egui::Frame::new()
                            .fill(if is_on { palette.accent.gamma_multiply(0.22) } else { theme_t.control_hover })
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!("#{}", idx + 1))
                                        .size(12.0)
                                        .strong()
                                        .monospace()
                                        .color(if is_on { palette.accent } else { theme_t.text_muted }),
                                );
                            });
                        ui.add_space(4.0);
                        if paint_addon_toggle_switch(ui, is_on) {
                            if let Some(prov) = addon.account_provider {
                                if !is_on && !prov.is_signed_in(vault) {
                                    // Android SourcesScreen parity: flipping ON while signed out opens sign-in!
                                    state.active_auth_modal = Some(prov);
                                    if prov == AccountProvider::Tidal {
                                        state.advanced_tidal_client_id = vault.tidal_client_id.clone();
                                    }
                                } else {
                                    addon.enabled = !addon.enabled;
                                    dirty = true;
                                    actions.registry_changed = true;
                                    state.banner = format!("{} turned {}.", addon.name, if addon.enabled { "ON" } else { "OFF" });
                                }
                            } else {
                                addon.enabled = !addon.enabled;
                                dirty = true;
                                actions.registry_changed = true;
                                state.banner = format!("{} turned {}.", addon.name, if addon.enabled { "ON" } else { "OFF" });
                            }
                        }
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                if addon.icon.eq_ignore_ascii_case("tidal") {
                                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    draw_icon(ui.painter(), IconKind::Tidal, ir.center(), 6.0, theme_t.text_primary);
                                }
                                ui.label(
                                    egui::RichText::new(format!("{} v{} [{}]", addon.name, addon.version, addon.kind.label()))
                                        .size(14.0)
                                        .strong()
                                        .color(if is_on { theme_t.text_primary } else { theme_t.text_muted }),
                                );
                            });
                            let dl_badge = if addon.allow_downloads {
                                if let Some(prov) = addon.account_provider {
                                    if prov.is_signed_in(vault) { " · Streaming + FLAC Downloads" } else { " · Sign in for Streaming & Downloads" }
                                } else {
                                    " · Downloads enabled"
                                }
                            } else {
                                " · Streaming only"
                            };
                            let state_tag = if is_on { "Active" } else { "Paused (OFF)" };
                            let vault_tag = if addon.account_provider.is_some() { " · DPAPI session" } else { " · Manifest sealed in OS vault" };
                            ui.label(
                                egui::RichText::new(format!("{state_tag} · {}{}{vault_tag}", addon.last_status, dl_badge))
                                    .size(11.5)
                                    .color(if is_on { palette.accent_soft } else { theme_t.text_muted }),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(prov) = addon.account_provider {
                                if prov.is_signed_in(vault) {
                                    if ui.button("Sign out").clicked() {
                                        actions.sign_out_provider = Some(prov);
                                    }
                                    if ui.button("Account").clicked() {
                                        state.active_auth_modal = Some(prov);
                                        if prov == AccountProvider::Tidal {
                                            state.advanced_tidal_client_id = vault.tidal_client_id.clone();
                                        }
                                    }
                                } else if ui
                                    .add(
                                        egui::Button::new(egui::RichText::new("Sign in").strong().color(theme_t.accent_ink))
                                            .fill(palette.accent)
                                            .corner_radius(CornerRadius::same(8)),
                                    )
                                    .clicked()
                                {
                                    state.active_auth_modal = Some(prov);
                                    if prov == AccountProvider::Tidal {
                                        state.advanced_tidal_client_id = vault.tidal_client_id.clone();
                                    }
                                }
                            } else if !addon.is_builtin && ui.button("Remove").clicked() {
                                remove_id = Some(addon.id.clone());
                            }
                            if ui.button("Test").clicked() {
                                addon.last_status = AddonRegistry::test_addon_connection(addon, vault);
                                dirty = true;
                            }
                            if ui.add_enabled(idx + 1 < total_addons, egui::Button::new("↓")).on_hover_text("Load later (lower priority)").clicked() {
                                move_down_id = Some(addon.id.clone());
                            }
                            if ui.add_enabled(idx > 0, egui::Button::new("↑")).on_hover_text("Load earlier (higher priority)").clicked() {
                                move_up_id = Some(addon.id.clone());
                            }
                            if idx > 0 && ui.small_button("Top").on_hover_text("Move to Priority #1 (loads first)").clicked() {
                                move_top_id = Some(addon.id.clone());
                            }
                        });
                    });
                },
            );
            ui.add_space(6.0);
        }
    });

    if let Some(id) = move_top_id {
        if registry.move_addon_to_top(&id) {
            dirty = true;
            actions.registry_changed = true;
        }
    }
    if let Some(id) = move_up_id {
        if registry.move_addon_up(&id) {
            dirty = true;
            actions.registry_changed = true;
        }
    }
    if let Some(id) = move_down_id {
        if registry.move_addon_down(&id) {
            dirty = true;
            actions.registry_changed = true;
        }
    }
    if let Some(id) = remove_id {
        registry.remove_addon(&id, vault);
        let _ = save_vault(vault);
        dirty = true;
        actions.registry_changed = true;
    }
    if dirty {
        let _ = registry.save();
    }

    // Android-parity Account Sign-in Modal triggered from the Add-on row or toggle switch
    if let Some(prov) = state.active_auth_modal {
        let mut keep_open = true;
        let busy = state.auth_busy_label.is_some();
        egui::Window::new(format!("{} · Account", prov.display_name()))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .frame(egui::Frame::NONE)
            .show(ui.ctx(), |ui| {
                crate::ui::glass_shell::show_modal_glass_body(ui, 18, Margin::same(18), |ui| {
                    ui.set_min_width(390.0);
                    ui.label(egui::RichText::new(prov.display_name()).size(17.0).strong().color(palette.accent));
                    ui.add_space(6.0);
                    if prov.is_signed_in(vault) {
                        ui.label(egui::RichText::new(prov.account_summary(vault)).size(13.0).color(theme_t.text_primary));
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Streaming and standardized FLAC downloads (cover art + synced lyrics) are enabled while this add-on is ON.")
                                .size(11.5)
                                .color(theme_t.text_muted),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Sign out").clicked() {
                                actions.sign_out_provider = Some(prov);
                                keep_open = false;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Close").clicked() { keep_open = false; }
                            });
                        });
                    } else {
                        match prov {
                            AccountProvider::Qobuz => {
                                ui.label(
                                    egui::RichText::new("Signs in directly via play.qobuz.com (dynamic bundle app_id/app_secret extraction). Password is hashed locally via MD5 and never stored. Note: if Qobuz is unavailable in your region, enable a VPN for initial sign-in.")
                                        .size(11.5)
                                        .color(theme_t.text_muted),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label("Email:");
                                    ui.add(egui::TextEdit::singleline(&mut state.email_input).hint_text("you@example.com").desired_width(290.0));
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label("Password:");
                                    ui.add(egui::TextEdit::singleline(&mut state.password_input).password(true).desired_width(270.0));
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if ui.add_enabled(!busy, egui::Button::new(egui::RichText::new("Sign in to Qobuz").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() {
                                        let em = state.email_input.trim().to_string();
                                        let pw = std::mem::take(&mut state.password_input);
                                        if em.is_empty() || pw.is_empty() {
                                            state.banner = "Enter both Qobuz email and password.".into();
                                        } else {
                                            state.auth_busy_label = Some("Signing in to Qobuz...".into());
                                            actions.qobuz_sign_in = Some((em, pw));
                                        }
                                    }
                                    if ui.button("Cancel").clicked() {
                                        state.password_input.clear();
                                        keep_open = false;
                                    }
                                });
                            }
                            AccountProvider::Tidal => {
                                ui.label(
                                    egui::RichText::new("Uses secure OAuth 2.0 Authorization Code + PKCE (RFC 7636) with a local 127.0.0.1 callback. ReChord never sees your TIDAL password and seals tokens in Windows DPAPI.")
                                        .size(11.5)
                                        .color(theme_t.text_muted),
                                );
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if ui.add_enabled(!busy, egui::Button::new(egui::RichText::new("Sign in with TIDAL (PKCE)").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() {
                                        let custom_cid = state.advanced_tidal_client_id.trim().to_string();
                                        vault.tidal_client_id = custom_cid.clone();
                                        let _ = save_vault(vault);
                                        state.auth_busy_label = Some("Waiting for TIDAL PKCE sign-in in your browser...".into());
                                        actions.tidal_pkce_sign_in = Some(custom_cid);
                                    }
                                    if ui.button("Cancel").clicked() { keep_open = false; }
                                });
                                ui.add_space(8.0);
                                if ui.small_button(if state.show_advanced_pkce { "▾ Hide Advanced" } else { "▸ Advanced (Custom Client ID)" }).clicked() {
                                    state.show_advanced_pkce = !state.show_advanced_pkce;
                                }
                                if state.show_advanced_pkce {
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("Optional: leave blank to use built-in PKCE Client ID:").size(11.0).color(theme_t.text_muted));
                                    ui.add(egui::TextEdit::singleline(&mut state.advanced_tidal_client_id).hint_text("Built-in public PKCE Client ID").desired_width(340.0));
                                }
                            }
                            AccountProvider::Deezer => {
                                ui.label(
                                    egui::RichText::new("Opens deezer.com in your browser and automatically detects & verifies your authenticated session via deezer.getUserData (no manual ARL paste required).")
                                        .size(11.5)
                                        .color(theme_t.text_muted),
                                );
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if ui.add_enabled(!busy, egui::Button::new(egui::RichText::new("Sign in with Deezer").strong().color(theme_t.accent_ink)).fill(palette.accent).corner_radius(CornerRadius::same(10))).clicked() {
                                        state.pending_deezer_browser = true;
                                        actions.deezer_browser_sign_in = true;
                                    }
                                    if state.pending_deezer_browser && ui.button("Finish sign-in").clicked() {
                                        state.auth_busy_label = Some("Verifying Deezer browser session...".into());
                                        actions.deezer_finish_sign_in = true;
                                    }
                                    if ui.button("Cancel").clicked() { keep_open = false; }
                                });
                            }
                        }
                        if let Some(ref bmsg) = state.auth_busy_label {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new(bmsg).size(12.0).color(palette.accent_soft));
                        }
                    }
                });
            });
        if !keep_open {
            state.active_auth_modal = None;
            state.auth_busy_label = None;
        }
    }
    actions
}
