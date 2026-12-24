use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::thread;

use rechord_pc::addons::AddonRegistry;
use rechord_pc::audio::dac_detector::{
    classify_audio_device, extract_specific_model_name, DacChipFamily, DacHardwareProfile,
};
use rechord_pc::audio::peq::{BiquadCoeffs, FilterType, PeqBand, PeqConfig, PreampMode};
use rechord_pc::audio::player_controller::{
    compute_smart_shuffled_queue, PlayerController, RepeatMode, SMART_SHUFFLE_ASYNC_THRESHOLD,
    SMART_SHUFFLE_NON_REPEAT_WINDOW,
};
use rechord_pc::audio::telemetry::{OutputBackend, PeqDspMode, PipelineSnapshot};
use rechord_pc::integrations::discord_rpc::{is_valid_discord_client_id, sanitize_rpc_text};
use rechord_pc::integrations::listen_together::{
    normalize_room_code, ListenTogetherManager, DEFAULT_RELAY_URL,
};
use rechord_pc::integrations::spotify::extract_playlist_id;
use rechord_pc::integrations::streaming::{
    extract_edition_tags, is_edition_compatible, is_lossless_codec, is_lossy_codec,
    item_rank_full, interactive_filter_results, strict_filter_results_with_context, tidal_format_label,
    tidal_resolve_stream_with_policy, TidalResolved, TidalSearchItem,
};
use rechord_pc::integrations::youtube_music::{
    build_sapisidhash_header, sha1_hex, YtmSearchItem,
};
use rechord_pc::library::{
    clean_tag_string, MediaKind, MediaLibrary, SmartPlaylistKind, TrackEntry,
};
use rechord_pc::lyrics::{romanize_cjk_line, LyricsTimingCache};
use rechord_pc::storage::persistence::{save_config_to, AppConfig};
use rechord_pc::storage::secure_vault::{load_vault_from, save_vault_to, SecureSecrets};
use rechord_pc::ui::icons::IconKind;
use rechord_pc::ui::peq_panel::BUILTIN_PRESETS;
use rechord_pc::ui::vinyl_renderer::{
    VinylColorMode, VinylEngine, VinylFinish, PLATTER_RAD_PER_SEC, PLATTER_RPM,
};
use rechord_pc::video::{canonical_video_codec_name, is_video_extension, VideoMetadata};

fn make_test_track(id: &str, title: &str, artist: &str, album: &str, genre: &str, plays: u32, stars: u8, fav: bool, bits: Option<u8>, sr: u32) -> TrackEntry {
    TrackEntry {
        id: id.into(), title: title.into(), artist: artist.into(), album: album.into(), genre: genre.into(),
        year: Some("2026".into()), track_number: Some(1), duration_secs: 195.0,
        format: if bits.unwrap_or(0) >= 16 { "FLAC".into() } else { "MP3".into() },
        sample_rate: sr, bit_depth: bits, bitrate_kbps: if bits.unwrap_or(0) >= 24 { 4608 } else { 1411 },
        channels: 2, media_kind: MediaKind::Audio, video_width: 0, video_height: 0, video_fps: 0.0, video_is_hdr: false,
        file_path: Some(format!(r"C:\Music\{id}.flac")), stream_url: None, youtube_video_id: None,
        source_label: "Local Music".into(), favorite: fav, star_rating: stars, play_count: plays,
        last_played_epoch_secs: 0, added_epoch_secs: 1_790_000_000, cover_url: None,
    }
}

#[test]
fn zero_powershell_calls_in_source_tree() {
    fn visit(dir: &Path, v: &mut Vec<String>) {
        for entry in fs::read_dir(dir).expect("read src dir") {
            let path = entry.unwrap().path();
            if path.is_dir() { visit(&path, v); }
            else if path.extension().and_then(|e| e.to_str()) == Some("rs") && !path.ends_with("process_utils.rs") {
                let text = fs::read_to_string(&path).unwrap().to_ascii_lowercase();
                if text.contains("powershell") || text.contains("pwsh") { v.push(path.display().to_string()); }
            }
        }
    }
    let mut v = Vec::new();
    visit(Path::new("src"), &mut v);
    assert!(v.is_empty(), "FORBIDDEN PowerShell in: {:?}", v);
}

#[test]
fn goal1_eliminates_korean_vs_japanese_and_edition_ambiguity() {
    assert!(extract_edition_tags("ATTITUDE", "IVE EMPATHY").is_empty());
    assert!(extract_edition_tags("ATTITUDE - Japanese ver. -", "ALIVE").contains("japanese"));
    assert!(!is_edition_compatible("ATTITUDE", "IVE EMPATHY", "ATTITUDE - Japanese ver. -", "ALIVE"));
    let extra = || (String::new(), "IVE".to_string(), 1u32, 1u32, 1u32, 1u32, String::new(), String::new(), String::new());
    let (isrc, album_artist, track_number, track_total, disc_number, disc_total, release_date, copyright, share_url) = extra();
    let jp_item = TidalSearchItem { opaque_id: "tidal_jp_999".into(), title: "ATTITUDE - Japanese ver. -".into(), artist: "IVE".into(), album: "ATTITUDE - Japanese ver. -".into(), duration_secs: 196.0, artwork_url: Some("https://resources.tidal.com/images/test/1280x1280.jpg".into()), format: "flac".into(), audio_quality: "HI_RES_LOSSLESS".into(), explicit: false, isrc: isrc.clone(), album_artist: album_artist.clone(), track_number, track_total, disc_number, disc_total, release_date: release_date.clone(), copyright: copyright.clone(), share_url: share_url.clone() };
    let kr_item = TidalSearchItem { opaque_id: "tidal_kr_111".into(), title: "ATTITUDE".into(), artist: "IVE".into(), album: "IVE EMPATHY".into(), duration_secs: 196.0, artwork_url: Some("https://resources.tidal.com/images/test/1280x1280.jpg".into()), format: "flac".into(), audio_quality: "LOSSLESS".into(), explicit: false, isrc, album_artist, track_number, track_total, disc_number, disc_total, release_date, copyright, share_url };
    let filtered = strict_filter_results_with_context("ATTITUDE IVE", "ATTITUDE", "IVE EMPATHY", vec![jp_item.clone(), kr_item.clone()]);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].opaque_id, "tidal_kr_111");
    assert!(item_rank_full("ATTITUDE IVE", "ATTITUDE", "IVE EMPATHY", 196.0, &kr_item) > item_rank_full("ATTITUDE IVE", "ATTITUDE", "IVE EMPATHY", 196.0, &jp_item) + 150);
}

