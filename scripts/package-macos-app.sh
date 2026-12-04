#!/usr/bin/env bash
# Build the SwiftUI macOS app as a universal (arm64 + x86_64) Clanman.app and
# package it as a .zip and .dmg.
#
#   scripts/package-macos-app.sh <version> [out-dir]
#
# Signing is optional and driven by environment variables:
#   MACOS_SIGN_IDENTITY   "Developer ID Application: …" — otherwise ad-hoc signed
#   APPLE_ID, APPLE_TEAM_ID, APPLE_APP_PASSWORD — when all set (and an identity is
#                         given), the app is notarized and stapled.
set -euo pipefail

VERSION="${1:?usage: package-macos-app.sh <version> [out-dir]}"
VERSION="${VERSION#v}"
BUNDLE_VERSION="${VERSION%%-*}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$(mkdir -p "${2:-$ROOT/dist}" && cd "${2:-$ROOT/dist}" && pwd)"
APP="$OUT/Clanman.app"
SLICE_DIR=""
STAGE=""
trap 'rm -rf "${SLICE_DIR:-}" "${STAGE:-}"' EXIT

cd "$ROOT/apps/apple"
# Build each architecture with SwiftPM's native build system, then merge with
# lipo. (A multi-`--arch` build goes through xcbuild, which fails on SwiftTerm's
# build-tool plugin with some Xcode versions.)
# Some SwiftPM versions share one output dir across triples, so copy each slice
# out right after it's built.
SLICE_DIR="$(mktemp -d)"
SLICES=()
for triple in arm64-apple-macosx x86_64-apple-macosx; do
  swift build -c release --product ClanmanMac --triple "$triple"
  bin="$(swift build -c release --product ClanmanMac --triple "$triple" --show-bin-path)/ClanmanMac"
  cp "$bin" "$SLICE_DIR/ClanmanMac-$triple"
  SLICES+=("$SLICE_DIR/ClanmanMac-$triple")
done
UNIVERSAL="$SLICE_DIR/ClanmanMac"
lipo -create "${SLICES[@]}" -output "$UNIVERSAL"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$UNIVERSAL" "$APP/Contents/MacOS/Clanman"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Clanman</string>
  <key>CFBundleDisplayName</key><string>Clanman</string>
  <key>CFBundleIdentifier</key><string>dev.clanman.mac</string>
  <key>CFBundleExecutable</key><string>Clanman</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${BUNDLE_VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APP"
else
  echo "MACOS_SIGN_IDENTITY not set; ad-hoc signing (users must right-click → Open on first launch)."
  codesign --force --sign - "$APP"
fi
codesign --verify --verbose=2 "$APP"

ZIP="$OUT/Clanman-${VERSION}-macos-universal.zip"
DMG="$OUT/Clanman-${VERSION}-macos-universal.dmg"
rm -f "$ZIP" "$DMG"

if [ -n "${MACOS_SIGN_IDENTITY:-}" ] && [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ]; then
  ditto -c -k --keepParent "$APP" "$ZIP"
  xcrun notarytool submit "$ZIP" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
    --password "$APPLE_APP_PASSWORD" --wait
  xcrun stapler staple "$APP"
  rm -f "$ZIP"
fi

ditto -c -k --keepParent "$APP" "$ZIP"

STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Clanman" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null

if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --force --timestamp --sign "$MACOS_SIGN_IDENTITY" "$DMG"
  if [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ]; then
    xcrun notarytool submit "$DMG" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_APP_PASSWORD" --wait
    xcrun stapler staple "$DMG"
  fi
fi

echo "Packaged:"
ls -lh "$ZIP" "$DMG"
