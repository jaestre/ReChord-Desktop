#!/bin/sh
# One-command ReChord macOS Portable builder:
#   ./macos/build_portable.sh [arm64|x86_64]
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

ARCH="${1:-$(uname -m)}"
case "$ARCH" in
    arm64|aarch64)
        ARCH_LABEL="arm64"
        TARGET="aarch64-apple-darwin"
        ;;
    x86_64|amd64)
        ARCH_LABEL="x86_64"
        TARGET="x86_64-apple-darwin"
        ;;
    *)
        echo "Unsupported architecture: $ARCH (use arm64 or x86_64)" >&2
        exit 1
        ;;
esac

VERSION="$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)"
export MACOSX_DEPLOYMENT_TARGET=11.0

echo "=== Building ReChord Desktop v${VERSION} macOS Portable (${ARCH_LABEL}) ==="
find locales -name .DS_Store -delete 2>/dev/null || true

if [ "${RUN_TESTS:-0}" = "1" ]; then
    echo "-> cargo test --locked --target ${TARGET}"
    cargo test --locked --target "$TARGET"
fi

echo "-> cargo build --release --locked --target ${TARGET}"
cargo build --release --locked --target "$TARGET"

STAGE="out/ReChord-Portable-v${VERSION}-macos-${ARCH_LABEL}"
rm -rf "$STAGE" "${STAGE}.zip"
mkdir -p "$STAGE"

sh macos/bundle.sh "target/${TARGET}/release/bitchord" "$VERSION" "$STAGE" portable
cp README.md LICENSE macos/README_PORTABLE.txt "$STAGE/"

cat > "$STAGE/First Launch (Remove Quarantine).command" <<'EOF'
#!/bin/sh
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
xattr -dr com.apple.quarantine "$DIR/ReChord.app" 2>/dev/null || true
open "$DIR/ReChord.app"
EOF
chmod 755 "$STAGE/First Launch (Remove Quarantine).command"

ditto -c -k --norsrc --keepParent "$STAGE" "${STAGE}.zip"
SIZE="$(du -h "${STAGE}.zip" | awk '{print $1}')"
echo "=== Created macOS Portable Archive ==="
echo "  Folder: ${STAGE}"
echo "  ZIP:    ${STAGE}.zip (${SIZE})"