#[test]
fn interactive_search_keeps_edition_variants_below_exact_matches() {
    let mk = |id: &str, title: &str, artist: &str, album: &str| TidalSearchItem {
        opaque_id: id.into(), title: title.into(), artist: artist.into(), album: album.into(),
        duration_secs: 188.0, artwork_url: None, format: "flac".into(), audio_quality: "LOSSLESS".into(),
        explicit: false, isrc: String::new(), album_artist: artist.into(),
        track_number: 1, track_total: 1, disc_number: 1, disc_total: 1,
        release_date: String::new(), copyright: String::new(), share_url: String::new(),
    };
    let items = vec![
        mk("tidal_orig", "REBEL HEART", "IVE", "REBEL HEART"),
        mk("tidal_jp", "REBEL HEART -Japanese version-", "IVE", "LUCID DREAM"),
        mk("tidal_wrong", "Blue Heart", "IVE", "IVE SWITCH"),
        mk("tidal_cover", "REBEL HEART (Piano Cover)", "Piano Tribute", "Covers"),
    ];
    let interactive = interactive_filter_results("Rebel Heart IVE", items.clone());
    assert_eq!(interactive.first().map(|i| i.opaque_id.as_str()), Some("tidal_orig"));
    assert!(interactive.iter().any(|i| i.opaque_id == "tidal_jp"), "Japanese version must stay visible in interactive search");
    assert!(!interactive.iter().any(|i| i.opaque_id == "tidal_wrong"));
    assert!(!interactive.iter().any(|i| i.opaque_id == "tidal_cover"));
    // Automatic resolution stays zero-ambiguity.
    let strict = strict_filter_results_with_context("Rebel Heart IVE", "Rebel Heart IVE", "", items);
    assert_eq!(strict.len(), 1);
    assert_eq!(strict[0].opaque_id, "tidal_orig");
}

#[test]
fn goal2_enforces_16bit_lossless_minimum_and_rejects_lossy_m4a() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock addon");
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let handle = thread::spawn(move || {
        // Exactly the two quality attempts made by tidal_resolve_stream_with_policy.
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else { break };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"url":"https://cdn.example/low.m4a","format":"m4a","codec":"mp4a.40.2","sampleRate":44100,"bitDepth":16,"bitrate":320000,"audioQuality":"HIGH","manifest":"none"}"#;
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        }
    });
    let err = tidal_resolve_stream_with_policy(&base, "tidal_12345", true).expect_err("Must reject lossy AAC");
    assert!(err.contains("Rejected lossy"));
    let _ = handle.join();
}

#[test]
fn goal3_smart_playlists_affinity_genre_and_discovery() {
    let mut lib = MediaLibrary::default();
    lib.tracks.push(make_test_track("t1", "Love Dive", "IVE", "LOVE DIVE", "K-Pop", 25, 5, true, Some(24), 96_000));
    lib.tracks.push(make_test_track("t2", "I AM", "IVE", "I've IVE", "K-Pop", 18, 5, true, Some(24), 48_000));
    lib.tracks.push(make_test_track("t3", "After LIKE", "IVE", "After LIKE", "K-Pop", 0, 0, false, Some(16), 44_100));
    lib.tracks.push(make_test_track("t4", "Blue Note Walk", "Miles Quartet", "Late Night", "Jazz", 1, 3, false, Some(16), 44_100));
    assert_eq!(lib.build_smart_playlist(SmartPlaylistKind::HeavyRotation).tracks[0].id, "t1");
    assert_eq!(lib.build_smart_playlist(SmartPlaylistKind::DominantGenreMix).title, "K-Pop Mix");
    assert_eq!(lib.build_smart_playlist(SmartPlaylistKind::UnheardGemsForYou).tracks[0].id, "t3");
    assert_eq!(lib.build_smart_playlist(SmartPlaylistKind::HiResAudiophileShowcase).tracks.len(), 2);
}

#[test]
fn goal4_and_goal6_visible_ui_smart_shuffle_100_non_repeat_and_exact_restore() {
    assert_eq!(SMART_SHUFFLE_NON_REPEAT_WINDOW, 100);
    assert_eq!(SMART_SHUFFLE_ASYNC_THRESHOLD, 500);
    let mut ctrl = PlayerController::new(std::sync::Arc::new(std::sync::RwLock::new(PeqConfig::peace_10_band_flat())));
    let tracks: Vec<TrackEntry> = (0..140).map(|i| make_test_track(&format!("trk_{i}"), &format!("Song {i}"), &format!("Artist {}", i % 19), "Album", "Pop", 0, 3, false, Some(16), 44_100)).collect();
    let original_ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
    ctrl.queue = tracks;
    ctrl.current_index = Some(14);
    ctrl.enable_smart_shuffle_sync();
    assert!(ctrl.shuffle && ctrl.current_index == Some(14) && ctrl.queue[14].id == "trk_14");
    let expected_next_id = ctrl.queue[15].id.clone();
    ctrl.next_track();
    assert_eq!(ctrl.current_index, Some(15));
    assert_eq!(ctrl.current_track().unwrap().id, expected_next_id);
    let window_100: HashSet<String> = ctrl.queue[14..114].iter().map(|t| t.id.clone()).collect();
    assert_eq!(window_100.len(), 100);
    ctrl.disable_smart_shuffle_restore_order();
    assert!(!ctrl.shuffle);
    let restored_ids: Vec<String> = ctrl.queue.iter().map(|t| t.id.clone()).collect();
    assert_eq!(restored_ids, original_ids);
    assert_eq!(ctrl.current_track().unwrap().id, expected_next_id);
    let big_queue: Vec<TrackEntry> = (0..650).map(|i| make_test_track(&format!("big_{i}"), &format!("Big {i}"), &format!("Band {}", i % 31), "Album", "Rock", 0, 3, false, Some(16), 44_100)).collect();
    let big_shuf = compute_smart_shuffled_queue(&big_queue, 25, &ctrl.recent_shuffle_history, 42);
    assert_eq!(big_shuf.len(), 650);
    assert_eq!(big_shuf[25].id, "big_25");
}

