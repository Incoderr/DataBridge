#!/usr/bin/env bash
# macOS release image from the two release builds (Apple silicon + Intel):
#
#   installer/package-macos.sh <version>
#
# reads target/{aarch64,x86_64}-apple-darwin/release/databridge, joins
# them into one universal binary (lipo), wraps it in DataBridge.app
# (Info.plist, AppIcon.icns from assets/app.ico) and writes
# dist/databridge-<version>-macos-universal.dmg with an Applications link.
#
# The app is not signed or notarized: on first start macOS asks to
# confirm it (right-click → Open, or System Settings → Privacy & Security).
set -euo pipefail

VERSION="$1"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
WORK="$(mktemp -d)"
APP="$WORK/DataBridge.app"
mkdir -p "$DIST" "$APP/Contents/MacOS" "$APP/Contents/Resources"

lipo -create \
  "$ROOT/target/aarch64-apple-darwin/release/databridge" \
  "$ROOT/target/x86_64-apple-darwin/release/databridge" \
  -output "$APP/Contents/MacOS/databridge"
lipo -info "$APP/Contents/MacOS/databridge"

sed "s/@VERSION@/$VERSION/g" "$ROOT/installer/macos/Info.plist" > "$APP/Contents/Info.plist"

ICONSET="$WORK/AppIcon.iconset"
python3 "$ROOT/installer/icons.py" "$ICONSET" --iconset
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

# Ad-hoc signature: Apple silicon refuses to run unsigned arm64 code.
codesign --force --deep --sign - "$APP"

STAGE="$WORK/dmg"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "DataBridge" -srcfolder "$STAGE" -ov -format UDZO \
  "$DIST/databridge-$VERSION-macos-universal.dmg"

ls -l "$DIST"
