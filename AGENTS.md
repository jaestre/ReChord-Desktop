# Agent guide - ReChord Desktop

ReChord Desktop is the native Windows music player in this repository (Rust + egui).
It is a fork that continues the ReChord desktop line; the full build history lives in
[DEVELOPMENT.md](DEVELOPMENT.md).

## Layout

- `src/` - the application. `main.rs` is the UI host; `lib.rs` and the modules under it
  (`audio`, `library`, `integrations`, `storage`, `ui`, `video`, `voice`, ...) are the
  reusable core.
- `tests/spec_verification.rs` - spec tests (run with `--all-targets`).
- `examples/` - headless probes (`test_room`, `voice_probe`).
- `assets/` - runtime assets embedded at compile time (icon, fonts, Hi-Res badges, vinyl/tape art).
- `reference_assets/` - design references (Android UI PNGs, `Vinyl.zip`, tape/cassette photos and clips).
- `server/` - Cloudflare Worker source for the Listen Together relay.
- `macos/` - macOS `.app` bundling script (Windows is the supported release target).

## Build

```bat
cargo test --all-targets
cargo build --release
```

`src/Loading.gif` is required by `include_bytes!` and is tracked in the repository.

## Ground rules

- Never spawn `powershell`, `pwsh` or `cmd` from `src/` (enforced by a unit test). Helper
  processes go through `hidden_command` with `CREATE_NO_WINDOW`.
- Never weaken the search ambiguity filters, and never relabel AAC as FLAC.
- Keep the vinyl Now Playing view free of progress bars/scrubbers.
- Do not commit credentials; secrets belong in the Windows DPAPI vault.

## Shared sound-quality intelligence

Sound-quality classification research is shared with TIDAL-Downloader-NG
(`C:\Users\JAESTER\Downloads\Compressed\Tidal Project 3.13`, notes in
`HOW_IT_WORKS.md`). Both projects feed streaming clients and Vercel add-ons, so a
finding in one must not be relearned in the other.

- Read the other project's notes before researching quality from scratch.
- **Cross-append every finding to both MDs in the same session.** Whenever
  something is learned about file sound quality - codec/manifest truth, catalog
  vs served quality, session or account-type gating, bit-depth/sample-rate
  defaults, hi-res thresholds, lossy fallbacks, container quirks,
  service-specific behaviour - record it in `DEVELOPMENT.md` and in
  `HOW_IT_WORKS.md`.
- Keep entries service-neutral first (the principle), then the service-specific
  evidence, so the knowledge transfers when another streaming service (Qobuz,
  YouTube Music, ...) is activated into a Vercel add-on.
- Never weaken the ambiguity filters or relabel a lossy stream as lossless to
  make a row look better; unproven lossless is reported as the served tier.

## License

GPL-3.0 - see [LICENSE](LICENSE).


---

# Consolidated agent & build documentation


---

## Build and porting spec

> Consolidated from `docs\BUILD_AND_PORTING_SPEC.md` - that file no longer exists on its own.

# ReChord PC — Quick Build Guardrails

> Read `../AGENT_HANDOFF_INSTRUCTIONS.md` for the full specification.

