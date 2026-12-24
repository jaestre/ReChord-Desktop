# Merge Guide — `ReChord-Desktop v1.18` (Fix Instant Browser Sign-In Auto-Fail on Windows)

Built **directly on top of `ReChord-Desktop-main.zip` (29,911,658 bytes)** with **zero `Cargo.toml` / `Cargo.lock` changes**.
Only **2 Rust files** (`src/integrations/web_auth.rs` + `tests/spec_verification.rs`) + `MERGE_GUIDE.md` differ; every other file is **100% byte-identical**.

## Root Cause & Fix (`src/integrations/web_auth.rs`)
- **Why all 3 sign-ins auto-failed immediately while the Edge window stayed open:** On Windows, `msedge.exe` / `chrome.exe` uses a launcher stub process that hands off to the browser process and exits immediately with code `0` while the `--app` window and CDP WebSocket remain open. Calling `child.try_wait()` inside `cdp.is_window_closed()` mistook that launcher exit for the user closing the window and aborted authentication on the very first loop tick.
- **Fixes Applied:**
  1. Removed `child.try_wait()` liveness checks completely; window closure is now detected strictly from CDP WebSocket close / `Inspector.detached` / empty `http://127.0.0.1:{port}/json/list`.
  2. `Drop` now sends CDP `Browser.close` before closing the WebSocket so the actual sign-in popup closes cleanly after sign-in completes.
  3. Added `--remote-allow-origins=*` and `--disable-background-mode` to Chromium launch args.
  4. **Qobuz:** Added `Page.addScriptToEvaluateOnNewDocument` `fetch`/`XHR` hooking (1:1 Android `QobuzLoginScreen.kt`), `/user/login` body capture on `Network.loadingFinished`, full `localStorage`/`sessionStorage` scanning, and a one-time `Page.reload` when the user is already signed in on `play.qobuz.com` (e.g. `Discover - Qobuz`) so the live `X-User-Auth-Token` header is captured immediately.
  5. **TIDAL:** Waits for `Network.loadingFinished` on `auth.tidal.com/v1/oauth2/token` before calling `Network.getResponseBody` so both `access_token` and `refresh_token` are captured reliably alongside `Authorization: Bearer` headers and storage.
