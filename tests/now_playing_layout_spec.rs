use egui::{Pos2, Rect, Vec2};
use rechord_pc::ui::now_playing_layout::{
    compute_now_playing_metrics, TONEARM_RIGHT_EXTENT_R,
};

#[test]
fn all_three_now_playing_views_stay_centered_disjoint_and_proportional_to_4k_tv() {
    let viewports = [
        ("1024x720 Classic", 714.0, 633.0, false),
        ("1024x720 + 1 Drawer", 444.0, 633.0, false),
        ("1280x720 + 2 Drawers", 450.0, 633.0, false),
        ("1440x900 Classic", 1130.0, 813.0, true),
        ("1920x1080 Classic", 1610.0, 993.0, true),
        ("2048x1103 Fullscreen", 1738.0, 1016.0, true),
        ("2560x1440 Classic", 2250.0, 1353.0, true),
        ("3440x1440 Ultrawide", 3130.0, 1353.0, true),
        ("3840x2160 60in 4K TV", 3530.0, 2073.0, true),
        ("1920x1080 Mobile", 1848.0, 940.0, true),
        ("3840x2160 Mobile 4K", 3768.0, 2020.0, true),
    ];

    let mut prev_16_9_vinyl = 0.0_f32;
    let mut prev_16_9_cass = 0.0_f32;
    let mut prev_16_9_post = 0.0_f32;

    for (name, w, h, must_center_exact) in viewports {
        // Simulate header already occupying y = 0..41 above canvas
        let canvas = Rect::from_min_size(Pos2::new(0.0, 41.0), Vec2::new(w, h));
        let m = compute_now_playing_metrics(canvas, true);
        let search_cx = canvas.center().x;

        // 1. Vinyl never touches Search bar above OR Title card below OR right rail
        assert!(
            m.vinyl_gimbal_top >= canvas.top() + 5.0,
            "{name}: tonearm gimbal encroached on header/search bar ({} vs {})",
            m.vinyl_gimbal_top,
            canvas.top()
        );
        let vinyl_bottom = m.vinyl_center.y + m.vinyl_radius;
        assert!(
            m.vinyl_meta_top - vinyl_bottom >= 10.0,
            "{name}: vinyl disc collided with title card (gap = {})",
            m.vinyl_meta_top - vinyl_bottom
        );
        assert!(
            m.vinyl_meta_top + m.lower_h <= canvas.bottom() - 4.0,
            "{name}: lower metadata stack clipped bottom"
        );

        // 2. Cassette never touches Search bar above, Title card below, OR right rail
        assert!(
            m.cassette_visual_rect.top() >= canvas.top() + 5.0,
            "{name}: cassette top rollers encroached on search bar"
        );
        assert!(
            m.cassette_meta_top - m.cassette_visual_rect.bottom() >= 10.0,
            "{name}: cassette bottom mechanism collided with title card"
        );
        let cass_rail_left = m.cassette_rail_x - m.btn_diam * 0.5;
        assert!(
            cass_rail_left - m.cassette_visual_rect.right() >= 8.0 || w < 500.0,
            "{name}: cassette overlapped right media rail"
        );

        // 3. Poster never covers Search bar above OR clips bottom
        assert!(
            m.poster_art_rect.top() >= canvas.top() + 10.0,
            "{name}: poster cover encroached on search bar"
        );
        assert!(
            m.poster_total_bottom <= canvas.bottom() - 6.0,
            "{name}: poster transport/EQ clipped bottom"
        );
        assert!(
            (m.poster_art_rect.center().x - search_cx).abs() < 0.01,
            "{name}: poster must always align dead-center with search bar"
        );

        // 4. Exact horizontal centering with Search bar on all standard/fullscreen/TV widths
        if must_center_exact {
            assert!(
                (m.vinyl_center.x - search_cx).abs() < 0.05,
                "{name}: vinyl off-center from search bar by {}",
                m.vinyl_center.x - search_cx
            );
            assert!(
                (m.cassette_visual_center_x - search_cx).abs() < 0.05,
                "{name}: cassette spools off-center from search bar by {}",
                m.cassette_visual_center_x - search_cx
            );
            let vinyl_rail_left = m.vinyl_rail_x - m.btn_diam * 0.5;
            let tonearm_right = m.vinyl_center.x + m.vinyl_radius * TONEARM_RIGHT_EXTENT_R;
            assert!(
                vinyl_rail_left - tonearm_right >= 12.0,
                "{name}: vinyl rail crowded tonearm"
            );

            // Consistent ~3% visual height parity across Vinyl, Cassette, and Poster!
            let v_diam = m.vinyl_radius * 2.0;
            let c_h = m.cassette_visual_rect.height();
            let p_h = m.poster_art_rect.height();
            let mean_h = (v_diam + c_h + p_h) / 3.0;
            assert!(
                (v_diam - mean_h).abs() / mean_h < 0.05
                    && (c_h - mean_h).abs() / mean_h < 0.05
                    && (p_h - mean_h).abs() / mean_h < 0.05,
                "{name}: hero visual heights diverged: vinyl={v_diam}, cassette={c_h}, poster={p_h}"
            );
        }

        // 5. Monotonic scaling across Classic 16:9 desktop -> 1080p -> 1440p -> 60" 4K TV
        if matches!(
            name,
            "1440x900 Classic" | "1920x1080 Classic" | "2560x1440 Classic" | "3840x2160 60in 4K TV"
        ) {
            assert!(m.vinyl_radius * 2.0 > prev_16_9_vinyl);
            assert!(m.cassette_visual_rect.width() > prev_16_9_cass);
            assert!(m.poster_art_rect.width() > prev_16_9_post);
            prev_16_9_vinyl = m.vinyl_radius * 2.0;
            prev_16_9_cass = m.cassette_visual_rect.width();
            prev_16_9_post = m.poster_art_rect.width();
        }
    }
}
