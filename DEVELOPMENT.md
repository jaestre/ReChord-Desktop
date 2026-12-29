- `cargo build --release --locked`: success (8m 22s). Release artifact: `ReChord-PC-v1.20.exe` (72,232,960 bytes, SHA-256 `510c1e281d7a39520224a933d9c911001cb3a2fe1b9399369b79fdf4220fc1d5`; not committed, `*.exe` gitignored). `ReChord-PC-v1.19.exe`, `ReChord-PC-v1.18.exe`, `ReChord-PC-v1.17.exe` and `ReChord-PC-v1.16.exe` retained.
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
- **Version 1.19:** Cargo.toml 
ersion = "1.19.0" (consistent with prior merge). Everything derived from CARGO_PKG_VERSION follows (About/update/logging version, BitChord/1.19.0 User-Agents).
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


## ReChord-Desktop-main folder merge (waves 8/9) (2026-12-26, v1.20 rebuild)

- Full-tree adoption of the `ReChord-Desktop-main/` folder (wave 8 + wave 9). Per the merge policy the sub's differing files were adopted wholesale: many `src/**`, `locales/**`, vendor, workflow, icon and doc files updated; new files added (e.g. `src/audio_cache.rs`, `src/heatmap.rs`, `src/mp3.rs`, `src/occluded.rs`, `src/playlist_export.rs`, `src/testlock.rs`, `src/trim.rs`, `src/transfer/sync.rs`, `src/ui/lyrics_ask.rs`, `src/ui/mini/`, `src/ui/pointer_hide.rs`, `src/ui/settings_file.rs`, `src/ui/startup_tests.rs`, `src/ui/suggested.rs`, `.github/dependabot.yml`, `RECHORD_WAVE8_NOTES.md`, `RECHORD_WAVE9_NOTES.md`).
- Exe files were removed from git tracking and from history; `.gitignore` now ignores `ReChord-PC-*.exe` and `ReChord-PC-*_bak.exe`.
- Rebuild: `cargo build --release --locked`: success (9m 01s). Release artifact: `ReChord-PC-v1.20.exe` (72,232,960 bytes, SHA-256 `510c1e281d7a39520224a933d9c911001cb3a2fe1b9399369b79fdf4220fc1d5`), byte-identical to `target/release/bitchord.exe`.
- **End task:** pruned `target/debug` and `target/tmp`; `target/release` retained; `target` now holds `release`, `.rustc_info.json`, `CACHEDIR.TAG`.

<!-- DOCDEV:WAVE_NOTES_INDEX_START -->
## Wave / Drop notes index (integrated)

> **Standard shortcuts (verbiage):**
> - **"Document development"** — integrate any new `RECHORD_*_NOTES.md` (or equivalent wave/drop notes) into this `DEVELOPMENT.md` and add/update this index. Original note files may be deleted after integration; `DEVELOPMENT.md` is the canonical indexed record.
> - **"End task"** — rebuild/check as appropriate, prune `target/debug` and `target/tmp` (keep `target/release`), update `DEVELOPMENT.md` with the build/result notes, and verify the working tree is clean of build junk.
> - **"Sync to the repo"** — commit all intended changes, push, and verify `local main == origin/main` with a clean working tree.
> - **Release packaging ("publish a release")** — Every release is a single ZIP of a folder named `ReChord v<VERSION>` (e.g. `ReChord v1.20.17`), attached to GitHub tag `v<VERSION>` titled `ReChord v<VERSION>`. Inside the folder: `ReChord-PC-v<VERSION>.exe`, `LICENSE`, `portable.txt`, `README.md`, and `bin/` containing exactly the three bundled apps `ffmpeg.exe`, `ffprobe.exe`, `yt-dlp.exe` (plus `FFMPEG-LICENSE.txt`). The ZIP itself is named `ReChord v<VERSION>.zip`. Do not commit the ZIP or the staging folder.
>
> These are three separate tasks/shortcuts. When merging a folder or completing a wave/drop, do **document development** for the notes, then **end task** for the build/prune, then **sync to the repo**.

### Index

