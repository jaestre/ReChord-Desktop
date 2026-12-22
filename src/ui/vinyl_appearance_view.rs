use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::ui::theme::AdaptivePalette;
use crate::ui::vinyl_renderer::{VinylColorMode, VinylEngine, VinylFinish};

/// Desktop Vinyl & Cassette Appearance customization modal:
/// - Side-by-side live GPU preview card showing BOTH the Turntable (simplified default vs
///   photorealistic tonearm) and the OpenGL Cassette Reel (Visible Black-Tape Spools vs Full Art)
/// - Cassette reel mode toggle (`Visible spools | Full mode art`) + `Photorealistic playback` switch
/// - 3-segment color mode pill (`Black | Match album art | Custom`) + RGB swatch picker
/// - 3-column grid of ALL 16 finishes with live GPU preview thumbnails
pub fn show_vinyl_appearance_modal(
    ctx: &egui::Context,
    open: &mut bool,
    vinyl: &mut VinylEngine,
    palette: &AdaptivePalette,
    album_gl_tex: Option<glow::Texture>,
) {
    let theme_t = crate::ui::theme::theme_tokens(ctx);
    if !*open {
        return;
    }

    let album_cols = [
        palette.vinyl_primary,
        palette.vinyl_secondary,
        palette.vinyl_highlight,
    ];

    egui::Window::new("Vinyl appearance")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(470.0, 716.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(24))
                .inner_margin(Margin::ZERO),
        )
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 24, Margin::same(20), |ui| {
                // Header
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Playback appearance")
                            .size(21.0)
                            .strong()
                            .color(theme_t.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Done").size(13.0).strong())
                                    .corner_radius(CornerRadius::same(14)),
                            )
                            .clicked()
                        {
                            *open = false;
                        }
                    });
                });

                ui.add_space(10.0);

                // 1. Live Dual Preview Card: Turntable + Tonearm (left) & OpenGL Cassette Reel (right)
                crate::ui::glass_shell::show_glass_frame(
                    ui,
                    20,
                    crate::ui::glass_renderer::GlassTier::ModalCard,
                    Margin::ZERO,
                    None,
                    |ui| {
                        let (preview_rect, _) =
                            ui.allocate_exact_size(Vec2::new(430.0, 214.0), Sense::hover());
                        let r = 74.0;
                        let cy = preview_rect.center().y - 6.0;

                        let disc_center = Pos2::new(preview_rect.left() + 100.0, cy);
                        let disc_rect = Rect::from_center_size(disc_center, Vec2::splat(r * 2.0));
                        vinyl.paint_disc_in_rect(ui, disc_rect, None, None, album_cols, album_gl_tex);
                        vinyl.paint_rigid_tonearm(ui.painter(), disc_center, r);

                        let reel_center = Pos2::new(preview_rect.right() - 96.0, cy);
                        let reel_rect = Rect::from_center_size(reel_center, Vec2::splat(r * 2.0));
                        vinyl.paint_cassette_reel_in_rect(
                            ui,
                            reel_rect,
                            None,
                            vinyl.spin_accum_rad * 1.9,
                            0.62,
                            vinyl.cassette_full_art,
                            album_cols,
                            album_gl_tex,
                        );

                        ui.painter().text(
                            Pos2::new(disc_center.x, preview_rect.bottom() - 14.0),
                            Align2::CENTER_CENTER,
                            "Vinyl + Tonearm",
                            FontId::proportional(11.0),
                            theme_t.text_secondary,
                        );
                        ui.painter().text(
                            Pos2::new(reel_center.x, preview_rect.bottom() - 14.0),
                            Align2::CENTER_CENTER,
                            if vinyl.cassette_full_art {
                                "Tape reel · Full Art"
                            } else {
                                "Tape reel · Reel"
                            },
                            FontId::proportional(11.0),
                            theme_t.text_secondary,
                        );
                    },
                );

                ui.add_space(10.0);

                // 1b. Tape Reel Art Mode, Tape Color & Photorealistic Playback Toggle
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Tape reel:").size(12.5).color(theme_t.text_secondary));
                    if ui
                        .selectable_label(!vinyl.cassette_full_art, "Reel")
                        .clicked()
                    {
                        vinyl.cassette_full_art = false;
                    }
                    if ui
                        .selectable_label(vinyl.cassette_full_art, "Full Art")
                        .clicked()
                    {
                        vinyl.cassette_full_art = true;
                    }
                    ui.separator();
                    if ui
                        .selectable_label(!vinyl.cassette_tape_brown, "Black tape")
                        .clicked()
                    {
                        vinyl.cassette_tape_brown = false;
                    }
                    if ui
                        .selectable_label(vinyl.cassette_tape_brown, "Brown tape")
                        .clicked()
                    {
                        vinyl.cassette_tape_brown = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(&mut vinyl.photorealistic, "Photorealistic playback");
                    });
                });

                ui.add_space(10.0);

                // 2. 3-Segment Color Mode Selector: Black | Match album art | Custom
                crate::ui::glass_shell::show_glass_frame(
                    ui,
                    14,
                    crate::ui::glass_renderer::GlassTier::ModalCard,
                    Margin::same(4),
                    None,
                    |ui| {
                        ui.columns(3, |cols| {
                            for (idx, mode) in VinylColorMode::ALL.iter().enumerate() {
                                let selected = vinyl.color_mode == *mode;
                                let btn = egui::Button::new(
                                    egui::RichText::new(mode.label())
                                        .size(13.0)
                                        .strong()
                                        .color(if selected {
                                            theme_t.text_primary
                                        } else {
                                            theme_t.text_muted
                                        }),
                                )
                                .fill(if selected {
                                    Color32::from_rgb(44, 44, 52)
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(CornerRadius::same(10));

                                if cols[idx]
                                    .add_sized(Vec2::new(cols[idx].available_width(), 32.0), btn)
                                    .clicked()
                                {
                                    vinyl.color_mode = *mode;
                                }
                            }
                        });
                    },
                );

                if vinyl.color_mode == VinylColorMode::Custom {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Custom press color:")
                                .size(12.5)
                                .color(theme_t.text_secondary),
                        );
                        ui.color_edit_button_rgb(&mut vinyl.custom_color);
                    });
                }

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("Surface finish (all 16 styles, shared by Vinyl & Tape reel)")
                        .size(14.5)
                        .strong()
                        .color(theme_t.text_primary),
                );
                ui.add_space(8.0);

                // 3. Scrollable 3-Column Grid of All 16 Finishes
                egui::ScrollArea::vertical().max_height(265.0).show(ui, |ui| {
                    let card_w = 132.0;
                    let card_h = 112.0;
                    for row in VinylFinish::ALL.chunks(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            for &finish in row {
                                let selected = vinyl.finish == finish;
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());

                                let stroke = if selected {
                                    Stroke::new(2.0, theme_t.text_primary)
                                } else if resp.hovered() {
                                    Stroke::new(1.0, Color32::from_white_alpha(80))
                                } else {
                                    Stroke::new(1.0, theme_t.border)
                                };

                                crate::ui::glass_shell::paint_glass_painter(
                                    ui.painter(),
                                    rect,
                                    16.0,
                                    crate::ui::glass_renderer::GlassTier::ModalCard,
                                    selected || resp.hovered(),
                                );
                                if selected {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(16),
                                        stroke,
                                        egui::StrokeKind::Inside,
                                    );
                                }

                                let thumb_rect = Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 44.0),
                                    Vec2::splat(64.0),
                                );
                                // Only run GPU shader for finish thumbnails visible inside the scroll viewport!
                                if thumb_rect.intersects(ui.clip_rect()) {
                                    vinyl.paint_cassette_reel_in_rect(
                                        ui,
                                        thumb_rect,
                                        Some(finish),
                                        0.45,
                                        0.60,
                                        vinyl.cassette_full_art,
                                        album_cols,
                                        album_gl_tex,
                                    );
                                }

                                ui.painter().text(
                                    Pos2::new(rect.center().x, rect.bottom() - 18.0),
                                    Align2::CENTER_CENTER,
                                    finish.label(),
                                    FontId::proportional(12.5),
                                    theme_t.text_primary,
                                );

                                if resp.clicked() {
                                    vinyl.finish = finish;
                                }
                            }
                        });
                        ui.add_space(10.0);
                    }
                });
            });
        });
}
