use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, Vec2};
use crate::ui::speaker_renderer::{SpeakerColorMode, SpeakerConeFinish, SpeakerEngine, SPEAKER_PRESET_SWATCHES};
use crate::ui::theme::{theme_tokens, AdaptivePalette};

pub fn show_speaker_appearance_modal(ctx: &egui::Context, open: &mut bool, speaker: &mut SpeakerEngine, palette: &AdaptivePalette, album_gl_tex: Option<glow::Texture>) {
    if !*open { return; }
    let theme_t = theme_tokens(ctx);
    let album_cols = [palette.vinyl_primary, palette.vinyl_secondary, palette.vinyl_highlight];
    egui::Window::new("Speaker appearance").open(open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).fixed_size(Vec2::new(560.0, 690.0)).show(ctx, |ui| {
        let (prev_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 220.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(prev_rect, CornerRadius::same(18), theme_t.surface_card);
        p.rect_stroke(prev_rect, CornerRadius::same(18), Stroke::new(1.0, theme_t.border), egui::StrokeKind::Inside);
        let sp_r = (prev_rect.height() * 0.44).min(prev_rect.width() * 0.25);
        let mut prev_ui = ui.new_child(egui::UiBuilder::new().max_rect(prev_rect));
        speaker.paint_speaker_in_rect(&mut prev_ui, Rect::from_center_size(prev_rect.center(), Vec2::splat(sp_r * 2.0)), None, None, album_cols, album_gl_tex, None);
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Cone finish").size(15.0).strong().color(theme_t.text_primary));
        ui.add_space(6.0);
        ui.columns(3, |cols| {
            for (i, fin) in SpeakerConeFinish::ALL.iter().enumerate() {
                let selected = speaker.cone_finish == *fin;
                let (r, resp) = cols[i].allocate_exact_size(Vec2::new(cols[i].available_width(), 118.0), Sense::click());
                let cp = cols[i].painter().clone();
                cp.rect_filled(r, CornerRadius::same(14), theme_t.surface_card);
                cp.rect_stroke(r, CornerRadius::same(14), Stroke::new(if selected { 2.5 } else { 1.0 }, if selected { theme_t.text_primary } else { theme_t.border }), egui::StrokeKind::Inside);
                let tr = (r.height() * 0.30).min(r.width() * 0.28);
                let mut t_ui = cols[i].new_child(egui::UiBuilder::new().max_rect(r));
                speaker.paint_speaker_in_rect(&mut t_ui, Rect::from_center_size(Pos2::new(r.center().x, r.top() + 42.0), Vec2::splat(tr * 2.0)), Some(*fin), None, album_cols, None, Some(0.0));
                cp.text(Pos2::new(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, fin.label(), FontId::proportional(12.5), theme_t.text_primary);
                if resp.clicked() { speaker.cone_finish = *fin; }
            }
        });
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Speaker color").size(15.0).strong().color(theme_t.text_primary));
        ui.add_space(6.0);
        ui.columns(3, |cols| { for (i, cm) in SpeakerColorMode::ALL.iter().enumerate() { if cols[i].selectable_label(speaker.color_mode == *cm, cm.label()).clicked() { speaker.color_mode = *cm; } } });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for sw in SPEAKER_PRESET_SWATCHES.iter() {
                let col = Color32::from_rgb((sw[0] * 255.0) as u8, (sw[1] * 255.0) as u8, (sw[2] * 255.0) as u8);
                let active = speaker.color_mode == SpeakerColorMode::Custom && speaker.custom_color == *sw;
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                let sp = ui.painter(); sp.circle_filled(r.center(), 12.5, col);
                if active { sp.circle_stroke(r.center(), 14.5, Stroke::new(2.0, theme_t.text_primary)); }
                if resp.clicked() { speaker.color_mode = SpeakerColorMode::Custom; speaker.custom_color = *sw; }
            }
        });
        ui.add_space(14.0);
        crate::ui::glass_shell::show_glass_frame(ui, 12, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::same(10), None, |ui| {
            ui.horizontal(|ui| { ui.vertical(|ui| { ui.label(egui::RichText::new("Show the whole speaker").strong().color(theme_t.text_primary)); ui.label(egui::RichText::new("Fit all of it on screen instead of a close-up").size(11.5).color(theme_t.text_secondary)); }); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.checkbox(&mut speaker.whole_view, ""); }); });
            ui.add_space(6.0);
            ui.horizontal(|ui| { ui.vertical(|ui| { ui.label(egui::RichText::new("Move with the music").strong().color(theme_t.text_primary)); ui.label(egui::RichText::new("The cone pumps with the bass & shows circular arc").size(11.5).color(theme_t.text_secondary)); }); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.checkbox(&mut speaker.move_with_music, ""); }); });
        });
    });
}
