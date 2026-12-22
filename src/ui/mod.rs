pub mod addons_view; pub mod audio_output_sheet; pub mod audio_pipeline_modal; pub mod badges;
pub mod bottom_bar; pub mod explore_view; pub mod glass_renderer; pub mod glass_shell; pub mod icons; pub mod library_view;
pub mod listen_together_modal; pub mod now_playing_layout; pub mod overflow_menu; pub mod peq_panel; pub mod poster_layout;
pub mod replay_experience;
pub mod right_drawer; pub mod search_view; pub mod settings_view; pub mod setup_view; pub mod theme;
pub mod speaker_appearance_view; pub mod speaker_now_playing; pub mod speaker_renderer; pub mod video_player_view; pub mod vinyl_appearance_view; pub mod vinyl_now_playing;
pub mod vinyl_renderer; pub mod ytm_view;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerLayout { Vinyl, Poster, Cassette, Speaker }
impl PlayerLayout {
    /// Cycles Vinyl -> Poster -> Tape reel (Cassette) -> Speaker -> Vinyl.
    pub fn toggle(self) -> Self {
        match self {
            Self::Vinyl => Self::Poster,
            Self::Poster => Self::Cassette,
            Self::Cassette => Self::Speaker,
            Self::Speaker => Self::Vinyl,
        }
    }
}

/// Dropdown for the Switch-layout button: all three Now Playing faces, the
/// active one included and marked, styled like the active media buttons.
/// Returns the chosen layout, if any.
pub fn layout_menu(
    ui: &egui::Ui,
    popup_id: egui::Id,
    button_resp: &egui::Response,
    current: PlayerLayout,
    fill: egui::Color32,
    accent: egui::Color32,
) -> Option<PlayerLayout> {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    if button_resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    let mut picked = None;
    egui::popup_below_widget(
        ui,
        popup_id,
        button_resp,
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 12, egui::Margin::same(6), |ui| {
                    ui.set_min_width(150.0);
                    for (label, lay) in [
                        ("Vinyl", PlayerLayout::Vinyl),
                        ("Poster", PlayerLayout::Poster),
                        ("Tape reel", PlayerLayout::Cassette),
                        ("Speaker", PlayerLayout::Speaker),
                    ] {
                        let active = current == lay;
                        let (r, rsp) = ui.allocate_exact_size(
                            egui::Vec2::new(ui.available_width(), 30.0),
                            egui::Sense::click(),
                        );
                        let p = ui.painter();
                        if active || rsp.hovered() {
                            p.rect_filled(
                                r,
                                egui::CornerRadius::same(7),
                                if active { accent.gamma_multiply(0.28) } else { fill.gamma_multiply(1.32) },
                            );
                            if active {
                                p.rect_stroke(r, egui::CornerRadius::same(7), egui::Stroke::new(1.0, accent), egui::StrokeKind::Inside);
                            }
                        }
                        p.text(
                            egui::Pos2::new(r.left() + 10.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(12.5),
                            if active { accent } else { theme_t.text_primary },
                        );
                        if active {
                            p.circle_filled(egui::Pos2::new(r.right() - 12.0, r.center().y), 3.0, accent);
                        }
                        if rsp.clicked() {
                            picked = Some(lay);
                        }
                    }
                });
        },
    );
    if picked.is_some() {
        ui.memory_mut(|m| m.close_popup());
    }
    picked
}

