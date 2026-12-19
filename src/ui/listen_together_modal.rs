use egui::{Align2, Color32, CornerRadius, Margin, Stroke, Vec2};
use crate::integrations::listen_together::{ListenRole, ListenTogetherManager, DEFAULT_RELAY_URL};
use crate::ui::theme::AdaptivePalette;

pub struct ListenTogetherUiState {
    pub join_input: String,
    pub relay_input: String,
    pub feedback: String,
    /// When the modal was first shown - guards the click-outside close so the
    /// click that opened it cannot immediately dismiss it.
    pub shown_at: Option<f64>,
}
impl Default for ListenTogetherUiState {
    fn default() -> Self {
        Self { join_input: String::new(), relay_input: DEFAULT_RELAY_URL.into(), feedback: String::new(), shown_at: None }
    }
}
#[derive(Debug, Default)]
pub struct ListenTogetherActions {
    pub restart_host: bool,
    pub stop_session: bool,
    pub join_invite: Option<String>,
    pub set_guest_control: Option<bool>,
    pub relay_url_changed: Option<String>,
    pub check_relay_health: bool,
    pub set_max_members: Option<usize>,
}

pub fn show_listen_together_modal(
    ctx: &egui::Context,
    open: &mut bool,
    mgr: &ListenTogetherManager,
    ui_state: &mut ListenTogetherUiState,
    palette: &AdaptivePalette,
) -> ListenTogetherActions {
    let mut actions = ListenTogetherActions::default();
    if !*open { return actions; }
    if ui_state.relay_input.trim().is_empty() {
        ui_state.relay_input = mgr.relay_base().to_string();
    }
    let relay_status = mgr.status_shared_string();
    let is_error = mgr.status_is_terminal_error()
        || relay_status.starts_with("No party") || relay_status.starts_with("That party")
        || relay_status.starts_with("Connection") || relay_status.starts_with("Lost the")
        || relay_status.starts_with("Could not") || relay_status.starts_with("Relay rejected")
        || relay_status.contains("denied");

    let win = egui::Window::new("Listen Together").title_bar(false).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size(Vec2::new(490.0, 510.0))
        .frame(egui::Frame::window(&ctx.style()).fill(Color32::from_rgba_unmultiplied(24, 26, 30, 205)).corner_radius(CornerRadius::same(22)).stroke(Stroke::new(1.0, Color32::from_white_alpha(26))).inner_margin(Margin::same(20)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Listen Together").size(20.0).strong().color(Color32::WHITE));
            });
            ui.label(egui::RichText::new("Share your 6-character party code so friends on ReChord PC or Android/BitChord can listen in sync.").size(12.0).color(Color32::from_gray(165)));
            ui.add_space(10.0);

            egui::Frame::new().fill(Color32::from_rgba_unmultiplied(46, 49, 55, 210)).corner_radius(CornerRadius::same(14)).stroke(Stroke::new(1.0, palette.accent.gamma_multiply(0.5))).inner_margin(Margin::same(12)).show(ui, |ui| {
                let (is_hosting, is_joined) = (mgr.role == ListenRole::Hosting, matches!(mgr.role, ListenRole::Joined { .. }));
                let live_code = mgr.shared_state.read().map(|s| s.room_code.clone()).unwrap_or_else(|_| mgr.room_code.clone());
                let members = mgr.members();
                ui.label(egui::RichText::new(if is_hosting && !live_code.is_empty() { format!("● LIVE HOSTING · Room {live_code}") } else if is_hosting { "Connecting to Listen Together relay…".into() } else if is_joined && !live_code.is_empty() { format!("● JOINED · Room {live_code}") } else { "Host a Session".into() }).strong().color(if (is_hosting || is_joined) && !live_code.is_empty() { Color32::from_rgb(92, 224, 148) } else { Color32::WHITE }));
                ui.add_space(6.0);
                if (is_hosting || is_joined) && !live_code.is_empty() {
                    let invite_url = if mgr.relay_base() == DEFAULT_RELAY_URL { format!("https://bitchord.kushagrasingh.in/invite/{live_code}") } else { format!("https://bitchord.kushagrasingh.in/invite/{live_code}?server={}", crate::addons::url_encode_simple(mgr.relay_base())) };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&live_code).size(24.0).strong().monospace().color(Color32::WHITE));
                        ui.add_space(10.0);
                        if ui.button("Copy Code").clicked() { ctx.copy_text(live_code.clone()); ui_state.feedback = format!("Copied party code {live_code}!"); }
                        if ui.button("Copy Link").clicked() { ctx.copy_text(invite_url); ui_state.feedback = "Copied invite link!".into(); }
                    });
                    if !members.is_empty() { ui.add_space(4.0); ui.label(egui::RichText::new(format!("In room ({}): {}", members.len(), members.join(", "))).size(11.5).color(Color32::from_gray(180))); }
                    if is_hosting { let mut gc = mgr.guest_control(); if ui.checkbox(&mut gc, "Allow guests to control playback").changed() { actions.set_guest_control = Some(gc); } }
                    ui.add_space(4.0);
                    let member_count = members.len().max(1);
                    let mut maxv = mgr.max_members();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Max listeners:").size(12.0).color(egui::Color32::from_gray(190)));
                        if ui.add_enabled(maxv > 2, egui::Button::new("-").corner_radius(CornerRadius::same(6))).clicked() { maxv -= 1; }
                        ui.label(egui::RichText::new(format!("{maxv}")).strong().color(egui::Color32::WHITE));
                        if ui.add_enabled(maxv < 10, egui::Button::new("+").corner_radius(CornerRadius::same(6))).clicked() { maxv += 1; }
                        if maxv != mgr.max_members() {
                            if maxv < member_count {
                                ui.label(egui::RichText::new("Cannot set to a number lower than the current number of listeners").strong().color(egui::Color32::from_rgb(245, 80, 80)));
                            } else {
                                actions.set_max_members = Some(maxv);
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(if is_hosting { "New Room Code" } else { "Start Hosting" }).clicked() { actions.restart_host = true; }
                    if (is_hosting || is_joined) && ui.button("Leave Room").clicked() { actions.stop_session = true; }
                });
            });

            ui.add_space(10.0);
            egui::Frame::new().fill(Color32::from_rgba_unmultiplied(46, 49, 55, 210)).corner_radius(CornerRadius::same(14)).stroke(Stroke::new(1.0, Color32::from_white_alpha(18))).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.label(egui::RichText::new("Join a Friend's Room").strong().color(Color32::WHITE));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let resp = ui.add(egui::TextEdit::singleline(&mut ui_state.join_input).hint_text("6-character code or invite link (e.g. ZUF6JN)").desired_width(330.0));
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.add(egui::Button::new(egui::RichText::new("Join").strong().color(Color32::from_rgb(14, 16, 20))).fill(palette.accent).corner_radius(CornerRadius::same(8))).clicked() || enter) && !ui_state.join_input.trim().is_empty() {
                        actions.join_invite = Some(ui_state.join_input.clone());
                    }
                });
            });

            ui.add_space(10.0);
            // BitChord Relay Server URL selector & health check (eliminates silent server mismatch 404s!)
            egui::Frame::new().fill(Color32::from_rgb(26, 29, 36)).corner_radius(CornerRadius::same(12)).stroke(Stroke::new(1.0, Color32::from_white_alpha(14))).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.label(egui::RichText::new("BitChord Relay Server (must match host phone's server)").size(11.5).strong().color(Color32::from_gray(205)));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut ui_state.relay_input).desired_width(290.0));
                    if r.lost_focus() && ui_state.relay_input.trim() != mgr.relay_base() {
                        actions.relay_url_changed = Some(ui_state.relay_input.clone());
                    }
                    if ui.small_button("Check Relay").clicked() {
                        actions.relay_url_changed = Some(ui_state.relay_input.clone());
                        actions.check_relay_health = true;
                    }
                    if ui_state.relay_input.trim() != DEFAULT_RELAY_URL && ui.small_button("Default").clicked() {
                        ui_state.relay_input = DEFAULT_RELAY_URL.into();
                        actions.relay_url_changed = Some(DEFAULT_RELAY_URL.into());
                    }
                });
            });

            ui.add_space(10.0);
            let (msg, col) = if is_error { (relay_status.as_str(), Color32::from_rgb(245, 108, 108)) } else if !ui_state.feedback.is_empty() { (ui_state.feedback.as_str(), palette.accent_soft) } else { (relay_status.as_str(), palette.accent_soft) };
            ui.label(egui::RichText::new(msg).size(12.0).color(col));
        });
    // Click outside closes it, like every other popup (no Done button).
    let now = ctx.input(|i| i.time);
    if ui_state.shown_at.is_none() { ui_state.shown_at = Some(now); }
    if let Some(win) = win {
        let settled = now - ui_state.shown_at.unwrap_or(now) > 0.25;
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx.input(|i| i.pointer.interact_pos()).map(|p| !win.response.rect.contains(p)).unwrap_or(false);
        if settled && clicked_outside { *open = false; }
    }
    if !*open { ui_state.shown_at = None; }
    actions
}
