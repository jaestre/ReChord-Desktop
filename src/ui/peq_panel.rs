use std::fs;

use egui::{Align2, Color32, CornerRadius, FontId, Margin, Pos2, Sense, Stroke, Ui, Vec2};

use crate::audio::peq::{FilterType, PeqBand, PreampMode, SharedPeqConfig};
use crate::storage::persistence::{
    delete_peq_preset, load_saved_peq_presets, save_peq_preset, SavedPeqPreset,
};
use crate::ui::theme::AdaptivePalette;

/// EXACTLY 5 Built-in Presets (Edit #2):
/// Flat, Harman 2019 IEM, Harman Over-Ear 2018, Warm, and Vocal Clarity.
/// Every imported/user preset goes exclusively into the "Saved" dropdown menu!
pub const BUILTIN_PRESETS: &[(&str, &str)] = &[
    (
        "Harman 2019 IEM",
        "Preamp: -4.8 dB\nFilter 1: ON LSC Fc 105 Hz Gain 4.5 dB Q 0.70\nFilter 2: ON PK Fc 210 Hz Gain -1.8 dB Q 1.05\nFilter 3: ON PK Fc 1200 Hz Gain 0.8 dB Q 1.40\nFilter 4: ON PK Fc 3000 Hz Gain 2.4 dB Q 1.80\nFilter 5: ON PK Fc 5800 Hz Gain -1.6 dB Q 3.00\nFilter 6: ON HSC Fc 10000 Hz Gain 1.5 dB Q 0.71",
    ),
    (
        "Harman Over-Ear 2018",
        "Preamp: -4.4 dB\nFilter 1: ON LSC Fc 105 Hz Gain 4.2 dB Q 0.71\nFilter 2: ON PK Fc 220 Hz Gain -1.4 dB Q 0.90\nFilter 3: ON PK Fc 1500 Hz Gain 0.6 dB Q 1.20\nFilter 4: ON PK Fc 3000 Hz Gain 2.2 dB Q 1.60\nFilter 5: ON PK Fc 6000 Hz Gain -1.2 dB Q 2.40\nFilter 6: ON HSC Fc 10000 Hz Gain -0.8 dB Q 0.71",
    ),
    (
        "Warm",
        "Preamp: -4.2 dB\nFilter 1: ON LSC Fc 85 Hz Gain 4.0 dB Q 0.70\nFilter 2: ON PK Fc 250 Hz Gain -1.2 dB Q 1.10\nFilter 3: ON PK Fc 1800 Hz Gain 1.2 dB Q 1.40\nFilter 4: ON PK Fc 4500 Hz Gain -2.0 dB Q 2.20\nFilter 5: ON HSC Fc 10000 Hz Gain 2.0 dB Q 0.71",
    ),
    (
        "Vocal Clarity",
        "Preamp: -3.2 dB\nFilter 1: ON HP Fc 30 Hz Gain 0.0 dB Q 0.71\nFilter 2: ON PK Fc 280 Hz Gain -2.2 dB Q 1.20\nFilter 3: ON PK Fc 1400 Hz Gain 2.0 dB Q 1.30\nFilter 4: ON PK Fc 3200 Hz Gain 2.8 dB Q 1.60\nFilter 5: ON HSC Fc 9500 Hz Gain 1.2 dB Q 0.71",
    ),
];

pub struct PeqUiState {
    pub saved_presets: Vec<SavedPeqPreset>,
    pub selected_saved_name: String,
    pub save_name_input: String,
    pub import_buffer: String,
    pub show_paste_box: bool,
    pub status_banner: String,
}

impl Default for PeqUiState {
    fn default() -> Self {
        let saved_presets = load_saved_peq_presets();
        let selected_saved_name = saved_presets
            .first()
            .map(|p| p.name.clone())
            .unwrap_or_default();
        Self {
            saved_presets,
            selected_saved_name,
            save_name_input: String::new(),
            import_buffer: String::new(),
            show_paste_box: false,
            status_banner: String::new(),
        }
    }
}

