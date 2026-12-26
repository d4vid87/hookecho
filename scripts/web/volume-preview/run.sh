#!/usr/bin/env bash
# Local-only research viewer. Regenerate the three archives when a directory is given.
set -eu
cd "$(dirname "$0")/../../.."
out=target/volume-preview
mkdir -p "$out"
if [[ $# -gt 0 ]]; then
  cargo build --locked -p wxdata --features experimental-volume --example volume_preview
  for region in 'KTLX -15 8' 'KBMX -20 -76' 'KTLH -28 -14'; do
    read -r station x y <<< "$region"
    target/debug/examples/volume_preview "$1/$station" "$out/$station" "$x" "$y"
  done
fi
for station in KTLX KBMX KTLH; do
  test -s "$out/$station.bin" && test -s "$out/$station.json" || { echo "Provide the archive directory as argument 1" >&2; exit 1; }
done
cp scripts/web/volume-preview/{index.html,app.mjs,data.mjs,render.mjs,live.mjs,style.css} web/icon-192.png site/public/fonts/{InterVariable-subset.woff2,Inter-LICENSE.txt} "$out/"
exec python3 -m http.server "${PORT:-4363}" --bind 127.0.0.1 --directory "$out"
