use serde_json::json;

use rechord_pc::integrations::youtube_music::{
    build_sapisidhash_header, parse_ytm_home_page_json, reset_ytm_visitor_data, YtmShelfLayout,
};
use rechord_pc::library::{MediaKind, MediaLibrary, TrackEntry};
use rechord_pc::storage::persistence::AppConfig;
use rechord_pc::ui::replay_experience::{
    compute_replay_summary, compute_top_picks, ListeningHistoryStore,
};

#[test]
fn tidal_matte_black_glass_is_default_with_animated_backdrop_off() {
    let cfg = AppConfig::default();
    assert!(
        cfg.glass_ui_enabled && !cfg.animated_glass_backdrop,
        "Default config must use zero-stutter Tidal Matte Black glass with animated backdrop OFF"
    );

    let mut legacy = serde_json::to_value(&cfg).unwrap();
    legacy.as_object_mut().unwrap().remove("animated_glass_backdrop");
    let upgraded: AppConfig = serde_json::from_value(legacy).unwrap();
    assert!(!upgraded.animated_glass_backdrop);
}

#[test]
fn sapisidhash_supports_secure_3p_legacy_sapisid_and_secure_1p_cookies() {
    reset_ytm_visitor_data();
    let origin = "https://music.youtube.com";

    let h3 = build_sapisidhash_header("VISITOR_INFO1_LIVE=abc; __Secure-3PAPISID=sec3_val", origin);
    assert!(h3.as_deref().unwrap_or("").starts_with("SAPISIDHASH "));

    let h_legacy = build_sapisidhash_header("SID=1; SAPISID=leg_val", origin);
    assert!(h_legacy.as_deref().unwrap_or("").starts_with("SAPISIDHASH "));

    // Round 2 verification: modern Chrome/Edge cookie jar with ONLY `__Secure-1PAPISID`
    let h1 = build_sapisidhash_header("SID=1; __Secure-1PAPISID=sec1_only_val", origin);
    assert!(
        h1.as_deref().unwrap_or("").starts_with("SAPISIDHASH "),
        "__Secure-1PAPISID must generate a valid SAPISIDHASH header like Android Innertube.kt"
    );
}

#[test]
fn ytm_home_parser_extracts_forgotten_favorites_song_mixes_stations_videos_and_continuation() {
    let sample = json!({
        "contents": {
            "singleColumnBrowseResultsRenderer": {
                "tabs": [{
                    "tabRenderer": {
                        "content": {
                            "sectionListRenderer": {
                                "contents": [
                                    {
                                        "musicCarouselShelfRenderer": {
                                            "header": {
                                                "musicCarouselShelfBasicHeaderRenderer": {
                                                    "title": { "runs": [{ "text": "Forgotten favorites" }] }
                                                }
                                            },
                                            "contents": [
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Archive Mix" }] },
                                                        "subtitle": { "runs": [{ "text": "Mix • YouTube Music" }] },
                                                        "navigationEndpoint": {
                                                            "watchPlaylistEndpoint": { "playlistId": "RDTMAK5uy_archive" }
                                                        },
                                                        "thumbnailRenderer": {
                                                            "musicThumbnailRenderer": {
                                                                "thumbnail": { "thumbnails": [{ "url": "https://img.example/a.jpg", "width": 544, "height": 544 }] }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Presenting tuki." }] },
                                                        "subtitle": { "runs": [{ "text": "tuki." }] },
                                                        "navigationEndpoint": {
                                                            "browseEndpoint": { "browseId": "MPREb_tuki123" }
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    },
                                    {
                                        "musicCarouselShelfRenderer": {
                                            "header": {
                                                "musicCarouselShelfBasicHeaderRenderer": {
                                                    "title": { "runs": [{ "text": "Song mixes" }] }
                                                }
                                            },
                                            "contents": [
                                                {
                                                    "musicResponsiveListItemRenderer": {
                                                        "playlistItemData": { "videoId": "vid_heisei_1" },
                                                        "flexColumns": [
                                                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "HEISEI Retro" }] } } },
                                                            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "tuki." }, { "text": " • " }, { "text": "137K plays" }] } } }
                                                        ]
                                                    }
                                                }
                                            ]
                                        }
                                    },
                                    {
                                        "musicCarouselShelfRenderer": {
                                            "header": {
                                                "musicCarouselShelfBasicHeaderRenderer": {
                                                    "strapline": { "runs": [{ "text": "STATION" }] },
                                                    "title": { "runs": [{ "text": "Listen together" }] }
                                                }
                                            },
                                            "contents": [
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "aspectRatio": "MUSIC_TWO_ROW_ITEM_THUMBNAIL_ASPECT_RATIO_RECTANGLE_16_9",
                                                        "title": { "runs": [{ "text": "MGA STATION" }] },
                                                        "subtitle": { "runs": [{ "text": "Mrs. GREEN APPLE • 841 watching" }] },
                                                        "navigationEndpoint": { "watchEndpoint": { "videoId": "vid_mga_live" } }
                                                    }
                                                }
                                            ]
                                        }
                                    },
                                    {
                                        "continuationItemRenderer": {
                                            "continuationEndpoint": {
                                                "continuationCommand": { "token": "CONT_PAGE_2_TOKEN" }
                                            }
                                        }
                                    }
                                ]
                            }
                        }
                    }
                }]
            }
        }
    });

    let (shelves, tok) = parse_ytm_home_page_json(&sample);
    assert_eq!(tok.as_deref(), Some("CONT_PAGE_2_TOKEN"));
    assert_eq!(shelves.len(), 3);

    assert_eq!(shelves[0].title, "Forgotten favorites");
    assert_eq!(shelves[0].layout, YtmShelfLayout::Card);
    assert_eq!(shelves[0].items.len(), 2);
    assert_eq!(shelves[0].items[0].video_id, "playlist:RDTMAK5uy_archive");
    assert_eq!(shelves[0].items[1].video_id, "browse:MPREb_tuki123");

    assert_eq!(shelves[1].title, "Song mixes");
    assert_eq!(shelves[1].layout, YtmShelfLayout::List4Row);
    assert_eq!(shelves[1].items[0].video_id, "vid_heisei_1");

    assert_eq!(shelves[2].title, "Listen together");
    assert_eq!(shelves[2].strapline, "STATION");
    assert_eq!(shelves[2].layout, YtmShelfLayout::VideoWide);
    assert!(shelves[2].items[0].is_video);
}

