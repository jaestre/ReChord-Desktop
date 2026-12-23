# ReChord-Desktop Speaker Geometry & Rendering Logic (`v1.16` Canonical Spec)

This document is the single source of truth for the Speaker playback face across:
- **Live OpenGL Renderer:** `src/ui/speaker_renderer.rs` (`SpeakerEngine` + `FRAG_SRC`)
- **Live egui Chrome & Shadow:** `src/ui/speaker_now_playing.rs`
- **Offline Audio Envelope & Band Analyzer:** `src/audio/beat_tracker.rs` (`BeatTrackProfile`)
- **9:16 Story Share Video Exporter:** `src/video/snippet_exporter.rs` (`render_speaker_story_base` + `export_fast_animated_speaker_story_mp4`)

Future agents **must read this document before modifying any speaker radius, warp math, shadow, or Share exporter code**.

---

## 1. Historical Roadmap: From Inception to `v1.16`

| Milestone / Revision | What Changed | Why It Was Adjusted / Lessons Learned |
| :--- | :--- | :--- |
| **Phase 1 — Initial Flat Speaker (`v1.15` Base / `Rev2–Rev3`)** | Introduced Simple vector cone (Paper / Woven / Brushed Aluminum) and Photorealistic PNG modes (`speaker_photo_*.png`), single `140 Hz` low-pass `bass_envelope` in `beat_tracker.rs`, and a single full-rim white boom ring (`u_boom_p`, `u_boom_s`). | Worked as a proof of concept, but looked flat 2D, used hardcoded radii (`0.900 / 0.876 / 0.714 / 0.319`), and Share export ran a single-threaded RGBA loop (~20s per 15s clip). |
| **Phase 2 — 2.5D Depth & Fast Share (`v1.15-Rev4` & `Rev5`)** | Upgraded speaker assets to `960×960` 2.5D photorealistic masters, added 2.5D heightfield shading (stepped flange, glossy toroidal surround, recessed dust cap), and introduced YUV420p Fast Share with 16-level pre-baked excursion sprites and GPU encoder probing. | **Two regressions discovered:** (1) `speaker_now_playing.rs` drew 3 stacked `egui::Painter::circle_filled` discs, creating visible hard overlapping shadow rings instead of a feathered shadow; (2) Simple GLSL lighting was ported with Python `+Y` down math into OpenGL `+Y` up NDC, flipping all highlights and shadows upside-down. |
| **Phase 3 — Shadow, GLSL Orientation & DSD Pipeline (`v1.15-Rev7` to `Rev9`)** | Replaced stacked shadow discs with a cached dithered Gaussian shadow texture (`paint_feathered_drop_shadow`), converted GLSL NDC to screen-down (`uv_d = vec2(v_uv.x, -v_uv.y)`), unified 2.5D radii (`0.968 / 0.892 / 0.868 / 0.708 / 0.332 / 0.318`), wired DSD64–DSD1024 playback (`wasapi_engine.rs`, `macos_engine.rs`), and restored Fast Share with `1024`-entry radial boom LUT + `arc_y_lut`/`arc_uv_lut`. | Fixed the upside-down Simple lighting, overlapping shadow rings, and Share speed (~2–4s). However, user testing against the Android reference (`7944.mp4`) showed the animation physics still felt unnatural—sustained bass rumble spammed bright full-edge white blasts nonstop. |
| **Phase 4 — Android Reference Motion Study (`v1.15-Rev10`)** | Measured `7944.mp4` pixel-by-pixel across 41.7s: discovered the Android speaker is a **bidirectional rigid piston** (`93%` inward contraction to `112%` outward expansion) that **elastically compresses/stretches the outer rubber surround** (`r_cone_now .. r_lock`), while the translucent white circle **stays strictly in the middle of the cone** (`u = 0.04..0.54`) and never reaches the outer edge. Added 4-band envelopes + mass-spring-damper physics + adaptive-baseline onset-flux ring gating. | Live GLSL (`speaker_renderer.rs`) adopted the piecewise-continuous elastic-surround warp cleanly. **However, a critical regression was introduced in `snippet_exporter.rs`:** `sc` was patched to `1.0 + 0.145 * exc.tanh()` *without* `fw` or the piecewise-continuous `r_src` mapping, causing the entire rectangular dirty box (`bx0..bx1, by0..by1`) to zoom uniformly and shear against the static `base_yuv` bezel outside the box (visible as a static seam/cut in `7.Maho.2.1 (15s Story).mp4`). |
| **Phase 5 — `v1.16` Unified Piecewise Contract (Current)** | Synchronized `snippet_exporter.rs`'s 16-level sprite bank to use the **exact same piecewise-continuous radial warp (`r_dc_now`, `r_cone_now`, `R_LOCK`)** as `speaker_renderer.rs`, guaranteeing `r_src == rn` for every pixel at `rn >= R_LOCK` (zero seam or static shear at any bounding box or crop, including `whole_view = false`), and codified all rules in this document. | Both live OpenGL and 9:16 Share exports now share one mathematically identical deformation contract. |

