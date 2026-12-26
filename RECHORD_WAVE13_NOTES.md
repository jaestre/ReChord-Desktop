# ReChord Desktop v4.0.0 — Wave 13 Verified Release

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