#[test]
fn replay_26_listening_experience_and_top_picks_rank_by_taste_not_alphabet() {
    let mk = |id: &str, title: &str, artist: &str, album: &str, plays: u32, epoch: u64| TrackEntry {
        id: id.into(),
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        genre: "Alternative".into(),
        year: Some("2026".into()),
        track_number: Some(1),
        duration_secs: 240.0,
        format: "FLAC".into(),
        sample_rate: 96_000,
        bit_depth: Some(24),
        bitrate_kbps: 3000,
        channels: 2,
        media_kind: MediaKind::Audio,
        video_width: 0,
        video_height: 0,
        video_fps: 0.0,
        video_is_hdr: false,
        file_path: None,
        stream_url: None,
        youtube_video_id: None,
        source_label: "Local Music".into(),
        favorite: plays > 0,
        star_rating: 0,
        play_count: plays,
        last_played_epoch_secs: epoch,
        added_epoch_secs: 1_797_700_000,
        cover_url: None,
    };

    let mut lib = MediaLibrary::default();
    lib.tracks.push(mk("t0", "Cold Track", "Zebra", "AAA Cold", 0, 0));
    lib.tracks.push(mk("t1", "Dance, Dance", "Fall Out Boy", "From Under the Cork Tree", 7, 1_797_720_000));
    lib.tracks.push(mk("t2", "Sugar", "Haer", "Sugar", 9, 1_797_730_000));
    lib.tracks.push(mk("t3", "Infinity Unheard", "Fall Out Boy", "Infinity on High", 0, 0));

    let mut hist = ListeningHistoryStore::default();
    hist.seed_from_library(&lib);
    let summary = compute_replay_summary(&lib, &hist, "Jaester");

    assert_eq!(summary.holder_name, "JAESTER");
    assert_eq!(summary.total_plays, 16);
    assert_eq!(summary.total_minutes, 64);
    assert_eq!(summary.top_songs.first().map(|s| s.key.as_str()), Some("Sugar"));

    let albums = lib.album_groups();
    let picks = compute_top_picks(&lib, &albums, &summary);
    assert!(!picks.is_empty());
    assert_ne!(picks[0].title, "AAA Cold");
    assert!(picks.iter().any(|p| p.title == "Infinity on High" && p.badge.contains("DISCOVERY")));
}


#[test]
fn replay_year_gate_blocks_2027_before_jan_1_and_defeats_clock_roll_forward() {
    use rechord_pc::ui::replay_experience::{
        parse_http_date_to_epoch, resolve_tamper_resistant_year,
    };

    let dec22_2026 = parse_http_date_to_epoch("Tue, 22 Dec 2026 19:23:00 GMT")
        .expect("parse Dec 22 2026 HTTP Date");
    let jan01_2027 = parse_http_date_to_epoch("Fri, 01 Jan 2027 00:05:00 GMT")
        .expect("parse Jan 1 2027 HTTP Date");
    let spoofed_2027 = parse_http_date_to_epoch("Tue, 15 Jun 2027 12:00:00 GMT")
        .expect("parse spoofed Jun 15 2027 HTTP Date");

    assert_eq!(resolve_tamper_resistant_year(dec22_2026, Some(dec22_2026)), 2026);
    assert_eq!(resolve_tamper_resistant_year(spoofed_2027, Some(dec22_2026)), 2026);
    assert_eq!(resolve_tamper_resistant_year(spoofed_2027, None), 2026);
    assert_eq!(resolve_tamper_resistant_year(jan01_2027, Some(jan01_2027)), 2027);
}
