# ReChord Desktop v1.14

**Released:** 2026-12-22
**Platform:** Windows 10/11 (64-bit)
**License:** GPL-3.0

ReChord Desktop v1.14 rolls up the v1.11-v1.14 development line into the current
public Windows build. It keeps existing profiles, accounts, add-ons, PEQ presets,
library data and playlists intact: this release does **not** cold-reset user data.

## Highlights

- **Tape reel rebuilt around an exact tangent solver.** The ribbon now follows
  circle-to-circle tangents at the live wound-tape radii, wraps all three guide
  rollers, tucks under the roller rims and reel flanges, and anchors the tape
  head/LED to the solved R2 -> R3 run. Black and brown tape colours, Reel/Full Art
  faces, and matching 9:16 snippet sprites are included.
- **Share story snippets.** A Share action under the Now Playing PEQ control opens
  a 9:16 story-snippet export with per-layout frame styles, source labels, live
  vinyl/tape artwork, and synced metadata/lyrics.
- **OpenGL glass hardening and frame pacing.** The glass renderer gained fixed
  FBO allocations, MSAA-safe blits, a 2-slot `GLsync` fence ring, trilinear
  mipmapped cover uploads, explicit GL teardown, and a 60 Hz glass clock.
- **Library browsing and artwork overhaul.** A right-side letter index now works
  in every Library category except Years, Genres and Playlists; album/artist art
  has a persistent disk cache, startup warm-up, pinned textures and a
  non-dropping upload queue.
- **Themes and shells.** System, Light, Dark and Glass themes are selected from a
  segmented Appearance control; the interface shell is now Windows/Android.
- **Queue and Explorer fixes.** Local-files queue auto-fill is audio-only and runs
  at most once per seed, the auto-fill source is selectable (Local files or
  Streaming), and Explorer reveal handles `\\?\` paths with a 3-second duplicate
  window debounce.

## Tape reel (formerly Cassette)

- Renamed to **Tape reel** in the Vinyl Appearance modal and Settings, with
  **Reel / Full Art** face modes and **Black tape / Brown tape** colour controls.
- `solve_circle_tangent` and `compute_cassette_tape_path` compute the
  supply -> R1 -> R2 -> R3 -> take-up path from tangents at the live wound-tape
  radii, shared by the live Now Playing view and the snippet exporter.
- The ribbon is drawn before the rollers and reels so the strand reads
  continuously and tucks under the roller rims and reel flanges.
- Supply is on the left and take-up on the right across the stylized,
  photorealistic and snippet paths.
- The photorealistic feeder uses exact external tangents to the measured guide
  roller axles and trims the photographed outer stubs.
- Tape head and LED geometry follow the solved R2 -> R3 run.
- Snippet sprites use the live wound radii and selected tape colour.
- Both reels share one exact spin angle.

## Share story snippets

- Share button and ShareArrow icon under the PEQ control in the Now Playing rail.
- 9:16 export with per-layout frame styles and source labels.
- Live vinyl and tape-reel artwork, including the tangent-solved tape path,
  wound-tape radii and black/brown tape colour.
- Snippet exports reveal in Explorer with the exported file highlighted.
- `reveal_in_file_manager` strips the `\\?\` prefix correctly and opens the same
  folder at most once every 3 seconds instead of permanently locking it out.

## Library, Home and artwork

- Right-side letter index in Songs, Videos, Folders, Recently Added, Recently
  Played, Most Played, Albums, Artists and Album Artists; hidden in Years, Genres
  and Playlists. The index groups by first meaningful character, keeps Latin,
  Cyrillic and Greek letters, folds digits and punctuation to `#`, and groups
  East Asian scripts separately.
- Exact-row jumps use the same row pitch as the virtual list; the strip scales
  with the list height and is sized for large displays.
- Persistent art cache at `cache/art/<kind>/<slug>_<hash>.img` for albums,
  artists and playlists, with write-once semantics.
- Startup art warm-up (bounded in-flight loads), pinned on-screen covers/artist
  photos, a deduplicated non-dropping upload queue (8 uploads/frame), and compact
  192 px album-cache PNGs.
- Home is populated from the YouTube Music home feed, in feed order, with
  per-shelf layouts, straplines, play-all, paging and station/Listen Together
  shelves, falling back to local shelves when the feed is unavailable.
- Recommendation entries that match a local library song are replaced by the
  local file before queueing.

## Themes, shells and settings

- Theme is the first Appearance option: **System**, **Light**, **Dark** and
  **Glass** in a segmented slider. Glass forces the animated aurora backdrop;
  Dark uses matte black with a muted silver accent; Light uses a white backdrop
  with light egui chrome and dark custom-painted cards.
- Interface shell is named **Windows / Android**.
- **Music Video Playback** is an ON/OFF switch; the 720p download cap is fixed.
- **Photorealistic playback** is optional: the default look uses the flat
  tonearm and flat tape faces, while the photographic tonearm and
  `flanges_mechanism.png` deck are enabled by the setting.
- Responsive Now Playing layout engine for Vinyl, Poster and Tape reel from
  1024x720 through 4K, with header-safe geometry and disjoint title/control
  bands.
