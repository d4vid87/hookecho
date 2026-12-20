#!/usr/bin/env bash
# Isolated web root. Never install a service worker or overwrite the release viewer.
set -euo pipefail
cd "$(dirname "$0")/../../.."
out=target/storm-lab
mkdir -p "$out/dist" "$out/volume"
if [[ ${SKIP_BUILD:-0} != 1 ]]; then
  export RUSTFLAGS="${RUSTFLAGS:-} --cfg getrandom_backend=\"wasm_js\""
  cargo build --locked --profile web --target wasm32-unknown-unknown -p hookecho --lib --features experimental-volume
  wasm-bindgen --target web --no-typescript --out-dir "$out/dist" --out-name hookecho target/wasm32-unknown-unknown/web/hookecho.wasm
  unset RUSTFLAGS
fi
test -s "$out/dist/hookecho_bg.wasm"
cp web/[a-z]*.js web/*.{png,webmanifest} "$out/"
cp -r web/fonts "$out/"
cp crates/hookecho/assets/severe-warning-chime.mp3 "$out/"
cp scripts/web/volume-preview/{app.mjs,data.mjs,render.mjs,host.mjs,live.mjs,index.html,style.css} web/icon-192.png site/public/fonts/{InterVariable-subset.woff2,Inter-LICENSE.txt} "$out/volume/"
sed -e '/__FAMILY_HUB__/r web/family-hub.js' \
    -e 's#__FONT_URLS__#{"Hack-Regular":"/fonts/Hack-Regular.ttf","NotoEmoji-Regular":"/fonts/NotoEmoji-Regular.ttf","Ubuntu-Light":"/fonts/Ubuntu-Light.ttf","emoji-icon-font":"/fonts/emoji-icon-font.ttf"}#' \
    -e 's#__STORM_CHIME_URL__#/severe-warning-chime.mp3#' \
    -e 's/if ("serviceWorker" in navigator)/if (false)/' \
    -e '/await init({ module_or_path: module });/a\        await import("./volume/host.mjs");' web/index.src.html > "$out/index.html"
if [[ ${COPY_ONLY:-0} == 1 ]]; then exit; fi
if [[ ! -x target/debug/hookecho ]]; then cargo build --locked -p hookecho --bin hookecho; fi
exec target/debug/hookecho --serve "${PORT:-4364}" --bind 127.0.0.1 --web-root "$PWD/$out"
