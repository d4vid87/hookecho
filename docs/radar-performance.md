# Radar performance

Measurements compare local builds of the Sweep viewer against revision `b188026f` on one Linux x86-64 workstation. A 200% increase in throughput means doing the same work in one third of the time. Several operations reached that mark. Startup, complete frames and package sizes have different limits.

## Native radar

| Operation | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| KDMX high-precision reflectivity | 8.75 ms | 2.48 ms | 3.53× |
| KFWS high-precision reflectivity | 9.51 ms | 2.47 ms | 3.85× |
| KDMX specific differential phase (KDP) | 30.41 ms | 9.91 ms | 3.07× |
| KFWS KDP | 30.53 ms | 7.95 ms | 3.84× |
| KDMX standard reflectivity, 24-worker pool | 2.14 ms | 0.81 ms | 2.64× |
| Prepare 720 cached loop frames | 93.90 ms | 6.42 ms | 14.6× |

The first four rows use Criterion estimates from 10 release samples on four pinned logical CPUs. Inputs were the KDMX test sweep and the lowest tilt of `KFWS20261208_041130_V06`. Timings start after decoding. High precision writes both grids together. KDP reuses two rows per worker instead of allocating two floating-point grids per sweep.

Standard reflectivity uses a small lookup on the decode thread. With a 24-worker pool, the median of three batches of 800 sweeps after 20 warmups used 1.02 ms of process CPU per sweep, down from 3.63 ms. CPU figures include amortized process startup and warmup. The gain depends on the thread count. With one worker, elapsed time fell from 0.87 to 0.77 ms. Expensive calculations remain parallel on native builds. Changing scans can cancel superseded derived radar and hail calculations between rows.

Loop preparation used a debug build on an RTX 4080, with five runs of six warmed 720 × 1,832 scans. The timer covers CPU preparation only, excluding draw and presentation. Retained CPU copies of radar texture data fell from 7,914,246 to 18,918 bytes for that loop. Warm texture writes fell from 2,211,840 bytes to zero. GPU textures still count toward the existing eviction budget. Live, mutable data retains row updates.

## Web volume viewer

Median main-thread time in Chromium for a 1,100 × 750 canvas, with four warmups and 11 measurements. Values in each cell show milliseconds **before → after**. GPU presentation time is excluded.

| Archived scan | Full redraw at 35 dBZ | Plan view at 15 dBZ | Select another gate |
| --- | ---: | ---: | ---: |
| KTLX | 59.4 → 26.9 | 90.6 → 22.3 | 60.2 → 0.5 |
| KBMX | 54.7 → 27.2 | 117.5 → 33.6 | 54.8 → 0.5 |
| KTLH | 100.3 → 56.0 | 215.4 → 42.0 | 99.5 → 0.6 |

The viewer skips occluded samples and reuses the surface when only the inspection marker moves. It retains one set of color, gate ID and depth buffers while the layer is in use, up to about 37 MiB at the existing pixel cap. Camera, data, filter or size changes trigger a redraw. Gate resolution, depth precision, colors and the pixel cap are unchanged.

## Browser startup and offline storage

| Measurement | Before | After |
| --- | ---: | ---: |
| Engine ready | 512.5 ms | 380.3 ms |
| First map frame | 1,499.9 ms | 1,442.4 ms |
| Isolated WebAssembly binning | 3.6 ms | 3.9 ms |
| Rebuild index of 512 cached map tiles | 119.6 ms | 9.8 ms |
| Offline shell resources | 48 | 30 |
| JavaScript resources | 28 | 10 |
| JavaScript bytes | 323,622 | 171,106 |
| JavaScript bytes, gzip | 72,728 | 55,247 |
| Whole offline shell bytes, gzip | 7,851,325 | 7,836,570 |

Cold startup used five alternating runs per build in fresh Chromium sessions with software WebGL, the KDMX fixture, HTTP/1.1, gzip and 40 ms of added delay per response. Timing compares the startup changes before the final cancellation, polling and input checks. The engine loaded sooner. The small shifts in first frame and isolated binning were within run-to-run variation. These results do not establish a gain in end-to-end frame rate or live feed latency.