---

## 2. Canonical Geometry & Coordinate Contract

All speaker radii are normalized to the half-size of the speaker quad (`half_q = quad_d * 0.5`) in **screen-down coordinates (`+X` right, `+Y` down)**:

| Constant | Value | Physical Role | Movable? |
| :--- | :---: | :--- | :---: |
| `R_RIM` | `0.968` | Outer basket rim / alpha edge | **NEVER** (100% locked) |
| `R_RING_IN` | `0.892` | Inner edge of 8-screw mounting flange | **NEVER** (100% locked) |
| `R_ARC` | `0.8857` | 280° circular progress groove & bead | **NEVER** (100% locked) |
| `R_LOCK` | `0.868` | Outer edge of rubber surround (lock boundary) | **NEVER** (boundary where `r_src == r_base`) |
| `R_CONE_OUT` | `0.708` | Rest outer edge of cone / inner edge of rubber | **YES** (`r_cone_now = clamp(R_CONE_OUT * cone_scale, R_DC + 0.22, R_LOCK - 0.044)`) |
| `R_CONE_IN` | `0.332` | Inner cone tint mask start | Follows cone |
| `R_DC` | `0.318` | Rest dust-cap radius (recessed `+0.010` on `+Y`) | **YES** (`r_dc_now = R_DC * cap_scale`) |

### Mandatory Piecewise-Continuous Warp Equation
Both `speaker_renderer.rs` (GLSL) and `snippet_exporter.rs` (CPU sprite bank) **must** evaluate the exact same 4-zone radial mapping for a signed displacement `disp` in `[-0.95 .. +1.25]`:

```text
cone_scale = (disp >= 0.0) ? (1.0 + 0.145 * tanh(disp * 1.15)) : (1.0 + 0.082 * tanh(disp * 1.15))
cap_scale  = (disp >= 0.0) ? (1.0 + 0.140 * tanh(disp * 1.15)) : (1.0 + 0.078 * tanh(disp * 1.15))

r_cone_now = clamp(R_CONE_OUT * cone_scale, R_DC + 0.22, R_LOCK - 0.044)
r_dc_now   = R_DC * cap_scale

if r_base <= r_dc_now:
    r_src = r_base / cap_scale                                 // Zone 1: Rigid dust cap
else if r_base <= r_cone_now:
    t     = (r_base - r_dc_now) / (r_cone_now - r_dc_now)
    r_src = mix(R_DC, R_CONE_OUT, t)                           // Zone 2: Moving cone
else if r_base <= R_LOCK:
    t     = (r_base - r_cone_now) / (R_LOCK - r_cone_now)
    r_src = mix(R_CONE_OUT, R_LOCK, t)                         // Zone 3: Elastic rubber surround
else:
    r_src = r_base                                             // Zone 4: 100% static bezel/screws!
```

**Why this eliminates static seams forever:**
At `r_base == R_LOCK`, `t == 1.0`, so `r_src == R_LOCK == r_base` identically. Every pixel outside `R_LOCK` (the outer groove, the 280° progress arc, the 8 screws, and the flange) has **zero displacement** (`r_src == r_base`), so it blends seamlessly with any static `base_yuv` or cropped `whole_view = false` viewport with zero shear line.

---

## 3. Acoustic Physics & Ring Rules

1. **4-Band Mass-Spring-Damper Cone (`BeatTrackProfile::sample_bands`):**
   - **Sub-Bass (`20–60 Hz`):** Deep, inertial bidirectional breathing (`cone_scale` expanding outward to thin the rubber surround and recoiling inward on release).
   - **Mid-Bass (`60–200 Hz`):** Snappy kick punch + crisp negative back-stroke recoil.
   - **Mids (`200 Hz–2.5 kHz`):** Restrained mid-cone articulation (`~10–25%` of bass travel).
   - **Treble (`2.5–16 kHz`):** Calm woofer (`< 4%` micro-flutter).
