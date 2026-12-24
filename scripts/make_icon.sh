#!/bin/bash
# Regenerate the icon files in assets/ from assets/make_icon.swift.
set -e
cd "$(dirname "$0")/.."

SET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$SET"
swift assets/make_icon.swift assets/icon-1024.png
sips -z 256 256 assets/icon-1024.png --out assets/icon-256.png >/dev/null

for size in 16 32 128 256 512; do
    sips -z $size $size assets/icon-1024.png --out "$SET/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) assets/icon-1024.png --out "$SET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o assets/AppIcon.icns
rm -rf "$(dirname "$SET")"
echo "Icons written to assets/"
