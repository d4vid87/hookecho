#!/usr/bin/env bash
# Build the browser bundle into web/dist, then serve it with:
#
#   cargo run --release -- --serve 8080 --web-root web
#
# ponytail: plain wasm-bindgen CLI, no trunk — `--serve` already covers the dev-server role, and
# this is one command with no extra config file. Bring in trunk if a hot-reload loop is ever wanted.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"

if ! command -v wasm-bindgen >/dev/null; then
  echo "wasm-bindgen not found. Install it with:" >&2
  echo "  cargo install wasm-bindgen-cli" >&2
  exit 1
fi

# Keep the bundler isolated from the optional developer and Puppeteer installs.
bundler=scripts/web/bundler
esbuild="$bundler/node_modules/.bin/esbuild"
if [[ ! -x "$bundler/node_modules/.bin/tsc" ||
      ! -d "$bundler/node_modules/flexlayout-react" ||
      ! -d "$bundler/node_modules/lucide-react" ||
      ! -d "$bundler/node_modules/@mapbox/vector-tile" ||
      "$("$esbuild" --version 2>/dev/null || true)" != "$(node -p "require('./$bundler/package.json').dependencies.esbuild")" ]]; then
  npm ci --prefix "$bundler" --ignore-scripts --no-audit --no-fund
fi
npm run --prefix "$bundler" typecheck
# Bundle each entry separately so worker, window and Lite keep independent scopes.
bundle() {
  "$esbuild" --log-level=warning --bundle --format=esm --target=es2020 --minify "$@"
}

bash scripts/web/voice-build.sh

# getrandom 0.3 needs this to pick its browser backend; the feature alone isn't enough.
export RUSTFLAGS="${RUSTFLAGS:-} --cfg getrandom_backend=\"wasm_js\""

# `--profile web` is release + opt-level="z", with faster settings for decoding. See the
# `[profile.web]` block in the workspace Cargo.toml.
viewer_features=()
# Six forecast sources and NOAA alert failover add ~60 KB gzip. Forecast
# grids remain on demand and are never bundled in the startup payload.
# Five touch layouts share the existing maps and weather data (+~30 KB gzip).
# Studio navigation, archive search and Signal Glass measure 5,879,014 B gzip.
# Search, storm ranking, Field mode and Studio add ~65 KB gzip. Volume history
# and the OBS controller stay outside the viewer download.
# Compass, GPS and the offline picker add 22,651 B gzip (5,974,125 B total).
# The illustrated toolbar and station panel add 2,223 B gzip (5,976,348 B total).
# Clearline with Inset measures 5,945,692 B gzip. The offline shell caches
# the station artwork and hook mark separately.
# Personal tool sets use the existing radar commands and build the index on first use.
# Binaryen 130 with pane layouts saves ~147 KB raw and ~4 KB gzip over -Os.
viewer_opt=-Oz
# Touch layout adds ~13 KB gzip. Storm volume arrangement stays on demand.
viewer_budget=6030000
if [ "${HOOKECHO_LIGHTWEIGHT:-1}" = 0 ]; then
  viewer_features+=(--no-default-features)
  # Shared scan handling, storm ranking and the site picker also ship in
  # the analyst viewer. Reserve ~9 KB over its measured 5.781 MB gzip.
  viewer_opt=-Os
  viewer_budget=5790000
fi
cargo build --locked --profile web --target wasm32-unknown-unknown -p hookecho --lib "${viewer_features[@]}"
wasm-bindgen --target web --no-typescript \
  --out-dir web/dist --out-name hookecho \
  target/wasm32-unknown-unknown/web/hookecho.wasm

wasm="web/dist/hookecho_bg.wasm"
glue="web/dist/hookecho.js"

# Fold wasm-bindgen's tiny modules into the glue itself, including the worker
# imports. Preserve the WebAssembly import keys verbatim. One content hash
# now covers the complete module graph and no nested fetches are needed.
bundle "$glue" --outfile="$glue" --allow-overwrite

# wasm-opt takes another ~15% off what LTO leaves behind. Convergence saves another ~6 KB gzip
# on the main build, keeping room under the existing cap for analyst controls.
# Optional on purpose: a dev running this on a laptop without binaryen still gets a working bundle,
# just a fatter one. CI installs binaryen, so the deployed bundle is always optimized.
#
# Respect the target features emitted by rustc and wasm-bindgen. Enabling every
# Binaryen feature let the optimizer introduce WebAssembly GC instructions that
# Chromium 108 rejects before startup (unknown heap type -14).
if command -v wasm-opt >/dev/null; then
  # Rust 1.101 emits memory.copy/fill and saturating conversions even when
  # the module lacks feature metadata. Allow those instructions, keeping GC off.
  wasm-opt "$viewer_opt" --enable-bulk-memory-opt --enable-nontrapping-float-to-int \
    --converge "$wasm" -o "$wasm.opt"
  mv "$wasm.opt" "$wasm"
