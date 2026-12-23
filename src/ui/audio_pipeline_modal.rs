use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Stroke, Ui, Vec2};

use crate::audio::telemetry::{PeqDspMode, PipelineSnapshot};

pub fn show_audio_pipeline_modal(ctx: &egui::Context, open: &mut bool, snap: &PipelineSnapshot) {
    let theme_t = crate::ui::theme::theme_tokens(ctx);
    if !*open {
        return;
    }

    egui::Window::new("Audio Pipeline")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(460.0, 650.0))
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 22, Margin::same(20), |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("Audio Pipeline")
                        .size(20.0)
                        .strong()
                        .color(theme_t.text_primary),
                );
                ui.label(
                    egui::RichText::new("Live signal path, decoder to output")
                        .size(12.5)
                        .color(theme_t.text_secondary),
                );
            });

            ui.add_space(14.0);

            let (score, headline) = snap.fidelity_score();
            let accent = if score >= 98 {
                Color32::from_rgb(92, 224, 148)
            } else if score >= 85 {
                Color32::from_rgb(232, 232, 238)
            } else {
                Color32::from_rgb(245, 178, 72)
            };

            crate::ui::glass_shell::show_glass_frame(
                ui,
                16,
                crate::ui::glass_renderer::GlassTier::ModalCard,
                Margin::same(16),
                None,
                |ui| {
                    ui.horizontal(|ui| {
                        draw_fidelity_gauge(ui, score, accent);
                        ui.add_space(16.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("FIDELITY")
                                    .size(10.5)
                                    .color(theme_t.text_muted),
                            );
                            ui.label(
                                egui::RichText::new(headline)
                                    .size(16.5)
                                    .strong()
                                    .color(theme_t.text_primary),
                            );
                            ui.add_space(4.0);
                            egui::Frame::new()
                                .fill(theme_t.control_hover)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(10, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(snap.backend.badge_label())
                                            .size(11.5)
                                            .color(theme_t.text_primary),
                                    );
                                });
                        });
                    });

                    ui.add_space(10.0);
                    let summary = if snap.is_strict_bit_perfect() {
                        if snap.peq_dsp_mode == PeqDspMode::HardwareDacOffload {
                            format!("100% Untouched PCM · EQ offloaded to {}", snap.device_name)
                        } else {
                            format!("100% Untouched Bitstream · Direct to {}", snap.device_name)
                        }
                    } else if snap.is_bit_perfect_transport_with_peq() {
                        format!(
                            "Bit-Perfect Exclusive Transport (Zero Resampling) · 64-bit f64 PEQ ({} bands) -> 32-bit DAC",
                            snap.peq_active_bands
                        )
                    } else {
                        format!("{} · {}", headline, snap.device_name)
                    };
                    ui.label(
                        egui::RichText::new(summary)
                            .size(11.5)
                            .color(theme_t.text_secondary),
                    );
                });

            ui.add_space(14.0);

            egui::ScrollArea::vertical()
                .max_height(385.0)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                    draw_pipeline_node(
                        ui,
                        "TRACK INFO",
                        theme_t.text_primary,
                        true,
                        &[
                            ("Source", snap.source_label.clone()),
                            ("Format", snap.container_format.clone()),
                            (
                                "Bit Depth",
                                snap.source_bit_depth
                                    .map(|b| format!("{b}-bit"))
                                    .unwrap_or_else(|| "Float".into()),
                            ),
                            (
                                "Sample Rate",
                                if snap.source_bit_depth == Some(1) || snap.source_sample_rate >= 2_700_000 {
                                    format!("{:.2} MHz (1-bit DSD)", snap.source_sample_rate as f64 / 1_000_000.0)
                                } else {
                                    format!("{:.1} kHz", snap.source_sample_rate as f32 / 1000.0)
                                },
                            ),
                            ("PCM Data Rate", format!("{} kbps", snap.pcm_data_rate_kbps())),
                            (
                                "Channels",
                                if snap.channels == 2 {
                                    "Stereo".into()
                                } else {
                                    format!("{} ch", snap.channels)
                                },
                            ),
                        ],
                    );

                    draw_pipeline_node(
                        ui,
                        "DECODER",
                        if snap.is_bit_truncated() {
                            Color32::from_rgb(245, 178, 72)
                        } else {
                            theme_t.text_primary
                        },
                        true,
                        &[
                            ("Decoder Name", snap.decoder_name.clone()),
                            ("Format", format!("{}-bit PCM", snap.decoded_bit_depth)),
                        ],
                    );

                    let peq_status_str = match snap.peq_dsp_mode {
                        PeqDspMode::Bypassed => "Bypassed (100% Bit-Perfect Pass-Through)".into(),
                        PeqDspMode::HardwareDacOffload => {
                            "Hardware DAC PEQ Pass-Through (Untouched PCM)".into()
                        }
                        PeqDspMode::Software64BitDirect => format!(
                            "64-bit f64 Biquads ({} bands) + Soft-Knee Limiter + 32-bit TPDF Dither",
                            snap.peq_active_bands
                        ),
                    };
                    draw_pipeline_node(
                        ui,
                        "PARAMETRIC EQ",
                        if snap.peq_dsp_mode == PeqDspMode::Software64BitDirect {
                            Color32::from_rgb(104, 194, 255)
                        } else {
                            Color32::from_rgb(92, 224, 148)
                        },
                        true,
                        &[
                            ("Mode", peq_status_str),
                            ("Headroom", format!("{:+.1} dB", snap.peq_preamp_db)),
                        ],
                    );

                    draw_pipeline_node(
                        ui,
                        "RESAMPLER",
                        if snap.resampler_active {
                            Color32::from_rgb(245, 178, 72)
                        } else {
                            Color32::from_rgb(92, 224, 148)
                        },
                        true,
                        &[
                            (
                                "Status",
                                if snap.resampler_active {
                                    snap.resampler_name
                                        .clone()
                                        .unwrap_or_else(|| "Active".into())
                                } else {
                                    "Bypassed (Native Hardware Rate Locked)".into()
                                },
                            ),
                            (
                                "Output Rate",
                                format!("{:.1} kHz", snap.output_sample_rate as f32 / 1000.0),
                            ),
                        ],
                    );

                    draw_pipeline_node(
                        ui,
                        "HARDWARE OUTPUT",
                        accent,
                        false,
                        &[
                            ("DAC Brand", snap.device_brand.clone()),
                            ("Device", snap.device_name.clone()),
                            ("Mode", snap.backend.badge_label().into()),
                            (
                                "Exclusive Lock",
                                if !snap.backend.is_exclusive() {
                                    "Shared OS Mixer".into()
                                } else if snap.exclusive_lock_held {
                                    "Active (Auto-releases on Pause)".into()
                                } else {
                                    "Released (Other apps can play audio)".into()
                                },
                            ),
                            (
                                "DAC Format",
                                format!(
                                    "{}-bit valid in {}-bit container",
                                    snap.output_valid_bits, snap.output_container_bits
                                ),
                            ),
                        ],
                    );
                });

            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                if ui
                    .add_sized(
                        Vec2::new(150.0, 34.0),
                        egui::Button::new(egui::RichText::new("Done").size(14.5).strong())
                            .corner_radius(CornerRadius::same(17)),
                    )
                    .clicked()
                {
                    *open = false;
                }
            });
            });
        });
}