#[test]
fn goal5_external_dac_recognition_and_eq_compensation() {
    let (brand, model, is_ext) = classify_audio_device("USB Audio Device", "Speakers (iBasso DC07 Pro)");
    assert_eq!(brand, "iBasso");
    assert_eq!(model, "iBasso DC07 Pro");
    assert!(is_ext);
    let prof = DacHardwareProfile::from_brand_and_model(&brand, &model, is_ext);
    assert_eq!(prof.chip_family, DacChipFamily::CirrusLogicMasterHifi);
    let fii_prof = DacHardwareProfile::from_brand_and_model("FiiO", "KA17", true);
    assert_eq!(fii_prof.chip_family, DacChipFamily::EssSabreReference);
    assert!(fii_prof.supports_onboard_hardware_peq);
    let mut peq = PeqConfig::peace_10_band_flat();
    peq.apply_dac_compensation(&prof.recommended_eq_title, &prof.recommended_bands);
    assert!(peq.enabled && peq.active_band_count() >= 3);
    assert_eq!(extract_specific_model_name("USB Audio Device", "Headphones (Fosi Audio DS2)", "Fosi Audio"), "Fosi Audio DS2");
}

#[test]
fn goal7_and_goal9_addon_detection_priority_ordering_and_switches() {
    let mut reg = AddonRegistry::default_with_lrclib();
    let mut vault = SecureSecrets::default();
    assert!(!reg.has_active_audio_addon("", ""));
    let m1 = r#"{"id":"addon.first","name":"Primary TIDAL","version":"1.0","resources":["search","stream"],"url":"https://first.example.com/manifest.json"}"#;
    let m2 = r#"{"id":"addon.second","name":"Backup Lossless","version":"1.0","resources":["search","stream"],"url":"https://second.example.com/manifest.json"}"#;
    reg.install_from_manifest_json(&mut vault, m1, None, "").unwrap();
    reg.install_from_manifest_json(&mut vault, m2, None, "").unwrap();
    assert_eq!(reg.effective_audio_addon_base_url(&vault, "", ""), "https://second.example.com");
    assert!(reg.move_addon_up("addon.first"));
    assert_eq!(reg.effective_audio_addon_base_url(&vault, "", ""), "https://first.example.com");
    assert!(reg.set_addon_enabled("addon.first", false));
    assert_eq!(reg.effective_audio_addon_base_url(&vault, "", ""), "https://second.example.com");
}

#[test]
fn goal8_play_queue_hides_add_to_library_for_tracks_already_in_library() {
    let mut lib = MediaLibrary::default();
    let local_song = make_test_track(r"local::C:\Music\IVE - ATTITUDE.flac", "ATTITUDE", "IVE", "IVE EMPATHY", "K-Pop", 4, 5, true, Some(24), 96_000);
    lib.tracks.push(local_song.clone());
    assert!(lib.contains_track(&local_song));
    let mut unsaved_rec = make_test_track("ytm::new_song_999", "Rebel Heart", "IVE", "IVE EMPATHY", "K-Pop", 0, 0, false, None, 0);
    unsaved_rec.file_path = None;
    unsaved_rec.source_label = "Recommended · YouTube Music".into();
    assert!(!lib.contains_track(&unsaved_rec));
}

