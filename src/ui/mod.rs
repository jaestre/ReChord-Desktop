pub mod addons_view; pub mod audio_output_sheet; pub mod audio_pipeline_modal; pub mod badges;
pub mod bottom_bar; pub mod explore_view; pub mod glass_shell; pub mod icons; pub mod library_view;
pub mod listen_together_modal; pub mod overflow_menu; pub mod peq_panel; pub mod poster_layout;
pub mod right_drawer; pub mod search_view; pub mod settings_view; pub mod setup_view; pub mod theme;
pub mod video_player_view; pub mod vinyl_appearance_view; pub mod vinyl_now_playing;
pub mod vinyl_renderer; pub mod ytm_view;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerLayout { Vinyl, Poster }
impl PlayerLayout { pub fn toggle(self) -> Self { match self { Self::Vinyl => Self::Poster, Self::Poster => Self::Vinyl } } }

/// v1.06: shared Back/Forward pair drawn before each screen's title. The
/// views fill `back`/`forward`; the host decides what they navigate.
#[derive(Debug, Default)]
pub struct NavHeader { pub can_back: bool, pub can_fwd: bool, pub back: bool, pub forward: bool }
impl NavHeader {
    pub fn new(can_back: bool, can_fwd: bool) -> Self { Self { can_back, can_fwd, back: false, forward: false } }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if ui.add_enabled(self.can_back, egui::Button::new(egui::RichText::new("◀").size(12.0)).corner_radius(egui::CornerRadius::same(10))).on_hover_text("Back").clicked() { self.back = true; }
        if ui.add_enabled(self.can_fwd, egui::Button::new(egui::RichText::new("▶").size(12.0)).corner_radius(egui::CornerRadius::same(10))).on_hover_text("Forward").clicked() { self.forward = true; }
        ui.add_space(2.0);
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab { Home, Search, NowPlaying, Library, Explore, ParametricEq, Addons, Settings, AlbumDetail }
