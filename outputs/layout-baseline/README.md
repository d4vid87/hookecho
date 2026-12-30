# Midnight layout baseline and editor checks

## What stays the same

Midnight and the Inset station panel remain the desktop starting view. The saved settings key for Inset remains Sweep. The [original Dallas view](factory.png) and [original shortcut editor](shortcuts.png) were captured before the pilot at 1468 × 1150 CSS pixels. Their JSON companions record the named hit rectangles. With a new settings profile, the original 39 named Dallas targets should match exactly after archive frames load. Save or discard pending pin changes before switching layouts or opening another editor.

## Switching layouts

**Customize → Saved layouts** shows the factory layout and personal desktop copies. A check marks the active choice. Selecting an entry immediately locks that layout. **Midnight · Factory** returns to the original view without removing saved layouts. Legacy copies named Midnight retain their keys and display as personal. New names must differ from Midnight, Inset and existing names even when only ASCII capitalization changes. A malformed entry is skipped individually. An invalid active selection falls back to Midnight.

## Desktop layout editor

In single-pane Radar, expand the toolbar and close panels, then choose **Customize → Edit layout**. T also opens Customize. Use at least 820 × 600 logical points. While editing, the station and warning shortcut come out of the header so they can be grabbed. Original puts them back into the header on exit. The map is protected from navigation during editing. Active playback continues.

1. Drag any of the four outlined groups. The square in its lower right corner resizes it. Alternatively choose a group, choose one of eight edge positions and use − or +. Sizes range from 80% to 150%. A collision moves the group to an available gap. A small viewport may temporarily reduce the displayed size.
2. Undo and Redo change placements only. Reset item restores one original placement. Escape cancels a drag, exits name entry or dismisses the editor. Cancel discards the draft.
3. Save as creates a local copy. Clear Use now to keep the current layout active. Done locks the layout and updates a selected custom layout. Editing the factory layout prompts for a name on Done. Names must be unique, with 1–32 characters. There is a limit of 64 layouts per settings profile.
4. Choose another layout in the upper left dropdown and press Done. **Restore Midnight → Done** returns to the original layout without removing saved copies. Bad layout versions or invalid active geometry fall back to Midnight. Weather settings are decoded independently.
5. Custom positions apply to the unobstructed desktop radar. When a separate mode or panel needs the space, it retains its existing controls. Profiles use local settings and do not travel through a shared weather URL. Browser storage is per origin, including the port.

## Test matrix

| Surface | Binding and owner | Expected result |
| --- | --- | --- |
| Station, 366 × 68 | lean_chrome/station/inset.rs, active view | Select station, product, source, angle and gate. Confirm date, time and playback state. Popup follows the scaled trigger. |
| Color scale, 58 × 244 | lean_chrome/station/inset.rs, active moment | Reflectivity and velocity retain their color tables and units. Hover on the left edge shows values to the right. |
| Playback, 568 × 56 | lean_chrome/interfaces.rs and presets.rs, active timeline | Step, scrub, play, pause, change speed, restart. Moving to the top must leave space for drawers. |
| Warnings, 148 × 54 | lean_warnings/badge.rs and alert_panel.rs, station directory | Open and close the directory. Archive and feed status remain visible. |
| Desktop editor | lean_chrome/layout.rs and settings/radar_layout.rs | Drag, resize, dock, undo, redo, cancel, save, reload, restore, and test corrupt settings. Screen resize during a drag cancels that drag. |
| Tool library | lean_chrome/library.rs, library/editor.rs and settings/tool_library.rs | Check search, tabs, pinning, movement, empty rows, overflow, cancellation, reload and Midnight recovery. Compare the loaded scene before and after saving. |
| First run and upgrades | workspace-setup.mjs and settings/toolbar.rs | Check default pins, old pins, onboarding, touch, location and embed. |
| Keyboard | hotkeys.rs, app.rs, lean_chrome/interfaces.rs | T opens Customize. Escape dismisses the editor before map shortcuts. Space toggles playback outside dialogs. Check site, tilt, frame and product bindings with the active settings. |
| Other modes | Per-row check in controls.csv | Exercise entry, action, dismissal and return in each indicated mode. Home screen, command palette and shared widgets need manual verification where their runtime context varies. |