#[test]
fn goal10_video_search_items_convert_to_video_track_entries_with_youtube_id() {
    let vid_item = YtmSearchItem { video_id: "dQw4w9WgXcQ".into(), title: "ATTITUDE Official MV".into(), artist: "IVE".into(), album: "YouTube Music Video".into(), duration_str: "3:16".into(), duration_secs: 196.0, thumbnail_url: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg".into()), is_video: true };
    let entry = vid_item.to_track_entry(None, "Recommended · YouTube Video");
    assert!(entry.is_video() && entry.id == "video::dQw4w9WgXcQ" && entry.youtube_video_id.as_deref() == Some("dQw4w9WgXcQ"));
}

#[test]
fn album_grouping_merges_compilations_but_not_distinct_albums() {
    let mk = |id: &str, artist: &str, album: &str, n: u32, year: Option<&str>| {
        let mut t = TrackEntry::stream_stub(id.into(), "Song", artist.into(), album.into(), "FLAC".into(), "Add-on".into());
        t.track_number = Some(n);
        t.year = year.map(str::to_string);
        t
    };
    let tracks = vec![
        // Same album name, different eras -> two albums.
        mk("a1", "IVE", "REBEL HEART", 1, Some("2025")), mk("a2", "IVE", "REBEL HEART", 2, Some("2025")),
        mk("b1", "Madonna", "Rebel Heart", 1, Some("2015")), mk("b2", "Madonna", "Rebel Heart", 2, Some("2015")),
        // Compilation: many artists, one release year -> one album.
        mk("c1", "Main Artist", "100 Hits", 1, Some("2020")), mk("c2", "Main Artist", "100 Hits", 2, Some("2020")),
        mk("c3", "Main Artist", "100 Hits", 3, Some("2020")), mk("c4", "Guest Singer", "100 Hits", 4, Some("2020")),
        // Missing years attach to the dominant year instead of splitting the album.
        mk("d1", "N Sync", "Essential", 1, None), mk("d2", "N Sync", "Essential", 2, Some("2014")), mk("d3", "N Sync", "Essential", 3, Some("2014")),
    ];
    let groups = MediaLibrary::group_albums(&tracks);
    assert_eq!(groups.len(), 4, "IVE, Madonna, merged compilation, merged no-year album");
    let hits = groups.iter().find(|g| g.name == "100 Hits").expect("compilation group");
    assert_eq!(hits.tracks.len(), 4, "compilation tracks must merge");
    let essential = groups.iter().find(|g| g.name == "Essential").expect("no-year album");
    assert_eq!(essential.tracks.len(), 3, "missing year must not split an album");
    let ive = groups.iter().find(|g| g.name == "REBEL HEART").expect("IVE album");
    assert_eq!(ive.tracks.len(), 2);
    assert_eq!(ive.tracks[0].track_number, Some(1), "tracks sorted by track number");
    // Determinism: repeated grouping must produce identical results (no flicker).
    let again = MediaLibrary::group_albums(&tracks);
    assert_eq!(groups.len(), again.len());
    assert_eq!(groups[0].cover_key(), again[0].cover_key());
}

#[test]
fn artist_identity_merges_spelling_variants() {
    use rechord_pc::library::{artist_key, artist_page_matches};
    assert_eq!(artist_key("CHEMISTRY"), artist_key("Chemistry"));
    assert_eq!(artist_key("Fly By Midnight"), artist_key("Fly by Midnight"));
    assert_eq!(artist_key("BUMP OF CHICKEN"), artist_key("Bump of Chicken"));
    assert_eq!(artist_key("  USHER "), artist_key("Usher"));
    assert_ne!(artist_key("The Script"), artist_key("Script"));
    assert_ne!(artist_key("LiSA"), artist_key("Lisa & Ace"), "different artists must stay apart");
    assert_eq!(artist_key("Chemistry, Crystal Kay"), artist_key("Crystal Kay, Chemistry"));
    assert!(artist_page_matches("Crystal Kay, Chemistry", "CHEMISTRY"), "collaborators belong on the artist page");
    assert!(!artist_page_matches("Lisa & Ace", "LiSA"), "wrong artist must not leak into the page");
}


#[test]
fn dsd_official_badge_detection_and_telemetry_spec() {
    use rechord_pc::ui::badges::is_dsd_format;
    assert!(is_dsd_format("DSD64", Some(1), 2_822_400));
    assert!(is_dsd_format("DSD128", Some(1), 5_644_800));
    assert!(is_dsd_format("DSD256", Some(1), 11_289_600));
    assert!(is_dsd_format("DSD512", Some(1), 22_579_200));
    assert!(is_dsd_format("DSD1024", Some(1), 45_158_400));
    assert!(is_dsd_format("DSF", None, 0));
    assert!(is_dsd_format("DFF", None, 0));
    assert!(!is_dsd_format("FLAC", Some(24), 96_000));
    assert!(!is_dsd_format("MP3", None, 44_100));

    let mut tr = make_test_track("dsd1", "7.Maho.2.1", "Unknown Artist", "SACD", "Classical", 0, 0, true, Some(1), 5_644_800);
    tr.format = "DSD128".into();
    assert!(tr.is_dsd());
    assert!(tr.is_hi_res_audio());

    let mut snap = PipelineSnapshot::default();
    snap.container_format = "DSD256".into();
    snap.source_bit_depth = Some(1);
    snap.source_sample_rate = 11_289_600;
    assert!(snap.is_dsd());
    assert!(snap.is_hi_res());
    assert_eq!(snap.quality_tier_label(), "DSD Direct Stream Digital");
}


#[test]
fn strict_lyrics_matcher_blocks_sequels_and_romanizes_cleanly() {
    use rechord_pc::lyrics::{strict_recording_match, titles_match_strict, SyncedLyrics};
    use rechord_pc::lyrics::cjk_romanizer::{contains_cjk_script, romanize_cjk_line};

    // Kamen Rider Black MUST NOT match Kamen Rider Black RX
    assert!(!titles_match_strict("仮面ライダーBLACK", "仮面ライダーBLACK RX"));
    assert!(!titles_match_strict("Kamen Rider Black", "Kamen Rider Black RX"));
    assert!(!strict_recording_match("仮面ライダーBLACK", "倉田てつを", "仮面ライダーBLACK RX", "宮内タカユキ", 180.0, 180.0));
    assert!(strict_recording_match("仮面ライダーBLACK", "倉田てつを", "仮面ライダーBLACK", "倉田てつを", 182.0, 180.0));

    // Leading track numbers ("01 첫사랑이죠") strip cleanly
    assert!(titles_match_strict("01 첫사랑이죠", "첫사랑이죠"));

    // Romanization must leave ZERO foreign characters
    let jp = romanize_cjk_line("君を泣かすから だから一緒には居れないな");
    assert!(!contains_cjk_script(&jp), "Foreign chars leaked in Japanese: {jp}");
    let kr = romanize_cjk_line("01 첫사랑이죠");
    assert!(!contains_cjk_script(&kr), "Foreign chars leaked in Korean: {kr}");

    // Subtitle cue returns None during instrumental gaps and Some during active line
    let lrc = SyncedLyrics::parse_lrc("[00:10.00] But nothing's gonna change my love for you\n[00:35.00] Next verse", "test");
    assert!(lrc.active_subtitle_cue(5_000, 0, false).is_none());
    let cue = lrc.active_subtitle_cue(12_000, 0, false).expect("active cue expected");
    assert_eq!(cue.0, 0);
    assert!(cue.1.len() >= 7);
    // Long instrumental gap after 10s+9s cue_end -> clears screen
    assert!(lrc.active_subtitle_cue(28_000, 0, false).is_none());
}


#[test]
fn instrumental_embedded_validation_and_indexed_romanizer_spec() {
    use rechord_pc::lyrics::{is_instrumental_track, SyncedLyrics};
    use rechord_pc::lyrics::cjk_romanizer::{contains_cjk_script, parse_indexed_marked_body, romanize_cjk_line};

    // 1. Instrumentals must be detected regardless of hyphen/bracket style
    assert!(is_instrumental_track("紅蓮華 -Instrumental-", "紅蓮華", None));
    assert!(is_instrumental_track("Bansanka (Off Vocal)", "Bansanka", None));
    assert!(is_instrumental_track("Song -MR-", "Album", None));
    assert!(!is_instrumental_track("紅蓮華", "紅蓮華", None));
    assert!(!is_instrumental_track("純恋愛のインゴット - Pure Love Ingot", "15", None));

    // 2. Embedded lyrics accuracy guard rejects fake linear 0:00 LRC and early-shifted radio cuts
    let fake_linear = SyncedLyrics::parse_lrc(
        "[00:00.00] Line 1\n[00:04.00] Line 2\n[00:08.00] Line 3\n[00:12.00] Line 4\n[00:16.00] Line 5\n[00:20.00] Line 6",
        "Embedded audio tag",
    );
    assert!(!fake_linear.is_embedded_timing_trustworthy(24.0));

    let early_cut = SyncedLyrics::parse_lrc(
        "[00:12.00] Line 1\n[00:25.00] Line 2\n[00:40.00] Line 3\n[01:50.00] Last line",
        "Embedded audio tag",
    );
    // Track is 280s (4:40), lyrics end at 110s -> 170s early shift must be rejected!
    assert!(!early_cut.is_embedded_timing_trustworthy(280.0));

    // 3. Indexed romanizer marker parser preserves exact line-to-index mapping (no line swaps!)
    let body = "\u{E000}0000\u{E001}\nsoredakede\n\u{E000}0001\u{E000}\nchiguraigaii";
    let parsed = parse_indexed_marked_body(body);
    assert_eq!(parsed.get(&0).map(String::as_str), Some("soredakede"));
    assert_eq!(parsed.get(&1).map(String::as_str), Some("chiguraigaii"));

    // 4. First character of Pure Love Ingot romanizes cleanly with zero foreign chars
    let pure_love = romanize_cjk_line("純恋愛のインゴット");
    assert!(!contains_cjk_script(&pure_love), "Residual foreign char in Pure Love Ingot: {pure_love}");
    assert!(pure_love.to_ascii_lowercase().starts_with("jun"), "First char 純 should romanize to jun: {pure_love}");
}


#[test]
fn bilingual_lyrics_romanizer_colloquial_and_recently_played_scan_spec() {
    use rechord_pc::lyrics::cjk_romanizer::{contains_cjk_script, pre_normalize_lyric_for_romanization, romanize_cjk_line};
    use rechord_pc::lyrics::titles_match_strict;

    // 1. Bilingual title matching: matches native or English half while STILL blocking sequels!
    assert!(titles_match_strict("純恋愛のインゴット - Pure Love Ingot", "純恋愛のインゴット"));
    assert!(titles_match_strict("純恋愛のインゴット - Pure Love Ingot", "Pure Love Ingot"));
    assert!(!titles_match_strict("仮面ライダーBLACK", "仮面ライダーBLACK RX"));
    assert!(!titles_match_strict("紅蓮華", "紅蓮華 -Instrumental-"));

    // 2. Colloquial `奴` -> `やつ` ("yatsu", NOT "yakko"), `エスパー` / fullwidth `ｅｓｐｅｒ` -> "esper", zero Greek/CJK!
    let pre_yatsu = pre_normalize_lyric_for_romanization("あの奴はエスパー");
    assert!(pre_yatsu.contains("やつ"), "Expected やつ in {pre_yatsu}");
    assert!(pre_yatsu.contains("esper"), "Expected esper in {pre_yatsu}");
    let rom_yatsu = romanize_cjk_line("あの奴はｅｓｐｅｒ");
    assert!(!contains_cjk_script(&rom_yatsu), "Leaked foreign script: {rom_yatsu}");
    assert!(rom_yatsu.to_ascii_lowercase().contains("yatsu"), "Expected yatsu in {rom_yatsu}");
    assert!(rom_yatsu.to_ascii_lowercase().contains("esper"), "Expected esper in {rom_yatsu}");
    // Compound `奴隷` stays intact (not rewritten to やつ隷)
    assert!(pre_normalize_lyric_for_romanization("奴隷").contains("奴隷"));

    // 3. increment_play_count matches normalized file path even when invoked with drop:: prefix
    let mut lib = MediaLibrary::default();
    let mut tr = make_test_track("local::C:\\Music\\KamenRider\\01.flac", "仮面ライダーBLACK", "倉田てつを", "BLACK", "", 0, 0, true, Some(16), 44_100);
    tr.file_path = Some("C:\\Music\\KamenRider\\01.flac".into());
    lib.tracks.push(tr);
    lib.increment_play_count("drop::C:/Music/KamenRider/01.flac");
    assert_eq!(lib.recently_played_tracks().len(), 1);
    assert_eq!(lib.tracks[0].play_count, 1);
}


#[test]
fn katakana_shield_qobuz_bundle_and_native_auth_spec() {
    use rechord_pc::integrations::deezer::normalize_arl;
    use rechord_pc::integrations::qobuz::{md5_hex, normalize_auth_token, parse_qobuz_bundle, sign_get_file_url};
    use rechord_pc::lyrics::cjk_romanizer::{
        contains_cjk_script, restore_katakana_spans, romanize_cjk_line, shield_katakana_spans,
    };

    // 1. Katakana shielding preserves phonetic Katakana cleanly without Google mistranslation
    let (sh, spans) = shield_katakana_spans("黒いライダーのヒーロー・タイム");
    assert_eq!(spans.len(), 2);
    assert!(spans[0].contains("raidaa"), "Expected raidaa, got {:?}", spans[0]);
    assert!(spans[1].contains("hiiroo"), "Expected hiiroo, got {:?}", spans[1]);
    let restored = restore_katakana_spans(&sh, &spans);
    assert!(restored.contains("raidaa") && restored.contains("hiiroo"));

    // Extended Katakana digraphs (ヴァ/ヴィ/ヴェ/ヴォ, ジェ, ティ, デュ, ツァ)
    let ext = romanize_cjk_line("ヴァイオリン・ジェネレーション・デュエット");
    assert!(!contains_cjk_script(&ext));
    assert!(ext.contains("vaiorin") && ext.contains("jenereesho") && ext.contains("dyuetto"), "Got: {ext}");

    // 2. Qobuz RFC 1321 MD5 & request signature match standard vectors
    assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_hex(b"hello"), "5d41402abc4b2a76b9719d911017c592");
    let sig = sign_get_file_url("5966783", 5, 1700000000, "secret123");
    assert_eq!(sig.len(), 32);
    assert_eq!(normalize_auth_token(" \"abc123\" "), Some("abc123".to_string()));
    assert_eq!(normalize_auth_token("null"), None);

    // Pure Qobuz bundle parser smoke test (44 trailing chars dropped, base64 decoded -> "my_secret")
    let b64_secret = "bXlfc2VjcmV0"; // "my_secret"
    let pad44 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let fake_bundle = format!(
        r#"production:{{api:{{appId:"123456789",appSecret:""}}}} a.initialSeed("{b64_secret}",window.utimezone.berlin) name:"Europe/Berlin",info:"{pad}",extras:"" "#,
        pad = pad44
    );
    let parsed = parse_qobuz_bundle(&fake_bundle).expect("bundle should parse");
    assert_eq!(parsed.0, "123456789");
    assert_eq!(parsed.1, vec!["my_secret".to_string()]);

    // 3. Deezer ARL normalizer
    let sample_arl = "a".repeat(64);
    assert_eq!(normalize_arl(&format!("arl={sample_arl}")), Some(sample_arl));
    assert_eq!(normalize_arl("short"), None);
}


