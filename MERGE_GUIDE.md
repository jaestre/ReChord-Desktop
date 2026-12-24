# Merge Guide — `ReChord-Desktop v1.18` (Unified Web Browser Sign-On for Qobuz, TIDAL PKCE & Deezer)

Built **directly on top of `ReChord-Desktop-main.zip` (29,900,692 bytes)** with **zero `Cargo.toml` / `Cargo.lock` changes**.
Only **6 Rust source files** + `MERGE_GUIDE.md` changed; every other file is **100% byte-identical**.

## Changed Files
1. **`src/platform/process_utils.rs`**:
   - Replaced `explorer.exe` in `open_url_in_browser()` on Windows with Win32 `ShellExecuteW(..., "open", url, ..., SW_SHOWNORMAL)` via `#[link(name = "shell32")]` so long OAuth 2.0 PKCE URLs containing `?` and `&` (TIDAL) open reliably in the default web browser just like Deezer and Qobuz.
2. **`src/integrations/cookie_extract.rs`**:
   - Added `extract_qobuz_auth_token_from_browser()` and `scan_bytes_for_qobuz_token()` to detect Qobuz's web session from browser cookies (`qobuz.com`), Chromium `Local Storage/leveldb`, and Firefox `play.qobuz.com` LocalStorage after signing in on `https://play.qobuz.com/login`.
3. **`src/integrations/streaming.rs`**:
   - `tidal_oauth_pkce_loopback()` binds preferred loopback `127.0.0.1:43951` (fallback `127.0.0.1:0`) and opens `https://login.tidal.com/authorize` via `ShellExecuteW`.
4. **`src/ui/addons_view.rs`**:
   - Enforces `registry.sync_account_states(vault)` on every render so signed-out Qobuz/TIDAL/Deezer add-ons can never show `ON` before authenticating.
   - Added `.title_bar(false)` to the account modal `egui::Window` (eliminating the overlapping floating title bar).
   - Replaced Qobuz's inline email/password form with web browser sign-on (`Sign in with Qobuz` → `https://play.qobuz.com/login` + `Finish sign-in`), matching TIDAL PKCE and Deezer.
5. **`src/main.rs`**:
   - Wired `a_act.qobuz_browser_sign_in` (opens `https://play.qobuz.com/login` + 2s auto-poll → `qobuz::verify_user_auth_token`), `a_act.qobuz_finish_sign_in`, and `a_act.tidal_finish_sign_in`.
6. **`tests/spec_verification.rs`**:
   - Added `unified_browser_sign_in_qobuz_scanner_and_toggle_lock_spec`.
