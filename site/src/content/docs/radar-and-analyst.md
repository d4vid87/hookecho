---
title: Radar and Analysis modes
description: Switch radar views, explore a live 3D volume, compare linked radar products and check the national mosaic.
order: 2
---

Start in **Radar** for a single station, **National Overview** for the national mosaic or **Analysis** for four linked measurements. **Layers** adds observations to the map. [Forecast tools](/docs/forecast-tools/) opens local guidance and model comparisons for the place you choose.

## Read local radar

**Radar** opens one live map. A mint radar sweep marks the selected station. Nearby stations appear as white masts, then as dots when you zoom out to the national view. Tap a mast or dot to switch stations, or tap the station code beside the clock. To change the active marker, choose **Map & colors → Site**.

On desktop, choose **Radar**, **National**, **Dual** or **Quad** in Clearline at the top of the map. The active view has a neon green underline. Choose **Customize** or press **T** to customize your shortcuts.

In **Open sky**, select **Products** or **Scale** below the map. In **Station console**, choose a product on the left and open **Scale** to see its colors. Use **Places** beside **Station** to find a location.

In **Inset**, choose a product below the station code and read its scale on the right. Tap **Places** to search or manage saved locations. **Controls → Settings** groups **Playback**, **Display**, and **Warning preferences**.

In Open sky, select **Station** below the map. In Open sky, Station console and Inset, the station card has **Source** and **Tilt** controls. On live NEXRAD radar, choose **Auto**, **Level II**, or **Level III** under **Source**. Auto starts with Level III and switches to Level II as you zoom in and the volume becomes available. On Samsung Family Hub, Auto stays on Level III to limit memory use. You can still select Level II manually. The map status shows the source of the displayed scan.

Under **Tilt**, tap an available elevation in the grid. Choose Level II for higher elevations or Level III to stay on base reflectivity and velocity. Archived radar uses recorded Level II scans.

The station card shows the scan time, source and age. During a replay, check the archive date. On reflectivity, tap the **dBZ** value beside tilt to change which weak returns appear. The line on the scale marks the cutoff. If a station falls behind, switch to a nearby radar or add **MRMS** while you wait. Check the separate alert status.

![The Controls drawer with radar loop settings during an archived replay](/shots/hookecho-radar-controls.webp?v=20261220)

## Switch between 2D and Tilt

**Live 3D volume.** In the full web app, open **Radar**, choose **Reflectivity** (Rain) at a live NEXRAD station and center the map on a storm. Tap **3D** to combine multiple elevations from the latest completed Level II scan in an 80 × 80 km window. Drag to orbit. Tap an echo, then **Slice** to look through it or **Top** to look down. **Find peak** selects the strongest return in the current view. Open **Source ray** to check the measurement.