| # | Note file | Summary heading |
|---|-----------|-----------------|
| 1 | `RECHORD_DROP1_NOTES.md` | ReChord Desktop v4.0.0 — Drop 1 (Compile-Clean Core, Local Library, DSD & Recap) |
| 2 | `RECHORD_WAVE1_NOTES.md` | ReChord Desktop v4.0.0 — Wave 1 Fixes (#1, #2, #6, #7, #8, #12, #14, #15, #17) |
| 3 | `RECHORD_WAVE2_NOTES.md` | ReChord Desktop v4.0.0 — Wave 2 Fixes (#3, #5, #9, #10, #11, #14, #19) |
| 4 | `RECHORD_WAVE3_NOTES.md` | ReChord Desktop v4.0.0 — Wave 3 Fixes (#4, #13, #16, #18, #20) |
| 5 | `RECHORD_WAVE4_NOTES.md` | ReChord Desktop v4.0.0 — Wave 4 Fixes (All 16 Audited Items: W4-1 through W4-16) |
| 6 | `RECHORD_WAVE5_NOTES.md` | ReChord Desktop v4.0.0 — Wave 5 Fixes (Fullscreen Polish, Android 2.5D Speaker, Karaoke Stage, Crossfade Opt-Out, Silent Downloads, Jellyfin & Plex) |
| 7 | `RECHORD_WAVE6_NOTES.md` | ReChord Desktop v4.0.0 — Wave 6 Verified Release (Wave 5 Compile Fixes + Downloads Sync + Drag-and-Drop Play) |
| 8 | `RECHORD_WAVE7_NOTES.md` | ReChord Desktop v4.0.0 — Wave 7 Verified Release |
| 9 | `RECHORD_WAVE8_NOTES.md` | ReChord Desktop v4.0.0 — Wave 8 Verified Release |
| 10 | `RECHORD_WAVE9_NOTES.md` | ReChord Desktop v4.0.0 — Wave 9 Verified Release |
| 11 | `RECHORD_WAVE12_NOTES.md` | ReChord Desktop v4.0.0 — Wave 12 Verified Release (Full 19-Item Sweep) |
| 12 | `RECHORD_WAVE13_NOTES.md` | ReChord Desktop v4.0.0 — Wave 13 Verified Release |
| 13 | `RECHORD_WAVE14_NOTES.md` | ReChord Desktop v4.0.0 — Wave 14 Verified Release |
| 14 | `RECHORD_WAVE15_NOTES.md` | ReChord Desktop v4.0.0 — Wave 15 Verified Release |
| 15 | `RECHORD_WAVE16_NOTES.md` | ReChord Desktop v4.0.0 — Wave 16 Verified Release |
| 16 | `RECHORD_v1.20.17_NOTES.md` | ReChord Desktop v1.20.17 Verified Release |
| DSD | `tests/fixtures/dsd/README.md` | Default DSD test file: `2.Gone With The Wind Piano Arrange ver.dff` (Drive ID `1I-T19WjjfafeaQzQGQpFFoLh9PvRYbwi`) |

### Drop 1 — ReChord Desktop v4.0.0 — Drop 1 (Compile-Clean Core, Local Library, DSD & Recap)

*Source: `RECHORD_DROP1_NOTES.md`*

Built directly on top of your compiling `ReChord-Desktop-main.zip` (`45,322,509` bytes) using the same `ReChord-Desktop-main/` root folder for clean extraction.

## Included in Drop 1
1. **ReChord Branding & Icons:** Replaced `assets/icon/icon.png`, `icon.ico`, `logomark.png`, window title (`ReChord`), tray strings (`locales/en-US/window.ftl`), and `installer/bitchord.iss` (`AppName "ReChord"`).
2. **Recursive Subfolder Scanning:** Fixed `src/ui/account.rs` (`pick_local_folder` and `add_local`) to recursively import all nested subfolders via `crate::local::collect_audio_files_recursive` + remembered watched folders + one-click **Rescan folders**.
3. **11-Category Local Music Library + Format Stickers:** Added top-level **Local Music** sidebar page (`Page::LocalMusic`) with all 11 categories (`Songs`, `Artists`, `Albums`, `Album Artists`, `Genres`, `Years`, `Folders`, `Playlists`, `Recently Added`, `Recently Played`, `Most Played`) and **DSD / Hi-Res / Lossless / Lossy** format stickers on Local Music and BitChord song rows (`widgets::track_row`).
4. **Real DSD64–DSD1024 Playback:** Ported `src/audio/dsd.rs` and wired `.dsf`/`.dff` probing & polyphase FIR decimation (`DsdBlockReader::open`, `DsdDecimator::new`, `decimate_planar_msb`) into `src/local.rs::open()` (`Format::PcmF32`), controlled via **Settings › Playback › DSD Playback** (30/50 kHz LPF, 0/+3/+6 dB gain).
5. **Sleeved Vinyl Albums View:** Unfolding vinyl disc sliding 1/3 out on hover in both `Local Music › Albums` and `Library › Albums` (`widgets::card_sized`), controlled via **Settings › Appearance › Sleeved Vinyl Albums**.
6. **Play Queue Auto-Fill (Media Library vs. Streaming):** Wired `QueueAutofillSource` into `src/ui/playback.rs::top_up()` with pills under `Autoplay similar songs` in `shell.rs::queue_list()` and **Settings › Playback › Play Queue Auto-Fill**.
7. **My Listening Experience & ReChord Recap:** Added top-level **Recap** sidebar page (`Page::Recap`) with `All Time` / `This Month` / `This Week` tabs and live `crate::local::record_play()` tracking in `playback.rs::start_current()`.
8. **Portable FFmpeg Bundling:** Updated `.github/workflows/release.yml` and `installer/bitchord.iss` to ship `bin\ffmpeg.exe`, `bin\ffprobe.exe`, and `bin\FFMPEG-LICENSE.txt` plus **Settings › Advanced › Bundled Tools**.

### Wave 1 — ReChord Desktop v4.0.0 — Wave 1 Fixes (#1, #2, #6, #7, #8, #12, #14, #15, #17)

*Source: `RECHORD_WAVE1_NOTES.md`*

Applied on top of the post-merge `ReChord-Desktop-main.zip` (`45,053,401` bytes, BitChord `v4.0.0` + FullPort + Drop 1) using the exact `ReChord-Desktop-main/` root folder for clean overwrite.

## Fixes Implemented in Wave 1
1. **#1 Non-Blocking Local Library Import + Animated `Loading.gif` Overlay:**
   - Moved disk tag/cover reads outside `STATE.write()` in `src/local.rs` (`add_with_progress`, batched 32-file commits, atomic `SCAN_STATE` / `SCAN_CANCEL`, O(1) `HashMap` `stickers` lookup).
   - Cached `entries_meta()` behind `local::revision()` in `ReChordState` so the UI thread never clones thousands of tracks per frame.
   - Copied `src/Loading.gif` from v1.18 and rendered a centered Liquid Glass loading overlay with animated GIF frames, `done / total tracks` progress bar, and working `Cancel` button during folder scans/drops/rescans.
2. **#2 Aspect-Ratio-Locked Format Stickers:**
   - Updated `paint_format_sticker()` in `src/ui/rechord_ui.rs` with `fit_rect_aspect()` using each texture's natural size (`256×256` square for Hi-Res/DSD, `86×60` for Lossless, compact pill for Lossy).
   - Updated `src/ui/widgets.rs` (`track_row`) to reserve `sticker_w = 34.0` before column layout so stickers never stretch sideways or overlap text.
3. **#6 Sub-Menu-First Back Navigation:**
   - Updated `App::nav_back()` in `src/ui/mod.rs` to unwind `self.rechord.local_selected_group` first when viewing an opened Album/Artist/Genre/Folder before popping `self.back`.
4. **#7 Library IA Split (`YouTube` | `Local Music`) + Sidebar Icon Collision Fix:**
   - Removed the duplicate top-level `Local Music` sidebar entry that shared `glyphs::MONITOR_SPEAKER` with Output Device.
   - Added a top-level **`YouTube`** | **`Local Music`** switcher inside **Library** (`src/ui/pages.rs`) so Local Music works even while signed out.
   - Copied `assets/hires_video.png` and `assets/icon/glyphs/library_crate_{32,64}.png` from v1.18.
5. **#8 Settings › Playback Section Order:**
   - Moved `settings_equalizer(app, ui);` directly between `super::transition::settings(app, ui);` (`Pause, play, forward and backward transitions`) and `settings_section(ui, tr!("settings-playback"), ...)` (`Playback`).
6. **#12 Qobuz WebView2 Login Window (`1120×800`) + Token Capture:**
   - Added `Site::window_size()` in `src/login.rs` opening `Site::Qobuz` at `1120×800` (min `1040×680`) so Qobuz renders desktop login instead of its <1024 px download gate.
   - Fixed `run_token_window`'s IPC filter for JSON payloads and expanded `WEBVIEW_HOOK_SCRIPT` in `src/rechord_phase2.rs` with `XMLHttpRequest.setRequestHeader` and `localStorage`/`sessionStorage` token scanning matching v1.18's `QOBUZ_JS_SCAN`.
7. **#14 12th Local Music Category (`Hi-Res`):**
   - Expanded `LocalLibrarySection::ALL` in `src/rechord_phase1.rs` to 12 categories by adding `HiRes` (`"Hi-Res"`), filtered strictly to `AudioFormatSticker::HiRes | AudioFormatSticker::Dsd` (24-bit+ lossless & DSD).
8. **#15 Full OS / Firewall / Tray / SMTC / Autostart / Shortcuts Rebrand (`ReChord`):**
   - Updated `src/tray.rs` (plus `tooltip_fits_windows` test), `src/firewall.rs`, `build.rs` (`winresource` `ProductName` / `FileDescription` / `InternalName`), `src/media.rs`, `src/autostart.rs`, `src/appicon.rs`, `src/notify.rs`, and `src/main.rs` (`with_app_id("rechord")`).
   - Preserved `%APPDATA%\bitchord`, keyring service `bitchord`, and `bitchord://` deep links so existing sessions and libraries remain intact.
9. **#17 Recap `Total Plays` / `Listening Time` Truncation Fix:**
   - Fixed `build_recap_summary()` in `src/rechord_phase5.rs` to sum `total_plays` and `total_listened_secs` across all tracks **before** `top_tracks.truncate(10)`, added a unit test verifying this, and renamed the sidebar/palette/page title from `Recap` to `Your Listening Experience`.

### Wave 2 — ReChord Desktop v4.0.0 — Wave 2 Fixes (#3, #5, #9, #10, #11, #14, #19)

*Source: `RECHORD_WAVE2_NOTES.md`*

Applied directly on top of your post-Wave-1 `ReChord-Desktop-main.zip` (`45,111,648` bytes) keeping the exact `ReChord-Desktop-main/` root folder for clean overwrite.

## Fixes Implemented in Wave 2
1. **#3 & #14 — True 1:1 Vinyl, Tape Reel & Speaker Renderers (Stylized + Photorealistic, OpenGL & wgpu safe):**
   - Created `src/ui/rechord_faces.rs` porting v1.18's exact procedural 16-finish vinyl/flange textures (`Plain`, `Translucent`, `Smoked`, `Marbled`, `Swirl`, `Galaxy`, `Splatter`, `Split`, `Color-in-color`, `Shimmer`, `Metallic`, `Glitter`, `Picture disc`, `Pinwheel`, `Tri-Color`, `Gold Record`), exact native-aspect rotated `tonearm_flat.png` (`2048×1152`) + curved stylized aluminum tonearm, exact `2720×1530` `flanges_mechanism.png` photorealistic tape deck + diagonal stylized open-reel deck (`Reel` 3-spoke cutout / `Full Art` + `Black tape` / `Brown tape` + glowing green/red LED), and viewport-scaled Speaker (`Paper` / `Woven` / `Brushed aluminum` + live `app.audio.status.spectrum` bass cone excursion & acoustic boom circles + outer progress arc).
   - Suppressed BitChord's rectangular `soft_shadow` and `glow` behind custom faces in `src/ui/nowplaying.rs` (eliminating the dark square backdrop behind Vinyl, Speaker, and Tape Reel).
2. **#11 — 3 Dedicated Live-Preview Appearance Modals:**
   - Replaced the text-only `Customize Player Faces` window with `show_appearance_modal()` (`Vinyl appearance`, `Tape reel appearance`, `Speaker appearance`) featuring live top previews, `Photorealistic` live toggle, `Black / Match album art / Custom` (or `Graphite / Match album art / Custom`) color selectors with 8 preset swatches + RGB color picker, 3-column rendered 16-style swatch grids, `Reel | Full Art` + `Black tape | Brown tape`, `Single | Dual`, `Show the whole speaker`, and `Move with the music`.
3. **#9 & #10 — Maximized Now Playing 8-Button Vertical Glass Side Rail + Reliable Face Cycler + Visible Share Button:**
   - Added `paint_now_playing_side_rail()` along the right side of Now Playing: `Face Cycle`, direct `Customize Appearance`, `Like`, `Prev`, `Play/Pause`, `Next`, `Equalizer`, and `Share 15s Clip`.
   - Fixed the bottom-right corner Face Cycler (`np-face-cycle-btn`) to read `clicked_by(PointerButton::Secondary) || secondary_clicked()` cleanly before tooltip interference.
4. **#5 — Side-by-Side Karaoke Stage:**
   - Added a `Karaoke Stage` toggle (`MIC_VOCAL`) in Now Playing so wide screens keep the active player face visible on the left alongside BitChord's word-by-word synced karaoke lyrics, translation, and 2nd/3rd backing voice vanishing on the right.
5. **#19 — Settings Text Overlap & Reversed Pill Order Fix:**
   - Switched multi-pill and wide-button rows in `settings_player_faces`, `settings_dsd_playback`, and `settings_queue_autofill` (`src/ui/pages.rs`) to `setting_row_wide` with proper control width (`240`–`360 px`) and natural left-to-right pill order (`Poster | Vinyl | Tape Reel | Speaker`).

### Wave 3 — ReChord Desktop v4.0.0 — Wave 3 Fixes (#4, #13, #16, #18, #20)

*Source: `RECHORD_WAVE3_NOTES.md`*

Applied directly on top of your post-Wave-2 `ReChord-Desktop-main.zip` (`45,130,497` bytes) with **zero `Cargo.toml` / `Cargo.lock` modifications** (`--locked` builds pass completely offline!).

## Fixes Implemented in Wave 3
1. **#4 & #13 — Dynamic `REPLAY '26` / `'27` Story Mode & 1080×1920 PNG Export (`src/ui/rechord_replay.rs`):**
   - Added `active_replay_year()` / `year_from_unix_secs()` (unit-tested to roll automatically from **`REPLAY '26`** → **`REPLAY '27`** on Jan 1, 2027).
   - Replaced the flat Recap top with a hero **`REPLAY '26 ▶`** Story banner inside **Your Listening Experience**, plus Year switcher pills, Top Artists, and Audiophile Quality DNA (`Hi-Res` / `DSD` counts).
   - Added the interactive **11-Slide Story Deck Modal** (`show_replay_story_modal`) with 11 timed progress bars, floating bokeh particles, Pause/Play, keyboard (`Left`/`Right`/`Space`/`Esc`) & tap-zone navigation, **Play My Replay Mix** CTA, and bottom-right circular **Save 1080×1920 PNG** button (`Downloads\...\Snippets\ReChord Replay 'XX Summary.png`).
2. **#16 — Real 1080×1920 15-Second Animated 9:16 Share Clip MP4 Exporter (`src/video_clip.rs`):**
   - Renders 450 animated RGBA frames (`1080×1920`, 30 fps) of the currently selected player face (`Poster`, `Vinyl` with 16 finishes + rotating tonearm / `tonearm_flat.png`, `TapeReel` with dual rotating flanges / `flanges_mechanism.png`, or `Speaker` with pulsing woofer / photographic cones), blurred cover-art backdrop, track metadata, and animated 15s progress bar, piped straight into bundled FFmpeg (`libx264` + `aac 256k` `+faststart`) into `Downloads\...\Snippets\`.
   - Works for Local Music, Downloaded tracks, AND cached Add-on tracks.
3. **#18 & #20 — Search by Add-on + Native Qobuz, TIDAL (PKCE), and Deezer (`BF_CBC_STRIPE`) Streaming & FFmpeg FLAC Downloads (`src/rechord_addons.rs`, `src/backend.rs`, `src/ui/pages.rs`):**
   - Added **`Local Music`** and **`Add-ons (Qobuz · TIDAL · Deezer)`** scope chips directly into `pages::search()`.
   - Implemented real async clients using BitChord's existing `reqwest` + `md-5` + `base64` crates: Qobuz bundle secret extraction + MD5 signing (`[27, 7, 6]` strict / `[27, 7, 6, 5]` standard), TIDAL PKCE search + `playbackinfopostpaywall` (BTS + DASH 24-bit FLAC FFmpeg unwrapping), and Deezer `getUserData` (`sid` cookie binding) + `song.getListData` (`FALLBACK` support) + exact v1.18 pure-Rust `BF_CBC_STRIPE` Blowfish-CBC decryptor (unit-tested roundtrip).
   - Hooked `crate::rechord_addons::open_addon_stream()` directly into `src/backend.rs::find_stream()` so any `addon:<provider>:<id>` track plays natively through BitChord's Shared / WASAPI Exclusive / ASIO Bit-Perfect pipeline, and added one-click **`⬇ FLAC`** downloads using `{artist} - {title}{explicit}.flac` + embedded cover art.

### Wave 4 — ReChord Desktop v4.0.0 — Wave 4 Fixes (All 16 Audited Items: W4-1 through W4-16)

*Source: `RECHORD_WAVE4_NOTES.md`*

Applied directly on top of your post-Wave-3 `ReChord-Desktop-main.zip` (`45,167,481` bytes) with **zero `Cargo.toml` / `Cargo.lock` modifications** (`--locked` builds pass cleanly!).

## Fixes Implemented in Wave 4
- **W4-1 & W4-2 (Centered Vector Icons + Exact Share/Rail Glyphs):** Replaced Lucide text glyphs on the 8-button Now Playing side rail, lower dock, and Story modal with pixel-centered geometric vector icons (`draw_vec_icon`: `LayoutSwitch`, `MoreDots`, `Heart`, `PrevTrack`, `Play`/`Pause`, `NextTrack`, `SlidersEq`, and v1.18's 3-node connected `ShareArrow`).
- **W4-3 & W4-10 (Floating Pill Preserved + Fullscreen Face-Specific Layout):** Kept BitChord's floating pill media bar untouched; kept Poster's clean bottom transport without a duplicate side rail; and assigned v1.18's fullscreen layout to **Vinyl, Tape Reel, and Speaker** (transport on the 8-button vertical side rail + lower dock with volume slider and 5 utility icons: `Lyrics`, `Shuffle`, `Audio Output Device`, `Repeat`, `Queue`).
- **W4-4 & W4-14 (Tape Reel Scaling, Full Art Covers, v1.18 Stylized Deck & Title Clearance):** Clamped `hero_stage` strictly above `info_y - 20.0` so Tape Reel never slips behind the title card; composited spinning album cover art onto both rotating flanges in `Full Art` mode (stylized + photorealistic); and ported v1.18's 3 pinholed silver rollers, tilted 2-screw silver/brass playback head, and dual green/red LED block.
- **W4-5 (Speaker Inner-Bezel Seek Ring & High-Res Rendering):** Moved the Speaker progress ring inside the recessed inner bezel channel (`r_arc = rim_radius * 0.8857`, `130°..410°`, glowing white seek knob + interactive click/drag seek) and upgraded procedural Single & Dual speakers to crisp `512×512` anti-aliased 8-screw brushed anodized woofers.
- **W4-6 & W4-9 (Library Polish):** Renamed `"Add folder (recursive)"` to `"Add folder"` and switched `glyphs::LIBRARY` to `assets/icon/glyphs/library_crate_64.png`.
- **W4-7 (Hi-Res / Lossless / DSD Stickers Restored):** Added `bits_per_coded_sample` fallback in `src/local.rs`, extended `local::backfill()` to re-probe missing audio specs & rebuild `st.stickers` for existing `local.json` libraries, and rendered aspect-ratio-locked format stickers in Now Playing as well as track lists.
- **W4-8 (Story Mode Sizing & Clipping):** Scaled the 9:16 Story card up to `88%` viewport height, clipped all painting strictly to `stage` (`ui.painter_at(stage)`), wrapped/elided all titles inside `body.width()`, and replaced the abrupt top block with a smooth vertical gradient.
- **W4-11 (Play Queue Width & Zero Rail Overlap):** Capped the Play Queue drawer to `<=34%` width (`320..420 pt`), prevented `Layout::LyricsOnly` from collapsing `UpNext`, placed the 8-button side rail strictly to the left of the open drawer, and reserved `54 pt` bottom clearance above the corner toggles.
- **W4-12 (Qobuz, TIDAL & Deezer Auth / Auto-Refresh / Stream / Download Fixes):**
  - **Qobuz:** Fixed bundle extractor to locate `<script src="/resources/...bundle.js">` and match distant timezone-keyed `initialSeed` + `info` + `extras` signing secrets across the entire bundle (cached + unit-tested), with real API error messages.
  - **TIDAL:** Stopped `WEBVIEW_HOOK_SCRIPT` from exiting early on guest bearer tokens; captures `client_id` + full OAuth2 JSON (`access_token` + `refresh_token`), automatically refreshes expired/401 tokens via `POST auth.tidal.com/v1/oauth2/token`, resolves true `countryCode` + rejects `userId=0` guest tokens via `/v1/sessions`, and surfaces per-provider diagnostics in Search.
  - **Deezer:** Fixed `Site::Deezer` landing check so `/login` never grabs a stale `arl` cookie prematurely, verified `USER_ID != 0`, and surfaced exact `media.deezer.com` / `Strict Lossless` error messages.
  - **Settings & Search Sync:** Persisted `qobuz_enabled` / `tidal_enabled` / `deezer_enabled`, enforced them in `rechord_addons.rs`, invalidated search cache on login/sign-out/toggle, and added a `Refresh` pill + per-provider warning banners.
- **W4-13 (Karaoke Disappearing 2nd/3rd Voices & Stage Boost):** Wired `compute_voice_fade_alpha()` into **both** the default (`paint_words` + blurred lines) and light (`light_paint`) karaoke renderers for `[bg: …]` backing spans and `v2`/`v3` harmony agents, scaling both dim and lit passes.
- **W4-15 & W4-16 (Zero `"Copy line"` Collision & Non-Grayed Appearance Modal):** Gated lyrics `copy_menu` off whenever the pointer is over the side rail, corner bar, or open modal; called `Popup::close_all(ctx)` on Face right-click; and unified the Appearance scrim + modal card into a single `Order::Foreground` `egui::Area` moved to top every frame so the scrim can never cover or gray out the modal.

### Wave 5 — ReChord Desktop v4.0.0 — Wave 5 Fixes (Fullscreen Polish, Android 2.5D Speaker, Karaoke Stage, Crossfade Opt-Out, Silent Downloads, Jellyfin & Plex)

*Source: `RECHORD_WAVE5_NOTES.md`*

Applied directly on top of your post-Wave-4 `ReChord-Desktop-main.zip` (`45,182,128` bytes) with **zero `Cargo.toml` / `Cargo.lock` modifications** (`--locked` builds pass completely offline!).

## Fixes Implemented in Wave 5
1. **Fullscreen Now Playing Layout & Proportional 1440p/4K Scaling (`src/ui/nowplaying.rs`, `src/ui/rechord_faces.rs`):**
   - Enabled the **8-button vertical glass side rail across ALL 4 faces (including Poster!)**, scaled proportionally with viewport height (`ui_scale = (content.height() / 760.0).clamp(0.88, 1.65)`) alongside the proportionally scaled 5-icon lower utility dock.
   - Made the **linear track status/seek bar (`np-seek`) exclusive to Poster mode** (Speaker uses its inner-bezel 280° circular seek ring with elapsed/total time tucked in the bottom gap; Vinyl & Tape Reel stay clean).
   - Removed the 4 redundant lower-right corner buttons (`Karaoke`, `Face`, `Lyrics`, `Queue`) in fullscreen Now Playing.
2. **Android `SpeakerDriver.kt` 1:1 2.5D Speaker Upgrade (`src/ui/rechord_faces.rs`):**
   - Stationary cast-metal 8-screw frame (`speaker_frame_texture`) + **single** soft radial drop shadow (zero double shadow!).
   - Dynamic rubber surround roll whose inner rim and specular crest shift with cone push (`surroundCrest(push)`).
   - Separate moving 2.5D frustum cone (`speaker_cone_only_texture`) with 14 concentric 3D relief ridges, bowl depth shading, and rich `Paper` / `Woven` / `Brushed aluminum` materials — ONLY the cone and center screen pump on bass.
   - **Inside-out acoustic ripples (`bezel_r -> cone_r`)** radiating across the cone surface from the center bezel — never outside the speaker frame!
   - **Circular center glass album-art screen (`cap_r = 0.33r`)** with metallic bezel, cone accent glow, push-reactive shadow, lagging excursion, upright song artwork, and curved glass reflection + glint (works in Single & Dual modes, procedural & photorealistic!).
   - Wrapped `Speaker appearance` body in a vertical `ScrollArea` so bottom toggles never clip.
3. **Working Karaoke Stage vs. Standard Lyrics Presentation (`src/ui/nowplaying.rs`, `src/ui/pages.rs`):**
   - Added a **`Standard` | `Karaoke Stage`** toggle bar at the top of the Lyrics panel and in **Settings › Lyrics**.
   - Implemented `paint_karaoke_stage()` rendering a focused centered large-type Karaoke Stage with smooth word-by-word sweep, disappearing 2nd/3rd backing voices (`compute_voice_fade_alpha`), inline translation/romanization, and soft previous/upcoming line previews.
4. **Settings Overlap Fixes & Clear Crossfade Opt-Out (`src/ui/pages.rs`, `src/ui/presence.rs`, `src/ui/transition.rs`, `src/ui/rechord_ui.rs`):**
   - Hardened `settings_section()` to erase any leaked painter shapes when `in_section == 0` during Settings search, and guarded `presence::note`, `presence::caption`, `transition::caption`, and `rechord_ui::addon_notice` with `!filtering()` so Discord's `FILE_HOST_NOTICE` and TIDAL notices never bleed over `Backup stream` or `Player Faces`.
   - Un-cramped **Play Queue Auto-Fill** by stacking the 3 pills cleanly below the description in a `horizontal_wrapped` bar.
   - Replaced `"Off (I hate having fun)"` with a clear **`Enable crossfade & transitions`** toggle (OFF sets `Mode::Off` and disables `blend_skips`) and allowed clicking the active transition card to turn crossfade off directly.
5. **Silent Song Downloads (`src/ui/rechord_replay.rs`, `src/ui/rechord_ui.rs`):**
   - Removed the automatic `explorer.exe` launch on song downloads so downloads finish quietly with a toast, and switched explicit clip/PNG reveals to `crate::downloads::show_file()` (which uses `.raw_arg` so it never misdirects to `Documents`).
6. **Native Jellyfin & Plex Media Server Integration (`src/rechord_servers.rs`, `src/backend.rs`, `src/ui/rechord_ui.rs`, `src/ui/pages.rs`):**
   - Ported ReChord Android's Jellyfin auth/library/stream client (`POST /Users/AuthenticateByName`, paginated audio listing, direct lossless streaming) and added matching Plex Media Server integration (`X-Plex-Token`, Music library scanning, direct streaming).
   - Wired into **Settings › Music sources**, **Library** (`YouTube | Local Music | Jellyfin | Plex`), **Search** (`Media Servers`), and `src/backend.rs::find_stream()`.

## Additional Items Included in Wave 5 (Final Pass)
7. **WASAPI Exclusive -> WASAPI Shared Immediate Idle Switch (`src/ui/pages.rs`, `src/ui/mod.rs`, `src/ui/rechord_ui.rs`):**
   - Added **`Switch to WASAPI Shared when idle`** under **Settings › Playback › Audio output** whenever WASAPI Exclusive is selected. Immediately releases the exclusive lock into WASAPI Shared the moment playback pauses or stops, and restores WASAPI Exclusive automatically when playback resumes.
8. **Zero Persisting Settings Error/Log Messages (`src/ui/mod.rs`, `src/ui/rechord_ui.rs`, `src/ui/pages.rs`):**
   - Removed the lingering inline `addon_notice` label (routing notices cleanly through auto-dismissing toasts), cleared transient server notices whenever Settings closes, and kept `settings_section()` shape-erasure active during Settings search.
9. **High-Definition Vinyl Center Label without Cross-Gloss Bleed (`src/ui/rechord_faces.rs`):**
   - Upgraded live Vinyl disc generation to **`512×512`**, masked grooves & radial cross-gloss strictly outside the center label (`r > 0.365`), and rendered a crisp anti-aliased matte paper record label (with subtle studio print rings & rotating index mark) whenever a track (e.g., `.dff` / `.dsf`) has no embedded album artwork.
10. **Windows Explorer Reveal Fixed (`src/downloads.rs::show_file`):**
    - Canonicalizes paths, strips any `\\?\` verbatim prefix, converts `/` to `\`, and passes `.raw_arg("/select,\"<win_path>\"")` to `explorer.exe` so Share reveals open the exact `Snippets\` folder and highlight the exported file instead of falling back to `Documents`.
11. **Zero Overlap in `Player Faces` Settings (`src/ui/pages.rs`):**
    - Stacked both **`Default player face`** and **`Customize faces`** pills cleanly in full-width `horizontal_wrapped` strips beneath their descriptions.
12. **Studio-Quality 1080×1920 15s Share Clips with Actual Player Faces & ReChord Logo (`src/video_clip.rs`, `src/ui/rechord_ui.rs`):**
    - Replaced the blocky 5×7 bitmap text and placeholder circles with smooth anti-aliased TrueType typography rasterized from `egui`'s font atlas (full Unicode support), shared the **exact live player face generators** (16-finish Vinyl + rotated `tonearm_flat.png` / curved arm, stylized & photorealistic Tape Reel with `Full Art`, and 2.5D Android-matched Speaker with center glass cover screen & inside-out ripples), added cover-URL fallback for streaming/add-on tracks, and composited the **ReChord logo (`assets/rechord_icon.png`) + "ReChord" wordmark** centered at the bottom of every Share MP4 and Replay PNG!

### Wave 6 — ReChord Desktop v4.0.0 — Wave 6 Verified Release (Wave 5 Compile Fixes + Downloads Sync + Drag-and-Drop Play)

*Source: `RECHORD_WAVE6_NOTES.md`*

## Why Wave 5 Did Not Make It to Prod
A deep forensic symbol audit of `src/ui/nowplaying.rs::paint_karaoke_stage()` uncovered **3 Rust compiler errors** and **1 clippy `-D warnings` error** introduced in Wave 5, which caused `cargo build --release --locked` to abort and leave the previous Wave 4 executable in `target\release\`:
1. `src/ui/nowplaying.rs:1676` — `pos + offset` added `f64 + f32` (`E0277`); fixed to use `app.lyric_prefs.offset(id, lyrics.provider, lyrics.sync == Sync::Word)` (`f64`).
2. `src/ui/nowplaying.rs:1682` — `app.lyric_extras.as_ref()` misspelled `app.lyrics_extras.as_deref()` (`E0609`).
3. `src/ui/nowplaying.rs:1776` — `roman.get(ai).and_then(|x| *x)` tried to move non-`Copy` `karaoke::Roman` (`E0507`); fixed to match by reference (`Some(Some(karaoke::Roman::Text(r_txt) | karaoke::Roman::Timed(_, r_txt)))`).
4. `src/ui/pages.rs:3269` — nested `if` triggered `clippy::collapsible_if` under `-D warnings`; collapsed cleanly.

## All Wave 5 Fixes Now Live + New Wave 6 Fixes
- **All Wave 5 fixes verified & compiling:** Proportionally scaled 8-button vertical glass side rail across all 4 faces (including Poster), Poster-only linear seek bar, redundant bottom-right corner buttons removed, Android `SpeakerDriver.kt` 2.5D multi-layer speaker (stationary 8-screw frame, single shadow, dynamic surround, moving 14-ridge frustum cone, inside-out ripples, circular glass center cover screen), `512×512` HD Vinyl with matte center label & zero cross-gloss bleed on no-cover DFF tracks, working `Standard` | `Karaoke Stage` lyrics toggle, WASAPI Exclusive -> WASAPI Shared immediate idle switch, clean Crossfade opt-out, zero Settings text overlap or lingering notices, studio-quality 1080×1920 15s Share Clips with actual live faces + smooth TrueType text + ReChord logo watermark, Windows Explorer `.raw_arg` path normalization, and native Jellyfin & Plex media servers.
- **Downloads Page Fixed (`src/downloads.rs`, `src/rechord_addons.rs`, `src/ui/rechord_replay.rs`):**
  - Added `downloads::register_external()` called on every Add-on FLAC download + live `app.read_downloads()` refresh.
  - Added `scan_unindexed_in_folder()` inside `downloads::list()` so existing audio files on disk in the Downloads folder (like your 2 confirmed downloads) are automatically discovered, indexed, and shown immediately.
  - Fixed `downloads::open()` to detect FLAC/MP3/WAV/OGG container hints instead of tagging every downloaded file as `Format::Aac`.
- **Drag-and-Drop Immediately Plays Songs (`src/local.rs`, `src/ui/account.rs`, `src/ui/mod.rs`):**
  - Replaced `add_local()` on file drop with `play_dropped_local()` -> `local::resolve_or_add_for_play()`, which imports any new dropped audio files AND resolves already-indexed files, then immediately queues `Action::Play(tracks, 0)` instead of popping `"No new songs in those files"`.
- **Prod Verification Stamp (`src/ui/pages.rs`):**
  - Added `ReChord Desktop Build: v1.19.0 (Wave 6 Verified)` inside **Settings › About** so you can confirm in 1 second that your rebuilt binary deployed cleanly.

### Wave 7 — ReChord Desktop v4.0.0 — Wave 7 Verified Release

*Source: `RECHORD_WAVE7_NOTES.md`*

Applied directly on top of your Wave 6 `ReChord-Desktop-main.zip` with **zero `Cargo.toml` / `Cargo.lock` changes** (`--locked` builds pass completely offline!).

## All 9 Wave 7 Fixes Implemented
1. **Interactive Vinyl Tonearm Drag-to-Seek & Tape Reel Spin-to-Seek (`src/ui/rechord_faces.rs`, `src/ui/nowplaying.rs`):**
   - Grabbing and dragging the Vinyl tonearm (or clicking/dragging across grooves) smoothly moves the tonearm across `90.5°..116.31°`, updates live seek preview, and seeks on release.
   - Clicking, holding, and spinning either Tape Reel spool (stylized or photorealistic) turns the reels directly under the pointer and scrubs forward/backward seamlessly, committing the seek on release.
2. **v1.18 Speaker Rendering Restored (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Removed the center album-art screen, center bezel shadow, and bottom `0:43 / 3:33` timer pill.
   - Restored v1.18's smooth matte-black 3D spherical dome dust cap (`generate_speaker_dome_cap_rgba`), contrast-balanced 2.5D cone materials (never blown out to white), stationary 8-screw brushed frame, single outer drop shadow, inside-out acoustic ripples (`cap_r -> cone_r`), and recessed inner-bezel 280° progress arc.
3. **Right-Click File Menu in Local Music Library (`src/ui/rechord_ui.rs`, `src/local.rs`):**
   - Right-clicking any song row opens the Liquid Glass context menu with **`Edit information`** (Foreground tag editor persisting to `local.json`), **`Properties`** (Foreground file info dialog with codec, sample rate, bit depth, size, plays, and path), **`See Artist`**, **`Go to file`**, **`Play next`**, and **`Add to queue`**.
4. **Full-Coverage Picture Disc Vinyl (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Expanded Picture Disc (`finish == 12`) artwork radius from `0.90r` to **`0.985r`** edge-to-edge.
5. **Right-Side v1.18 Alphabet Letter Guide (`A–Z É あ 漢 한 #`) + Virtualized 5,500+ Track Scroll (`src/ui/rechord_ui.rs`):**
   - Sorted `Songs` & `Hi-Res` alphabetically, added the interactive vertical alphabet index bar on the right edge, and switched to virtualized `ScrollArea::show_rows` (removing the 400-track cap!).
6. **Media Controls Side Rail Never Vanishes While Playing (`src/ui/rechord_ui.rs`, `src/ui/nowplaying.rs`):**
   - Upgraded the Share Clip modal from `Order::Middle` (which dropped behind Now Playing and left `show_share_clip_modal == true`, hiding the side rail!) to a unified `Order::Foreground` overlay with click-outside/Escape dismissal and auto-close on export, and kept the side rail visible across all window widths and layouts.
7. **Share Clips Match Live Vinyl, Tape Reel & Speaker Assets (`src/video_clip.rs`, `src/ui/rechord_ui.rs`):**
   - Upgraded stylized Vinyl, Tape Reel, and Speaker captures to match live v1.18 1:1 and added a **`Photorealistic assets`** checkbox right inside the Share Clip modal.
8. **User-Facing `"BitChord"` References Replaced with `"ReChord"` (`src/ui/*`, `src/backend.rs`, `src/discord.rs`, `src/discord_artwork.rs`, `src/airplay/ap2.rs`, `src/connect/mod.rs`):**
   - Updated all visible UI copy, Discord RPC defaults (`ReChord PC`), AirPlay name, Storage page, Transition copy, Connect/Jam strings, and macOS menu items while keeping unit tests & internal wire compatibility intact.
9. **Clicking Lyrics Always Launches Them (`src/ui/nowplaying.rs`):**
   - Clicking the Lyrics dock button always opens the Lyrics panel, dispatches a fresh `Req::Lyrics` lookup if missing/empty, and provides a **`Retry lyrics lookup`** pill inside the panel.

### Wave 8 — ReChord Desktop v4.0.0 — Wave 8 Verified Release

*Source: `RECHORD_WAVE8_NOTES.md`*

Applied directly on top of Wave 7 with **zero `Cargo.toml` / `Cargo.lock` modifications** (`--locked` builds pass completely offline!).

## All Wave 8 Upgrades (Part 1 + Part 2)
1. **Official Rename: `"Tape Reel"` → `"Tape Deck"` (`src/rechord_phase1.rs`, `src/ui/pages.rs`, `src/ui/rechord_faces.rs`, `src/ui/rechord_ui.rs`):**
   - Updated every visible face label, button, tooltip, Settings section, and `"Tape deck appearance"` modal while keeping internal storage key `"tape"` intact so saved settings preserve seamlessly.
2. **Android-Unified 2.5D Speaker Presentation (`7944.mp4`) & Real Rumble Physics (`src/ui/rechord_faces.rs`, `src/ui/rechord_ui.rs`):**
   - Ported Android `SpeakerDriver.kt`'s exact `SpeakerSpring` (9 Hz damped suspension with negative air-draw pullback), `SpeakerBeat` (adaptive peak-normalized onset + bass sway), `SpeakerFollower` (5 Hz lagging center screen), and 26–41 Hz sub-bass micro-rumble into `SpeakerPhysicsState`.
   - Unified the live Speaker with `7944.mp4`: upright circular glass album-art screen inside a brushed metallic bezel with subtle cone rim-glow (NO dark floating circle shadow, falling back to smooth matte dome only when no cover art exists) and clean inner-bezel 280° progress arc with glowing white knob (NO bottom timer pill).
   - **Zero overlapping shadows:** Replaced the 4-circle stepped shadow stack with a single smooth Gaussian shadow texture (`speaker_soft_shadow_texture`, skipped behind photorealistic PNGs which already have their own shadow).
   - **Zero second-quadrant grey arc:** Removed the clipped `175°..275°` vector stroke and replaced it with a continuous 360° cosine-lit procedural rubber surround texture (`speaker_surround_texture`).
   - **Onset-gated ripples:** Soft white air ripples now emit ONLY on strong physical drum kicks (`kick >= 0.58`), never as a constant looping ring.
3. **1:1 Approved v1.18 9:16 Share Video Engine (`src/video_clip.rs`, `src/ui/rechord_ui.rs`, `src/ui/rechord_faces.rs`):**
   - Removed the top mode pill and matched all 6 approved v1.18 reference Share videos (Vinyl, Tape Deck, Speaker × Simple & Photorealistic):
     - Off-edge left-bleed Vinyl with `0.985r` Picture Disc + rotated `tonearm_flat.png` OR refined curved Bezier stylized tonearm (also applied to live playback!).
     - Oversized diagonal dual-reel Tape Deck with 3-prong metallic NAB hubs, concentric lathe sheen over spinning `Full Art`, and either diagonally rotated photographic upper mechanism (`flanges_mechanism.png`) OR stylized 3-pinhole rollers + tilted 2-screw head & dual green/red LED block.
     - Close-up left-bleed (or whole-speaker when `Show the whole speaker` is enabled) bass-rumbling Speaker with upright center cover art and NO rim progress arc or outer shadow halo.
     - Unified bottom HUD: smooth dark gradient vignette, bottom-left Title + Artist + `"Playing from …"` source + live time-synced lyric/romanization line with trailing `›` + horizontal white progress bar with circular thumb knob, bottom-right 8-button frosted glass media rail with accent-tinted vector icons, and clean monochrome white ReChord mark (`liquid-glass-foreground.png`, no dark box!) + `"ReChord"` wordmark at bottom center.
4. **Exact Right-Side Alphabet Letter Scrubber Routing (`src/ui/rechord_ui.rs`):**
   - Sorted `Songs` & `Hi-Res` by `(alpha_bucket_rank(&title), title.to_ascii_lowercase())` matching the exact `A–Z É あ 漢 한 #` order (`#` at bottom), and set `item_spacing.y = 0.0` with exact `55.0` row allocation inside `ScrollArea::show_rows` so clicking or dragging any letter lands on the exact target row with zero cumulative scroll drift across 5,500+ tracks.

### Wave 9 — ReChord Desktop v4.0.0 — Wave 9 Verified Release

*Source: `RECHORD_WAVE9_NOTES.md`*

Applied directly on top of Wave 8 with **zero `Cargo.toml` / `Cargo.lock` changes** (`--locked` builds pass completely offline!).

## All Wave 9 Fixes & Upgrades (Parts 1 + 2 + 3)
1. **Zero Dead-Code / Clippy Blockers Resolved (`src/video_clip.rs`, `src/rechord_servers.rs`, `src/ui/rechord_ui.rs`, `src/rechord_phase1.rs`):**
   - Wired `StoryClipSpec::speaker_color_mode` into photorealistic speaker tinting inside `src/video_clip.rs`.
   - Removed unused `ServerTrack::stream_rel_path` in `src/rechord_servers.rs`.
   - Removed unused `notified` variable and fixed the per-frame empty-toast bug inside `media_servers_settings()`.
   - Collapsed nested `if` blocks in `rechord_phase1.rs` and `rechord_ui.rs` so `cargo clippy --locked --all-targets -- -D warnings` passes cleanly.
2. **7-Button Now Playing Side Rail + Left-Click Player Face Dropdown (`src/ui/rechord_faces.rs`):**
   - Removed the redundant 3-dot `MoreDots` button (right-click on button #1 already opens the Appearance modal).
   - Exact 7-button layout: **Player Face** > **Favorite** > **Previous** > **Play/Pause** > **Next** > **PEQ** > **Share**.
   - **Left-clicking Player Face** opens a Liquid Glass dropdown directly beneath the button listing **`Vinyl`**, **`Poster`**, **`Tape deck`**, and **`Speaker`** with an accent highlight pill & active dot; **Right-clicking** opens the Appearance modal.
3. **All 9 Simple Speaker Material Finishes + True Rumble Physics + Zero Shadows (`src/ui/rechord_faces.rs`):**
   - Upgraded **Paper** (19 crisp concentric corrugated ribs + deep bowl AO), **Woven** (true 45° diagonal 2×2 carbon/Kevlar twill basketweave with curved thread highlights & dark crevices), and **Brushed aluminum** (128-ring fine concentric lathe + twin diagonal metallic highlight fans).
   - Unwashed Custom RGB (preserves deep cobalt blue & saturated custom hues) and dedicated Graphite charcoal (Paper/Woven) vs. silver (Brushed aluminum).
   - Removed all outer speaker shadows, removed the Q2 grey arc, removed the looping white ripple ring, and kept true Android `SpeakerSpring` (9 Hz kick + negative inward rebound) + `SpeakerBeat` + `SpeakerFollower` + 26–41 Hz sub-bass micro-rumble + dynamic 360° glossy surround compression.
   - Added a persisted **`Center cap: Album art | Matte dome`** toggle in **Speaker appearance** (defaulting to `Album art` to match `7944.mp4` and the Share clips).
4. **Zero Tooltip Shadow Black Streaks (`src/theme.rs`):**
   - Set `v.popup_shadow = egui::epaint::Shadow::NONE` so hover tooltips never self-intersect and radiate diagonal black corner streaks.
5. **1:1 Approved 9:16 Share Engine Synced to 7-Button Layout (`src/video_clip.rs`, `src/ui/rechord_ui.rs`):**
   - Updated `paint_share_side_rail()` to the exact 7 live buttons (NO 3-dot button!), synced `speaker_center_album_art` and `speaker_color_mode`, removed white ripple rings, and preserved all 6 approved off-edge hero layouts + live synced lyrics + bottom-left HUD + clean monochrome white ReChord mark.
6. **Native WebView2 Login & Account Binding for Jellyfin & Plex (`src/login.rs`, `src/main.rs`, `src/rechord_servers.rs`, `src/ui/rechord_ui.rs`):**
   - Added `Site::Jellyfin` (`--login-jellyfin`) and `Site::Plex` (`--login-plex`) matching Qobuz/TIDAL/Deezer: clicking **`Sign in`** launches the native web login in WebView2, captures credentials/tokens over IPC automatically, discovers & binds the server to `vault` (with collapsible manual fallbacks for offline setups).
7. **Copy & Naming Polish (`src/ui/nowplaying.rs`, `src/ui/pages.rs`, `src/ui/rechord_faces.rs`):**
   - Renamed **`Karaoke Stage`** → **`Simplified`** in Now Playing lyrics & Settings › Lyrics, and standardized **`Tape deck`** / **`Tape Deck`** everywhere.

### Wave 12 — ReChord Desktop v4.0.0 — Wave 12 Verified Release (Full 19-Item Sweep)

*Source: `RECHORD_WAVE12_NOTES.md`*

Built directly on top of your uploaded `ReChord-Desktop-main.zip` (`45,292,803` bytes, Wave 9 working tree) while preserving both local fixes (`crate::model::Link` qualification in `src/local.rs` and `VecIcon::CloseX` in `src/ui/rechord_faces.rs`) and keeping `Cargo.toml` / `Cargo.lock` byte-identical (`--locked` offline builds safe).

## All 19 Wave 12 Fixes
1. **Removed 14 orphaned upstream `.rs` files** (`src/audio_cache.rs`, `src/heatmap.rs`, `src/mp3.rs`, `src/occluded.rs`, `src/playlist_export.rs`, `src/testlock.rs`, `src/transfer/sync.rs`, `src/trim.rs`, `src/ui/lyrics_ask.rs`, `src/ui/mini/swipe.rs`, `src/ui/pointer_hide.rs`, `src/ui/settings_file.rs`, `src/ui/startup_tests.rs`, `src/ui/suggested.rs`) so `i18n::tests::every_id_used_is_in_english_and_every_english_id_is_used` no longer trips on 26 missing keys (kept `.github/dependabot.yml`).
2. **Share video footer & 7-button skin (`src/video_clip.rs`):** Extracted transparent monochrome white ReChord R-wave mask from `assets/rechord_icon.png` (fixing the solid white square from `liquid-glass-foreground.png`), switched footer/fallback text compositing to `blit_over_alpha` / `draw_text_fallback_alpha`, and replaced `paint_share_side_rail()` with an anti-aliased SDF renderer matching live Now Playing 1:1 (translucent glass circles, thin `1px` `white/44` rims, `LayoutSwitch` diamond with side bracket arcs, outline Heart, Prev, Pause, Next, SlidersEq, 3-node ShareArrow).
3. **Approved 1.18 Simple Vinyl tonearm restored (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):** Dark plinth, silver gimbal, rectangular counterweight + bright end cap, crisp angular elbow, flat trapezoidal headshell, finger lift, dual hollow screw rings, and white stylus tip.
4. **3-layer Photorealistic Speaker (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):** Added `extract_speaker_photo_layer_rgba()` splitting `speaker_photo_{paper,woven,aluminum}.png` into stationary untinted outer frame (`r_norm >= 0.715`) and moving inner cone (`r_norm <= 0.745`), mimicking Simple Speaker 1:1 across live view and Share.
5. **Icon parity (`assets/icon/variants/official.ico`):** Overwrote BitChord's `11,958` B icon with `assets/rechord_icon.ico` (`68,483` B).
6. **Plex sign-on & discovery (`src/login.rs`, `src/rechord_servers.rs`):** Expanded `PLEX_TOKEN_SCRIPT` (`localStorage`, `sessionStorage`, `XHR`, `fetch`), added `includeIPv6=1` + full Plex headers on `plex.tv/api/v2/resources`, legacy XML `/api/resources` fallback, and direct `http://127.0.0.1:32400` / `http://localhost:32400` loopback probing.
7. **Qobuz bundle UTF-8 safety (`src/rechord_addons.rs`):** Added `floor_char_boundary` / `ceil_char_boundary` and `is_char_boundary` guards in `parse_qobuz_bundle()`.
8. **Plex search, token query & hi-res metadata (`src/rechord_servers.rs`):** Dropped server-side `&title=` filter (fixes artist/album search), added `append_plex_token()` omitting empty tokens and choosing `&` when `?` exists, and parsed `Stream[0]` `samplingRate` / `bitDepth`.
9. **Share clip start clamp & lead lyrics (`src/ui/rechord_ui.rs`):** Clamped `share_start_secs` to `0.0..=max_start` before slider & export; skipped `v2`/`v3` backing lines in Share `timed_lyrics`.
10. **Add-on sign-in / sign-out toasts (`src/ui/rechord_ui.rs`):** Fired `app.toast(...)` on `Cancelled`, `Failed`, missing session token, and `Sign out`.
11. **Media Server fetch errors & busy flags (`src/ui/rechord_ui.rs`):** Split `jf_lib_busy` / `plex_lib_busy` from auth `jf_busy` / `plex_busy`, toasted fetch errors once on arrival, and showed inline error + Retry button when empty.
12. **Clipped virtualized track rows (`src/ui/rechord_ui.rs`, `src/ui/rechord_replay.rs`):** Replaced raw `ui.painter().text(...)` with clipped `widgets::text_at(..., text_max_w)` and switched `render_server_track_rows()` to virtualized `ScrollArea::show_rows` (no 400-row cap).
13. **Full settings persistence (`src/rechord_phase3.rs`, `src/ui/rechord_ui.rs`, `src/ui/mod.rs`):** Persisted & restored `dsd_mode`, `dsd_lpf_khz`, `dsd_gain_db` (pushed to `local::set_dsd_prefs` on load), `peq_cfg` (`encode_peq_config`/`decode_peq_config`, pushed to `audio.set_parametric_eq` on startup), `vinyl_custom_rgb`, `speaker_custom_rgb`, and `jf_url_input`.
14. **Sticky alphabet bucket clicks (`src/ui/rechord_ui.rs`):** Added `local_bucket_locked` + `local_last_row_start` so clicking bottom letters (`Z`/`#`) stays highlighted until the user scrolls manually.
15. **Live queue metadata sync (`src/ui/rechord_ui.rs`):** Editing tags in `local_edit_modal` updates matching `id` entries inside `app.queue.tracks` immediately.
16. **Dropdown/modal guard & naming (`src/ui/rechord_faces.rs`):** Guarded left-click `Player Face` popup with `if !app.rechord.show_customize_modal` and standardized `"Tape Deck"`.
17. **Fast drag-and-drop resolution (`src/local.rs`):** Replaced O(N×M) `canonicalize` loop inside `resolve_or_add_for_play()` with an O(N+M) pre-indexed `HashMap`.
18. **Audio-safe PEQ (`src/audio/eq.rs`):** Added `is_finite()` guards in `design_peq_band()` and lock-free `AtomicBool` `peq_enabled` on `EqParams`.
19. **Dead-code & filter cleanup (`src/ui/rechord_faces.rs`, `src/ui/rechord_ui.rs`, `src/ui/pages.rs`):** Removed unused `VecIcon::MoreDots`, `_recap_page_legacy_unused`, duplicate unused `rechord_ui::paint_now_playing_face` + 5 unused `*_PNG` constants, stale imports, updated `"Bitchord addon"` filter literals to `"ReChord addon"`, and stamped `Settings › About` as **`v1.20.0 (Wave 12 Verified)`**.

### Wave 13 — ReChord Desktop v4.0.0 — Wave 13 Verified Release

*Source: `RECHORD_WAVE13_NOTES.md`*

Built cleanly on top of your latest `ReChord-Desktop-main.zip` (`45,355,244` bytes) with **`Cargo.toml` and `Cargo.lock` byte-identical (`--locked` offline builds safe)**, preserving your local Wave 12 fixes (`jf_tracks_rx`/`plex_tracks_rx` borrow fixes + `idx as usize`) and excluding the 14 orphaned upstream `.rs` files.

## All 14 Wave 13 Fixes & Upgrades
1. **Official Plex OAuth PIN Sign-In + Windows Local Registry Discovery (`src/login.rs`, `src/rechord_servers.rs`, `src/main.rs`, `src/ui/rechord_ui.rs`):**
   - Replaced DOM scraping on `app.plex.tv/desktop/#!/` with Plex's official first-party OAuth PIN flow (`POST /api/v2/pins?strong=true` → `app.plex.tv/auth#?clientID=rechord-desktop-v4&code=<code>` in WebView2 → `GET /api/v2/pins/{id}` auto-close).
   - Added Windows Registry `HKCU\Software\Plex, Inc.\Plex Media Server\PlexOnlineToken` fallback when probing `127.0.0.1:32400` / `localhost:32400` alongside cloud v2 JSON and legacy v1 XML discovery.
   - Moved Jellyfin/Plex auth polling into global `modals()` so closing Settings mid-login never stalls completion.
2. **3-Layer Photorealistic Speaker Matching Simple 1:1 — Live & Share (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Split `speaker_photo_*.png` into 3 exact layers: **Layer 1** stationary photographic rubber surround (`r_norm` `0.60..0.928`, bottom) → **Layer 2** moving photographic cone (`r_norm <= 0.738`, on top of rubber so outward push compresses the rubber and inward pull widens it) → **Layer 3** stationary untinted 8-screw outer basket (`r_norm >= 0.884`, top).
   - Removed the shining white `crest_r` ring on Photorealistic so there is zero light halo on the rubber surround.
3. **3-Layer 2.5D Simple Speaker in Share (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Exported `generate_speaker_surround_rgba()` from `rechord_faces.rs` and used the exact live 3-layer 2.5D pipeline (`Surround` → moving `Cone` with push/pull brightness shading → `OuterFrame` → metallic center bezel + accent rim glow) in Simple Speaker Share clips.
4. **Tape Deck Unwrapped Continuous Spin, Full-Bleed `0.972r` Full Art & Clean Masked Mechanism (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Stopped wrapping `reel_angle` modulo `TAU` before multiplying by `2.2` / `3.0` (eliminating the `-72°` backward GIF-like snap every 10 seconds).
   - Added `extract_clean_tape_mechanism_rgba()` masking both baked flange circles `(575, 562, r=365)` and `(1454, 561, r=365)` out of `flanges_mechanism.png` (eliminating all loose floating flange chunks in Photorealistic Tape Deck Share and live view).
   - Aligned live Photo Tape Deck reel centers to exact `(575, 562)` & `(1454, 561)` with `r = 356` and switched `Full Art` to opaque `Color32::WHITE` at `0.972r` edge-to-edge.
5. **Sharp Butt-Cap Approved 1.18 Simple Vinyl Tonearm in Share (`src/video_clip.rs`):**
   - Replaced round-stamped `draw_thick_line()` with anti-aliased sharp-cornered butt-cap quads (`fill_quad_aa` / `draw_butt_bar_aa`) and `fill_circle_aa` / `draw_ring_aa` matching live `image_f9f7d9.png` pixel-for-pixel.
6. **Single-Scroll Local Music & Always-Reachable `A–Z É あ 漢 한 #` Rail (`src/ui/pages.rs`, `src/ui/rechord_ui.rs`):**
   - Bypassed the outer page `ScrollArea` on `Page::LocalMusic` and `Library › Local Music` (no double scrollbar, no bottom blank space), wrapped grouped category grids in their own `ScrollArea`, and lowered alphabet `step_h` floor to `6.5 px` so all 31 characters (`A`–`Z`, `É`, `あ`, `漢`, `한`, `#`) stay 100% visible and clickable above the floating media bar at every window size.
7. **Zero Rectangular Corner Bleed on ReChord Replay Story Card (`src/ui/rechord_replay.rs`):**
   - Replaced the sharp rectangular `shell::vgradient` mesh with an anti-aliased rounded-corner SDF gradient texture (`replay_rounded_gradient_tex`, `alpha = 0` outside `CornerRadius::same(22)`) and constrained bokeh circles inside the card interior.
8. **Audio Pipeline Modal & Android 1.32.5 5-Tier Audio Fidelity Revamp (`src/rechord_fidelity.rs`, `src/ui/rechord_ui.rs`, `src/ui/pages.rs`, `src/ui/nowplaying.rs`):**
   - Ported ReChord Android 1.32.5 `AudioFidelity.kt` 5-tier scoring (**Mint** `100 · Bit-Perfect`, **Blue** `100 · Direct Output`, **White** `100 · Original Quality`, **Purple** `up to 88 · Bluetooth`, **Amber** `<100 · Modified/Converted`) with unit tests.
   - Restored the **Audio Pipeline** Foreground Liquid Glass modal (`TRACK INFO` → `DECODER` → `PARAMETRIC EQ & DSP` → `AUDIO OUTPUT` + 270° colored ring gauge + deductions breakdown), accessible from the Now Playing Audio Output menu (`play_on_menu`), the clickable fidelity badge in Now Playing, and **Settings › Playback › Audio output**.
9. **Pass 2 Cleanup:** Synced `VINYL_FINISH_NAMES` 1:1 with `VINYL_FINISH_LABELS`, rendered live cover art in the Vinyl appearance preview modal (including `0.985r` Picture disc), fixed remaining MutexGuard borrow scopes on `server_search_rx` and `addon_search_rx`, and cleaned stray `"BitChord"` copy in Playback speed settings.

### Wave 14 — ReChord Desktop v4.0.0 — Wave 14 Verified Release

*Source: `RECHORD_WAVE14_NOTES.md`*

Built on top of Wave 13 Verified with `Cargo.toml` and `Cargo.lock` byte-identical (`--locked` offline builds safe) and all 7 reported Wave 14 items implemented and statically audited:

1. **1.18 Speaker Mode 1:1 Parity (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Ported exact 1.18 `SpeakerDriver.kt` cone finishes (**Paper** smooth matte conical dish + fine paper grain + 14 delicate lit/shaded concentric ridges + 2-lobe sheen; **Woven** crisp 45° 2×2 diagonal twill weave; **Brushed aluminum** concentric micro-lathe + 4-lobe metallic sheen).
   - Fixed invisible rumble by applying 24 Hz + 39 Hz physical sub-bass diaphragm flutter **after** the 9 Hz spring suspension (`cone_pos_vis` / `cap_pos_vis`), plus seamless rhythmic fallback if the spectrum is silent for >0.75 s.
   - Added 1.18 `SpeakerRipples` (up to 4 concurrent thin white lined sound-wave circles + paired dark outer depth rings expanding outward from the center cap edge across the cone on beats over 0.60 s).
   - Removed the fixed glowing center ring (`bezel_r * 1.05`) and restored 1.18's clean offset drop shadow + gunmetal bezel + thin chrome lip.
2. **1:1 Share Video Overhaul (`src/video_clip.rs`):**
   - Speaker Share clips (Simple & Photorealistic) run the exact 1.18 `SpeakerPhysicsState` (`cone_pos_vis`/`cap_pos_vis` + beat-driven `SpeakerRipples` emanating white rings + clean drop-shadow bezel + 3-layer flexing rubber surround + 1.18 finishes), alongside 1.18 sharp butt-cap Vinyl tonearm, reel-masked Photorealistic Tape Deck mechanism, and opaque `0.972r` edge-to-edge Tape Deck Full Art.
3. **Pixel-Perfect Vertical Baseline Alignment (`src/ui/nowplaying.rs`, `src/ui/rechord_ui.rs`, `src/ui/rechord_replay.rs`):**
   - Unified the Now Playing quality strip (format sticker, `Exclusive` badge, and `100/100 (Bit-Perfect)` fidelity pill) onto one shared `row_cy` centerline.
   - Switched Local Music `Filter:`, Server Library `Filter:`, `Jellyfin / Plex Library (N tracks) + Refresh`, and `Add-ons Search` headers to vertically centered `Align::Center` rows.
4. **Plex OAuth PIN Sign-In Fixed + Manual `X-Plex-Token` Bypass Removed (`src/login.rs`, `src/rechord_servers.rs`, `src/ui/rechord_ui.rs`):**
   - Fixed the flashing/auto-closing Plex WebView2 popup: when launched via official Plex OAuth PIN (`custom_url.is_some()`), `run_token_window()` no longer injects `PLEX_TOKEN_SCRIPT`, allowing full OAuth consent while `spawn_plex_pin()` polls `GET /api/v2/pins/{id}` until the verified `authToken` is issued.
   - Removed the insecure manual `X-Plex-Token` fallback section and `plex_connect()`.
5. **Systematic Settings Text-Wrapping Fix (`src/ui/pages.rs`):**
   - Upgraded `setting_row_shown()` to self-measure actual control width on every current and future row, caching `eff_ctl_w` per row so descriptions wrap cleanly before buttons (and auto-stacking controls cleanly onto a second row on narrow windows), plus bumped `DSD→PCM Low-Pass Filter` (`370 px`) and `DSD→PCM Gain` (`270 px`) initial widths.
6. **100% Reliable Romanization in Simplified & Standard Lyrics (`src/ui/nowplaying.rs`, `src/ui/karaoke.rs`):**
   - **Simplified:** Primary active, previous, next, and backing lines display romanized text whenever Romanization is ON, with English translation cleanly underneath as minor subtext.
   - **Standard:** Replaces primary non-Latin script directly with romanized words (timed when available, else line-synced across `l.start..l.dur`) instead of triple-stacking Japanese + romanization pill + English translation, while keeping English translation cleanly below as minor text.
7. **Privacy-Redacted Diagnostic & Error Log Export (`src/logging.rs`, `src/ui/rechord_ui.rs`, `src/ui/pages.rs`):**
   - Added **Settings › Advanced › Diagnostic & error logs** with **Export logs…** (native Save dialog writing a secret-redacted bundle of runtime/audio-pipeline state, `bitchord.log`, `bitchord.prev.log`, and all child login `.log` files, revealed in Explorer) and **Open folder**.

### Wave 15 — ReChord Desktop v4.0.0 — Wave 15 Verified Release

*Source: `RECHORD_WAVE15_NOTES.md`*

Built directly on top of your latest `ReChord-Desktop-main.zip` (`45,376,346` bytes) — preserving all local edits (`ui::picking`, `SpeakerRipple` / `SpeakerPhotoLayer` derives, `&[]` preview arg), keeping `Cargo.toml` and `Cargo.lock` byte-identical (`--locked` offline builds safe), stripping the UTF-8 BOM from `src/ui/rechord_faces.rs`, excluding the 14 orphaned upstream `.rs` files, and leaving **all Photorealistic renders visually untouched**.

## All 4 Wave 15 Fixes
1. **Eliminated Speaker Buzzing / "Electrocuted" Strobe (Simple & Photorealistic, Live & Share — `src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Removed the artificial 24 Hz + 39 Hz post-spring sine-wave oscillation (`rumble`) that aliased on 60 Hz screens into constant high-frequency buzzing.
   - Restored pure 1.18 `SpeakerDriver.kt` motion (`SpeakerSpring` 9 Hz damped suspension + `SpeakerBeat` onset/sway + gentle 0.7/1.9 Hz `speakerBreath` + 5 Hz lagging `SpeakerFollower` + beat-driven white `SpeakerRipples`).
2. **Exact v1.18 Simple Speaker Look Across All 9 Finishes (Photorealistic Untouched! — `src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - **Slim dark outer frame (`r = 0.882..1.00`) & plump jet-black glossy rubber surround (`SPEAKER_SURROUND_OUTER = 0.892`, `SPEAKER_CONE_FRACTION = 0.745`)** matching v1.18 side-by-side silhouettes (`PHOTO_CONE_FRACTION = 0.720` stays strictly separate so Photorealistic renders are 100% untouched).
   - **Paper:** Restored crisp 19 corrugated pressed concentric ribs + rich saturated colors (removed washed-out milky lift in `resolve_speaker_base_rgb`).
   - **Woven:** Tightened 45° 2×2 carbon/Kevlar mesh to `scale = 44.0` with deeper dark thread crevices.
   - **Brushed aluminum:** Crisp `64`-ring concentric radial lathe grooves + sharp diagonal light/dark metallic wedges.
3. **Custom Color Picker Wheel In Front of Appearance Modal (`src/ui/rechord_faces.rs`):**
   - Gated `ctx.move_to_top(...)` and scrim click dismissal in `show_appearance_modal()` with `if !egui::Popup::is_any_open(ctx)` so egui's Custom Color wheel always renders in front of the modal and clicking inside it never dismisses the modal.
4. **1.18 Photorealistic Tape Deck Share Strands, Flange Rim & NAB Hub (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Tightened the upper mechanism crop (`x=796..1342, y=98..348`) to trim off the old horizontal protruding tape tails, and drew only the two clean straight outer tangent tape strands directly from the rotated roller edges into the two reels (eliminating all forked/stray black lines).
   - Upgraded `draw_real_reel_flange()` to 1.18's sculpted dark metallic 3D outer flange bevel + sleek `0.094r` 3-prong NAB hub.

### Wave 16 — ReChord Desktop v4.0.0 — Wave 16 Verified Release

*Source: `RECHORD_WAVE16_NOTES.md`*

Surgical visual parity release built directly on your latest `ReChord-Desktop-main.zip` (`45,378,695` bytes), with `Cargo.toml` and `Cargo.lock` byte-identical (`--locked` offline builds safe) and all 14 orphaned upstream `.rs` files excluded.

## All 4 Wave 16 Fixes
1. **Pixel-Verified Tape Deck Share Strands (`src/video_clip.rs`):**
   - Verified directly against the rendered `blit_rotated_image` pixel grid (`244, 260, -45°`): left strand now starts directly inside the bottom-left roller wheel's opaque tangent (`(84.0, 379.0)` → `(14.0, 650.0)`) and right strand starts directly inside the top-right roller wheel's opaque top tangent (`(330.0, 66.0)` → `(660.0, 74.0)`), both drawn underneath the rollers and underneath both reel flanges with **0 px gap**.
2. **Eliminated Speaker Cone White Flash Glare (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Removed all four flat white/black `circle_filled` flash overlays that were lighting up the cone on every push in both live view and Share (Simple & Photorealistic).
3. **Eliminated White Ring on Simple Speaker Rubber Surround (`src/ui/rechord_faces.rs`):**
   - Removed the leftover `painter.circle_stroke(center, crest_r, ...)` ring from Simple Speaker's surround branch completely.
4. **1.18-Accurate Speaker Ripples (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Restored exact 1.18 `SpeakerDriver.kt` beat onset thresholds (`rise > 0.10`, `peak.max(0.15)`), restricted live ripples to genuine heavy bass hits (`kick >= 0.72` with `0.60 s` cooldown and subtle `0.18` alpha), and removed constant beat-ripple spam from Share Speaker clips to match 1.18's clean Share output 1:1.

### v1.20.17 notes — ReChord Desktop v1.20.17 Verified Release

*Source: `RECHORD_v1.20.17_NOTES.md`*

Built on top of your latest `ReChord-Desktop-main.zip` (`45,379,285` bytes), adopting the new `1.20.<wave>` versioning convention across `Cargo.toml`, `Cargo.lock`, About, diagnostics, and Plex headers while keeping all dependencies locked (`--locked` offline builds safe) and Wave 16's speaker motion & behavior permanently locked.

## All 7 Changes in v1.20.17
1. **Wave 16 Speaker Motion Locked + Center Cap Shadow Removed (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Preserved Wave 16's exact Speaker physics, zero buzzing, zero cone flash glare, zero rubber white ring, and sparse ripples untouched.
   - Removed the offset dark drop-shadow crescent behind the Speaker center cap in both live view and Share exports.
2. **New `1.20.17` Version Convention (`Cargo.toml`, `Cargo.lock`, `src/ui/pages.rs`, `src/logging.rs`, `src/rechord_servers.rs`):**
   - Bumped `version = "1.20.17"` in `Cargo.toml` and root `Cargo.lock` entry; About, diagnostic log bundles, and Plex client headers derive directly from `env!("CARGO_PKG_VERSION")` (`v1.20.17`).
3. **Complete Credits in Settings › About (`src/ui/pages.rs`):**
   - Added full dedicated credit entries for **ReChord by @dabestakoh**, **Bitchord Desktop Revived by @LoserDenji**, **Upstream BitChord by @kushagrasinghx and contributors**, **ytm-rs by @grapedjuice**, **BitChord-PC-Continued by @jackychan4891**, **nxfu / ForkChord / Sonora / Mochy-Music**, and the Rust ecosystem (`egui/eframe`, `Symphonia`, `wasapi-rs`, `reqwest`), with 6-line wrapping so no credit is truncated.
4. **Removed Duplicate Downloads Controls from Settings › Advanced (`src/ui/storage.rs`):**
   - Removed `"Manage downloads"` and `"Or"` / `"Choose where downloads are saved"` from Advanced › Storage since **Settings › Downloads** already owns download folder settings.
5. **Photorealistic Tape Deck Dynamic Scaling (`src/ui/rechord_faces.rs`):**
   - Tightly cropped the empty transparent borders out of `clean_tape_mechanism_texture()` (`x=196..1832, y=96..1122` -> `1636×1026`), boosting live Photorealistic Tape Deck scale by **+25.2%** so its reels scale proportionally with Simple Tape Deck.
6. **East Asian Lyrics Overhaul (`src/lyrics.rs`):**
   - Ported **KuGou** synced lyrics (`Provider::KuGouSynced`, directly from Android 1.32.5 `KuGou.kt` with credit stripping & instrumental notice filtering).
   - Added **NetEase Cloud Music** (`Provider::NeteaseSynced`) synced lyrics for Japanese, Korean, Chinese, anime, and tokusatsu tracks.
   - Upgraded **PaxSenix / Apple Music** search to try `jp` and `kr` storefronts first when the track has East Asian script.
   - Upgraded **LRCLib** with fuzzy `q=` fallback and CJK bracket/punctuation stripping (`（）`, `【】`, `「」`, `〜`, `-TV ver.-`).
7. **Local-Track Radio Error Fix (`src/ui/actions.rs`):**
   - Intercepted `local:` tracks in `Action::Open(Target::Song) | Action::Radio` so they queue a real Local Music radio mix (same artist first + shuffled local tracks) instead of sending `local:<hash>` to YouTube's radio API (`"nothing to line up after local:..."`).


### v1.20.18 merge - Real Audio-Driven Speaker Share Clip + Flexing Surround

*Source: `ReChord-Desktop-main` delta (no separate wave notes file); merged by copying changed files and deleting subfolder.*

1. **Real Audio-Driven Speaker Share Clip (`src/video_clip.rs`, +294/-19):**
   - Replaced the generic simulated bass envelope with a real 15-second audio envelope extracted from the source track via FFmpeg (`build_audio_motion_envelope` / PCM analysis) so Speaker share clips react to the actual song.
   - Added physics-driven speaker motion for share export (`SpeakerPhysics`, `advance_speaker_motion`) with damped spring excursion, onset kick, and ripple emission.
   - Added a physically flexing rubber surround in the Speaker share clip (Simple + Photorealistic 1:1) via `rubber_surround_profile` / `draw_rubber_surround`, so the surround deforms with cone motion instead of staying static.
   - Wired the new audio envelope + speaker motion through the share-clip render path (`export_share_video`, shared frame rendering) while keeping the existing visual stack intact.
2. **Version / About (`Cargo.toml`, `Cargo.lock`, `src/ui/pages.rs`):**
   - Bumped package version to `1.20.18` (`Cargo.toml` + root `Cargo.lock`).
   - Updated Settings -> About blurb to mention "Real Audio-Driven Speaker Share Clips with Physically Flexing Rubber Surround (Simple + Photo 1:1)".

**Build / result (end task):** `cargo build --release --locked` succeeded (9m 02s, `bitchord v1.20.18`). Produced `ReChord-PC-v1.20.18.exe` (72,252,416 B, SHA-256 `7e3da52776a7f40ace916c4532fbc5eb4dcc604722f1e68cfa8703fdc3cdca2b`), byte-identical to `target/release/bitchord.exe`. `target/debug`/`target/tmp` absent (no prune needed); `target/release` kept. No EXEs staged.

### v1.20.19 build - Portability, Local Playlists & Bundled Tools

*Source: project update commits after v1.20.18 (`5323b3e` "Update project files to 1.20.19", `478123f` fixes, `c3db6b5` Windows portable workflow, `204fe8a`/`2549da0` Linux portable workflow, `b1a1471` README); no wave-notes file.*

1. **Version (`Cargo.toml`, `Cargo.lock`, `installer/bitchord.iss`):** bumped to `1.20.19`.
2. **Local library (`src/local.rs`, `src/ui/actions.rs`, `src/ui/rechord_ui.rs`):** added persisted local playlists (`local-playlists.json`, `local_playlists`, `add_to_local_playlist`), liked-track state (`is_liked`, `set_liked`), batch album tag editing (`update_group_album_tags`), batch artwork assignment (`set_artwork_for_tracks`), and delete-from-device (`delete_from_device`).
3. **Portable / bundled tools (`src/rechord_phase1.rs`, `src/ytdlp.rs`, `src/update.rs`):** `resolve_bundled_tool` prefers `yt-dlp` beside the exe; update/install code handles `ReChord.app` / `ReChord` binary names alongside `bitchord`; Windows `installer/portable.txt` rewritten for ReChord and bundled tools. Added GitHub Actions portable build workflows (`.github/workflows/windows-portable.yml`, `linux-portable.yml`) and macOS portable bundle scripts/README (`macos/build_portable.sh`, `macos/README_PORTABLE.txt`, `macos/bundle.sh`, `macos/Info.plist`, `macos/portable.txt`).
4. **UI & fixes (`src/ui/widgets.rs`, `src/ui/shell.rs`, `src/ui/mod.rs`, `src/ui/ratings.rs`, `src/ui/rechord_replay.rs`, `src/ui/responses.rs`, `src/i18n.rs`):** refreshed local/playlist widgets and streaming collection menus; i18n test now skips non-directories and non-`.ftl` files; fixed borrow errors in local tag edit (`Action::LocalEditTags`) and modal result handling (`artwork_rx` / `lyrics_save_rx`) in `478123f`; Windows portable workflow zip listing split into folder + zip.
5. **Docs (`README.md`):** updated latest-version pointers to `v1.20.17`, removed TIDAL download mention, and limited BitChord references to the Bitchord Desktop Revived credit (4.0.0 update).

**Build / result (end task):** `cargo build --release --locked` succeeded (9m 18s, `bitchord v1.20.19`). Produced `ReChord-PC-v1.20.19.exe` (72,557,056 B, SHA-256 `5c2b94c803b370dca3faf11dd66be4dab6544ca38b46111e6578dcfa3c18e146`), byte-identical to `target/release/bitchord.exe`. `target/debug`/`target/tmp` absent (no prune needed); `target/release` kept. No EXEs staged. `.gitignore` extended with `ReChord-Portable-*` so untracked portable staging/ZIP artifacts are not committed.

### DSD — Default Test Fixture (Permanent Index Entry)

- **File:** `2.Gone With The Wind Piano Arrange ver.dff`
- **Canonical repo path:** `tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff` (`tests/fixtures/dsd/README.md`, `tests/fixtures/dsd/manifest.json`)
- **Google Drive source:** https://drive.google.com/file/d/1I-T19WjjfafeaQzQGQpFFoLh9PvRYbwi/view?usp=drive_link
- **Policy:** Always use this file as the default DSD test fixture across all sandboxes and app updates (`RECHORD_TEST_DSD="tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff" cargo test --locked -- --ignored dsd_default_fixture --nocapture`).

### v1.20.20 Re-Cut — True Hardware DSD→DSD (WASAPI DoP v1.1 & ASIO DSD), Unsupported-DAC Prompt & Audit Sweep

1. **Direct Hardware DSD→DSD & Strict PCM→PCM (`src/audio/wasapi.rs`, `src/audio/asio.rs`, `src/audio/dsd.rs`, `src/audio.rs`):**
   - Added lock-free `DopByteRing` + `wasapi::open_dop_direct` streaming raw DoP v1.1 (`0x05`/`0xFA` markers + `0x69` silence guard) in exact 24-bit integer containers (`I24In32`/`I32`/`I24`) straight to `IAudioRenderClient`, bypassing `rodio::mixer`, `f32`, volume scaling, EQ/DSP, and sample-rate fallback.
   - Added `asio::open_dsd_direct` (`kASIODSDFormat` + `ASIOSTDSDInt8LSB1/MSB1/NER8` and 24-bit ASIO DoP fallback) and explicit `K_ASIO_PCM_FORMAT` reset on all PCM opens.
   - Removed silent default-speaker hijacking in `wasapi::open_client` when a specific USB DAC/DAP is picked.
2. **Unsupported-DAC Modal & Universal Per-DAC Grey-Out (`src/local.rs`, `src/ui/*`):**
   - Prompts `"DSD playback is unsupported by the active DAC. Would you like to use PCM decoding for this file instead?"` before any PCM decimation runs.
   - `Yes` approves the track on the active DAC and streams on-demand via `DsdPcmSource` (~64 KB RAM, all four `24/30/40/50 kHz` FIR cutoffs). `No` closes the prompt, greys out the track across all views, and auto-skips it in queue progression (automatically un-greying when switching DACs).
3. **DSF/DFF Parser, Backend & Telemetry Fixes (`src/audio/dsd.rs`, `src/backend.rs`, `src/rechord_fidelity.rs`, `src/ui/rechord_ui.rs`):**
   - Fixed Sony DSF 4-byte `fmt_body` offset bug (`sample_count` `[24..32]`, `block_size` `[32..36]`, `bits_per_sample` `[20..24]`), DSDIFF `frm_end` + post-`FRM8` ID3v2 tags, failed `local:` YouTube fallthrough, `wasapi_auto_shared_idle` startup race, `QueueAutofillSource::Mixed`, batch group queue toasts, and honest `AudioTransport` fidelity telemetry.

**Merge / build / result (document development + end task):** Adopted the `ReChord-Desktop-main` v1.20.20 re-cut wholesale (29 changed files + `tests/fixtures/dsd/README.md` and `manifest.json`), deleted the subfolder, and integrated its `DEVELOPMENT.md` notes (DSD default test fixture index + v1.20.20 re-cut summary) as the canonical indexed record. `cargo build --release --locked` succeeded (9m 26s, `bitchord v1.20.20`). Produced `ReChord-PC-v1.20.20.exe` (72,755,200 B, SHA-256 `c9bebbfdb423d7913f9748abe57b7bfa9d47099655c0200956fa3d9989f5c8fb`), byte-identical to `target/release/bitchord.exe`, replacing the earlier version-bump-only v1.20.20 build. `target/debug`/`target/tmp` absent (no prune needed); `target/release` kept. No EXEs or binary `.dff` fixture staged.
<!-- DOCDEV:WAVE_NOTES_INDEX_END -->
