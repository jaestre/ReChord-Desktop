# ReChord PC UI — Improvement Handoff

**Status:** open for collaborative fixes. The current `1.08b` build is intentionally left in its present state — do not delete or "clean up" these UI elements as a shortcut. Treat this file as the failure log and the handoff brief.

**Last updated:** 2026-12-19 (after merging the ReChord 1.9 redesign)
**Current artifact:** `ReChord-PC-v1.08b.exe` built from the ReChord 1.9 source (title kept at v1.08b by request)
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

---

## 5. What the ReChord 1.9 folder teaches (merged 2026-12-19)

The 1.9 tree (`ReChord 1.9/`, documented in its `REDESIGN_V1_9.md`) resolves several of the failures above. Its contents were synced into this project and v1.08b was rebuilt from it.

### 5.1 Glass was replaced by solid layered surfaces
- **The fix for the "hairline lines" problem:** stop chasing translucent glass. `paint_glass_card` in `src/ui/glass_shell.rs` now paints **opaque** cards with a 1 px border, and the theme defines a fixed surface stack in `src/ui/theme.rs`:
  - canvas `#0b1020`, rail `#0d1325`, card `#121a30`, card-alt `#17213b`, media bar `#0a0f1d`, border `#243254`, accent orange `#e65c28`.
- Because there is no backdrop blur in egui, a solid card with a border reads as a clean rounded bubble, while a near-transparent fill reads as a broken outline. **Do not lower card alpha to fake glass.**

### 5.2 One unified palette, not per-screen colors
- "Unified Deep Obsidian Midnight-Navy Theme" across Classic and Mobile-on-PC: the same canvas/card/border/accent values everywhere, with the orange accent for active states. This replaces the earlier mix of cyan/violet washes.

### 5.3 Four-tier, unstretched source-quality badges
- `src/ui/badges.rs`: 1:1 square `Hi-Res AUDIO` sticker for >= 24-bit lossless, a `Dolby Atmos` spatial wordmark, a `Lossless` badge for 16-bit lossless, and crisp `MP3`/`AAC` tags for lossy files. Every tier is drawn at its own aspect ratio - the badge never stretches to fill a slot.

### 5.4 Immutable Classic navigation order
- `Home -> Now Playing -> Library -> Equalizer -> Explore -> Settings`, with the persistent media bar hidden on Now Playing. This settles the right-column question: transport lives on the Now Playing page and in the dock, not in a permanent side column.

### 5.5 Rigid tonearm math (from `docs/BUILD_AND_PORTING_SPEC.md`)
- Fixed pivot `(cx + 0.96R, cy - 0.82R)`, constant arm length `L_eff = 1.4159R`, with exact angles: `86.23°` park (`1.080R`), `92.55°` outer edge (`0.945R` at `0:00`), `116.31°` inner groove (`0.425R`). Use these numbers instead of eyeballing the tonearm.

### 5.6 Layout and assets
- Non-overlapping 3-zone layout: `SidePanel::left` nav, `SidePanel::right` lyrics/queue, `CentralPanel` for the page content.
- The 1.9 assets add a font family for every role: DM Sans, Figtree, Google Sans Flex, Inter, SF Pro Display, JetBrains Mono Nerd, Lucide icon font and Noto Sans Devanagari. Prefer the Lucide icon font over hand-drawn line primitives for the Media Library glyphs.
- The un-mirrored vinyl artwork is drawn by a GLSL shader that flips texture V (`0.5 - ruv.y * 0.5`).

### 5.7 Verification workflow (from `docs/PROTOTYPING_WORKFLOW.md`)
- Every build is the complete production binary (`cargo build --release`), gated by `cargo test --all-targets`, then compared 1:1 against the reference assets before being called done - the same discipline this file has been asking for.

### 5.8 The Screenshots folder is the real target
- `Screenshots/sandbox_classic_*.png` and `sandbox_mobile_*.png` are the definitive v1.9 renders. They were not produced by any code in the repo (a search for their labels found nothing), so they are design targets, not build output.
- What they specify, now implemented:
  - Classic rail: ReChord wordmark, nav order Home / Now Playing / Library / Equalizer / Explore / Settings, an **orange left bar** on the active item, PLAYLISTS with coloured dots, and the Listening Room card pinned to the bottom.
  - One page header per screen: title left, centred search pill with `Ctrl K`, profile avatar right.
  - Home: four "YOUR LISTENING EXPERIENCE" cards (radial colour wash + wave mark + MEMBER SINCE footer), a RECOMMENDED FOR YOU hero with sleeve art, match chip, orange Play Now and Add to Queue, then RECENTLY PLAYED cards.
  - Library: 12 category tiles (Songs, Hi-Res, Albums, Artists, Album Artists, Genres, Years, Folders, Playlists, Recently Added, Recently Played, Most Played) and FEATURED VINYL ALBUMS.
  - Now Playing: the album art **is** the record, with the tonearm resting on it while playing and **parked to the side when paused**.
  - Media bar: flat full-width bar, white round play button, format line, WASAPI chip, quality sticker, orange progress and volume.
  - Mobile: `ReChord · Page` header, orange-filled active tab, shared media bar above the tab bar.
- Palette: canvas `#0b1020`, cards `#121a30` / `#17213b`, border `#243254`, accent orange `#e65c28`.

### 5.9 Fix round after the render review (2026-12-19)
- The profile chip uses the YouTube Music avatar (`fetch_ytm_avatar_url` -> `account/account_menu` thumbnail); the brand icon is only the signed-out fallback. The avatar cannot appear without a YTM login, so it needs `Sign in with Google` first.
- Stat cards carry the ReChord app icon (from assets) at the top right instead of the wave mark.
- Source-quality slot draws exactly one marker, in priority order Atmos > Hi-Res > Lossless > codec:
  - Atmos uses `assets/quality/atmos.png` cropped by UV to the right half, so the wordmark reads "Atmos" without "Dolby".
  - Lossless (16-bit or better) uses `assets/quality/lossless.png` (the wave) with no "Lossless" word.
  - The Hi-Res sticker keeps its square aspect (`side = min(w, h)`), so it never overlaps neighbouring badges.
- Now Playing is a vinyl view again: no search bar (Search lives in the left rail) and no progress bar/scrubber (AGENTS.md rule). The media bar keeps the 1.08-style transport.
- `WASAPI Exclusive` chip is hidden while nothing plays (Now Playing line and media bar).
- Media Library category tiles are equal width; the Hi-Res sticker is painted, never `ui.put` (which advanced the layout cursor and overlapped the Albums tile).
- The PEQ pre-amp gain is a slider instead of a drag value.
- Vinyl placeholder label is the classic red label with a white spindle ring, matching the reference photo. The attached photo itself cannot be written into `assets/` from chat, so the look is drawn procedurally in `paint_vinyl`.

### 5.10 Merge notes
- Synced `ReChord 1.9/` into the project root with robocopy `/E` (no `/MIR`): every 1.9 file overwrote its counterpart, and files that exist only here (`reference_assets/`, `src/Loading.gif`, the exe) were kept. Nothing was deleted.
- `BUILD_TITLE` was set back to `ReChord PC v1.08b` in `src/main.rs` as requested; `ReChord 1.9/REDESIGN_V1_9.md` documents the source redesign.
- Cold reset on 2026-12-19: only the ReChord PC profile folders were renamed (`%APPDATA%\ReChordPC` and `%LOCALAPPDATA%\ReChordPC` -> `*.coldreset-20261218-210302`); no other app or add-on data was touched.
- `cargo test --all-targets` PASS (5 unit + 1 bin + 12 spec); release build PASS; smoke launch PASS.


