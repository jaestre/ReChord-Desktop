use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::ui::theme::AdaptivePalette;
use crate::ui::vinyl_renderer::{VinylColorMode, VinylEngine, VinylFinish};

fn draw_color_mode_selector(
    ui: &mut Ui,
    vinyl: &mut VinylEngine,
    theme_t: crate::ui::theme::UiThemeTokens,
    custom_label: &str,
) {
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
                egui::RichText::new(custom_label)
                    .size(12.5)
                    .color(theme_t.text_secondary),
            );
            ui.color_edit_button_rgb(&mut vinyl.custom_color);
        });
    }
}

/// Dedicated Vinyl Appearance customization modal (Vinyl + Tonearm only; zero Tape reel controls).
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
        .fixed_size(Vec2::new(470.0, 696.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(24))
                .inner_margin(Margin::ZERO),
        )
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 24, Margin::same(20), |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Vinyl appearance")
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

                // Live Vinyl + Tonearm Preview Card
                crate::ui::glass_shell::show_glass_frame(
                    ui,
                    20,
                    crate::ui::glass_renderer::GlassTier::ModalCard,
                    Margin::ZERO,
                    None,
                    |ui| {
                        let (preview_rect, _) =
                            ui.allocate_exact_size(Vec2::new(430.0, 206.0), Sense::hover());
                        let r = 76.0;
                        let disc_center = Pos2::new(preview_rect.center().x - 14.0, preview_rect.center().y - 6.0);
                        let disc_rect = Rect::from_center_size(disc_center, Vec2::splat(r * 2.0));
                        vinyl.paint_disc_in_rect(ui, disc_rect, None, None, album_cols, album_gl_tex);
                        let painter = ui.painter().clone();
                        vinyl.paint_rigid_tonearm(&painter, disc_center, r);
                        painter.text(
                            Pos2::new(preview_rect.center().x, preview_rect.bottom() - 13.0),
                            Align2::CENTER_CENTER,
                            format!("Vinyl + Tonearm · {}", vinyl.finish.label()),
                            FontId::proportional(11.0),
                            theme_t.text_secondary,
                        );
                    },
                );

                ui.add_space(12.0);
                draw_color_mode_selector(ui, vinyl, theme_t, "Custom press color:");

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("Surface finish (all 16 vinyl styles)")
                        .size(14.5)
                        .strong()
                        .color(theme_t.text_primary),
                );
                ui.add_space(8.0);

                egui::ScrollArea::vertical().id_salt("vinyl_finishes_scroll").max_height(280.0).show(ui, |ui| {
                    let card_w = 132.0;
                    let card_h = 112.0;
                    for row in VinylFinish::ALL.chunks(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            for &finish in row {
                                let selected = vinyl.finish == finish;
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                                let painter = ui.painter().clone();
                                crate::ui::glass_shell::paint_glass_painter(
                                    &painter,
                                    rect,
                                    16.0,
                                    crate::ui::glass_renderer::GlassTier::ModalCard,
                                    selected || resp.hovered(),
                                );
                                if selected {
                                    painter.rect_stroke(
                                        rect,
                                        CornerRadius::same(16),
                                        Stroke::new(2.0, theme_t.text_primary),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let thumb_rect = Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 44.0),
                                    Vec2::splat(64.0),
                                );
                                if thumb_rect.intersects(ui.clip_rect()) {
                                    vinyl.paint_disc_in_rect(
                                        ui,
                                        thumb_rect,
                                        Some(finish),
                                        None,
                                        album_cols,
                                        album_gl_tex,
                                    );
                                }
                                painter.text(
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

/// Dedicated Tape Reel Appearance customization modal (Tape reel only; zero Vinyl preview).
pub fn show_tape_appearance_modal(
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

    egui::Window::new("Tape reel appearance")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(470.0, 728.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(24))
                .inner_margin(Margin::ZERO),
        )
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 24, Margin::same(20), |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Tape reel appearance")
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

                // Live Dual-Spool Tape Reel Preview Card
                crate::ui::glass_shell::show_glass_frame(
                    ui,
                    20,
                    crate::ui::glass_renderer::GlassTier::ModalCard,
                    Margin::ZERO,
                    None,
                    |ui| {
                        let (preview_rect, _) =
                            ui.allocate_exact_size(Vec2::new(430.0, 206.0), Sense::hover());
                        let r = 68.0;
                        let cy = preview_rect.center().y - 6.0;
                        let left_rect = Rect::from_center_size(
                            Pos2::new(preview_rect.center().x - 84.0, cy + 6.0),
                            Vec2::splat(r * 2.0),
                        );
                        let right_rect = Rect::from_center_size(
                            Pos2::new(preview_rect.center().x + 84.0, cy - 6.0),
                            Vec2::splat(r * 2.0),
                        );
                        vinyl.paint_cassette_reel_in_rect(
                            ui,
                            left_rect,
                            None,
                            vinyl.spin_accum_rad * 1.8,
                            0.68,
                            vinyl.cassette_full_art,
                            album_cols,
                            album_gl_tex,
                        );
                        vinyl.paint_cassette_reel_in_rect(
                            ui,
                            right_rect,
                            None,
                            vinyl.spin_accum_rad * 1.8,
                            0.44,
                            vinyl.cassette_full_art,
                            album_cols,
                            album_gl_tex,
                        );
                        let mode_lbl = if vinyl.cassette_full_art { "Full Art" } else { "Reel" };
                        let tape_lbl = if vinyl.cassette_tape_brown { "Brown tape" } else { "Black tape" };
                        ui.painter().text(
                            Pos2::new(preview_rect.center().x, preview_rect.bottom() - 13.0),
                            Align2::CENTER_CENTER,
                            format!("Tape reel · {mode_lbl} · {tape_lbl}"),
                            FontId::proportional(11.0),
                            theme_t.text_secondary,
                        );
                    },
                );

                ui.add_space(10.0);

                // Clean non-overlapping Reel mode & Tape color selector row
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Reel mode:").size(12.5).color(theme_t.text_secondary));
                    if ui.selectable_label(!vinyl.cassette_full_art, "Reel").clicked() {
                        vinyl.cassette_full_art = false;
                    }
                    if ui.selectable_label(vinyl.cassette_full_art, "Full Art").clicked() {
                        vinyl.cassette_full_art = true;
                    }
                    ui.separator();
                    if ui.selectable_label(!vinyl.cassette_tape_brown, "Black tape").clicked() {
                        vinyl.cassette_tape_brown = false;
                    }
                    if ui.selectable_label(vinyl.cassette_tape_brown, "Brown tape").clicked() {
                        vinyl.cassette_tape_brown = true;
                    }
                });

                ui.add_space(10.0);
                draw_color_mode_selector(ui, vinyl, theme_t, "Custom flange color:");

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("Reel flange finish (all 16 styles)")
                        .size(14.5)
                        .strong()
                        .color(theme_t.text_primary),
                );
                ui.add_space(8.0);

                egui::ScrollArea::vertical().id_salt("tape_finishes_scroll").max_height(265.0).show(ui, |ui| {
                    let card_w = 132.0;
                    let card_h = 112.0;
                    for row in VinylFinish::ALL.chunks(3) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            for &finish in row {
                                let selected = vinyl.finish == finish;
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                                let painter = ui.painter().clone();
                                crate::ui::glass_shell::paint_glass_painter(
                                    &painter,
                                    rect,
                                    16.0,
                                    crate::ui::glass_renderer::GlassTier::ModalCard,
                                    selected || resp.hovered(),
                                );
                                if selected {
                                    painter.rect_stroke(
                                        rect,
                                        CornerRadius::same(16),
                                        Stroke::new(2.0, theme_t.text_primary),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let thumb_rect = Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 44.0),
                                    Vec2::splat(64.0),
                                );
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
                                painter.text(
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
