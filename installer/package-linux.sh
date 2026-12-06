#!/usr/bin/env bash
# Linux release packages from target/release/databridge (built natively on
# the CI runner of that architecture):
#
#   installer/package-linux.sh <version> <x86_64|aarch64>
#
# -> dist/databridge-<version>-linux-<arch>.tar.gz   (unpack anywhere)
#    dist/databridge-<version>-linux-<arch>.deb      (Debian / Ubuntu, nfpm)
#    dist/databridge-<version>-linux-<arch>.rpm      (Fedora / RHEL / openSUSE, nfpm)
#    dist/databridge-<version>-linux-<arch>.AppImage (runs anywhere, appimagetool)
#
# Needs `nfpm` and `appimagetool` on PATH (the workflow downloads them).
# All four carry the same binary, desktop entry and icons.
set -euo pipefail

VERSION="$1"
ARCH="$2"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/target/release/databridge"
DIST="$ROOT/dist"
NAME="databridge-$VERSION-linux-$ARCH"
WORK="$(mktemp -d)"
mkdir -p "$DIST"

echo "Shared libraries the binary needs:"
readelf -d "$BIN" | grep NEEDED || true

# Icons: hicolor PNGs from app.ico plus the scalable logo.
ICONS="$WORK/icons"
python3 "$ROOT/installer/icons.py" "$ICONS"

# Filesystem tree shared by every format (installed under /usr).
TREE="$WORK/tree"
install -Dm755 "$BIN" "$TREE/usr/bin/databridge"
install -Dm644 "$ROOT/installer/linux/databridge.desktop" "$TREE/usr/share/applications/databridge.desktop"
for png in "$ICONS"/*.png; do
  size="$(basename "$png" .png)"
  install -Dm644 "$png" "$TREE/usr/share/icons/hicolor/${size}x${size}/apps/databridge.png"
done
install -Dm644 "$ROOT/assets/logo.svg" "$TREE/usr/share/icons/hicolor/scalable/apps/databridge.svg"

# tar.gz: the binary with its desktop entry and icon, run in place.
TAR="$WORK/$NAME"
mkdir -p "$TAR"
cp "$BIN" "$TAR/"
cp "$ROOT/installer/linux/databridge.desktop" "$TAR/"
cp "$ICONS/256.png" "$TAR/databridge.png"
cp "$ROOT/README.md" "$TAR/"
tar -C "$WORK" -czf "$DIST/$NAME.tar.gz" "$NAME"

# deb + rpm. nfpm expands ${VAR} in version/arch but not in content paths,
# so the manifest is rendered here first.
NFPM_ARCH="$([ "$ARCH" = x86_64 ] && echo amd64 || echo arm64)"
sed -e "s|@VERSION@|$VERSION|g" -e "s|@NFPM_ARCH@|$NFPM_ARCH|g" -e "s|@TREE@|$TREE|g" "$ROOT/installer/linux/nfpm.yaml" > "$WORK/nfpm.yaml"
nfpm package --config "$WORK/nfpm.yaml" --packager deb --target "$DIST/$NAME.deb"
nfpm package --config "$WORK/nfpm.yaml" --packager rpm --target "$DIST/$NAME.rpm"

# AppImage: the same tree as an AppDir.
APPDIR="$WORK/DataBridge.AppDir"
cp -a "$TREE" "$APPDIR"
cp "$ROOT/installer/linux/databridge.desktop" "$APPDIR/databridge.desktop"
cp "$ICONS/256.png" "$APPDIR/databridge.png"
ln -s usr/bin/databridge "$APPDIR/AppRun"
# appimagetool is itself an AppImage: extract-and-run needs no FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" appimagetool --no-appstream "$APPDIR" "$DIST/$NAME.AppImage"

ls -l "$DIST"
