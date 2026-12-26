# ReChord Desktop v1.20.17 Verified Release

Built on top of your latest `ReChord-Desktop-main.zip` (`45,379,285` bytes), adopting the new `1.20.<wave>` versioning convention across `Cargo.toml`, `Cargo.lock`, About, diagnostics, and Plex headers while keeping all dependencies locked (`--locked` offline builds safe) and Wave 16's speaker motion & behavior permanently locked.

## All 7 Changes in v1.20.17
1. **Wave 16 Speaker Motion Locked + Center Cap Shadow Removed (`src/ui/rechord_faces.rs`, `src/video_clip.rs`):**
   - Preserved Wave 16's exact Speaker physics, zero buzzing, zero cone flash glare, zero rubber white ring, and sparse ripples untouched.
   - Removed the offset dark drop-shadow crescent behind the Speaker center cap in both live view and Share exports.
2. **New `1.20.17` Version Convention (`Cargo.toml`, `Cargo.lock`, `src/ui/pages.rs`, `src/logging.rs`, `src/rechord_servers.rs`):**
   - Bumped `version = "1.20.17"` in `Cargo.toml` and root `Cargo.lock` entry; About, diagnostic log bundles, and Plex client headers derive directly from `env!("CARGO_PKG_VERSION")` (`v1.20.17`).
3. **Complete Credits in Settings › About (`src/ui/pages.rs`):**
   - Added full dedicated credit entries for **ReChord by @dabestakoh**, **Bitchord Desktop Revived by @LoserDenji**, **Upstream BitChord by @kushagrasinghx and contributors**, **ytm-rs by @grapedjuice**, **BitChord-PC-Continued by @jackychan4891**, **nxfu / ForkChord / Sonora / Mochy-Music**, and the Rust ecosystem (`egui/eframe`, `Symphonia`, `wasapi-rs`, `reqwest`), with 6-line wrapping so no credit is truncated.
4. **Removed Duplicate Downloads Controls from Settings › Advanced (`src/ui/storage.rs`):**
   - Removed `"Manage downloads"` and `"Or"` / `"Choose where downloads are saved"` from Advanced › Storage since **Settings › Downloads** already owns download folder settings.
5. **Photorealistic Tape Deck Dynamic Scaling (`src/ui/rechord_faces.rs`):**
   - Tightly cropped the empty transparent borders out of `clean_tape_mechanism_texture()` (`x=196..1832, y=96..1122` -> `1636×1026`), boosting live Photorealistic Tape Deck scale by **+25.2%** so its reels scale proportionally with Simple Tape Deck.
6. **East Asian Lyrics Overhaul (`src/lyrics.rs`):**
   - Ported **KuGou** synced lyrics (`Provider::KuGouSynced`, directly from Android 1.32.5 `KuGou.kt` with credit stripping & instrumental notice filtering).
   - Added **NetEase Cloud Music** (`Provider::NeteaseSynced`) synced lyrics for Japanese, Korean, Chinese, anime, and tokusatsu tracks.
   - Upgraded **PaxSenix / Apple Music** search to try `jp` and `kr` storefronts first when the track has East Asian script.
   - Upgraded **LRCLib** with fuzzy `q=` fallback and CJK bracket/punctuation stripping (`（）`, `【】`, `「」`, `〜`, `-TV ver.-`).
7. **Local-Track Radio Error Fix (`src/ui/actions.rs`):**
   - Intercepted `local:` tracks in `Action::Open(Target::Song) | Action::Radio` so they queue a real Local Music radio mix (same artist first + shuffled local tracks) instead of sending `local:<hash>` to YouTube's radio API (`"nothing to line up after local:..."`).
