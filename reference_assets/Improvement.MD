# ReChord PC UI — Improvement Handoff

**Status:** open for collaborative fixes. The current `1.08b` build is intentionally left in its present state — do not delete or "clean up" these UI elements as a shortcut. Treat this file as the failure log and the handoff brief.

**Last updated:** 2026-12-19
**Current artifact:** `ReChord-PC-v1.08b.exe` (commit `230fdb3`)
**Spec that was repeatedly missed:** the rendered glass concepts, most recently `rechord_compare_render_v2.png` / `rechord_compare_render_v4.png` (copies in `C:\Users\JAESTER\Pictures\`).

---

## 1. Canonical references

| File | What it defines |
| --- | --- |
| `rechord_compare_render_v2.png` | The approved cool blue/violet/teal glass concept: Classic shell with left rail, central shelves and a **right Now Playing column**; Mobile shell with bottom tabs. |
| `rechord_compare_render_v4.png` | Later revision after the right column was ordered removed: rounded glass tiles, bottom dock as the only transport. |
| `hires_audio.png` (in `assets/`) | The Hi-Res AUDIO badge. Square, gold, with black text. Must keep this exact shape. |
| `03_vinyl_now_playing_phone.png`, `04_vinyl_now_playing_usb_dac.png`, `07_vinyl_dap_reference.png` | The natural vinyl/tonearm look — record sheen is a soft reflection, needle parks to the side when paused. |
| Attached Android Library screenshot | The source for the Media Library category icons: music note, disc, person, album-artist, genres, calendar, folder, playlist, etc. Each is a distinct filled glyph inside a rounded square, **not** a generic line icon. |

The render is the spec. When the render and the running app disagree, the app is wrong.

---

## 2. What was tried, and what consistently failed

### 2.1 Glass panels / "rounded bubbles"
- **Tried:** `Frame` corner radii on the rail, central panel, dock and mobile bars; `outer_margin` to separate tiles; `paint_glass_backdrop` painted into `LayerId::background()`; translucent fills; `visuals.panel_fill = TRANSPARENT`.
- **Failed:** the result reads as **thin lines / hairline outlines**, not the solid, softly lit rounded bubbles in the render. The earlier attempt actually painted the wallpaper *over* the UI (separate layer in `Order::Background` sorted above panels), which produced a bare gradient. Moving it into `LayerId::background()` fixed the overdraw but not the look.
- **Why it keeps failing:** egui has no `backdrop-filter: blur()` equivalent. The render depends on real backdrop blur, saturate and layered inset highlights; the app approximates this with flat translucent rectangles and a 1 px stroke. Lowering the fill alpha to make it "glassier" removes the body of the tile and leaves only the stroke — exactly the line-on-background artifact now visible.
- **Observed current defect:** "lines instead of the clean rounded bubbles... broken like someone mashed both versions together without a care."

### 2.2 Your Listening Experience stat cards
- **Tried:** original ReChord icon image at top-right; replaced it with a soft concentric-circle fade; then with `mix_color(bg_bottom, accent, …)` circles.
- **Failed:** the ReChord logo was lost, and the gradient is a dull blend of the background instead of the **vibrant fade** shown in the reference. The reference card has a saturated colored core fading to the card edge, plus the ReChord mark in the corner.
- **Status:** the user has supplied this reference multiple times and it has never been followed. Restore both the mark and a genuinely vibrant fade.

### 2.3 Media Library category icons
- **Tried:** reused existing `IconKind` values (`Play`, `PeopleGroup`, `LibraryGrid`, `GlobeMusic`, `Download`, `Waveform`, `StarFilled`) for the 11 categories.
- **Failed:** the Android source uses distinct filled glyphs in rounded squares — music note, disc, person, album artist, genre cluster, calendar, folder, playlist, seal/badge, clock, trend arrow. The current rows show generic line icons and do not match.
- **Where:** `src/ui/library_view.rs` (browse rows) and `src/ui/icons.rs`.

### 2.4 Hi-Res / source-quality badge
- **Tried:** stretching the PNG into a 42×16 slot (badly stretched); then a circular backdrop disc; then a fixed square.
- **Failed repeatedly:** each attempt changed the *container shape* rather than honoring the asset. The asset in `assets/hires_audio.png` is a square gold logo; it must be drawn at its native aspect ratio, unstretched, with FLAC/MP3/AAC/WAV using the same slot shape.
- **Lesson:** the host shape must follow the asset, not the other way around.

### 2.5 Now Playing column (contradictory requirement — needs a decision)
- Built a permanent 328 px Classic column (vinyl, title, quality, transport, up-next, lyrics).
- Then removed its "NOW PLAYING" header and duplicate transport because the bottom dock already owns media controls.
- Then the instruction arrived: **"REMOVE the Now Playing section on the right side since it serves no purpose"** — so the column was deleted entirely in commit `f54ea05`.
- An earlier request had asked for a render "where the Now Playing that's to the side is visible when there's a perfectly working media nav on the bottom." These two instructions conflict. **Do not re-add the column without confirming which one wins.**

### 2.6 Vinyl record / needle
- **Tried:** concentric rings, a flat circular sheen blob, then faint rim arcs; parked needle for paused state; album cover fitted into the centre label.
- **Failed:** the flat circular sheen looked artificial; the replacement arcs are closer but still not the natural reflection in `04_vinyl_now_playing_usb_dac.png`. The paused needle and cover-on-label are directionally correct.
- **Where:** `src/ui/glass_shell.rs` → `paint_vinyl`.

### 2.7 Navigation buttons and duplicated chrome
- Back/Forward were default square buttons; then circular opaque glass; then near-transparent circles. Near-transparent is closer to the render but still not a true glass bubble.
- A "Listen Room" chip was duplicated under the Home nav buttons while the Listen Together card already existed in the left rail; removed from Home.
- Mobile had both a circular search button and a black search bar; the black bar was removed and the circle lengthened into an oblong pill.

### 2.8 Scroll bar placement
- Home, Library browse and Settings scroll bars were inset. `ScrollArea::scroll_bar_rect()` was tried but appeared to be ignored/clipped.
- The real cause in Settings was `settings_card()` capping tiles at 640 px, which stranded the bar mid-panel. Removing the cap put the bar at the edge.
- **Where:** `src/ui/settings_view.rs`.

### 2.9 Library categories and rules (these did work)
Eleven categories are implemented: Songs, Artists, Albums, Album Artists, Genres, Years, Folders, Playlists, Recently Added, Recently Played, Most Played.
- Recently Added: last folder(s) added; multiple folders only qualify together inside the same 24-hour span (derived from track `added_epoch_secs`, since watched folders store paths only).
- Recently Played: last 10 played songs.
- Most Played: top 10% by play count, ties broken by most recent play.
- **Helpers:** `src/library/mod.rs` → `recently_added_tracks`, `recently_played_tracks`, `most_played_tracks`.

---

## 3. Root causes to address collaboratively

1. **No real backdrop blur in egui.** Every "glass" attempt is an approximation. Consider pre-rendering the wallpaper + glass tiles as textures, or moving to a renderer/toolkit that supports blur and saturate. Until then, avoid very low fill alpha — it leaves only hairline strokes.
2. **No single canonical spec was enforced.** Renders v1, v2, v3 and v4 differ, and instructions about the right column conflicted. Pin one render and record decisions here before changing code.
3. **CSS mockup → egui translation loss.** The mockups use gradients, blur, shadows and conic highlights that do not map 1:1 to `egui::Painter`. Icons especially need to be ported from the reference SVGs rather than approximated with line primitives.
4. **Visual verification was inconsistent.** Several builds were shipped after only a smoke-launch title check. Later passes captured the live window, but focus-stealing and empty-library states obscured results. Always seed sample data, verify both shells, then restore user data.
5. **Stickers and icons must follow their source art.** Do not reshape a badge to fit a slot; size the slot to the art.

---

## 4. Recommended next steps (not done here, by request)

1. Decide definitively: right Now Playing column **in** or **out**, and pin the matching render.
2. Rebuild the glass card primitive around a solid, softly lit rounded tile (blur texture or painter mesh with a real gradient), not a 1 px stroke.
3. Restore the ReChord mark and a vibrant radial fade on Your Listening Experience cards.
4. Port the Media Library icons from the Android reference as filled glyphs in rounded squares.
5. Draw the Hi-Res badge at native aspect ratio in every call site; audit `assets/` dimensions before sizing.
6. Diff live screenshots against the pinned render in both Classic and Mobile before calling any fix complete.
