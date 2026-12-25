# ReChord Desktop v4.0.0 — Wave 3 Fixes (#4, #13, #16, #18, #20)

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
