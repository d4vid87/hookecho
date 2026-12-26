# HookEcho user guide

[Open live radar](https://app.hookecho.io/) · [Control reference](INTERFACE.md) · [All documentation](README.md)

**Radar** follows a single station. **National Overview** combines many stations in the MRMS mosaic. **Analysis** compares four measurements at the same point. On a phone, start with the [Cove controls](#phone-interfaces). On larger screens, switch views from the [customizable top bar](#customize-the-top-bar).

| Everyday radar | In the field | Deeper analysis |
| --- | --- | --- |
| [Find a place](#watch-a-storm-near-a-place) | [Follow a cell](#follow-a-cell-and-check-its-surroundings) | [Compare four products](#compare-four-radar-products) |
| [Check a warning](#read-warning-information) | [Draw and measure](#use-map-tools) | [Read a vertical profile](#check-how-a-storm-changes-with-height) |
| [Plan ahead](#plan-with-forecast-tools) | [Change the map](#change-the-map-and-radar-colors) | [Replay an event](#open-archived-radar) |

## Choose your workspace

[Open workspace setup](https://app.hookecho.io/?setup) or follow these steps the first time you open HookEcho on a device or browser profile.

1. **Layout.** Phones start with **Cove**. Larger screens start with **Sweep**. Choose the interface that puts your most-used tools within reach.
2. **Theme.** Start with **Signal** or choose another of the 10 themes. Themes style the controls. Change radar palettes and alert styles separately in **Map & colors**.
3. **Location.** Search for an address, city, ZIP code or radar ID, use GPS, or select a saved place or station. Live radar opens immediately. HookEcho remembers your choices.

### Phone interfaces

Tap the **HookEcho logo ▾** at the top left of the map. Pick a layout to switch immediately. HookEcho remembers the phone layout separately from your desktop choice. [See the five layouts together](../README.md#on-your-phone) or open a screenshot below.

On a larger screen, open [workspace setup](https://app.hookecho.io/?setup) and choose **Mobile** to preview the five phone layouts. Finish setup to use the selected phone controls on that screen. To bring back your saved desktop layout, tap the **HookEcho logo ▾ → Return to desktop**.

| Layout | Try it |
| --- | --- |
| [**Cove**](shots/showcase/phone-cove.webp) | Tap the product name to switch from rain intensity to velocity. Drag the timeline to scrub, or tap the clock to open the archive. |
| [**Arc**](shots/showcase/phone-arc.webp) | Tap **+** to open three shortcuts. Use the two arrows on the opposite edge to move the fan to your other hand. |
| [**Beacon**](shots/showcase/phone-beacon.webp) | Choose a saved place, check its alert card and use **Radius** to adjust the area you watch. |
| [**Reel**](shots/showcase/phone-reel.webp) | Tap a time or step through scans. On live radar, switch to **Forecast** to play model hours, then tap **Radar** to return. |
| [**Tandem**](shots/showcase/phone-tandem.webp) | Compare two linked products. Swap their positions with the arrows, or tap the grid icon for four panes. Rotate the phone for a side-by-side comparison. |

Open **More → Edit shortcuts** to change the three shortcuts for this layout. Choose an existing shortcut to swap positions. **Restore layout shortcuts** returns to that layout’s defaults. In a comparison you edit the Tandem shortcuts. Use **More → Set up workspace** to change the theme or starting location.

### Desktop interfaces

**Switch without repeating setup.** Choose **Layout** at the top of the map or press **I**. Choose a card to switch immediately. The **Previous** card and **Shift+I** take you back to the last interface you used in this session.

![The Switch interface gallery with seven radar views and Original](shots/showcase/interfaces.webp)

| Interface | When to use it | Try this |
| --- | --- | --- |
| **Sweep** | Follow rain across town | Tap an empty spot to pin a reading. Drag the timeline to compare recent scans there. |
| **Almanac** | Check conditions at the surface | Select a nearby station and tap a measurement to feature it. Compare the **METAR** report time with the radar clock. |
| **Pulse** | Find when the strongest echo passed a point | Drag across **Echo history** to see the scan behind a peak at the pin or map center. |
| **Dispatch** | Follow an evolving warning | Pick an alert in view, follow its timeline and open the official bulletin. During replay, check the historical warning for that scan where available. |
| **Lookout** | Check on home and work | Select a saved place. See whether a warning covers its pin or only overlaps its radius. |
| **Prism** | Match a feature across products | Start with four linked maps. Choose **Wipe** and drag the divider across the storm to compare two products in place. |
| **Ascent** | Compare radar readings by height | With **Level II**, select a tilt at the pin or map center. Larger screens also show a 75 km south-to-north section. |
| **Original** | Return to the Harbor layout | Switch products from the legend beside the timeline. |

Try pinning a location in **Sweep**, switching to **Pulse** for its history, then opening **Ascent** to inspect the same point at several elevations. To give the storm more room, use **Expand map** on a layout with a panel. **Show panel** brings it back.

In the seven newer interfaces, tap the legend beside **Play** in local **Radar** to switch products. On desktop, use **Layout** to change interfaces and **Locate me** to center the map. **Replay** opens the storm archive. Its subtitle changes from **Past storms** to the selected UTC date during replay. Select **Live** to follow incoming station scans. Check the scan age for freshness.

Open **Settings → Layout & theme** for all **27 layouts**, including the 20 originals below. Choose **Keep current location** on the last step to stay in the same area.

| Original layouts | What changes |
| --- | --- |
| Harbor, Horizon, Beacon | Try the floating dock, edge controls or plain-language playback shelf. |
| Tandem, Crosscheck, Vector | Compare two products, all four products or four with a scan ledger. |
| Meridian, Briefing, Watchtower | Keep tools, local bulletins or saved places in a side column on wide displays. |
| Atlas, Stratus | Pair local radar with a national mosaic or infrared imagery. Check each source time. |
| Summit, Section | Start in 3D or a vertical slice on supported live web stations. Other builds offer tilt and a beam profile. |
| Pocket, Relay, Fieldbook | Reach products from below, use both edges in landscape or view surface observations. |
| Reel, Magnet | Scrub through recent scans or reposition the floating instruments. |
| Outlook, Gallery | Launch point guidance or show a larger clock above paired maps. |

### Customize the top bar

On larger screens, the Studio bar keeps **Radar**, **National Analysis**, **Dual Pane** and **Quad Pane** above a row of large shortcut icons. The highlighted frame marks the active view. The icons illustrate the views. Check the timestamp on the map for the scan you’re viewing. The default order is **Layers**, **MRMS**, **SPC**, **Places**, **Map and Colors**, **Forecast**, **Settings**, **Map Tools** and **Field Mode**. In narrower windows, **More** lists overflow shortcuts in your chosen order, followed by unpinned tools.

1. Choose **Customize top bar** during layout or theme selection. On the map, choose **Customize** or press **T**.
2. Use **+** and **−** to pin up to nine shortcuts, including **Field Mode**. In **Dual Pane** and **Quad Pane**, **MRMS** toggles MRMS on the active pane and **SPC** toggles the SPC outlook across the maps. National has its own mosaic controls.
3. Use the arrows to change the order. Choose **Done** to keep it or **Cancel** to discard changes. **Reset → Done** restores the original nine pins. During setup, finish the location step to save your choices.

You can remove every pin and still reach the tools from the menu. The playback timeline and 3D Dock stay separate. On phones, use [More → Edit shortcuts](#phone-interfaces).

[![Moore, Oklahoma, radar replay with a historical warning boundary](shots/showcase/radar.webp)](https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z)

*Select the image to open the archived KTLX scan. [Replay the screenshots](shots/showcase/README.md) explains the other examples.*

## Watch a storm near a place

1. In Cove, tap **More → Places**. In Sweep, tap **Places**. In **Original**, **Controls → Find a location** opens the same panel. Search for a business, U.S. town, ZIP code, or street address. Include a city and state or ZIP code with a business name or street address. Check the full match before selecting it.
2. Choose **Reflectivity** for rain intensity or **Radial velocity** for motion toward or away from the radar. A mint sweep marks the active station. Tap a nearby mast or the station code beside the scan time to switch stations.
3. Check the upper-left card for the station, time and age of the scan on screen. On NEXRAD, **Level II** or **Level III** identifies its source. During replay the date replaces the age. If you see **Loading** followed by a station code, the previous station’s scan may still be on screen.
4. Tap a saved place to center the map. Reopen **Places** to see its warning coverage. Active warnings also appear on the map. Live local radar selects the nearest available NEXRAD site. During replay, the map moves while the station and scan time stay the same.

Street addresses are approximate. If you see **Did you mean?**, check the spelling and select the suggestion to view it before saving. Verify the marker on the map before checking warning coverage.

On larger screens, tap the station clock to choose a replay date. Use the arrows to step through scans, the center button to play or pause and the circular arrow to restart the loop. The station panel and the timeline share one playhead. In compact windows, use the timeline for playback.

The station clock describes the scan on screen. **Loop 3 of 6** means the third of six scans is showing. **Buffering** means the next frame is pending. **Delayed** means radar updates need attention. Check the separate MRMS time when the mosaic is on. Warning updates have their own status.

On live or archived **Reflectivity**, look for the **dBZ** scale at the lower left of the station panel. In compact Sweep, look below the clock for **Display filter**. In Cove, tap the station. The white line marks the minimum signal strength. Stripes show what the filter hides. For example, at 16 dBZ the filter hides a 12 dBZ return and keeps a 20 dBZ return. Tap the scale to lower the cutoff or turn it off. Use the product legend to match colors to the radar image.

For wider coverage beyond the selected radar station, turn on **MRMS**. A blank radar image cannot establish that the area is safe.

On desktop, hold **Shift** and drag from one corner of an area to the opposite corner. Release to fit the box in the map, or press **Escape** to cancel. The default map pans and zooms within the North American region.

Tap **Play** (the triangle) beside the timeline to start the loop. While scans are looping, the button changes to **Pause** (two bars).

By default, live radar loops up to six frames at 10 frames per second, with a two-second hold on the newest scan.

Open **More → Controls** in Cove or **Settings** in Sweep. Tap **−** or **+** beside **Loop length** to choose how many recent scans to replay. Adjust **Speed** in frames per second. You can also tap either number and type a value. The available scans and device memory can limit the loop.

Under **Settings → Playback**, you can switch to a 15, 30 or 60 minute window or change the pause on the newest scan.

## Save and edit places

1. Open **Places** and choose **Use my location** or **Save** beside a search result. To save a point on the map, center it first, then choose **Places → Pin map center**.
2. Choose **Home**, **Work**, **Custom**, **Car**, or **Favorite**. Keep the 20-mile watch radius, choose another preset or enter a distance, then tap **Save place**.
3. To update a saved place, tap its **Edit** pencil. Open **Advanced** for coordinates and the video URL. Tap **Save changes** when you're done.

Tap a radius preset on any saved place’s card to change just that location. The default **Tile** style draws a matching ring around each marker with a radius above zero. Open **Places → Map style** to switch to **Halo**, **Pin**, **Minimal**, or **Classic**.

## Search and arrange layers

Open **Layers → Browse** or type into the search box. Try “hail”, “river”, “lightning”, “fire”, “satellite”, “Canada” or a product code. Star a result to keep it in **Favorites**. Use the up arrow to move a favorite earlier in the list.

**Active** shows what is selected. For supported grids, check the valid time, adjust opacity and choose **Bring forward** to raise a grid within its group above or below radar. **Reset grid order** leaves favorites alone. Some products need a particular radar, zoom level, provider or time. Check the source timestamp before comparing observations with a forecast.

Canada rain and snow use ECCC composites. Choose the selected composite again to return to your radar. NEXRAD cell tracking requires a local station.

## Follow a cell and check its surroundings

In **Radar**, choose a station near the storm and open **Layers → Storm tracks**. Select a cell to check its direction and speed, peak reflectivity in dBZ, estimated hail size, echo top and vertically integrated liquid (VIL). **Follow cell** keeps it centered as new scans arrive.

Use **In view** to see detected cells inside the current map. Cells in loaded tornado or severe thunderstorm warning polygons come first, followed by proximity to the pin or map center. **Peak dBZ** lists the whole station. **My places** ranks tracks by their first estimated entry into a saved radius. A location can be inside the projected path while outside an official warning. Check **Warnings** even when no cell is listed.

Select **Compare four products** to inspect the same area across linked panes.

Open **Estimated arrivals** on a fresh track to check the time windows for saved places, towns and nearby highway crossings. Tap a stop to see where it falls. These estimates assume continued motion. Compare them with the [official bulletin](#read-warning-information).

| In Layers | What to try |
| --- | --- |
| **Surface obs** | Choose **Station plots** to compare wind barbs across a boundary. Tap a station for temperature, dew point, pressure, wind, report time and the original METAR. |
| **Satellite** | Blend GOES **Visible** imagery in daylight, **Infrared** for cloud-top temperatures or **Water vapor** for mid-level moisture. Adjust opacity or choose **Satellite only** to isolate the clouds. |
| **Rotation signatures** | Use Level II scans. Select a letter to compare rotational velocity, sampling time and beam height. |
| **Cameras** | Open a road or weather camera, chaser report or video link saved in Places. Check when the image was captured. |
| **Models** | [Compare model forecasts](#compare-model-forecasts) of radar echoes, precipitation and temperature. |
| **Tropical** | Select an active storm and choose **Show on map**. The cone shows uncertainty in the center’s path. Check the separate wind and surge layers for coverage. |

Check the time on each layer. The three map views remember their own layer choices. In Analysis, select a pane before opening Layers.

## Compare model forecasts

On live radar, tap **Models** in Cove or **Layers → Models** in Sweep. The first time you open it, you’ll see **HRRR reflectivity** six hours into the model run. Pick the question you want to answer.

- **Where could storms form?** Choose **Reflectivity** and step through the forecast hours. The colors show simulated composite radar echoes in dBZ. HRRR and RRFS show regional detail. GFS looks farther ahead.
- **How much precipitation could fall?** Choose **Precipitation** on any of the six models. Check the time window next to the reading. For example, at +6 h HRRR shows the hour from +5 to +6, while GFS shows all six hours since the run began. The total includes frozen precipitation as its equivalent depth of water.
- **How warm could it get?** Choose **Temperature** for air temperature 2 meters above ground.

**Run** tells you when the model started. **Valid** tells you when the map applies. For example, a 6 AM run at +6 h describes noon. When switching models, compare the valid times and accumulation windows. The slider snaps to the closest supported hour. Switching from reflectivity to ECMWF, GEFS mean or EPS mean selects precipitation automatically. The ensemble means average multiple forecasts, which can smooth out local peaks. [Check coverage and download sizes](DATA.md#models-and-forecasts).

Set a forecast hour and tap **Play loop**. The map advances through up to six steps from the same run and repeats them from memory. Near the end of a run, the loop includes earlier steps. EPS mean uses three steps to limit downloads. The displayed hour and readings stay on the last available map while the next one loads. **Partial** means a forecast hour was unavailable. The loop ends at the gap. If the very next hour is missing, the loop uses earlier hours up to your selection.

Tap **Pause** to hold the current forecast. Moving the slider, stepping with the arrows or changing models or products stops the loop. Close the panel for a larger view. Use the button on the floating scale to play or pause, or tap the scale to reopen the panel.

If you pan outside the forecast area or set opacity to zero, playback waits and stops requesting new frames. It resumes on the same run when the forecast is visible again. Tap **Pause** to keep it stopped.

Move the map or pin a point to read the forecast. **Overlay observed radar** lets you compare recent scans with the forecast. The radar player controls observations independently. **Hide layer** restores the underlying view.

Warnings stay live. Models pause during archive playback and National Overview’s forecast steps. On larger screens, Radar, National Overview and Analysis remember their choices separately. On phones, Compare keeps the local Radar layers. The forecast follows the active pane.

## Use Map tools

Open **More → Map tools** in Cove or **Map tools** in Sweep. Select the active tool again to return to panning.

- Use **Pen**, **Circle** or **Arrow** to mark a feature. Choose **Fade 15s** for temporary drawings.
- Choose **Measure** and tap two points to see the distance and direction between them.
- Choose **Track**, select 30, 60 or 90 minutes, then tap the storm’s current center and where you expect it to be at that time. The track shows your estimate.
- Choose **Identify** and tap the map for coordinates and nearby features.

## Field mode

**Compass** opens over the active radar pane. In Sweep, choose **Settings → Field mode**. In Cove, choose **More → Controls → Field mode**. On desktop, **Field Mode** is pinned by default. If you removed it, choose **Customize → + Field Mode → Done**. Click the shortcut again to close Compass.

- **Target** starts at the map center. The cyan ring marks the watch radius. The gold diamond marks the target. Use **Set pin** and tap the map to move the reference, or choose **GPS** or a saved place. **Pick target** measures any point, even without GPS. The dial shows the initial bearing from the reference relative to true north. GPS readings expire after two minutes. If a fix is unavailable, use **Set pin** or select a place. **Disconnect GPS** stops tracking.
- When scan-matched storm cells above 50 dBZ are available, Compass starts with the nearest. Choose a gold marker or **Next cell** to select another. Otherwise the radar site is a distance reference. For supported motion, compare the observed center with estimates 5, 10 or 15 minutes after the cell scan. These assume constant motion and cannot predict the arrival of rain or hazards.
- **Watch** checks loaded alert polygons against the reference and radius. Select a match for the bulletin. Check feed status and official warnings. Missing polygons or incomplete coverage can leave hazards off the list.
- **Route** lets a passenger or parked observer add stops on the map and check the first crossing of a loaded warning. Straight segments are measured locally. **Calculate road route** sends stops to your chosen OSRM server. The road estimate uses average speed and cannot establish that a trip is safe.
- **Log** records observations at the reference with the current UTC time, including during replay. Export notes as GeoJSON and recorded GPS tracks as GPX before closing the app. Disconnect GPS to stop recording.
- **Offline** caches supported maps and verifies saved tiles. On the web, pause on the scan you want and save up to six completed scans ending at that point. A successful save replaces the snapshot for that station and UTC date. Reopen it here without a connection. Live alerts require a connection.

## Studio and sharing

Open **Settings** in Sweep or **More → Controls** in Cove, then choose **Studio**. Save a PNG or export a radar loop as a GIF or video. Video support depends on the installed encoder or browser. Wide and vertical loop formats fit the whole map. Match the window to the intended output to minimize padding. Turn on the station and time footer to include a channel credit.

**Follow live** opens the latest available data. Choose **Exact time** for a replay. Copy a link, embed code or scene JSON, or save an HTML page to host yourself. The page loads the viewer from app.hookecho.io and requires a connection. Links include the map center. Review visible pins and labels before sharing images. Desktop users can explicitly send a snapshot to an ntfy.sh topic.

### Desktop broadcast

1. Expand **OBS program and rundown**. Copy the local browser source URL into OBS and add a preview. Stage it and wait for it to become ready before taking it live. An unavailable source leaves the previous scene on air.
2. Open **Schedule & local remote** to start after a delay. Keep HookEcho and the browser source running. A start missed by a minute or more requires a manual restart. The private remote link works on this computer. Disconnect it or issue a new link to revoke access.
3. Enable the NWS card to request the live scene’s center forecast. It refreshes every 15 minutes while on air. Saved HRRR briefings retain their original run time. Exact replays exclude the live card.
4. Optionally hold the show for a fresh NWS warning overlapping a saved place or radius. The banner uses public bulletin details. It clears when coverage expires or becomes unavailable. Keep a separate official alert source available.

## Explore a live storm volume

Want to see whether a bright patch on the map continues higher up? The [full web app](https://app.hookecho.io/) combines reflectivity measurements from several antenna angles in the latest completed Level II scan.

1. In **Radar**, choose a nearby NEXRAD station and **Reflectivity** (Rain). Go live, center the storm on the flat map and tap the cube in Cove or **3D** in Sweep. The volume covers 80 × 80 km around the map center.
2. The view centers on the strongest return. Drag to orbit and pinch or scroll to zoom. Tap an echo to inspect it. **Peak** returns to the strongest echo and **Fit** shows the full scan. **Top** looks straight down.
3. Choose **Slice** to cut through the selection from west to east. Move **North–south position** to see how the pattern changes on either side. Raise **Minimum return** to isolate stronger echoes.
4. Open **Profile** and select a bar in **Vertical profile** to compare reflectivity, estimated beam height above the radar and the time of the measurement. Open **Source ray** for the antenna angle, range and estimated beam depth.

Choose **Draw slice** and drag a line or tap two points at least 1 km apart in the top view. Read the section from A to B. Missing samples remain blank. **Outer shell** adds translucent echoes up to 15 dBZ below the core threshold in 3D. Select **Loop scans** once two completed scans have arrived. **Back to live** returns to the newest scan. The viewer keeps up to four volumes in memory and resets the sequence when the radar or target changes or a gap exceeds 30 minutes.

![Live KBUF volume with the strongest return selected and the measurement time beside its profile](shots/showcase/volume-live.webp)

*Live viewer capture · Buffalo, New York, December 21, 2026 at 00:15–00:21 UTC. With height at 1×, the strongest of these echoes sits low in the volume. Its 60.5 dBZ reading came from a beam centered an estimated 0.21 km above KBUF.*

![Moore storm in the archive viewer, with the strongest measured return marked Inside the 3D volume](shots/showcase/3d.webp)

*[Archive example](VOLUME_VALIDATION.md#interactive-archive-preview) · Moore, Oklahoma, May 20, 2013. The strongest return (69.5 dBZ) sits inside the storm. The display stretches height 3×, but the selected beam height still reads 0.44 km above the radar.*

Each 500 m grid cell keeps its strongest measured return. Gaps can reflect missing coverage. The highest colored cell cannot tell you where the cloud ends. Check the ray times because a storm can move during the scan. [How the volume is built](DATA.md#live-storm-volumes)

**Map** returns to the tilted map. Pan to another area and tap **Volume** in the lower-left dock to load the latest scan there. If you are replaying an event, comparing linked maps or viewing another product, **3D** opens the tilted map instead. For an archived Level II scan or a native app, use [Storm profile](#check-how-a-storm-changes-with-height) to compare heights at one point.

## Switch between 2D and the tilted map

In **Sweep**, choose **3D** on the web or **Tilt** in the native app for a 45° map. If the live volume opens, tap **Map** to return to the dock. Tap the angle (**45°** initially) to adjust **Map tilt** and **Bearing**. Tap the compass to face north while keeping your tilt. Close the panel with **×** or press **Esc** to return to the dock. You can also right-drag the map to tilt or turn, or twist two fingers to turn on a touchscreen. **2D** returns to a flat, north-up map.

For a station's **Rain** sweep, peaks start at **Flat**. Tap the angle and choose **Normal** or **High** to raise them. Switching to **2D** and back keeps your choice. **Reset** restores the 45° tilt, north-up bearing and Flat peaks on Rain.

Taller peaks mean stronger radar returns in the selected sweep. They do not measure storm altitude. Other products such as Velocity stay flat on the tilted map.

### Check how a storm changes with height

Choose **Profile** in the dock on a tilted **Rain** map at a NEXRAD station. If prompted, switch **Source** to **Level II**. Pan the map until the crosshair sits over the spot you want to sample. The peaks flatten while you inspect the point and return when you close the profile.

The profile reads the tilts available in the displayed scan. Each row pairs the measured reflectivity in dBZ with the estimated height of the beam above the radar site. Different tilts may have been collected minutes apart. The strongest reading applies only to the sampled heights. Weak returns can appear here even when filtered out on the map. **Gap** means the beam did not sample that point, **Below** means the return was below the radar threshold, and **Folded** means the range was ambiguous.

## Change the map and radar colors

Tap **More → Map & colors** in Cove or **Map & colors** in Sweep.

1. Choose **Map** for the background, **Site** for the station marker, or **Alerts** for alert polygons. The other tabs control **Rain**, **Velocity**, **CC** (correlation coefficient), and **ZDR** (differential reflectivity).
2. Tap a map thumbnail or color strip. A checkmark shows the saved choice. You can try several before tapping **Done**.
3. To reset one product, choose the first color strip in its tab. The defaults are **Ben's BR** for Rain, **SamBV** for Velocity, **Russian CC** for CC, and **WDT CU ZDR** for ZDR.

The previous colors remain available as **Classic GRLevelX**, **ALPHA-Velo**, **NWS St. Louis CC**, and **Classic ZDR**.

Under **Map & colors → Rain**, adjust **Gate filter** to hide returns below the selected value. Station Rain starts at 16 dBZ. Choose **Off** to remove the cutoff. MRMS has a separate setting that starts off.

Open **Map & colors → Rain → Display range** to see how far the sweep extends. **Full available** shows the available station range. **Up to 230 km** clips the map without changing the scan. Actual coverage varies by product and elevation.

Under **Map & colors → CC** or **ZDR**, **Filter by reflectivity** applies to both products. **Off** keeps the original data visible. **Valid REF** requires a measured reflectivity value. **Match Rain** also applies the station gate filter when enabled. **Custom** sets an independent minimum. Filtering can hide real echoes. **Raw · No matching REF** means that the selected scan lacks a matching reflectivity sweep and the filter could not be applied.

Tap the product legend to change the measurement. In **Analysis**, use the pane title. The color scale updates with your selection.

### Adjust alert polygons

Open **Map & colors → Alerts**. The default style for warnings, watches and advisories is **Veil** with **Fill opacity** set to 100%. Tap any of the eleven previews to change the style across all panes.

Use **Fade-out zoom** to choose where the shading disappears, from 4.00 to 16.00. The fade begins one zoom level earlier. By default, it starts at 6.35 and clears at 7.35. Move the slider right to keep shading as you zoom in closer, or left to clear it sooner.

You can also zoom to the detail you want, then tap **Use map** to set the cutoff there.

Outlines and any labels stay visible. Tap inside an outline to read the alert, or open **Warnings**. Zoom out to bring back your saved shading.

On desktop, **Warnings** counts each live warning once, even if it covers both the map and a saved place. **None listed** means the current feed lists no warnings in those areas. A dash means a live count is unavailable. During replay, **Archive** opens the alerts for the selected scan.

While **Warnings** shows **Loading…**, alerts can appear before their county boundaries finish loading. **Partial feed** means coverage is incomplete for the map or a saved place. **Backup feed** means HookEcho is using NOAA map data. **Delayed** means the last update failed or is overdue. HookEcho retries automatically.

If you zoom in on an alert beyond your current station’s range, live Radar can suggest a closer station for the center of the map. Tap **Try** to switch stations without moving the map.

Use **Fill opacity** to adjust the shading. Set it to 0% to keep the fill transparent at every zoom. Your notification settings stay the same.

**Broadcast** shows local end times when available. To clear a crowded map, try **Corners** for compact symbols, **Index** for a numbered list, or **Halo** for glowing boundaries without labels. **Clock** shows time remaining at the displayed time. **Spotlight** dims the map outside visible warnings. Choose **Keyline**, **Inlay**, **Thread** or **Chalk** to change the borders and shading.

Your choices are saved on this device. **Reset** restores **Veil**, 100% fill opacity and a fade-out zoom of 7.35 without changing your radar palette or basemap.

### Pick a map by landmark

The first six choices in **Map** use the same vector tiles. Switching among them keeps the radar scan, colors and zoom in place.

| Map | What stands out |
| --- | --- |
| **Obsidian** (default) | Pale blue interstate lines and repeating route shields on charcoal. Zoom in for county lines, connecting roads and neighborhood streets. |
| **Highway Spine** | Interstates and route shields on a dark blue background |
| **Nocturne** | Larger city and town names with dots marking their locations |
| **Copper** | Warm highway lines and major connecting roads |
| **Tidal** | Rivers, lakes and coasts in blue-green |
| **Frost** | Dark labels and white roads on a pale daytime map |

Zoom in for local streets. Scroll down in **Map** for satellite imagery, topography, and the other backgrounds.

## Read warning information

Current warning polygons stay steady while live radar loops. Tap **Warnings**, select a warning polygon, or tap the banner for your selected place. The local banner tells you whether the place is inside the warning and shows the reported motion when available. A nearby tornado warning may show a quieter banner when the polygon is within 25 miles and the reported motion is toward the place.

**Warning details** shows the storm motion, speed, and local expiration. If a tornado warning and a severe thunderstorm warning both cover the location, the tornado warning appears first. With no motion in the bulletin, the status reads **Storm motion not reported** and the arrow is hidden. **Official bulletin** opens the complete text in the same panel. **Show on map** fits the affected area when geometry is available, and **Read aloud** speaks supported bulletins.

For a **Special Weather Statement**, look above the affected areas for the weather topic. Search **Warnings → All** for a word such as “snow” to find relevant statements. When the office supplies no subject, HookEcho uses the hazard or opening sentence if available.

**Pin inside** means the polygon covers the saved point. **Radius overlap, pin outside** means the warning reaches the circle only. Check the update age and any coverage caveat before relying on this list. In the open live viewer, a new warning overlapping any saved radius can play the eight-second EAS attention tone once. Set a place’s radius to zero for point-only coverage. Watches and advisories stay silent. Use **Controls → Settings → Warning preferences → Mute warning tone** to turn off the sound. [Notification options](https://hookecho.io/docs/alerts-and-notifications/) vary by device.

For a tornado or severe thunderstorm warning with recent motion data, a ring marks the reported storm position. The dashed line shows where the storm could move if its speed and direction hold. **+15**, **+30** and **+45** count minutes from the report. The line stops at the warning’s expiration if that comes first.

Open **Controls → Settings → Warning preferences** to shorten the default 45-minute projection or switch storm tracks off. The warning outlines stay visible.

### Leave radar on a second screen

Choose **Controls → Monitor mode** in live Radar or National Overview. The card cycles through alerts in view every ten seconds. Tap a title for details, use **Follow** to center each alert, or pan to stop following. **Exit** restores the map controls.

## Choose a radar source or elevation

On live NEXRAD radar, tap the station in Cove and choose **Source & tilt**. In Sweep, tap the **Source** and **Tilt** row in the station card. Under **Source**, **Auto** starts with Level III and loads Level II as you zoom in. Select **Level II** or **Level III** to keep one source selected as you zoom. The status reports the source of the displayed image while a different source loads.

Under **Tilt**, tap an angle in the grid. The choices depend on the Level II product and scan. Level III in the local view supplies the base elevation. Archived radar uses the recorded Level II volume, with the published products for that scan.

## See the country or check an outlook

Tap **More → National** in Cove or **National Analysis** on the top bar in Sweep to see the MRMS mosaic, active tornado and severe thunderstorm warnings, and surface features including highs, lows, fronts, and troughs. Tap a warning to frame it on local radar or tap a radar site to open that station. On local radar, tap **More → MRMS** in Cove or **MRMS** in Sweep to show the national mosaic there.

When you enter **National Overview** from Radar or Analysis, **Live radar** opens with **Jet stream** and **Fronts & pressure** on. Open **Weather legend** to identify each front, trough and pressure center. Arrows follow the GFS wind analysis at 250 hPa. The display starts at 70 knots, with brighter lines for faster winds. Each layer shows its own analysis time. Switch either layer off to simplify the map. HRRR hides both layers and returning to Live radar restores your choices.

![National radar mosaic with surface features and upper winds](shots/showcase/national.webp)

*Check each layer’s time before comparing the radar mosaic, surface analysis and wind field. [Capture details](shots/showcase/README.md)*

In National Overview, switch from **Live radar** to **HRRR forecast** for simulated radar from the High-Resolution Rapid Refresh model. Choose **+3h**, **+6h**, **+9h**, **+12h**, or **+18h**. The hours count from the displayed model run. For example, **+3h** from a 9 AM run is valid at noon. Check **Valid** for the forecast date, time, and time zone.

Tap **Play loop** to cycle through the available hours from one model run. Tap **Pause** to hold the current frame or select an hour to stop there. Warnings stay live. Switch back to **Live radar** to compare the latest observation without moving the map.

Tap **SPC** to turn on the current SPC convective outlook. The day menu appears beside it. Choose **Day 1**, **Day 2**, or **Day 3**. The active day has a checkmark. Tap **SPC** to turn the overlay off. Turning it back on restores the last selected day in the session. Some outlooks contain an official message and no polygons.

## Plan with Forecast tools

Tap **More → Forecast tools** in Cove or **Forecast** on the top bar in Sweep. Choose the map center, a saved place or an Analysis pin and check the coordinates. The latest guidance runs independently of radar playback. A briefing labeled **Replay** uses the selected historical time.

- **When can I head out?** Open **Local forecast → Hourly** to compare rain chances, wind and gusts. In **Plan**, set a duration and weather limits to find consecutive hours that meet them.
- **What else could affect this location?** Check **Hazard outlooks** for flood, winter, fire and tropical guidance. In **Flood**, confirm the gauge is on the river you need.
- **Is the storm changing?** Choose **Storm trends**, check the selected storm’s distance and tap **Center map**. The next-hour odds follow that storm. They cannot tell you whether it will reach a particular address.
- **How consistent is the guidance?** Open **Forecast briefing** to compare SPC outlooks or HRRR runs. Choose **Ensembles & AI** to examine the spread of model forecasts.
- **What is the environment around the storm?** Choose **Storm environment** for linked dew point, storm energy, helicity and infrared maps. Compare valid times, then **Restore radar panes**. **Atmospheric profile** opens a point sounding for the selected location.

See the [forecast tools guide](https://hookecho.io/docs/forecast-tools/) for worked examples.

## Compare four radar products

In Cove, tap **Compare → Four panes**. In Sweep, tap **Quad Pane** at the top. Reflectivity, radial velocity, correlation coefficient and differential reflectivity open at the same location with linked scan times. Pan or zoom any pane to move all four maps. Tap a pane’s title to read short descriptions and choose another product. Tap the corner brackets to enlarge that pane, then tap them again to restore the grid.

![Rain intensity, radial velocity, particle similarity and drop shape over Moore](shots/showcase/analysis.webp)

*Compare the pane clocks. The radar can sample velocity and reflectivity seconds apart, even in a linked view.*

For a closer comparison, choose **Prism → Wipe**. Set one side to reflectivity and the other to velocity. Drag the divider back and forth across a narrow band of rain to check how the wind pattern lines up with the echoes. Choose **Dual Pane** to keep both maps in view or **Quad Pane** to bring back all four.

Hover over a point to preview readings across the panes. Hold **Alt** while hovering for details from the original scan. Tap an empty spot on the map to pin that location. To sample inside a warning, choose **Pin readings** in the top bar (**Pin** on small screens), then tap the location. Use **Play**, **Previous**, or **Next** to see how the readings change there. Tap the amber **×** at the top to clear the pin.

**Filtered** means a reading falls outside the display limits. **No data** means the product has no value at that point.

Choose an angle under **Tilt** to apply it across the panes where available. Open **Controls → Products** for Level III fields or **Controls → MRMS** for estimated hail size and rotation tracks. **Controls → Radar tools** offers cross-sections, measurements, and drawing. Tap **Radar** to return to the local map.

## Open archived radar

In Cove, tap the clock beside the product name or choose **More → Archive**. In Sweep, choose **Replay** beside **Live** in the top bar. Under **Storm archive**, choose a storm to jump straight to its station and time. Search the 12 featured events by location, hazard, radar ID or UTC date. For a different storm, select its radar station on the map first. Under **Jump to a scan**, enter the UTC date (YYYY-MM-DD) and time (HH:MM), then choose **Open [station] replay**. The nearest available scan opens paused. Press **Play** to loop recent scans from that day. These are shortcuts to historical data and require an available archive source. You can also start with a [historical radar replay](https://hookecho.io/storms/) or open a shared link for an exact radar time. Playback uses the archive scan time, and available warning polygons follow the recording. SPC shows the current operational outlook when enabled. Select **Live** on desktop or **Go live** on a phone to return to current radar.

## If the map looks wrong

- Check the displayed station, source, and scan age first.
- Switch to **Rain** if you're looking for precipitation in the **Velocity** view.
- If a product or elevation is unavailable, try another product, elevation, or station.
- If warning coverage is unavailable or incomplete, check your local official warning source.
- If a bug persists, [open a GitHub issue](https://github.com/d4vid87/hookecho/issues). Include your device or browser, radar station, product, and time.

See the [weather data guide](DATA.md) for feeds and timestamps, or the [technical reference](technical-reference.md) for builds, integrations, and the optional full workbench.
