# ReChord Desktop v4.0.0 — Drop 1 (Compile-Clean Core, Local Library, DSD & Recap)

Built directly on top of your compiling `ReChord-Desktop-main.zip` (`45,322,509` bytes) using the same `ReChord-Desktop-main/` root folder for clean extraction.

## Included in Drop 1
1. **ReChord Branding & Icons:** Replaced `assets/icon/icon.png`, `icon.ico`, `logomark.png`, window title (`ReChord`), tray strings (`locales/en-US/window.ftl`), and `installer/bitchord.iss` (`AppName "ReChord"`).
2. **Recursive Subfolder Scanning:** Fixed `src/ui/account.rs` (`pick_local_folder` and `add_local`) to recursively import all nested subfolders via `crate::local::collect_audio_files_recursive` + remembered watched folders + one-click **Rescan folders**.
3. **11-Category Local Music Library + Format Stickers:** Added top-level **Local Music** sidebar page (`Page::LocalMusic`) with all 11 categories (`Songs`, `Artists`, `Albums`, `Album Artists`, `Genres`, `Years`, `Folders`, `Playlists`, `Recently Added`, `Recently Played`, `Most Played`) and **DSD / Hi-Res / Lossless / Lossy** format stickers on Local Music and BitChord song rows (`widgets::track_row`).
4. **Real DSD64–DSD1024 Playback:** Ported `src/audio/dsd.rs` and wired `.dsf`/`.dff` probing & polyphase FIR decimation (`DsdBlockReader::open`, `DsdDecimator::new`, `decimate_planar_msb`) into `src/local.rs::open()` (`Format::PcmF32`), controlled via **Settings › Playback › DSD Playback** (30/50 kHz LPF, 0/+3/+6 dB gain).
5. **Sleeved Vinyl Albums View:** Unfolding vinyl disc sliding 1/3 out on hover in both `Local Music › Albums` and `Library › Albums` (`widgets::card_sized`), controlled via **Settings › Appearance › Sleeved Vinyl Albums**.
6. **Play Queue Auto-Fill (Media Library vs. Streaming):** Wired `QueueAutofillSource` into `src/ui/playback.rs::top_up()` with pills under `Autoplay similar songs` in `shell.rs::queue_list()` and **Settings › Playback › Play Queue Auto-Fill**.
7. **My Listening Experience & ReChord Recap:** Added top-level **Recap** sidebar page (`Page::Recap`) with `All Time` / `This Month` / `This Week` tabs and live `crate::local::record_play()` tracking in `playback.rs::start_current()`.
8. **Portable FFmpeg Bundling:** Updated `.github/workflows/release.yml` and `installer/bitchord.iss` to ship `bin\ffmpeg.exe`, `bin\ffprobe.exe`, and `bin\FFMPEG-LICENSE.txt` plus **Settings › Advanced › Bundled Tools**.
