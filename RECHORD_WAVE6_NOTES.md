# ReChord Desktop v4.0.0 — Wave 6 Verified Release (Wave 5 Compile Fixes + Downloads Sync + Drag-and-Drop Play)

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
