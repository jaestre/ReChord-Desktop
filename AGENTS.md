# Agent guide - ReChord Desktop

ReChord Desktop is the native Windows music player in this repository (Rust + egui).
It is a fork that continues the ReChord desktop line; the full build history lives in
[DEVELOPMENT.md](DEVELOPMENT.md).

## Layout

- `src/` - the application. `main.rs` is the UI host; `lib.rs` and the modules under it
  (`audio`, `library`, `integrations`, `storage`, `ui`, `video`, `voice`, ...) are the
  reusable core.
- `tests/spec_verification.rs` - spec tests (run with `--all-targets`).
- `examples/` - headless probes (`test_room`, `voice_probe`).
- `assets/` - app icon and Hi-Res badges (embedded at compile time).

## Build

```bat
cargo test --all-targets
cargo build --release
```

`src/Loading.gif` is required by `include_bytes!` but is intentionally not tracked;
place it in `src/` before building (CI writes a placeholder).

## Ground rules

- Never spawn `powershell`, `pwsh` or `cmd` from `src/` (enforced by a unit test). Helper
  processes go through `hidden_command` with `CREATE_NO_WINDOW`.
- Never weaken the search ambiguity filters, and never relabel AAC as FLAC.
- Keep the vinyl Now Playing view free of progress bars/scrubbers.
- Do not commit credentials; secrets belong in the Windows DPAPI vault.

## License

GPL-3.0 - see [LICENSE](LICENSE).
