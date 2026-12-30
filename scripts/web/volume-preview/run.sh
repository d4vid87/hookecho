#!/usr/bin/env bash
# Local-only research viewer. Regenerate the three archives when a directory is given.
set -eu
cd "$(dirname "$0")/../../.."
out=target/volume-preview
mkdir -p "$out"
if [[ $# -gt 0 ]]; then
  cargo build --locked -p wxdata --features storm-volume --example volume_preview
  for region in 'KTLX -15 8' 'KBMX -20 -76' 'KTLH -28 -14'; do
    read -r station x y <<< "$region"
    target/debug/examples/volume_preview "$1/$station" "$out/$station" "$x" "$y"
  done
fi
for station in KTLX KBMX KTLH; do
  test -s "$out/$station.bin" && test -s "$out/$station.json" || { echo "Provide the archive directory as argument 1" >&2; exit 1; }
done
# Reuse the staged, optional voice pack when available.
if [[ -d web/voice/tinyasr-0b8ad96c-v1 ]]; then
  mkdir -p "$out/voice"
  cp -r web/voice/tinyasr-0b8ad96c-v1 "$out/voice/"
fi
bundler=scripts/web/bundler
if [[ ! -d "$bundler/node_modules/@mapbox/vector-tile" ]]; then npm ci --prefix "$bundler" --ignore-scripts --no-audit --no-fund; fi
"$bundler/node_modules/.bin/esbuild" scripts/web/volume-preview/tiles.mjs --bundle --minify --format=esm --outfile="$out/tiles.mjs"
node scripts/web/volume-preview/flex-build.mjs "$out/window-flex.mjs"
cp scripts/web/volume-preview/{index.html,app.mjs,voice.mjs,layout.mjs,data.mjs,render.mjs,surface.mjs,field.mjs,ground.mjs,geography.mjs,evolution.mjs,gpu.mjs,opacity.mjs,live.mjs,style.css} web/icon-192.png site/public/fonts/{InterVariable-subset.woff2,Inter-LICENSE.txt} "$out/"
exec python3 -m http.server "${PORT:-4363}" --bind 127.0.0.1 --directory "$out"
