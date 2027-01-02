#!/usr/bin/env bash
# Stage just desktop integration without rebuilding the complete Cargo workspace.
set -euo pipefail
base=$(mktemp -d "${TMPDIR:-/var/tmp}/hics-icons.XXXXXXXX")
trap 'rm -rf -- "$base"' EXIT
cmake -S . -B "$base/build" -G Ninja -DCMAKE_INSTALL_PREFIX=/usr
DESTDIR="$base/root" cmake --install "$base/build" --component Icons
share="$base/root/usr/share"
desktop="$share/applications/org.hics.Files.desktop"
desktop-file-validate "$desktop"
icon=$(sed -n 's/^Icon=//p' "$desktop")
[[ "$icon" == org.hics.Files ]]
for size in 16 22 24 32 48 64 96 128 192 256 512 1024; do
    asset="icons/hicolor/${size}x$size/apps/$icon.png"
    cmp "data/$asset" "$share/$asset"
    [[ $(magick identify -format '%wx%h' "$share/$asset") == "${size}x$size" ]]
done
asset="icons/hicolor/symbolic/apps/$icon-symbolic.svg"
cmp "data/$asset" "$share/$asset"
rsvg-convert "$share/$asset" -o "$base/symbolic.png"
echo "PASS desktop entry, 12 PNG sizes and symbolic icon"
