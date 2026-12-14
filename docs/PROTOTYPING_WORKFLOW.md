# ReChord PC — Full-Product Verification Workflow

Every build of ReChord PC is compiled directly as the complete production binary (`cargo build --release` -> `target\release\rechord.exe`) rather than a stripped prototype.

1. **Automated Regression Gate:** Run `cargo test --all-targets` before every build (`tests/spec_verification.rs` verifies zero PowerShell calls, exact outer-edge stylus math, 0.000 dB flat PEQ math, persistent `.txt` preset round-trip, LRC timestamp sync, Media Library ratings/playlists, Custom Add-on persistence, 16 Vinyl finishes, and DAC brand detection).
2. **1:1 Visual Parity Verification:** Compare live screenshots of `rechord.exe` against the 8 Android UI PNGs and `Vinyl.zip` in `reference_assets/`.
3. **Hardware USB DAC Matrix:** Verify smooth `PollingExclusive` playback across 44.1 / 48 / 96 / 192 kHz FLACs on Cirrus Logic (`iBasso DC-Series`, `Fosi DS2`, `Shanling UA`), ESS/XMOS (`Topping`, `FiiO`, `Fosi ZD3/ZH3`), and generic UAC2 (`YULINGLONG`, `JCALLY`, Apple USB-C) DACs.
