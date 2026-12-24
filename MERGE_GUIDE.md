# Merge Guide — `ReChord-Desktop v1.17` (Library Folder/Recently Played, Genre Classifier & Lyrics Polish)

This archive is built **directly on top of `ReChord-Desktop-main.zip` (29,853,805 bytes)**.
Only **8 Rust source files** (`7` under `src/` + `tests/spec_verification.rs`) were modified. Every other file in the repository (`src/audio/wasapi_engine.rs`, `src/audio/dsd.rs`, `src/ui/peq_panel.rs`, `src/ui/speaker_renderer.rs`, `src/video/snippet_exporter.rs`, `src/integrations/*`, etc.) is **100% byte-identical** to `ReChord-Desktop-main.zip`.

## Exact Changed Files (Do NOT Revert Any of These Files)

1. **`src/library/mod.rs`**:
   - Preserves `last_played_epoch_secs` inside `MediaLibrary::scan_folders` so folder rescans never wipe **Recently Played**.
   - Enhances `increment_play_count()` to also match by normalized `file_path` (stripping `local::` / `drop::`) so songs played from any folder or drag-and-drop always update **Recently Played**.
2. **`src/ui/library_view.rs`**:
   - Resets stuck `hi_res_only = false` when clicking `< Browse`, non-Hi-Res category tiles (`Songs`, `Recently Played`, `Recently Added`, `Most Played`, `Albums`, `Artists`, `Genres`, `Years`, `Folders`, `Playlists`), or folder/year/genre drill-down rows — fixing hidden 16-bit/44.1 kHz albums (e.g., *Kamen Rider BLACK*).
   - Routes `Browse -> Folders` to `LibrarySection::Folders` and `Browse -> Years` to `LibrarySection::Years` (and honors `folder_filter` / `year_filter` in `Songs` as a safeguard).
   - Adds a clickable **`View N untagged`** button and **`Untagged Songs`** row inside `Library -> Genres` (`genre_filter = Some("__UNTAGGED__")`) so you can inspect every song waiting for classification.
3. **`src/library/genre_tagger.rs`**:
   - Stops caching empty `""` failed lookups in `genre_lookup_cache.json` and ignores legacy empty `""` entries on read (immediately fixing `Classify (307)` returning `Mapped 0 local & 0 online genres`).
   - Strips Windows `\\?\` verbatim prefixes in `is_in_watched_folders()`.
   - Adds iTunes `entity=song` fallback + title-only Deezer queries and stops skipping `"Unknown Artist"` tracks that have a non-empty title.
4. **`src/lyrics/cjk_romanizer.rs`**:
   - Locks explicit `sl=ja` / `sl=ko` / `sl=zh-CN` per batch/line instead of `sl=auto`.
   - Expands `is_foreign_script_char()` to cover Greek (`0x0370..=0x03FF`) and Fullwidth (`0xFF00..=0xFFEF`), folds Fullwidth ASCII to normal ASCII, preserves English words like `esper`, and normalizes colloquial `奴` -> `やつ` (`yatsu`, not `yakko`) outside `奴隷`/`冷奴` and `エスパー` -> `esper`.
5. **`src/lyrics/mod.rs`**:
   - Supports bilingual `"Native - English"` title halves in `titles_match_strict()` and LRCLIB search queries while preserving strict sequel (`RX`, `II`, `2`) and instrumental blocking.
   - Widens duration tolerance to `±9.0 s` when title and artist match strictly.
6. **`src/ui/right_drawer.rs` & `src/main.rs`**:
   - Adds compact `-100ms` / `+100ms` quick-sync nudge pills to the Karaoke Box top-right bar (`FullscreenLyricsActions::offset_delta_ms`), saving per-track offsets cleanly to `LyricsTimingCache`.
7. **`tests/spec_verification.rs`**:
   - Adds `bilingual_lyrics_romanizer_colloquial_and_recently_played_scan_spec`.
