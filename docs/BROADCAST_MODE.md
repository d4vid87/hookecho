# Broadcast Mode

Broadcast Mode ships in the desktop app. Open **Settings → Broadcast Mode** in Inset or **More → Controls → Broadcast Mode** in Midnight. The desk opens in your browser with the Dallas rehearsal and output disarmed. Keep the desktop app running. No separate Node server or developer tools are required. Radar, Field Mode and the existing Studio rundown keep their own controls and state.

In web Radar, select **Broadcast** beside **Field mode** or look under **More** on a narrow screen. The local HookEcho web server opens the Dallas rehearsal in a new tab and keeps your map in place. On a hosted site, the button shows how to connect to a desk running on your own computer. Use **Customize** to move or hide the shortcut.

To start from the desktop map, choose **Studio → Open Broadcast Mode**. The desk centers on the selected US NEXRAD station and loads the active product and tilt into Preview. Supported moments are REF, VEL, CC, SW, ZDR and KDP. Following live requests the latest completed Level II volume. An exact replay requires a complete Level II archive scan. Program stays on standby until you take a shot.

On a dedicated desktop you can also run `hookecho --broadcast` and open [the local desk](http://127.0.0.1:4388/). Use `hookecho --broadcast 4390` for a different port. When launched from the app, the desk automatically uses an available local port if 4388 is busy. Use **OBS → Copy OBS address** for the correct URL each session. The desk requires an internet connection for weather data and map tiles.

## Presenter and Director

Select **← Back to radar** in the upper left to open regular radar in a new tab at the Preview location. The map follows live data or opens the replay time, using reflectivity for regional and 3D views. A desk started by local web Radar uses that server. Standalone and desktop desks open [web Radar](https://app.hookecho.io/). Broadcast stays open with its shots, Program and output settings unchanged. To resume the original workspace exactly as you left it, switch to its tab or window.

**Presenter** is the default on every launch and reload, including a handoff from Studio. It gives the private Preview most of the screen. In the factory Midnight layout, **Director** gives both monitors equal space. Switching views leaves the prepared scan, marks, Program and output connection alone. By default, the six buttons below Program open one panel at a time. Press the active button again to close it.

- **Radar** switches replay, station, comparisons and regional products. The product row, tilt and timeline below Preview control only the prepared view.
- **Warnings** frames an alert. **Velocity + CC** prepares a split comparison. **Draw storm path** selects the dashed manual path tool. Drag on Preview to draw. The manual label travels with the drawing. Undo removes one mark and Clear removes all.
- **Graphics**, **Cameras** and **3D** control the prepared picture. Keep presenter space and source credit clear.
- **Rundown** expands the saved shots. Use the arrows to reorder them, select a thumbnail or **Cue next** to prepare a shot, then **Take to Program**. **Play shots** immediately starts automatic Program changes after validation.
- **Settings** maps Shift + 1 through Shift + 9 to desk actions. Assign the same keys in Stream Deck using System → Hotkey. Keep this browser tab focused and leave text fields and selectors before pressing keys. Bindings stay in this browser for this local address. A different port has separate preferences. The deck cannot arm output.

## Customize the Broadcast desk

Choose **Presenter** or **Director**, then **Edit layout**. Each has its own local presets. Midnight is the protected starting layout. The desk always opens in Presenter with output off.

- Drag a panel by its dotted title bar. Drop it below Preview, below Program or in the bottom row. The green line marks where it will land. Click the title to choose a location or move it one place at a time.
- Drag a green corner to resize. For exact sizes, click the title and enter a percentage of the available width and a height in pixels. Choose **Apply size**. Two adjacent 50% panels share a row where space allows. **Auto size** restores the full width and fits the contents. Narrow screens stack panels.
- Drag drawing tools and radar products onto other buttons to reorder them. Drag a tab such as Graphics to **Panel B** to keep it open alongside Warnings. You can also click a tab and choose its destination. Panel A keeps at least one tab.
- Drag one monitor onto the other to swap sides. In **Monitors**, drag the divider or use the Preview width slider. You can also focus the divider and use the arrow keys. **Swap sides** exchanges the monitors. On narrow screens they stack and your desktop proportions are retained.
- In **Controls**, drag a group or use its location menu to put it below Preview, below Program or across the full width. For example, move Rundown below Preview.
- In **Panel tabs**, move Graphics to Panel B to see it alongside Warnings. Move Panel B in **Controls** to choose where it appears. Use **Drawing tools** and **Products** to change button order by dragging or pressing the arrows.
- **Undo** and **Redo** step through edits. Escape cancels a drag or closes the panel options first. Resizing the browser during a drag cancels that drag and keeps earlier edits. **Cancel** or Escape with no active edit discards the draft. **Save layout** applies it locally. To return to the original desk, choose **Restore Midnight** and then **Save layout**.
- **Manage & share** saves copies and imports or exports JSON containing layout positions and sizes. Review an import before saving. The local profile stores up to 12 named layouts per mode across port changes. If the file is damaged, the desk tries the previous version, then Midnight. If another desk saves first, you can save a new copy or cancel to use its changes. To remove a preset, select it and choose **Manage & share → Delete layout → Confirm deletion**. Deleting the active preset restores Midnight. Deleting another preset leaves your saved layout active.

Stop automatic shot playback before editing. During edits the desk blocks Take, Restore previous, output arming and broadcast hotkeys. Standby and Disarm remain available. The clean feed stays at 1280 × 720. Saved layouts exclude radar data, camera URLs, private notes, shot lists, hotkey assignments and output credentials.

## Check the source

If a map is incomplete or archived warnings take more than five seconds, Preview shows **Check source**. A dash in the warning count means the feed was unavailable. **Refresh** retries missing tiles and warnings for Preview. Verify the result, then use **Take to Program** to update the held picture. Automatic shot playback stops on incomplete sources. If you see **Check source time**, Take is blocked. Refresh the live scan and confirm its time before proceeding.

## Try a 90-second Dallas segment

1. Wait for both monitors. Private Preview shows velocity. Local Program shows reflectivity from the same KFWS volume. Each sweep has its own clock. The **Replay** tag stays visible even with graphics off.
2. Select a warning to reframe. Use Compare with CC to examine the same area. Move the divider, Probe a gate and Draw an outline. Only drawn marks go to Program on Take. Probe uses quantized display bins. Raw velocity may alias.
3. With the map focused, press Space to Take, B to return or Escape for a standby slate. When a layout button has focus, Space activates that button. In the layout editor, Escape cancels edits. Use 1–6 for radar moments and the arrows to step through completed scans. The play button loops Preview. Take freezes a single scan. Save shot stores the view in this tab. Play shots runs a repeating five-second cut sequence on Program for saved views of one recorded volume. Remove other volumes first. A manual cut interrupts it.
4. Try Motion by picking a persistent feature, stepping forward and picking that same feature again. The private estimate uses great-circle displacement and sweep timestamps. Compare against the bulletin. A developing line can change shape between scans.
5. Pan to the area of interest before entering 3D. Drag to orbit, adjust pitch or cutoff, compare an isosurface with a top view or a west–east slice, then save the angle. This is a reconstructed 80 km reflectivity volume. The slice offset is relative to its center. The 3D view omits warning polygons. Use **Restore previous** to restore a prepared 2D view.
6. In Graphics set location, station credit and headline. A selected warning retains priority. Check presenter space before drawing. Rundown keeps notes private and offers preliminary reports from the previous two hours, filtered by both event and issuance times. Sources can revise reports. Shots and notes last until reload.
7. In Live, select the station, verify label, clock, coverage and source age, then Take. Auto refresh updates Preview at the latest volume. Program holds that scan until a new cut or the freshness limit. Regional options include an SPC outlook, MRMS composite, 30-minute rotation and MESH estimates, and a categorical precipitation flag. Check the timestamps again after switching products.

## Workflows from the reference broadcasts

These observations come from selected frames and caption passages. They describe visible workflows. No access to the presenters’ private systems or control protocols was assumed.

| Reference | Use at the desk |
| --- | --- |
| [N8 Snyder, tilt review](https://www.youtube.com/watch?v=GWUgM0dxk7c&t=91s) and [Dallas analysis](https://www.youtube.com/watch?v=GWUgM0dxk7c&t=306s) | Keep the storm centered, compare velocity and CC at matching elevations, then explain the vertical structure. A low CC value alone cannot establish debris. |
| [Texas Storm Chasers, warning detail](https://www.youtube.com/watch?v=UzlofDFf-vc&t=10897s) and [paired road cameras](https://www.youtube.com/watch?v=UzlofDFf-vc&t=16345s) | Keep the warning in context while checking each feed's location, credit and delay. Cue one or two approved feeds before cutting. |
| [Ryan Hall, moving to hail between scans](https://www.youtube.com/watch?v=pS7vRAtkhUw&t=1829s) | Prepare the hail estimate while the warning stays on Program. **Restore previous** returns to the last picture. Refresh for the next observation. |
| [Ryan Hall, tracking movement across scans](https://www.youtube.com/watch?v=i6pwsdtdMuQ&t=2279s) | Check a manual estimate against official motion and avoid extrapolating a newly developing cell. |
| [Ryan Hall, lowest-tilt velocity request](https://www.youtube.com/watch?v=s3d7CIKbEa8&t=6095s) and [recap](https://www.youtube.com/watch?v=s3d7CIKbEa8&t=13817s) | Call out station, product and elevation. Check the source clock on Preview before Take. Separate recent reports from current warnings. |

## Local output and limits

**Arm output** makes the current Program available to viewers of the local **Clean feed** on this computer. Only one desk can own this output at a time. **Standby** cuts to the standby slate. **Disarm** releases output control. Use a 1280 × 720 [OBS Browser Source](https://obsproject.com/kb/browser-source) on this computer. Anyone on this machine with local access can view an armed feed. The desk sends rendered JPEGs, up to ten per second with video, plus heartbeats. The connection indicator means a local viewer acknowledged a frame. It does not confirm a station transmission. A lost heartbeat returns the feed to standby. Keep a separate OBS fallback. No recording or external streaming is started.

Use only approved HTTPS MP4 or HLS sources with cross-origin playback enabled. Include place and credit. Video is muted and delay is unknown. Check the content manually, including black frames. Revoking clearance or a decoder stall drops the inset. No camera credentials are stored. Check local map, data and video redistribution rights before use.

The warning queue covers the three listed hazards whose polygon bounding-box center falls within 240 km of the selected station. Counts exclude text-only alerts and can miss polygons extending into the area. This is a scoped display, never an all-clear indicator. [NWS alerts](https://www.weather.gov/documentation/services-web-api) are polled, with archived polygons and reports from [Iowa Environmental Mesonet](https://mesonet.agron.iastate.edu/). Live warning overlays time out after 90 seconds without refresh. Live radar older than 15 minutes cannot be cut. Check official warnings independently. The [MRMS flag table](https://www.nssl.noaa.gov/projects/mrms/operational/tables.php) distinguishes snow, convection and hail. Unknown categories are omitted. Regional fields are reduced for display. No resident exposure estimates, validated winter mix, or complete historical warning totals are asserted.

Before on-air use validate actual cameras and OBS on the station machine, compare alert updates and cancellations against independent monitoring, verify caption clearance and complete an extended failover and performance drill. This build has no authenticated remote deck, station tally, full-rate 1080p transport or automatic scene handoff to a remote switcher.

## Building the operator controls

The Presenter and Director controls use React and TypeScript in `scripts/broadcast/ui/desk.tsx`. The layout editor moves the containers around each control group. React keeps its inputs mounted across those moves. The existing controller handles radar preparation, cameras and Program, and the clean feed loads no React code.

After editing the controls, run the following from the repository root.

```sh
npm ci --prefix scripts/broadcast/ui --ignore-scripts
npm run build --prefix scripts/broadcast/ui
cargo build --locked -p hookecho --bin hookecho
```

Include the generated module and license file in `scripts/broadcast/vendor/` with source changes. The desktop binary embeds both files. CI runs `npm run check --prefix scripts/broadcast/ui` to verify types and reproduce the bundle.

## Checks

Run `node scripts/broadcast/layout-check.mjs` after building for the isolated two-port layout and clean-feed checks. Run `cargo test --locked -p hookecho --test broadcast_mode` for the embedded server and output checks, and `node --test scripts/broadcast/*.test.mjs` for the warning and time rules. Build with `cargo build --locked -p hookecho --bin hookecho` and run `node scripts/broadcast/check.mjs` with Chromium and Puppeteer available. This test starts the binary from a separate directory on a temporary port. It first simulates missing tiles, stalled warnings and stale live data, then exercises the Dallas and Moore replays with public data services. Set `HOOKECHO_BIN=target/release/hookecho` to test the release executable. Add `HOOKECHO_TEST_VIDEO=1` with FFmpeg and libvpx installed to exercise camera cueing, cutting and clearance withdrawal using a local test pattern. For source development, `npm run broadcast` launches the same desktop server with Cargo.

Run `cargo test --locked -p hookecho --lib app::broadcast` and `node scripts/web/program-output.mjs` for the existing Studio paths.