### 5.11 Shell parity and the right-border overflow (2026-12-19, no cold reset)
- The Screenshots renders were measured pixel-by-pixel against live client-area captures of the running app (the renders include the 29px OS title strip, so live captures compare at a +29px y offset).
- **Right-border overflow root cause:** the Home stat-card row divided vailable_width into four cards, but egui also inserts the style's item_spacing.x (8px) between widgets, so the row was 24px wider than the stage. egui::Frame sizes its painted background from the content min_rect, so the stage frame grew 12px past the window and its right border was clipped off-screen. The Library FEATURED VINYL ALBUMS row had the same defect. Both rows now zero item_spacing.x, and the stage content runs inside a child ui so content overflow can never move the frame again. Verified at 1600, 1487, 1280 and 1024px wide.
- The shared page-header search pill is clamped between the title and the avatar so it cannot overlap either at narrow widths (checked at 1024px).
- Rail: hand-painted 240px card (12px radius, 1px #243254 border, ~10px inset), 44px nav rows, full-width active pill (208x38, fill #202e54, border #425c9c, 4px orange bar), 17px playlist swatches, 198x107 Listening Room card.
- Stage: 1px border, 12px radius, 12px gutter, 23px inner margin. Bottom media bar is flat and full-width at 72px - no floating dock frame or gap.
- Mobile: 56px header (28px logo, ReChord - Page, centred 540x35 search pill without Ctrl K, 36px avatar) and a 56px tab bar (six equal cells, the orange active cell covers the full cell height including the border row).
- Now Playing keeps the 1.08 vinyl/poster views with the shared page header above them. The photographic ssets/quality/vinyl_record.png now paints the disc (album art on its label) and the library sleeves; ssets/quality/Tonearm.png is rotated about its gimbal pivot to follow the existing stylus physics.


### 5.12 Record animation, sleeve geometry, avatar session (2026-12-19)
- The Now Playing disc is back on the GPU shader: the photographic replacement had frozen the spin and ignored the finish, so picture-disc art and every other finish stopped showing. The shader keeps the platter angle, all 16 finishes and the album art; the photographic assets stay in the library sleeves and the tonearm.
- Sleeves (Home hero, Library featured, album grid) now draw a square cover sized from the rect height, with the disc radius at half the cover and its centre on the cover's right edge - exactly half the record is visible, and the square fully covers the circle. Call sites grew to make room (hero text at +186, featured text after the disc).
- Avatar: the stored YouTube cookie is 264 KB of browser export, and the raw header made the innertube connection abort (os error 10053). post_innertube now prunes session-token/analytics cookies before sending. The account_menu call then succeeded but YouTube reports logged_in: 0 for this cookie - the session is expired/invalid, so the app cannot obtain a profile picture until the user re-links from Settings (Sign in with Google -> Finish linking). A successful re-link now fetches the avatar immediately (still only once - a linked photo is never re-synced).


### 5.13 Full migration and troubleshooting log (2026-12-19, no cold reset)

This section records the complete process that took the UI from the old 1.08b glass shell to the v1.9 Screenshots look, including every dead end, so the next agent can reproduce the reasoning instead of repeating the failures.

#### How the renders were used as the spec
- `Screenshots/sandbox_classic_*.png` and `sandbox_mobile_*.png` are 1600x900 and include the 29 px OS title strip. Live captures of the app were taken of the client area only (1600x871), so every render coordinate was compared with a +29 px y offset.
- Measurement was done with pixel-run scans (row/column colour transitions) rather than eyeballing: canvas `(11,16,32)`, rail border x=12/240, stage x=252..1588, stage border `(36,50,84)`, rail/stage fill `(13,19,37)`, search pill x=611..1139 y=52..86, avatar ring 36 px at x=1531..1566, bottom bar border y=828, mobile header 56 px, mobile tab bar 56 px.

#### The shell fixes
- **Root cause of the old "no cornered squares" look:** commit `da34b77` had undone the 1.9 theme semantics - `visuals.panel_fill` was set to an opaque colour (a square matte behind rounded panels), `OBSIDIAN_BORDER` had been softened to `(30,41,68)`, and the stage frame was unfilled/unstroked. 1.9 uses `panel_fill = TRANSPARENT`, border `#243254`, window radius 20, widget radius 12. Restoring those made rounded panels read as rounded panels.
- The glow mesh in `paint_app_backdrop` tinted the gutters, so it was removed; the backdrop is now flat canvas.
- Every egui container that leaves the default separator line on (SidePanel, TopBottomPanel, right drawers) now calls `.show_separator_line(false)`; the grey 1 px lines at x=254 / y=839 were those separators.
- The rail is a hand-painted card: `SidePanel::exact_width(240)` with an empty frame, then a 240 px card painted at 12,9..240,787 with a 12 px radius and 1 px border, and a child ui inset 10 px. This was needed because egui sizes SidePanel content as width - inner_margin and ignores outer margin + stroke, which made the panel grow/shrink unpredictably (debug probe: max_rect [22,19]-[244,778] while the clip rect was [0,0]-[240,799]).
- The bottom media bar is a plain full-width TopBottomPanel, 72 px, flat fill, no floating frame and no gap; the top hairline is painted by `bottom_bar.rs`.
- Mobile is edge-to-edge (no stage card), with a 56 px header and a 56 px tab bar whose orange active cell covers the full cell height.

#### The right-border overflow (the long hunt)
- Symptom: on Home the stage's right border was clipped at the window edge while the left gutter was correct.
- Probe sequence: a debug write of the stage ui rects showed content max right = 1588 even though the ui started at 1564. A magenta frame fill showed the frame painted to the window edge with its right stroke off-screen. `ctx.screen_rect()` was 1600 and `ctx.available_rect()` was [240,0]-[1600,799], so the panel was being *expanded by its content*.
- Cause chain: `egui::Frame` paints its background from the content's `min_rect`; the Home stat-card row computed four card widths from `available_width` but egui inserts `item_spacing.x` (8 px) between widgets, adding 24 px; the content therefore exceeded the stage by 24 px and the frame followed it 12 px past the window.
- Fix: zero `item_spacing.x` in rows that do their own gap math (Home stat cards, Home recently played, Library category tiles now use the spacing as the gap, Library featured albums), and lay the stage content in a child ui so content can never move the frame again. Verified at 1600, 1487, 1280 and 1024 px.

#### The YouTube profile picture
- The stored cookie header is a 264 KB browser export. Sending it raw made the innertube connection abort (Windows error 10053). `post_innertube` now prunes session-token/analytics cookies before sending.
- The account_menu call then returned a valid menu but with `logged_in: 0` and no avatar - the stored YouTube session is expired. Changing the SAPISIDHASH source to `__Secure-3PAPISID` did not change that.
- Because the picture also lives on disk next to the browser profile, `browser_profile_picture()` reads a signed-in Chromium profile's `Google Profile Picture.png` (placeholder avatars under 20 KB are ignored). It is only used when no avatar is cached - a linked photo is never re-synced - and is cached at `%APPDATA%\ReChordPC\cache\account_avatar.png`.

#### The vinyl record
- The photographic record was first wired into Now Playing, but it is a static texture: the record stopped spinning and the finish (picture disc art) was ignored. The GPU shader owns the disc again in Now Playing (all 16 finishes, platter angle), while the photographic assets remain in the library/home sleeves and the tonearm.
- Sleeves now draw a square cover sized from the tile height with the disc centre at `cover.right - R/3`, so about a third of the record shows and the centre label stays hidden behind the cover.
- Album grid cards shrank from `card_w + 48` tall to `sleeve + 60` tall so a third row fits on screen.

#### Mobile chrome
- The tab bar has five entries again (Home, Library, Equalizer, Explore, Settings); Now Playing is reached by tapping the media bar, which now accepts a tap anywhere on the bar (transport, seek and volume controls still take precedence because they are registered later).
- The header shows only the ReChord wordmark - no "· Page" suffix - and never the vinyl/poster toggle (the first Now Playing side button already switches layouts).

#### Navigation artwork
- `assets/icon/records_library.png` and `assets/icon/explorer.png` are drawn for the Library and Explore entries in the rail and the mobile tab bar. Both are RGB images with a solid backdrop, so `icons.rs::icon_image_texture` flood-fills the backdrop from the border (white and black respectively), crops to the visible artwork and caches the result; enclosed artwork keeps its colour.

#### Equalizer and Explore controls
- The Equalizer toolbar now shares one control language: buttons, combo boxes, drag values and the headroom bar all use the same height, radius, fill and font, and the built-in presets are pills instead of plain text.
- Explore's Featured arrows, the Mixes arrows and the Refresh button use the shared circular glass button from `ui::mod` - the same one the Back/Forward header uses.

#### Verification
- Every change was captured live (classic and mobile) and compared with the renders; `cargo test --all-targets` passes (5 + 1 + 12 tests); the release build and the artifact were rebuilt without a cold reset.


### 5.14 Media bar transport, official Media Library icon, Play all (2026-12-19, no cold reset)
- **Media bar play button:** it was a 44 px white circle centred 26 px from the bar top, so it nearly touched the top hairline and dwarfed the 18 px transport glyphs. It is now a 32 px circle at 27 px from the top - the same proportion as the sandbox render (~30 px) - with a matching smaller glyph.
- **Official Media Library icon:** the coloured crate illustration did not match the mono line glyphs used by the other nav entries. `assets/icon/records_library_icon.png` is the redrawn version (two records leaning in an open crate, same stroke weight and colour language as the rest), generated by the script documented in DEVELOPMENT.md. It is anchored as the Media Library icon in both the Classic rail and the Mobile tab bar via `LIBRARY_NAV_PNG` in `src/main.rs`; the original artwork stays untouched beside it. The keyed loader flood-fills the black backdrop, crops to the artwork and tints it with the nav foreground colour.
- **Play all (Explore):** the default egui button was replaced with the same dark pill used by the status chips (fill `(24,27,34)`, 1 px white-alpha border, 12 px radius, white 11.5 px text) so it matches the rest of the Explore page in Classic and Mobile.


### 5.15 Nav glyph redesign, modal translucency, cassette player (2026-12-19, no cold reset)

#### Nav glyphs
- The Media Library icon was redrawn again after the first line-art attempt read as "two circles over a box": `assets/icon/records_library_icon.png` now shows four record sleeves standing in a crate with a vinyl disc in front, drawn at 22 px stroke in the same white-line language as the other glyphs. It is the official Library icon for the rail and the mobile tab bar (the original coloured artwork is untouched).
- Equalizer is now three vertical switches with chunky knobs (the five-slider version turned to mush at 16 px).
- Settings is a toothed gear with a hub and no enclosing circle.
- Every nav glyph was enlarged afterwards: rail icons r=10 (was 8), mobile tab icons r=11 (was 9.5), and the PNG-backed icons draw at 22 px (was 19).

#### Translucent modals
- Audio Pipeline and Listen Together used opaque window fills, unlike the Audio output sheet. Both now use the same translucent stack: window `(24,26,30,205)`, inner cards `(46,49,55,210)`.

#### Cassette player (three-way layout cycle)
- `PlayerLayout` is now `Vinyl | Poster | Cassette`; the first Now Playing rail button cycles all three and the choice persists (`layout_is_poster` + the new serde-defaulted `layout_is_cassette`).
- The cassette hero is drawn in `paint_cassette` (inside `vinyl_now_playing.rs`): a supply and a take-up reel joined by a tape path with guide rollers, a head block and a record LED, modelled on `assets/Cassette.mp4`.
- Every reel film goes through the SAME vinyl GPU shader (`paint_disc_in_rect` with the platter angle plus a per-reel phase), so all 16 faces, the album art and the spin come for free and no new OpenGL path was added. Wound-tape rings grow/shrink with track progress, sector separators rotate with the reel, and hub screws are painted on top.
- The lower metadata stack, side rail and actions are shared with the vinyl view - the cassette only replaces the hero.

#### Known rough edges to revisit
- The cassette tape path is schematic compared with the video; adding the tape-thickness detail and a proper cassette shell outline is the next step.
- Play all styling was already changed to the chip pill in 5.14; the screenshot that still showed gray came from a build without that change.


### 5.16 Official library glyph, shared control style, cassette recreation (2026-12-19, no cold reset)

#### Analysis
- The `records_library_icon.png` redraw was rejected: it did not read as a box of records. The user pointed at `assets/icon/glyphs/library.png`. That file is RGBA with a transparent background and contains the SAME three-square glyph three times stacked vertically (three sizes, ~48 px bands at y 48..95, 104..151, 160..207). The loader previously could not handle either fact: it assumed an opaque backdrop and a single glyph, and its bbox crop indexed the pre-crop dimensions, which panicked after a band crop (`Image index (0, 25) out of bounds (128, 25)`).
- The Equalizer toolbar already had the intended control language, but it was local to `peq_panel.rs`; every other menu used egui defaults, and Explore mixed default buttons with hand-styled chips, so "Play all" and the Song mixes rows stuck out.
- Cassette mode was a schematic: reels too large, overlapping the metadata, tape path disconnected, no metal rims or hub screws. The reference (`assets/quality/cassette.png`, from `Cassette.mp4`) shows two oversized reels with metal rims, thick wound-tape rings with fine grooves, four translucent film windows showing the album art, hub screws, and a threaded tape path with guide rollers, a head assembly and a green LED.

#### Fixes
- `icon_image_texture` now: skips keying when the artwork already has an alpha channel; keeps only the first (largest) band of a multi-size sheet; and computes the bbox from the actual image dimensions. `LIBRARY_NAV_PNG` points at `glyphs/library.png`, which is now the official Media Library icon in the rail and the mobile tab bar. `records_library_icon.png` was deleted as instructed; the original coloured `records_library.png` remains.
- `theme::apply_control_style(ui)` is the single control style (8 px radius, 24 px height, `(30,38,56)` fill, gray-205 text, `(38,48,70)` hover, accent press). It is applied to the Equalizer page, the whole central stage (every menu) and therefore Explore - "Play all", the "+" buttons and the genre pills now share it.
- Cassette hero rebuilt in `paint_cassette`/`paint_reel`: reel radius is 40% of the hero height, the take-up reel sits top-right and the supply reel bottom-left, both clear of the metadata and the side rail. Each reel is a vinyl-shader film with rotating dark spokes, a wound-tape ring (thickness driven by track progress) with 16 hairline grooves, a bright rim edge, metal rim, and a hub with a slotted screw. The tape path threads from the supply reel through two guide rollers and a head assembly (with LED) to the take-up reel.

#### Known rough edges
- The tape path is still a simple polyline; the reference wraps the tape around the reel edges.
- At very small window heights the lower reel can approach the metadata block.


### 5.17 Cassette spool size, flange mechanism from the photo asset (2026-12-19, no cold reset)

#### Analysis
- `assets/quality/flanges.png` (2720x1530) is a reel-to-reel deck photo: two transparent flanges over wound tape, metal hubs, a threaded tape path with rollers, a pinch roller, a head block and a green LED. The transparent flange area is large, so the song face can sit under it exactly like the album art sits on the vinyl record face.
- The cassette spools were too big: reel radius was 40% of the hero height, the supply spool reached into the metadata block and the take-up spool touched the control rail.

#### Fixes
- Spool radius is now 28% of the hero height (a 30% reduction) and the two spools are placed symmetrically around the stage centre (13% -> 10% horizontal spread), clear of both the metadata and the side rail.
- The mechanism is now photographic, used the same way as `Tonearm.png`: a downscaled copy of the flanges photo is embedded (`assets/quality/flanges_mechanism.png`, 1024x576 - the 8.5 MB original stays untouched) and drawn as a circular textured fan clipped to each spool. Hub UV centres were measured from the photo: left (674,576), right (1981,650) in the 2720x1530 source.
- Under the flange, each spool paints the vinyl GPU shader disc (all 16 faces, album art, platter spin), so the song graphics show through the transparent flange exactly like the vinyl face. The photo is drawn at ~51% alpha so the graphics remain visible, and a hub screw is painted on top.
- The painted tape path (rollers, head, LED) is kept between the spools.

#### Known rough edges
- The photo's grey bench backdrop is faintly visible inside the spool circles.
- Tape transfer between the spools is not yet animated by progress.


### 5.18 Cassette: the full flange render used as-is (2026-12-19, no cold reset)

#### Analysis
- The previous pass clipped the flanges photo per spool and painted extra hubs, which (a) made the two flanges look different, (b) hid the mechanism between the spools, and (c) put a painted hub plug over the centre hole.
- `flanges.png` is a complete render of the tape mechanism (both spools, wound tape, tape path, guide rollers, pinch roller, head block, LED, hubs with keyed holes). The tonearm precedent is to use the photo as-is, so the whole render is now drawn once, fitted into the hero and framed as a rounded card.
- The song graphics go OVER the transparent flanges as an annular mesh per spool (album art texture when a cover is loaded, tinted otherwise), spinning with the platter angle. The annulus starts outside the hub and ends inside the flange rim, so the centre hole and the mechanism stay visible, and both spools use exactly the same inner/outer radii ("matching flange sizes").
- Radii are source-photo pixels converted through the drawn scale (left hub (674,576), right hub (1981,650) of 2720x1530; ring 245..545 px). The first attempt forgot that conversion and drew a ring far larger than the flanges.

#### Known rough edges
- The 16 finishes only tint the art ring (Gold / Picture disc / default); the full shader face cannot be composited over an opaque photo.
- Tape transfer between the spools is not animated by progress yet.


### 5.19 Cassette: cut-out render, spinning spools, spool seeking (2026-12-19, no cold reset)

#### Analysis
- `flanges.png` is RGBA with its own alpha: the outer edges fade out, while the bench between the mechanism parts stays opaque. The previous pass framed it in a rounded card and drew a white art ring over each spool - both wrong: the card is not the asset, and the white rings hid a spool that was already right.
- The wound tape is baked into the render, so its thickness cannot change without re-rendering the mechanism. The moving parts that CAN be animated are the spools themselves.

#### What was done
- The render is drawn exactly as supplied - its own alpha, no card, no backdrop, no white overlays - at 80% of the hero fit (20% smaller), still proportional to the stage.
- Each spool is overlaid with a rotating circular sample of the same photo (soft outer edge so it blends back into the render), spinning with the platter angle at 2.5x plus a per-spool phase and a track-position offset. The tape grooves, windows, hub and its keyed hole all keep the render's own look and stay centred - nothing is plugged over the hole.
- Dragging the left spool spins it and seeks: the angle swept maps to track position (six turns = the whole track), mirroring the tonearm's drag-to-seek on the vinyl.

#### Known rough edges
- The wound-tape amount is baked into the render; animating it needs the mechanism split into layers (tape ring, flange, hub) at asset level.
- The spool spin uses the same photo rotated, so the visible motion is subtle by design (the tape is nearly radially symmetric).


### 5.20 Flat tonearm and flange assets (2026-12-19, no cold reset)

#### Analysis
- Both assets were replaced with flat top-down renders (2720x1530 RGBA): the tonearm now hangs straight down from its gimbal, and the flanges render has no bench at all - two clean spools side by side with the tape path above them.
- Flat renders make the geometry measurable: the tonearm pivot is the centre of the round base, and the stylus is the bottom-most opaque pixel; the flange hubs are the keyed holes at the centres of the metal discs.

#### Measurements
- Tonearm: pivot (1373, 320), stylus tip (1378, 1453) in the 2720x1530 source. A half-size derived copy (`tonearm_flat.png`, 1360x765, pivot (686.5, 160), stylus (689, 726.5)) keeps the binary lean - 127 KB instead of 5.7 MB.
- Flanges: hub centres (745, 747) and (1934, 745), flange radius ~470 px. The derived `flanges_mechanism.png` (1024x576) was regenerated from the new render.

#### Code
- `TONEARM_PNG` points at `tonearm_flat.png` and the image constants/pivot/stylus were updated; the existing rigid-body mapping (image vector -> world stylus vector) needed no changes.
- The cassette spin fans now rotate around the new hub centres with a 470 px sampling radius; the left-spool seek area was resized to the new spool.

#### Known rough edges
- The tonearm pivot base sits close to the search pill at small window heights.


### 5.21 Spool animation spec, tape transfer, cassette placement (2026-12-19, no cold reset)

#### Analysis
- `assets/Spool.gif` (30 frames) shows the intended behaviour: at the start the left spool is full and the right nearly empty; by the end the right is full. The wound tape transfers at constant cross-section.
- `OpenGL.rs` at the project root is a test specification, not renderer code. It pins the exact API: `cassette_spool_radii(progress)`, `wrap_angle_delta(a0, a1)`, `apply_left_spool_drag_rewind(progress, a0, a1)` and `CASSETTE_HUB_R` / `CASSETTE_TAPE_MAX_R` / `CASSETTE_TAPE_MIN_R`. Turning the left spool one full CCW turn rewinds 25% of the track.

#### Implementation
- The spec'd constants and functions now live in `src/ui/vinyl_renderer.rs` (module level, since the spec imports them as free items): spool radii sweep quarter-circle so `left^2 + right^2` is constant and both are equal at the midpoint; `wrap_angle_delta` returns the shortest signed delta across -PI/+PI; the rewind applies 25% per turn.
- `OpenGL.rs`'s test was incorporated as `tests/cassette_spool_spec.rs`, so `cargo test` now enforces the behaviour.
- The cassette view uses the spec every frame: the baked wound ring of the render is covered, then the live ring is drawn from the current spool radius (with grooves), the spinning flange sample and the photo hub (keyed hole intact) sit on top.
- The left spool drag feeds `apply_left_spool_drag_rewind` (angle deltas from the drag), replacing the earlier ad-hoc six-turn mapping.
- The mechanism was moved 10 px left so the right spool no longer crowds the media controls.

#### Known rough edges
- The cover disc over the baked tape is a flat dark fill, so the spool interior is flatter than the photo.

### 5.23 Tonearm anchoring, cassette spin/tape, sleeve overlap and shelf anatomy (2026-12-20, no cold reset)

- **Tonearm:** the image anchors were the gimbal centre (686.5,160) and the RIGHT-side point (689,726.5), which is the finger lift - the true left-side cartridge stylus is (601.5,723.5), so the visible needle was rotated past the computed angle. Anchors are now (674.5,160) / (601.5,723.5); the start angle is `90.5°` (user-tuned) sweeping to `116.31°`, and the whole arm is nudged 5 px down so the gimbal base clears the search bar.
- **Cassette spin:** `spin = angle_rad * 2.5` jumped backwards whenever `angle_rad` wrapped at TAU (a half-turn snap every 10 s platter revolution). `VinylEngine` now keeps `spin_accum_rad`, an unwrapped twin updated in `update_physics`, and the spool shader/gap masks use it - continuous rotation.
- **Cassette tape:** the wound film is 46 alternating groove bands in warm tape brown with outer-edge sheen and a bright winding lip, over a near-black chamber with a radial falloff - a visible reel that drains left and grows right instead of two flat black spots.
- **Sleeve covers:** `paint_sleeve` paints the cover 2 px larger on all sides; the record's rim exactly touches the sleeve edges so anti-aliasing could peek at the top and bottom.
- **Headroom bar:** the PEQ read-only bar now matches the manual pre-amp slider footprint (180x24) so it aligns with the row's controls.
- **Recently played:** Home's shelf cards use the Albums anatomy - square cover with the record out right (`paint_sleeve`), title, artist - with 12 px spacing between cards.

### 5.24 Cassette flange width, Home shelves, video off by default (2026-12-20, no cold reset)

- **Cassette flanges:** the art spokes widened from 36° to 60° (gaps 60°), so most of the spool face shows album art while the tape windows still read.
- **Recently played:** the tiles are now the exact Albums tile (168 px card, 108 px sleeve, title + artist below) and the shelf packs as many columns as the width allows - the oversized quarter-width cards are gone.
- **Recommended for you:** the hero card is only as wide as its longest content line + 2 px (title, vibe chip, subtitle, description, transport buttons and the hi-res badge all measured), and the rest of the row is filled with further album recommendations as compact sleeve cards. With no further recommendations the remainder stays blank.
- **Listening experience:** every font in the stat cards is +2 (9.5→11.5, 21→23, 9→11, 9.5→11.5, 10→12, 8→10, 11→13) with rows re-spaced to fill the 122 px tile.
- **Video off by default:** `AppConfig.video_playback_enabled` (serde default false, so existing configs get it without a cold reset) gates every video-stage start: a video search result now caches and plays its audio track only (`YtmAudioOnlyReady`), YtmVideoStreamReady / VideoAudioReady / on_track_started / the open-video-file dialog all respect the flag, and Settings › Downloads Location carries the "Enable music video playback" toggle that restores video.

### 5.25 Recommended carousel, mix discs, flange widening (2026-12-20, no cold reset)

- **Recommended for you:** the compact cards were mashed - variable widths squeezed into leftovers and character-count truncation that could overflow onto the sleeve. The strip is now an Explore-style paged carousel: a sticky `home_rec_offset`, circular ‹ › glass buttons in the section header, fixed fair card widths (min 170 px), and painter clip rects around each text column so it can never cross into the artwork. The #1 feature card is unchanged (snug +2 px).
- **Forgotten favorites & Your Library Mixes:** now album-art vinyl discs at the Albums-view square size (108 px). The full cover art fills the whole disc face (circular texture) with fine groove rings and rim strokes, and an always-visible centre play button - a large white triangle on a dark circle that grows and brightens on hover - marks the click target. Previously the play glyph only appeared when no cover was cached.
- **Cassette flanges:** each art spoke widened by 2 px per side measured at the rim (`2 / rim_inner_r` radians), i.e. 4 px per flange, 6 flanges total.

### 5.26 Strip format parity, width-truncated names, pill tiles, tonearm rest (2026-12-20, no cold reset)

- **Recommended strip:** each card copies the #1 format (100 px sleeve, title, vibe bubble, artist, song count); the bubble is 19 px vs #1's 22 px so #1 keeps significance, the title is 2 points smaller (13.5) and starts past the record sticking out of the sleeve.
- **Recently played / Explore mixes:** names truncate by measured text width (`truncate_to_width`, binary search with real font metrics) so the ellipsis ends exactly at the vinyl record's right edge - CJK titles no longer run over the record.
- **Quick tiles:** New/Top/Videos/HiRes/Clean Content use the Decades/Moods pill format at 38 px; badges are painted directly with the painter because `put_*_at` allocates layout space in a horizontal row and shoved neighbouring pills into each other.
- **Forgotten favorites:** identical presentation to Recently played, with `library_cover_tex` passed into Explore and warmed from the same embedded-cover loads.
- **Tonearm:** park is 77° (start 90.5° confirmed), and the record, arm and media rail move 2 px down to clear the search bar while the parked arm stays off the media buttons.

### 5.27 Tonearm rest 81°, another 2 px, stat cards removed (2026-12-20, no cold reset)

- **Tonearm rest:** the parked angle is now `81°`, keeping the arm well clear of the media buttons at rest.
- **Now Playing interface:** the record, tonearm and media rail move another 2 px down in Classic view (disc `cy` 51→53, rail clamp 22→24, windowed layout +2→+4) so the gimbal never conflicts with the search bar.
- **Home stat cards:** the four listening-experience cards (level with the ReChord logo) were removed; the Home shelf opens directly on the Recommended hero. `listening_stat_card` is kept as an unused helper.

### 5.28 Tonearm rest 83°, Explore buttons 5px left, layout dropdown (2026-12-20, no cold reset)

- **Tonearm rest:** parked angle is now `83°`; the spec test was updated to assert the stylus still stays outside the disc (~1.148R) at the user-tuned angle.
- **Explore header controls:** every right-aligned control (Refresh, View all, carousel ‹ ›, page arrows, Play all, the mix "+") is shifted 5 px left via an `add_space(5.0)` lead inside each right-to-left layout - shared by Mobile and Classic.
- **Switch-layout dropdown:** the rail button now opens a popup (`layout_menu` in `ui/mod.rs`) with all three faces - Vinyl, Poster, Cassette - the active one highlighted with the media-button colour scheme (`button_fill` background, accent tint/stroke/dot). Picking one sets the layout through the new `NowPlayingActions.set_layout`; clicking elsewhere closes it, so switching is always reversible. Wired in both the vinyl rail and the poster rail.

### 5.29 Media rail 3px right (2026-12-20, no cold reset)

- `rail_x` moves 3 px right (offset 34 → 37 from the disc edge) so the media buttons are not crowding the tonearm; the cassette's clear-right region follows the rail automatically.

### 5.30 Media rail: 3/4 cm clearance from the tonearm (2026-12-20, no cold reset)

- The rail offset is now derived from the desired gap: `rail_x = disc + 1.18R + (28 + btn_diam/2 - 0.024R)`, i.e. ≈28 px (3/4 cm at 96 dpi) between the button circles and the gimbal's outer edge, holding at any window size. The cassette's clear-right region follows the rail.

### 5.31 Cassette size parity and search recommendation chain (2026-12-20, no cold reset)

- **Cassette size:** the hero scale now uses the stage WIDTH only (identical in Classic and Mobile) at `* 0.96 * 0.8 * 1.10` - 10% larger than before and exactly the same in both shells. The clear-right cap still keeps the cassette off the media rail; the height clamp only guards very short windows.
- **Search auto-play:** a song started from the Search results always fills the queue with its recommendations. Local seeds now force the chain (`maybe_start_recommendations_ex` with `force`; the fetch resolves a local seed by artist + title), and the video-disabled audio path (`YtmAudioOnlyReady`) and video-audio extraction call `maybe_start_recommendations` like a normal song play.

### 5.32 v1.09 release cut and repo cleanup (2026-12-20, no cold reset)

- The build title is `ReChord PC v1.09`, artifact `ReChord-PC-v1.09.exe`.
- Removed `ReChord-PC-v1.08.exe`, `ReChord-PC-v1.08b.exe`, the merged `ReChord 1.9/` reference tree, the `Screenshots/` renders, and the retired `assets/icon` images.
- The merged v1.9 reference assets are now tracked: `assets/quality/tonearm_flat.png` (required by the build), `cassette.png`, `flanges.png` and `OpenGL.rs` (the spool spec).
- README now advertises v1.09 as the only release.

### 5.33 v1.10 Liquid Glass merge and setup auto-link (2026-12-20, cold reset 1.10 only)

- **Glass UI merged:** `src/ui/glass_renderer.rs` adds the ambient aurora backdrop shader, zero-copy `glBlitFramebuffer` capture, a two-tier Dual-Kawase blur pyramid, rounded-box bevel refraction with dispersion, specular rims and an RAII GL guard; flat OBSIDIAN fills were replaced with glass surfaces across the shell, cards, drawers, rail buttons and all 5 foreground modals.
- **Live controls:** `glass_ui_enabled` (default true) and `glass_blur_intensity` (default 2.15) in Settings > Appearance, serde-defaulted for existing profiles.
- **Cold reset (1.10 only):** the profile was backed up to `%APPDATA%\ReChordPC-backup-1.10` and cleared once so the first-run glass experience could be seen.
- **Setup auto-link:** the setup page's "Finish linking" button was removed. Opening the Google sign-in starts a single background watcher that polls the browser cookie store every 3 s (10 min timeout); when the login appears it links the account, closes the setup gate and redirects to Settings for Media Library setup.
- Artifact `ReChord-PC-v1.10.exe`; `cargo test --all-targets` PASS (5 unit + 1 gif + 3 cassette + 12 spec).

### 5.34 v1.10 polish: poster card, vinyl radius, cassette/rail shift (2026-12-20, no cold reset, not released)

- **Poster view:** the "No Track Playing" card shrinks (`stage.height() * 0.44`, cap 460 px) and starts 40 px below the stage top, clearing the Search bar.
- **Classic vinyl:** the disc radius drops 0.25 cm (9.45 px at 96 dpi, `QUARTER_CM`) so it no longer encroaches on the title card.
- **Cassette + media rail:** both shift 1 cm (37.8 px) right. The rail adds the shift to its gap formula and stays clamped to the stage edge; the cassette adds half the shift on top of its region centre (the region already follows the rail) and is hard-capped at `clear_right - width - 4` so it can never cross the rail.
- Not released: the artifact is rebuilt and committed, but no release was published.

### 5.35 Responsive Now Playing layout engine (2026-12-20, no cold reset, not released)

- The updated `ReChord-Desktop-main` tree was merged: `src/ui/now_playing_layout.rs` is a unified responsive geometry engine shared by Vinyl, Cassette and Poster. It guarantees a header-safe canvas strictly below the Search bar, a shared centre axis matching the centred Search pill (zero drift on standard/wide screens, overflow-only nudge with drawers), a matched hero scale (~58-64% of canvas height) with the artificial pixel ceilings (960/680/345/460) removed, and disjoint vertical bands so the hero never collides with the header or the title/controls stack - from 1024x720 to 4K TVs. `tests/now_playing_layout_spec.rs` pins it; tonearm and flange assets were refreshed.

### 5.36 v1.11: Photorealistic playback is optional (2026-12-20, no cold reset, not released)

- **Default look is the flat tone render:** the vinyl uses the original 1.07-era flat tonearm and the cassette shows flat tone faces - full art or partial art chosen by `cassette_full_art`.
- **Photorealistic playback (Settings > Appearance, Vinyl Appearance modal; `photorealistic_playback`, serde default false):** switches to the photographic tonearm (`tonearm_flat.png`) and the photographic `flanges_mechanism.png` cassette deck.
- Both config fields are serde-defaulted, so an existing v1.10 profile upgrades with no cold reset.
- New specs: `tests/playback_faces_spec.rs` and `tests/portable_storage_spec.rs`.

### 5.37 v1.11 optimization merge and UI round (2026-12-20, no cold reset, not released)

- **Merge:** the updated `ReChord-Desktop-main` tree (crash/optimization fixes) was merged; saved-source timestamps were re-touched so Cargo actually recompiled.
- **Playback options:** the Switch-layout menu lists only Vinyl, Poster and Cassette; the cassette face modes (Spools - partial art, Full Art) are nested as indented sub-rows under Cassette.
- **Track Options position:** the `...` dialog now opens beside its button (`overflow_anchor` from the rail button rect), clamped to the screen; the right-edge anchor is only the fallback.
- **Cassette art chip:** uses the app accent (like Customize Vinyl) instead of the orange brand selection tint.
- **Dropdown corners:** `menu_corner_radius` raised from 6 to 12 so popups show no squared edges.
- **Home = YouTube Music home:** `fetch_ytm_home_sections` (FEmusic_home) feeds the Home tab 1:1 - every shelf in feed order with 150 px cards, per-shelf ‹ › paging, thumbnails via the shared cover cache, and click-to-play; local shelves show until it loads or if it fails (with Retry).
- **Spec harness fix:** `gpu_memory_budget_spec` bounded `paint_composite` with the next `fn destroy(` after it (the renderer-wide destroy sits above it and made the slice panic).

### 5.38 v1.11 black-screen fix merge (2026-12-20, no cold reset, not uploaded)

- The follow-up `ReChord-Desktop-main` tree fixes v1.11 only showing a black screen and brings several feature changes.
- It comes from an older lineage, so a plain copy would have reverted the last round's UI fixes. The seven affected files (main.rs, ui/mod.rs, overflow_menu.rs, poster_layout.rs, settings_view.rs, theme.rs, vinyl_now_playing.rs) were 3-way merged with `git merge-file` against the previous merge base - zero conflicts, both change sets intact.
- Rebuilt as `ReChord PC v1.11` (no cold reset). The push to the repo is held until the rebuilt app is verified. `cargo test --all-targets` PASS (30 tests).

### 5.39 v1.11 black screen: FBO left bound by the glass optimizer (2026-12-20, no cold reset)

- **Symptom:** the v1.11 window opened (title bar visible) but its content was flat black; the process stayed responsive and idle.
- **Reproduction:** launching the build and capturing the desktop showed the black window; setting `glass_ui_enabled=false` made the whole UI render, isolating it to the glass pipeline.
- **Bisection:** temporary env switches skipped the ambient blit, the composites and the blur FBO passes one at a time - the window stayed black even with all of them off, proving the issue was GL state, not any single draw.
- **Root cause:** the optimization merge moved FBO creation into `ensure_tier0_fbos` / `ensure_tier1_fbos`, which run OUTSIDE the `FboPassGuard`. `create_fbo_target` binds the new framebuffer and nothing unbound it, so every later egui primitive (text, images, panels) rendered into the 384x216 offscreen texture and the window only ever showed the clear colour.
- **Fix:** rebind the default framebuffer right after FBO creation in both ensure functions. Verified by relaunching and recapturing the window: the setup page and the Home shell render correctly with glass enabled. All debug switches removed afterwards.

### 5.40 Another no-op merge of the old snapshot (2026-12-20, no cold reset, not synced)

- The re-extracted `ReChord-Desktop-main` was merged again for claimed stuttering / listening-experience / icon-package fixes, but it is the same old v1.10-lineage snapshot: a 3-way merge against the pre-lineage base produced zero new code (the only net change was the version line, restored to v1.11). Rebuilt and re-tested (30 tests pass); the folder and its duplicate archive were deleted.

### 5.41 v1.14 tree merged as v1.11 (2026-12-20, no cold reset)

- `ReChord-Desktop-v1.14` is a genuine descendant of this repo's work: it keeps the Home YouTube shelves (now with per-shelf layouts, straplines and play-all), the anchored Track Options, the nested cassette modes and the glass FBO unbind, and adds its own fixes: richer Home YTM rendering, station/Listen Together shelves, a replay-experience view, portable-storage status, more Settings/vinyl-appearance options and further glass/now-playing changes.
- It did not compile as shipped - two format strings had unescaped quotes (`("{}")` in the portable-storage status and `for "{}".` in a stream-resolve error) - both corrected.
- The window title stays `ReChord PC v1.11` per instruction (the tree labels itself v1.14). `cargo test --all-targets` PASS (38 tests); the folder was deleted after the merge.

### 5.42 Home glyph fix (2026-12-20, no cold reset)

- `IconKind::Home` was drawn as three non-convex polygons through `egui::Shape::convex_polygon`, which produced the giant X seen in both the Classic rail and the Mobile tab bar. It is now an outline house: roof line, walls line and a door rectangle. Verified by launching the rebuilt app and capturing the rail. Rebuilt, 38 tests pass, no release created for v1.11.

### 5.45 Song index: exact row jumps, full-height scaling (2026-12-21, no cold reset)

- The letter strip could jump one group off (A landed on symbols, B on A) because the click stored a group NAME that was resolved later. It now stores the exact ROW recorded for the clicked group (per-list persistent id), so it always lands on that group's first row.
- The strip scales with the full list height: letter height is `list_height / groups` clamped 10-40 px (was capped at 24), the font follows it (up to 26 px) and the strip width follows the font - so on a 27" screen the index fills the whole right edge and is easy to click.
- New unit tests pin the grouping (quote/paren/digit openers -> `#`, Latin and Cyrillic keep their letters, あ/漢/한 script groups) and the display order (A-Z, other alphabets, East Asian scripts, `#` last).

### 5.46 Index row pitch (2026-12-21, no cold reset)

- The remaining "P lands on M" offset was the row pitch: egui's `show_rows` lays rows out with pitch `row_h + item_spacing.y`, but the jump offset used `row * row_h`. Every jump therefore landed short by `row x spacing` pixels - negligible for early groups (A fell into the symbols block) and several groups early for later ones (P fell on M). The jump now multiplies by the same pitch the ScrollArea uses.

### 5.47 Persistent image cache (2026-12-21, no cold reset)

**IMMUTABLE RULE: once an artist, album or song has a cached image, IT IS NEVER RE-SYNCED.** The cache is pulled up as-is; entries are only ever created when they do not already exist. When two providers disagree (an early-career photo vs an older one), the first cached image wins and nothing overwrites it.

- **Analysis:** album covers had no disk cache - embedded art / artwork URLs were re-read on every launch - and the in-memory texture map evicted in arbitrary `HashMap` order at a 140 cap while the Albums grid re-requested every missing cover each frame. That is an endless load/evict loop: constant flicker and a cache that never completes (cards stuck on the default letter cover). Artist photos were disk-cached but evicted at 100 in arbitrary order - the stutter.
- **Persistent cache:** `cache/art/<kind>/<slug>_<hash>.img`, sorted by image kind and shared where the intent matches: `album` (Albums, Songs, Videos, Recently Added, Recently Played, Most Played - a song's image is its album art), `artist` (Artists, Album Artists - one photo per artist reused by every album), `playlist` (Playlists). Genres / Years / Folders draw generated tiles and need no art.
- **Eviction:** deterministic FIFO instead of arbitrary order, caps raised to 512 album covers / 256 artist photos, and the Albums grid pins the album keys currently on screen so a visible cover can never be evicted and re-requested.

### 5.48 Cover cache completion: the dropped-upload loop (2026-12-21, no cold reset)

- **Follow-up analysis:** artist images vanished after scrolling away and back, and the album cache never completed. The disk caches are real and persistent (verified on disk: 814 artist files, 1235 album files under `%APPDATA%\ReChordPC\cache`), so the loss was in the in-memory stage.
- **Root cause:** the frame-budgeted upload queue silently dropped every decoded cover once it reached 256 entries, and the key had already been removed from `cover_pending` - so the view re-requested the cover, it was dropped again, forever. The queue also drained at only 2 uploads per frame.
- **Fixes:** the upload queue is deduped by key and never drops (8 uploads per frame); on-screen artist photos are pinned like album covers (512 texture cap, pinned entries never evicted); the album disk cache now stores a compact 192 px PNG instead of the multi-MB original embedded art.
- The immutable no-resync rule from §5.47 still governs: an existing cached image is used as-is.

### 5.50 v1.12 settings restyle (2026-12-21, no cold reset, not released)

- **Theme** is the first Appearance option: an Android-style segmented slider with System (default blue), Light (white paper; cards stay dark so the white type is readable), Dark (Tidal matte black) and Glass (OpenGL Liquid Glass). It replaces the smoked-chrome / liquid-glass checkboxes; `glass_ui_enabled` is derived from Theme, and frost intensity shows under Glass. `ThemeMode` is serde-defaulted (System) so existing profiles upgrade without a cold reset.
- **Interface shell** combo renamed: Windows / Android.
- **Music Video Playback** replaces the "Desktop FFmpeg / yt-dlp Music Video Stage" as an ON/OFF switch; the 720p cap is now a fixed rule (the setting is retired and forced on at startup).
- Headings renamed: "Appearance", "Linked Accounts", "Listen Together"; every card heading is bold.
- The Vercel add-on knowledge from this project was compiled into `C:\Users\JAESTER\Downloads\Compressed\Vercel\Vercel_2.MD` (contract, deployment via API/CLI, protection, Amazon case study, security, troubleshooting).

### 5.51 Theme identity corrections and permanently resident art (2026-12-21, no cold reset, not released)

- **Theme mapping (analysed against v1.11):** System = the v1.11 navy shell with the cyan accent; Dark = pure Tidal matte black with a muted silver accent (previously it read as System with white highlights); Glass = the glass stage with the animated aurora forced on (previously it read as Dark); Light = white backdrop + light egui chrome, with custom-painted cards kept dark so the app's white type stays readable (moving every hardcoded dark surface to white is a follow-up).
- **Numbers removed** from every Desktop-only option label.
- **Art always resident:** textures are never evicted or offloaded - album covers and artist photos stay in memory until the app closes - and `warm_art_cache` pre-loads the whole library at startup with at most 24 loads in flight, backed by the persistent disk cache.

### 5.52 v1.15 fixes merged (2026-12-21, no cold reset)

- `ReChord-Desktop-v1.15` is a true descendant (it already contains every recent fix) and was merged for its own fixes in the library view, glass shell/renderer, theme, bottom bar and main shell.
- It did not compile as shipped: the Genres empty-state string had unescaped quotes, and `scan_folders` declared a 5-field metadata cache tuple while its producer built only 4 fields (the previous genre was read but never stored). Both corrected.

### 5.53 v1.16 fixes merged (2026-12-21, no cold reset)

- `ReChord-Desktop-v1.16` is a true descendant (already titled v1.12) and was merged for its new fixes.
- It did not compile as shipped: the `LoadingProgress` and `GenreMapDone` match arms had been spliced inside a `tx.send(...)` call in the host-track-resolve thread and were missing from the background-event drain match. The send was repaired and both arms restored to the match.
- `cargo test --all-targets` PASS (40 tests).

### 5.54 v1.17 fixes merged (2026-12-21, no cold reset)

- `ReChord-Desktop-v1.17` is a true descendant (already titled v1.12) and was merged for its fixes. This tree compiled cleanly on the first try.
- `cargo test --all-targets` PASS (41 tests).

### 5.55 v1.13: the letter index in every category (2026-12-21, no cold reset)

- The side index now shows in every Library category except **Years**, **Genres** and **Playlists**: Songs, Videos, Folders, Recently Added / Recently Played / Most Played through the shared track list (`with_index` flag), and Albums, Artists / Album Artists through the shared `build_name_index` + `letter_index_strip` helpers.
- Album grid and artist list jump with `scroll_to_rect` to the clicked letter's first row; the virtualised track list keeps its exact-row `vertical_scroll_offset` jump. Because every category uses the same grouping and strip code, they behave identically to Songs.
- Unit test covers the shared index builder over category-style names (Latin, quoted, Cyrillic, Hangul).

### 5.56 v1.13-Rev2: fixes and the Share snippet (2026-12-21, no cold reset)

- Merged `ReChord-Desktop-v1.13-Rev2` (a true descendant titled v1.13): fixes across the library, Explore, Settings, poster layout, the video module and persistence, the replay experience, plus a new **Share** action - a ShareArrow icon and a share button under the PEQ control in the Now Playing rail that opens the 9:16 story-snippet export.
- The tree did not compile as shipped: a truncated `ReChordLogoMark` icon arm, an unclosed rail share block referencing undefined `rail_rect` / `slot_h`, and a stray `p` painter reference. All were repaired against the previous working code.

### 5.57 v1.13-Rev3 merge (2026-12-21, no cold reset)

- Merged `ReChord-Desktop-v1.13-Rev3` (true descendant) with further fixes and Share-export refinements (per-layout frame styles, source labels).
- Same class of broken drops as before, all repaired: the truncated `ReChordLogoMark` arm with the new Meta-style share glyph spliced inside it (re-ordered and the glyph re-pointed at `painter`), undefined `rail_rect` / `slot_h` in the rail share block, and a `SnippetExportRequest` initializer missing `frame_style`, `source_label` and `layout_snapshot_rgba`.

### 5.58 v1.13-Rev4 Story Snippets merge (2026-12-22, no cold reset)

- Merged `ReChord-Desktop-v1.13-Rev4-Story-Snippets` (true descendant) with further story-snippet export work.
- Repaired two broken drops: `poster_layout` referenced a non-existent `theme_t.surface_elevated` (now `surface_card`), and `snippet_exporter` called `TrackEntry::default()` which does not exist (now an explicit placeholder entry).
- `cargo test --all-targets` PASS (44 tests).

### 5.59 OpenGL fence frame pacing merge (2026-12-22, no cold reset)

- Merged `ReChord-Desktop-main` (true descendant) with GL fence frame pacing, `PATCH_NOTES_v1_14_OPENGL.md` and further fixes.
- Build repairs: `glow::Fence` (a raw `GLsync` pointer) wrapped in a `Send` newtype (`SendFence`) so the renderer state can live in egui context data; a fence block that had been dropped at top level (outside `update()`) was moved back into the frame; the debug-only GL message callback was dropped (glow 0.16 needs `&mut Context`) while `DEBUG_OUTPUT` stays enabled for RenderDoc-style tools.
- `.gitignore` now excludes `ReChord-Desktop-*.zip` release archives.

### 5.43 60 FPS glass clock and the first-letter song index (2026-12-20, no cold reset)

- **60 FPS glass clock:** from the merged `ReChord-Desktop-v1.12` tree - the glass shader animation is locked to a fixed 60 Hz clock (`16,666,667 ns`), with 30 FPS unfocused, 4 FPS on static tabs and 0 FPS idle, reducing glass-mode GPU spikes and crashes.
- **README.md** restored from the repo (it had been deleted from disk).
- **First-letter index:** the Songs/Videos track list shows a right-side strip of index groups for the currently filtered list. Titles group by their first meaningful character: Latin, Cyrillic, Greek and other alphabets keep their uppercased letter, digits fold into `#`, and East Asian scripts group per script (あ for kana, 漢 for Han, 한 for Hangul, plus Thai/Arabic/Hebrew/Devanagari labels). Clicking a group scrolls the virtual list to the first matching row; it is hidden for short lists.
- **v1.10 retired:** local exe, draft release and the v1.10 tag deleted.

### 5.44 Index correctness/scaling, cassette spin parity, warm art cache, local-first queue (2026-12-20, no cold reset, not synced)

- **Letter index:** groups by the FIRST character - punctuation (`"`, `#`, `(`...) folds into `#` instead of borrowing the next letter - sorted A-Z, other alphabets, East Asian scripts, `#` last; entry height is derived from the list height (9-24 px) and the font from the entry, so it scales with the window like the vinyl/cassette/poster heroes.
- **Cassette spin:** both reels share one exact angle (removed the tape-radius rate compensation and the phase offset), so the two spools rotate in lockstep.
- **Album art cache:** the first 140 albums' covers are requested whatever Library section is open, so the Albums grid never opens on first-letter placeholders.
- **Play queue:** recommendation entries matching a library song (title + primary artist) are swapped for the local file entry before queueing, favoring local files over internet streams.
- **Glass FBO guard:** restructured to the v1.12 spec - `FboPassGuard` captured before `ensure_*_fbos` in the backdrop and tier-0 blur passes, `create_fbo_target` restores the previous DRAW/READ framebuffer bindings, and the ambient drift interval is back to 0.16 s.