- **Portable storage status** in Settings; `portable.txt` beside the executable
  switches ReChord to a local `data` folder.
- **Select source to auto-fill Play Queue** under Settings > Manage Media
  Library: Local files fills only from the Media Library (same artist, then
  genre, then album, then the rest); Streaming keeps the YouTube Music + local
  mix. Local-files auto-fill filters to Audio tracks and fires at most once per
  seed.

## Playback, queue and discovery

- YouTube Music home feed shelves with per-shelf paging and play-all.
- Replay experience view with animated story slides and PNG export.
- Gapless track advancing, WASAPI Exclusive bit-perfect output, 64-bit
  Peace-compatible PEQ, DAC-aware AutoEQ, spatial audio and the live audio
  pipeline/fidelity view remain available.
- Local-first queue preference for recommendation entries that match a library
  song.
- Snippet/source queue and Explorer fixes listed above.

## Stability, OpenGL and performance

- Fixed the glass FBO left-bound bug that could paint the whole UI into the
  384x216 offscreen texture (black window).
- Fixed the Home icon rendering as a giant X (non-convex polygons replaced by an
  outlined house).
- OpenGL crash-hardening patch:
  - fixed-capacity Tier-0/Tier-1 FBOs with UV scaling to avoid resize churn;
  - `SAMPLE_BUFFERS == 0` and framebuffer-completeness checks before blits;
  - 2-slot `GLsync` frame fence ring (`FrameFenceRing`) to prevent WDDM queue
    buildup and TDR timeouts;
  - `HardwareAcceleration::Preferred`, zero depth/stencil buffers, optional
    `KHR_debug` logging (`RECHORD_GL_DEBUG=1`);
  - trilinear mipmapped cover uploads, `UNPACK_ALIGNMENT = 1`, clean texture
    unbinding, explicit `VinylEngine::destroy()` and post-teardown draw guards;
  - complete GL resource cleanup in `on_exit` and zero-size viewport guards.
- 60 Hz glass clock (`16,666,667 ns` frame lock; 30 FPS unfocused, 4 FPS on
  static tabs, 0 FPS idle) to reduce glass-mode GPU spikes and crashes.
- Rebuilt the Send-safe GL fence wrapper and restored the fence enqueue inside
  the frame update.

## Fixes and polish

- Fixed the v1.11 black-screen regression (FBO bind leak).
- Fixed the Home glyph (giant X).
- Fixed letter-index group offsets and row-pitch drift.
- Fixed dropped cover uploads and disappearing artist photos.
- Fixed the Cassette/Tape reel tape path: no dangling ends, no strand hidden
  behind flanges, no broken left-side roller gap.
- Fixed the tape head/LED position and supply/take-up sides.
- Fixed `reveal_in_file_manager` path prefix handling and Explorer window reuse.
- Fixed Local-files queue auto-fill selecting non-audio items or repeating per
  seed.
- Fixed theme identity mapping so System, Light, Dark and Glass are distinct.
- Fixed dropdown corners (12 px radius), Track Options anchoring beside the
  3-dot button, and the cassette art chip accent.
- Fixed the unescaped-quote strings and spliced match arms inherited from the
  merged trees.

## Build and release

- Version bumped to **1.14.0** in `Cargo.toml` / `Cargo.lock`; `build.rs`
  describes ReChord PC v1.14; window title remains `ReChord PC v1.14`.
- `PRODUCTION_CLEAN_BUILD` remains **103** (no cold reset).
- `cargo test --all-targets`: **46 tests passed**.
- `cargo build --release`: success.
- Release artifact: `ReChord-PC-v1.14.exe` (23,374,336 bytes, SHA-256
  `488D7BF40A96338819D4A5F931697C17FCB1316B87047D364C58B21C4A0A1670`; attached
  to the GitHub release, not committed; `*.exe` stays gitignored).
- The animated spinner asset `src/Loading.gif` is now tracked so a source
  checkout builds without a placeholder.
- Repository cleanup: removed the upstream `site/` website, unused `vendor/`
  crates, upstream BitChord `installer/`/`linux/` packaging and
  `flake.nix`/`flake.lock`, unreferenced `docs/readme/` screenshots, stray
  `OpenGL.rs` and `VID_20261109_100134_708_bsl.mp4`, and unused bundled assets
  (themes, EJS solver, icon variants, unused fonts and glyphs). Tape/cassette
  design references moved to `reference_assets/`.
- The local v1.13 artifact was deleted. The repository and local tree are 1:1
  except the release executable.

## Upgrade notes

- Existing profiles, accounts, add-ons, PEQ presets, library data and playlists
  are preserved; no cold reset is performed.
- The Windows executable is not code-signed. SmartScreen may warn; choose
  **More info -> Run anyway** if you trust the download.
- No installer is required: download `ReChord-PC-v1.14.exe` and run it on
  Windows 10/11.

## Build from source

Requires Rust stable and the Windows toolchain.

```bat
cargo test --all-targets
cargo build --release
```

The output is `target\release\rechord.exe`.
