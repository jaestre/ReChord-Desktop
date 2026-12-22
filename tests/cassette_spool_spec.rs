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


#[test]
fn cassette_tape_tangent_solver_conforms_to_all_three_rollers_across_progress() {
    use rechord_pc::ui::vinyl_renderer::{
        cassette_shader_tape_radius, compute_cassette_tape_path, solve_circle_tangent,
    };

    let supply_c = (-0.82_f32, 0.72_f32);
    let takeup_c = (0.82_f32, -0.72_f32);
    let r1 = (-1.56_f32, -0.26_f32);
    let r2 = (-0.86_f32, -0.54_f32);
    let r3 = (-0.44_f32, -1.48_f32);
    let tr = 0.120_f32;

    for step in 0..=10 {
        let p = step as f32 / 10.0;
        let (lw, rw) = cassette_spool_radii(p);
        let norm = |w: f32| {
            ((w - CASSETTE_TAPE_MIN_R) / (CASSETTE_TAPE_MAX_R - CASSETTE_TAPE_MIN_R)).clamp(0.0, 1.0)
        };
        let sup_r = cassette_shader_tape_radius(norm(lw));
        let tak_r = cassette_shader_tape_radius(norm(rw));

        let (pts, p_r2_out, p_r3_in) =
            compute_cassette_tape_path(supply_c, sup_r, r1, r2, r3, tr, takeup_c, tak_r);
        assert!(pts.len() >= 40, "tangent path must include smooth wrap arcs");

        // Verify exact orthogonality (|t . n| < 1e-4) on all 4 straight tangent spans
        for (c1, ra, s1, c2, rb, s2) in [
            (supply_c, sup_r, 1.0, r1, tr, 1.0),
            (r1, tr, 1.0, r2, tr, -1.0),
            (r2, tr, -1.0, r3, tr, 1.0),
            (r3, tr, 1.0, takeup_c, tak_r, 1.0),
        ] {
            let (_a1, _a2, p1, p2) = solve_circle_tangent(c1, ra, s1, c2, rb, s2);
            let tx = p2.0 - p1.0;
            let ty = p2.1 - p1.1;
            let tl = tx.hypot(ty);
            let nx1 = (p1.0 - c1.0) / ra;
            let ny1 = (p1.1 - c1.1) / ra;
            let nx2 = (p2.0 - c2.0) / rb;
            let ny2 = (p2.1 - c2.1) / rb;
            assert!(((tx / tl) * nx1 + (ty / tl) * ny1).abs() < 1e-4);
            assert!(((tx / tl) * nx2 + (ty / tl) * ny2).abs() < 1e-4);
        }

        // Verify head anchor endpoints sit cleanly on R2 and R3 tangent circles
        assert!(((p_r2_out.0 - r2.0).hypot(p_r2_out.1 - r2.1) - tr).abs() < 1e-4);
        assert!(((p_r3_in.0 - r3.0).hypot(p_r3_in.1 - r3.1) - tr).abs() < 1e-4);
    }
}
