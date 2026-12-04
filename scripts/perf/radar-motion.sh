#!/usr/bin/env bash
# Usage: bash scripts/perf/radar-motion.sh /absolute/path/to/HookEcho.AppImage [4|8]
# Use an isolated X11 window. Set DISPLAY yourself for an existing hardware-backed X11 test session.
set -euo pipefail
binary="$(realpath "${1:?pass a HookEcho binary or AppImage}")"
rate="${2:-4}"
[[ "$rate" == 4 || "$rate" == 8 ]] || exit 2
if [[ -z "${DISPLAY:-}" ]]; then
  exec xvfb-run -a -s "-screen 0 1440x1000x24" bash "$0" "$binary" "$rate"
fi

run="$(mktemp -d "${TMPDIR:-/tmp}/hookecho-motion-native.XXXXXXXX")"
log="$run/app.log"
mkdir -p "$run/config/hookecho" "$run/data" "$run/cache"
printf '{"setup_done":true,"seeded_workspaces":true,"radar_feed":"ArchiveOnly","live_loop_frames":6,"pause_while_panning":false,"mute_alerts":true,"source_animation_speeds":{"radar":%s}}\n' "$rate" >"$run/config/hookecho/settings.json"
export XDG_CONFIG_HOME="$run/config" XDG_DATA_HOME="$run/data" XDG_CACHE_HOME="$run/cache"
export HOOKECHO_GOTO="${HOOKECHO_MOTION_GOTO:-KTLX,-97.28,35.33,8,2013-05-20T20:12:29Z}"
export RUST_LOG="info,hookecho::map_trace=debug,wxdata::stats=debug"
if [[ "${binary,,}" == *.appimage ]]; then
  (cd "$run" && "$binary" --appimage-extract >/dev/null)
  binary="$run/squashfs-root/AppRun"
fi
env -u WAYLAND_DISPLAY "$binary" >>"$log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
echo "Capturing native playback to $log"
window=""
for _ in {1..100}; do
  window="$(xdotool search --onlyvisible --pid "$pid" --name HookEcho 2>/dev/null | tail -1 || true)"
  [[ -n "$window" ]] && break
  kill -0 "$pid" 2>/dev/null || { tail -30 "$log"; exit 1; }
  sleep 0.2
done
[[ -n "$window" ]] || { tail -30 "$log"; exit 1; }
xdotool windowsize "$window" 1440 1000 windowmove "$window" 0 0 windowfocus "$window"
for _ in {1..120}; do
  grep -q 'paint_recorded\|perf: radar ready' "$log" && break
  sleep 0.25
done
xdotool mousemove --window "$window" 650 450 click 1 key space
sleep "${WARMUP_SECONDS:-12}"
echo "perf-marker warm-idle $(ps -o rss= -p "$pid" | tr -d ' ')" >>"$log"
sleep 5
echo "perf-marker warm-wheel $(ps -o rss= -p "$pid" | tr -d ' ')" >>"$log"
for _ in {1..8}; do
  xdotool click --repeat 4 --delay 0 4
  sleep 0.08
  xdotool click --repeat 4 --delay 0 5
  sleep 0.08
done
sleep 4
echo "perf-marker done $(ps -o rss= -p "$pid" | tr -d ' ')" >>"$log"
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true
python3 - "$log" "$rate" <<'PY'
import json
import math
import os
import sys

rows = []
paints = {"warm-idle": [], "warm-wheel": []}
uploads = {}
rss_kib = {}
phase = ""
for line in open(sys.argv[1]):
    if "perf-marker " in line:
        phase, rss = line.split("perf-marker ", 1)[1].split()
        rss_kib[phase] = int(rss)
    if "map_frame " in line and phase == "warm-wheel":
        time, values = line.split("map_frame ", 1)[1].split(" ", 1)
        rows.append((float(time), json.loads(values)))
    if "radar_draw " in line:
        event = json.loads(line.split("radar_draw ", 1)[1])
        if event["stage"] == "upload_requested":
            uploads[event["details"]["token"]] = (event["object"], event["details"].get("display_time"))
        elif phase in paints and (upload := uploads.get(event["details"]["token"])):
            seen = paints[phase]
            if not seen or seen[-1][1] != upload[0]:
                seen.append((event["monotonic_ms"], *upload))
intervals = sorted(t1 - t0 for (t0, a), (t1, b) in zip(rows, rows[1:]) if a[9] and b[9])
expected = 1000 / int(sys.argv[2])
def cadence(events):
    transitions = [(b[0] - a[0], b[2] < a[2]) for a, b in zip(events, events[1:]) if a[2] and b[2]]
    return {
        "distinct_scans": len({event[1] for event in events}),
        "scan_intervals_ms": [ms for ms, _ in transitions],
        "wrap_intervals_ms": [ms for ms, wrap in transitions if wrap],
        "within_one_refresh": sum(abs(ms - (2000 if wrap else expected)) <= 1000 / 60
                                  for ms, wrap in transitions) / len(transitions) if transitions else None,
    }
print(json.dumps({
    "p95_moving_ms": intervals[math.ceil(.95 * len(intervals)) - 1] if intervals else None,
    "rss_kib": rss_kib,
    "playback": {phase: cadence(events) for phase, events in paints.items()},
    "timing_scope": "map preparation and draw submission",
}, indent=2))
if not os.environ.get("ALLOW_UNINSTRUMENTED") and (len(intervals) < 5 or any(len(events) < 3 for events in paints.values())):
    raise SystemExit("Capture lacks moving frames or successive radar draws. See the app log.")
PY