pub fn show_peq_full_view(
    ui: &mut Ui,
    shared_peq: &SharedPeqConfig,
    ui_state: &mut PeqUiState,
    sample_rate_hz: u32,
    palette: &AdaptivePalette,
) -> bool {
    let sr = sample_rate_hz.max(44_100) as f64;
    let mut cfg = shared_peq.write().unwrap();
    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(6.0);

        // One control language for the whole page: equal height, radius and
        // fill for every button, dropdown, drag value and slider.
        ui.spacing_mut().button_padding = Vec2::new(9.0, 3.0);
        ui.spacing_mut().interact_size.y = 24.0;
        ui.spacing_mut().combo_width = 180.0;
        {
            let w = &mut ui.style_mut().visuals.widgets;
            for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                state.corner_radius = CornerRadius::same(8);
            }
            w.inactive.bg_fill = Color32::from_rgb(30, 38, 56);
            w.inactive.weak_bg_fill = Color32::from_rgb(30, 38, 56);
            w.inactive.fg_stroke = Stroke::new(1.0, Color32::from_gray(205));
            w.hovered.bg_fill = Color32::from_rgb(38, 48, 70);
            w.hovered.weak_bg_fill = Color32::from_rgb(38, 48, 70);
            w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
            w.active.bg_fill = palette.accent.gamma_multiply(0.8);
            w.active.weak_bg_fill = palette.accent.gamma_multiply(0.8);
        }

        // ROW 1: Master Toggle + Hardware DAC Pass-Through
        ui.horizontal_wrapped(|ui| {
            let status_text = if !cfg.enabled {
                "Bypassed (100/100 Bit-Perfect)"
            } else if cfg.hardware_dac_peq_passthrough {
                "Hardware DAC EQ (100/100 Bit-Perfect)"
            } else {
                "Bit-Perfect Transport + 64-bit PEQ: ON"
            };
            let status_col = if !cfg.enabled || cfg.hardware_dac_peq_passthrough {
                Color32::from_rgb(92, 224, 148)
            } else {
                palette.accent
            };
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new(status_text)
                            .size(12.0)
                            .strong()
                            .color(Color32::from_rgb(14, 16, 20)),
                    )
                    .fill(status_col)
                    .corner_radius(CornerRadius::same(12)),
                )
                .clicked()
            {
                cfg.enabled = !cfg.enabled;
                changed = true;
            }

            if ui
                .checkbox(
                    &mut cfg.hardware_dac_peq_passthrough,
                    "Hardware DAC PEQ Pass-Through (100% Bit-Perfect)",
                )
                .changed()
            {
                changed = true;
            }

            if ui
                .add(egui::Button::new("Flatten All"))
                .clicked()
            {
                cfg.flatten();
                changed = true;
            }

            if ui
                .add(egui::Button::new("+ Add Band"))
                .clicked()
                && cfg.bands.len() < 31
            {
                cfg.bands.push(PeqBand {
                    enabled: true,
                    filter_type: FilterType::Peaking,
                    freq_hz: 1000.0,
                    gain_db: 0.0,
                    q: 1.41,
                });
                changed = true;
            }
        });

        ui.add_space(8.0);

        // ROW 2: Import / Save .txt + Smart Loudness-Matched Auto-Preamp
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(egui::Button::new("Import AutoEQ / Peace .txt..."))
                .clicked()
            {
                if let Some(file_path) = rfd::FileDialog::new()
                    .add_filter("Equalizer APO / AutoEQ / Peace", &["txt"])
                    .pick_file()
                {
                    match fs::read_to_string(&file_path) {
                        Ok(content) => {
                            let preset_name = file_path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("Imported EQ")
                                .to_string();
                            if cfg.load_autoeq_txt(&preset_name, &content) {
                                cfg.enabled = true;
                                changed = true;
                                let normalized = cfg.export_autoeq_txt(sr);
                                match save_peq_preset(&preset_name, &normalized) {
                                    Ok(_) => {
                                        ui_state.saved_presets = load_saved_peq_presets();
                                        ui_state.selected_saved_name = preset_name.clone();
                                        ui_state.status_banner = format!(
                                            "Imported \"{preset_name}\" directly into Saved dropdown ({} bands).",
                                            cfg.bands.len()
                                        );
                                    }
                                    Err(e) => {
                                        ui_state.status_banner = format!("Applied, save error: {e}");
                                    }
                                }
                            } else {
                                ui_state.status_banner =
                                    "No valid Equalizer APO Filter lines found in file.".into();
                            }
                        }
                        Err(e) => ui_state.status_banner = format!("Could not read file: {e}"),
                    }
                }
            }

            if ui
                .add(egui::Button::new("Paste / Export .txt"))
                .clicked()
            {
                ui_state.show_paste_box = !ui_state.show_paste_box;
                if ui_state.show_paste_box {
                    ui_state.import_buffer = cfg.export_autoeq_txt(sr);
                }
            }

            ui.add(
                egui::TextEdit::singleline(&mut ui_state.save_name_input)
                    .hint_text("Preset name...")
                    .desired_width(135.0),
            );
            if ui
                .add(egui::Button::new("Save Preset"))
                .clicked()
            {
                let name = if ui_state.save_name_input.trim().is_empty() {
                    cfg.active_preset_name.clone()
                } else {
                    ui_state.save_name_input.trim().to_string()
                };
                let txt = cfg.export_autoeq_txt(sr);
                match save_peq_preset(&name, &txt) {
                    Ok(_) => {
                        cfg.active_preset_name = name.clone();
                        ui_state.saved_presets = load_saved_peq_presets();
                        ui_state.selected_saved_name = name.clone();
                        ui_state.save_name_input.clear();
                        ui_state.status_banner = format!("Saved \"{name}\" to Saved dropdown.");
                        changed = true;
                    }
                    Err(e) => ui_state.status_banner = format!("Save failed: {e}"),
                }
            }

            ui.separator();

            ui.label(egui::RichText::new("Preamp Mode:").size(12.0).color(Color32::from_gray(175)));
            let prev_pm = cfg.preamp_mode;
            egui::ComboBox::from_id_salt("peq_preamp_mode")
                .selected_text(cfg.preamp_mode.label())
                .width(180.0)
                .show_ui(ui, |ui| {
                    for pm in PreampMode::ALL {
                        ui.selectable_value(&mut cfg.preamp_mode, pm, pm.label());
                    }
                });
            if cfg.preamp_mode != prev_pm {
                cfg.auto_preamp = cfg.preamp_mode != PreampMode::Manual;
                changed = true;
            }

            let eff_preamp = cfg.effective_preamp_db(sr);
            if cfg.preamp_mode == PreampMode::Manual {
                // v1.9: the pre-amp is a slider, matching the headroom bar.
                if ui
                    .add_sized(
                        [180.0, 24.0],
                        egui::Slider::new(&mut cfg.manual_preamp_db, -24.0..=12.0)
                            .suffix(" dB")
                            .show_value(true),
                    )
                    .changed()
                {
                    changed = true;
                }
            } else {
                // v1.9: headroom is a read-only bar sized like the controls.
                let (bar, _) = ui.allocate_exact_size(egui::Vec2::new(180.0, 30.0), egui::Sense::hover());
                let track = egui::Rect::from_center_size(
                    egui::Pos2::new(bar.center().x, bar.bottom() - 6.0),
                    egui::Vec2::new(bar.width(), 5.0),
                );
                ui.painter().text(
                    egui::Pos2::new(track.left(), track.top() - 5.0),
                    egui::Align2::LEFT_BOTTOM,
                    format!("Headroom: {:+.1} dB", eff_preamp),
                    egui::FontId::proportional(10.0),
                    palette.accent,
                );
                ui.painter().rect_filled(track, egui::CornerRadius::same(3), egui::Color32::from_rgb(40, 52, 80));
                let frac = (((eff_preamp as f32) + 24.0) / 36.0).clamp(0.0, 1.0);
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(track.min, egui::Vec2::new(track.width() * frac, track.height())),
                    egui::CornerRadius::same(3),
                    palette.accent,
                );
            }
        });

        if !ui_state.status_banner.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&ui_state.status_banner)
                    .size(12.0)
                    .color(Color32::from_rgb(92, 224, 148)),
            );
        }

        ui.add_space(8.0);

        // ROW 3: EXACTLY 5 Built-in Presets + "Saved" Dropdown Menu for ALL imported presets!
        ui.horizontal_wrapped(|ui| {
            { let (sw_rect, sw_resp) = ui.allocate_exact_size(Vec2::new(64.0, 24.0), Sense::click()); let on = cfg.enabled; ui.painter().rect_filled(sw_rect, CornerRadius::same(12), if on { Color32::from_rgb(16, 190, 120) } else { Color32::from_white_alpha(18) }); if !on { ui.painter().rect_stroke(sw_rect, CornerRadius::same(12), Stroke::new(1.5, Color32::from_gray(170)), egui::StrokeKind::Middle); } let knob_r = 9.0; let knob_c = if on { Pos2::new(sw_rect.right() - knob_r - 3.0, sw_rect.center().y) } else { Pos2::new(sw_rect.left() + knob_r + 3.0, sw_rect.center().y) }; ui.painter().circle_filled(knob_c, knob_r, if on { Color32::WHITE } else { Color32::from_gray(170) }); ui.painter().text(if on { Pos2::new(sw_rect.left() + 16.0, sw_rect.center().y) } else { Pos2::new(sw_rect.right() - 16.0, sw_rect.center().y) }, Align2::CENTER_CENTER, if on { "ON" } else { "OFF" }, FontId::proportional(11.5), if on { Color32::from_rgb(10, 40, 26) } else { Color32::from_gray(200) }); if sw_resp.on_hover_text("Parametric EQ power").clicked() { cfg.enabled = !cfg.enabled; changed = true; } }
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Built-in:").size(12.0).color(Color32::from_gray(165)));
            for &(name, text) in BUILTIN_PRESETS {
                let active = cfg.active_preset_name == name;
                let btn = egui::Button::new(
                    egui::RichText::new(name).size(12.0).color(if active { Color32::from_rgb(14, 16, 20) } else { Color32::from_gray(205) }),
                )
                .fill(if active { palette.accent } else { Color32::from_rgb(30, 38, 56) })
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(14)));
                if ui.add(btn).clicked() {
                    cfg.load_autoeq_txt(name, text);
                    cfg.enabled = true;
                    changed = true;
                }
            }

            ui.separator();
            ui.label(egui::RichText::new("Saved:").size(12.0).color(palette.accent));

            let saved_label = if ui_state.saved_presets.is_empty() {
                "No imported presets".to_string()
            } else if ui_state
                .saved_presets
                .iter()
                .any(|p| p.name == cfg.active_preset_name)
            {
                cfg.active_preset_name.clone()
            } else if !ui_state.selected_saved_name.is_empty() {
                ui_state.selected_saved_name.clone()
            } else {
                "Select saved preset...".to_string()
            };

            let mut load_saved_idx: Option<usize> = None;
            egui::ComboBox::from_id_salt("peq_saved_dropdown")
                .selected_text(saved_label)
                .width(175.0)
                .show_ui(ui, |ui| {
                    if ui_state.saved_presets.is_empty() {
                        ui.label(
                            egui::RichText::new("Import a .txt file above to populate Saved presets")
                                .size(11.5)
                                .color(Color32::from_gray(150)),
                        );
                    } else {
                        for (idx, preset) in ui_state.saved_presets.iter().enumerate() {
                            let sel = cfg.active_preset_name == preset.name;
                            if ui.selectable_label(sel, &preset.name).clicked() {
                                load_saved_idx = Some(idx);
                            }
                        }
                    }
                });

            if let Some(idx) = load_saved_idx {
                if let Some(p) = ui_state.saved_presets.get(idx) {
                    if cfg.load_autoeq_txt(&p.name, &p.content) {
                        cfg.enabled = true;
                        ui_state.selected_saved_name = p.name.clone();
                        changed = true;
                    }
                }
            }

            // Delete button for currently selected Saved preset
            if !ui_state.saved_presets.is_empty() {
                let target_name = if ui_state
                    .saved_presets
                    .iter()
                    .any(|p| p.name == cfg.active_preset_name)
                {
                    cfg.active_preset_name.clone()
                } else {
                    ui_state.selected_saved_name.clone()
                };
                if let Some(pos) = ui_state
                    .saved_presets
                    .iter()
                    .position(|p| p.name == target_name)
                {
                    if ui
                        .add(egui::Button::new("Delete").corner_radius(CornerRadius::same(8)))
                        .on_hover_text(format!("Delete saved preset \"{}\"", target_name))
                        .clicked()
                    {
                        let path = ui_state.saved_presets[pos].path.clone();
                        let _ = delete_peq_preset(&path);
                        ui_state.saved_presets = load_saved_peq_presets();
                        ui_state.selected_saved_name = ui_state
                            .saved_presets
                            .first()
                            .map(|p| p.name.clone())
                            .unwrap_or_default();
                        ui_state.status_banner = format!("Deleted saved preset \"{target_name}\".");
                    }
                }
            }
        });

        if ui_state.show_paste_box {
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(26, 28, 34))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut ui_state.import_buffer)
                            .desired_rows(5)
                            .desired_width(f32::INFINITY)
                            .font(FontId::monospace(11.5)),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Apply & Save to Dropdown").clicked() {
                            let name = if ui_state.save_name_input.trim().is_empty() {
                                "Imported AutoEQ".to_string()
                            } else {
                                ui_state.save_name_input.trim().to_string()
                            };
                            if cfg.load_autoeq_txt(&name, &ui_state.import_buffer) {
                                cfg.enabled = true;
                                changed = true;
                                let _ = save_peq_preset(&name, &cfg.export_autoeq_txt(sr));
                                ui_state.saved_presets = load_saved_peq_presets();
                                ui_state.selected_saved_name = name.clone();
                                ui_state.status_banner =
                                    format!("Saved \"{name}\" to Saved dropdown.");
                                ui_state.show_paste_box = false;
                            }
                        }
                        if ui.button("Close").clicked() {
                            ui_state.show_paste_box = false;
                        }
                    });
                });
        }

        ui.add_space(10.0);
        draw_frequency_response_graph(ui, &cfg, sr, palette);
        ui.add_space(12.0);

        let band_count = cfg.bands.len().max(1);
        let avail_w = ui.available_width();
        let gap = 6.0;
        let visible_cols = band_count.min(10) as f32;
        let computed_w = ((avail_w - gap * (visible_cols - 1.0)) / visible_cols).clamp(62.0, 96.0);

        let mut remove_idx: Option<usize> = None;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (idx, band) in cfg.bands.iter_mut().enumerate() {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(26, 29, 35))
                        .corner_radius(CornerRadius::same(12))
                        .stroke(Stroke::new(1.0, Color32::from_white_alpha(16)))
                        .inner_margin(Margin::symmetric(5, 8))
                        .show(ui, |ui| {
                            ui.set_width((computed_w - 12.0).max(52.0));
                            let dv_w = (computed_w - 16.0).max(40.0);
                            ui.vertical_centered(|ui| {
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut band.enabled, "").changed() {
                                        changed = true;
                                    }
                                    ui.label(
                                        egui::RichText::new(format!("#{}", idx + 1))
                                            .size(10.5)
                                            .strong()
                                            .color(Color32::from_gray(180)),
                                    );
                                });

                                if ui
                                    .add_sized(
                                        [dv_w, 20.0],
                                        egui::Button::new(
                                            egui::RichText::new(band.filter_type.short_code())
                                                .size(10.5)
                                                .strong(),
                                        ),
                                    )
                                    .on_hover_text(band.filter_type.display_name())
                                    .clicked()
                                {
                                    let pos = FilterType::ALL
                                        .iter()
                                        .position(|&f| f == band.filter_type)
                                        .unwrap_or(0);
                                    band.filter_type =
                                        FilterType::ALL[(pos + 1) % FilterType::ALL.len()];
                                    changed = true;
                                }

                                ui.add_space(4.0);

                                let slider = egui::Slider::new(&mut band.gain_db, -15.0..=15.0)
                                    .vertical()
                                    .show_value(false);
                                if ui.add_sized(Vec2::new(24.0, 145.0), slider).changed() {
                                    changed = true;
                                }

                                if ui
                                    .add_sized(
                                        [dv_w, 20.0],
                                        egui::DragValue::new(&mut band.gain_db)
                                            .range(-18.0..=18.0)
                                            .speed(0.1)
                                            .fixed_decimals(1)
                                            .suffix("dB"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }

                                if ui
                                    .add_sized(
                                        [dv_w, 20.0],
                                        egui::DragValue::new(&mut band.freq_hz)
                                            .range(20.0..=20_000.0)
                                            .speed(5.0)
                                            .fixed_decimals(0)
                                            .suffix("Hz"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }

                                if ui
                                    .add_sized(
                                        [dv_w, 20.0],
                                        egui::DragValue::new(&mut band.q)
                                            .range(0.1..=18.0)
                                            .speed(0.05)
                                            .fixed_decimals(2)
                                            .prefix("Q"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }

                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("×")
                                                .size(11.0)
                                                .color(Color32::from_gray(145)),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Remove band")
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                }
                            });
                        });
                }
            });
        });

        if let Some(rm) = remove_idx {
            if cfg.bands.len() > 1 {
                cfg.bands.remove(rm);
                changed = true;
            }
        }
    });

    if changed {
        cfg.bump_revision();
    }
    changed
}

