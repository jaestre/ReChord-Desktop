# ReChord Desktop v4.0.0 — Wave 5 Fixes (Fullscreen Polish, Android 2.5D Speaker, Karaoke Stage, Crossfade Opt-Out, Silent Downloads, Jellyfin & Plex)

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
