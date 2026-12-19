use rechord_pc::ui::vinyl_renderer::{
    apply_left_spool_drag_rewind, cassette_spool_radii, wrap_angle_delta, VinylEngine,
    CASSETTE_HUB_R, CASSETTE_TAPE_MAX_R, CASSETTE_TAPE_MIN_R,
};

#[test]
fn cassette_spools_transfer_full_left_to_full_right_with_conserved_area() {
    let (l0, r0) = cassette_spool_radii(0.0);
    let (lm, rm) = cassette_spool_radii(0.5);
    let (l1, r1) = cassette_spool_radii(1.0);
    assert!((l0 - CASSETTE_TAPE_MAX_R).abs() < 1e-5 && (r0 - CASSETTE_TAPE_MIN_R).abs() < 1e-5);
    assert!((lm - rm).abs() < 1e-5);
    assert!((l1 - CASSETTE_TAPE_MIN_R).abs() < 1e-5 && (r1 - CASSETTE_TAPE_MAX_R).abs() < 1e-5);

    let area0 = (l0 * l0 - CASSETTE_HUB_R * CASSETTE_HUB_R)
        + (r0 * r0 - CASSETTE_HUB_R * CASSETTE_HUB_R);
    for step in 0..=100 {
        let (rl, rr) = cassette_spool_radii(step as f32 / 100.0);
        let area = (rl * rl - CASSETTE_HUB_R * CASSETTE_HUB_R)
            + (rr * rr - CASSETTE_HUB_R * CASSETTE_HUB_R);
        assert!((area - area0).abs() < 1e-5);
    }
}

#[test]
fn left_spool_ccw_drag_rewinds_smoothly_across_pi_seam() {
    assert!(wrap_angle_delta(-3.10, 3.10) < 0.0);
    let mut p = 0.75_f32;
    for k in 0..72 {
        let a0 = -(k as f32) * std::f32::consts::TAU / 72.0;
        let a1 = -((k + 1) as f32) * std::f32::consts::TAU / 72.0;
        p = apply_left_spool_drag_rewind(p, a0, a1).0;
    }
    assert!((p - 0.50).abs() < 1e-4, "1 full CCW turn must rewind 25%: got {p}");
}

#[test]
fn tonearm_parks_off_disc_and_drops_on_outer_lead_in_groove_at_start() {
    let (px, py) = VinylEngine::stylus_disc_coords_normalized(VinylEngine::TONEARM_PARK_DEG);
    let park_r = px.hypot(py);
    // User-tuned rest angle (83°): the stylus sits at ~1.148R, still outside
    // the disc, on its right side.
    assert!(park_r > 1.0 && px > 0.9, "Parked stylus must clear disc to the right: r={park_r}");

    let (ox, oy) = VinylEngine::stylus_disc_coords_normalized(VinylEngine::TONEARM_OUTER_DEG);
    let outer_r = ox.hypot(oy);
    assert!((outer_r - 0.989).abs() < 0.01, "0:00 stylus must land on the outer lead-in groove: r={outer_r}");

    let (ix, iy) = VinylEngine::stylus_disc_coords_normalized(VinylEngine::TONEARM_INNER_DEG);
    let inner_r = ix.hypot(iy);
    assert!((inner_r - 0.425).abs() < 0.01, "100% stylus must land at 0.425R run-out: r={inner_r}");
}
