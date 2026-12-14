<p align="center">
  <img src="assets/rechord_icon.png" alt="ReChord" width="112" />
</p>

<h1 align="center">ReChord Desktop</h1>

<p align="center">
  A bit-perfect audiophile music player for Windows, built natively in Rust with egui.
</p>

<p align="center">
  <b>Windows</b> · <b>GPL-3.0</b> · <b>v1.08</b>
</p>

> ReChord Desktop is an independent, unofficial client. It is not affiliated with, endorsed by, or
> connected to YouTube, Google, Spotify, Apple, TIDAL, or any other music service. It plays what you
> are allowed to play and hosts no media itself.

## Releases

**v1.08 is the only available release.** It is the single supported build in this repository
(`ReChord-PC-v1.08.exe`). There are no older releases to download - v1.06, v1.07a and the other
pre-1.08 builds were retired.

## What it is

ReChord Desktop is a native Windows music player with a bit-perfect audio path, a Hi-Res media
library, TIDAL add-on support, YouTube Music integration, synced lyrics, Listen Together rooms and
two UI shells (Classic desktop and Mobile) you can switch between in Settings.

## Features

**Playback**
- WASAPI output with Exclusive bit-perfect mode for USB DACs, automatic DAC detection and optional auto-release of the exclusive lock when paused.
- 64-bit PEQ (Peace-compatible 10-band), DAC-aware AutoEQ tuning, spatial audio.
- Gapless track advancing, volume normalisation helpers and a live audio pipeline view with a fidelity score.

**Music sources**
- TIDAL add-on support with strict lossless verification (16-bit FLAC minimum - AAC is never relabelled as FLAC), add-on priority ordering and ON/OFF switches.
- YouTube Music search, streaming and music-video playback through yt-dlp.
- Local files: FLAC, M4A, MP3, OGG, WAV, DSF and more; video (MP4, MKV, AVI, WebM...).

**Media Library**
- Multi-folder watching, album grid with real cover art, artist pages, playlists and Smart Mixes, per-track right-click menu (Edit information, Properties, See Artist, Go to file).
- Downloads from TIDAL/YTM land in the library folder you choose.

**Player UI**
- Now Playing with Vinyl and Poster skins, groove-drag seeking, a 100-song non-repeat Smart Shuffle and an exact unshuffle.
- Play Queue with the Video Radio chain, draggable lyrics drawer with blur-focus, synced lyrics with CJK romanisation.
- Classic and Mobile shells, switched in Settings → Appearance (the UI relaunches; the queue keeps playing).

**Extras**
- Listen Together rooms over the BitChord relay protocol.
- Discord Rich Presence (local IPC only, explicit consent).
- Windows DPAPI vault for every credential - no plaintext secrets in config files.

## Install

Download `ReChord-PC-v1.08.exe` and run it on Windows 10/11. No installer is required.

## Build from source

Requires Rust (stable) and the Windows toolchain.

```bat
cargo build --release
```

The output is `target\release\rechord.exe`.

> **Note:** the animated spinner asset `Loading.gif` is intentionally not distributed in this
> repository; it must be placed in `src\` before a source build will compile.

## Credits

This project only exists because of the people below. Thank you, sincerely.

- **[ReChord](https://github.com/dabestakoh/ReChord) by [@dabestakoh](https://github.com/dabestakoh)** -
  the Android app which shares this name and whose UI language, feature set and hundreds of careful
  design decisions shaped this desktop version. The artist pages, listening-experience cards, tag
  editor, playback architecture and countless details were studied from it. Profound thanks for
  building ReChord in the open under GPL-3.0.
- **[Bitchord Desktop Revived](https://github.com/LoserDenji/Bitchord-Desktop-Revived) by
  [@LoserDenji](https://github.com/LoserDenji)** - the desktop foundation this fork is based on. Its
  Rust/egui architecture, audio stack and years of accumulated fixes are the reason a Windows
  ReChord could exist at all. Enormous thanks for carrying that project.
- **Upstream [BitChord](https://github.com/kushagrasinghx/BitChord) by
  [@kushagrasinghx](https://github.com/kushagrasinghx) and contributors** - the original Android
  project and community that everything ultimately descends from.
- The open-source libraries that do the heavy lifting: **egui/eframe**, **Symphonia**, **wasapi-rs**,
  **ureq**, and the rest of the Rust ecosystem.

## License

GPL-3.0 - see [LICENSE](LICENSE). This repository keeps the license it inherited from its upstreams.
