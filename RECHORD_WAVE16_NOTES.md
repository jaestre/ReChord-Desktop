# ReChord Desktop v4.0.0 — Wave 16 Verified Release

Surgical visual parity release built directly on your latest `ReChord-Desktop-main.zip` (`45,378,695` bytes), with `Cargo.toml` and `Cargo.lock` byte-identical (`--locked` offline builds safe) and all 14 orphaned upstream `.rs` files excluded.

## All 4 Wave 16 Fixes
1. **Pixel-Verified Tape Deck Share Strands (`src/video_clip.rs`):**
   - Verified directly against the rendered `blit_rotated_image` pixel grid (`244, 260, -45°`): left strand now starts directly inside the bottom-left roller wheel's opaque tangent (`(84.0, 379.0)` → `(14.0, 650.0)`) and right strand starts directly inside the top-right roller wheel's opaque top tangent (`(330.0, 66.0)` → `(660.0, 74.0)`), both drawn underneath the rollers and underneath both reel flanges with **0 px gap**.
2. **Eliminated Speaker Cone White Flash Glare (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Removed all four flat white/black `circle_filled` flash overlays that were lighting up the cone on every push in both live view and Share (Simple & Photorealistic).
3. **Eliminated White Ring on Simple Speaker Rubber Surround (`src/ui/rechord_faces.rs`):**
   - Removed the leftover `painter.circle_stroke(center, crest_r, ...)` ring from Simple Speaker's surround branch completely.
4. **1.18-Accurate Speaker Ripples (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Restored exact 1.18 `SpeakerDriver.kt` beat onset thresholds (`rise > 0.10`, `peak.max(0.15)`), restricted live ripples to genuine heavy bass hits (`kick >= 0.72` with `0.60 s` cooldown and subtle `0.18` alpha), and removed constant beat-ripple spam from Share Speaker clips to match 1.18's clean Share output 1:1.
