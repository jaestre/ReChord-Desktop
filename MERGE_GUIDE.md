# Merge Guide — `ReChord-Desktop v1.18` (Manual WASAPI Exclusive Toggle + Reliable CDP Web Sign-In for Qobuz, TIDAL PKCE & Deezer)

Built directly on top of `ReChord-Desktop-v1.18-UnifiedBrowserAuth-PKCE-Verified.zip` with **zero `Cargo.toml` / `Cargo.lock` changes**.

## Summary of Changes
1. **Manual WASAPI Exclusive Settings Toggle + Nested Options (`src/storage/persistence.rs`, `src/ui/settings_view.rs`, `src/main.rs`):**
   - Added `AppConfig::wasapi_exclusive_enabled` (`#[serde(default = "default_true")]`) and `AppConfig::effective_prefer_exclusive_usb()`.
   - Rendered a manual **`WASAPI Exclusive`** ON/OFF pill toggle in `Settings` with the two checkboxes nested cleanly underneath when ON:
     - `"Prefer WASAPI Exclusive Bit-Perfect Mode for External USB DACs"`
     - `"Auto-Release Exclusive USB DAC Lock When Paused/Stopped"`
   - Toggling WASAPI Exclusive ON or OFF updates `PlayerController` and re-acquires the active audio sink immediately via `switch_output_device()` without losing track playback position.
2. **Real WebView-Style CDP Sign-In Engine (`src/integrations/web_auth.rs`, `src/integrations/mod.rs`, `src/integrations/streaming.rs`, `src/ui/addons_view.rs`, `src/main.rs`):**
   - Launches an isolated `--app=<login_url>` Microsoft Edge / Chrome / Brave sign-in window with `--remote-debugging-port` and connects via existing `tungstenite 0.24` (zero new Cargo dependencies).
   - **Qobuz:** Opens `https://play.qobuz.com/login`, intercepts `X-User-Auth-Token` + `X-App-Id` directly from live web-player requests (1:1 Android `QobuzLoginScreen.kt` parity), verifies via `/user/get`, closes the popup automatically, and enables the add-on.
   - **TIDAL:** Opens `https://listen.tidal.com/` so TIDAL's own official web PKCE flow runs (eliminating Error `11102`), captures the verified Bearer `access_token` + `refresh_token` from `auth.tidal.com/v1/oauth2/token` / `api.tidal.com`, verifies live against `api.tidal.com/v1/sessions`, and **removes the bogus `cookie.len() > 60` false-positive fallback** so TIDAL can never falsely mark itself signed in.
   - **Deezer:** Opens `https://www.deezer.com/login` and reads the decrypted `arl` HttpOnly cookie directly via CDP `Network.getAllCookies` (completely bypassing Windows Chrome/Edge `v20` App-Bound Encryption!), verifies live against `deezer.getUserData` (`USER_ID > 0`), closes the popup, and enables the add-on.
   - Displays live sign-in status and red `auth_error` feedback right inside the modal so the banner never gets stuck.
