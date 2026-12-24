# Merge Guide — `ReChord-Desktop v1.18` (Portable ZIP + Windows Installer + Automated Dependency Updates + Strict Lossless/24-bit Mode)

Built directly on top of `ReChord-Desktop-v1.18-StreamPlaybackFix-Verified.zip` with **zero `Cargo.toml` / `Cargo.lock` changes**.

## Summary of Changes
1. **Automated Portable ZIP + Windows Installer + Latest Tools on Every GitHub Release (`.github/workflows/release.yml`, `installer/ReChord.iss`, `scripts/package_windows.ps1`, `.github/dependabot.yml`):**
   - On every pushed tag (`v*`) or manual `workflow_dispatch`, GitHub Actions builds `rechord.exe`, downloads the **latest** static Windows `ffmpeg.exe` + `ffprobe.exe` (GPL v3 from `BtbN/FFmpeg-Builds`), latest `yt-dlp.exe`, and latest `deno.exe` (JS runtime for YouTube JS challenges) into `bin\`, and publishes:
     - `ReChord-PC-<tag>-Windows-Portable.zip` (zero-install portable bundle with `portable.txt` + `bin\`)
     - `ReChord-PC-<tag>-Windows-Setup.exe` (Inno Setup 6 Windows installer preserving `%APPDATA%\ReChord` across upgrades)
     - `ReChord-PC-<tag>.exe` (backward-compatible standalone executable)
   - Added `.github/dependabot.yml` for weekly Cargo (`/` and `/server`) and GitHub Actions dependency update PRs.
   - Added `scripts/package_windows.ps1` to generate the exact same Portable ZIP + Installer locally on Windows with one command.
2. **UAC-Free In-App `yt-dlp` Auto-Updater & Bundled Tool Precedence (`src/platform/process_utils.rs`, `src/ui/settings_view.rs`, `src/main.rs`):**
   - `resolve_tool_with_origin()` checks writable `<data_root>/bin/` **first** (so updates work even when installed inside `C:\Program Files\ReChord PC\`), then `<exe_dir>/bin/`, then system `PATH`.
   - `hidden_command("yt-dlp")` automatically prepends bundled `bin\` folders onto the child's `PATH` so `yt-dlp` finds bundled `deno.exe` and `ffmpeg.exe` without touching system `PATH`.
   - Added a **Bundled Streaming Tools & Updates** card in **Settings** showing live readiness for `FFmpeg`, `FFprobe`, `yt-dlp`, and `Deno / QuickJS`, plus a one-click **`Update yt-dlp Now (No UAC)`** button.
3. **Strict Lossless / 24-bit Hi-Res Only Option (`src/storage/persistence.rs`, `src/integrations/qobuz.rs`, `src/integrations/deezer.rs`, `src/integrations/streaming.rs`, `src/ui/settings_view.rs`, `src/main.rs`):**
   - Added `AppConfig::strict_lossless_streaming` and a Settings checkbox so users can lock TIDAL (`HI_RES_LOSSLESS` 24-bit → `LOSSLESS` 16-bit), Qobuz (`format_id` `27 → 7 → 6` 24-bit/192k → 24-bit/96k → 16-bit/44.1k), and Deezer (`FLAC` only) to strictly lossless streams with zero silent MP3/AAC fallback.
