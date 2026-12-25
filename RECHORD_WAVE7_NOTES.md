# ReChord Desktop v4.0.0 — Wave 7 Verified Release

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
