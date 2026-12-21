use egui::{Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::audio::dac_detector::AudioOutputDevice;
use crate::audio::telemetry::{PeqDspMode, PipelineSnapshot};
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::theme::AdaptivePalette;

#[derive(Debug, Default)]
pub struct AudioOutputActions {
    pub selected_device_id: Option<String>,
    pub refresh_devices: bool,
    pub toggle_spatial_audio: bool,
    pub open_listen_together: bool,
    pub open_peq: bool,
    pub open_pipeline: bool,
    pub volume_changed: Option<f32>,
}

#[allow(clippy::too_many_arguments)]
pub fn show_audio_output_sheet(
    ctx: &egui::Context,
    open: &mut bool,
    devices: &[AudioOutputDevice],
    active_device_id: &str,
    spatial_audio_enabled: bool,
    listen_together_sub: &str,
    volume_01: f32,
    snap: &PipelineSnapshot,
    palette: &AdaptivePalette,
) -> AudioOutputActions {
    let theme_t = crate::ui::theme::theme_tokens(ctx);
    let mut actions = AudioOutputActions::default();
    if !*open {
        return actions;
    }

    let usb_exclusive_active = snap.is_external_usb_dac && snap.backend.is_exclusive();

    egui::Window::new("Audio output")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(440.0, 600.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(24))
                .inner_margin(Margin::ZERO),
        )
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 24, Margin::same(20), |ui| {
            ui.vertical_centered(|ui| {
                let (grab_rect, _) = ui.allocate_exact_size(Vec2::new(42.0, 4.0), Sense::hover());
                ui.painter()
                    .rect_filled(grab_rect, CornerRadius::same(2), Color32::from_white_alpha(80));
            });
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Audio output")
                        .size(20.0)
                        .strong()
                        .color(theme_t.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("Scan DACs").size(12.5))
                                .corner_radius(CornerRadius::same(12)),
                        )
                        .clicked()
                    {
                        actions.refresh_devices = true;
                    }
                });
            });

            ui.add_space(12.0);

            egui::ScrollArea::vertical()
                .max_height(500.0)
                .show(ui, |ui| {
                    for dev in devices {
                        let is_active = dev.id == active_device_id;
                        let icon = if dev.is_external_usb_dac {
                            IconKind::UsbDac
                        } else {
                            IconKind::PhonePc
                        };
                        let max_khz = dev
                            .supported_rates_hz
                            .last()
                            .copied()
                            .unwrap_or(48_000) as f32
                            / 1000.0;
                        let sub = if is_active {
                            let lock_txt = if dev.is_external_usb_dac && !snap.exclusive_lock_held {
                                " · Auto-released on pause"
                            } else {
                                ""
                            };
                            format!(
                                "Playing here · {} · {}-bit / {:.0} kHz{}",
                                dev.brand, dev.max_bit_depth, max_khz, lock_txt
                            )
                        } else {
                            format!(
                                "{} · up to {}-bit / {:.0} kHz",
                                dev.brand, dev.max_bit_depth, max_khz
                            )
                        };

                        if draw_output_card(
                            ui,
                            icon,
                            &dev.display_label,
                            &sub,
                            is_active,
                            false,
                            if is_active { Some(IconKind::Check) } else { None },
                        ) {
                            actions.selected_device_id = Some(dev.id.clone());
                        }
                        ui.add_space(8.0);
                    }

                    // Working Listen Together Card (enabled by default!)
                    if draw_output_card(
                        ui,
                        IconKind::PeopleGroup,
                        "Listen together",
                        listen_together_sub,
                        true,
                        false,
                        Some(IconKind::ChevronRight),
                    ) {
                        actions.open_listen_together = true;
                    }
                    ui.add_space(8.0);

                    let spatial_sub = if usb_exclusive_active {
                        "Disabled in USB DAC Exclusive Bit-Perfect mode"
                    } else if spatial_audio_enabled {
                        "Active · Widens stereo tracks"
                    } else {
                        "Widens stereo tracks for a more immersive feel"
                    };
                    if draw_output_card(
                        ui,
                        IconKind::SpatialSpeaker,
                        "Spatial audio",
                        spatial_sub,
                        spatial_audio_enabled && !usb_exclusive_active,
                        usb_exclusive_active,
                        if spatial_audio_enabled && !usb_exclusive_active {
                            Some(IconKind::Check)
                        } else {
                            None
                        },
                    ) && !usb_exclusive_active
                    {
                        actions.toggle_spatial_audio = true;
                    }
                    ui.add_space(8.0);

                    let peq_sub = if !snap.peq_active {
                        "Bypassed (100/100 Strict Bit-Perfect)".into()
                    } else if snap.peq_dsp_mode == PeqDspMode::HardwareDacOffload {
                        "Hardware DAC PEQ (100/100 Bit-Perfect Pass-Through)".into()
                    } else {
                        format!(
                            "Bit-Perfect Transport + 64-bit PEQ · {} bands · {:+.1} dB",
                            snap.peq_active_bands, snap.peq_preamp_db
                        )
                    };
                    if draw_output_card(
                        ui,
                        IconKind::SlidersEq,
                        "Parametric EQ (Peace GUI)",
                        &peq_sub,
                        snap.peq_active,
                        false,
                        Some(IconKind::ChevronRight),
                    ) {
                        actions.open_peq = true;
                    }
                    ui.add_space(8.0);

                    crate::ui::glass_shell::show_glass_frame(
                        ui,
                        16,
                        crate::ui::glass_renderer::GlassTier::ModalCard,
                        Margin::symmetric(16, 14),
                        None,
                        |ui| {
                            let (row_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 24.0),
                                Sense::hover(),
                            );
                            draw_icon(
                                ui.painter(),
                                IconKind::SpeakerHigh,
                                Pos2::new(row_rect.left() + 10.0, row_rect.center().y),
                                9.5,
                                theme_t.text_secondary,
                            );
                            let bar = Rect::from_min_max(
                                Pos2::new(row_rect.left() + 34.0, row_rect.center().y - 4.0),
                                Pos2::new(row_rect.right() - 4.0, row_rect.center().y + 4.0),
                            );
                            let resp = ui.interact(
                                bar.expand(6.0),
                                ui.id().with("sheet_vol_bar"),
                                Sense::click_and_drag(),
                            );
                            ui.painter().rect_filled(
                                bar,
                                CornerRadius::same(4),
                                Color32::from_white_alpha(26),
                            );
                            let fill_w = bar.width() * volume_01.clamp(0.0, 1.0);
                            ui.painter().rect_filled(
                                Rect::from_min_size(bar.min, Vec2::new(fill_w, bar.height())),
                                CornerRadius::same(4),
                                palette.accent,
                            );
                            if (resp.clicked() || resp.dragged())
                                && resp.interact_pointer_pos().is_some()
                            {
                                let px = resp.interact_pointer_pos().unwrap().x;
                                actions.volume_changed =
                                    Some(((px - bar.left()) / bar.width()).clamp(0.0, 1.0));
                            }
                        });
                    ui.add_space(8.0);

                    if draw_output_card(
                        ui,
                        IconKind::Waveform,
                        "Audio Pipeline",
                        &snap.output_sheet_subtitle(),
                        false,
                        false,
                        Some(IconKind::ChevronRight),
                    ) {
                        actions.open_pipeline = true;
                    }
                });
            });
        });

    actions
}