#[test]
fn android_karaoke_background_vocals_yrc_ttml_and_providers_spec() {
    use rechord_pc::lyrics::{
        looks_like_yrc_or_qrc, parse_yrc_qrc_lyrics, strip_outer_parens, LyricsProviderId, SyncedLyrics,
    };

    // 1. Trailing bracket background vocal ("Yeah, yeah") splits cleanly & appears ONLY during its window!
    let lrc = SyncedLyrics::parse_lrc(
        "[00:10.00] <00:10.00>You're <00:10.30>stuck <00:10.60>in <00:10.80>the <00:11.00>middle <00:11.80>(Yeah, <00:12.20>yeah)\n[00:16.00] And the pain is thunder",
        "YouLyPlus (LyricsPlus)",
    );
    assert_eq!(lrc.lines[0].text, "You're stuck in the middle");
    let bg = lrc.lines[0].background.as_ref().expect("background vocal expected");
    assert_eq!(strip_outer_parens(&bg.text), "Yeah, yeah");
    // Before 11.80s - 250ms = 11.55s: hidden!
    assert!(lrc.active_background_cue(0, 10_500, 0, false).is_none());
    // During 11.80s..12.60s: visible!
    let (bg_words, open_01, _) = lrc.active_background_cue(0, 12_100, 0, false).expect("bg cue should be visible");
    assert_eq!(bg_words.len(), 2);
    assert_eq!(bg_words[0].0, "Yeah,");
    assert_eq!(bg_words[1].0, "yeah");
    assert!(open_01 > 0.5);
    // Well after end_ms + 450ms close fade: disappeared completely!
    assert!(lrc.active_background_cue(0, 14_500, 0, false).is_none());

    // 2. Apple TTML `ttm:role="x-bg"` parses into `background` without leaking into lead text
    let ttml = r#"<tt><body><div><p begin="10.000" end="13.500"><span begin="10.000" end="10.500">Too</span> <span begin="10.500" end="11.000">low</span><span ttm:role="x-bg"><span begin="11.500" end="12.000">(Yeah,</span> <span begin="12.000" end="12.600">yeah)</span></span></p></div></body></tt>"#;
    let parsed_ttml = SyncedLyrics::parse_lrc(ttml, "lrc.red");
    assert_eq!(parsed_ttml.lines.len(), 1);
    assert_eq!(parsed_ttml.lines[0].text, "Too low");
    let ttml_bg = parsed_ttml.lines[0].background.as_ref().expect("TTML x-bg expected");
    assert_eq!(strip_outer_parens(&ttml_bg.text), "Yeah, yeah");

    // 3. NetEase YRC word-synced parser
    let yrc = "[10000,3000](10000,400,0)And (10400,400,0)the (10800,600,0)pain (11400,400,0)is (11800,900,0)thunder";
    assert!(looks_like_yrc_or_qrc(yrc));
    let yrc_lines = parse_yrc_qrc_lyrics(yrc);
    assert_eq!(yrc_lines.len(), 1);
    assert_eq!(yrc_lines[0].words.len(), 5);
    assert_eq!(yrc_lines[0].words[4].text, "thunder");

    // 4. All 14 Android-parity providers are registered
    assert!(LyricsProviderId::ALL.len() >= 14);
    assert!(LyricsProviderId::YouLyPlus.is_word_synced_capable());
    assert!(LyricsProviderId::LrcRed.is_word_synced_capable());
    assert!(LyricsProviderId::NetEase.is_word_synced_capable());
    assert!(LyricsProviderId::Deezer.is_word_synced_capable());
}