fn draw_frequency_response_graph(
    ui: &mut Ui,
    cfg: &crate::audio::peq::PeqConfig,
    sample_rate: f64,
    palette: &AdaptivePalette,
) {
    let w = ui.available_width();
    let h = 175.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(14), Color32::from_rgb(15, 17, 21));
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, Color32::from_white_alpha(18)),
        egui::StrokeKind::Inside,
    );

    let min_log = 20.0_f64.ln();
    let max_log = 20_000.0_f64.ln();
    let freq_to_x = |f: f64| -> f32 {
        let t = ((f.clamp(20.0, 20_000.0).ln() - min_log) / (max_log - min_log)) as f32;
        rect.left() + 14.0 + t * (rect.width() - 28.0)
    };
    let db_to_y = |db: f64| -> f32 {
        let norm = ((18.0 - db.clamp(-18.0, 18.0)) / 36.0) as f32;
        rect.top() + 10.0 + norm * (rect.height() - 26.0)
    };

    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = db_to_y(db);
        let col = if db == 0.0 {
            Color32::from_white_alpha(52)
        } else {
            Color32::from_white_alpha(16)
        };
        painter.line_segment(
            [Pos2::new(rect.left() + 8.0, y), Pos2::new(rect.right() - 8.0, y)],
            Stroke::new(1.0, col),
        );
    }

    for &(f, lbl) in &[
        (30.0, "30"),
        (60.0, "60"),
        (125.0, "125"),
        (250.0, "250"),
        (500.0, "500"),
        (1000.0, "1k"),
        (2000.0, "2k"),
        (4000.0, "4k"),
        (8000.0, "8k"),
        (16000.0, "16k"),
    ] {
        let x = freq_to_x(f);
        painter.line_segment(
            [Pos2::new(x, rect.top() + 8.0), Pos2::new(x, rect.bottom() - 18.0)],
            Stroke::new(1.0, Color32::from_white_alpha(14)),
        );
        painter.text(
            Pos2::new(x, rect.bottom() - 5.0),
            Align2::CENTER_BOTTOM,
            lbl,
            FontId::proportional(10.0),
            Color32::from_gray(135),
        );
    }

    let samples = 200;
    let mut curve = Vec::with_capacity(samples + 1);
    for i in 0..=samples {
        let t = i as f64 / samples as f64;
        let f = (min_log + t * (max_log - min_log)).exp();
        let db = if cfg.enabled {
            cfg.total_magnitude_db(f, sample_rate)
        } else {
            0.0
        };
        curve.push(Pos2::new(freq_to_x(f), db_to_y(db)));
    }

    let line_col = if cfg.enabled {
        palette.accent
    } else {
        Color32::from_gray(115)
    };
    painter.add(egui::Shape::line(curve, Stroke::new(2.4, line_col)));

    for (idx, band) in cfg.bands.iter().enumerate() {
        let bx = freq_to_x(band.freq_hz);
        let by = db_to_y(if cfg.enabled && band.enabled {
            band.gain_db
        } else {
            0.0
        });
        let node_col = if band.enabled && cfg.enabled {
            Color32::WHITE
        } else {
            Color32::from_gray(95)
        };
        painter.circle_filled(Pos2::new(bx, by), 4.5, node_col);
        painter.text(
            Pos2::new(bx, by - 9.0),
            Align2::CENTER_BOTTOM,
            format!("{}", idx + 1),
            FontId::proportional(9.5),
            node_col.gamma_multiply(0.85),
        );
    }
}