fn draw_output_card(
    ui: &mut Ui,
    icon: IconKind,
    title: &str,
    subtitle: &str,
    highlighted: bool,
    disabled: bool,
    trailing_icon: Option<IconKind>,
) -> bool {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 64.0), Sense::click());

    let fill = if disabled {
        Color32::from_rgba_unmultiplied(34, 36, 40, 160)
    } else if highlighted {
        Color32::from_rgba_unmultiplied(64, 68, 76, 225)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(54, 58, 66, 225)
    } else {
        Color32::from_rgba_unmultiplied(44, 47, 53, 215)
    };

    let painter = ui.painter();
    let _ = fill;
    crate::ui::glass_shell::paint_glass_painter(
        painter,
        rect,
        16.0,
        crate::ui::glass_renderer::GlassTier::ModalCard,
        highlighted || resp.hovered(),
    );

    let text_alpha = if disabled { 0.42 } else { 1.0 };
    let icon_center = Pos2::new(rect.left() + 30.0, rect.center().y);
    painter.circle_filled(
        icon_center,
        18.0,
        Color32::from_white_alpha(if disabled { 12 } else { 24 }),
    );
    draw_icon(
        painter,
        icon,
        icon_center,
        10.5,
        theme_t.text_primary.gamma_multiply(text_alpha),
    );

    painter.text(
        Pos2::new(rect.left() + 58.0, rect.top() + 14.0),
        Align2::LEFT_TOP,
        title,
        egui::FontId::proportional(14.5),
        theme_t.text_primary.gamma_multiply(text_alpha),
    );
    painter.text(
        Pos2::new(rect.left() + 58.0, rect.top() + 36.0),
        Align2::LEFT_TOP,
        subtitle,
        egui::FontId::proportional(11.5),
        theme_t.text_secondary.gamma_multiply(text_alpha),
    );

    if let Some(tr) = trailing_icon {
        draw_icon(
            painter,
            tr,
            Pos2::new(rect.right() - 22.0, rect.center().y),
            8.5,
            theme_t.text_secondary.gamma_multiply(text_alpha),
        );
    }

    resp.clicked() && !disabled
}