1. **Zero PowerShell:** `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` on line 1 of `src/main.rs`; `wasapi = "=0.27.0"` COM only; `platform::process_utils::hidden_command` for any helper binary.
2. **Rigid Outer-Edge Stylus:** Fixed pivot `(cx + 0.96R, cy - 0.82R)`, constant rigid arm `L_eff = 1.4159R` (flat photographic tonearm about its gimbal pivot, gimbal centre `(674.5, 160)` and left-side cartridge stylus `(601.5, 723.5)` in `tonearm_flat.png`), exact angles: `83.0°` (park; arm clear of the disc, never encroaching on the media buttons), `90.5°` (track start at `0:00`, stylus just inside the very outer edge at `0.989R`), `116.31°` (inner groove `0.425R`). The whole arm is nudged `5px` down plus the record and rail `4px` so the gimbal base clears the page search bar.
3. **Un-mirrored Vinyl Artwork:** GLSL shader flips texture V (`0.5 - ruv.y * 0.5`).
4. **Full 10-Band Persistent Peace PEQ:** Exact RBJ High-Shelf math (`0.000 dB` error at flat), full-width responsive 10-column layout, and permanent `.txt` storage in `%APPDATA%\ReChordPC\peq_presets\`.
5. **Non-Overlapping 3-Zone Layout:** `SidePanel::left` (Nav) -> `SidePanel::right` (Lyrics / Queue) -> `CentralPanel` (Now Playing / Library / YTM / PEQ / Add-ons / Settings).



---

## Prototyping workflow

> Consolidated from `docs\PROTOTYPING_WORKFLOW.md` - that file no longer exists on its own.

# ReChord PC — Full-Product Verification Workflow

Every build of ReChord PC is compiled directly as the complete production binary (`cargo build --release` -> `target\release\rechord.exe`) rather than a stripped prototype.

1. **Automated Regression Gate:** Run `cargo test --all-targets` before every build (`tests/spec_verification.rs` verifies zero PowerShell calls, exact outer-edge stylus math, 0.000 dB flat PEQ math, persistent `.txt` preset round-trip, LRC timestamp sync, Media Library ratings/playlists, Custom Add-on persistence, 16 Vinyl finishes, and DAC brand detection).
2. **1:1 Visual Parity Verification:** Compare live screenshots of `rechord.exe` against the 8 Android UI PNGs and `Vinyl.zip` in `reference_assets/`.
3. **Hardware USB DAC Matrix:** Verify smooth `PollingExclusive` playback across 44.1 / 48 / 96 / 192 kHz FLACs on Cirrus Logic (`iBasso DC-Series`, `Fosi DS2`, `Shanling UA`), ESS/XMOS (`Topping`, `FiiO`, `Fosi ZD3/ZH3`), and generic UAC2 (`YULINGLONG`, `JCALLY`, Apple USB-C) DACs.



---

## Code signing

> Consolidated from `CODE_SIGNING.md` - that file no longer exists on its own.

# Code signing policy

Windows releases are built from this repository by [GitHub Actions](.github/workflows/release.yml); nothing is built or signed on a personal machine.

The releases are **not code-signed**. On Windows, SmartScreen may warn about an
unsigned download — choose **More info → Run anyway**.

## Team

- Maintainer: [jaestre](https://github.com/jaestre)

## Build-time credentials of the project's own

Two integrations use accounts the project had to register for itself (before 2.0.3 it
rode on ytm-rs's, which belonged to that project's author):

- **Discord** — the application behind Rich Presence. Its ID is baked in at build
  time from the `YTM_DISCORD_ID` variable (Settings → Developer settings in the
  Discord Developer Portal; `BITCHORD_DISCORD_CLIENT_ID` is the older name for
  it, and `YTM_DISCORD_ID` also overrides it at runtime). Without it, the
  Discord card stays off.
- **Last.fm** — the API key and secret for scrobbling, from the
  `BITCHORD_LASTFM_API_KEY` and `BITCHORD_LASTFM_SECRET` variables (registered at
  [last.fm/api/accounts/create](https://www.last.fm/api/accounts/create)). Without
  them, scrobbling stays off.

Set the four as repository variables before cutting a release; a build without them
ships with both features disabled.

## Privacy

ReChord Desktop only talks to the services it needs to play your music:

- **YouTube Music and Google** (`music.youtube.com`, `youtube.com`, `googlevideo.com`, `accounts.google.com`) for browsing, playback, likes, playlists and sign-in. Your sign-in cookie stays on your PC.
- **Music sources you configure** — JioSaavn and Monochrome providers, ReChord add-ons and any custom provider URL — for the hi-res, lossless and Atmos copies they carry.
- **Lyrics providers** (`lyrics.api.dacubeking.com`, `unison.betterlyrics.org`, `lrc.red`, `lyrics.paxsenix.org`, the LyricsPlus mirrors, `genius.com`) receive the song's title, artist and IDs to find synced lyrics.
- **Apple Music's catalog** (`music.apple.com`, `amp-api.music.apple.com`) is queried for a song's animated cover.
- **The jam relay** (`bitchord-listen-together.onrender.com`, or the server you set in Settings) relays Listen Together control messages — song IDs and positions, never audio, and only while you're in a room.
- **GitHub** (`github.com`) to check for and download updates, to download `yt-dlp` when an age-restricted song is played on an account without Premium, and to refresh it weekly after that.
- **Discord**, through the Discord app on your PC, when the "Show what I'm playing on Discord" setting is on.
- **Last.fm** when scrobbling is on, and **Spotify** when you use the playlist transfer.
- A custom proxy, if you set one in Settings, carries all of the above.

It sends no analytics or telemetry, and nothing goes to the developer.

