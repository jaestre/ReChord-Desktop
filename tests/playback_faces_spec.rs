use egui::{Pos2, Rect, Vec2};
use rechord_pc::storage::persistence::AppConfig;
use rechord_pc::ui::now_playing_layout::compute_now_playing_metrics_with_style;
use rechord_pc::ui::vinyl_renderer::{
    cassette_shader_tape_radius, cassette_spool_radii, CASSETTE_TAPE_MAX_R, CASSETTE_TAPE_MIN_R,
};

#[test]
fn photorealistic_playback_defaults_off_and_legacy_configs_upgrade_to_stylized_defaults() {
    let def = AppConfig::default();
    assert!(
        !def.photorealistic_playback,
        "Default build must use unified mobile-style simplified tonearm & OpenGL cassette reels"
    );
    assert!(
        !def.cassette_full_art,
        "Cassette face defaults to Visible Spools (partial art with black tape), toggleable to Full Art"
    );

    // Simulate an existing user config.json without the new fields -> serde(default) keeps both false
    let mut legacy_val = serde_json::to_value(&def).expect("serialize default");
    let obj = legacy_val.as_object_mut().unwrap();
    obj.remove("photorealistic_playback");
    obj.remove("cassette_full_art");
    let upgraded: AppConfig = serde_json::from_value(legacy_val).expect("deserialize legacy");
    assert!(!upgraded.photorealistic_playback);
    assert!(!upgraded.cassette_full_art);

    // Round-trip persistence when user opts into Photorealistic playback or Full Mode Art
    let mut custom = AppConfig::default();
    custom.photorealistic_playback = true;
    custom.cassette_full_art = true;
    let raw = serde_json::to_string(&custom).unwrap();
    let loaded: AppConfig = serde_json::from_str(&raw).unwrap();
    assert!(loaded.photorealistic_playback);
    assert!(loaded.cassette_full_art);
}

#[test]
fn stylized_opengl_cassette_shader_black_tape_radii_and_centered_layout() {
    let (l0, r0) = cassette_spool_radii(0.0);
    let (lm, rm) = cassette_spool_radii(0.5);
    let (l1, r1) = cassette_spool_radii(1.0);
    let norm = |w: f32| ((w - CASSETTE_TAPE_MIN_R) / (CASSETTE_TAPE_MAX_R - CASSETTE_TAPE_MIN_R)).clamp(0.0, 1.0);

    let sl0 = cassette_shader_tape_radius(norm(l0));
    let sr0 = cassette_shader_tape_radius(norm(r0));
    let slm = cassette_shader_tape_radius(norm(lm));
    let srm = cassette_shader_tape_radius(norm(rm));
    let sl1 = cassette_shader_tape_radius(norm(l1));
    let sr1 = cassette_shader_tape_radius(norm(r1));

    assert!((sl0 - 0.908).abs() < 1e-4 && (sr0 - 0.472).abs() < 1e-4);
    assert!((slm - srm).abs() < 1e-4 && slm > 0.70);
    assert!((sl1 - 0.472).abs() < 1e-4 && (sr1 - 0.908).abs() < 1e-4);

    // Even at minimum 1024x720 Classic width (714x633 canvas), the stylized diagonal cassette
    // stays dead-center beneath the Search bar with clean rail clearance!
    for (w, h) in [(714.0, 633.0), (1610.0, 993.0), (3530.0, 2073.0)] {
        let canvas = Rect::from_min_size(Pos2::new(0.0, 41.0), Vec2::new(w, h));
        let m = compute_now_playing_metrics_with_style(canvas, true, false);
        assert!(
            (m.cassette_visual_center_x - canvas.center().x).abs() < 0.05,
            "Stylized cassette must sit dead-center under Search bar at {w}x{h}"
        );
        let rail_left = m.cassette_rail_x - m.btn_diam * 0.5;
        assert!(rail_left - m.cassette_visual_rect.right() >= 12.0);
    }
}
