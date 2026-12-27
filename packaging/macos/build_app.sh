#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds SongStreamer.app (and a zip for sharing).
#   packaging/macos/build_app.sh            → target/macos/SongStreamer.zip
#   packaging/macos/build_app.sh --install  → additionally installs to /Applications
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
DIST="$ROOT/target/macos"
# Assemble on the system volume: FAT/exFAT drives add "._" files that break code signing.
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/songstreamer-app.XXXXXX")"
APP="$STAGE/SongStreamer.app"
trap 'rm -rf "$STAGE"' EXIT

echo "→ Baue Release (Version $VERSION) …"
cargo build --release -p songstreamer
cargo build --release -p songstreamer --example make_icon

echo "→ Erzeuge App-Paket …"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$DIST"
cp "target/release/songstreamer" "$APP/Contents/MacOS/songstreamer"
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"

echo "→ Erzeuge Symbol …"
ICONSET="$STAGE/AppIcon.iconset"
mkdir -p "$ICONSET"
"target/release/examples/make_icon" "$STAGE/icon_1024.png" >/dev/null
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" "$STAGE/icon_1024.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z "$d" "$d" "$STAGE/icon_1024.png" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

echo "→ Signiere (ad hoc) …"
xattr -cr "$APP"
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict "$APP"

rm -f "$DIST/SongStreamer.zip"
ditto -c -k --keepParent "$APP" "$DIST/SongStreamer.zip"
cp "$STAGE/icon_1024.png" "$DIST/icon_1024.png"
echo "✓ Zip: $DIST/SongStreamer.zip"

if [[ "${1:-}" == "--install" ]]; then
  rm -rf "/Applications/SongStreamer.app"
  ditto "$APP" "/Applications/SongStreamer.app"
  echo "✓ Installiert: /Applications/SongStreamer.app"
fi
