# Changelog

Release notes for the browser, desktop, and Android apps. See the
[latest downloads](https://github.com/d4vid87/hookecho/releases/latest) or
[browse the release history](https://hookecho.io/changelog/).

## Unreleased

- Linux, Windows and experimental macOS now share all ten desktop layout templates with the website. Click the diagram beside **HOOKECHO** to change layouts or press **E** to edit the current one. Drag panels and individual controls into groups, split a view, float a tab or tuck it into a drawer. **Save & finish** remembers each arrangement separately on that device.

- Menu icons show one hover description. New desktop sessions still start in **Open sky** with **Midnight**.

- Hold the right mouse button and drag left or right to rotate the 2D radar map. Select **2D** to face north again.

- Storm volume on the web now shares the radar’s optional on-device English voice pack. Hold **M** or the mic beside **Split** to change the volume product, switch views, step through scans or adjust the camera. **Undo** restores the previous volume product without changing the map.

- On station radar, choose **[Voice](docs/voice-commands.md)** to download optional English voice commands. Hold **M** or the mic and say a product name to switch on release. Say “national”, “radar”, “dual”, “quad”, “2D” or “3D” to switch views. “Add place” opens the editor and “save this place as School” lets you review the name and coordinates. Use **W A S D** to pan the map. Audio stays on your device. The microphone stays off until you grant access and use the control.

- Open **[Palettes](docs/GUIDE.md#change-the-map-and-radar-colors)** in any desktop template to search [WxTools](https://www.wxtools.org/home) color tables by product. Choose a strip to apply it across layouts. Hail, echo tops and vertically integrated liquid have their own colors under **Layers**. NROT and PTDS tables are available for preview and download only.

- Choose from [twelve radar themes](docs/GUIDE.md#change-the-map-and-radar-colors) on desktop and mobile. Each pairs a basemap with matching controls. Ridge adds shaded relief and Orbit adds aerial imagery. All twelve share the same road detail and highway shields. Midnight remains the default.

- [Open HookEcho](https://hookecho.io/) to preview layouts, choose a theme and pick a location. Choosing a location starts the local radar loop automatically. You can pause while scans load. Archived scans still open paused.

- All ten radar templates now use a [movable 3D toolbar](docs/GUIDE.md#switch-between-2d-and-the-tilted-map). Drag the six-dot handle to keep a storm in view. Each template remembers the position. Camera settings and profiles can still open in a docked panel.

- New desktop browsers start in **Open sky** with the **Midnight** theme. Returning users keep their saved layout. Choose **Layouts** to browse ten redesigned [FlexLayout templates](docs/GUIDE.md#dock-radar-panels). Filter by task, enlarge the Dallas replay screenshots and use the arrow keys to compare them. Choose a layout to start using it immediately. Each layout remembers its own changes. **Layouts → Full map** returns to the regular radar.

- **[Edit layout](docs/GUIDE.md#edit-a-radar-workspace)** or **E** opens one editor across the regular web radar and all ten templates. Choose a panel, a target and a side, or drag tabs and controls into place. Resize splits, pin tabs, add drawers and float controls. National Overview’s controls and timeline can dock too. **Save & finish** keeps your changes. Switching layouts or opening **Radar controls** prompts you to save or discard pending edits.

- Regular radar and the Broadcast desk share rounded controls and clearer selections. On a single radar map, **Expand radar** hides the panels and **Show panels** restores them. Saved layouts keep their custom splits.

- Desktop web **National Overview** now plays reflectivity automatically when you choose HRRR, Euro, GFS, RRFS, GEFS or EPS. Euro, GEFS and EPS use labeled surface estimates in dBZ. The top bar keeps the scale and layer switches off the map. White streamlines show the jet stream. **Retry** keeps your selected field, hour and playback state.

- **Linked radar** opens reflectivity and radial velocity side by side from a single radar view. Change products above either map and use one timeline below both. Existing multi-pane views and custom panel arrangements are preserved.

- **[Saved layouts](docs/GUIDE.md#move-and-resize-radar-controls)** is available in **Customize**. The factory layout stays locked by default. Switch to a personal layout, save a copy for later by clearing **Use now**, or choose **Midnight · Factory** to return without deleting your copies. A damaged layout no longer prevents other saved layouts from loading.

- Radar playback now limits how much a late frame can shorten the next scan, including the hold at the end of a loop. If a scan fails to download, live playback can start with the available scans and include the missing scan when it arrives. [Wheel zoom](outputs/layout-baseline/README.md#wheel-zoom-verification) now reuses radar station positions for markers, hover controls and road labels on each frame.

- **[Touch layout](docs/GUIDE.md#touch-layout)** lets you arrange Radar shortcuts, playback, the color scale and Field Mode’s Compass separately for portrait and landscape. Storm volume remembers your control placement and split width. The lightweight viewer can move its toolbar to either edge. Midnight remains the default.

- **[Panes and charts](docs/GUIDE.md#arrange-panes-and-charts)** in desktop Radar now support adjustable Dual and Quad splits, pane swaps, independent camera and time links, and a side scale for each pane. Pin readings, bind charts to a pane, or focus and restore charts, maps and National controls. Save your arrangement in **Customize → Edit layout**.

- **[Tool library](docs/GUIDE.md#make-a-tool-set)** lets desktop radar users search for commands, pin tools to named tabs and switch between saved tool sets. Choose **Customize → Tool library** to try it.

- **Custom radar layouts** let you move, dock and resize the station panel, color scale, playback bar and Warnings shortcut in desktop Radar. Open [Customize → Edit layout](docs/GUIDE.md#move-and-resize-radar-controls) to save local copies or restore the factory layout.

- **Presenter** is now the default [Broadcast Mode](docs/BROADCAST_MODE.md) layout. Prepare radar and graphics on a large private Preview, cue saved shots from Rundown, or switch to Director for equal monitors. Output starts disarmed. Refresh now retries missing map tiles, and slow archived warnings show a source check while radar stays usable.

- Web radar now puts **Broadcast** beside **Field mode** by default. Look under **More** on narrow screens. The local server opens a separate [broadcast desk](docs/BROADCAST_MODE.md), and the hosted site shows how to connect to your desktop app.
- **Midnight** is the default theme. Menus use OLED black, and Compass controls match the neon green selected tab. Play is green and Pause is red. Choose **Blue Hour** for the navy palette.
- Hourly precipitation maps now use the end of the reporting period consistently, fixing missing URMA rainfall data when the decoder already returned the end time.

- **Dual Pane** and **Quad Pane** share Level II downloads and decoding. Current scans get priority over loop history, and missing products can recover as new data arrives. The station picker caches search results.
- In **Layers**, search by name or product code, star favorites and reorder supported grids. **Storm tracks** can rank cells by proximity to saved places, map visibility or peak reflectivity. Arrival estimates use the first projected crossing of a saved radius.
- The full web app opens **Lit volume** by default when you tap **3D** on a NEXRAD reflectivity map with a live or complete archived scan. The opening view shows the full 80 × 80 km window and adapts to weaker echoes. Use **Peak** to zoom to the strongest return and **Fit** to restore the overview.
- In the default web radar, use a tracked cell or warning for storm motion, draw a **3D area** in Map tools, or use **Split** to resize the map and volume side by side on screens at least 820 pixels wide. Rotate a slice through a selected echo with **Swing**.
- The default web **3D** view now shows roads, towns, radar location, scan-time warnings and estimated cell tracks. Customize **Display → Ground layers** to show boundaries or hide overlays.
- Select **ZDR** or **KDP** on supported scans. Use **Top → Altitude** to examine a horizontal layer. Open **Trends** to compare cell reports and load rotation and correlation readings for up to four recent scans.
- Compare nearby radars by estimated beam height and live feed age, see the time of each tilt, and use two velocity pins to measure the velocity difference and estimate rotation from opposing returns.
- Open **Settings** in Sweep or **More → Controls** in Midnight. Choose **Field mode** to open **Compass** for map measurements, scan-matched storm motion, nearby bulletins, route crossings, observation logs and offline maps. GPS now rejects stale fixes and stops listening on disconnect. On the web, Compass saves up to six completed scans for offline replay.
- Use **Studio** to export wide or vertical loops and share a scene.
- Desktop **Studio** adds delayed OBS starts, a local remote, live NWS forecast cards and optional warning holds for saved places.

- **Clearline** is the default desktop toolbar. Switch between **Radar**, **National**, **Dual** and **Quad** from the top row. The arrow at the far right hides the shortcuts and gives the map more room.
- **Replay** shows the date in the station panel’s time zone. **Archive** returns to live radar. **Warnings** shows the alert count and feed status when available.
- Choose **Customize** or press **T** to reorder the nine default shortcuts. When space runs out, **More** keeps your remaining pins in order and groups unpinned tools by purpose.
- Phones start in **Midnight**. Saved phone and desktop layout choices remain independent.

## Phone layouts, forecast loops and backup alerts - 2026-12-21

- Phones start in the default layout. Tap the **HookEcho logo** to switch to **Arc** for one-handed controls, **Beacon** for saved places and alerts, **Reel** for radar and forecast timelines, or **Tandem** for linked comparisons.
- **More → Edit shortcuts** changes the three shortcuts for the current phone layout. HookEcho remembers your phone layout separately from the desktop layout. Larger screens still start in **Sweep**.
- **Compare** opens two or four linked maps. Rotate the phone to compare two products side by side.

- **Layers → Models** opens on HRRR simulated reflectivity. Tap **Play loop** to watch forecast hours advance from one run. Pause on a frame from the panel or the floating scale. Switch to RRFS or GFS for another simulated radar view. Precipitation totals and 2 m temperature are available on all three plus ECMWF, GEFS mean and EPS mean. Check the accumulation window, read values at a pin and turn on **Overlay observed radar** to compare with live scans.
- If the U.S. alert feed fails, HookEcho checks NOAA’s alternate map service for warnings, watches and advisories and retries the primary feed automatically. **Backup** flags limited coverage. Map records lack full bulletin text and do not trigger warning tones.

## Switchable layouts and 3D storm volumes - 2026-12-20

### Follow the same storm in different views

- Start in **Sweep** with the **Signal** theme. The first launch now takes you from layout to theme to location, then straight to live radar. Existing choices stay in place.
- Tap the interface name or press **I** to change views without repeating setup. Try **Lookout** for warnings near saved places, **Dispatch** for bulletin updates or **Almanac** for station reports. **Shift+I** returns to your last view in this session. Choose **Original** for Harbor.
- Pin a point. **Pulse** shows when the strongest echo passed it. **Prism** compares up to four linked products or lets you drag a divider between two. **Ascent** shows what the radar sampled at different heights.
- [Choose a workspace](https://app.hookecho.io/?setup) or open **Controls → Layout & theme** for all 27 layouts and 10 themes. **Customize bottom bar** lets you reorder shortcuts, hide individual buttons or clear the whole bar. Tap the interface name or press **T** to bring it back.

### Look inside a storm on the web

- Center live NEXRAD reflectivity on a storm and tap **3D** to open the latest completed Level II volume. Rotate it, use **Find peak** to locate a strong return behind the visible surface, then cut an east–west **Slice** through the storm.
- Check the original radar measurement, estimated beam height above the radar and sample time in **Gate inspector**. Empty cells stay empty, and aging scans are flagged. A volume takes time to collect, so different heights can show different moments.
- **Map** returns to the tilted map. Replay, linked panes and installed apps retain their map controls. Use **Storm profile** to check heights. Optional intensity peaks on the map represent signal strength in one sweep. [Explore the 3D controls](https://hookecho.io/docs/storm-analysis/#examine-hail-and-vertical-structure).

### Read the map at a glance

- The station card shows the scan time, source and a filter scale. Stripes mark weak reflectivity hidden by the cutoff. Tap the scale to adjust it in **Map & colors**.
- On the seven new interfaces, change products from the legend beside **Play** and reach **GPS** and **Archive** from the top bar. The header now carries the multicolor hook mark.
- Phone controls make room for drawing, forecasts and active alerts. In Original, **Monitor mode** and **Map & colors** share a row to keep settings within reach.
- The browser starts loading the engine earlier. Smaller downloads, steadier playback timing and less repeated work during 3D rendering are enabled by default.

## 0.13.0 - 2026-12-16

- Practice replaying the 2013 Moore storm and reading its warning with Professor Bolt. Jump to your map, set a warning radius or continue with six optional lessons. Resume from Controls.
- Track storms near Home, Work and custom places. Search for a business by name and town, verify the pin and set each watch radius separately. New places start at 20 miles.
- Compare four linked radar products. Pin a location in Analysis to read each value and check the scan times. Russian CC and WDT CU ZDR are the new default dual-pol palettes.

### Radar and storm tracking

- Check the displayed scan time, source and playback state together. Map hints explain when coverage or filters may be hiding returns.
- The velocity legend shows motion toward and away from the radar. Analysis helps locate the station when it is off screen.
- Choose full available range or limit the display to 230 km. In CC and ZDR, optionally hide gates with weak or missing reflectivity from the same sweep. The mask starts off.

- **Map & colors → Rain** adds a gate filter for live and archived reflectivity. Adjust station and MRMS cutoffs separately. Reset restores 16 dBZ for stations and Off for national radar.
- Corrected the colors and transparency of SparkRadar and other palettes. Changing palettes also updates paused radar and national mosaics without reloading the scan.
- **Radar** starts with a single station. Tap **MRMS** to add the national mosaic. **National Overview** starts with the mosaic and offers a front and pressure legend, jet stream winds and an HRRR forecast.
- Open **Layers** to follow cells, inspect hail estimates, peak reflectivity, echo tops and VIL, or combine radar with surface observations and GOES imagery. Tropical tracks show forecast positions and intensity.
- Open **Tilt** for a flat perspective map. Optional rain peaks show return strength from a single sweep. Choose **Storm profile** on Level II to read reflectivity and estimated beam height across tilts.
- The compact bottom bar keeps **Layers**, **Forecast tools**, **Places**, **Map & colors** and **Map tools** within reach. The six map tools preview measurements, drawings and projected tracks.

### Warnings and forecasts

- See which saved pins are inside a warning and which only overlap by radius. Check for delayed or incomplete coverage and choose **Pin only** for any place.

- The warning tone plays for new warnings that reach a saved watch radius in the live viewer. Mute it in **Controls → Settings → Warning preferences**.
- Special Weather Statements lead with the weather office’s subject in the list, bulletin and read-aloud view. Search for a topic like snow or fog. Selecting an alert opens its full bulletin directly.
- **Map & colors → Alerts** includes eleven polygon styles. Veil starts at 100% of its fill strength and fades between zoom 6.35 and 7.35. Change the fade-out zoom from 4 to 16 or use your current zoom. Outlines, labels and tap targets remain available.
- Alerts with polygons can appear while county boundaries load. Missing U.S. boundaries and failed requests retry after 30 seconds. Beyond station range, switching to a suggested radar keeps your view.
- Use **Forecast tools** to find a planning window, check hazard outlooks and river gauges, or compare cities. Inspect storm trends, the storm environment, point soundings and ensemble spread.

### Performance and distribution

- Skip the storm intro on hookecho.io or choose **Use still image** to remember your preference. The animation adjusts to your device, pauses offscreen and uses a still image when you prefer reduced motion.
- Radar menus now share consistent spacing and centered icons. On phones, forecast actions and navigation buttons stay clear of the toolbar when you turn the screen.
- The browser prioritizes the first radar scan and limits background uploads while drawing the map. Browser scripts and the radar engine load in parallel. Supported devices share large scans across workers. Lower-memory devices retain the smaller decoder.
- Map labels and road shields take less work to place. Desktop and Android can use multiple CPU cores to prepare 3D volumes and radar products.
- Windows packaging now extracts the verified speech runtime without depending on a separate unzip utility. Release notes identify the version and commit. Older downloads are retained for rollback.

## Map controls and saved places - 2026-12-09

- Organize Controls into Radar view, map actions, and Settings. Playback, Display,
  Radar detail, and Warning preferences now open separately.
- Select a basemap from Display. Use the included WxTools rain intensity and
  velocity palettes or choose Default to restore the original colors.
- Find a location by U.S. street address, town, or ZIP code. Save, rename, and
  reopen places from the same panel. Set a Home watch radius and undo an
  accidental removal while the app is open.
- Hold Shift and drag to fit the selected rectangle on desktop. Keep all maps
  synchronized when zooming a linked Analysis view.
- Keep live warning polygons steady while radar loops. Archived warning polygons
  follow the displayed scan time.
- Keep pan and zoom within the North American map region, including Alaska and
  Hawaii.
- Show a checkmark beside the selected SPC outlook day. The playback button shows
  a green triangle while the loop runs and yellow pause bars while paused.
- Refresh the public guides, screenshots, and replay videos for this layout.

## Live radar controls and SPC outlooks - 2026-12-09

- Open into live radar with a map-first Controls drawer, visible radar sites,
  and an ivory marker and outline for the selected site. The newest scan
  appears first and the 15-minute loop starts after its frames load.
- Switch live NEXRAD between Auto, Level II and Level III. The status labels the
  source of the displayed image. Choose from the available Level II elevations
  in local Radar and Analysis.
- Save a named place with **Custom locations** and use **View radar here** to
  check warnings at that place. The local warning banner tells you when a
  warning covers the chosen place and shows reported motion when available.
- Use the toolbar's one-tap play/pause, Rain and Velocity switch, and MRMS mosaic.
  Set the loop window or frame count, playback speed, and hold on the newest scan
  in Controls. **Go live** returns from archive playback.
- Tap **SPC** to show or hide the convective outlook. Choose **Day 1**, **Day 2**,
  or **Day 3** next to it. The toggle restores the last selected day for the session.
- National Overview puts MRMS underneath active tornado and severe thunderstorm
  warnings and shows surface fronts, highs, lows and troughs. Tap a warning to
  frame it on local radar.
- Analysis opens four linked views of reflectivity, velocity, correlation
  coefficient, and differential reflectivity. Pan and zoom together, then play
  the loop or step between linked scans. Other radar products, estimated hail
  size, rotation tracks, and radar tools live in Controls.
- Warning popups focus on bulletin information. Map Margin handles long bulletins
  and keeps its footer actions reachable. **Estimate warning exposure** appears
  only in supported areas.

## Lightweight radar viewer - 2026-12-09

- Open to live rain intensity and velocity. The latest scan appears first, then
  the rolling 15-minute loop starts when its scans are ready. Tap a radar site
  on the map to switch stations.
- See whether a warning covers your current location, Home, or a town or ZIP
  you choose. Open warning details for the bulletin's storm motion and local
  expiration time.
- National Overview shows MRMS radar under active tornado and severe
  thunderstorm warnings. Open a warning to frame it on local radar.
- Analysis links velocity and reflectivity for scan-by-scan comparison. Swap in
  correlation coefficient or turn on estimated hail size and rotation tracks.

## Signal Rail radar controls - 2026-12-09

- Select **Rain intensity** or **Velocity** on the playback toolbar to pause
  on the displayed radar volume and compare the two products. A checkmark
  marks the active product. Velocity shows motion toward or away from the radar.

## Highway Spine and live startup - 2026-12-08

- Highway Spine is the default for new profiles and for sessions that carried
  over the old Dark Streets default without a saved map preference. Major roads
  use shaped highway shields, and local streets and names appear as you zoom in.
- The radar color scale stays on the map. Its explanations are available under
  **Read the color scale**.
- The browser and desktop apps reopen at live radar while remembering the
  station and view. Opening a dated replay link still selects that scan.

## Radar and storm analysis - 2026-12-07

- Play the last 15, 30, or 60 minutes, step through individual radar cuts,
  and compare reflectivity and storm-relative velocity at the same scan time.
- Selecting a warning highlights its boundary. The bulletin groups affected
  counties by state, shows local expiration, and opens a one-hour warning
  activity chart. Pinned storms collect changes since the last review.
- The warning impact panel shows residential estimates and a school and
  hospital roster in the Wichita Falls and Burkburnett coverage area. It lists
  the source year and identifies partial Census blocks.
- Analyze storms with a movable velocity or correlation lens, a storm-centered
  archive loop, split and merger history, a height-by-time rotation view,
  and comparisons between projected and observed storm centers.
- The Storm Inspector ranks eligible cameras by projected arrival. It displays
  provider bearings, timestamped camera archives, optional vehicle telemetry,
  and lightning rates with coverage indicators.
- Compare SPC outlook issuances and HRRR arrival windows, save a briefing,
  and verify it against observed MRMS radar.
- Desktop operators can stage radar, a credited camera, or a forecast card in
  a separate OBS program and save an ordered rundown.
- The [field-reports service](https://reports.hookecho.io/) accepts media submissions
  for private review and publishes credited incident timelines with stable correction URLs.

## Radar playback and live comparisons - 2026-12-06

- Longer single-station live loops buffer the requested window within the radar
  memory budget, prepare upcoming scans ahead of playback, and take in new
  completed scans at the loop boundary.
- The first live radar loop keeps the latest scan visible while it prepares the
  opening frames. A slow download waits its turn, and unavailable scans remain
  marked as gaps.
- Linked live panes at the same station share one decoded radar stream.
- Live Slidell links open Hammond (KHDC). Dated replays keep the original
  Slidell radar and coordinates.

## Place-first alerts - 2026-12-04

- The weather alert panel puts Home and other saved places first. Read the full
  alert name, affected area, and expiration before opening the bulletin.
- A live tornado or severe thunderstorm warning covering a saved point stays
  visible on the map. New coverage and official damage-threat upgrades draw
  attention once. Open the warning strip to read the issuing office’s instructions.
- Android adds an opt-in vibration-only mode with separate previews for a new
  warning and an escalation.
- The web app adds opt-in notifications for saved places when Web Push is
  available. A notification opens its specific bulletin.
- The desktop MQTT integration can publish local warnings to a Home Assistant
  dashboard and keep a designated light on until the last warning clears.

## Station Inspector - 2026-12-04

- Open the map menu to see the selected radar station. **Station radar** opens
  its products and playback controls. **Compare products** brings up the
  comparison tools.
- **Around this station** groups weather alerts, overlays, locations, chasers
  and sensors. **Other views & tools** holds worldwide and national radar,
  analysis, settings and help.
- On desktop, read a bulletin in **Map Margin** alongside the Station Inspector.
  On a phone, closing the alert sheet returns you to the inspector page you
  opened it from.
- Choose whether to show warning, watch and advisory areas independently on
  the map.
- Set how long playback holds the newest frame before restarting a loop, from
  **0 to 5 seconds**. The default remains **2 seconds**.

## Map Margin, Dispatch Board, and radar playback - 2026-12-04

### Alerts and navigation

- **Map Margin** keeps the radar visible while you read a watch, warning, or
  advisory. Review the affected area, expiration, and available hazard details,
  then expand the source bulletin. The panel opens from the right on desktop
  and from the bottom on phones.
- **Dispatch Board** groups the main menu into Views, Weather, Places, and
  Settings. Open it from the map to switch workspaces, find alerts and overlays,
  manage saved places, or adjust radar and display settings.

### Radar playback

- New profiles default to **8 frames per second** for radar, MRMS, satellite,
  and forecast loops. The newest available frame holds for **two seconds**
  before a loop restarts. Existing profiles keep their saved speeds and loop
  lengths.
- The full viewer requests up to 14 recent station scans for new profiles,
  subject to availability and the device's radar memory budget. Timed layers
  stage the next image so the current one stays visible during loading.
- HookEcho Lite uses the same cadence for its six-scan loop and keeps loaded
  scans available as new scans arrive.

## Aurora Glass playback controls - 2026-12-03 (rolling release)

- The History & playback menu uses the Aurora Glass design. The selected radar
  station, archive date, and playback speed are easier to find together.
- Press Escape to close the menu and keep the map controls visible. On mobile,
  the Back button also closes the menu.
- New radar, MRMS, satellite, and forecast loops default to one frame per second.
  HookEcho honors previously saved speeds for each source.

## Bold warning contours - 2026-12-02 (rolling release)

- Draw storm-scale warnings with bold, unfilled boundaries so reflectivity stays
  visible through the warning. Tornado warnings are bright red. Tornado and flash
  flood emergencies use a double magenta outline.
- Simplify watch and advisory contours at regional and national zoom. Use shared
  edges where areas overlap and retain the original geometry for selecting bulletins.
- Refresh the website and GitHub galleries, including the desktop and phone demos
  and all twelve radar lesson cards.

## Clearer radar overlays and smoother maps - 2026-12-01 (rolling release)

- Give SPC mesoscale discussions a translucent lavender inner rim and a compact
  discussion label, leaving radar and the map visible through the center.
- Mark the selected radar site with a fine continuous ring. When enabled, the
  loaded scan boundary takes its place and shows the actual displayed extent.
- Draw adjacent and overlapping advisories with a shared outer edge and a
  quieter divider between hazard types. Click the overlap to read each bulletin.
  Warnings retain stronger contours and emergencies keep their double outlines.
- Remove regional alert-count badges from the map. Browse current bulletins from
  the Alerts control.
- Reuse basemap labels and fallback tiles during pan and zoom. Keep interstate
  shields out of the broad overview and bring in road detail as you zoom closer.
- Include the geometry dependencies in Flatpak’s offline build source list.
- Refresh HookEcho’s website and GitHub media with the updated interface.

## Reliability and responsiveness - 2026-11-18 (rolling release)

- Reserve Android alert checks for every saved location before sampling their
  boundaries, and disclose incomplete coverage instead of reporting “All quiet.”
- Share one bounded alert poll across Android service, worker and widget triggers;
  coordinate notification history and keep network work out of receivers.
- Clear unfinished cross-sections and stale product images without crashing when
  a new transect has only one endpoint.
- Commit browser weather-cache payloads and metadata atomically, preserve offline
  pins during refreshes, and recheck pins before eviction.
- Include the Earth limb in full-disk satellite bounds, preserving high-latitude
  coverage and continuous longitude across the date line.
- Recognize complete main releases in the update checker and compare their commit
  ancestry so older or divergent builds are not advertised as upgrades.
- Coalesce native settings and recovery saves on one background writer, retain
  save-error reporting, and flush the latest snapshots on normal exit.
- Bound native satellite display decoding before allocation and move decode,
  projection and RGB composition to a limited background CPU pool.
- Check import sizes before reading, prepare documents and native marker icons
  off the UI thread, and use the browser decode worker for document imports.
  Bound ZIP expansion, copied labels and aggregate GIS geometry; validate imported settings
  before writing palette files and reject results for changed import targets.
- Reuse vector fallback selections across unchanged frames in both rendering and
  cache protection, invalidating them when coverage or resident tiles change.

## Radar freshness and recovery - 2026-11-18 (rolling release)

- Continue live Level II ingestion during live-loop playback, with one bounded
  mutable head and an unchanged historical playhead. Keep partial scans out of
  immutable archive caches, offline packs and pinned replay cases.
- Reject late scan/VCP rollbacks and retain supplemental low-level acquisitions.
  Use selected-sweep radial times instead of volume or upload times; distinguish
  Level III generation, volume-start and message-transmission clocks.
- Keep displayed time/source tied to the painted frame. Add bounded local pipeline
  and worker timings with explicit unavailable publication/presentation stages.
- Preserve queued radar jobs when a decode worker restarts. Preserve cache age,
  shorten mutable Level III latest-pointer caching and reject unsolicited partial
  proxy responses while retaining historical archive caching.
- Reconcile browser radar promptly after network recovery or foreground return;
  show the effective polling interval under battery saver and metered data.
- Bound MRMS download/decompression/grid allocations and reject missing valid times.
  Validate GRIB image and packed-data counts before expansion; reject truncated data
  instead of inserting valid zeros, preserving constant fields and missing values.
- Stop Android data-sync services promptly on OS timeout and label widget timestamps
  as snapshot save times, which do not imply fresh weather observations.

## 0.12.0 - 2026-11-11

- Remove beta version suffixes and Preview labels from shipped web, desktop,
  Android and Docker builds. About, command-line version output and package
  metadata identify version 0.12.0 on the stable channel.
- Publish tested main builds as the latest main GitHub release, titled Hookecho,
  and update Docker's `latest` tag. Keep exact commit tags for reproducible downloads.
- Increase Android's version code and allow Windows MSI replacement at the same
  numeric version so existing beta installations can upgrade.
- Update website download copy, release selection and package metadata to use the
  main release, and embed the exact source revision in Docker builds.

## Radar correctness and resource limits - 2026-11-11 (rolling release)

- Align GOES RGB imagery to the geographic display grid and remove repeated
  channel-coordinate comparisons from the pixel loop.
- Correct the derived hail-layer mask, preserve archived echo tops and hide live
  hail products during archive playback. Avoid empty or duplicate hail jobs.
- Keep freezing levels tied to their radar station, refresh cached levels and use
  both heights from the same model analysis. Clear stale ZDR/bright-band results.
- Retry missing advertised TDWR products without treating partial downloads as a
  complete volume. Require usable low-tilt reflectivity and complete archive data.
- Reuse storm-cell warning membership across frames and panes, skip offscreen
  cells and reject distant polygons before checking their edges.
- Bound tile downloads, cache reads, raster dimensions and vector decompression;
  evict invalid cached tiles and retry once.
- Bound loop-capture memory, reducing export resolution for long clips. Encode
  native loops and browser GIFs away from the map UI, with progress and cancellation.
- Align Android's Java GameActivity dependency with the bundled Rust native glue.
- Refresh the website and GitHub screenshots, feature tours and playback loops
  with the current controls and Quiet Contour warnings. Preserve full-frame media,
  identify capture sources and dates, and check published media references.

## Quiet Contour warnings - 2026-11-06 (rolling release)

- Replace heavy white warning halos with fine hazard-colored contours, narrow
  charcoal edges and lightly tinted fills across live and archived map alerts.
- Give warning labels rounded dark surfaces, readable text and a colored accent.
- Preserve hazard colors, dashed watches, dotted advisories, emergency double
  borders and high-contrast scaling. Mesoscale discussions keep their Aurora rim.

## Radar control polish - 2026-11-06 (rolling release)

- Give the radar workspace consistent button heights, spacing and glass surfaces,
  with clearer alerts, station controls, playback status and product selection.
- Keep pinned shortcuts readable and wrap the playback controls before they overlap
  the corner cards. Preserve touch-sized controls on narrow screens.
- Hide the floating warning summary by default. Enable it under **Settings → Alerts
  → Map → Floating warning summary**; map warnings and notifications stay independent.

## Data, rendering and sync reliability - 2026-11-04 (rolling release)

- Fix high-zoom alignment between radar, basemap tiles, weather grids and overlays,
  including tilted maps, globe views, the date line and polar tile boundaries.
- Match animated wind colors to the knots legend, preserve missing-data areas during
  interpolation, apply opacity correctly and release inactive wind-trail buffers.
- Cancel obsolete radar, model and satellite requests when changing sites, times or
  panes, while retaining work another pane still needs. Move supported model decoding
  off the browser UI thread and limit concurrent native decoding.
- Correct RAP wind-component selection and keep missing model inputs from producing
  misleading significant-tornado or supercell-composite values.
- Recover from damaged cached radar scans, reject incomplete model byte-range
  responses and write cache files atomically. Preserve downloaded offline maps when
  clearing ordinary caches.
- Bound browser tile-cache copies and writes, image downloads and decoded image
  dimensions. Resize imported marker icons for display and prevent icons with the
  same filename from replacing one another.
- Preserve in-app settings edits made during a Drive pull. When local and remote
  changes conflict, offer **Keep this device** or **Use Drive copy**. Signing out
  cancels pending sync and prevents late results from restoring the session.
- Include custom palette contents in cloud sync and settings backups, including
  browser import/export. Custom sound files and marker images remain device-local.
  A Drive pull can still replace the active palette selection if its local file is
  edited externally during the pull; the original file is not overwritten.
- Use Android's document picker for imports and offer **Save to files** or **Share**
  for exports. Imported palettes and alert sounds survive cache clearing.
- Initialize the browser's Amy voice when needed, reuse its verified local model and
  report recoverable startup failures. Android Stop and emergency preemption cancel
  queued or active speech without reporting cancellation as a voice failure.
- Use service-worker notifications where supported, assign distinct Matrix message
  identifiers and honor server retry delays within a bounded delivery window.
- Correct chase-replay timing across frame rates and sparse GPS fixes, and avoid large
  jumps after a stalled frame.
- Keep the radar-site selector inside resized windows and improve accessible labels
  for its search, collections and network filters.

## Worldwide regional radar - 2026-11-04 (rolling release)

- Add region-aware overview selection and country filters in the site selector,
  retaining saved map positions and the products available from each selected radar.
- Add the European OPERA composite, Japanese JMA observed rainfall tiles and Taiwan
  CWA numeric reflectivity to regional overview alongside Canadian ECCC imagery.
  Support available European site history and use published observation times for
  playback.
- Add a server-side gateway for South Korea's KMA composite. It requires an authorized
  KMA API key and has not been live-verified without that credential.
- Use RainViewer as a composite fallback in supported regions, with shared request
  limits and bounded frame/tile caches. Decode large supported composites in the
  browser worker when available.
- Keep source attribution, native units and missing-data distinctions visible.
  Coverage and history vary by provider; composite imagery does not supply invented
  velocity, elevation or dual-polarization products. Satellite precipitation remains
  a separate estimate layer, not ground radar.

## Radar accuracy and workflows - 2026-11-03 (rolling release)

- Compare raw and corrected NEXRAD velocity in linked panes paused on the same archive
  scan. Use the measured Nyquist limit; leave correction unavailable when that limit
  is missing or inconsistent.
- Keep the displayed scan clock tied to the image actually painted. Label an absent
  product unavailable instead of drawing a different measurement under its legend.
- Notify when a warning's impact tier increases, including continuation bulletins,
  while suppressing duplicate county parts and ordinary repeated updates. Retry
  missing warning geometry after temporary failures.
- Preserve per-pane velocity processing and storm motion in workspaces and recovery.
  Undo workspace actions restores replaced forecast, outlook and time-link settings.
- Add a visible **Done** action for armed map tools, compact drawing and storm-track
  controls, and individual radar-appearance resets. Escape and Android Back dismiss
  active controls in order.
- Customize up to four playback shortcuts, retain product favorites and use the same
  choices in minimal and full controls. MRMS and SPC remain the default shortcuts.
- Share complete multi-pane live views or exact displayed times through web links.
  Keep credentials and private settings out of links; historical data still depends
  on source archive availability.
- Add saved-place briefings with matching loaded alerts, radar age and forecasts,
  plus direct links to the nearby radar and detailed forecast.
- Recover automatic U.S. radar loading between NOAA/S3 and Iowa State after repeated
  failures or stale scans, without rewinding the received live head. Explicit source
  selections and archive browsing retain their own behavior.
- Bring saved map areas and dated weather replay together under **Offline readiness**.
  Validate saved areas, recover corrupt map tiles and preserve the previous weather
  replay if a replacement download is interrupted.
- Open storm chasers' self-published YouTube links from map details and the dashboard.
  Optional API-backed broadcast checks report unknown when unchecked, failed or
  expired; a recent position alone does not imply a live stream.
- Improve cold offline startup and recovery from temporary server errors, and reduce
  repeated map geometry work and unnecessary weather-cache reads.

## Aurora Glass controls and radar refinements - 2026-10-31 (rolling release)

- Add Aurora Glass radar-opacity controls with percentage presets and a reset,
  accessible from both minimal and full playback controls. Preserve range-folded
  colors during smoothing when that option is enabled.
- Let Analysis show beam height in feet or meters, relative to the radar antenna or
  sea level. Reject probes outside measured radials, including partial-scan gaps.
- Add Iowa State's recent Level II volumes as an optional WSR-88D feed; older archive
  dates continue to use S3.
- Keep linked radar playback together by waiting for requested sweeps to be displayed,
  with a bounded wait for unavailable panes.

## MRMS playback shortcut - 2026-10-27 (rolling release)

- Add an MRMS reflectivity toggle immediately left of SPC in both minimal and full
  playback controls.

## Updated feature tour - 2026-10-26 (rolling release)

- Refresh the website and GitHub README with screenshots, GIFs and videos showing
  national-to-local radar, layouts, multiple tilts, MRMS and SPC.

## Signal rail menus and radar continuity - 2026-10-25 (rolling release)

- Introduce the Signal rail outlook menu with Severe, Fire, Rain, Winter and Climate
  sections. Add SPC to minimal playback controls and fix opening it after other panels.
- Introduce the Signal rail radar-site selector with Nearby, Favorites and Recent
  collections, search and network filters. Double-clicking a radar site centers it
  at the closest supported zoom.
- Clarify playback status, displayed-scan time and buffering; improve touch targets
  and access to active-pane, linked-map and linked-time controls.
- Add a Storm chasers dashboard with filtering and map selection, plus searchable
  alert categories and filtering around saved places.
- Refine wheel zoom, prepare radar/MRMS displays in background work and reuse cached
  smoothing. Keep the previous radar image visible while its replacement is prepared.

## Map zoom and loading - 2026-10-24 (rolling release)

- Add double-click map zoom. Keep cached map detail visible across zoom levels and
  prioritize missing detail over redundant background-tile downloads.

## Reliability and release safety - 2026-10-24

- Require successful CI for the exact main commit before website deployment or packaging.
- Verify Cloudflare preview deployments before updating the public app and website.
- Publish complete platform packages and checksums together, with immutable preview tags;
  preserve old releases and distinguish preview downloads from stable releases.
- Disable executable plugins imported through settings until explicitly enabled locally.
- Fix Android alert coordinates and navigation on phones using comma-decimal languages.
- Report incomplete alert checks instead of claiming all quiet, keeping received warnings
  and the last complete check time visible.
- Limit self-hosted server connections, request-header size, and read/write timeouts.
- Fix shared radar scans being mislabeled during a multi-pane station switch.
- Add Kotlin alert tests, native-activity menu/resume instrumentation tests, and a
  physical-device release checklist.
- Repair incomplete Android offline voice data on upgrade and return initialization errors
  instead of terminating the app; align speech libraries for 16 KB memory pages.

## Field Atlas map overlays - 2026-09-27 (rolling release)

- Match Flood Warning map outlines, labels and fills to the bulletin icon's green (`#00A05A`).

- Apply Field Atlas to interactive radar overlays: fine bright outlines with dark casings, low-opacity fills, dashed watches and discussions, dotted advisories, and double-edge emergency polygons.
- Add compact technical labels with corner ticks and overlap rejection. Retain source geometry, map filters, alert details, and warning-motion projections.
- Space outage crosshatching at 15 pixels and add outlined county labels. Use a distinct ring-and-crosshair rotation marker, including mesocyclone detections attached to storm cells.
- Give tropical cones dashed cyan outlines and solid center tracks; retain category-colored storm points and source wind/surge intensity colors. Replace pulsing warning edges with stable Field Atlas outlines.

## Embedded radar layout fix - 2026-09-27 (rolling release)

- Choose mobile radar controls by available width, not height. Wide, short website embeds retain the compact desktop menu and playback controls; narrow phone views keep the mobile layout.

## Settings Home & Three Tabs - 2026-09-27 (rolling release)

- Replace the settings sidebar with Settings Home: six task cards, focused pages, a home link, and a persistent Done button. Keep radar products, shortcuts, sync, advanced settings and help available.
- Organize Alerts settings into On the radar, Notify me, and Delivery. Keep map visibility separate from nearby dock thresholds, sound/push severity, and integrations; retain all existing controls.
- Keep drawer headers below both Quick Launch rows so Close remains accessible, including expanded desktop drawers.

## Quick Launch - 2026-09-27 (rolling release)

- Replace the desktop's stacked navigation with Quick Launch: four Radar, Layers, Alerts and Tools cards, compact search and settings, and focused menus with a return to the menu home. Keep advanced controls and workspaces available.
- Use the same compact launcher in single-radar and comparison views. Put panel count, linked maps/times, inspector and comparison presets under Options.
- Fix return from four-panel comparisons, including the four-tilt shortcut and legacy saved layouts. Back to radar always restores one map.

## Cobalt playback - 2026-09-26 (rolling release)

- Give the radar playback bar a solid cobalt surface, pale blue border, white timeline and white play/pause button for better visibility over the map. Keep the compact layout and matching priority dock width.
- Improve clock, data-age and playback-status contrast without changing radar or alert colors.

## Radar alert visibility - 2026-09-26 rolling release

- Keep active warnings, watches, advisories, and statements visible on radar regardless of priority dock distance or severity thresholds. Existing map layer/category switches and alert expiration still apply.
- Clarify that nearby alert thresholds control the dock, while storm-track rules control estimated projections.

## Context bar - 2026-09-26 (rolling release)

- Compact, content-sized Radar / Layers / Alerts / Tools navigation stays available while a menu is open. Search and Settings remain one click away; selecting the current section closes it.
- Focused layer and analysis menus reuse the existing action registry, with source health, favorites, glossary links, workspaces, map settings and sharing preserved. All controls opens the full catalog and advanced options.
- Priority dock and radar playback form a matching-width bottom-right stack, leaving the radar center clear. The existing play/pause, frame steps, scrubber, live/archive state and playback settings remain functional. Analyst and phone layouts keep their existing arrangements.

## Priority dock - 2026-09-26 (rolling release)

- The Clearview map now leads with one relevant advisory, watch, warning, or high-impact bulletin above the compact timeline. Open its official text, the full alert list in view, storm tracks, or display rules from the dock.
- Each alert category has its own nearby-distance limit. Warnings containing the reference point remain visible through display thresholds; expired bulletins are excluded. Use a saved home or, otherwise, the selected radar site as the reference.
- SCIT track projections have independent maximum-age, forecast-error, and horizon controls. Missing or stale projection inputs stay out of the projection without removing the underlying detection or official warning. Real forecast error replaces the design study's illustrative confidence percentage.
- Display preferences persist and are also available under Settings → Alerts → Priority dock & map display. Notification and sound rules remain separate.

## Clearview - 2026-09-26 (rolling release)

- Compact floating logo/search/settings toolbar and a separate Layers / Alerts / Settings dock leave more radar visible on desktop and wide browser layouts.
- A smaller live playback bar keeps frame stepping, the clock, source freshness, archive controls and cut playback.
- Graphite Silver is the default dark appearance. Midnight Blue, Deep Pine, Smoked Plum and Warm Ember are available under Settings → Appearance. Existing theme preferences and radar data colors are preserved.
- Advanced tools remain available from the Layers panel; the existing compact phone controls remain touch sized.

## Radar and Analyst navigation - 2026-09-23 (rolling release)

- A fixed **Radar | Analyst** switch keeps both ways of working reachable with
  the menu closed, Settings open, or a section scrolled. Radar restores the
  previous single-map view; Analyst resumes its last pane arrangement.
- The long mixed panel is now four short task sections: **Radar**, **Overlays**,
  **Alerts**, and **Tools**. Site, product, tilt, threshold and Custom locations
  stay together; SPC Day 1–3 and the risk legend stay together; alerts remain
  closed until opened.
- The Analyst toolbar holds presets, pane count, map/time links, active-pane
  label, and Inspector above the scrolling content. Mode switching retains
  products, overlays, thresholds (even disabled ones), and selected archive
  time during the session. Saved workspaces continue to persist across restarts.
- **Ctrl+S** focuses search, **Escape** closes search or the menu, and Settings
  opens from the fixed header in one click. The same task sections work as a
  fixed-header sheet on compact screens.

## Analyst Workstation - 2026-09-22 (rolling release)

The U.S. analyst workstation is live in the web app and rolling desktop and
Android builds.

### Shared data and live radar

- An optional Analyst Workstation adds docked product and inspector panels,
  linked four-pane task layouts, and direct settings access while retaining the
  map-first default. The menu control stays reachable above the panel, and
  saved workspaces restore new docks without breaking older files.
- SPC forecast-day controls show Days 1–3 in both the main panel and layer options.
- Ctrl+S opens search from any page, including Settings, without invoking the browser's Save Page dialog; Escape closes the menu.

- Radar, MRMS, satellite and model fields now share stable product IDs,
  provenance, native-value sampling, source health, time alignment and a
  persistent object cache. Linked panes show the actual valid time for each
  source and refuse incompatible comparisons instead of silently combining
  mismatched data.
- Live Level II radar updates progressively during a scan, retains explicitly
  aged prior azimuths where a block has not arrived, reports VCP/cut/latency
  details and falls back to complete archive volumes after a bounded failure.
- Debris-signature alerts now require a nearby low-level velocity couplet and
  avoid repeat notifications as partial scans update the same storm.
- The MRMS catalog expands to 82 metadata-driven products. GOES adds all 16
  native ABI channels, CONUS/mesoscale/full-disk sectors, declarative true
  color and GLM density on the common timeline.
- HRRR, RAP, RRFS, REFS, NAM, NBM, GFS, GEFS and ECMWF use shared model
  definitions and comparison rules. Ensemble work includes available-member
  probabilities, statistics, point plumes and postage stamps.

### Analysis and field work

- RTMA and URMA add temperature, dewpoint, pressure, wind, gust, visibility
  and one-hour precipitation. HookEcho objective analysis can blend nearby
  METAR, NDBC or personal-station observations into the surface boundary of a
  model sounding while keeping the original profile available.
- Surface tools add station residuals, theta-e, dewpoint gradients,
  temperature advection, near-surface moisture-flux convergence and labeled
  contours. Selected points and stations compare observed, RTMA, HRRR and GFS
  values on an exact-time history without filling missing hours.
- User-defined radar products run through a bounded typed expression engine.
  Radar analysis adds temporal reflectivity trails, native-value area
  statistics, moment scatterplots and time series, detector histories,
  beam-rise/blockage tools and multi-radar reflectivity fusion with contributor
  confidence.
- The 3D view supports six moments, transfer and clipping controls, CAPPI and
  vertical slices, isosurfaces and transmitted-tilt beam paths without
  rebuilding the source volume for camera-only changes.

### GIS, cases and output

- Import GeoJSON, KML/KMZ and zipped Shapefiles. Supported WGS84/NAD83
  projections are transformed to map coordinates; DBF fields can drive labels,
  colors and validity windows, and original properties survive GeoJSON export.
- Portable case manifests retain exact radar objects, annotations and
  bookmarks, with a reproducible Markdown report. Routes show alternatives,
  warning intersections, native-value exposure profiles and storm crossing
  timing.
- Scientific export now covers native-value CSV, WGS84 GeoTIFF, CF-labeled
  NetCDF-3 and GeoJSON for storm tracks, imported vectors, annotations, routes,
  alerts and displayed contours. Deterministic PNG, JPEG, WebP, GIF and MP4
  capture includes exact source-time provenance.
- A token-protected local API exposes alerts, radar/product discovery, frame
  provenance, point probes, cells, health, stills and loops. Diagnostics omit
  credentials, signed URLs and private locations.

### Reliability and access

- Browser IndexedDB and native disk caches share integrity checks, family
  quotas, pin-aware LRU eviction and preserved receipt times. Saved chase packs
  remain separate from automatic eviction.
- Existing settings and workspaces migrate by stable IDs while unknown future
  products are skipped safely. Windows, Linux, web and Android share the new
  field, timeline and export behavior; tablet layouts, keyboard navigation,
  touch targets and non-color status cues remain covered by release tests.

### GPS connects itself

- **Connect GPS at launch** (Chase tab; `gps_autoconnect` in settings.json)
  opens the gpsd stream every start on desktop, so a receiver on the dash no
  longer needs the connect button clicked every morning. Turning autoconnect
  on connects at once; Disconnect GPS turns it off again. Android and the
  web keep the click, since there it is a permission prompt.

### Warnings say where, and what to do

- Spoken warnings are on by default and now say something the tone cannot.
  The script leads with the hazard, then where the warning sits against a
  place you saved ("covering Home", "12 miles northeast of Home"), then the
  counties with the state spoken in full, the towns from the bulletin's own
  "Locations impacted include..." list, the motion, and the office's call to
  action. Previously a warning that covered a saved marker was announced as
  "Tornado warning for covers Home" and never named a county at all.
- The tone plays first and the voice follows it, one announcement at a time.
  Every cue used to open its own audio stream on its own thread, so the alert
  tone played over the opening words and a squall line warning four counties
  in one refresh produced four voices at once.
- An emergency now runs immediately after the sentence already being spoken,
  discarding queued ordinary warnings and chase updates. Warnings delivered
  together are spoken from highest to lowest escalation.
- Spoken warnings honour quiet hours the way the tone always has. Escalated
  warnings still go past it. The voice previously ignored quiet hours
  entirely.
- Speech follows the alert volume slider. Piper's output ignored it, so the
  voice was louder than the tone introducing it.
- Settings grows a "Speak a test warning" button that runs the whole chain on
  a made-up warning, and tells you when a configured Piper cannot run — on
  Arch the text-to-speech Piper is `piper-tts-bin` in the AUR, while
  `extra/piper` is a mouse-configuration tool that installs the same binary
  name.
- An audio device unplugged mid-playback no longer strands the thread waiting
  on it forever.

## 0.12.0-beta.2 - 2026-08-30

Third R18 checkpoint, and the biggest one: the app stops being a US radar
viewer. Germany, Europe and Canada get their own radars, composites and
warnings; the whole render and data path got measured and made faster; and the
site, the Lite viewer and the headless server all grew up. Still a prerelease —
0.12.0 waits on RRFS and the remaining store submissions.

### The world, not just the States

- German DWD radars decode natively, velocity and dual-pol moments included,
  and the DWD national composites are a basemap layer.
- The OPERA network via EUMETNET OpenRadarData puts European radars on the
  map, with a generic WMS bridge behind them for composite layers.
- Canada: ECCC GeoMet radar composites and ECCC public alerts.
- MeteoAlarm European warnings, ranked by their own severity scale rather than
  forced through the US one — Red now outranks Yellow, which it did not.
- GIBS Himawari and IMERG basemaps for the rest of the planet.
- Distances read in the units of the region on screen. A radar in Germany
  measures in kilometres without being asked.
- Site pages for the German and European networks, and a radar-data
  attribution surface that names whose data you are looking at.

### Faster

A measured pass end to end, not a guess:

- The decode path stops allocating per sweep, binned sweeps survive the
  playhead, and the wasm build lost weight (fonts fetched, rayon and gif
  degated).
- The renderer reuses radar GPU state, wind particle bind groups and a
  palette-only LUT; field textures get evicted; the tile cache weighs bytes
  instead of counting entries (it was 512 MB while claiming 134 MB).
- Overlay re-tessellation comes off the gesture, one janitor thread replaces
  several, and an idle window slows its own heartbeat.
- Every data feed asks before downloading (conditional requests), the proxy
  caches, and neither cache can grow forever.
- The Lite viewer fetches frames in parallel, decodes them as they arrive, and
  a refresh only fetches what it does not already have.

### Serve and headless

- Every network renders headlessly, with warnings and chrome in the output.
- `/national.png`, mp4 loops and velocity presets; the national mosaic moves.
- A busy renderer serves a stale image rather than queueing, and the image
  cache prunes itself.
- One command stands the image origin back up (`scripts/img-origin`).

### Analysis and data (R18 batch)

- Dealiasing solves the whole sweep at once — a maximum spanning tree over
  region-boundary votes — so a couplet folded twice comes back right.
- Derived products extrapolate down to the surface under a low beam, so VIL
  near the radar stops reading low.
- 2 m dewpoint joins the global layers and the model-diff readout.
- SPC watch boxes, tornado and severe thunderstorm, drawn under the warnings.
- Local cell tracking computed from reflectivity, with 15- and 30-minute
  extrapolation and a closest-approach ETA — for sites and networks with no
  Level 3 storm-cell table.
- Level 3 Digital Base Velocity (N0G) decodes.

### Integrations and quality of life

- MQTT gained a command topic (point the app at a site, a product, or mute it
  from an automation) and optional Home Assistant discovery, so HA creates the
  device itself.
- A lightning-strikes layer fed from your own broker, plus a standalone relay
  in `scripts/strikes-relay` that fills it. The app never connects to a strike
  network itself.
- A curated Piper voice picker instead of one hardcoded voice.
- `?palette=` on snapshot renders.
- Web retries actually back off now, and the quiet-hours queue is written as it
  changes rather than only on exit.

### The web build

- Alert-rule backtests run in the browser.
- Offline chase packs: save a loop into the browser and play it with no signal.
- Zoom controls, full screen, a warnings overlay and neighbouring-radar
  switching in the Lite viewer, whose app bundle is now content-hashed.

### The site

hookecho.io grew from a landing page into the product's front door: docs with
search, a blog with RSS, per-site and per-state radar pages, TDWR and
international pages, historic storm pages, a glossary, an honest comparison
section, a live roadmap, an embed generator, comments, and OG cards built at
build time. Live radar renders on the pages themselves.

### Fixes

- Archive-less sites (TDWR, DWD) no longer claim "(no volumes)" while showing a
  live volume.
- 1-degree sweeps filled every other azimuth bin.
- Crash reports are honest: a caught decode panic is not a crash.
- The live stream survives a network drop instead of restarting its backfill
  every minute.

## 0.12.0-beta.1 - 2026-08-26

Second R18 checkpoint. The phone gets the same chrome the desktop got in
alpha.1, onboarding stops asking questions, and the data lanes land. Still a
prerelease: a few lanes (RRFS, the remaining store submissions) come at 0.12.0.

### The phone

- The persistent bottom sheet and the five-slot toolbar are gone. The phone
  draws the same floating chrome the desktop does — search pill, control
  column, scrubber — with content in Material modal sheets instead of a
  drawer. Predictive back still works.
- Long-press the map to inspect what is under your finger, double-tap and drag
  to zoom with one hand, swipe sideways between panes.
- Haptics: ticks as the scrubber crosses a frame, a buzz when a warning lands
  on you, a bump when a sheet snaps.
- Tablets and landscape phones get a side rail and a docked drawer instead of
  sheets.
- Widgets show how far the nearest storm is. A battery-saver mode stretches
  the poll cadence and throttles repaints. On a chase, the next radar down the
  road is prefetched before you need it, and a chase can be replayed against
  the archive afterwards.

### Getting started

- The setup wizard is gone. First run finds you, picks the nearest radar and
  draws it — about ten seconds, no questions.
- Notification permission is asked for when you turn on something that
  notifies, or when a warning lands near you. Never at install.
- One help hub behind `?`: glossary, hotkeys, the tour and what's new, all
  searchable in one place. Labels across the app read in plain language, with
  the abbreviation kept in parentheses for anyone who wants it.
- Text products — area forecast discussions, tropical advisories — render in a
  real webview with real typography, on both desktop and Android.

### Weather

- GOES loops run over archive dates alongside the radar timeline, and the
  mid-level water vapor bands are selectable.
- MRMS rotation tracks (30/60/120 minutes) are field layers now, and hail
  swaths accumulate locally over a window you choose.
- Snow squalls and banding get their own emphasis in winter.
- An alert rule can trigger on a lightning jump — the rate of change of flash
  density inside a cell.
- NAM nest and NBM join the model list. Synoptic mesonets join the surface
  obs, with your own API key.
- Cells are ranked by a composite severity score, and tapping one opens the 3D
  volume already centered on it.
- Panes remember their own thresholds and field layers. Events can be saved as
  replay bundles — time range, site, camera — and replayed with archived
  radar, warnings, reports and outlooks in sync.

### The web build

- Installable as a PWA, with the app shell cached offline.
- Tiles, volumes and palettes persist between visits.
- File dialogs, GPS and notifications all work in the browser now.
- A share button writes a permalink that carries the site, camera and time.

### Elsewhere

- MQTT publishing, a Home Assistant camera loop endpoint and a live dashboard
  at the `--serve` index.
- An update chip appears when a newer release exists. No self-updating.
- Motion throughout, with `reduce_motion` and an automatic degrade on slow
  frames. Labels, roles and focus order on all of the new chrome.
- The application id is `io.hookecho.HookEcho`, and every screenshot in the
  README, the store listings and this repo was reshot on the new chrome.

## 0.12.0-alpha.1 - 2026-08-25

First R18 checkpoint: the desktop and web chrome, rebuilt. A prerelease — the
mobile chrome is still the old sheet-and-toolbar layout, and the data lanes
land later in the cycle.

- The docked sidebar and the docked timeline bar are gone. The map runs edge
  to edge, and everything that used to eat it now floats over it: a search
  pill top-left, a control column down the right edge beside the color scale,
  and a scrubber pill along the bottom with time ticks, play, a LIVE badge and
  the loop range.
- Tools you browse rather than watch — settings, the event library, alert
  rules — open as pages in one slide-over drawer with a back-stack, one page
  at a time, on every platform. Anything you click *on the map* answers in a
  card anchored next to the click instead of in a window wherever egui last
  left one.
- The window is borderless: its three buttons float with the rest of the
  chrome, the empty strip along the top edge drags it, double-clicking that
  strip maximizes, and any edge or corner resizes. `--decorated` hands the
  frame back to your window manager if it disagrees.
- Design tokens: one metrics module with a Comfortable default and a Compact
  density, the theme list curated to six, a free accent color, and Inter
  bundled on every platform including web.
- The 60-second tour now points at the chrome that exists; the keyboard cheat
  sheet and every hotkey work unchanged; workspaces round-trip and now also
  remember which panel and drawer page were open.
- Streamer (OBS) mode and `?embed=1` strip all of the new chrome, same as
  before.

## 0.11.0 - 2026-08-25

- Basemaps stopped being an afterthought: every pane now draws its own style
  instead of borrowing the active pane's, tiles are fetched at retina
  resolution and overzoomed from the deepest resident ancestor rather than
  going blank, the built-in vector cartography gained buildings, a full road
  ladder and POIs, and the 40-item dropdown became a categorized thumbnail
  grid on both desktop and Android. New sources: keyless hybrid satellite
  (Esri imagery under our own labels), the Esri gray/NatGeo/Oceans canvases,
  an "Auto" entry that follows the theme, and a custom XYZ template on
  desktop and Android.
- The live data path no longer re-merges the whole volume per chunk, which is
  what made a site switch stall and left seams across a partial sweep. Label
  placement, alert rows and the desktop frame loop were profiled and fixed in
  that order; the Android loop cache and site-switch fetches now run in
  parallel.
- Alerts identify a warning by its VTEC event key instead of its message id,
  so a continuation stops re-firing; an outbreak collapses into one rolling
  summary past a threshold; webhooks retry with backoff; Android gained exact
  alarms, a battery-exemption prompt, a watchdog and a delivery-health
  readout; and the spoken script leads with hazard, place and direction
  through an optional local neural voice.
- The rules engine can attach a snapshot, play a per-rule sound, combine
  conditions with one level of AND/OR, and backtest a rule against archived
  volumes.
- Radar accuracy: dealiasing scores region merges by boundary vote and
  anchors on the previous sweep, gate edges stay crisp under smoothing, and
  beam height uses each site's real tower height instead of a flat 20 m.
- Products the app could not show: specific differential phase (KDP, derived
  from the phase field already fetched), single-site composite reflectivity,
  a gate inspector that reads every moment at the gate under the cursor, MRMS
  precipitation rate, nowcast leads out to 120 minutes drawn faintly enough
  to read as a guess, an archive date picker, a wind row on the meteogram,
  trend sparklines in the cells table, NHC advisory and discussion text, TFRs
  and G-AIRMETs, and reflectivity tinted by precipitation type.
- German radar. DWD's open data is the only keyless international volume feed
  there is — seventeen sites, five-minute volumes, reflectivity only. The
  browser build does not offer it; a volume is 4.4 MB and the web build
  fetches through a shared cache.
- A share link can carry the reflectivity threshold (`thr:25`, or `thr:off`),
  which is what an embedded dashboard needs to open at its own threshold
  without changing anyone else's defaults.

## 0.10.0 - 2026-08-14

- The browser build can be embedded in another page's dashboard: `?embed` hides
  all chrome and holds the map at one frame a minute until it is touched, so a
  radar living in someone else's iframe stops costing them a CPU core.
- An embedded map hands its view (site, product, tilt, basemap, camera) to the
  page hosting it once a second, and takes one back through the share link's new
  `bm:<basemap>` and `srv` fields. Browsers partition an iframe's storage, so the
  host is the only place an embedded view can persist — this is what stops
  StormDesk's radar resetting on every launch.
- A lost graphics context or a panic after startup now says so instead of leaving
  the last frame on screen forever.
- `cargo run -p wxdata --example sites_json` dumps the radar site registry for
  embedders that want a site picker without the crate.

## 0.9.0 - 2026-08-11

- Three dual-pol signatures the app never computed: three-body scatter spikes
  (near-proof of large hail), ZDR columns (an updraft proxy that deepens before
  a storm intensifies), and the melting-layer bright band. Off by default, and
  none of them makes a sound — the only detection that alarms is still the one
  that means debris is in the air.
- Satellite lightning gains a density field: where the GLM flashes are thickest
  over the last 15 minutes, which is where a lightning jump shows up first.
- Colorblind-safe reflectivity and velocity palettes ship built in, alongside an
  OLED theme, a caption on share cards, a new-scan chime, and beam height on the
  Measure tool.
- Alerting learns restraint and reach: quiet hours with a severity floor,
  rotation near a place you watch, alerting on your own live position, and a
  radar snapshot attached to the push. Pushes held back by quiet hours now come
  back as one summary when the window ends, instead of vanishing.
- The GOES frame follows the radar's clock, so scrubbing back through an event
  takes the satellite with it.
- SPC Day 4-8 outlooks and TAFs on station tooltips.
- A chase breadcrumb log with GPX export, and desktop notifications.
- Android: a home-screen radar widget and a quick-settings tile.
- A small always-on-top mini-loop window on the desktop, and a Debian package
  next to the AppImage so the menu entry, icon and updater are the system's job.
- A crash the app can explain: a panic now leaves a report, and the next start
  offers it back with a Copy button. Nothing in it identifies you.
- Fuzzing the decoders that eat outside bytes found four real bugs — a panic on
  a half-written volume from the live head, two hangs on malformed GRIB2, and a
  parser that died on a mangled hurricane-hunter bulletin. All fixed, all now
  regression-tested, with the fuzz job running nightly.
- First run is four cards and an optional spotlight tour on the real interface,
  down from ten pages of wizard.
- Trackpad pinch zooms and horizontal scroll pans; `hookecho://` links reach an
  already-running instance and carry product and tilt; placefile icon sheets
  cache on disk; a temperature unit the station plots honor.
- Errors you can read, copy and actually see, and a sweep of the unwraps behind
  decoded and user-supplied data.

## 0.8.0 - 2026-08-09

- A model difference layer: GFS−ECMWF and HRRR−RAP, resampled onto a common grid
  and drawing nothing where the two models agree.
- Effective-layer severe parameters on the full pressure ladder, up to 100 hPa,
  so the depth-dependent ones exist on the days they describe.
- Soundings fetch the 150 and 100 hPa levels, so a parcel has an equilibrium
  level instead of running off the top of the profile.
- CI opens the built web bundle in a real headless browser — the check
  `cargo check --target wasm32` structurally cannot perform.
- Saved workspaces appear in the command palette without "Show all"; CSV export
  writes a file, not just the clipboard.
- Android: the dialog shim can reach the activity handle again.

## 0.7.0 - 2026-08-09

- GPU wind particles, advected in a fragment shader with the CPU mesh kept as a
  fallback (`HOOKECHO_CPU_WIND=1`).
- Packaging: Flatpak, Snap, Homebrew and winget manifests, AppStream metadata,
  a full icon theme, and an experimental macOS app bundle built in CI.
- Android imports files through the Storage Access Framework.
- Workspaces remember field layers, and three starter layouts ship with the app.
- `--snapshot` writes a radar PNG for desktop widgets; `/snapshot.png` takes
  size and zoom.
- A Storage tab that shows and clears every disk cache.
- Live chunk streaming in the browser, so a web tab updates sweep by sweep.
- Accessibility: the widget tree is published to screen readers, plus a
  high-contrast palette.
- True lunar phase (Meeus) instead of the mean synodic month.
- Soundings: effective-layer parameters on the clicked profile, and CSV export
  of the profile and its indices.

## 0.6.0 - 2026-08-09

- Saved workspaces: pane layouts stored and restored.
- Archived Level 2 volumes and zone geometry kept on disk across restarts.
- GFS and ECMWF global model fields.
- Forecast-hour soundings with a full parcel, lapse rates and effective-inflow
  parameters.
- User-drawn watch zones that fire when a warning polygon enters them.
- 3D: reflectivity threshold, axis slicing, and off-thread volume building.
- Chase pack street tiles beside raster imagery; wildfire feeds fully paged.
- Container image published to ghcr.io; `hookecho://` URL scheme registered.
- Performance: parallel site switches, faster live-stream start, fewer per-frame
  allocations.

## 0.5.0 - 2026-07-25

- Time-height wind profile (VWP) panel.
- WPC surface analysis fronts overlay.
- Rain-arrival ETA for saved locations and your chase position.
- Tap anywhere for the NWS point forecast.
- New warnings read aloud.
- Cross-sections slice velocity and correlation coefficient, not just
  reflectivity; compare-4-tilts pane preset.
- First-run tutorial rebuilt around the app as it is now.

## 0.4.0 - 2026-07-20

- Android port: the same codebase as a NativeActivity APK (arm64-v8a).
- Per-pane product picker for multi-pane layouts.

## 0.3.0 - 2026-07-19

- Hydrometeor classification, live and archived local storm reports, an AFD
  viewer, and hail sizing.

## 0.2.0 - 2026-07-19

- Warning intelligence, archived warnings, probabilistic outlooks, and
  CAPE/SRH environment overlays.
- Live-loop playback, selectable alert sounds, marker icons, more basemaps.

## 0.1.0 - 2026-07-18

- First release: Level 2 / Level 3 NEXRAD viewing on a `wgpu` + `egui` map,
  with archive replay and NWS alerts.
