# Merge Guide — `ReChord-Desktop v1.17` (Karaoke Box, Sync Validation, Romanizer & Recently Played)

This archive is built **directly on top of `ReChord-Desktop-main.zip` (29,846,150 bytes)**.
Only **5 Rust source files** were modified. Every other file in the repository (`src/main.rs`, `src/audio/wasapi_engine.rs`, `src/ui/peq_panel.rs`, `src/ui/speaker_renderer.rs`, `src/video/snippet_exporter.rs`, `src/integrations/*`, etc.) is **100% byte-identical** to `ReChord-Desktop-main.zip`.

## Changed Files (Apply Directly — Do NOT Revert Any of These 5 Files)

1. **`src/ui/right_drawer.rs`** — **INTENTIONAL REPLACEMENT OF SLIDESHOW:**
   - Replaced the full-song `egui::ScrollArea` slideshow inside `show_fullscreen_lyrics_stage` with the **Karaoke Box Live Subtitle Renderer** (shows only the active timed cue vertically centered, with the currently sung word enlarged `64 pt` vs `46 pt`, boldened, and softly glowing in pure white — zero grey boxes).
   - Preserved the exact function signature, `← Back`, `Lyrics settings`, `Exit (Esc)`, and `⏮ ⏯ ⏭` controls.
   - **DO NOT revert `show_fullscreen_lyrics_stage` back to `ScrollArea`!**
2. **`src/lyrics/mod.rs`**:
   - Added `is_instrumental_track()` at the top of `resolve_lyrics_with_addons_and_cache()` so instrumentals (e.g. `紅蓮華 -Instrumental-`, `(Off Vocal)`, `-MR-`) never pull or show lyrics.
   - Added `is_embedded_timing_trustworthy()` so broken/early-shifted/fake-linear embedded lyrics (e.g. *A Little More Time On You*) are rejected and replaced by validated online timed lyrics.
   - Stopped `apply_estimated_timing()` from fabricating fake linear `dur * i / n` timestamps on unsynced lyrics (eliminates intro firing and late→on-time→early drift).
   - Fixed LyricsPlus intra-word syllable gluing (`syllabus`) and added real vocal-curve projection + realistic singing duration capping in `line_words_for_display()`.
3. **`src/lyrics/cjk_romanizer.rs`**:
   - Removed the `else if arr[1]` fallback in `request_romanization_batch` (which caused marker shifts and swapped lines like `soredakede` → `chiguraigaii`).
   - Added explicit `\u{E000}NNNN\u{E001}` index markers before **every** line (including line `0`), parsed by explicit marker index via `parse_indexed_marked_body()` with single-line retry for any dropped/residual-CJK line.
   - Added `純恋愛`/`純` and expanded `is_foreign_script_char()` (Hangul Jamo, `々`, Halfwidth Katakana) so the first character of *Pure Love Ingot* (`純恋愛のインゴット`) always romanizes cleanly.
4. **`src/ui/library_view.rs`**:
   - Fixed Browse tile clicks for **Recently Added**, **Recently Played**, and **Most Played** to route into `LibrarySection::RecentlyAdded / RecentlyPlayed / MostPlayed` instead of `LibrarySection::Songs`.
   - Preserved exact chronological / play-count order of those lists instead of scrambling them alphabetically or dumping all 5,502 songs.
5. **`tests/spec_verification.rs`**:
   - Added `instrumental_embedded_validation_and_indexed_romanizer_spec` covering all 4 fixes.