The index test used five alternating runs after warmup with 512 new 8 KiB tiles in Chromium Cache Storage. Older tiles still use response lookups until replaced. The offline size sums each resource in the service worker manifest compressed independently at gzip level 9. This includes deferred assets. Optional speech models, downloaded weather data and browser storage overhead are outside that manifest.

The main WebAssembly file grew from 5,769,611 to 5,771,853 bytes under the build script's gzip check. The limit remains 5,790,000 bytes. The Lite viewer's WebAssembly file stayed at 75,635 compressed bytes. Most savings were in JavaScript and CPU memory during playback.

## Live playback under load

With polling accelerated to two seconds and a simulated 3.5-second delay, the previous playback logic started seven requests for the same new scan without painting it before the test timed out. The updated viewer finished one request and included that scan on the next lap. Six warmed scans played in order with no repeat downloads. Both linked panes advanced during the test.

The final headless Vulkan run on a busy workstation placed 76% of measured warm transitions within one display refresh of the requested 8 fps cadence. That misses the 95% pacing target. The playback results establish correct delivery and ordering. They do not establish a sustained frame rate on other devices.

## Repeating the checks

Use the same toolchain, hardware, fixtures and benchmark harness for each revision. Build the [browser viewer](technical-reference.md#in-a-browser) with Binaryen installed. Run from the checkout root.

```sh
HOOKECHO_BENCH_VOLUME=tests/data/kdmx-one-sweep.bin RAYON_NUM_THREADS=4 \
  taskset -c 0,1,2,3 cargo bench --locked -p wxdata --bench hot_paths -- \
  volume/bin --warm-up-time 1 --measurement-time 4 --noplot
cargo test --locked -p hookecho --lib gpu_cached_shared_loop_preparation -- \
  --ignored --nocapture --test-threads=1
node scripts/web/shell-assets.mjs --size
HOOKECHO_BASE_URL=http://127.0.0.1:8766/ HOOKECHO_BENCH=1 \
  node scripts/web/radar-pipeline.mjs
HOOKECHO_URL=http://127.0.0.1:8766/ EXERCISE_MODES=sweep \
  node scripts/web/radar-motion-playback.mjs
node scripts/web/offline-shell.mjs
```

Use the actual port of the local viewer. Set `HOOKECHO_MRMS_FIXTURE` to a local gzipped CONUS composite reflectivity GRIB2 file to compare worker and inline decoding. The test used `MRMS_MergedReflectivityQCComposite_00.50_20260520-000039.grib2.gz`. All 98,500,122 output bytes matched between decoders and the output hash matched the baseline.

The browser scripts require Puppeteer and Chromium. The timing harness reports local measurements in `outputs/radar-pipeline/report.json`. The Sweep test replays six NOAA Level II scans with the test tab's clock set to May 20, 2013. It delays the seventh scan by 3.5 seconds against a two-second poll interval, checks that the viewer downloads it once, and exercises linked panes, drag and pinch. The short interval is specific to the test. Set `HOOKECHO_VULKAN=1` on a compatible Linux GPU to exercise accelerated headless playback. Omit `EXERCISE_MODES` to measure 4 and 8 fps during wheel zoom.

To repeat the volume tests, run `scripts/web/volume-preview/run.sh /path/to/archives` with Level II files named KTLX, KBMX and KTLH, then run these commands in another terminal.

```sh
node scripts/web/volume-preview/bench.mjs
HOOKECHO_PREVIEW=target/volume-preview node --test scripts/web/volume-preview/validation.test.mjs
```

For this change, a direct comparison of standard and high-precision grids across 142 product, tilt and precision combinations matched all 230,135,040 encoded bytes. The inputs were the KDMX sweep, the KFWS velocity fixture and the full KFWS volume. Volume checks compared colors and gate IDs with the previous renderer and independently traced rays through archived samples. These checks cover the tested inputs and views.