fn draw_fidelity_gauge(ui: &mut Ui, score: u8, accent: Color32) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let size = Vec2::splat(88.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = 36.0;

    let start_angle = 145.0_f32.to_radians();
    let sweep = 250.0_f32.to_radians();

    let arc_points = |frac: f32| -> Vec<Pos2> {
        let steps = 40;
        let max_a = sweep * frac.clamp(0.0, 1.0);
        (0..=steps)
            .map(|i| {
                let a = start_angle + max_a * (i as f32 / steps as f32);
                Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
            })
            .collect()
    };

    painter.add(egui::Shape::line(
        arc_points(1.0),
        Stroke::new(6.0, theme_t.border),
    ));
    painter.add(egui::Shape::line(
        arc_points(score as f32 / 100.0),
        Stroke::new(6.0, accent),
    ));

    painter.text(
        center + Vec2::new(0.0, -5.0),
        Align2::CENTER_CENTER,
        format!("{score}"),
        FontId::proportional(24.0),
        theme_t.text_primary,
    );
    painter.text(
        center + Vec2::new(0.0, 15.0),
        Align2::CENTER_CENTER,
        "/ 100",
        FontId::proportional(11.0),
        theme_t.text_muted,
    );
}

fn draw_pipeline_node(
    ui: &mut Ui,
    title: &str,
    dot_color: Color32,
    draw_connector: bool,
    rows: &[(&str, String)],
) {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let start_pos = ui.cursor().min;
    ui.horizontal_top(|ui| {
        let rail_x = start_pos.x + 14.0;
        ui.add_space(32.0);
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(11.0)
                    .strong()
                    .color(theme_t.text_muted),
            );
            ui.add_space(2.0);
            for (k, v) in rows {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{k}:"))
                            .strong()
                            .color(theme_t.text_primary),
                    );
                    ui.label(egui::RichText::new(v).color(theme_t.text_secondary));
                });
            }
            ui.add_space(12.0);
        });

        let end_y = ui.cursor().min.y;
        let painter = ui.painter();
        let node_center = Pos2::new(rail_x, start_pos.y + 8.0);
        if draw_connector {
            painter.line_segment(
                [Pos2::new(rail_x, node_center.y + 9.0), Pos2::new(rail_x, end_y)],
                Stroke::new(1.5, Color32::from_white_alpha(45)),
            );
        }
        painter.circle_filled(node_center, 8.0, Color32::from_rgb(44, 44, 50));
        painter.circle_stroke(node_center, 8.0, Stroke::new(1.5, dot_color));
        painter.circle_filled(node_center, 3.0, dot_color);
    });
}
