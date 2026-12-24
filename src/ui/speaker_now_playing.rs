use eframe::glow;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Ui, Vec2};
use crate::audio::telemetry::PipelineSnapshot;
use crate::ui::badges::HiResBadges;
use crate::ui::glass_shell::truncate_to_width;
use crate::ui::icons::{draw_icon, IconKind};
use crate::ui::now_playing_layout::compute_now_playing_metrics_with_style;
use crate::ui::speaker_renderer::SpeakerEngine;
use crate::ui::theme::AdaptivePalette;
use crate::ui::vinyl_now_playing::{NowPlayingActions, TrackDisplayMeta};

pub fn show_speaker_now_playing(
    ui: &mut Ui,
    speaker: &SpeakerEngine,
    palette: &AdaptivePalette,
    meta: &TrackDisplayMeta<'_>,
    snap: &PipelineSnapshot,
    album_gl_tex: Option<glow::Texture>,
    badges: &HiResBadges,
) -> NowPlayingActions {
    let mut actions = NowPlayingActions::default();
    let canvas = ui.available_rect_before_wrap();
    let m = compute_now_playing_metrics_with_style(canvas, true, speaker.photorealistic);
    let s = m.s;
    let cw = canvas.width().max(320.0);
    let ch = canvas.height().max(360.0);
    let pad_x = 22.0 * s;
    let top_pad = 10.0 * s;
    let bot_pad = 12.0 * s;
    let hero_gap = 22.0 * s;
    let lower_h = 244.0 * s;
    let btn_diam = 46.0 * s;
    let btn_gap = 10.0 * s;
    let min_side_gap = (48.0 * s).clamp(36.0, 92.0);
    let rail_gap = min_side_gap;
    let total_rail_h = 8.0 * btn_diam + 7.0 * btn_gap;
    let hero_avail_h = (ch - top_pad - bot_pad - lower_h - hero_gap).max(140.0);
    let cx = canvas.center().x;

    let album_cols = [palette.vinyl_primary, palette.vinyl_secondary, palette.vinyl_highlight];

    // Strictly cap speaker diameter <= hero_avail_h so neither single nor dual woofers
    // (nor their drop shadow) ever interfere with the title card below.
    let (centers, spk_r, hero_top, hero_right) = if !speaker.dual_output {
        let max_w = (cw - pad_x * 2.0 - rail_gap - btn_diam).max(150.0);
        let d = (hero_avail_h * 0.94).min(max_w).max(130.0);
        let right_reach = d * 0.5 + rail_gap + btn_diam;
        let overflow = ((cx + right_reach) - (canvas.right() - pad_x)).max(0.0);
        let spk_cx = (cx - overflow).max(canvas.left() + pad_x + d * 0.5);
        let ensemble_h = d + hero_gap + lower_h;
        let ht = (canvas.top() + top_pad).max(canvas.center().y - ensemble_h * 0.5);
        (vec![spk_cx], d * 0.5, ht, spk_cx + d * 0.5)
    } else {
        let max_pair_w = (cw - pad_x * 2.0 - rail_gap - btn_diam).max(220.0);
        let d = (hero_avail_h * 0.88).min(max_pair_w / 2.12).max(120.0);
        let pair_gap = d * 0.12;
        let pair_half_w = d + pair_gap * 0.5;
        let right_reach = pair_half_w + rail_gap + btn_diam;
        let overflow = ((cx + right_reach) - (canvas.right() - pad_x)).max(0.0);
        let spk_cx = (cx - overflow).max(canvas.left() + pad_x + pair_half_w);
        let ensemble_h = d + hero_gap + lower_h;
        let ht = (canvas.top() + top_pad).max(canvas.center().y - ensemble_h * 0.5);
        let off = d * 0.5 + pair_gap * 0.5;
        let c_right = spk_cx + off;
        (vec![spk_cx - off, c_right], d * 0.5, ht, c_right + d * 0.5)
    };
    let spk_cy = hero_top + spk_r;
    let meta_top = (hero_top + spk_r * 2.0 + hero_gap).min(canvas.bottom() - bot_pad - lower_h);

    let painter = ui.painter().clone();
    let mut spk_ui = ui.new_child(egui::UiBuilder::new().max_rect(canvas).layout(egui::Layout::top_down(egui::Align::LEFT)));

    for (idx_c, &scx) in centers.iter().enumerate() {
        let sc = Pos2::new(scx, spk_cy);
        let rect = Rect::from_center_size(sc, Vec2::splat(spk_r * 2.0));
        SpeakerEngine::paint_feathered_drop_shadow(&painter, sc, spk_r);
        speaker.paint_speaker_in_rect(&mut spk_ui, rect, None, None, album_cols, album_gl_tex, None, None, true);

        let seek_resp = ui.interact(rect, ui.id().with(("speaker_arc_seek", idx_c)), Sense::click_and_drag());
        let arc_r = spk_r * 0.8857;
        if seek_resp.clicked() || seek_resp.dragged() {
            if let Some(pos) = seek_resp.interact_pointer_pos() {
                let v = pos - sc;
                if (v.length() - arc_r).abs() <= (spk_r * 0.10).max(14.0) {
                    let mut deg = v.angle().to_degrees();
                    if deg < 90.0 { deg += 360.0; }
                    actions.seek_changed = Some(((deg - 130.0) / 280.0).clamp(0.0, 1.0));
                }
            }
        }
        SpeakerEngine::paint_surround_progress_arc(&painter, sc, spk_r, meta.progress_01, palette.accent);

        if ui.interact(Rect::from_center_size(sc, Vec2::splat(spk_r * 0.62)), ui.id().with(("speaker_cap_tap", idx_c)), Sense::click()).clicked() {
            actions.open_vinyl_appearance = true;
        }
    }

    let rail_x = (hero_right + rail_gap + btn_diam * 0.5).min(canvas.right() - pad_x - btn_diam * 0.5);
    let rail_top = (spk_cy - total_rail_h * 0.5).min(meta_top - total_rail_h - 6.0 * s).max(canvas.top() + top_pad);
    let rail_buttons = [
        (IconKind::LayoutSwitch, "Switch Layout"), (IconKind::MoreDots, "More Options"),
        (if meta.is_liked { IconKind::HeartFilled } else { IconKind::HeartOutline }, "Favorite"),
        (IconKind::PrevTrack, "Previous Track"), (if meta.is_playing { IconKind::Pause } else { IconKind::Play }, "Play / Pause"),
        (IconKind::NextTrack, "Next Track"), (IconKind::SlidersEq, "Parametric EQ"), (IconKind::ShareArrow, "Share"),
    ];
    for (idx, (icon, tooltip)) in rail_buttons.iter().enumerate() {
        let cy = rail_top + idx as f32 * (btn_diam + btn_gap) + btn_diam * 0.5;
        let btn_rect = Rect::from_center_size(Pos2::new(rail_x, cy), Vec2::splat(btn_diam));
        let resp = ui.interact(btn_rect, ui.id().with(("spk_rail", idx)), Sense::click()).on_hover_text(*tooltip);
        let active = (idx == 2 && meta.is_liked) || (idx == 6 && snap.peq_active);
        crate::ui::glass_shell::paint_glass_circle(&painter, btn_rect.center(), btn_diam * 0.5, active, resp.hovered(), palette.accent);
        draw_icon(&painter, *icon, btn_rect.center(), 12.5 * s, palette.accent);
        if resp.clicked() {
            match idx {
                0 => {}
                1 => { actions.open_overflow_menu = true; actions.overflow_anchor = Some(btn_rect.right_top()); }
                2 => actions.toggle_like = true,
                3 => actions.prev_track = true,
                4 => actions.toggle_play = true,
                5 => actions.next_track = true,
                6 => actions.open_peq = true,
                7 => actions.share_snippet = true,
                _ => {}
            }
        }
        if idx == 0 {
            if let Some(lay) = crate::ui::layout_menu(ui, ui.id().with("spk_layout_popup"), &resp, crate::ui::PlayerLayout::Speaker, palette.button_fill, palette.accent) {
                actions.set_layout = Some(lay);
            }
        }
    }

    let content_w = (cw - pad_x * 2.0).clamp(260.0, 780.0 * s);
    let content_left = cx - content_w * 0.5;
    painter.text(Pos2::new(content_left, meta_top), Align2::LEFT_TOP, truncate_to_width(&painter, meta.title, FontId::proportional(24.0 * s), content_w), FontId::proportional(24.0 * s), palette.accent);
    painter.text(Pos2::new(content_left, meta_top + 30.0 * s), Align2::LEFT_TOP, truncate_to_width(&painter, meta.artist, FontId::proportional(15.0 * s), content_w), FontId::proportional(15.0 * s), palette.accent_soft);
    painter.text(Pos2::new(content_left, meta_top + 50.0 * s), Align2::LEFT_TOP, truncate_to_width(&painter, meta.source_subtitle, FontId::proportional(12.0 * s), content_w), FontId::proportional(12.0 * s), palette.accent_soft.gamma_multiply(0.82));

    let lyric = format!("{} {}", meta.active_lyric_lead.trim(), meta.active_lyric_rest.trim());
    if !lyric.trim().is_empty() {
        let ly_rect = Rect::from_min_size(Pos2::new(content_left, meta_top + 74.0 * s), Vec2::new(content_w, 22.0 * s));
        if ui.interact(ly_rect, ui.id().with("spk_lyric_preview"), Sense::click()).on_hover_text("See Lyrics").clicked() {
            actions.toggle_lyrics_drawer = true;
        }
        painter.text(Pos2::new(content_left, meta_top + 74.0 * s), Align2::LEFT_TOP, truncate_to_width(&painter, &format!("{}  ›", lyric.trim()), FontId::proportional(13.5 * s), content_w), FontId::proportional(13.5 * s), Color32::from_white_alpha(230));
    }

    let tech_y = meta_top + 114.0 * s;
    let tech_str = format!("{} · {} / {}", snap.tech_strip_line(), meta.elapsed_str, meta.duration_str);
    let tech_galley = painter.layout_no_wrap(tech_str, FontId::proportional(11.5 * s), Color32::from_gray(205));
    let show_sticker = snap.is_dsd() || snap.is_hi_res();
    if show_sticker {
        let b_sz = 18.0 * s;
        let b_gap = 6.0 * s;
        let tot_w = b_sz + b_gap + tech_galley.size().x;
        let x0 = cx - tot_w * 0.5;
        let b_rect = Rect::from_min_size(Pos2::new(x0, tech_y - 2.0 * s), Vec2::splat(b_sz));
        if snap.is_dsd() {
            badges.put_dsd_at(ui, b_rect);
        } else {
            badges.put_audio_at(ui, b_rect);
        }
        painter.galley(Pos2::new(x0 + b_sz + b_gap, tech_y), tech_galley, Color32::from_gray(205));
    } else {
        painter.galley(Pos2::new(cx - tech_galley.size().x * 0.5, tech_y), tech_galley, Color32::from_gray(205));
    }

    let vol_y = meta_top + 144.0 * s;
    draw_icon(&painter, IconKind::SpeakerLow, Pos2::new(content_left + 8.0 * s, vol_y), 8.5 * s, palette.accent_soft);
    draw_icon(&painter, IconKind::SpeakerHigh, Pos2::new(content_left + content_w - 8.0 * s, vol_y), 9.5 * s, palette.accent_soft);
    let vol_rect = Rect::from_min_max(Pos2::new(content_left + 26.0 * s, vol_y - 8.0 * s), Pos2::new(content_left + content_w - 26.0 * s, vol_y + 8.0 * s));
    let vol_resp = ui.interact(vol_rect.expand(6.0 * s), ui.id().with("spk_vol_slider"), Sense::click_and_drag());
    if vol_resp.clicked() || vol_resp.dragged() {
        if let Some(pos) = vol_resp.interact_pointer_pos() {
            actions.volume_changed = Some(((pos.x - vol_rect.left()) / vol_rect.width().max(1.0)).clamp(0.0, 1.0));
        }
    }
    let bar_cr = CornerRadius::same((4.0 * s).round().clamp(3.0, 8.0) as u8);
    painter.rect_filled(Rect::from_min_max(Pos2::new(vol_rect.left(), vol_y - 4.0 * s), Pos2::new(vol_rect.right(), vol_y + 4.0 * s)), bar_cr, palette.button_fill);
    let fill_w = vol_rect.width() * meta.volume_01.clamp(0.0, 1.0);
    painter.rect_filled(Rect::from_min_max(Pos2::new(vol_rect.left(), vol_y - 4.0 * s), Pos2::new(vol_rect.left() + fill_w, vol_y + 4.0 * s)), bar_cr, palette.accent);

    let badge_y = meta_top + 172.0 * s;
    let (score, headline) = snap.fidelity_score();
    let hi_res = snap.is_hi_res();
    let score_text = if hi_res { format!("{score}/100 ({headline})") } else { format!("{} · {score}/100 ({headline})", snap.quality_tier_label()) };
    let t_col = if score >= 98 { Color32::from_rgb(92, 224, 148) } else { Color32::from_gray(175) };
    let galley = painter.layout_no_wrap(score_text, FontId::proportional(11.5 * s), t_col);
    let (logo_sz, gap_b) = (20.0 * s, 7.0 * s);
    let tot_bw = if hi_res { logo_sz + gap_b + galley.size().x } else { galley.size().x };
    let bx0 = cx - tot_bw * 0.5;
    if ui.interact(Rect::from_min_size(Pos2::new(bx0, badge_y - 10.0 * s), Vec2::new(tot_bw.max(1.0), 20.0 * s)), ui.id().with("spk_hires_badge"), Sense::click()).on_hover_text("Open Audio Pipeline").clicked() {
        actions.open_audio_pipeline = true;
    }
    if hi_res {
        let br = Rect::from_min_size(Pos2::new(bx0, badge_y - logo_sz * 0.5), Vec2::splat(logo_sz));
        if snap.is_dsd() { badges.put_dsd_at(ui, br); } else { badges.put_audio_at(ui, br); }
        painter.galley(Pos2::new(bx0 + logo_sz + gap_b, badge_y - galley.size().y * 0.5), galley, t_col);
    } else {
        painter.galley(Pos2::new(bx0, badge_y - galley.size().y * 0.5), galley, t_col);
    }

    let dock_y = meta_top + 199.0 * s;
    let center_icon = if snap.is_external_usb_dac { IconKind::Headphones } else { IconKind::Cast };
    let repeat_icon = IconKind::from_repeat_mode(meta.repeat_mode);
    let dock_span = content_w.min(560.0 * s);
    let dock_left = cx - dock_span * 0.5;
    let dock_items = [
        (dock_left + dock_span * 0.08, IconKind::LyricsBubble, "See Lyrics", false),
        (dock_left + dock_span * 0.29, IconKind::Shuffle, if meta.shuffle { "Shuffle: ON" } else { "Shuffle: OFF" }, meta.shuffle),
        (cx, center_icon, "Audio Output, External USB DAC & Listen Together", snap.is_external_usb_dac),
        (dock_left + dock_span * 0.71, repeat_icon, meta.repeat_mode.label(), meta.repeat_mode != crate::audio::player_controller::RepeatMode::Off),
        (dock_left + dock_span * 0.92, IconKind::QueueList, "Toggle Play Queue", false),
    ];
    for (idx, (dx, icon, tip, active)) in dock_items.iter().enumerate() {
        let r = Rect::from_center_size(Pos2::new(*dx, dock_y), Vec2::splat(36.0 * s));
        let resp = ui.interact(r, ui.id().with(("spk_dock_btn", idx)), Sense::click()).on_hover_text(*tip);
        let col = if resp.hovered() { Color32::WHITE } else if *active { palette.accent } else { palette.accent.gamma_multiply(0.70) };
        draw_icon(&painter, *icon, r.center(), 12.5 * s, col);
        if resp.clicked() {
            match idx {
                0 => actions.toggle_lyrics_drawer = true,
                1 => actions.toggle_shuffle = true,
                2 => actions.open_audio_output = true,
                3 => actions.cycle_repeat = true,
                4 => actions.toggle_queue_drawer = true,
                _ => {}
            }
        }
    }

    let dev_y = meta_top + 224.0 * s;
    let dev_rect = Rect::from_center_size(Pos2::new(cx, dev_y), Vec2::new(content_w, 18.0 * s));
    if ui.interact(dev_rect, ui.id().with("spk_dac_label"), Sense::click()).on_hover_text("Change Audio Output / External USB DAC").clicked() {
        actions.open_audio_output = true;
    }
    let lock_suffix = if snap.backend.is_exclusive() && !snap.exclusive_lock_held { "  (DAC Released for OS Audio)" } else if meta.listen_together_active { "  ·  Listen Together Live" } else { "" };
    painter.text(dev_rect.center(), Align2::CENTER_CENTER, truncate_to_width(&painter, &format!("{}{lock_suffix}", snap.device_name), FontId::proportional(12.0 * s), content_w), FontId::proportional(12.0 * s), palette.accent_soft);

    actions
}