else
  echo "warning: wasm-opt not found (install binaryen) — bundle is ~15% larger than a CI build" >&2
fi

# Check the actual shipping binary. The analyst build intentionally omits the viewer.
if [ "${HOOKECHO_LIGHTWEIGHT:-1}" != 0 ]; then
  node --input-type=module - "$wasm" <<'NODE'
import { readFileSync } from 'node:fs';
const binary = new WebAssembly.Module(readFileSync(process.argv[2]));
const names = new Set(WebAssembly.Module.exports(binary).map(entry => entry.name));
for (const name of ['setup_search', 'latest_storm_volume', 'measured_volume', 'radar_action', 'radar_customize', 'radar_view', 'radar_repaint', 'radar_dock']) {
  if (!names.has(name)) throw Error('Default radar build is missing ' + name);
}
NODE
fi

# Rename generated files in place so /dist/ ships only the immutable, hashed versions.
# Order matters: the glue file names the wasm, so hash the wasm first and rewrite the glue, then
# hash the glue, then rewrite index.html.
hash_of() { sha256sum "$1" | cut -c1-8; }

rm -f web/dist/hookecho_bg-*.wasm web/dist/hookecho-*.js

wasm_hash="$(hash_of "$wasm")"
mv "$wasm" "web/dist/hookecho_bg-$wasm_hash.wasm"
sed -i "s/hookecho_bg\.wasm/hookecho_bg-$wasm_hash.wasm/g" "$glue"

glue_hash="$(hash_of "$glue")"
mv "$glue" "web/dist/hookecho-$glue_hash.js"

# Hash the delivered JS, so helpers can be cached across source-only changes.
helpers=(video-export decode-worker decode-bridge video-player amy-bootstrap feed-fetch web-push)
sources=()
for name in "${helpers[@]}"; do sources+=("web/$name.js"); done
bundle "${sources[@]}" --outdir=web/dist
for name in "${helpers[@]}"; do
  rm -f "web/dist/$name-"*.js
  hash="$(hash_of "web/dist/$name.js")"
  mv "web/dist/$name.js" "web/dist/$name-$hash.js"
  printf -v "${name//-/_}_hash" '%s' "$hash"
done

# The four default font faces, which the web build fetches instead of compiling in (see
# crates/hookecho/src/fonts.rs and web/fonts/README.md). Hashed into /dist/ like everything else,
# so the year-long immutable `_headers` rule covers them and a face is downloaded once, ever.
rm -f web/dist/font-*.ttf
font_urls=""
for face in Hack-Regular NotoEmoji-Regular Ubuntu-Light emoji-icon-font; do
  src="web/fonts/$face.ttf"
  [ -f "$src" ] || { echo "build.sh: missing $src" >&2; exit 1; }
  h="$(hash_of "$src")"
  cp "$src" "web/dist/font-$face-$h.ttf"
  font_urls="$font_urls\"$face\":\"/dist/font-$face-$h.ttf\","
done
# Trailing comma trimmed: this is pasted into the page as a JS object literal.
font_urls="{${font_urls%,}}"

