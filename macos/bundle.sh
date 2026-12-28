#!/bin/sh
# Build ReChord.app from a compiled binary:
#   macos/bundle.sh target/aarch64-apple-darwin/release/bitchord 1.20.19 out [portable]
set -e

bin=$1
version=$2
out=$3
kind=$4
[ -n "$bin" ] && [ -n "$version" ] && [ -n "$out" ] || { echo "usage: $0 <binary> <version> <out dir> [portable]"; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
icon="$here/../assets/rechord_icon.png"
[ -f "$icon" ] || icon="$here/../assets/icon/icon.png"
app="$out/ReChord.app"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/ReChord"
chmod 755 "$app/Contents/MacOS/ReChord"
sed "s/@VERSION@/${version%%-*}/g" "$here/Info.plist" > "$app/Contents/Info.plist"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
set=$tmp/ReChord.iconset
mkdir "$set"
for spec in 16:16x16 32:16x16@2x 32:32x32 64:32x32@2x 128:128x128 256:128x128@2x 256:256x256; do
    sips -z "${spec%%:*}" "${spec%%:*}" "$icon" --out "$set/icon_${spec#*:}.png" >/dev/null
done
iconutil -c icns "$set" -o "$app/Contents/Resources/ReChord.icns"

[ "$kind" = portable ] && cp "$here/portable.txt" "$app/Contents/Resources/portable.txt"

codesign --force --sign - "$app/Contents/MacOS/ReChord"
codesign --force --sign - "$app"
echo "Made $app (version $version${kind:+, $kind})"
