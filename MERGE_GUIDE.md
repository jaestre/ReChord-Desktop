# Merge Guide — `ReChord-Desktop v1.18` (Android-Parity Add-ons Sign-In for Qobuz, TIDAL PKCE & Deezer + Unified FLAC Downloads)

Built cumulatively on top of `ReChord-Desktop-main.zip` (29,887,009 bytes) with **zero `Cargo.toml` / `Cargo.lock` changes**.

## Summary of Changes
1. **Android `SourcesScreen` Parity — Account Sign-In Triggered from `Sources & Add-ons` (`src/addons/mod.rs`, `src/ui/addons_view.rs`, `src/ui/settings_view.rs`, `src/main.rs`):**
   - Added `AccountProvider::{Qobuz, Tidal, Deezer}` and `AddonMetadata::account_provider` (`#[serde(default)]`).
   - Startup seeds `builtin-qobuz`, `builtin-tidal`, and `builtin-deezer` inside **Sources & Add-ons** starting **OFF** (`enabled: false`), keeping Download buttons **disabled by default** until signed in or an external download add-on is loaded.
   - Flipping any signed-out streaming add-on toggle **ON** (or clicking **Sign in**) opens its dedicated in-app sign-in modal; signing in automatically enables the add-on for **both streaming and standardized FLAC downloads** (`{artist_name} - {track_title}{track_explicit}.flac` with cover art + embedded lyrics).
   - Removed duplicate Qobuz/TIDAL/Deezer login rows from `Settings → Linked Accounts` and replaced them with a compact status row + **`Manage in Sources & Add-ons →`** shortcut.
2. **Hardened TIDAL OAuth 2.0 PKCE + Unified `src/integrations/streaming.rs` (Renamed from `tidal.rs`):**
   - Replaced `src/integrations/tidal.rs` with `src/integrations/streaming.rs` across all imports.
   - Hardened `tidal_oauth_pkce_loopback()` with OS-seeded CSPRNG RFC 7636 `code_verifier`, strict CSRF `state` verification on `127.0.0.1:<port>/callback`, built-in public PKCE Client ID (with optional collapsed Advanced override), `expires_in` tracking (`tidal_expires_epoch`), `tidal_refresh_access_token()`, and `tidal_native_search_tracks()`.
   - `finalize_streaming_download_to_flac()` standardizes filenames, cover art (`attached_pic`), embedded lyrics (`LYRICS`), and FFmpeg FLAC conversion across Qobuz, TIDAL, Deezer, and external add-ons.
3. **Qobuz & Deezer Full Add-on Wiring (`src/integrations/qobuz.rs`, `src/integrations/deezer.rs`, `src/ui/search_view.rs`):**
   - Added `qobuz::download_track_to_flac()`, `deezer::search_tracks()`, `deezer::resolve_track_stream_url()`, `deezer::download_track_to_flac()`, Deezer automatic browser sign-on poller, and Search streaming + FLAC download buttons for both Qobuz and Deezer add-ons.
