# Canonical DSD Test Fixture

This folder holds the **default DSD test file** used across all ReChord sandboxes and agent builds whenever testing DSD support:

- **Filename:** `2.Gone With The Wind Piano Arrange ver.dff`
- **Canonical path:** `tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff`
- **Category / Index:** `DSD` (see `DEVELOPMENT.md` Index)
- **Source (Google Drive):** https://drive.google.com/file/d/1I-T19WjjfafeaQzQGQpFFoLh9PvRYbwi/view?usp=drive_link
- **Google Drive file ID:** `1I-T19WjjfafeaQzQGQpFFoLh9PvRYbwi`
- **Environment override:** `RECHORD_TEST_DSD` (or fall back to `tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff`)

## Setup for Sandboxes & Agents

Because the binary `.dff` audio file cannot be downloaded automatically via Google Drive text connectors (and may exceed GitHub's 100 MB non-LFS file limit), place a local copy at:

```text
tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff
```

Or point `RECHORD_TEST_DSD` at the local file path before running the DSD fixture test:

```bash
# macOS / Linux
RECHORD_TEST_DSD="tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff" cargo test --locked -- --ignored dsd_default_fixture --nocapture
```

```powershell
# Windows PowerShell
$env:RECHORD_TEST_DSD = "tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff"
cargo test --locked -- --ignored dsd_default_fixture --nocapture
```

If storing the binary directly inside GitHub:
- If the file is under 100 MB, commit it straight to `tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff`.
- If it is 100 MB or larger, track `tests/fixtures/dsd/*.dff` with Git LFS (`git lfs track "tests/fixtures/dsd/*.dff"`) so pushes are not rejected.

## Required Checks Against This File

Every sandbox verifying DSD support must probe and test `2.Gone With The Wind Piano Arrange ver.dff` for:

1. **Container & compression check:** Run `probe_dsd_file()` and confirm whether the file is uncompressed DSDIFF (`FRM8` / `DSD `) or **DST-compressed** (`CMPR != "DSD "` / `DST ` chunk — if DST-compressed, implement DST decoding or report clearly, never silently fail).
2. **Sample rate & duration:** Verify `bit_rate_hz`, `channels`, `data_offset`, `data_bytes`, `duration_secs`, and metadata (`DIIN`/`DITI`/`DIAR`/`ID3 `).
3. **DoP v1.1 & block reader safety:** Confirm `DsdBlockReader::read_next_planar_msb()` reads start, middle, seeked positions, and final tail block without `read_exact` errors, and verify DoP v1.1 `0x05`/`0xFA` marker alternation + `0x69` silence framing.
4. **Hardware & fallback flow:** Verify WASAPI Exclusive DSD→DSD on a DSD-capable DAC, and verify the unsupported-DAC prompt (`Yes` = streaming `DsdPcmSource`, `No` = universal grey-out + queue auto-skip) on a non-DSD endpoint.

## Test Snippet to Place Inside `src/audio/dsd.rs`

Keep plain `cargo test` offline and hermetic by marking the binary-fixture test `#[ignore]`:

```rust
#[test]
#[ignore]
fn dsd_default_fixture_probes_and_streams() {
    let path = std::env::var_os("RECHORD_TEST_DSD")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dsd/2.Gone With The Wind Piano Arrange ver.dff"));
    assert!(path.is_file(), "missing default DSD fixture at {}; download from https://drive.google.com/file/d/1I-T19WjjfafeaQzQGQpFFoLh9PvRYbwi/view?usp=drive_link", path.display());
    let info = probe_dsd_file(&path).expect("default DSD fixture should probe cleanly");
    assert!(info.channels >= 1 && info.bit_rate_hz > 0 && info.data_bytes > 0);
    let mut reader = DsdBlockReader::open(&path).expect("open default DSD fixture");
    let mut planar = Vec::new();
    let got = reader.read_next_planar_msb(&mut planar, 2).expect("read first DSD block");
    assert!(got > 0);
}
```