#[test]
fn unified_streaming_naming_and_default_downloads_disabled_spec() {
    use rechord_pc::addons::AddonRegistry;
    use rechord_pc::integrations::streaming::streaming_file_stem;

    // 1. Unified filename standard across ALL streaming platforms: `{artist_name} - {track_title}{track_explicit}`
    assert_eq!(streaming_file_stem("Michael Jackson", "Wanna Be Startin' Somethin'", false), "Michael Jackson - Wanna Be Startin' Somethin'");
    assert_eq!(streaming_file_stem("Kendrick Lamar", "Not Like Us", true), "Kendrick Lamar - Not Like Us (Explicit)");

    // 2. Downloads MUST be disabled by default until a download-capable add-on is loaded!
    let reg = AddonRegistry::default_with_lrclib();
    assert!(!reg.any_downloads_enabled(), "Downloads must default to DISABLED with only built-in LRCLIB");
}


#[test]
fn addons_account_auth_pkce_and_download_unlock_spec() {
    use rechord_pc::addons::{AccountProvider, AddonRegistry};
    use rechord_pc::integrations::streaming::generate_pkce_pair;
    use rechord_pc::storage::secure_vault::SecureSecrets;

    // 1. Fresh install seeds Qobuz, TIDAL (PKCE), Deezer OFF -> downloads stay DISABLED!
    let mut vault = SecureSecrets::default();
    let mut reg = AddonRegistry::default_with_lrclib();
    reg.ensure_builtin_streaming_addons(&vault);
    assert!(!reg.any_downloads_enabled(), "Signed-out built-in add-ons must keep downloads DISABLED");
    assert!(!reg.any_downloads_enabled_for_vault(&vault));
    assert!(reg.addons.iter().any(|a| a.account_provider == Some(AccountProvider::Qobuz) && !a.enabled));
    assert!(reg.addons.iter().any(|a| a.account_provider == Some(AccountProvider::Tidal) && !a.enabled));
    assert!(reg.addons.iter().any(|a| a.account_provider == Some(AccountProvider::Deezer) && !a.enabled));

    // 2. Signing into TIDAL PKCE turns builtin-tidal ON and unlocks downloads automatically!
    vault.tidal_access_token = "pkce_access_token_sample_123456".into();
    vault.tidal_user_label = "TIDAL HiFi (US)".into();
    reg.on_account_auth_changed(AccountProvider::Tidal, true, &vault);
    assert!(reg.is_account_addon_active(AccountProvider::Tidal, &vault));
    assert!(reg.any_downloads_enabled_for_vault(&vault));

    // 3. Signing out turns it back OFF and disables downloads again!
    vault.clear_tidal();
    reg.on_account_auth_changed(AccountProvider::Tidal, false, &vault);
    assert!(!reg.is_account_addon_active(AccountProvider::Tidal, &vault));
    assert!(!reg.any_downloads_enabled_for_vault(&vault));

    // 4. Hardened RFC 7636 PKCE verifier/challenge/state generator produces valid lengths & unique entropy
    let (v1, c1, s1) = generate_pkce_pair();
    let (v2, c2, s2) = generate_pkce_pair();
    assert_eq!(v1.len(), 43);
    assert_eq!(c1.len(), 43);
    assert!(s1.len() >= 20);
    assert_ne!(v1, v2);
    assert_ne!(c1, c2);
    assert_ne!(s1, s2);
}


