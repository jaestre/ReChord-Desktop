# ReChord PC v1.9 (Source Redesign)

Built from `ReChord-Desktop-main.zip` with screenshots, videos, and legacy binaries excluded.

## Key UI Redesign Updates
- **Unified Deep Obsidian Midnight-Navy Theme** (`src/ui/theme.rs`, `src/ui/glass_shell.rs`, `src/ui/settings_view.rs`): `#0b1020` canvas, `#121a30` / `#17213b` cards, `1px #243254` borders, and `#e65c28` active accents across Classic and Mobile-on-PC views.
- **4-Tier Unstretched Source Quality Badges** (`src/ui/badges.rs`): 1:1 square `Hi-Res AUDIO` sticker for >= 24-bit lossless, `Dolby Atmos` spatial wordmark, `Lossless` badge for 16-bit lossless, and crisp `MP3` / `AAC` tags for lossy files.
- **Immutable Classic Navigation Order** (`src/main.rs`): `Home` -> `Now Playing` -> `Library` -> `Equalizer` -> `Explore` -> `Settings`, with persistent media bar hidden on `Now Playing`.
