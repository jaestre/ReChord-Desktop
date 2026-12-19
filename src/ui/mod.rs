pub mod addons_view; pub mod audio_output_sheet; pub mod audio_pipeline_modal; pub mod badges;
pub mod bottom_bar; pub mod explore_view; pub mod glass_shell; pub mod icons; pub mod library_view;
pub mod listen_together_modal; pub mod overflow_menu; pub mod peq_panel; pub mod poster_layout;
pub mod right_drawer; pub mod search_view; pub mod settings_view; pub mod setup_view; pub mod theme;
pub mod video_player_view; pub mod vinyl_appearance_view; pub mod vinyl_now_playing;
pub mod vinyl_renderer; pub mod ytm_view;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerLayout { Vinyl, Poster, Cassette }
impl PlayerLayout {
    /// Cycles Vinyl -> Poster -> Cassette -> Vinyl.
    pub fn toggle(self) -> Self {
        match self {
            Self::Vinyl => Self::Poster,
            Self::Poster => Self::Cassette,
            Self::Cassette => Self::Vinyl,
        }
    }
}

/// v1.08b: circular glass icon button shared by the nav header and the
/// Explore carousels, so every ‹ › / refresh control looks identical.
pub fn round_glass_button(ui: &mut egui::Ui, id: &str, enabled: bool, glyph: &str, tip: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::hover());
    let center = rect.center();
    let resp = ui.interact(rect, ui.id().with(id), egui::Sense::click()).on_hover_text(tip);
    let p = ui.painter();
    p.circle_filled(center, 15.0, egui::Color32::from_rgba_unmultiplied(20, 32, 50, 45));
    p.circle_stroke(center, 15.0, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(10)));
    p.text(
        center,
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(17.0),
        if enabled {
            if resp.hovered() { egui::Color32::WHITE } else { egui::Color32::from_gray(205) }
        } else {
            egui::Color32::from_white_alpha(70)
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
