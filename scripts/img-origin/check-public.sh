#!/usr/bin/env bash
# Check the bytes visitors receive through the public route, including the renderer and tunnel.
set -euo pipefail

origin="${1:-https://img.hookecho.io}"
image=$(mktemp)
trap 'rm -f -- "$image"' EXIT
result=0
for site in KFWS TDJT; do
  url="${origin%/}/snapshot.png?site=$site"
  if type=$(curl --silent --show-error --fail --location --retry 1 \
    --max-time 30 --output "$image" --write-out '%{content_type}' "$url") &&
    [[ ${type%%;*} == image/png ]] &&
    ffmpeg -nostdin -v error -xerror -f png_pipe -i "$image" -frames:v 1 -f null -; then
    echo "$site public snapshot decoded"
  else
    echo "::error::$site public radar snapshot is unavailable or did not decode ($url)" >&2
    result=1
  fi
done
exit "$result"
