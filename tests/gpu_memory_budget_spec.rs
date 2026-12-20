use rechord_pc::ui::glass_renderer::{
    capped_fbo_dims, AMBIENT_DRIFT_INTERVAL_SECS, GLASS_TIER0_MAX_H, GLASS_TIER0_MAX_W,
    GLASS_TIER1_MAX_H, GLASS_TIER1_MAX_W,
};

#[test]
fn glass_fbo_vram_stays_under_2mb_even_on_4k_and_8k_displays() {
    for (sw, sh) in [
        (1024, 720),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (7680, 4320),
    ] {
        let (t0w, t0h) = capped_fbo_dims(sw, sh, GLASS_TIER0_MAX_W, GLASS_TIER0_MAX_H);
        let (t1w, t1h) = capped_fbo_dims(sw, sh, GLASS_TIER1_MAX_W, GLASS_TIER1_MAX_H);
        assert!(t0w <= GLASS_TIER0_MAX_W && t0h <= GLASS_TIER0_MAX_H);
        assert!(t1w <= GLASS_TIER1_MAX_W && t1h <= GLASS_TIER1_MAX_H);

        // Tier-0: raw + half + blur; Tier-1 (modals only): base + half
        let tier0_bytes = (t0w * t0h * 4) * 2 + ((t0w / 2).max(4) * (t0h / 2).max(4) * 4);
        let tier1_bytes = (t1w * t1h * 4) + ((t1w / 2).max(4) * (t1h / 2).max(4) * 4);
        let total_kb = (tier0_bytes + tier1_bytes) / 1024;
        assert!(
            total_kb <= 1600,
            "Total Glass FBO VRAM at {sw}x{sh} exceeded 1.6 MB budget: {total_kb} KB"
        );
    }
    assert!(AMBIENT_DRIFT_INTERVAL_SECS >= 0.15);
}

#[test]
fn zero_uncapped_request_repaint_or_per_card_glget_in_hot_paths() {
    let main_src = include_str!("../src/main.rs");
    assert!(
        !main_src.contains("ctx.request_repaint();"),
        "Uncapped ctx.request_repaint() is banned — use request_repaint_after() to cap GPU load"
    );

    let vinyl_src = include_str!("../src/ui/vinyl_renderer.rs");
    assert!(
        !vinyl_src.contains("get_parameter_i32"),
        "VinylGlShader::paint must not call synchronous glGetIntegerv per frame"
    );
    assert!(
        !vinyl_src.contains("loc(\"u_angle\")"),
        "VinylGlShader::paint must use cached uniform locations, not per-frame glGetUniformLocation"
    );

    let glass_src = include_str!("../src/ui/glass_renderer.rs");
    let paint_comp_idx = glass_src.find("fn paint_composite(").expect("paint_composite");
    // The renderer-wide `fn destroy(` sits above paint_composite; bound the
    // body with the next one after it.
    let destroy_idx = glass_src[paint_comp_idx..]
        .find("fn destroy(")
        .map(|i| paint_comp_idx + i)
        .unwrap_or(glass_src.len());
    let paint_comp_body = &glass_src[paint_comp_idx..destroy_idx];
    assert!(
        !paint_comp_body.contains("get_parameter_i32")
            && !paint_comp_body.contains("get_uniform_location"),
        "GlassRenderer::paint_composite must never call glGetIntegerv or glGetUniformLocation"
    );
}
