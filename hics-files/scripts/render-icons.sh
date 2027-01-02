#!/usr/bin/env bash
# Rebuild from the illustrated 1024 px master and the optical small-size drawing.
set -euo pipefail
cd "$(dirname "$0")/.."
icons=data/icons/hicolor
for size in 16 22 24 32 48 64 96 128 192 256 512; do
    dest="$icons/${size}x$size/apps/org.hics.Files.png"
    mkdir -p "$(dirname "$dest")"
    if ((size <= 32)); then
        rsvg-convert -w "$size" data/icons/compact.svg -o "$dest"
    else
        magick "$icons/1024x1024/apps/org.hics.Files.png" -resize "${size}x$size" -strip "$dest"
    fi
done
# GitHub proxies SVGs without loading external image resources.
cd ..
source_svg=$(mktemp .cover.XXXXXXXX.svg)
trap 'rm -f "$source_svg"' EXIT
sed 's|../../hics-files/|hics-files/|' docs/media/cover.svg > "$source_svg"
rsvg-convert "$source_svg" -o docs/media/cover.png
