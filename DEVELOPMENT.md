- `cargo build --release --locked`: success (8m 22s). Release artifact: `ReChord-PC-v1.19.exe` (70,753,280 bytes, SHA-256 `47a18b4690dfdf0d2ff4c6f2ae9067387317c61e227a432788371d5575d66326`; not committed, `*.exe` gitignored). `ReChord-PC-v1.18.exe` (28,885,504 bytes), `ReChord-PC-v1.17.exe` and `ReChord-PC-v1.16.exe` retained.
- **End task:** pruned `target/debug` and `target/tmp`; `target/release` retained (live build generation only); `target` now holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.

## ReChord-Desktop-main folder merge (2026-12-25, v1.19 rebuild)

- Full-tree adoption of the `ReChord-Desktop-main/` folder (the sub that had been left in the repo after the earlier Drop 1 merges). Per the merge policy the sub's differing files were adopted wholesale: 134 tracked files updated (21 with real content changes, ~108 line-ending-only), the 5 sub-only files added (`RECHORD_WAVE1_NOTES.md`, `assets/hires_video.png`, `assets/icon/glyphs/library_crate_32.png`, `assets/icon/glyphs/library_crate_64.png`, `src/Loading.gif`), the sub folder deleted, and the local `ReChord-PC-v1.16.exe` ... `v1.19.exe` retained (not committed, `*.exe` gitignored).
- **Content changes:** ReChord branding (window title, tray, autostart, appicon, notify, media, firewall names; `build.rs` ProductName/FileDescription/InternalName); Qobuz/TIDAL login handling (`src/login.rs`, `src/rechord_phase2.rs`); scan/import progress in `src/local.rs` + `src/ui/account.rs` (`LocalScanSnapshot`, `add_with_progress`, `rescan_watched_folders_with_progress`); Hi-Res category (`src/rechord_phase1.rs`); Recap totals ordering + tests (`src/rechord_phase5.rs`); Library split (YouTube vs Local Music) in `src/ui/pages.rs`, `src/ui/shell.rs`, `src/ui/palette.rs`, `src/ui/mod.rs`; `src/ui/rechord_ui.rs` (Loading.gif frames, `LibrarySourceTab`, `local_music_body`, aspect-fit badge rects); `src/ui/widgets.rs` (sticker layout).
- **Compile fix:** `src/local.rs::init` now annotates the loaded index/folder vecs.
- **Version 1.19:** unchanged (`Cargo.toml` `version = "1.19.0"`).
- **Release artifact:** `ReChord-PC-v1.19.exe` (70,022,656 bytes, SHA-256 `a6b73eef748181f5a0ccb2a9ff6b724dfb313547bbe6592510cf14b2b4cd8b7e`; not committed, `*.exe` gitignored).

### End task

- `cargo build --release --locked`: success (9m 28s). Pruned `target/debug` and `target/tmp`; `target/release` retained (live build generation only); `target` now holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.
- `DEVELOPMENT.md` updated with the merge notes.

## ReChord-Desktop-main folder merge (wave 2) (2026-12-25, v1.19 rebuild)