[Control inventory](controls.csv) is a static index of UI construction, event and keyboard binding sites. Each row gives a source position, enclosing handler or element ID, suggested mode, platform and test family. Shared builders, wrappers and generated lists are counted by source site. Inline conditions are recorded where visible. Platform and mode inferred from paths are review aids. Runtime options, parent module gates and dynamically generated labels require a running app. A row is not a claim of a distinct button or a passing interaction test.

[Pre-change timing](baseline-timing.json) covers the initial Dallas load through the shortcut check in headless Chromium with SwiftShader. The 101 recorded frames had 3.8 ms p95 map preparation and 10.7 ms p95 pane CPU time. These measurements exclude GPU completion. Dropped counts trace buffer overflow only. Repeat on the same GPU and workload before drawing performance conclusions.

## Reproduce from the repository root

Use a running local web build. Set HOOKECHO_BASE_URL if it is on another port. HOOKECHO_LAYOUT_BASELINE=1 stops before changing the layout and can run against an older bundle. Omit HOOKECHO_DALLAS for the offline radar fixture.

```sh
uv run --with tree-sitter --with tree-sitter-rust --with tree-sitter-javascript --with tree-sitter-typescript scripts/layout-inventory.py > outputs/layout-baseline/controls.csv
cargo test -p hookecho --lib
CHROME_BIN=/usr/bin/chromium HOOKECHO_BASE_URL=http://127.0.0.1:44787/ node scripts/web/workspace-setup.mjs
CHROME_BIN=/usr/bin/chromium HOOKECHO_DALLAS=1 node scripts/web/layout-pilot.mjs
CHROME_BIN=/usr/bin/chromium node scripts/web/layout-rollout.mjs
CHROME_BIN=/usr/bin/chromium node scripts/web/tool-library.mjs
```

## Tool library coverage

The desktop library is built on demand from the toolbar, settings pages, map tools, product and layer registries, replay bookmarks, color choices and command palette. Each pin resolves to a local action ID. Unknown IDs remain removable in the editor. Changing the active set does not dispatch a weather command. The regular shortcut list and instrument layouts are stored independently.

The inventory includes control families whose individual values need an active object or a live form. Reach these through their parent tool. For example, Display opens the opacity slider and Pen opens the drawing controls. Phone layouts, the 3D scene and the Broadcast desk retain their own controls.

## Phase 7 release checks

The optimized preview matched the original 39 Dallas targets at 1468 × 1150. The edit/restore test completed 100 cycles at 960 × 720 with one canvas, 123 DOM nodes and unchanged input listeners. The rollout test checks a damaged active layout alongside a valid legacy copy, saving without activation, returning to factory, reloading, small screens and switching from 1× to 2× pixel density.

Six measured pairs in headless Chromium 159 used a fixed local KDMX sweep. Each batch discarded a warmup pair, alternated build order and used separate local origins. The second batch reversed the reference and candidate arguments. The first batch ran while other checks finished. The preview module measured 6,024,120 bytes gzip, within the 6,030,000-byte limit.

| Median metric | Previous build | Phase 7 |
| --- | ---: | ---: |
| First map | 1,298 ms | 1,315 ms |
| Toolbar | 1,429 ms | 1,457 ms |
| First weather draw | 2,645 ms | 2,766 ms |
| First 30 frames, pane UI p95 | 7.65 ms | 11.20 ms |

The pane UI measurement varied across batches. In the four-pair repeat the medians were 8.35 ms before and 7.70 ms after. The separate software-rendered playback test advanced all six warm scans in order with zero downloads but only 8% of intervals met the one-refresh tolerance. Physical phone testing, assistive technology and user trials remain open.

The default web build measured 6,021,003 bytes gzip. The browser recovery check first reproduced a 45-second stall on the preview. The updated build painted five available scans in order, wrapped and then painted all six after the failed download recovered. A separate clock test covers a late refresh at 8 fps, where a 152 ms scan could leave only 99 ms for the next scan. The player now spreads that correction across subsequent scans.

With one persistent download failure in the KTLX replay, the idle viewer was sleeping for another 500 ms beyond the normal deadline. Scheduling the next check at the gap deadline reduced the observed holds from 748–757 to 532–550 ms at 4 fps and from 622–648 to 261–295 ms at 8 fps. The delayed-download test painted all six scans in sequence on the first lap at both speeds. Switching to a personal layout and back to Midnight during playback also preserved advancing scan identities.

