#!/usr/bin/env bash
# Run under xvfb-run to exercise the packaged window and the X11 keyboard loader.
set -euo pipefail
app="$(realpath "${1:?usage: appimage-x11.sh APPIMAGE}")"
scratch="$(mktemp -d)"
app_pid=
cleanup() {
  if [[ -n "$app_pid" ]]; then
    kill "$app_pid" 2>/dev/null || true
    wait "$app_pid" 2>/dev/null || true
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export XDG_RUNTIME_DIR="$scratch/runtime" XDG_CONFIG_HOME="$scratch/config"
export XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
mkdir -m 700 "$XDG_RUNTIME_DIR"
export APPIMAGE_EXTRACT_AND_RUN=1 LIBGL_ALWAYS_SOFTWARE=1

"$app" >"$scratch/startup.log" 2>&1 &
app_pid=$!
for (( second=0; second<30; second++ )); do
  if ! kill -0 "$app_pid" 2>/dev/null; then
    break
  fi
  if (( second >= 11 )) && xdotool search --onlyvisible --name '^HookEcho' >/dev/null 2>&1; then
    echo 'HookEcho stayed open in Xvfb with a visible X11 window.'
    exit 0
  fi
  sleep 1
done
cat "$scratch/startup.log" >&2
echo 'HookEcho did not keep a visible X11 window open' >&2
exit 1