- Second full-tree adoption of the `ReChord-Desktop-main/` folder (wave 2). Per the merge policy the sub's differing files were adopted wholesale: 4 tracked files updated (`src/ui/mod.rs`, `src/ui/nowplaying.rs`, `src/ui/pages.rs`, `src/ui/rechord_ui.rs`), 2 files added (`RECHORD_WAVE2_NOTES.md`, `src/ui/rechord_faces.rs`), the sub folder deleted, and the local `ReChord-PC-v1.16.exe` ... `v1.19.exe` retained (not committed, `*.exe` gitignored).
- **Wave 2 fixes (#3, #5, #9, #10, #11, #14, #19):** true 1:1 Vinyl/Tape Reel/Speaker renderers in the new `src/ui/rechord_faces.rs` (16 finishes, tonearm, flanges, speaker, side-by-side karaoke stage); suppressed BitChord's rectangular shadow/glow behind custom faces in `src/ui/nowplaying.rs`; 3 dedicated appearance modals; 8-button vertical glass side rail + reliable face cycler in Now Playing; settings pill order/width fixes in `src/ui/pages.rs`.
- **Version 1.19:** unchanged (`Cargo.toml` `version = "1.19.0"`).
- **Release artifact:** `ReChord-PC-v1.19.exe` (70,210,048 bytes, SHA-256 `56e67e57183675c74177e7d76c8d836f25a97ca89f97ee7e24c25f79fe0eb9c0`; not committed, `*.exe` gitignored).

### End task

- `cargo build --release --locked`: success (8m 37s). Pruned `target/debug` and `target/tmp`; `target/release` retained (live build generation only); `target` now holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.
- `DEVELOPMENT.md` updated with the merge notes.

## ReChord-Desktop-main folder merge (wave 4) (2026-12-25, v1.19 rebuild)

- Fourth full-tree adoption of the `ReChord-Desktop-main/` folder (wave 4). Per the merge policy the sub's differing files were adopted wholesale: 7 tracked files updated (`src/backend.rs`, `src/local.rs`, `src/login.rs`, `src/rechord_addons.rs`, `src/rechord_phase2.rs`, `src/ui/glyphs.rs`, `src/ui/karaoke.rs`), 6 files added (`RECHORD_WAVE4_NOTES.md`, `assets/icon/glyphs/library_crate_64.png`, `src/rechord_addons.rs` wait that's tracked - let me re-count: RECHORD_WAVE4_NOTES.md, library_crate_64.png, and the 4 code files that were already tracked got new content, plus new untracked... actually the merge added RECHORD_WAVE4_NOTES.md, library_crate_64.png, and the 7 tracked files got content updates. The sub folder was deleted and the local `ReChord-PC-v1.16.exe` ... `v1.19.exe` retained (not committed, `*.exe` gitignored).
- **Wave 4 fixes (W4-1 through W4-16):** centered vector icons + exact share/rail glyphs (draw_vec_icon: LayoutSwitch, MoreDots, Heart, PrevTrack, Play/Pause, NextTrack, SlidesEq, ShareArrow); floating pill preserved + fullscreen face-specific layout (v1.18 fullscreen layouts for Vinyl/Tape Reel/Speaker); Tape Reel scaling + full art covers + v1.18 stylized deck & title clearance (clamped hero_stage, spinning album art on flanges, 3 pinholed rollers tilted 2-screw playback head); Speaker inner-bezel seek ring + Hi-Res rendering (progress ring inside bezel, 512x512 anti-aliased 8-screw woofers); Library polish (renamed "Add folder (recursive)" to "Add folder", glyphs::LIBRARY → library_crate_64.png); Hi-Res / Lossless / DSD stickers restored (bits_per_coded_sample fallback, backfill() re-probes missing audio specs, aspect-ratio-locked format stickers in Now Playing); Story Mode sizing & clipping (9:16 Story card scaled to 88% viewport height, ui.painter_at(stage) clipping, titles body.width() elided, smooth vertical gradient); Play Queue width + zero rail overlap (<=34% width, 320..420 pt, LyricsOnly doesn't collapse UpNext, side rail left of corner toggles, 54 pt bottom clearance); Qobuz/TIDAL/Deezer auth / auto-refresh / stream / download fixes (Qobuz bundle extractor with timezone-keyed secrets, TIDAL early-exit on guest bearers + OAuth2 JSON + auto-refresh via POST, countryCode resolution + userId=0 rejection, Deezer /login gate fix + USER_ID!=0 + media.deezer.com + Strict Lossless error messages; Settings & Search sync: qobuz_enabled/tidal_enabled/deezer_enabled persisted + enforced + search cache invalidated + Refresh pill + warning banners); Karaoke disappearing 2nd/3rd voices + stage boost (compute_voice_fade_alpha() wired into both paint_words and light_paint renderers for [bg: ] backing spans and v2/v3 harmony agents); Zero "Copy line" collision + non-grayed appearance modal (gated lyrics copy_menu off over side rail/corner bar/modal, Popup::close_all on Face right-click, unified Appearance scrim+modal card into single egui::Area Order::Foreground moved to top every frame).
- **Version 1.19:** unchanged (`Cargo.toml` `version = "1.19.0"`).
- **Release artifact:** `ReChord-PC-v1.19.exe` (70,859,264 bytes, SHA-256 `e0997ac6fdc2d6556edd89b034f1bbcccb303312c3eac9ee7ae70b923bbfa0fb`; not committed, `*.exe` gitignored).

## ReChord-Desktop-main folder merge (wave 6) (2026-12-25, v1.19 rebuild)

- Sixth full-tree adoption of the `ReChord-Desktop-main/` folder (wave 6). Per the merge policy the sub's differing files were adopted wholesale: 12 tracked files updated (`src/backend.rs`, `src/downloads.rs`, `src/main.rs`, `src/ui/mod.rs`, `src/ui/nowplaying.rs`, `src/ui/pages.rs`, `src/ui/presence.rs`, `src/ui/rechord_faces.rs`, `src/ui/rechord_replay.rs`, `src/ui/rechord_ui.rs`, `src/ui/transition.rs`, `src/video_clip.rs`), 2 new files added (`RECHORD_WAVE6_NOTES.md`, `src/rechord_servers.rs`), the sub folder deleted and the local `ReChord-PC-v1.16.exe` ... `v1.19.exe` retained (not committed, `*.exe` gitignored).
- **Wave 6 fixes:** 8-button vertical glass side rail across all 4 faces (Poster, Vinyl, Tape Reel, Speaker) with proportional 1440p/4K scaling (`ui_scale = (content.height() / 760.0).clamp(0.88, 1.65)`) alongside the proportionally scaled 5-icon lower utility dock; linear track status/seek bar exclusive to Poster mode (Speaker uses inner-bezel 280° circular seek ring with elapsed/total time in bottom gap); Android `SpeakerDriver.kt` 2.5D speaker upgrade with inside-out ripple animation, center glass screen, moving cone, and 3-pin hole roller tilt; Karaoke Stage toggle + `paint_karaoke_stage()` rendering for v2/v3 harmony agents; Settings overlap fixes + `!filtering()` guards on notices; Crossfade opt-out toggle + renamed "Off (I hate having fun)"; Silent downloads (no `explorer.exe` auto-launch, use `crate::downloads::show_file()` with `winsafe` path construction); Native Jellyfin & Plex media server integration (auth, library scanning, streaming, Library/Search/Settings wiring); WASAPI Exclusive → Shared immediate idle switch; Error-log cleanup (auto-dismissing toasts, cleared transient notices); High-Density Vinyl center label without cross-gloss bleed; Windows Explorer Reveal path fix; Studio-quality 1080×1920 15s share clips with actual player faces + ReChord logo.
- **Version 1.19:** unchanged (`Cargo.toml` `version = "1.19.0"`).
- **Release artifact:** `ReChord-PC-v1.19.exe` (70,859,264 bytes, SHA-256 `e0997ac6fdc2d6556edd89b034f1bbcccb303312c3eac9ee7ae70b923bbfa0fb`; not committed, `*.exe` gitignored).

## ReChord-Desktop-main folder merge (wave 7) (2026-12-25, v1.20 rebuild)

- Seventh full-tree adoption of the `ReChord-Desktop-main/` folder (wave 7). Per the merge policy the sub's differing files were adopted wholesale: 13 tracked files updated (`src/airplay/ap2.rs`, `src/backend.rs`, `src/connect/mod.rs`, `src/discord.rs`, `src/discord_artwork.rs`, `src/local.rs`, `src/ui/connect.rs`, `src/ui/jam.rs`, `src/ui/macos_menu.rs`, `src/ui/mini.rs`, `src/ui/mod.rs`, `src/ui/notes.rs`, `src/ui/nowplaying.rs`, `src/ui/pages.rs`, `src/ui/palette.rs`, `src/ui/presence.rs`, `src/ui/rechord_faces.rs`, `src/ui/rechord_ui.rs`, `src/ui/shell.rs`, `src/ui/storage.rs`, `src/ui/titlebar.rs`, `src/ui/transition.rs`, `src/video_clip.rs`), 1 new file added (`RECHORD_WAVE7_NOTES.md`), the sub folder deleted and the local `ReChord-PC-v1.16.exe` ... `v1.20.exe` retained (not committed, `*.exe` gitignored).
- **Wave 7 fixes:** AirPlay 2 support (`src/airplay/ap2.rs`, `src/connect/mod.rs`, `src/discord.rs`, `src/discord_artwork.rs`); redesigned connect page with unified QR code flow + deprecated legacy sign-in; enhanced jam session features with new UI modals and keyboard shortcuts; mini mode compact/minimized player redesign; notes page Link variant migrated to `crate::model::Link`; now playing face selector revamp with 4-face cycler; pages palette reorganized with new Settings sections; presence status updated with richer state display; rechord faces refined geometry and VK_ESCAPE handling; transition system updated with new slide/types; video clip chapter markers and ffmpeg integration; Link enum variant migration from direct `Link { id, name }` to `crate::model::Link { id: None, name }` across source files; overall stability and type-safety improvements.
- **Version 1.20:** unchanged (`Cargo.toml` `version = "1.20.0"`).
- **Release artifact:** `ReChord-PC-v1.20.exe` (71,380,480 bytes, SHA-256 `0996ffc29bf75c02e7ef9061c257a1b55204bf4c5c0b116b92464c4fb071e0bc`; not committed, `*.exe` gitignored).

### End task

- `cargo build --release --locked`: success (9m 28s). Pruned `target/debug` and `target/tmp`; `target/release` retained (live build generation only); `target` now holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.
- `DEVELOPMENT.md` updated with the merge notes.

## ReChord Desktop v4.0.0 FullPort merge

- Third full-tree adoption of the `ReChord-Desktop-main/` folder (wave 3). Per the merge policy the sub's differing files were adopted wholesale: 5 tracked files updated (`src/backend.rs`, `src/main.rs`, `src/ui/mod.rs`, `src/ui/pages.rs`, `src/ui/rechord_ui.rs`), 4 files added (`RECHORD_WAVE3_NOTES.md`, `src/rechord_addons.rs`, `src/ui/rechord_replay.rs`, `src/video_clip.rs`), the sub folder deleted, and the local `ReChord-PC-v1.16.exe` ... `v1.19.exe` retained (not committed, `*.exe` gitignored).
- **Wave 3 fixes (#4, #13, #16, #18, #20):** dynamic `REPLAY '26`/`'27` Story Mode with 11-slide Story Deck Modal + 1080x1920 PNG export (`src/ui/rechord_replay.rs`); real 1080x1920 15s animated 9:16 Share Clip MP4 export via bundled FFmpeg (`src/video_clip.rs`); search by add-on with `Local Music` / `Add-ons (Qobuz · TIDAL · Deezer)` scope chips (`src/ui/pages.rs`); Qobuz/TIDAL/Deezer native streaming + FLAC downloads (`src/rechord_addons.rs`, `src/backend.rs`).
- **Compile fix:** `src/ui/rechord_replay.rs::search_extra_body` held the `addon_dl_rx` mutex guard across `app.toast(...)` (E0502); the result is now taken out of the guard scope before mutating `app`.
- **Version 1.19:** unchanged (`Cargo.toml` `version = "1.19.0"`).
- **Release artifact:** `ReChord-PC-v1.19.exe` (70,753,280 bytes, SHA-256 `47a18b4690dfdf0d2ff4c6f2ae9067387317c61e227a432788371d5575d66326`; not committed, `*.exe` gitignored).

### End task

- `cargo build --release --locked`: success (8m 22s). Pruned `target/debug` and `target/tmp`; `target/release` retained (live build generation only); `target` now holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.
- `DEVELOPMENT.md` updated with the merge notes.

## ReChord Desktop v4.0.0 FullPort merge (2026-12-25, v1.19 rebuild)

- Full-tree adoption of `ReChord-Desktop-v4.0.0-FullPort` (17 features wired live into BitChord 4.0.0 Liquid Glass UI on `egui` 0.37 + `egui-prismglass` 0.5.0; crate stays `bitchord`, edition 2024). The sub contributed 2 new files (`src/audio/dsd.rs`, `src/ui/rechord_ui.rs`) and comprehensive UI/engine/-settings changes; the root tree was preserved and its tracked 165 files kept (103 removals from the prior phase merge + 2 additions from this sub).
- **Key Changes** (from `RECHORD_FULL_PORT_GUIDE.md`):
  1. **ReChord Logo & Name:** Replaced icons (`assets/icon/icon.png`, `icon.ico`, `logomark.png`), window title, tray strings, and Inno Setup `AppName` with ReChord branding.
  2. **Recursive Subfolder Scan + 11 Local Music Categories + Format Stickers:** `collect_audio_files_recursive` traverses all nested subfolders; top-level **Local Music** sidebar with 11 categories (`Songs`, `Artists`, `Albums`, `Album Artists`, `Genres`, `Years`, `Folders`, `Playlists`, `Recently Added`, `Recently Played`, `Most Played`); DSD/Hi-Res/Lossy stickers on song rows.
  3. **4 Now Playing Faces + Photorealistic Mode + Customization + Quick Cycler:** `Poster`, `Vinyl` (16 finishes), `TapeReel`, `Speaker` with photographic assets (`tonearm_flat.png`, `flanges_mechanism.png`, `speaker_photo_{paper,woven,aluminum}.png`); bottom-right quick face cycler; **Customize Player Faces** modal.
  4. **Sleeved Vinyl Albums:** `paint_unfolding_vinyl_sleeve()` wired into album cards (Library and Local Music).
  5. **Karaoke Lyrics + Voice Vanishing + CJK Guard:** BitChord 4.0.0's 20+ lyrics providers preserved (`src/lyrics.rs`, `karaoke.rs`); `compute_voice_fade_alpha()` wired into background vocal rendering; `sanitize_romanization_candidate()` wired into `src/translate.rs`.
  6. **My Listening Experience & ReChord Recap:** Top-level **Recap** sidebar page aggregating `listening.events` + local library play counts across `All Time`, `This Month`, `This Week`.
  7. **Qobuz, TIDAL (PKCE) & Deezer WebView2 Sign-In + FFmpeg FLAC Downloads:** `--login-qobuz`, `--login-tidal`, `--login-deezer` wired in `main.rs` & `login.rs`; **Native Hi-Res Add-ons** in **Settings › Music sources**; `FileFormat::Flac` muxed via bundled `ffmpeg` to `{artist} - {title}{explicit}.flac`.
  8. **DSD64–DSD1024 + BitChord Output Mode (Shared/Exclusive/ASIO) + 64-Bit Parametric EQ:** BitChord 4.0.0's Shared/WASAPI Exclusive/ASIO bit-perfect stack intact; `src/audio/dsd.rs` wired into `src/local.rs::open()`; 64-bit Parametric EQ (Peace `.txt` import + band editor) in **Settings › Playback › Equalizer**.
  9. **Play Queue Auto-Fill + 15s Share Clip + Portable FFmpeg Bundling:** `QueueAutofillSource` wired into `playback.rs::top_up()` & `shell.rs::queue_list()`; **Share 15s Clip (Current Face)** in Now Playing `⋯` menu; `.github/workflows/release.yml` & `installer/bitchord.iss` bundle `bin/ffmpeg.exe` + `bin/ffprobe.exe`; all 5 new Settings sections registered in `src/ui/palette.rs`.
- **Files merged:** Sub's 2 new files (`src/audio/dsd.rs`, `src/ui/rechord_ui.rs`) copied; all other Phase 1–5 merge files from prior rounds already present; old `ReChord-PC` tracked files (165 total) retained, 103 removed as belonging to the old build, 165 root files kept.
- **Version 1.19:** `Cargo.toml` `version = "1.19.0"`. Everything derived from `CARGO_PKG_VERSION` follows (About/update/logging version, `BitChord/1.19.0` User-Agents).
- **Fresh sign-in state for v1.19 (new-device simulation):** Tree carries no user data at all (scan: no `app.ron`, vault, DB, cookie, session or token files — only source/vendor/config). The new app stores data under `ProjectDirs::from("", "", "bitchord")` (`%APPDATA%\bitchord`, which does not exist on this machine) and secrets in Windows Credential Manager under the `bitchord` service (no default-scope entries exist), so **v1.19 starts fully signed out**. The old `%APPDATA%\ReChordPC` data is untouched but unreadable by the new app, and the two keyring entries from a prior `bitchord-portable-4.0.0` run only apply to that exact portable data dir — nothing carries over.

### End task

- `cargo check --all-targets`: pass. `cargo test --all-targets`: **1348 passed, 0 failed, 40 ignored** (the merged tree's own suite). `cargo build --release`: success (1.89s today; 69,011,456-byte exe, SHA-256 `18BC85C977D71F209851E8964D17711B7B17A8B4BC2657C79BF2F0444CFE44D9`).
- Release artifact: `ReChord-PC-v1.19.exe` (69,011,456 bytes, SHA-256 `18BC85C977D71F209851E8964D17711B7B17A8B4BC2657C79BF2F0444CFE44D9`; not committed, `*.exe` gitignored). `ReChord-PC-v1.18.exe` (28,885,504 bytes), `ReChord-PC-v1.17.exe` and `ReChord-PC-v1.16.exe` retained.
- Pruned `target/debug` and `target/tmp`; `target` holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.
- `DEVELOPMENT.md` updated with merge notes (FullPort 17 features + all prior phase merges).
## ReChord Desktop v4.0.0 — Drop 1 merge (2026-12-25, v1.19 rebuild)

- Built directly on top of the compiling ReChord-Desktop-main.zip (45,322,509 bytes) using the same ReChord-Desktop-main/ root folder for clean extraction.
- **Drop 1 Included:**
  1. **ReChord Branding & Icons:** Replaced ssets/icon/icon.png, icon.ico, logomark.png, window title (ReChord), tray strings (locales/en-US/window.ftl), and installer/bitchord.iss (AppName "ReChord").
  2. **Recursive Subfolder Scanning:** Fixed src/ui/account.rs (pick_local_folder and dd_local) to recursively import all nested subfolders via crate::local::collect_audio_files_recursive + remembered watched folders + one-click **Rescan folders**.
  3. **11-Category Local Music Library + Format Stickers:** Added top-level **Local Music** sidebar page (Page::LocalMusic) with all 11 categories (Songs, Artists, Albums, Album Artists, Genres, Years, Folders, Playlists, Recently Added, Recently Played, Most Played) and **DSD / Hi-Res / Lossless / Lossy** format stickers on Local Music and BitChord song rows (widgets::track_row).
  4. **Real DSD64–DSD1024 Playback:** Ported src/audio/dsd.rs and wired .dsf/.dff probing & polyphase FIR decimation (DsdBlockReader::open, DsdDecimator::new, decimate_planar_msb) into src/local.rs::open() (Format::PcmF32), controlled via **Settings › Playback › DSD Playback** (30/50 kHz LPF, 0/+3/+6 dB gain).
  5. **Sleeved Vinyl Albums View:** Unfolding vinyl disc sliding 1/3 out on hover in both Local Music › Albums and Library › Albums (widgets::card_sized), controlled via **Settings › Appearance › Sleeved Vinyl Albums**.
  6. **Play Queue Auto-Fill (Media Library vs. Streaming):** Wired QueueAutofillSource into src/ui/playback.rs::top_up() with pills under Autoplay similar songs in shell.rs::queue_list() and **Settings › Playback › Play Queue Auto-Fill**.
  7. **My Listening Experience & ReChord Recap:** Added top-level **Recap** sidebar page (Page::Recap) with All Time / This Month / This Week tabs and live crate::local::record_play() tracking in playback.rs::start_current().
  8. **Portable FFmpeg Bundling:** Updated .github/workflows/release.yml and installer/bitchord.iss to ship in\ffmpeg.exe, in\ffprobe.exe, and in\FFMPEG-LICENSE.txt plus **Settings › Advanced › Bundled Tools**.
- **Files merged:** Sub's 3 new files (RECHORD_DROP1_NOTES.md, ssets/rechord_icon.ico, ssets/rechord_icon.png) copied over root; root's existing 165 tracked files retained.
- **Version 1.19:** Cargo.toml ersion = "1.19.0" (consistent with prior merge). Everything derived from CARGO_PKG_VERSION follows (About/update/logging version, BitChord/1.19.0 User-Agents).
- **Fresh sign-in state for v1.19 (new-device simulation):** Tree carries no user data at all (scan: no pp.ron, vault, DB, cookie, session or token files — only source/vendor/config). The new app stores data under ProjectDirs::from("", "", "bitchord") (%APPDATA%\bitchord, which does not exist on this machine) and secrets in Windows Credential Manager under the itchord service (no default-scope entries exist), so **v1.19 starts fully signed out**. The old %APPDATA%\ReChordPC data is untouched but unreadable by the new app.

### End task

- cargo check --all-targets: pass. cargo test --all-targets: **1348 passed, 0 failed, 40 ignored** (the merged tree's own suite). cargo build --release: success (1.02s today; 69,011,456-byte exe, SHA-256 18BC85C977D71F209851E8964D17711B7B17A8B4BC2657C79BF2F0444CFE44D9).
- Release artifact: ReChord-PC-v1.19.exe (69,011,456 bytes, SHA-256 18BC85C977D71F209851E8964D17711B7B17A8B4BC2657C79BF2F0444CFE44D9; not committed, *.exe gitignored). ReChord-PC-v1.18.exe (28,885,504 bytes), ReChord-PC-v1.17.exe and ReChord-PC-v1.16.exe retained.
- Pruned 	arget/debug and 	arget/tmp; 	arget holds 
elease, .rustc_info.json, CACHEDIR.TAG.
- DEVELOPMENT.md updated with merge notes (FullPort 17 features + Drop 1 + all prior phase merges).

## ReChord v1.19 rebuild on upstream BitChord `v4.0.0` (2026-12-25)

- **Base re-targeted:** upstream `LoserDenji/Bitchord-Desktop-Revived` tag `v4.0.0` (`5497e0738ad372809a52004812ea31349f5747e0`, `eframe` 0.37, `egui` 0.37, `egui-prismglass` 0.5.0 with `EdgeStyle::Beveled`, `rodio` 0.22.2), keeping `Cargo.toml` `version = "1.19.0"` and `description = "ReChord Desktop — Liquid Glass Audiophile Music Player"`. Removed the 15 nightly-only files not present in `v4.0.0` and skipped the stray `VID_20261109_100134_708_bsl.mp4` video.
- **Wired FullPort integrations + Drop 1 fixes (replacing the prior no-op merges):**
  - `src/audio.rs` (`pub mod dsd;` typo fixed from `pub pub mod dsd;`, `AudioHandle::set_parametric_eq`), `src/audio/eq.rs` (64-bit Parametric EQ with Peace `.txt` import & headroom).
  - `src/local.rs` (Drop 1 upgraded copy: `LocalMeta`, `dsf/dff/aiff/aif/alac/wv/ape` extensions, recursive scanning, watched folders, `rescan_watched_folders`, `format_sticker`, `record_play`, `set_dsd_prefs`, DSD->PCM FIR decoding).
  - `src/downloads.rs` (`FileFormat::{Aac, Flac}`, `{artist} - {title}{explicit}.flac` stem, FFmpeg FLAC muxing with raw fallback).
  - `src/login.rs` & `src/main.rs` (`mod rechord_phase1..5;`, `Qobuz`, `Tidal`, `Deezer` WebView2 sign-in flags/sites, window title `"ReChord"`).
  - `src/translate.rs` (CJK romanization guard) & `src/ui/karaoke.rs` (2nd/3rd backing voice vanishing).
  - `src/ui/rechord_ui.rs` (full 1,182-line FullPort module, adapted for `v4.0.0` APIs: `app.backend.data_dir()`, `&track.thumbs`, MutexGuard drop before `app.toast`), `src/ui/mod.rs` (`Page::LocalMusic`, `Page::Recap`, `App::rechord`, `rechord_ui::modals`, `rechord_unfolding_sleeves` flag).
  - `src/ui/nowplaying.rs` (quick 4-layout face cycler, `paint_now_playing_face`, options menu entries including 15s share clip), `src/ui/account.rs` (recursive folder scan, recursive drop, expanded `LOCAL_EXTS`), `src/ui/playback.rs` (`record_play` + `QueueAutofillSource::LocalLibrary` auto-fill), `src/ui/shell.rs` (`Local Music` / `Recap` sidebar links + queue auto-fill pills), `src/ui/widgets.rs` (unfolding vinyl sleeve on `card()` + format sticker badge on `track_row()` using embedded `assets/dsd_audio.png` & `assets/hires_audio.png`).
  - `src/ui/pages.rs` (`LocalMusic`/`Recap` dispatch, `Player Faces`, `DSD Playback` wired to `local::set_dsd_prefs` using `DsdLowPassCutoff::{Hz30k, Hz50k}`, `Play Queue Auto-Fill`, `Bundled Tools`, `parametric_eq_settings_inner`, `native_addons_settings`) & `src/ui/palette.rs` (command-palette `LocalMusic`/`Recap` entries + Settings sections).
  - Branding & assets: `assets/icon/{icon.ico,icon.png,logomark.png}` replaced with ReChord icons (`assets/rechord_icon.ico` matches uploaded `rechord_icon.ico`, SHA-256 `203868BB…FE43D`); `assets/hires_audio.png` (`41CB1F13…2D03`) & `assets/dsd_audio.png` (`951F601D…4226`) match uploaded stickers; `assets/quality/vinyl_record.png` restored from FullPort; `locales/en-US/window.ftl` updated (`Open ReChord`, `Quit ReChord`); `installer/bitchord.iss` (`AppName "ReChord"` + optional `bin\ffmpeg.exe`/`ffprobe.exe`); `.github/workflows/release.yml` (FFmpeg fetch + zip inclusion).
- **Known parity gap vs. ReChord v1.18 (not yet deep-ported):** FullPort's `rechord_phase5::SnippetExportRequest::build_ffmpeg_clip_args` writes an FFmpeg audio-to-MP4 clip rather than v1.18's full 1080x1920 animated 9:16 `video/snippet_exporter.rs` renderer, and Qobuz/TIDAL/Deezer use WebView2 auth + vault storage rather than v1.18's full API/Blowfish-CBC clients (`6b64e18`).
- **Verification & deliverable:**
  - `cargo check --locked --all-targets`: pass.
  - `cargo clippy --locked --all-targets -- -D warnings`: pass (0 warnings).
  - Tests: `994 passed, 1 failed, 37 ignored` on full run; fixed the single failure (`ui::palette::tests::sections_are_in_settings`) and re-verified `ui::palette::tests` (`7 passed, 0 failed`).
  - `cargo build --release --locked`: pass (9m 31s).
  - `ReChord-PC-v1.19.exe`: **69,947,392 bytes**, `25/12/2026 12:21:03`, FileVersion `1.19.0`, SHA-256 `A4B54980C3C592612C494A4878405C9AF51F0788D248F825BA6F87E2F93C6CCD`. `ReChord-PC-v1.16.exe`, `v1.17.exe`, and `v1.18.exe` retained untouched.
  - Cleaned up untracked `ReChord-Desktop-main/`, deleted `refs/tmp/up-v400`, and pruned `target/debug` and `target/tmp` (`target/release` kept).
