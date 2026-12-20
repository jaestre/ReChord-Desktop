use rechord_pc::storage::persistence::AppConfig;

#[test]
fn desktop_only_features_default_to_android_parity_and_roundtrip_cleanly() {
    let def = AppConfig::default();
    assert!(!def.photorealistic_playback, "Photorealistic playback must default OFF");
    assert!(!def.unfolding_vinyl_sleeves, "Unfolding vinyl sleeves must default OFF (Android clean square art)");
    assert!(!def.desktop_star_rating_bar, "Inline 5-star row must default OFF");

    // Legacy config.json without new Desktop-only fields upgrades cleanly without cold reset
    let mut val = serde_json::to_value(&def).unwrap();
    let map = val.as_object_mut().unwrap();
    map.remove("unfolding_vinyl_sleeves");
    map.remove("desktop_star_rating_bar");
    let upgraded: AppConfig = serde_json::from_value(val).unwrap();
    assert!(!upgraded.unfolding_vinyl_sleeves);
    assert!(!upgraded.desktop_star_rating_bar);
}

#[test]
fn glass_renderer_never_allocates_fbos_outside_framebuffer_guard() {
    let src = include_str!("../src/ui/glass_renderer.rs");
    // 1. create_fbo_target must restore prev_draw & prev_read so FBO 0 is never clobbered
    let create_start = src.find("unsafe fn create_fbo_target(").expect("create_fbo_target");
    let create_end = src[create_start..].find("unsafe fn destroy_fbo_target(").unwrap() + create_start;
    let create_body = &src[create_start..create_end];
    assert!(
        create_body.contains("gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);"),
        "create_fbo_target must restore DRAW_FRAMEBUFFER_BINDING to prevent black screen"
    );

    // 2. draw_backdrop_cached, run_tier0_blur_if_dirty, and run_tier1_capture_and_blur must
    //    capture FboPassGuard BEFORE calling ensure_tier0_fbos / ensure_tier1_fbos!
    for (fn_sig, ensure_call) in [
        ("fn draw_backdrop_cached(", "self.ensure_tier0_fbos("),
        ("fn run_tier0_blur_if_dirty(", "self.ensure_tier0_fbos("),
        ("fn run_tier1_capture_and_blur(", "self.ensure_tier1_fbos("),
    ] {
        let start = src.find(fn_sig).expect(fn_sig);
        let slice = &src[start..start + 650];
        let guard_pos = slice.find("FboPassGuard::capture(").expect("FboPassGuard::capture");
        let ensure_pos = slice.find(ensure_call).expect(ensure_call);
        assert!(
            guard_pos < ensure_pos,
            "{fn_sig} must capture FboPassGuard BEFORE {ensure_call} so window backbuffer (FBO 0) is never overwritten!"
        );
    }
}
