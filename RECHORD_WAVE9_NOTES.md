# ReChord Desktop v4.0.0 — Wave 9 Verified Release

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
