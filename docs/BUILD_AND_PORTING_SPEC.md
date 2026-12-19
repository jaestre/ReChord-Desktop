# ReChord PC — Quick Build Guardrails

> Read `../AGENT_HANDOFF_INSTRUCTIONS.md` for the full specification.

1. **Zero PowerShell:** `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` on line 1 of `src/main.rs`; `wasapi = "=0.27.0"` COM only; `platform::process_utils::hidden_command` for any helper binary.
2. **Rigid Outer-Edge Stylus:** Fixed pivot `(cx + 0.96R, cy - 0.82R)`, constant rigid arm `L_eff = 1.4159R` (flat photographic tonearm about its gimbal pivot, gimbal centre `(674.5, 160)` and left-side cartridge stylus `(601.5, 723.5)` in `tonearm_flat.png`), exact angles: `77.0°` (park; arm clear of the disc, stylus `1.272R`, never encroaching on the media buttons), `90.5°` (track start at `0:00`, stylus just inside the very outer edge at `0.989R`), `116.31°` (inner groove `0.425R`). The whole arm is nudged `5px` down (and the record + rail `2px`) so the gimbal base clears the page search bar.
3. **Un-mirrored Vinyl Artwork:** GLSL shader flips texture V (`0.5 - ruv.y * 0.5`).
4. **Full 10-Band Persistent Peace PEQ:** Exact RBJ High-Shelf math (`0.000 dB` error at flat), full-width responsive 10-column layout, and permanent `.txt` storage in `%APPDATA%\ReChordPC\peq_presets\`.
5. **Non-Overlapping 3-Zone Layout:** `SidePanel::left` (Nav) -> `SidePanel::right` (Lyrics / Queue) -> `CentralPanel` (Now Playing / Library / YTM / PEQ / Add-ons / Settings).