#[test]
fn unified_browser_sign_in_qobuz_scanner_and_toggle_lock_spec() {
    use rechord_pc::addons::{AccountProvider, AddonRegistry};
    use rechord_pc::integrations::cookie_extract::scan_bytes_for_qobuz_token;
    use rechord_pc::storage::secure_vault::SecureSecrets;

    // 1. Qobuz browser LocalStorage / cookie scanner extracts valid user_auth_token
    let blob = b"prefix\x00\"user_auth_token\":\"qbz_live_token_9f8e7d6c5b4a3210987654321\"\x00suffix";
    assert_eq!(
        scan_bytes_for_qobuz_token(blob).as_deref(),
        Some("qbz_live_token_9f8e7d6c5b4a3210987654321")
    );
    assert_eq!(scan_bytes_for_qobuz_token(b"\"user_auth_token\":\"undefined\""), None);

    // 2. Signed-out built-in add-ons cannot stay ON even if previously saved enabled=true
    let vault = SecureSecrets::default();
    let mut reg = AddonRegistry::default_with_lrclib();
    reg.ensure_builtin_streaming_addons(&vault);
    for a in &mut reg.addons {
        if a.account_provider.is_some() {
            a.enabled = true; // simulate stale addons.json
        }
    }
    reg.sync_account_states(&vault);
    assert!(reg.addons.iter().filter(|a| a.account_provider.is_some()).all(|a| !a.enabled));
    assert!(!reg.any_downloads_enabled_for_vault(&vault));
    assert!(!reg.is_account_addon_active(AccountProvider::Qobuz, &vault));
}


#[test]
fn wasapi_exclusive_master_toggle_and_cdp_web_auth_parsers_spec() {
    use rechord_pc::integrations::web_auth::{
        extract_deezer_arl_from_cdp_cookies, extract_qobuz_from_cdp_request,
        extract_tidal_bearer_from_cdp_request, parse_qobuz_token_from_json_body,
        parse_tidal_pkce_body,
    };
    use rechord_pc::storage::persistence::AppConfig;

    // 1. Master WASAPI Exclusive toggle gates nested `prefer_exclusive_usb` cleanly
    let mut cfg = AppConfig::default();
    assert!(cfg.wasapi_exclusive_enabled);
    assert!(cfg.effective_prefer_exclusive_usb());
    cfg.wasapi_exclusive_enabled = false;
    assert!(!cfg.effective_prefer_exclusive_usb(), "Master OFF must disable WASAPI Exclusive even if nested checkbox is true");
    cfg.wasapi_exclusive_enabled = true;
    cfg.prefer_exclusive_usb = false;
    assert!(!cfg.effective_prefer_exclusive_usb());

    // 2. Qobuz CDP header interception (Android WebView parity)
    let qb_params = serde_json::json!({
        "request": {
            "url": "https://www.qobuz.com/api.json/0.2/user/get",
            "headers": { "X-User-Auth-Token": "qbz_tok_abcdef1234567890", "X-App-Id": "798273057" }
        }
    });
    assert_eq!(
        extract_qobuz_from_cdp_request(&qb_params),
        Some(("qbz_tok_abcdef1234567890".into(), "798273057".into()))
    );

    assert_eq!(
        parse_qobuz_token_from_json_body(r#"{"user_auth_token":"qbz_body_tok_1234567890abcd"}"#).as_deref(),
        Some("qbz_body_tok_1234567890abcd")
    );

    // 3. TIDAL CDP Bearer + PKCE token body parsing (zero false cookie acceptance!)
    let td_params = serde_json::json!({
        "request": {
            "url": "https://api.tidal.com/v1/sessions",
            "headers": { "Authorization": "Bearer eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.payload.sig" }
        }
    });
    assert!(extract_tidal_bearer_from_cdp_request(&td_params).is_some());
    let pkce_body = r#"{"access_token":"eyJhbGciOiJSUzI1NiJ9.abc1234567890123456789","refresh_token":"rt_xyz987","expires_in":86400}"#;
    let (acc, refr, exp) = parse_tidal_pkce_body(pkce_body).expect("PKCE body parses");
    assert!(acc.starts_with("eyJ"));
    assert_eq!(refr, "rt_xyz987");
    assert_eq!(exp, 86400);

    // 4. Deezer CDP decrypted cookie extraction (bypasses Windows Chrome v20 ABE)
    let dz_res = serde_json::json!({
        "cookies": [
            { "domain": ".deezer.com", "name": "arl", "value": "0123456789abcdef0123456789abcdef0123456789abcdef" }
        ]
    });
    assert_eq!(
        extract_deezer_arl_from_cdp_cookies(&dz_res).as_deref(),
        Some("0123456789abcdef0123456789abcdef0123456789abcdef")
    );
}


#[test]
fn tidal_native_playback_manifest_and_deezer_blowfish_decrypt_spec() {
    use rechord_pc::integrations::deezer::{
        decrypt_deezer_bf_cbc_stripe, derive_deezer_bf_key, BlowfishCipher,
    };
    use rechord_pc::integrations::streaming::{
        parse_tidal_playback_manifest, TidalNativeManifest,
    };

    // 1. Verify Blowfish cipher against Bruce Schneier's published official test vector:
    //    key = "abcdefghijklmnopqrstuvwxyz", "BLOWFISH" (0x424c4f57 46495348) -> 0x324ed0fe f413a203
    let bf = BlowfishCipher::new(b"abcdefghijklmnopqrstuvwxyz");
    let (cl, cr) = bf.encrypt_block(0x424c_4f57, 0x4649_5348);
    assert_eq!((cl, cr), (0x324e_d0fe, 0xf413_a203));
    assert_eq!(bf.decrypt_block(cl, cr), (0x424c_4f57, 0x4649_5348));

    // 2. Verify Deezer BF_CBC_STRIPE key derivation & 3-stripe chunk roundtrip
    let key = derive_deezer_bf_key("3135556");
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(key_hex, "6c6c666b39662c37652575603c643439");

    let mut plain = vec![0u8; 2048 * 4 + 123];
    for (i, b) in plain.iter_mut().enumerate() {
        *b = (i.wrapping_mul(31).wrapping_add(7) & 0xff) as u8;
    }
    plain[0..4].copy_from_slice(b"fLaC");
    let mut encrypted = plain.clone();
    let dz_bf = BlowfishCipher::new(&key);
    const IV: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    // Encrypt chunks 0 and 3 (every 3rd full 2048-byte chunk)
    dz_bf.encrypt_cbc_in_place(&mut encrypted[0..2048], IV);
    dz_bf.encrypt_cbc_in_place(&mut encrypted[2048 * 3..2048 * 4], IV);
    assert_ne!(&encrypted[0..4], b"fLaC");
    decrypt_deezer_bf_cbc_stripe(&mut encrypted, "3135556");
    assert_eq!(encrypted, plain);

    // 3. Verify TIDAL native playbackinfopostpaywall BTS (base64 JSON) & DASH (base64 MPD) parsers
    // Base64 of `{"mimeType":"audio/flac","codecs":"flac","urls":["https://sp-pr-cf.audio.tidal.com/track.flac"]}`
    let bts_b64 = "eyJtaW1lVHlwZSI6ImF1ZGlvL2ZsYWMiLCJjb2RlY3MiOiJmbGFjIiwidXJscyI6WyJodHRwczovL3NwLXByLWNmLmF1ZGlvLnRpZGFsLmNvbS90cmFjay5mbGFjIl19";
    let bts_val = serde_json::json!({
        "manifestMimeType": "application/vnd.tidal.bts",
        "manifest": bts_b64,
        "audioQuality": "LOSSLESS",
        "sampleRate": 44100,
        "bitDepth": 16
    });
    let (man, codec, sr, bd, _, _) = parse_tidal_playback_manifest(&bts_val).expect("BTS manifest parses");
    assert_eq!(codec, "flac");
    assert_eq!(sr, 44100);
    assert_eq!(bd, Some(16));
    assert!(matches!(man, TidalNativeManifest::Bts { urls, .. } if urls[0].contains("track.flac")));

    // Base64 of `<MPD><Representation codecs="flac"/></MPD>`
    let dash_b64 = "PE1QRD48UmVwcmVzZW50YXRpb24gY29kZWNzPSJmbGFjIi8+PC9NUEQ+";
    let dash_val = serde_json::json!({
        "manifestMimeType": "application/dash+xml",
        "manifest": dash_b64,
        "audioQuality": "HI_RES_LOSSLESS",
        "sampleRate": 96000,
        "bitDepth": 24
    });
    let (dman, dcodec, dsr, dbd, _, _) = parse_tidal_playback_manifest(&dash_val).expect("DASH manifest parses");
    assert_eq!(dcodec, "flac");
    assert_eq!(dsr, 96000);
    assert_eq!(dbd, Some(24));
    assert!(matches!(dman, TidalNativeManifest::DashXml { mpd_xml } if mpd_xml.contains("<MPD>")));
}


#[test]
fn ytm_innertube_direct_stream_selector_and_local_addon_path_spec() {
    use rechord_pc::integrations::youtube_music::{
        cache_track_audio_locally, select_best_innertube_audio_format, sniff_audio_ext,
    };

    // 1. Magic-byte audio container sniffer
    assert_eq!(sniff_audio_ext(b"fLaC\x00\x00\x00\x22", "m4a"), "flac");
    assert_eq!(sniff_audio_ext(b"\x00\x00\x00\x20ftypM4A ", "flac"), "m4a");
    assert_eq!(sniff_audio_ext(b"ID3\x04\x00\x00\x00\x00", "flac"), "mp3");
    assert_eq!(sniff_audio_ext(b"OggS\x00\x02", "m4a"), "ogg");
    assert_eq!(sniff_audio_ext(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F], "m4a"), "webm");

    // 2. Native InnerTube /youtubei/v1/player selector prefers audio/mp4 (Symphonia-native)
    let player_json = serde_json::json!({
        "playabilityStatus": { "status": "OK" },
        "streamingData": {
            "adaptiveFormats": [
                { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 160000, "url": "https://rr1.googlevideo.com/opus" },
                { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 130000, "url": "https://rr1.googlevideo.com/aac" }
            ]
        }
    });
    assert_eq!(
        select_best_innertube_audio_format(&player_json),
        Some(("https://rr1.googlevideo.com/aac".into(), "m4a"))
    );

    // 3. cache_track_audio_locally returns an already-materialized local add-on file directly
    //    (instead of attempting an HTTP GET on a local filesystem path!)
    let tmp = std::env::temp_dir().join(format!("rechord_addon_local_test_{}.flac", std::process::id()));
    let mut dummy = vec![0u8; 8192];
    dummy[..4].copy_from_slice(b"fLaC");
    std::fs::write(&tmp, &dummy).expect("write dummy flac");
    let got = cache_track_audio_locally("", Some(tmp.to_str().unwrap()))
        .expect("local add-on path must pass through directly");
    assert_eq!(got, tmp);
    let _ = std::fs::remove_file(&tmp);
}


