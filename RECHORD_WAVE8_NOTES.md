# ReChord Desktop v4.0.0 — Wave 8 Verified Release

Applied directly on top of Wave 7 with **zero `Cargo.toml` / `Cargo.lock` modifications** (`--locked` builds pass completely offline!).

## All Wave 8 Upgrades (Part 1 + Part 2)
1. **Official Rename: `"Tape Reel"` → `"Tape Deck"` (`src/rechord_phase1.rs`, `src/ui/pages.rs`, `src/ui/rechord_faces.rs`, `src/ui/rechord_ui.rs`):**
   - Updated every visible face label, button, tooltip, Settings section, and `"Tape deck appearance"` modal while keeping internal storage key `"tape"` intact so saved settings preserve seamlessly.
2. **Android-Unified 2.5D Speaker Presentation (`7944.mp4`) & Real Rumble Physics (`src/ui/rechord_faces.rs`, `src/ui/rechord_ui.rs`):**
   - Ported Android `SpeakerDriver.kt`'s exact `SpeakerSpring` (9 Hz damped suspension with negative air-draw pullback), `SpeakerBeat` (adaptive peak-normalized onset + bass sway), `SpeakerFollower` (5 Hz lagging center screen), and 26–41 Hz sub-bass micro-rumble into `SpeakerPhysicsState`.
   - Unified the live Speaker with `7944.mp4`: upright circular glass album-art screen inside a brushed metallic bezel with subtle cone rim-glow (NO dark floating circle shadow, falling back to smooth matte dome only when no cover art exists) and clean inner-bezel 280° progress arc with glowing white knob (NO bottom timer pill).
   - **Zero overlapping shadows:** Replaced the 4-circle stepped shadow stack with a single smooth Gaussian shadow texture (`speaker_soft_shadow_texture`, skipped behind photorealistic PNGs which already have their own shadow).
   - **Zero second-quadrant grey arc:** Removed the clipped `175°..275°` vector stroke and replaced it with a continuous 360° cosine-lit procedural rubber surround texture (`speaker_surround_texture`).
   - **Onset-gated ripples:** Soft white air ripples now emit ONLY on strong physical drum kicks (`kick >= 0.58`), never as a constant looping ring.
3. **1:1 Approved v1.18 9:16 Share Video Engine (`src/video_clip.rs`, `src/ui/rechord_ui.rs`, `src/ui/rechord_faces.rs`):**
   - Removed the top mode pill and matched all 6 approved v1.18 reference Share videos (Vinyl, Tape Deck, Speaker × Simple & Photorealistic):
     - Off-edge left-bleed Vinyl with `0.985r` Picture Disc + rotated `tonearm_flat.png` OR refined curved Bezier stylized tonearm (also applied to live playback!).
     - Oversized diagonal dual-reel Tape Deck with 3-prong metallic NAB hubs, concentric lathe sheen over spinning `Full Art`, and either diagonally rotated photographic upper mechanism (`flanges_mechanism.png`) OR stylized 3-pinhole rollers + tilted 2-screw head & dual green/red LED block.
     - Close-up left-bleed (or whole-speaker when `Show the whole speaker` is enabled) bass-rumbling Speaker with upright center cover art and NO rim progress arc or outer shadow halo.
     - Unified bottom HUD: smooth dark gradient vignette, bottom-left Title + Artist + `"Playing from …"` source + live time-synced lyric/romanization line with trailing `›` + horizontal white progress bar with circular thumb knob, bottom-right 8-button frosted glass media rail with accent-tinted vector icons, and clean monochrome white ReChord mark (`liquid-glass-foreground.png`, no dark box!) + `"ReChord"` wordmark at bottom center.
4. **Exact Right-Side Alphabet Letter Scrubber Routing (`src/ui/rechord_ui.rs`):**
   - Sorted `Songs` & `Hi-Res` by `(alpha_bucket_rank(&title), title.to_ascii_lowercase())` matching the exact `A–Z É あ 漢 한 #` order (`#` at bottom), and set `item_spacing.y = 0.0` with exact `55.0` row allocation inside `ScrollArea::show_rows` so clicking or dragging any letter lands on the exact target row with zero cumulative scroll drift across 5,500+ tracks.
