#!/usr/bin/env bash
# Regenerate the desktop tile decoder after updating the web bundler lockfile.
set -eu
cd "$(dirname "$0")/../.."
modules=scripts/web/bundler/node_modules
if [ ! -x "$modules/.bin/esbuild" ]; then
  npm ci --prefix scripts/web/bundler --ignore-scripts --no-audit --no-fund
fi
echo "export { VectorTile } from '@mapbox/vector-tile'; export { default as Pbf } from 'pbf';" |
  (cd "$modules/.." && ./node_modules/.bin/esbuild --bundle --format=esm --minify) > web/vendor/broadcast-tiles.js
cat "$modules/@mapbox/vector-tile/LICENSE.txt" "$modules/@mapbox/point-geometry/LICENSE" "$modules/pbf/LICENSE" > web/vendor/broadcast-tiles.LICENSE
