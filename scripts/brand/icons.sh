#!/usr/bin/env bash
# Regenerate the in-app mark and launcher icons from their checked-in sources.
#
# Run it after replacing the master; the outputs are committed, so this is a "make the assets"
# script rather than a build step. Requires librsvg and ImageMagick.
set -euo pipefail
cd "$(dirname "$0")/../.."
src=assets/brand/hookecho-logo.png
[ -f "$src" ] || { echo "icons.sh: missing $src" >&2; exit 1; }

# The same hook used for the social avatar and site header, without a baked-in wordmark.
rsvg-convert --height 128 --page-width 128 --page-height 128 --left 2 \
    site/public/stormfront/mark.svg -o crates/hookecho/data/mark.png

# The 256 px launcher artwork is also used for native tray and window icons.
magick "$src" -resize 256x256 -dither FloydSteinberg -colors 128 -strip \
    PNG8:crates/hookecho/data/logo.png

# PWA icons. 192 and 512 are what web/manifest.webmanifest names.
for s in 192 512; do
    magick "$src" -resize "${s}x${s}" -strip "web/icon-$s.png"
done

# Website navigation, favicon and generated social cards use the same artwork.
cp crates/hookecho/data/logo.png site/public/logo.png

# Windows installer icon: one .ico carrying every size the shell picks from.
magick "$src" -define icon:auto-resize=256,128,64,48,32,16 -strip packaging/windows/icon.ico

# Android uses the current wordless mark from the app and site header. Rasterize
# it directly into each launcher density with room for the adaptive icon mask.
res=android/app/src/main/res
mark=site/public/stormfront/mark.svg
for d in mdpi:108 hdpi:162 xhdpi:216 xxhdpi:324 xxxhdpi:432; do
    dens=${d%%:*}; px=${d##*:}; inner=$((px * 60 / 108))
    rsvg-convert --height "$inner" "$mark" | magick - -background none -gravity center \
        -extent "${px}x${px}" -strip "$res/mipmap-$dens/ic_launcher_foreground.png"
done

rsvg-convert --height 208 "$mark" | magick - -background black -gravity center \
    -extent 256x256 -alpha remove -strip "$res/mipmap-xxxhdpi/ic_launcher.png"

# Preserve the contour of the hook when the system tints themed icons.
magick "$res/mipmap-xxxhdpi/ic_launcher_foreground.png" -channel RGB -fill white \
    -colorize 100 +channel -strip "$res/mipmap-xxxhdpi/ic_launcher_monochrome.png"

echo "icons.sh: regenerated from $src and $mark"