/// Extended Switch-layout dropdown: the three playback faces (Vinyl, Poster,
/// Cassette) with the Cassette face modes - Spools (partial art) and Full Art -
/// nested underneath Cassette.
pub fn layout_menu_with_cassette_mode(
    ui: &egui::Ui,
    popup_id: egui::Id,
    button_resp: &egui::Response,
    current: PlayerLayout,
    cassette_full_art: bool,
    fill: egui::Color32,
    accent: egui::Color32,
) -> Option<(PlayerLayout, Option<bool>)> {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    if button_resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    let mut picked = None;
    egui::popup_below_widget(
        ui,
        popup_id,
        button_resp,
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 12, egui::Margin::same(6), |ui| {
                ui.set_min_width(172.0);
                for (label, lay) in [
                    ("Vinyl", PlayerLayout::Vinyl),
                    ("Poster", PlayerLayout::Poster),
                    ("Tape reel", PlayerLayout::Cassette),
                        ("Speaker", PlayerLayout::Speaker),
                ] {
                    let active = current == lay;
                    let (r, rsp) = ui.allocate_exact_size(
                        egui::Vec2::new(ui.available_width(), 30.0),
                        egui::Sense::click(),
                    );
                    let p = ui.painter();
                    if active || rsp.hovered() {
                        p.rect_filled(
                            r,
                            egui::CornerRadius::same(7),
                            if active { accent.gamma_multiply(0.28) } else { fill.gamma_multiply(1.32) },
                        );
                        if active {
                            p.rect_stroke(r, egui::CornerRadius::same(7), egui::Stroke::new(1.0, accent), egui::StrokeKind::Inside);
                        }
                    }
                    p.text(
                        egui::Pos2::new(r.left() + 10.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(12.5),
                        if active { accent } else { theme_t.text_primary },
                    );
                    if active {
                        p.circle_filled(egui::Pos2::new(r.right() - 12.0, r.center().y), 3.0, accent);
                    }
                    if rsp.clicked() {
                        picked = Some((lay, None));
                    }
                    // Nest the two cassette face modes under Cassette.
                    if lay == PlayerLayout::Cassette {
                        for (fa, sub) in [(false, "Reel"), (true, "Full Art")] {
                            let sub_active = current == PlayerLayout::Cassette && cassette_full_art == fa;
                            let (sr, ssp) = ui.allocate_exact_size(
                                egui::Vec2::new(ui.available_width(), 24.0),
                                egui::Sense::click(),
                            );
                            let p = ui.painter();
                            let text_r = sr.shrink2(egui::vec2(18.0, 0.0));
                            if sub_active || ssp.hovered() {
                                p.rect_filled(
                                    text_r,
                                    egui::CornerRadius::same(6),
                                    if sub_active { accent.gamma_multiply(0.20) } else { fill.gamma_multiply(1.32) },
                                );
                            }
                            p.text(
                                egui::Pos2::new(text_r.left() + 8.0, sr.center().y),
                                egui::Align2::LEFT_CENTER,
                                sub,
                                egui::FontId::proportional(11.5),
                                if sub_active { accent } else { theme_t.text_secondary },
                            );
                            if sub_active {
                                p.circle_filled(egui::Pos2::new(text_r.right() - 10.0, sr.center().y), 2.5, accent);
                            }
                            if ssp.clicked() {
                                picked = Some((PlayerLayout::Cassette, Some(fa)));
                            }
                        }
                        ui.add_space(2.0);
                    }
                }
            });
        },
    );
    if picked.is_some() {
        ui.memory_mut(|m| m.close_popup());
    }
    picked
}

/// v1.08b: circular glass icon button shared by the nav header and the
/// Explore carousels, so every ‹ › / refresh control looks identical.
pub const SCROLLBAR_GUTTER: f32 = 18.0;

pub fn play_all_pill_button(ui: &mut egui::Ui, id_salt: &str, label: &str) -> bool {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let font = egui::FontId::proportional(12.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), theme_t.text_primary)
        .size()
        .x;
    let size = egui::vec2((text_w + 26.0).max(68.0), 28.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let resp = ui
        .interact(rect, ui.id().with(id_salt), egui::Sense::click())
        .on_hover_text(label);
    let hot = resp.hovered();
    crate::ui::glass_shell::paint_glass_painter(
        ui.painter(),
        rect,
        14.0,
        crate::ui::glass_renderer::GlassTier::FloatingChrome,
        hot,
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(14),
        egui::Stroke::new(1.0, if hot { theme_t.border_hover } else { theme_t.border }),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        if hot { theme_t.text_primary } else { theme_t.text_secondary },
    );
    resp.clicked()
}

pub fn round_glass_button(ui: &mut egui::Ui, id: &str, enabled: bool, glyph: &str, tip: &str) -> bool {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::hover());
    let center = rect.center();
    let resp = ui.interact(rect, ui.id().with(id), egui::Sense::click()).on_hover_text(tip);
    let p = ui.painter();
    crate::ui::glass_shell::paint_glass_circle(p, center, 15.0, false, enabled && resp.hovered(), theme_t.text_primary);
    p.text(
        center,
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(17.0),
        if enabled {
            if resp.hovered() { theme_t.text_primary } else { theme_t.text_secondary }
        } else {
            theme_t.text_muted.gamma_multiply(0.55)
        },
    );
    enabled && resp.clicked()
}

/// v1.06: shared Back/Forward pair drawn before each screen's title. The
/// views fill `back`/`forward`; the host decides what they navigate.
#[derive(Debug, Default)]
pub struct NavHeader { pub can_back: bool, pub can_fwd: bool, pub back: bool, pub forward: bool }
impl NavHeader {
    pub fn new(can_back: bool, can_fwd: bool) -> Self { Self { can_back, can_fwd, back: false, forward: false } }
    /// v1.08b: circular glass navigation buttons instead of default squares.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if round_glass_button(ui, "nav_back_circle", self.can_back, "‹", "Back") { self.back = true; }
        ui.add_space(3.0);
        if round_glass_button(ui, "nav_fwd_circle", self.can_fwd, "›", "Forward") { self.forward = true; }
        ui.add_space(5.0);
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab { Home, Search, NowPlaying, Library, Explore, ParametricEq, Addons, Settings, AlbumDetail }
