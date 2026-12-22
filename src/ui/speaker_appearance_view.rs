use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, Vec2};
use crate::ui::speaker_renderer::{SpeakerColorMode, SpeakerConeFinish, SpeakerEngine};
use crate::ui::theme::{theme_tokens, AdaptivePalette};

pub fn show_speaker_appearance_modal(
    ctx: &egui::Context,
    open: &mut bool,
    speaker: &mut SpeakerEngine,
    palette: &AdaptivePalette,
    album_gl_tex: Option<glow::Texture>,
) {
    if !*open { return; }
    let theme_t = theme_tokens(ctx);
    let album_cols = [palette.vinyl_primary, palette.vinyl_secondary, palette.vinyl_highlight];

    egui::Window::new("Speaker appearance")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(470.0, 728.0))
        .frame(egui::Frame::window(&ctx.style()).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).corner_radius(CornerRadius::same(24)).inner_margin(Margin::ZERO))
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 24, Margin::same(20), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Speaker appearance").size(21.0).strong().color(theme_t.text_primary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(egui::RichText::new("Done").size(13.0).strong()).corner_radius(CornerRadius::same(14))).clicked() {
                            *open = false;
                        }
                    });
                });
                ui.add_space(10.0);

                crate::ui::glass_shell::show_glass_frame(ui, 20, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::ZERO, None, |ui| {
                    let (preview_rect, _) = ui.allocate_exact_size(Vec2::new(430.0, 204.0), Sense::hover());
                    let r = 82.0;
                    let rect = Rect::from_center_size(preview_rect.center() - Vec2::new(0.0, 6.0), Vec2::splat(r * 2.0));
                    speaker.paint_speaker_in_rect(ui, rect, None, None, album_cols, album_gl_tex, Some(0.0), Some((-1.0, 0.0)), true);
                    ui.painter().text(
                        Pos2::new(preview_rect.center().x, preview_rect.bottom() - 12.0),
                        Align2::CENTER_CENTER,
                        format!("{} · {} · {}", speaker.cone_finish.label(), speaker.color_mode.label(), if speaker.dual_output { "Dual" } else { "Single" }),
                        FontId::proportional(11.0),
                        theme_t.text_secondary,
                    );
                });

                ui.add_space(10.0);
                ui.label(egui::RichText::new("Cone finish").size(14.5).strong().color(theme_t.text_primary));
                ui.add_space(6.0);
                ui.columns(3, |cols| {
                    for (i, fin) in SpeakerConeFinish::ALL.iter().enumerate() {
                        let selected = speaker.cone_finish == *fin;
                        let (r, resp) = cols[i].allocate_exact_size(Vec2::new(cols[i].available_width(), 114.0), Sense::click());
                        let cp = cols[i].painter().clone();
                        cp.rect_filled(r, CornerRadius::same(16), theme_t.surface_card);
                        cp.rect_stroke(r, CornerRadius::same(16), Stroke::new(if selected { 2.4 } else { 1.0 }, if selected { theme_t.text_primary } else { theme_t.border }), egui::StrokeKind::Inside);
                        let t_rect = Rect::from_center_size(Pos2::new(r.center().x, r.top() + 44.0), Vec2::splat(64.0));
                        let mut t_ui = cols[i].new_child(egui::UiBuilder::new().max_rect(r));
                        speaker.paint_speaker_in_rect(&mut t_ui, t_rect, Some(*fin), None, album_cols, None, Some(0.0), Some((-1.0, 0.0)), false);
                        cp.text(Pos2::new(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, fin.label(), FontId::proportional(12.0), theme_t.text_primary);
                        if resp.clicked() { speaker.cone_finish = *fin; }
                    }
                });

                ui.add_space(10.0);
                ui.label(egui::RichText::new("Speaker color").size(14.5).strong().color(theme_t.text_primary));
                ui.add_space(6.0);
                crate::ui::glass_shell::show_glass_frame(ui, 14, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::same(4), None, |ui| {
                    ui.columns(3, |cols| {
                        for (idx, mode) in SpeakerColorMode::ALL.iter().enumerate() {
                            let selected = speaker.color_mode == *mode;
                            let btn = egui::Button::new(egui::RichText::new(mode.label()).size(12.5).strong().color(if selected { theme_t.text_primary } else { theme_t.text_muted }))
                                .fill(if selected { Color32::from_rgb(44, 44, 52) } else { Color32::TRANSPARENT })
                                .corner_radius(CornerRadius::same(10));
                            if cols[idx].add_sized(Vec2::new(cols[idx].available_width(), 32.0), btn).clicked() {
                                speaker.color_mode = *mode;
                            }
                        }
                    });
                });

                if speaker.color_mode == SpeakerColorMode::Custom {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Custom cone color:").size(12.5).color(theme_t.text_secondary));
                        ui.color_edit_button_rgb(&mut speaker.custom_color);
                    });
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Speaker output:").size(12.5).color(theme_t.text_secondary));
                    if ui.selectable_label(!speaker.dual_output, "Single").clicked() { speaker.dual_output = false; }
                    if ui.selectable_label(speaker.dual_output, "Dual").clicked() { speaker.dual_output = true; }
                    ui.label(egui::RichText::new("(Share uses Single)").size(11.0).color(theme_t.text_muted));
                });

                ui.add_space(6.0);
                crate::ui::glass_shell::show_glass_frame(ui, 12, crate::ui::glass_renderer::GlassTier::ModalCard, Margin::same(10), None, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Show the whole speaker").strong().color(theme_t.text_primary));
                            ui.label(egui::RichText::new("Fit all of it on 9:16 Share output instead of a close-up").size(11.0).color(theme_t.text_secondary));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut speaker.whole_view, "");
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Move with the music").strong().color(theme_t.text_primary));
                            ui.label(egui::RichText::new("The cone pumps with the bass & BPM boom circles").size(11.0).color(theme_t.text_secondary));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut speaker.move_with_music, "");
                        });
                    });
                });
            });
        });
}