### Wheel zoom verification

The earlier Phase 7 run measured 25.6 ms at 4 fps and 25.2 ms at 8 fps while other workloads were active. Profiling showed substantial time waiting for CPU scheduling. The old build also met the threshold on a quieter machine, so the full difference cannot be attributed to the code change.

The [strict benchmark](../../docs/radar-performance.md#wheel-zoom-with-midnight) used the optimized web build with Midnight, Chromium 159 on Linux, an RTX 4080 with Vulkan, a 1440 × 1000 viewport and six recorded KTLX Level II volumes. HookEcho served the vector map through its tile proxy. The test checks for a visible map after timing because Chromium could record frames while returning a blank image with its Vulkan surface disabled.

| Warm playback | Stationary within one refresh | Wheel zoom within one refresh | Moving frame p95 |
| --- | ---: | ---: | ---: |
| 4 fps, run 1 | 19/19 | 23/23 | 17.1 ms |
| 8 fps, run 1 | 21/21 | 23/23 | 17.2 ms |
| 4 fps, run 2 | 19/19 | 23/23 | 17.1 ms |
| 8 fps, run 2 | 21/21 | 24/24 | 17.1 ms |
| 4 fps, release e2796f75 | 17/17 | 23/23 | 17.1 ms |
| 8 fps, release e2796f75 | 21/21 | 23/23 | 17.1 ms |

The targets are at least 95% of scan transitions within one 60 Hz refresh and moving frame p95 at or below 20 ms. All six scans stayed in order with zero repeat downloads and no dropped trace samples. Frame intervals cover app map samples and exclude display presentation.

The unpacked web release matched the tested preview byte for byte. Its asset check, six-frame playback and Broadcast round trip passed. The Midnight factory geometry and control inventory matched their baselines.

In a separate 8 fps profile with street tiles, median pane UI time fell from 1.0 to 0.6 ms and p95 from 1.5 to 1.0 ms across 631 and 629 moving frames respectively. The median label count was 1,205 in both. This profile used the original headless surface settings and measures CPU work only. Before and after GPU screenshots of a paused KDMX replay matched pixel for pixel at the starting zoom, after zooming in and after zooming back out. All 39 Midnight factory controls matched the saved geometry. The updated WASM measured 6,020,055 bytes gzip against the 6,030,000-byte limit.

## Local verification

- The inventory generator produced 3,820 source sites including Broadcast TSX components. The release workflow has automated interaction checks for the four instrument groups. Other rows identify future checks and are not a complete interaction audit.
- All 39 named targets matched the saved factory geometry in the optimized Dallas replay. Through the move and resize sequence the camera stayed fixed and the paused scene retained its original panes, time and radar source. The separate live KFWS check moved the scale to the left and canceled, returning to the right side in live mode.
- The full Rust workspace passed 2,027 tests with 140 ignored. JavaScript passed 145 tests with three skipped. The nine workspace setup paths, desktop and phone viewer checks, 3D smoke tests, and Broadcast toolbar round trip passed. A Broadcast rehearsal initially reported unavailable archived warnings. The archive responded again and the full suite passed with the source check unchanged.
- The optimized web build verified 39 offline assets. The main WASM was 5,958,228 bytes gzip against a 5,980,000 byte limit, or 4,352,865 bytes Brotli. Offline startup passed after stopping the server and clearing the HTTP cache. The live smoke test reported a 1.4 second boot and six of six frames.
- The archive fixture uses a fixed KDMX timestamp. An earlier test presented a 2022 scan to the Live feed, triggering normal stale-station failover to KOAX during longer runs. Archive replay isolates layout effects without disabling failover in the app.
- The optimized Linux desktop build opened on KFWS with six frames. It logged the first frame after 1,167 ms on an RTX 4080 with Vulkan under Xvfb. Customize, Edit layout and Escape returned to the original controls with Midnight, the Sweep settings key and no custom profile.
- The 960 × 720 stress run completed 100 edit, resize, restore and lock cycles after warmup. Every ten cycles, the test forced garbage collection and compared input listener types and counts on the canvas, document and window. All matched. It retained one canvas and 123 DOM nodes throughout. The whole-page JavaScript listener count went from 69 to 67 and stayed at 67 from cycle 10 through 100. That count can fluctuate with unrelated network activity, so it is logged separately.
- The editor now skips layout planning and UI context lookups when no profile or draft is active. Unsaved pin and layout edits are protected against accidental switching. Opening Field Mode suspends custom positions and closing it restores them.
- The separate analyst web build passed the settings backup and migration suite and the interface checks at five sizes from 320 × 720 to 1464 × 1029. The default viewer passed the motion and playback checks including linked panes, delayed data, drag, pinch and all six warm scans in order.

## Startup comparison

The original one-run comparison (10.7 vs 15 ms p95) measured pane CPU time during a series of frames. It included changing map tile and label workloads and excluded GPU completion. It did not measure the delay from navigation to the first radar scan.

Use two local servers with the same Dallas archive access and different optimized web roots. The harness runs a warmup pair and alternates the order on successive pairs. Each navigation uses a new browser context, bypasses the service worker and disables HTTP caching. It records engine loading and graphics initialization durations, time from navigation to the first map and weather draws, toolbar and timeline availability, and p95 costs over the first 30 map frames. Draw timestamps denote recorded draw commands. They exclude compositor presentation.

```sh
CHROME_BIN=/usr/bin/chromium HOOKECHO_REFERENCE_URL=http://127.0.0.1:44789/ HOOKECHO_BASE_URL=http://127.0.0.1:44787/ node scripts/web/layout-startup.mjs
CHROME_BIN=/usr/bin/chromium HOOKECHO_LAYOUT_CYCLES=100 node scripts/web/layout-pilot.mjs
```

Set `HOOKECHO_FIXTURE=1` on the startup command for the controlled KDMX replay. Use `HOOKECHO_LAYOUT_CYCLES=100` on a separate run of the interaction script to test retained controls.

### Measurements

[Paired samples and warmups](startup.json) record Chromium 159 with SwiftShader at 1468 × 1150. Each cell shows the original build followed by the release candidate, in milliseconds. Values are medians of six runs per build. The last two columns summarize the p95 CPU measurements inside each run.

| Replay | First map | Toolbar | First weather | Pane p95 | Preparation p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Dallas, concurrent tests and compilation | 1,504 → 1,511 | 1,671 → 1,695 | 6,005 → 5,932 | 16.0 → 25.7 | 6.7 → 8.5 |
| KDMX, fixed local data | 1,554 → 1,377 | 1,733 → 1,513 | 3,330 → 3,093 | 11.8 → 7.7 | 5.7 → 4.0 |
| Dallas, separate servers after tests | 1,243 → 1,212 | 1,347 → 1,352 | 4,624 → 5,234 | 12.6 → 12.5 | 4.3 → 4.5 |
| Dallas, shared server after tests | 1,260 → 1,244 | 1,392 → 1,382 | 5,402 → 4,976 | 13.0 → 18.6 | 3.2 → 4.5 |

The standalone Dallas test measured a 611 ms increase in median time to the first weather draw, with the toolbar within 5 ms. Fetch time rose from 447 to 706 ms and time from completed download through recorded draw rose from 2,123 to 2,514 ms. These are separate medians. The early map workloads differed too, with median vector uploads of 6.5 and 9 and p95 label counts of 64.5 and 101. The two builds used different local proxy caches. To remove that difference, the shared-server run served both sets of hashed assets from the same temporary web root, with the original index at `/` and the candidate at `/candidate.html`.

Both warmup pairs with separate servers had a slow candidate weather draw, at 19.06 and 17.33 seconds. For the second one, the scan request alone took 13.00 seconds. The toolbar was ready at 1.35 seconds. The trace attaches each request to the first painted scan using the upload token. Fetch includes queueing and transfer. Time after download includes decode, scheduling and rendering. The measurements cannot isolate upstream service latency from local queueing.

With a shared server the candidate reached the first weather draw 426 ms earlier at the median. The change in direction across workloads gives no consistent evidence of an editor startup delay. The higher early pane p95 in two Dallas batches warrants monitoring. These software-rendered runs do not establish the proposed 5% frame-time target on physical devices. They measure the first 30 frames under changing tile load. The live receipt of every upstream feed, real phone GPU performance, and screen reader behavior remain outside these checks.
