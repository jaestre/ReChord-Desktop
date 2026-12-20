#!/bin/sh
# Build ReChord.app (and optional portable .zip) from a compiled macOS binary:
#   macos/bundle.sh target/release/rechord 1.11.0 out [portable]
#
# When `portable` is passed:
# - Embeds `Contents/Resources/portable.txt` BEFORE code signing so ReChord stores
#   config, library, PEQ presets, and caches in a `data/` folder beside `ReChord.app`
#   (automatically guarding against macOS App Translocation if opened inside Downloads).
# - Packages `$out/ReChord-macOS-Portable.zip` via `ditto -c -k --keepParent` so
#   bundle permissions, symlinks, and signatures stay intact without needing a .dmg.
#
# Optional environment variables:
# - CODESIGN_IDENTITY: defaults to `-` (ad-hoc local signing). Set to your
#   "Developer ID Application: ..." identity to enable Hardened Runtime + timestamps.
# - RECHORD_BUNDLE_BIN_DIR: optional directory containing `ffmpeg`, `ffprobe`, or
#   `yt-dlp` binaries to bundle inside `ReChord.app/Contents/Resources/bin/`.
set -eu

bin=${1:-}
version=${2:-}
out=${3:-}
kind=${4:-}

if [ -z "$bin" ] || [ -z "$version" ] || [ -z "$out" ]; then
    echo "usage: $0 <binary> <version> <out dir> [portable]" >&2
    exit 1
fi

if [ ! -f "$bin" ]; then
    echo "error: binary not found at $bin" >&2
    exit 1
fi

here=$(cd "$(dirname "$0")" && pwd)
if [ -f "$here/../assets/rechord_icon.png" ]; then
    icon="$here/../assets/rechord_icon.png"
elif [ -f "$here/../assets/icon/icon.png" ]; then
    icon="$here/../assets/icon/icon.png"
else
    echo "error: ReChord icon not found in assets/rechord_icon.png" >&2
    exit 1
fi

mkdir -p "$out"
app="$out/ReChord.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cp "$bin" "$app/Contents/MacOS/rechord"
chmod 755 "$app/Contents/MacOS/rechord"

# macOS CFBundleVersion expects numeric X.Y.Z without pre-release suffixes.
clean_ver=${version#v}
clean_ver=${clean_ver%%-*}
sed "s/@VERSION@/$clean_ver/g" "$here/Info.plist" > "$app/Contents/Info.plist"

# Build full 10-slot Retina iconset -> Contents/Resources/ReChord.icns
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
iconset="$tmp/ReChord.iconset"
mkdir -p "$iconset"
for spec in \
    16:16x16 \
    32:16x16@2x \
    32:32x32 \
    64:32x32@2x \
    128:128x128 \
    256:128x128@2x \
    256:256x256 \
    512:256x256@2x \
    512:512x512 \
    1024:512x512@2x
do
    px=${spec%%:*}
    name=${spec#*:}
    sips -z "$px" "$px" "$icon" --out "$iconset/icon_${name}.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/ReChord.icns"

# Optionally bundle helper tools (ffmpeg, ffprobe, yt-dlp) into Contents/Resources/bin/
helper_src="${RECHORD_BUNDLE_BIN_DIR:-$here/bin}"
if [ -d "$helper_src" ]; then
    mkdir -p "$app/Contents/Resources/bin"
    for tool in ffmpeg ffprobe yt-dlp; do
        if [ -f "$helper_src/$tool" ]; then
            cp "$helper_src/$tool" "$app/Contents/Resources/bin/$tool"
            chmod 755 "$app/Contents/Resources/bin/$tool"
        fi
    done
fi

# Seal portable.txt into Contents/Resources BEFORE signing so the code signature stays valid.
if [ "$kind" = "portable" ]; then
    cp "$here/portable.txt" "$app/Contents/Resources/portable.txt"
fi

identity="${CODESIGN_IDENTITY:--}"
if [ "$identity" = "-" ]; then
    if [ -d "$app/Contents/Resources/bin" ]; then
        for helper in "$app/Contents/Resources/bin/"*; do
            [ -f "$helper" ] && codesign --force --sign - "$helper"
        done
    fi
    codesign --force --sign - "$app"
else
    if [ -d "$app/Contents/Resources/bin" ]; then
        for helper in "$app/Contents/Resources/bin/"*; do
            [ -f "$helper" ] && codesign --force --options runtime --timestamp --sign "$identity" "$helper"
        done
    fi
    codesign --force --options runtime --timestamp --sign "$identity" "$app"
fi

echo "Built $app"

if [ "$kind" = "portable" ] && command -v ditto >/dev/null 2>&1; then
    zip_path="$out/ReChord-macOS-Portable.zip"
    rm -f "$zip_path"
    ditto -c -k --keepParent "$app" "$zip_path"
    echo "Packaged portable archive $zip_path"
fi
