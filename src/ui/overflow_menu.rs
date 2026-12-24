use egui::{Align2, Color32, CornerRadius, Margin, Sense, Stroke, Ui, Vec2};

#[derive(Debug, Default)]
pub struct OverflowMenuActions {
    pub open_now_playing_layout: bool,
    pub open_vinyl_appearance: bool,
    pub open_peq: bool,
    pub toggle_video_mode: bool,
    pub like: bool,
    pub dislike: bool,
    pub share: bool,
    pub add_to_playlist: bool,
    pub start_radio: bool,
    pub play_next: bool,
    pub add_to_queue: bool,
    pub download: bool,
    pub open_song_info: bool,
    pub sleep_timer: bool,
    pub lyrics_offset: bool,
    pub copy_log: bool,
}

/// 1:1 desktop port of the Android frosted-glass right-side `...` context menu (Source 3).
/// When `anchor` holds the More Options button's screen position, the dialog
/// opens right next to it; otherwise it falls back to the right edge.
pub fn show_overflow_menu(ctx: &egui::Context, open: &mut bool, anchor: Option<egui::Pos2>, downloads_enabled: bool) -> OverflowMenuActions {
    let mut actions = OverflowMenuActions::default();
    if !*open {
        return actions;
    }

    let mut window = egui::Window::new("Track Options")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .max_size(Vec2::new(288.0, (ctx.screen_rect().height() - 28.0).clamp(360.0, 660.0)));
    window = if let Some(a) = anchor {
        let screen = ctx.screen_rect();
        let pos = egui::pos2(
            (a.x + 8.0).min(screen.right() - 296.0).max(screen.left() + 8.0),
            (a.y - 40.0).clamp(screen.top() + 8.0, (screen.bottom() - 568.0).max(screen.top() + 8.0)),
        );
        window.fixed_pos(pos).pivot(Align2::LEFT_TOP)
    } else {
        window.anchor(Align2::RIGHT_CENTER, Vec2::new(-18.0, 0.0))
    };
    window
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            crate::ui::glass_shell::show_modal_glass_body(ui, 22, Margin::symmetric(14, 14), |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if menu_row(ui, "Now Playing layout") {
                    actions.open_now_playing_layout = true;
                    *open = false;
                }
                if menu_row(ui, "Vinyl appearance (16 styles)") {
                    actions.open_vinyl_appearance = true;
                    *open = false;
                }
                if menu_row(ui, "Parametric EQ (Peace GUI)") {
                    actions.open_peq = true;
                    *open = false;
                }
                if menu_row(ui, "Video mode") {
                    actions.toggle_video_mode = true;
                    *open = false;
                }

                ui.separator();

                // 3-column quick bar: Like | Dislike | Share (matches Source 3!)
                ui.columns(3, |cols| {
                    if quick_col_btn(&mut cols[0], "Like") {
                        actions.like = true;
                        *open = false;
                    }
                    if quick_col_btn(&mut cols[1], "Dislike") {
                        actions.dislike = true;
                        *open = false;
                    }
                    if quick_col_btn(&mut cols[2], "Share") {
                        actions.share = true;
                        *open = false;
                    }
                });

                ui.separator();

                let rows: &[(&str, fn(&mut OverflowMenuActions))] = &[
                    ("Add to playlist", |a| a.add_to_playlist = true),
                    ("Start radio", |a| a.start_radio = true),
                    ("Play next", |a| a.play_next = true),
                    ("Add to queue", |a| a.add_to_queue = true),
                    ("Download", |a| a.download = true),
                    ("Song Info / Audio Pipeline", |a| a.open_song_info = true),
                    ("Sleep timer", |a| a.sleep_timer = true),
                    ("Lyrics settings", |a| a.lyrics_offset = true),
                    ("Copy log", |a| a.copy_log = true),
                ];

                for &(label, cb) in rows {
                    if label == "Download" && !downloads_enabled {
                        let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
                        let w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::hover());
                        ui.painter().text(
                            egui::Pos2::new(rect.left() + 12.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            "Download (Add-on required)",
                            egui::FontId::proportional(14.0),
                            theme_t.text_muted,
                        );
                        resp.on_hover_text("Download disabled by default — load a download-capable add-on in Add-ons");
                    } else if menu_row(ui, label) {
                        cb(&mut actions);
                        *open = false;
                    }
                }
            });

            ui.add_space(6.0);
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 30.0),
                    egui::Button::new("Close").corner_radius(CornerRadius::same(12)),
                )
                .clicked()
            {
                *open = false;
            }
            });
        });

    actions
}

fn menu_row(ui: &mut Ui, label: &str) -> bool {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), theme_t.control_hover);
    }
    ui.painter().text(
        egui::Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        theme_t.text_primary,
    );
    resp.clicked()
}

fn quick_col_btn(ui: &mut Ui, label: &str) -> bool {
    let theme_t = crate::ui::theme::theme_tokens(ui.ctx());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), theme_t.control_hover);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        theme_t.text_primary,
    );
    resp.clicked()
}