#[test]
fn bundled_tools_uac_free_validator_and_strict_lossless_ladders_spec() {
    use rechord_pc::integrations::{deezer, qobuz, streaming};
    use rechord_pc::platform::process_utils::validate_downloaded_tool_bytes;
    use rechord_pc::storage::persistence::AppConfig;

    // 1. Strict lossless config defaults false and enforces FLAC-only ladders when enabled
    let cfg = AppConfig::default();
    assert!(!cfg.strict_lossless_streaming);
    assert_eq!(qobuz::format_id_ladder(true), &[27, 7, 6]);
    assert_eq!(qobuz::format_id_ladder(false), &[27, 7, 6, 5]);
    assert_eq!(streaming::tidal_quality_ladder(false), &["HI_RES_LOSSLESS", "LOSSLESS"]);
    assert_eq!(streaming::tidal_quality_ladder(true), &["HI_RES_LOSSLESS", "LOSSLESS", "HIGH", "LOW"]);
    assert_eq!(deezer::media_formats_json(true).as_array().unwrap().len(), 1);
    assert_eq!(deezer::media_formats_json(false).as_array().unwrap().len(), 3);

    // 2. UAC-free tool binary validator checks magic bytes & rejects HTML/truncated payloads
    assert!(validate_downloaded_tool_bytes(b"MZ\x90\x00", 18_000_000, true).is_ok());
    assert!(validate_downloaded_tool_bytes(b"<html>404", 18_000_000, true).is_err());
    assert!(validate_downloaded_tool_bytes(b"MZ\x90\x00", 512, true).is_err());
    assert!(validate_downloaded_tool_bytes(b"\x7fELF\x02\x01", 15_000_000, false).is_ok());
}