# Keep the layout gallery, setup samples and Almanac art out of the startup wasm. The worker
# discovers these URLs in the generated page and caches them after load.
find web/dist -maxdepth 1 -type f \( -name 'interface-*.jpg' -o -name 'interface-mark-*.png' \) -delete
mark=crates/hookecho/data/mark.png
url="/dist/interface-mark-$(hash_of "$mark").png"
cp "$mark" "web$url"
interface_urls="\"mark\":\"$url\","
for src in crates/hookecho/data/interfaces/*.jpg crates/hookecho/assets/almanac.jpg crates/hookecho/data/setup/{0,1}.jpg; do
  name="$(basename "$src" .jpg)"
  if [[ "$name" == wordmark ]]; then continue; fi
  if [[ "$src" == */setup/* ]]; then name="sample$name"; fi
  url="/dist/interface-$name-$(hash_of "$src").jpg"
  cp "$src" "web$url"
  interface_urls="$interface_urls\"$name\":\"$url\","
done
interface_urls="{${interface_urls%,}}"

# Reuse the native deep chime without putting MP3 bytes on the wasm critical path.
chime="crates/hookecho/assets/severe-warning-chime.mp3"
chime_url="/dist/severe-warning-chime-$(hash_of "$chime").mp3"
rm -f web/dist/severe-warning-chime-*.mp3
cp "$chime" "web$chime_url"

# Amy is deliberately outside the radar wasm and below Cloudflare Pages' 25 MiB file ceiling.
# The voice control fetches these ordered pieces only when spoken alerts are enabled.
"$root/packaging/piper/fetch.sh" web "$root/target/piper/web"
"$root/scripts/web/piper-runtime.sh"
voice_dir="web/voice/amy-medium-39ab474b"
mkdir -p "$voice_dir"
find "$voice_dir" -type f -delete
split -b 20M -d -a 2 "$root/target/piper/web/en_US-amy-medium.onnx" "$voice_dir/model.part-"
cp "$root/target/piper/web/en_US-amy-medium.onnx.json" "$voice_dir/en_US-amy-medium.onnx.json"
chunks="$(find "$voice_dir" -name 'model.part-*' -printf '%f\n' | sort | jq -R . | jq -sc .)"
jq -n --argjson chunks "$chunks" '{voice:"en_US-amy-medium", chunks:$chunks}' > "$voice_dir/manifest.json"

rm -f web/dist/volume-*.{js,woff2}
# Load the React workbench only when the full desktop ribbon appears.
# Keep the dock off the default path. Both entries must share one React runtime.
rm -f web/dist/radar-chunk-????????.js web/dist/radar-preview-*.webp
bundle "radar-ui=$bundler/radar.tsx" "radar-setup=$bundler/startup.tsx" --jsx=automatic --loader:.css=text --legal-comments=inline \
  --loader:.webp=file --asset-names='radar-preview-[name]-[hash]' \
  --splitting --outdir=web/dist --entry-names='[name]' --chunk-names='radar-chunk-[hash]'
radar_file="radar-ui-$(hash_of web/dist/radar-ui.js).js"
startup_file="radar-setup-$(hash_of web/dist/radar-setup.js).js"
rm -f web/dist/radar-{ui,setup}-????????.js
mv web/dist/radar-setup.js "web/dist/$startup_file"
mv web/dist/radar-ui.js "web/dist/$radar_file"
volume_host="$(node scripts/web/volume-preview/build.mjs)"
cp site/public/fonts/Inter-LICENSE.txt web/Inter-LICENSE.txt

# Inline the shared appliance check so it runs before any full-viewer preloads.
# sed's r command silently ignores missing files.
test -s web/family-hub.js || { echo "build.sh: missing web/family-hub.js" >&2; exit 1; }
# web/index.html is generated (gitignored); web/index.src.html is the committed source. Generating
# it rather than sed-ing in place keeps `git status` clean across builds.
sed \
  -e "s#radar/setup.mjs#dist/$startup_file#g" \
  -e "s#__SETUP_ENABLED__#${HOOKECHO_LIGHTWEIGHT:-1}#g" \
  -e "s#radar/ui.mjs#dist/$radar_file#g" \
  -e "s#volume/host\.mjs#dist/$volume_host#g" \
  -e "s#dist/hookecho\.js#dist/hookecho-$glue_hash.js#g" \
  -e "s#dist/hookecho_bg\.wasm#dist/hookecho_bg-$wasm_hash.wasm#g" \
  -e "s#video-export\.js#dist/video-export-$video_export_hash.js#g" \
  -e "s#decode-worker\.js#dist/decode-worker-$decode_worker_hash.js#g" \
  -e "s#decode-bridge\.js#dist/decode-bridge-$decode_bridge_hash.js#g" \
  -e "s#video-player\.js#dist/video-player-$video_player_hash.js#g" \
  -e "s#amy-bootstrap\.js#dist/amy-bootstrap-$amy_bootstrap_hash.js#g" \
  -e "s#feed-fetch\.js#dist/feed-fetch-$feed_fetch_hash.js#g" \
  -e "s#web-push\.js#dist/web-push-$web_push_hash.js#g" \
  -e '/__FAMILY_HUB__/r web/family-hub.js' \
  -e "s#__FONT_URLS__#$font_urls#" \
  -e "s#__INTERFACE_URLS__#$interface_urls#" \
  -e "s#__STORM_CHIME_URL__#$chime_url#" \
  web/index.src.html > web/index.html

# Keep the previous entry point's imports available during wasm optimization.
rm -rf web/dist/snippets

# Derive the complete offline shell (including wasm-bindgen imports) from the generated page.
# Its version includes HTML and helper bytes, so a JS-only fix also installs a new shell.
node scripts/web/shell-assets.mjs web

# Size gate. The wire cost is the compressed size, so that is what is budgeted. Runs here rather
# than in a workflow so a local build fails the same way CI does.
gz_bytes="$(gzip -9 -c "web/dist/hookecho_bg-$wasm_hash.wasm" | wc -c)"
# Compare sizes with the same Binaryen version as CI. Skipping wasm-opt can make
# the raw module larger but its gzip size smaller. The main and Lite viewers
# have independent limits so changes in one cannot mask growth in the other.
budget="${HOOKECHO_WASM_BUDGET:-$viewer_budget}"
printf 'wasm: %s raw, %s gzipped (budget %s)\n' \
  "$(stat -c%s "web/dist/hookecho_bg-$wasm_hash.wasm")" "$gz_bytes" "$budget"
if [ "$gz_bytes" -gt "$budget" ]; then
  echo "build.sh: wasm is over the size budget — every byte here is on the critical path for a" >&2
  echo "  first-time visitor. Trim it, or raise HOOKECHO_WASM_BUDGET deliberately." >&2
  exit 1
fi

# --- The lite viewer (web/lite, deployed at /lite/) -------------------------------------------
#
# A second, much smaller wasm: canvas-2D radar for machines that cannot run the app above. It ships
# from the same origin so it can use the same /proxy, and it is hashed into web/dist so the
# `_headers` immutable rule covers it with no new entry.
cargo build --locked --profile web --target wasm32-unknown-unknown -p hookecho-lite --lib
wasm-bindgen --target web --no-typescript \
  --out-dir web/dist --out-name lite \
  target/wasm32-unknown-unknown/web/hookecho_lite.wasm

lite_wasm="web/dist/lite_bg.wasm"
lite_glue="web/dist/lite.js"
if command -v wasm-opt >/dev/null; then
  wasm-opt -Os -all "$lite_wasm" -o "$lite_wasm.opt"
  mv "$lite_wasm.opt" "$lite_wasm"
fi

rm -f web/dist/lite_bg-*.wasm web/dist/lite-*.js

lite_wasm_hash="$(hash_of "$lite_wasm")"
mv "$lite_wasm" "web/dist/lite_bg-$lite_wasm_hash.wasm"
sed -i "s/lite_bg\.wasm/lite_bg-$lite_wasm_hash.wasm/g" "$lite_glue"

bundle "$lite_glue" --outfile="$lite_glue" --allow-overwrite
lite_glue_hash="$(hash_of "$lite_glue")"
mv "$lite_glue" "web/dist/lite-$lite_glue_hash.js"

# app.js is hashed like the glue rather than served under its own name. It is generated HTML that
# names it, and the two are a matched pair: a browser holding a cached app.js against a newer page
# runs code that expects controls the page no longer has. Pages serves /lite/* with a four-hour
# max-age, so that window was real.
rm -f web/dist/lite-app-*.js
bundle web/lite/app.js --outfile=web/dist/lite-app.js
lite_app_hash="$(hash_of web/dist/lite-app.js)"
mv web/dist/lite-app.js "web/dist/lite-app-$lite_app_hash.js"

# Generated like web/index.html: the committed source keeps plain names, the deployed copy names
# the hashed glue and the hashed page script.
sed -e "s#/dist/lite\.js#/dist/lite-$lite_glue_hash.js#g" \
  -e '/__FAMILY_HUB__/r web/family-hub.js' \
  -e "s#\./app\.js#/dist/lite-app-$lite_app_hash.js#g" \
  web/lite/index.src.html > web/lite/index.html

# The site picker's data, derived from the one committed registry (site/src/data/nexrad-sites.json,
# itself CI drift-checked against wxdata) — not a second source of truth. TDWR sites are dropped:
# the bucket carries no super-res digital products for them.
if ! command -v jq >/dev/null; then
  echo "build.sh: jq not found — it generates web/lite/sites.json" >&2
  exit 1
fi
jq -c '[.[] | select(.network == "nexrad") | {id, city, state, lat, lon}]' \
  site/src/data/nexrad-sites.json > web/lite/sites.json

grep -oh 'dist/[A-Za-z0-9_.-]*' web/lite/index.html | sort -u | while read -r ref; do
  [ -f "web/$ref" ] || { echo "build.sh: web/lite/index.html references missing web/$ref" >&2; exit 1; }
done

lite_gz="$(gzip -9 -c "web/dist/lite_bg-$lite_wasm_hash.wasm" | wc -c)"
# Its own budget: the lite bundle exists to be small, and sharing the app's budget would hide a
# tenfold regression here inside the app's margin.
lite_budget="${HOOKECHO_LITE_WASM_BUDGET:-80000}"
printf 'lite wasm: %s raw, %s gzipped (budget %s)\n' \
  "$(stat -c%s "web/dist/lite_bg-$lite_wasm_hash.wasm")" "$lite_gz" "$lite_budget"
if [ "$lite_gz" -gt "$lite_budget" ]; then
  echo "build.sh: the lite wasm is over its size budget — it is the whole point of that page." >&2
  exit 1
fi

# Alternate HTTP encodings, never additional entries in the offline shell.
rm -f web/dist/hookecho_bg-*.wasm.br web/dist/lite_bg-*.wasm.br web/dist/font-*.ttf.br
node scripts/web/precompress.mjs "web/dist/hookecho_bg-$wasm_hash.wasm" \
  "web/dist/lite_bg-$lite_wasm_hash.wasm" web/dist/font-*.ttf

echo "web/dist ready:"
ls -la web/dist
