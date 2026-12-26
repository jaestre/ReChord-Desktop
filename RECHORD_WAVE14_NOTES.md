# ReChord Desktop v4.0.0 — Wave 14 Verified Release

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
