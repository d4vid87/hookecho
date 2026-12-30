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

The main WebAssembly file grew from 5,769,611 to 5,771,853 bytes under the build script's gzip check. The limit at the time was 5,790,000 bytes. The Lite viewer's WebAssembly file stayed at 75,635 compressed bytes. Most savings were in JavaScript and CPU memory during playback.

With model playback, simulated reflectivity, accumulated precipitation, 2 m temperature and the NOAA alert fallback, the main viewer measured 5,834,942 bytes gzip against a limit of 5,850,000 bytes. The analyst viewer shares the forecast decoder and NOAA fallback. Its budget increased from 5,760,000 to 5,770,000 bytes after measuring 5,762,575 bytes.

The five phone interfaces share the viewer and add 28,892 compressed bytes (0.49%) to the model playback build. The main WebAssembly file measured 5,863,834 bytes gzip against a revised limit of 5,870,000 bytes. The analyst viewer measured 5,769,950 bytes with Rust 1.98 and 5,771,251 bytes with Rust 1.100.1 on GitHub. The analyst limit is now 5,780,000 bytes. Lite stayed at 75,635 bytes. Switching interfaces reuses the open radar session. Adding a comparison pane can still fetch another product.

With Studio, Filmstrip, Storyboard, Signal Glass and the searchable storm archive, the optimized viewer measured 5,879,014 bytes gzip. The new 5,890,000-byte limit leaves room for small compiler differences. The analyst and Lite limits are unchanged.

The app keeps up to three decoded frames for manual selection. Playing a forecast caches up to six frames from one run, limited to three for EPS mean. Only one forecast step loads at a time. The map reuses these frames on subsequent laps and releases the cache after five minutes with the layer inactive. The Lite WebAssembly budget stays at 80,000 bytes.

### Layer catalog and Clearline

The local optimized viewer measured 5,951,474 bytes gzip with the searchable catalog, field controls, event library and Studio. Compass, GPS fixes and the offline picker brought it to 5,974,125 bytes gzip (+22,651 bytes). The illustrated toolbar and station panel brought it to 5,976,348 bytes gzip. With Clearline as the default toolbar, the optimized viewer measures 5,975,855 bytes gzip (493 bytes smaller). The offline shell caches the station artwork and wordmark separately. The main build limit is 5,980,000 bytes. The analyst build measured 5,781,201 bytes with shared scans, storm ranking and the updated station picker. Its limit increased from 5,780,000 to 5,790,000 bytes. Lite stayed at 75,635 bytes under its 80,000-byte cap. The full-web volume module loads on demand. Its replay buffer holds at most four scans and drops older scans above a 64 MiB estimate of decoded storage. The render surfaces and browser overhead are separate.

## Live playback under load

With polling accelerated to two seconds and a simulated 3.5-second delay, the previous playback logic started seven requests for the same new scan without painting it before the test timed out. The updated viewer finished one request and included that scan on the next lap. Six warmed scans played in order with no repeat downloads. Both linked panes advanced during the test.

An early headless Vulkan run on a busy workstation placed 76% of measured warm transitions within one display refresh of the requested 8 fps cadence. This prompted the follow-up below.

## Follow-up on the shipping defaults

This comparison uses the optimized build at `10a96c40` as the baseline. It measures the additional work on pacing, startup and transfer size separately from the earlier improvements.

### Frame pacing

The player counts preparation time against the current deadline, reuses the loop bounds when looking ahead and avoids cloning already cached scan identifiers. Ready scans can advance within 8 ms of a deadline. The next target stays on the original schedule. Applying the same rule to the newest scan avoids taking a display refresh from the first scan of the next lap.

| Warm scan transitions within one 60 Hz refresh | Before | After |
| --- | ---: | ---: |
| 4 fps, stationary | 34/36 | 34/34 |
| 4 fps, wheel zoom | 51/54 | 46/46 |
| 8 fps, stationary | 31/36 | 42/42 |
| 8 fps, wheel zoom | 46/46 | 46/46 |

Two runs per build used Chromium 159, Vulkan on an RTX 4080, a 1,440 × 1,000 viewport and the same six KTLX volumes. The capture window can include different numbers of transitions. All warmed loops displayed the scans in order with zero repeat downloads. The 95th percentile of moving map frame intervals was 21.2–22.5 ms before and 16.9–17.0 ms after. These are local results. The viewer still waits for scanned data and keeps the previous image while the next same-product scan is prepared.

### Wheel zoom with Midnight

Each pane now projects visible station networks once per frame after applying camera input. The lens, hover selection, marker emphasis and road shields share those positions. Only the network and world coordinates persist across frames. A mast just outside the viewport still participates in hover testing. Browser controls skip computing diagnostic rectangles when no target recorder is listening. Widget names and tooltips remain available.

