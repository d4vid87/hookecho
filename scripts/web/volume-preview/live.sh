#!/usr/bin/env bash
# Isolated web root. Never install a service worker or overwrite the release viewer.
set -euo pipefail
cd "$(dirname "$0")/../../.."
out=target/storm-lab
mkdir -p "$out/dist" "$out/volume"
if [[ ${SKIP_BUILD:-0} != 1 ]]; then
  export RUSTFLAGS="${RUSTFLAGS:-} --cfg getrandom_backend=\"wasm_js\""
  cargo build --locked --profile web --target wasm32-unknown-unknown -p hookecho --lib
  wasm-bindgen --target web --no-typescript --out-dir "$out/dist" --out-name hookecho target/wasm32-unknown-unknown/web/hookecho.wasm
  unset RUSTFLAGS
fi
test -s "$out/dist/hookecho_bg.wasm"
cp web/[a-z]*.js web/*.{png,webmanifest} "$out/"
cp -r web/fonts "$out/"
cp crates/hookecho/assets/severe-warning-chime.mp3 "$out/"
interface_urls=""
for src in crates/hookecho/data/interfaces/*.jpg crates/hookecho/assets/almanac.jpg crates/hookecho/data/setup/{0,1}.jpg; do
  name="$(basename "$src" .jpg)"
  if [[ "$src" == */setup/* ]]; then name="sample$name"; fi
  cp "$src" "$out/dist/interface-$name.jpg"
  interface_urls="$interface_urls\"$name\":\"/dist/interface-$name.jpg\","
done
interface_urls="{${interface_urls%,}}"
# Reuse the staged, optional voice pack when available.
if [[ -d web/voice/tinyasr-0b8ad96c-v1 ]]; then
  mkdir -p "$out/voice"
  cp -r web/voice/tinyasr-0b8ad96c-v1 "$out/voice/"
fi
bundler=scripts/web/bundler
if [[ ! -d "$bundler/node_modules/@mapbox/vector-tile" ]]; then npm ci --prefix "$bundler" --ignore-scripts --no-audit --no-fund; fi
"$bundler/node_modules/.bin/esbuild" scripts/web/volume-preview/tiles.mjs --bundle --minify --format=esm --outfile="$out/volume/tiles.mjs"
node scripts/web/volume-preview/flex-build.mjs "$out/volume/window-flex.mjs"
cp scripts/web/volume-preview/{app.mjs,voice.mjs,layout.mjs,data.mjs,render.mjs,surface.mjs,field.mjs,ground.mjs,geography.mjs,evolution.mjs,gpu.mjs,opacity.mjs,host.mjs,live.mjs,index.html,style.css} web/icon-192.png site/public/fonts/{InterVariable-subset.woff2,Inter-LICENSE.txt} "$out/volume/"
sed -e '/__FAMILY_HUB__/r web/family-hub.js' \
    -e "s#__INTERFACE_URLS__#$interface_urls#" \
    -e 's#__FONT_URLS__#{"Hack-Regular":"/fonts/Hack-Regular.ttf","NotoEmoji-Regular":"/fonts/NotoEmoji-Regular.ttf","Ubuntu-Light":"/fonts/Ubuntu-Light.ttf","emoji-icon-font":"/fonts/emoji-icon-font.ttf"}#' \
    -e 's#__STORM_CHIME_URL__#/severe-warning-chime.mp3#' \
    -e 's/if ("serviceWorker" in navigator)/if (false)/' \
    web/index.src.html > "$out/index.html"
if [[ ${COPY_ONLY:-0} == 1 ]]; then exit; fi
if [[ ! -x target/debug/hookecho ]]; then cargo build --locked -p hookecho --bin hookecho; fi
exec target/debug/hookecho --serve "${PORT:-4364}" --bind 127.0.0.1 --web-root "$PWD/$out"