2. **Adaptive-Baseline Onset-Flux Ring Gating:**
   - Never trigger rings from raw bass amplitude—sustained 808 rumble raises the moving baseline so rings **only fire on genuine upward transients**.
   - Ghost kicks (`e < 0.36`) move the cone with **no ring**.
3. **Middle-Cone-Contained Rings (Never Reach Outer Edge):**
   - Every ring starts right outside `r_dc_now` (`u = 0.04`) and dissipates strictly inside the middle of the cone (`max_u <= 0.54`, hard-clipped by `mid_clip` before `0.72` of the cone span).
   - Peak alpha is capped at `<= 0.44` (never blinding `0.88` full-rim white blasts).

---

## 4. Do's and Don'ts for Future Agents

### DO
- **DO** keep `R_RIM`, `R_RING_IN`, `R_LOCK`, `R_CONE_OUT`, `R_CONE_IN`, and `R_DC` identical across `speaker_renderer.rs` and `snippet_exporter.rs`.
- **DO** convert OpenGL NDC `v_uv` to screen-down `uv_d = vec2(v_uv.x, -v_uv.y)` once at the top of `FRAG_SRC` so overhead lighting (`L_key = normalize(vec3(-0.22, -0.68, 0.70))`) matches CPU/Pillow assets 1:1.
- **DO** guarantee `r_src == r_base` for all `r_base >= R_LOCK` in every CPU sprite bank and GLSL shader.
- **DO** test both `whole_view = true` (centered) and `whole_view = false` (cropped large speaker) in Share exports whenever touching `bx0..bx1, by0..by1` or `r_src`.
- **DO** render the outer 2.5D drop shadow via a feathered Gaussian texture (`paint_feathered_drop_shadow`) or smooth analytical Gaussian falloff.

### DON'T
- **DON'T** scale `dx, dy` uniformly inside a rectangular dirty box (`bx0..bx1, by0..by1`)—that shears the outer bezel and screws against the static background outside the box.
- **DON'T** use `egui::Painter::circle_filled` loops for shadows—egui draws razor-sharp unfeathered discs that stack into visible dark rings.
- **DON'T** trigger white rings on raw RMS bass level or let rings travel past `0.72` of the cone span into the rubber surround.
- **DON'T** forget to update `snippet_exporter.rs` whenever `speaker_renderer.rs` geometry or physics changes.


---

## 5. Phase 6 (`v1.16` Clean Rebuild) — Off-Screen Bead Underflow & Full 2.5D Parity

### The "Creeping Horizontal Strip" Bug (`snippet_exporter.rs`)
- **Symptom:** In cropped `whole_view == false` Speaker Share exports (`cx = 200, cy = 580, r_arc = 690.85`), a `~62 px` horizontal band of distorted/frozen cone texture slowly crept upward across the entire speaker width as the clip played.
- **Root Cause:** On the left half of the 280° progress arc (`130° → 180°`), the scrubber bead's X-coordinate is negative (`bx ≈ -426`, `bx + pad ≈ -396`). `kmax_x` omitted `.max(0)` before casting `as usize`, causing `-396_i32 as usize` to wrap to `usize::MAX` and clamp to `STORY_WIDTH (1080)`. The bead loop then ran across the entire screen width (`px = 0..1080`) for `py = kmin_y..kmax_y` (`62 px`), overwriting the animated warped cone with static `base_rgb`.
- **Mandatory Rules Added:**
  1. **NEVER cast a signed `i32` pixel bound `as usize` without `.clamp(0, max_i32)` first.**
  2. **ALWAYS early-exit off-screen overlay loops** (`if bx + pad < 0.0 || bx - pad >= STORY_WIDTH as f32 || ...`) before computing integer bounds.
  3. **NEVER double-blend `base_ref` with `fg_raw` alpha** inside the sprite bank — composite `fg_raw` directly onto the warped speaker RGB.
  4. **ALWAYS restrict sprite-to-YUV writes via a `dirty_2x2` mask (`rn <= 0.872`)** so no rectangular bounding-box boundary (`y = by1`) can ever create a luma seam against `base_yuv`.
  5. **ALWAYS preserve all 3 Simple finishes** (Paper / Woven / Brushed Aluminum), `dc_cast`, 3D Philips screw cross-slots, `u_cap_excursion`, and convex dust-cap dome specular when updating `speaker_renderer.rs` `FRAG_SRC`.
  6. **ALWAYS compute genuine 4-band crossover filters** (`60 Hz` LP, `60–200 Hz` BP, `200–2500 Hz` BP, `>2500 Hz` HP) in `beat_tracker.rs` rather than scalar multiples of a single bass envelope.
