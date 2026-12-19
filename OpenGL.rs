#[test]
fn cassette_spool_conservation_and_left_rewind_drag() {
    use rechord_pc::ui::vinyl_renderer::{
        apply_left_spool_drag_rewind, cassette_spool_radii, wrap_angle_delta,
        CASSETTE_HUB_R, CASSETTE_TAPE_MAX_R, CASSETTE_TAPE_MIN_R,
    };

    // 1. Start full-left -> midpoint equal -> end full-right
    let (l0, r0) = cassette_spool_radii(0.0);
    let (lm, rm) = cassette_spool_radii(0.5);
    let (l1, r1) = cassette_spool_radii(1.0);
    assert!((l0 - CASSETTE_TAPE_MAX_R).abs() < 1e-5 && (r0 - CASSETTE_TAPE_MIN_R).abs() < 1e-5);
    assert!((lm - rm).abs() < 1e-5);
    assert!((l1 - CASSETTE_TAPE_MIN_R).abs() < 1e-5 && (r1 - CASSETTE_TAPE_MAX_R).abs() < 1e-5);

    // 2. Constant cross-sectional tape area across the song
    let area0 = (l0 * l0 - CASSETTE_HUB_R * CASSETTE_HUB_R) + (r0 * r0 - CASSETTE_HUB_R * CASSETTE_HUB_R);
    for i in 0..=100 {
        let (rl, rr) = cassette_spool_radii(i as f32 / 100.0);
        let area = (rl * rl - CASSETTE_HUB_R * CASSETTE_HUB_R) + (rr * rr - CASSETTE_HUB_R * CASSETTE_HUB_R);
        assert!((area - area0).abs() < 1e-5);
    }

    // 3. Left-spool CCW drag crosses -PI/+PI cleanly and rewinds by 25% per turn
    assert!(wrap_angle_delta(-3.10, 3.10) < 0.0);
    let mut p = 0.80_f32;
    for k in 0..72 {
        let a0 = -(k as f32) * std::f32::consts::TAU / 72.0;
        let a1 = -((k + 1) as f32) * std::f32::consts::TAU / 72.0;
        p = apply_left_spool_drag_rewind(p, a0, a1).0;
    }
    assert!((p - 0.55).abs() < 1e-4, "expected 0.55 after 1 CCW turn, got {p}");
}