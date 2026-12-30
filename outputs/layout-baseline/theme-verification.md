# Shared roads and theme release checks

Web build `hookecho_bg-a125a313.wasm` and the optimized Linux binary were built with the standard viewer defaults. Midnight and its Obsidian map remain the initial selection. The web module used 6,014,619 of the 6,030,000 allowed gzip bytes.

## Functional results

- The default Rust workspace passed 2,047 tests. Separate runs passed 42 GPU tests and two MP4 timing tests. The remaining 99 ignored checks were outside these runs.
- All 198 JavaScript tests and 54 release and announcement tests passed. Clippy, ESLint, TypeScript, browser startup and Linux X11 launch passed.
- All twelve themes and their Dallas screenshots passed the setup and in-app checks. All ten FlexLayout templates passed. Phone and touch tests used Chromium emulation.
- Switching to Porcelain in linked radar preserved the selected products, camera and replay times. A separate Copper map selection persisted when reopening the viewer.
- Dallas replay kept KFWS scan `KFWS20191021_022431_V06` at `2019-10-21T02:28:27.532Z` across Ridge and Orbit. All 12 relief and 35 imagery requests succeeded. Offline startup with the HTTP cache cleared retained all 23 layout and theme thumbnails.

## Timing check still open

Chromium 159 with Vulkan on an RTX 4080 used the optimized viewer, Midnight, a 1440 × 1000 viewport and six archived KTLX volumes. The first 4 fps wheel test measured 30.5 ms during other tests. With those jobs finished the same check measured 26.6 ms. A separate running application continued to use substantial CPU throughout. This test does not establish how much of the delay comes from CPU contention.

The two complete runs below used a separate CPU scheduling group for the benchmark with a weight of 1000. Run B also used a shorter 0.5 ms scheduling interval. These are test-only settings. Both runs showed the six scans in sequence with no repeated downloads or dropped trace samples during warm playback.

| Run | Speed | Stationary on time | Zooming on time | Pane work p95 | Moving frame interval p95 |
| --- | --- | --- | --- | --- | --- |
| A | 4 fps | 88.9% | 91.7% | 2.8 ms | 21.3 ms |
| A | 8 fps | 100.0% | 100.0% | 2.6 ms | 21.2 ms |
| B | 4 fps | 83.3% | 79.2% | 2.6 ms | 20.6 ms |
| B | 8 fps | 100.0% | 100.0% | 2.7 ms | 20.8 ms |

The target is at least 95% of scan transitions within one 60 Hz refresh, with moving frame intervals at or below 20 ms at the 95th percentile. Pane work includes label layout and overlays. It excludes GPU completion and time between frames. Run the [unchanged timing thresholds](../../scripts/web/radar-motion-playback.mjs) on a quiet host before promotion. See the [benchmark instructions](../../docs/radar-performance.md#wheel-zoom-with-midnight).
