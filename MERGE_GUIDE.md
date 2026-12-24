# Merge Guide — `ReChord-Desktop v1.18` (Native TIDAL Streaming/FLAC Download + Deezer Session-Bound `sid` & Blowfish-CBC Decryption)

Built **directly on top of `ReChord-Desktop-main.zip` (29,913,540 bytes)** with **zero `Cargo.toml` / `Cargo.lock` changes**.
Only **5 Rust files** (`src/integrations/deezer.rs`, `src/integrations/streaming.rs`, `src/addons/mod.rs`, `src/main.rs`, `tests/spec_verification.rs`) + `MERGE_GUIDE.md` changed; every other file is **100% byte-identical**.

## Summary of Fixes
1. **Native TIDAL Streaming & FLAC Downloads Without Any External Vercel Add-on (`src/integrations/streaming.rs`, `src/main.rs`, `src/addons/mod.rs`):**
   - Added `tidal_native_download_to()` and `parse_tidal_playback_manifest()` calling `https://api.tidal.com/v1/tracks/{id}/playbackinfopostpaywall` with the user's DPAPI Bearer token + `countryCode` (e.g. `AR`), handling both `application/vnd.tidal.bts` (direct FLAC/M4A URL) and `application/dash+xml` (DASH MPD segment download + FFmpeg unwrap), with automatic HTTP 401 `refresh_token` renewal.
   - Updated `s_act.tidal_stream`, `s_act.tidal_play_next`, `s_act.tidal_download`, and `AddonRegistry::resolve_hires_stream` to dispatch directly to `tidal_native_download_to()` whenever no external add-on URL is configured (eliminating `"Add-on download failed: There are no add-ons loaded. Please load an add-on file"`).
2. **Deezer Argentina / Regional Track Resolution + Blowfish-CBC (`BF_CBC_STRIPE`) Decryption (`src/integrations/deezer.rs`, `src/main.rs`, `src/addons/mod.rs`):**
   - Fixed `resolve_track_media()` to capture the `sid` cookie from `deezer.getUserData`'s `Set-Cookie` headers and send `Cookie: arl=...; sid=...` on `song.getData` and `deezer.pageTrack` (Deezer rejects `checkForm` when the matching `sid` cookie is omitted).
   - Added automatic `FALLBACK.TRACK_TOKEN` + `FALLBACK.SNG_ID` handling for regional catalog editions (e.g. Argentina accounts).
   - Implemented pure-Rust standard Blowfish-CBC (`BF_CBC_STRIPE`) decryption (verified against Bruce Schneier's official test vector) so downloaded/streamed Deezer tracks decrypt cleanly to valid FLAC/MP3 before playback or FFmpeg FLAC tagging (`{artist_name} - {track_title}{track_explicit}.flac` + album art + synced lyrics).
