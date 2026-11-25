#!/bin/sh
# wrat's icon and logo, from the SVGs in this folder.
#
#   brand/make.sh                  the README images in docs/brand and docs/icon.png
#   brand/make.sh --icns OUT.icns  the app icon at every size macOS wants
#
# Needs rsvg-convert (brew install librsvg) and, for --icns, iconutil (macOS).
#
#   icon.svg     the app icon: four bars on a near-black tile, 1024 px
#   mark.svg     the four bars alone, for any background
#   logo.svg     the bars and the wordmark, ink for light backgrounds
#   menubar.svg  the menu-bar template, 18 pt drawn at 36 px
#
# The app draws the same shapes itself (src/icon.rs, src/tray.rs) for the
# palette-coloured versions; the numbers there follow these files.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
command -v rsvg-convert >/dev/null || { echo "brand/make.sh: rsvg-convert not found (brew install librsvg)" >&2; exit 1; }

if [ "${1:-}" = "--icns" ]; then
    out=$2
    tmp=$(mktemp -d)
    set=$tmp/AppIcon.iconset
    mkdir -p "$set"
    for spec in 16:icon_16x16 32:icon_16x16@2x 32:icon_32x32 64:icon_32x32@2x 128:icon_128x128 \
                256:icon_128x128@2x 256:icon_256x256 512:icon_256x256@2x 512:icon_512x512 1024:icon_512x512@2x; do
        size=${spec%%:*}
        rsvg-convert -w "$size" -h "$size" "$here/icon.svg" -o "$set/${spec#*:}.png"
    done
    iconutil -c icns "$set" -o "$out"
    rm -rf "$tmp"
    exit 0
fi

docs=$(cd "$here/.." && pwd)/docs
out=$docs/brand
mkdir -p "$out"
cp "$here/icon.svg" "$out/wrat-icon.svg"
rsvg-convert -w 1024 -h 1024 "$here/icon.svg" -o "$out/wrat-icon.png"
rsvg-convert -w 256 -h 256 "$here/icon.svg" -o "$docs/icon.png"
cp "$here/mark.svg" "$out/wrat-mark.svg"
rsvg-convert -h 256 "$here/mark.svg" -o "$out/wrat-mark.png"
# Logo: dark ink on light backgrounds, light ink on dark ones.
cp "$here/logo.svg" "$out/wrat-logo-light.svg"
sed 's/#14121a/#f6f3ee/' "$here/logo.svg" > "$out/wrat-logo-dark.svg"
for v in light dark; do
    rsvg-convert -h 320 "$out/wrat-logo-$v.svg" -o "$out/wrat-logo-$v.png"
done
cp "$here/menubar.svg" "$out/wrat-menubar.svg"
rsvg-convert -w 36 -h 36 "$here/menubar.svg" -o "$out/wrat-menubar.png"
echo "wrote $out and docs/icon.png"
