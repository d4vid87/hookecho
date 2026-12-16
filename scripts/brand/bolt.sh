#!/usr/bin/env bash
# Regenerate the bundled Professor artwork. egui animates the eyes inside the glasses.
set -euo pipefail
cd "$(dirname "$0")/../.."
rsvg-convert -w 360 -h 360 --stylesheet <(echo '#eyes { display: none; }') \
    assets/brand/professor-bolt.svg |
    magick png:- +dither -colors 240 -strip crates/hookecho/data/professor-bolt.png
