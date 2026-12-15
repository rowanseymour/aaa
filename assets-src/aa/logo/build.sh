#!/bin/sh
# Rebuilds AA's logo, app icons and the README banner.
#
#   assets-src/aa/logo/build.sh
#
# Needs ImageMagick 7 (`magick`) and python3.

src=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$src/../../.." && pwd)
emblem=$src/emblem.jpg
text=AA pointsize=280
font=$root/data/common/Fonts/TrueType/BigShouldersStencilDisplay-800.ttf
outer=452 inner=230
logo=$root/data/aa/Modern/logo.png
icons=$root/packaging/aa/icons
. "$root/assets-src/logo.sh"

python3 "$root/assets-src/banner.py" "$logo" "$root/docs/banner-aa.jpg" "$work" 2304 "rgb(48,50,36)"
echo "wrote $logo, $icons and docs/banner-aa.jpg"
