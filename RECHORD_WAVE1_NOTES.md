# ReChord Desktop v4.0.0 — Wave 1 Fixes (#1, #2, #6, #7, #8, #12, #14, #15, #17)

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
