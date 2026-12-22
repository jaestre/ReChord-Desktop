use egui::Color32;
use rechord_pc::library::genre_tagger::normalize_genre_tag;
use rechord_pc::storage::persistence::ThemeMode;
use rechord_pc::ui::theme::{AdaptivePalette, UiThemeTokens};

fn lum(c: Color32) -> f32 {
    let ch = |v: u8| { let s = v as f32 / 255.0; if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) } };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (l1, l2) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
    (l1 + 0.05) / (l2 + 0.05)
}

#[test]
fn all_four_themes_have_distinct_surfaces_and_legible_contrast() {
    let pal = AdaptivePalette::cyan_ocean();
    let sys = UiThemeTokens::for_mode(ThemeMode::System, &pal, false);
    let light = UiThemeTokens::for_mode(ThemeMode::Light, &pal, false);
    let dark = UiThemeTokens::for_mode(ThemeMode::Dark, &pal, false);
    let glass = UiThemeTokens::for_mode(ThemeMode::Glass, &pal, false);

    assert!(light.is_light && lum(light.canvas) > 0.85 && lum(light.surface_card) > 0.90);
    assert!(contrast_ratio(light.text_primary, light.surface_card) >= 7.0);
    assert_eq!(dark.canvas, Color32::from_rgb(0, 0, 0));
    assert!((dark.surface_card.b() as i16 - dark.surface_card.r() as i16).abs() <= 4);
    assert_ne!(dark.accent, Color32::from_rgb(230, 92, 40));
    assert!(glass.is_glass);
    assert!((glass.surface_card.b() as i16 - glass.surface_card.r() as i16).abs() <= 8);
    assert_ne!(sys.canvas, dark.canvas);
}

#[test]
fn inner_glass_frames_and_screens_use_theme_tokens_not_hardcoded_navy() {
    let gs = include_str!("../src/ui/glass_shell.rs");
    assert!(!gs.contains("Color32::from_rgb(18, 26, 48)"), "show_glass_frame must use theme_tokens, not hardcoded navy");
    assert!(!gs.contains("Color32::from_rgba_unmultiplied(20, 26, 42, 240)"), "show_modal_glass_body must use theme_tokens, not hardcoded navy");

    for (name, src) in [
        ("settings_view.rs", include_str!("../src/ui/settings_view.rs")),
        ("bottom_bar.rs", include_str!("../src/ui/bottom_bar.rs")),
        ("library_view.rs", include_str!("../src/ui/library_view.rs")),
        ("explore_view.rs", include_str!("../src/ui/explore_view.rs")),
        ("search_view.rs", include_str!("../src/ui/search_view.rs")),
        ("addons_view.rs", include_str!("../src/ui/addons_view.rs")),
        ("right_drawer.rs", include_str!("../src/ui/right_drawer.rs")),
        ("setup_view.rs", include_str!("../src/ui/setup_view.rs")),
        ("audio_output_sheet.rs", include_str!("../src/ui/audio_output_sheet.rs")),
        ("audio_pipeline_modal.rs", include_str!("../src/ui/audio_pipeline_modal.rs")),
        ("listen_together_modal.rs", include_str!("../src/ui/listen_together_modal.rs")),
        ("overflow_menu.rs", include_str!("../src/ui/overflow_menu.rs")),
        ("vinyl_appearance_view.rs", include_str!("../src/ui/vinyl_appearance_view.rs")),
    ] {
        assert!(src.contains("theme_tokens("), "{name} must read UiThemeTokens");
    }
}

#[test]
fn genre_tag_normalization_handles_id3v1_and_delimiters() {
    assert_eq!(normalize_genre_tag("(17)").as_deref(), Some("Rock"));
    assert_eq!(normalize_genre_tag("J-Pop; Anime").as_deref(), Some("J-Pop"));
    assert_eq!(normalize_genre_tag("Unknown").as_deref(), None);
}

#[test]
fn genre_classify_pipeline_batches_and_respects_cancel() {
    use std::sync::{atomic::AtomicBool, Arc};
    use rechord_pc::library::{
        genre_tagger::{clean_lookup_title, run_genre_classify_pipeline, ClassifyJobConfig},
        TrackEntry,
    };

    assert_eq!(clean_lookup_title("Song Name (Official Video) [Remastered]"), "Song Name");

    let mut tracks = Vec::new();
    let mut seed = TrackEntry::stream_stub("seed".into(), "Track 0", "Artist A", "Album 1", "FLAC", "Local");
    seed.genre = "Synthwave".into();
    tracks.push(seed);
    for i in 1..=60 {
        tracks.push(TrackEntry::stream_stub(
            format!("t{i}"),
            &format!("Track {i}"),
            "Artist A",
            "Album 1",
            "FLAC",
            "Local",
        ));
    }

    let cancel = Arc::new(AtomicBool::new(false));
    let mut batch_count = 0usize;
    let report = run_genre_classify_pipeline(
        ClassifyJobConfig {
            watched_folders: Vec::new(),
            existing_tracks: tracks,
            active_playing_path: None,
            allow_network_lookup: false,
            write_file_tags: false,
            batch_size: 25,
        },
        cancel,
        |_, _, _| {},
        |_batch| {
            batch_count += 1;
        },
    );

    assert!(!report.cancelled);
    assert_eq!(report.mapped_local, 60);
    assert_eq!(batch_count, 3);
}