Each 500 m grid cell keeps its strongest measured return. Heights are estimates above the radar. Blank areas can be gaps in coverage. A moving storm can shift between tilts. Check the scan age and ray times because the live map can show newer partial sweeps. [Walk through a volume example](/docs/storm-analysis/#examine-hail-and-vertical-structure).

![A live KBUF volume with a peak selected inside the returns and the inspector showing the original ray time](/shots/hookecho-volume-live.webp?v=20261220)

*Buffalo, New York · December 21, 2026, 00:15–00:21 UTC. This live viewer capture combines 13 tilts. At 1× height the strongest return sits only 0.21 km above the radar.*

**Tilted map.** Tap **Map** to return from the volume. Pan to a new location and choose **Volume** to look there. Replay, other products and linked comparisons open the tilt controls directly. In the native app, choose **Tilt** above the map. Tap the angle in the 3D Dock to adjust **Map tilt** and **Bearing**. Select **2D** for a flat, north-up map.

**Measuring height.** On a tilted map, optional **Intensity peaks** show the strength of returns on one reflectivity sweep. A taller peak means a stronger echo. Velocity and other products stay flat. For estimated beam heights, choose a Level II reflectivity scan, open **Profile** and move the crosshair over the storm.

## Change the map and radar colors

Open **Palettes** in the top bar of any desktop template. On a phone, use **More → Map & colors**. You can also choose **Controls → Settings → Display → Map & colors**. Under **Map**, tap a thumbnail to change the background. Select a product, search by name and tap a color strip to save it across layouts. A checkmark shows your choice.

Under **Rain**, drag **Gate filter** left to reveal faint echoes or right to hide weaker returns. The number is the minimum reflectivity shown in dBZ. Try **Off** to see everything the selected palette displays. The filter changes the picture only. It leaves the scan, measurements and warnings intact.

Open **Map & colors → Rain → Display range** to see how far the sweep extends. **Full available** shows the available station range. **Up to 230 km** clips the map without changing the scan. Actual coverage varies by product and elevation.

Under **Map & colors → CC** or **ZDR**, **Filter by reflectivity** applies to both products. **Off** keeps the original data visible. **Valid REF** requires a measured reflectivity value. **Match Rain** also applies the station gate filter when enabled. **Custom** sets an independent minimum. Filtering can hide real echoes. **Raw · No matching REF** means that the selected scan lacks a matching reflectivity sweep and the filter could not be applied.

With **MRMS** over local radar, choose **Station** or **MRMS** above the slider. HookEcho remembers each setting separately. **Reset** restores 16 dBZ for a station or Off for MRMS. **National Overview** uses the MRMS setting for both the mosaic and the HRRR forecast.

The [WxTools catalog](https://www.wxtools.org/home) includes palettes for reflectivity, velocity, correlation coefficient, differential reflectivity, spectrum width, differential phase and specific differential phase. Under **Layers**, you can set separate colors for hail, echo tops and vertically integrated liquid. Normalized rotation and tornado debris probability offer previews and downloads only.

To reset one product, choose **Ben's BR** for Rain, **SamBV** for Velocity, **Russian CC** for CC, or **WDT CU ZDR** for ZDR. You can still pick **NWS St. Louis CC** or **Classic ZDR** for the previous colors.

In **Map & colors → Alerts**, choose one of eleven styles for warnings, watches and advisories. Your saved choices carry over when you update. Tap **Reset** to restore **Veil** with **Fill opacity** at 100% and **Fade-out zoom** at 7.35.

Drag **Fade-out zoom** from 4.00 to 16.00 to choose when shading disappears, or tap **Use map** to set the cutoff at your current zoom. The fade starts one zoom level earlier, so the default fades from 6.35 to 7.35. Outlines and labels stay visible, and you can still tap inside an alert to read it. Zoom out to restore your saved fill, or set **Fill opacity** to 0% to keep shading off at every zoom. These choices leave notifications unchanged.

**Obsidian** is the default map. Interstates and major U.S. highways appear with route shields at regional zoom. Zoom in for county lines, connecting roads, neighborhood streets and street names. Try **Highway Spine** for bolder roads, **Nocturne** for town names, **Copper** for warm highway colors, **Tidal** for rivers and lakes, or **Frost** for a light background. Scroll down for satellite imagery and terrain. Changing the map keeps your radar colors and zoom.

![Map & colors showing rain color options beside the archived KTLX radar scan](/shots/hookecho-map-colors.jpg?v=20261220)

Under **Controls → Settings → Display**, **Radar opacity** adjusts the layer's transparency and **Reduce motion** turns off animated map movement and pan inertia.

## Add weather layers

Open **Layers** on the Clearline toolbar. Tap a layer name to turn it on or inspect its settings. Use its switch to turn it off. You can close the menu and keep exploring the map. Radar, National Overview and Analysis remember their own selections on this device. In Analysis, select the pane you want to inspect first.

- **Storm tracks** uses a local radar scan. Select a cell to see its motion, estimated hail size, peak reflectivity (dBZ), echo top and vertically integrated liquid (VIL). **Follow cell** keeps the map centered. **Estimated arrivals** lists saved places, nearby towns and highway crossings along a fresh track. Tap a stop to see it on the map. The time windows assume continued motion and depend on map coverage. Check official warnings separately.
- **Rotation signatures** compares up to four areas of rotation across available Level II scans. Select a letter to center the map. Check the observation time, change in rotational velocity and beam height. A radar signature alone cannot confirm a tornado.
- **Cameras** lists recent chaser reports, road cameras, weather cameras and video links saved in Places. Choose an entry to load its image or stream. Check the reported update time. A recent GPS location can have an offline stream.
- **Tropical** shows active National Hurricane Center guidance. Select a storm and tap **Show on map**. The cone describes uncertainty in the center’s path. Check the **34**, **50** or **64 kt** wind fields separately and enable **Potential storm surge** where available. A label of **+12 h** means 12 hours after the advisory.
- **Surface obs** shows readings from weather stations. Select a station for the observation time, temperature, dew point, wind, pressure and raw METAR. Choose **Station plots** for wind barbs and multiple readings together.
- **Satellite** places GOES imagery under radar. Try **Visible** in daylight, **Infrared** for cloud-top temperatures or **Water vapor** for mid-level moisture. Adjust opacity or use **Satellite only** to compare the clouds with radar at the same location.

Check each layer's time as you step through scans. Layers use matching or earlier observations and pause during forecast playback. A missing measurement does not imply a zero reading.

## Draw or identify a location

Tap **Map tools** on the Clearline toolbar. If space is limited, look in **More**. Select the active tool again to pan, or tap the pencil and ruler again to close the palette and keep your marks.

- Choose **Pen**, **Circle** or **Arrow** and a color, then drag on the map. Use **Undo** and **Redo** to correct a drawing. Turn on **Fade 15s** for temporary marks.
- Choose **Measure** and tap two points for distance and bearing. With a mouse, move the pointer to preview the reading before the second click.
- Choose **Track** and select 30, 60 or 90 minutes. Tap the storm center, then where you expect it to be at that time. This projects your own estimate. For automatically tracked cells, open **Layers → Storm tracks**.

Choose **Identify** and tap the map to see coordinates and nearby named roads, water and landmarks. You can also start from **Map & colors → Map → Identify roads & landmarks**. Names and distances depend on the available map data.

## Monitor live weather

Open **Controls → Monitor mode** in live Radar or National Overview. The clock and scan time appear separately. The bottom card cycles through alerts in the map area every ten seconds. Pause, skip, or tap a title for the full bulletin. **Follow** centers each alert while keeping the original search area. Pan to stop following. Use **Temperature** to show station readings temporarily. **Exit** or Escape restores your map and playback controls.

## Set radar playback

By default, live radar loops up to six frames at 10 frames per second and holds the newest scan for two seconds.

Open **Controls**. Use **−** and **+** beside **Loop length** to choose how many scans to replay. **Speed** sets the number of frames per second. You can also tap a number to edit it. Use **Play** or **Pause** beside the timeline to check your changes.

Changing the frame count switches from a timed loop to a fixed number of scans. Under **Settings → Playback**, choose 15, 30 or 60 minutes to use a timed loop, or adjust **Hold newest scan**.

When the loop is stopped, tap **Play** (the triangle) to start it. While the loop runs, tap **Pause** (two bars) to hold the current scan.

![Playback settings with the loop length and speed controls](/shots/hookecho-controls-playback.webp?v=20261220)

## See the national picture

Choose **National** on the radar toolbar. It opens on **Live radar** with **Fronts & pressure** and **Jet stream** on. The radar shows the MRMS mosaic with the observation time and age. Blue **H** markers show high pressure and red **L** markers show low pressure. The numbers next to them give pressure in hectopascals (hPa).

Tap **Weather legend** for an illustrated guide to fronts, troughs, pressure centers and upper winds. **Jet stream** shows where winds high above the ground reach 70 knots or more. Arrows point downwind, brighter lines mean faster winds, and labels give speeds in knots (kt). These winds come from the GFS model at 250 hPa. Check the time under each switch because the model, surface analysis and radar update separately.

Use the timeline to step through the past hour of observations. The **+15** and **+30** minute steps project recent echo motion. Choose **Now** to return to observed radar. **Compare** checks an earlier HRRR forecast against radar near its valid time.

On desktop web, choose **HRRR**, **Euro**, **GFS**, **RRFS**, **GEFS** or **EPS** below the map. Reflectivity starts playing as frames load. HRRR, GFS and RRFS provide simulated composite reflectivity. Euro, GEFS and EPS show **Estimated reflectivity** in dBZ from surface rates. GEFS averages over 3 or 6 hours. Tap the product name above the map for details.

Use **Pause** to hold a frame or **All hours** to browse the full forecast. Hours count from the run time. For example, +3 h from a 9 AM run is valid at noon. Open **Model settings** for precipitation totals or temperature. Selecting a model on the playback bar starts reflectivity again. **Live radar** returns to the MRMS mosaic at the same location and zoom.

To use the shorter HRRR timeline, choose **Short loop** on desktop web or **HRRR forecast** on compact controls. Tap **Play loop** to repeat the available forecast hours or select **+3h**, **+6h**, **+9h**, **+12h** or **+18h** to pause there.

Use the corner brackets to fit the contiguous U.S. on screen. Tap the up arrow to collapse the controls and keep the time visible.

Warnings stay live in both views. The map highlights tornado and severe thunderstorm warnings. Tap one to see local radar with the full bulletin, or tap a radar site to see its scan.

To add the national mosaic to local radar, tap **MRMS** on the bottom toolbar. The station card shows **Loading MRMS** and then the mosaic’s own observation time. If the update fails, tap **Retry** in the card. Tap **MRMS** again to hide the mosaic.

Tap **SPC** to show the convective outlook. Use the adjacent day selector to choose **Day 1**, **Day 2**, or **Day 3**. Tap SPC again to hide the overlay. Reopening it restores your last choice in the session. National Overview starts with outlooks off. The outlook feed shows the current forecast even while replaying archived radar.

![The SPC button and Day 1, Day 2, and Day 3 outlook choices](/shots/hookecho-spc-outlook.webp?v=20261220)

## Compare a storm in Analysis

1. Choose **Quad** in Inset or **Compare → Four panes** in Midnight. Four linked panes open on the same site and map position with reflectivity, velocity, correlation coefficient, and differential reflectivity.
2. Pan or zoom any pane to move all four maps. Tap a pane’s title for product descriptions and choices. Tap the corner brackets to enlarge a pane or restore the grid.
3. Hover over the map to preview readings for the same spot in all four panes. Hold **Alt** while hovering for details from the original scan.
4. Tap an empty spot on the map to pin it. To sample inside a warning, choose **Pin readings** in the top bar (**Pin** on small screens), then tap the location. Tap **Play** to watch readings change at that location, or use **Previous** and **Next** to step through scans. Tap the amber **×** above the maps to clear the pin.
5. In Inset, choose **Radar** to return to one map and **Archive** to return to current data.

Check each pane’s time. The radar can sample different products seconds apart. **Filtered** means a value falls outside the display limits. **No data** means the product has no reading at that location.

Choose an angle under **Tilt** to change elevation across the panes where available. **Controls → Products** offers more products. Open **Controls → MRMS** for estimated hail size and rotation tracks.

![Four linked panes in HookEcho Analysis mode showing reflectivity, velocity, correlation coefficient, and differential reflectivity](/shots/hookecho-analysis.webp?v=20261220)

*Archived KTLX radar from the May 20, 2013 Moore event.*

## Next

- [Advanced storm analysis](/docs/storm-analysis/)
- [Reading the radar](/docs/reading-the-radar/)
- [Getting started](/docs/getting-started/)
