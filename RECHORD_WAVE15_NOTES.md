# ReChord Desktop v4.0.0 — Wave 15 Verified Release

Built directly on top of your latest `ReChord-Desktop-main.zip` (`45,376,346` bytes) — preserving all local edits (`ui::picking`, `SpeakerRipple` / `SpeakerPhotoLayer` derives, `&[]` preview arg), keeping `Cargo.toml` and `Cargo.lock` byte-identical (`--locked` offline builds safe), stripping the UTF-8 BOM from `src/ui/rechord_faces.rs`, excluding the 14 orphaned upstream `.rs` files, and leaving **all Photorealistic renders visually untouched**.

## All 4 Wave 15 Fixes
1. **Eliminated Speaker Buzzing / "Electrocuted" Strobe (Simple & Photorealistic, Live & Share — `src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Removed the artificial 24 Hz + 39 Hz post-spring sine-wave oscillation (`rumble`) that aliased on 60 Hz screens into constant high-frequency buzzing.
   - Restored pure 1.18 `SpeakerDriver.kt` motion (`SpeakerSpring` 9 Hz damped suspension + `SpeakerBeat` onset/sway + gentle 0.7/1.9 Hz `speakerBreath` + 5 Hz lagging `SpeakerFollower` + beat-driven white `SpeakerRipples`).
2. **Exact v1.18 Simple Speaker Look Across All 9 Finishes (Photorealistic Untouched! — `src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - **Slim dark outer frame (`r = 0.882..1.00`) & plump jet-black glossy rubber surround (`SPEAKER_SURROUND_OUTER = 0.892`, `SPEAKER_CONE_FRACTION = 0.745`)** matching v1.18 side-by-side silhouettes (`PHOTO_CONE_FRACTION = 0.720` stays strictly separate so Photorealistic renders are 100% untouched).
   - **Paper:** Restored crisp 19 corrugated pressed concentric ribs + rich saturated colors (removed washed-out milky lift in `resolve_speaker_base_rgb`).
   - **Woven:** Tightened 45° 2×2 carbon/Kevlar mesh to `scale = 44.0` with deeper dark thread crevices.
   - **Brushed aluminum:** Crisp `64`-ring concentric radial lathe grooves + sharp diagonal light/dark metallic wedges.
3. **Custom Color Picker Wheel In Front of Appearance Modal (`src/ui/rechord_faces.rs`):**
   - Gated `ctx.move_to_top(...)` and scrim click dismissal in `show_appearance_modal()` with `if !egui::Popup::is_any_open(ctx)` so egui's Custom Color wheel always renders in front of the modal and clicking inside it never dismisses the modal.
4. **1.18 Photorealistic Tape Deck Share Strands, Flange Rim & NAB Hub (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Tightened the upper mechanism crop (`x=796..1342, y=98..348`) to trim off the old horizontal protruding tape tails, and drew only the two clean straight outer tangent tape strands directly from the rotated roller edges into the two reels (eliminating all forked/stray black lines).
   - Upgraded `draw_real_reel_flange()` to 1.18's sculpted dark metallic 3D outer flange bevel + sleek `0.094r` 3-prong NAB hub.
