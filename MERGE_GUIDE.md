# Merge Guide — `ReChord-Desktop v1.17` (Android Progressive Karaoke Sweep, Background Vocals, 14 Lyrics Providers + Katakana Shield + Offset HUD + Native Qobuz/TIDAL/Deezer)

Built cumulatively on top of `ReChord-Desktop-main.zip` (29,857,154 bytes) with **zero `Cargo.toml` / `Cargo.lock` changes**.
Every untouched audio/renderer/exporter file (`wasapi_engine.rs`, `peq_panel.rs`, `speaker_renderer.rs`, `snippet_exporter.rs`, `library_view.rs`, etc.) stays **100% byte-identical**.

## Included Features & Changed Files
1. **Progressive Left-to-Right White Karaoke Sweep + Disappearing Background Vocals (`src/ui/right_drawer.rs`, `src/lyrics/mod.rs`, `src/storage/persistence.rs`):**
   - `paint_progressive_karaoke_word()` sweeps each active word smoothly left-to-right from muted gray into bright glowing white with a feathered edge as each word is uttered (matching Android `7950.mp4`).
   - Ported Android's `BackgroundVocals.kt` (`with_background_vocals`) and `TtmlLyrics.kt` (`ttm:role="x-bg"`): answering second-voice vocals (e.g. `"Yeah, yeah"`) open `250 ms` ahead of their timestamp (`BACKING_OPEN_MS = 400 ms`), sweep white on their own clock beneath the lead line (parentheses stripped, smaller softer type, no bloom), and fade/collapse away completely `450 ms` after finishing.
   - Supports BOTH **TV Karaoke Box** (single active verse) AND **Android Scrolling Karaoke** (`lyrics_scrolling_karaoke` 1-click toggle in See Lyrics top bar & `Lyrics settings`).
2. **All 14 Android Lyrics Providers + Interactive "Choose lyrics provider" Modal (`src/lyrics/mod.rs`, `src/ui/right_drawer.rs`, `src/main.rs`):**
   - Concurrent multi-provider fetch across `YouLyPlus (LyricsPlus)`, `lrc.red` (ISRC TTML), `BetterLyrics`, `NetEase` (YRC word-synced + LRC), `Deezer` (GraphQL word-by-word + line-synced), `SimpMusic`, `LRCLIB`, `KuGou`, `QQ Music`, `Installed Add-ons`, and `Embedded Audio Tag`, plus on-demand `BiniLyrics`, `BetterLyrics Portato`, and `Unison`.
   - Prioritizes genuine word-synced providers for accurate pacing and exposes a clickable **`Lyrics by <Provider>`** footer opening the **"Choose lyrics provider"** modal for instant switching or on-demand fetching.
3. **Carried Forward from Previous Verified Build (All Retained Intact):**
   - Katakana span shielding & `ROMANIZER_CACHE_VERSION = 2` (`src/lyrics/cjk_romanizer.rs`, `src/lyrics/mod.rs`).
   - Live Offset HUD pill (`0 ms` / `+200 ms`, clickable to reset) between `-100ms` and `+100ms` (`src/ui/right_drawer.rs`, `src/main.rs`).
   - Native Qobuz (`src/integrations/qobuz.rs`), TIDAL OAuth2 PKCE + Token (`src/integrations/tidal.rs`), and Deezer ARL (`src/integrations/deezer.rs`) login wired into DPAPI `SecureSecrets` (`src/storage/secure_vault.rs`) and `Settings -> Linked Accounts` (`src/ui/settings_view.rs`).
