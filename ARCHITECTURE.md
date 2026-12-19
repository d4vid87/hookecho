# Architecture

HookEcho has one shared radar engine for desktop, Android and the web. Start with [the frame loop](#the-frame-loop) for interaction bugs, [rendering](#rendering) for map output or [data sources](docs/DATA.md) for a feed problem. See [Contributing](CONTRIBUTING.md) for local checks.

## Choose the right build

The standard `hookecho` build enables `lightweight-viewer`. Its bottom toolbar switches between Radar, National Overview and Analysis. The optional full workbench uses `--no-default-features` or `HOOKECHO_LIGHTWEIGHT=0` in the web builder. Both share the radar pipeline and application state. The browser's `/lite/` route is a separate Canvas 2D viewer for devices without WebGL2.

## The crates

| Crate | What it is |
| --- | --- |
| `crates/hookecho` | The app. egui UI, wgpu pipelines, settings, desktop binary, Android `cdylib`, wasm entry. |
| `crates/hookecho-lite` | Level III decoding and CPU rasterization for `web/lite/`. |
| `crates/wxdata` | Fetch and decode. One module per feed (see [docs/DATA.md](docs/DATA.md)). Draws nothing, holds no UI state. |
| `crates/nexrad-level3` | From-scratch NEXRAD Level 3 (RPG) product decoder. |
| `crates/hdf5lite` | Minimal read-only HDF5, enough for NOAA's netCDF-4 granules. |
| `crates/hookecho-ffi` | C ABI over the decoders, for embedding elsewhere. |
| `vendor/gribberish` | Vendored GRIB2 decoder with local fixes; grep `hookecho patch:`. |

A new feed is a
module in `wxdata` that returns plain data, plus a layer in `hookecho` that
draws it. If a decoder needs to know about the camera, the split is being
violated.

## Entry points

Desktop, Android and the full browser bundle start `HookEchoApp` through platform entry points
(`crates/hookecho/src/lib.rs`):

- **Desktop** — `main.rs` dispatches any `--headless-*` verifier or `--serve`, then `run_desktop()`.
- **Android** — `android_main()` takes the `AndroidApp` handle, points `paths` at the app-private dir, stashes the handle in `platform` for insets.
- **Web/PWA** — `start(canvas_id)` from `web/index.html`. Rust/WASM runs egui on WebGPU or WebGL; transferable jobs run in a second WASM instance in a Web Worker. Live chunks run here too. IndexedDB holds optional offline objects; the same-origin feed proxy supplies CORS for allowlisted sources.
- **Headless** commands enter through `headless.rs`, which owns shared render options. Add radar, volume, gridded field and overlay commands in the corresponding `headless/` modules. Put text and data exports in `reports.rs`. The renderers share offscreen setup and image encoding in `gpu.rs`.
- **HTTP** requests enter through `serve.rs`, which handles connection limits, authentication and routing. Under `serve/`, `api.rs` serves JSON and `images.rs` renders frames and loops. The JSON and metrics endpoints share one refresh through `status_cache.rs`. The dashboard and upstream proxy each have their own module.
- **MQTT** connection and subscription handling lives in `mqtt.rs`. Under `mqtt/`, `inbox.rs` validates commands and bounds strike processing per frame, `discovery.rs` builds Home Assistant messages, and `local_warnings.rs` retains warning snapshots across reconnects.

## The frame loop

`crates/hookecho/src/app.rs` owns shared state and the frame sequence in
`eframe::App::ui`. Follow the calls into the modules under `app/` for each step.

1. **Collect results.** `radar_feed::poll_messages` and `overlay_results::poll_overlays` apply completed background work. Workers request a repaint when results arrive.
2. **Refresh feeds.** `weather_layers` reconciles the viewer's layer preferences with the current mode and playback time. `feed_schedule` decides which data is due, `overlay_fetch` starts requests and `request_book` tracks work in flight.
3. **Handle controls.** `commands`, `map_controls` and `tool_windows` share app actions with the desktop and mobile controls. `radar_playback::sync_pane` synchronizes radar frames and tilts for each view.
4. **Draw the map.** `pane_layout` places the panes. `pane_input` handles pointer and touch gestures. `pane_render` assembles the map with geometry from `overlay_geometry` and GPU resources from `uploads`.

| To change | Start in `app/` |
| --- | --- |
| Startup, deep links and saved views | `startup`, `navigation`, `workspaces`, `cloud_sync` |
| Radar data and derived products | `radar_sites`, `radar_feed`, `radar_products`, `radar_derived` |
| Weather layers and playback | `weather_layers/`, `mrms_playback`, `observation_feeds`, `imagery`, `archive_overlays` |
| Alerts and notifications | `alert_panel`, `notifications`, `rule_engine` |
| Storage, import and export | `offline`, `data_exchange`, `captures` |
| Cross-module regression tests | `tests.rs`, `tests/` |

`platform.rs` gates background work on foreground state — eframe stops calling
`update()` when Android tears down the surface, so workers check that stamp
instead of burning battery behind a dark screen.

## State

- `view.rs` — one map pane: camera, product, tilt, loaded `Volume`, LRU of recent scans.
- `workspace.rs` — a saved arrangement of panes, restored in one command.
- `settings.rs` — JSON at the platform config dir, `#[serde(default)]` so old files stay loadable. Writes are coalesced into a one-second dirty-diff save, because the Android alert service reads the same file while the app runs.
- `paths.rs` — every persistent path in the app. The desktop config/data/cache split and Android's single private dir differ here and nowhere else.

## Rendering

`render/` draws through `egui_wgpu::CallbackTrait`, inside egui's own render
pass:

- `render/mercator.rs` — projection and camera. World coordinates are normalized mercator in `[0,1]`, matching the XYZ tile scheme.
- `render/mod.rs` — the slippy-map raster tile layer and the polar radar layer. Radar is drawn in polar space on the GPU; it is never resampled to a grid first.
- `render/field_ramps.rs` — one table mapping every gridded field's values to colors *and* to its legend. Single source, so a scale cannot drift from its own key.
- `render3d.rs` + `shaders/raymarch.wgsl` — maximum-intensity raymarch of the volume. Cost is the step count in `dims.w`; `ui/volume3d_window.rs` exposes it as the quality preset.
- `colormap.rs` — color tables, including GRLevelX `.pal` import/export.
- `tiles.rs`, `vector_tiles.rs` — basemap fetch, LRU cache, visible-tile computation.
- `wind_gpu.rs`, `stationlayer.rs`, `fronts_draw.rs`, … — the individual overlay layers.

## Web size and loading

- **Deployment size** includes the main viewer, Lite and optional speech files. Measure it with `du -sb web` after `scripts/web/build.sh` finishes. The build renames generated JS and WASM files so each has one content-hashed copy in `web/dist/`.
- **Startup** uses the files referenced by the generated page. `scripts/web/shell-assets.mjs` follows the JS imports to build the offline cache. The build checks the compressed WASM size for each viewer separately. Use the same Binaryen version as CI when comparing builds.
- **Optional downloads** include Amy speech assets in `web/voice/`. Keep the runtime list in `web/amy-bootstrap.js` aligned with `scripts/web/piper-runtime.sh`. Weather feeds have their own triggers and refresh intervals in [docs/DATA.md](docs/DATA.md).

## Extension points, in order of how much they cost you

1. **A `.pal` color table** — no code.
2. **A placefile** — no code; the GRLevelX text format, rendered natively.
3. **A plugin** (`plugins.rs`) — any command that prints a placefile on stdout. Language independent, OS-isolated, no new dependencies. It runs with your privileges: the caps are hygiene, not a sandbox.
4. **A feed** — a `wxdata` module plus a layer, plus a `--headless-*` verifier for it.

## Where the sharp edges are

- **Keep the shell focused.** Put feature methods in the relevant `app/` module's `impl HookEchoApp`. Keep helpers private and use `pub(super)` for methods shared within the app. Per-pane state belongs in `view.rs`.
- **The Android field-name contract.** `AlertService.kt` parses `settings.json` by hand in another language. The test `kotlin_alert_service_field_names_survive` is the only compiler that sees both sides.
- **`cfg` fences are load-bearing.** Web has no filesystem or process spawning; Android has neither `serve` nor ffmpeg. Check `lib.rs` — the module list documents which is which.
- **`// ponytail:` comments** are the ledger of deliberate ceilings. `grep -rn "ponytail:" crates/` is where [ROADMAP.md](ROADMAP.md) gets restocked.
- **No telemetry or accounts.** Native data requests generally go directly to the public source. The browser uses `net::fetch_url`, `web/feed-fetch.js` and the allowlisted Cloudflare worker in `web/_worker.js`; local `--serve` has a matching proxy in `serve/proxy.rs`. New hosted infrastructure still changes the product and requires an explicit operating decision.

## Radar timing and delivery evidence

`wxdata::stats::radar_event` retains at most 512 local events; Save diagnostics
exports them and the browser test export `radar_trace()` reads the same buffer.
UTC milliseconds identify cross-system instants; process-monotonic milliseconds
measure local intervals. Public object keys correlate discovery, request, decode
and receipt. Upload tokens correlate the selected sweep identity with GPU
preparation and the map paint callback. A worker round trip includes decode and
transfer: never add overlapping durations.

The paint callback records draw commands; eframe does not expose the compositor's
actual presentation time. Diagnostics explicitly leave that timestamp unknown.
A decoded object or GPU upload alone never advances the displayed clock. Selected
Level II sweep clocks come from moment-bearing radial acquisition bounds, cached
per volume revision. Level III product generation, volume scan start and message
transmission clocks remain distinct; TDWR has no individual beam acquisition
clock. Source monitoring and browser/GPU evidence are described in the
[November freshness review](docs/radar-freshness-2026-11.md).
