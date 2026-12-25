#!/usr/bin/env bash
set -euo pipefail
BIN_PATH="${1:?usage: stage_portable_phase1.sh <path-to-bitchord-exe> <out-dir>}"
OUT_DIR="${2:?usage: stage_portable_phase1.sh <path-to-bitchord-exe> <out-dir>}"
mkdir -p "$OUT_DIR/bin"
cp "$BIN_PATH" "$OUT_DIR/"
cp LICENSE README.md "$OUT_DIR/"
if [ -f installer/portable.txt ]; then cp installer/portable.txt "$OUT_DIR/"; fi
for tool in ffmpeg.exe ffprobe.exe FFMPEG-LICENSE.txt yt-dlp.exe deno.exe; do
  if [ -f "bin/$tool" ]; then cp "bin/$tool" "$OUT_DIR/bin/"; fi
done