Run the [playback benchmark](../scripts/web/radar-motion-playback.mjs) with an optimized web build served by HookEcho so the map tile proxy is available. On Linux with accelerated Chromium, set `HOOKECHO_URL` to the local server and run `HOOKECHO_VULKAN=1 ENFORCE_GATES=1 CAPTURE_SCENE=1 node scripts/web/radar-motion-playback.mjs`. Check the captured maps for roads and labels. The [release measurements](../outputs/layout-baseline/README.md#wheel-zoom-verification) distinguish intervals between moving map samples from time spent preparing the pane. Neither measures physical display latency.

### Cold startup

| Local test | Engine ready, before → after | First map frame, before → after |
| --- | ---: | ---: |
| HTTP/1.1, 40 ms delay, gzip on both builds | 173.6 → 171.0 ms | 501.5 → 496.2 ms |
| HTTP/2, 200 ms delay, about 25 Mbit/s per response, gzip → Brotli | 2,350.0 → 1,838.1 ms | 2,622.8 → 2,109.6 ms |

Medians of five alternating cold runs per configuration used the KDMX fixture, software WebGL and a fresh browser with the service worker bypassed. The constrained test combines earlier compilation with smaller downloads. The low-latency difference was within run-to-run variation. The first map frame can precede live radar data. The binned output hash matched in all 20 runs.

### Transfer and package size

| Bytes | Before | After |
| --- | ---: | ---: |
| Main WebAssembly, build gzip check | 5,771,853 | 5,771,418 |
| Main WebAssembly, precompressed Brotli | — | 4,224,105 |
| Offline shell, Node gzip estimate → Brotli plus gzip estimate | 7,836,570 | 6,165,787 |
| Built-in server, uncompressed → Brotli plus uncompressed files | 18,319,814 | 6,315,910 |
| Windows portable ZIP repack | 101,272,880 | 101,004,382 |

The build verifies six Brotli files by decompressing them and comparing every byte. They add 4,990,263 bytes on the server. The browser requests the same 30 shell URLs, with one representation per URL. Transfer sizes depend on the host and client. The built-in server delivered Brotli in Chromium. The local Pages emulator returned the exact compressed file when asked for Brotli alone and chose gzip with Chromium's usual encoding order. Hosted transfer size still needs measurement after deployment.

The Windows comparison repacked the same published files on Linux using standard ZIP Deflate. Level 7 took 33 seconds versus 12 seconds at the previous setting. The 367 extracted files matched by SHA-256. This measures compression on a fixed input, independent of changes to the Windows binary.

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
HOOKECHO_URL=http://127.0.0.1:8766/ ENFORCE_GATES=1 HOOKECHO_VULKAN=1 \
  node scripts/web/radar-motion-playback.mjs
HOOKECHO_BASE_URL=http://127.0.0.1:8766/ node scripts/web/frame-continuity.mjs
HOOKECHO_BASE_URL=http://127.0.0.1:8766/ node scripts/web/loop-recovery.mjs
node scripts/web/offline-shell.mjs
```

Use the actual port of the local viewer. Set `HOOKECHO_MRMS_FIXTURE` to a local gzipped CONUS composite reflectivity GRIB2 file to compare worker and inline decoding. The test used `MRMS_MergedReflectivityQCComposite_00.50_20260520-000039.grib2.gz`. All 98,500,122 output bytes matched between decoders and the output hash matched the baseline.

The browser scripts require Puppeteer and Chromium. The timing harness reports local measurements in `outputs/radar-pipeline/report.json`. The Sweep test replays six NOAA Level II scans with the test tab's clock set to May 20, 2013. It delays the seventh scan by 3.5 seconds against a two-second poll interval, checks that the viewer downloads it once, and exercises linked panes, drag and pinch. The short interval is specific to the test. Set `HOOKECHO_VULKAN=1` on a compatible Linux GPU to exercise accelerated headless playback. Omit `EXERCISE_MODES` to measure 4 and 8 fps during wheel zoom.

The default viewer’s recovery test serves a local sweep under six scan names and initially fails the third download. It checks actual draws through a wrap, restores the download and checks a full six-scan lap. In the motion harness, use `MISSING_SCAN=1` for a persistent failure or `COLD_START=1` for a delayed scan. The latter must still appear in order on the first lap. The Sweep interaction test also switches to a saved layout and back to Midnight during playback.

To repeat the volume tests, run `scripts/web/volume-preview/run.sh /path/to/archives` with Level II files named KTLX, KBMX and KTLH, then run these commands in another terminal.

```sh
node scripts/web/volume-preview/bench.mjs
HOOKECHO_PREVIEW=target/volume-preview node --test scripts/web/volume-preview/validation.test.mjs
```

For this change, a direct comparison of standard and high-precision grids across 142 product, tilt and precision combinations matched all 230,135,040 encoded bytes. The inputs were the KDMX sweep, the KFWS velocity fixture and the full KFWS volume. Volume checks compared colors and gate IDs with the previous renderer and independently traced rays through archived samples. These checks cover the tested inputs and views.
