# ReChord Desktop v4.0.0 — Wave 2 Fixes (#3, #5, #9, #10, #11, #14, #19)

Applied directly on top of your post-Wave-1 `ReChord-Desktop-main.zip` (`45,111,648` bytes) keeping the exact `ReChord-Desktop-main/` root folder for clean overwrite.

## Fixes Implemented in Wave 2
1. **#3 & #14 — True 1:1 Vinyl, Tape Reel & Speaker Renderers (Stylized + Photorealistic, OpenGL & wgpu safe):**
   - Created `src/ui/rechord_faces.rs` porting v1.18's exact procedural 16-finish vinyl/flange textures (`Plain`, `Translucent`, `Smoked`, `Marbled`, `Swirl`, `Galaxy`, `Splatter`, `Split`, `Color-in-color`, `Shimmer`, `Metallic`, `Glitter`, `Picture disc`, `Pinwheel`, `Tri-Color`, `Gold Record`), exact native-aspect rotated `tonearm_flat.png` (`2048×1152`) + curved stylized aluminum tonearm, exact `2720×1530` `flanges_mechanism.png` photorealistic tape deck + diagonal stylized open-reel deck (`Reel` 3-spoke cutout / `Full Art` + `Black tape` / `Brown tape` + glowing green/red LED), and viewport-scaled Speaker (`Paper` / `Woven` / `Brushed aluminum` + live `app.audio.status.spectrum` bass cone excursion & acoustic boom circles + outer progress arc).
   - Suppressed BitChord's rectangular `soft_shadow` and `glow` behind custom faces in `src/ui/nowplaying.rs` (eliminating the dark square backdrop behind Vinyl, Speaker, and Tape Reel).
2. **#11 — 3 Dedicated Live-Preview Appearance Modals:**
   - Replaced the text-only `Customize Player Faces` window with `show_appearance_modal()` (`Vinyl appearance`, `Tape reel appearance`, `Speaker appearance`) featuring live top previews, `Photorealistic` live toggle, `Black / Match album art / Custom` (or `Graphite / Match album art / Custom`) color selectors with 8 preset swatches + RGB color picker, 3-column rendered 16-style swatch grids, `Reel | Full Art` + `Black tape | Brown tape`, `Single | Dual`, `Show the whole speaker`, and `Move with the music`.
3. **#9 & #10 — Maximized Now Playing 8-Button Vertical Glass Side Rail + Reliable Face Cycler + Visible Share Button:**
   - Added `paint_now_playing_side_rail()` along the right side of Now Playing: `Face Cycle`, direct `Customize Appearance`, `Like`, `Prev`, `Play/Pause`, `Next`, `Equalizer`, and `Share 15s Clip`.
   - Fixed the bottom-right corner Face Cycler (`np-face-cycle-btn`) to read `clicked_by(PointerButton::Secondary) || secondary_clicked()` cleanly before tooltip interference.
4. **#5 — Side-by-Side Karaoke Stage:**
   - Added a `Karaoke Stage` toggle (`MIC_VOCAL`) in Now Playing so wide screens keep the active player face visible on the left alongside BitChord's word-by-word synced karaoke lyrics, translation, and 2nd/3rd backing voice vanishing on the right.
5. **#19 — Settings Text Overlap & Reversed Pill Order Fix:**
   - Switched multi-pill and wide-button rows in `settings_player_faces`, `settings_dsd_playback`, and `settings_queue_autofill` (`src/ui/pages.rs`) to `setting_row_wide` with proper control width (`240`–`360 px`) and natural left-to-right pill order (`Poster | Vinyl | Tape Reel | Speaker`).
