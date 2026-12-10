---
title: Radar and Analysis modes
description: Switch between local radar, the national MRMS map, and four linked radar products.
order: 2
---

## Read local radar

**Radar** opens one live map on the Highway Spine basemap. The ivory diamond and ring identify the selected site. Tap another site on the map, or use **Controls → Radar sites**. **Rain** and **Velocity**, play and pause, **MRMS**, and **SPC** are on the toolbar. Open **Controls → Find a location** for place search and saved locations. The **Settings** submenu groups **Playback**, **Display**, **Radar detail**, and **Warning preferences**.

**Radar detail → Radar source** offers **Auto**, **Level II**, and **Level III** on live NEXRAD sites. Auto starts with a fast Level III base scan and switches to Level II as you zoom in and the volume is ready. Choose Level II for higher elevations or Level III to stay on base reflectivity and velocity. The map status shows the source of the scan being displayed. Archived radar uses recorded Level II scans.

![The Controls drawer with map modes, Find a location, and Settings during archived replay](/shots/hookecho-radar-controls.webp?v=20261209)

## Change the map and radar colors

In **Controls → Settings → Display**, choose a **Basemap**, **Rain intensity palette**, or **Velocity palette**. Each palette menu includes **Default**. **Radar opacity** adjusts the layer's transparency. **Reduce motion** turns off animated map movement and pan inertia.

![Display settings with the basemap, reflectivity and velocity palettes, opacity, and Reduce motion](/shots/hookecho-controls-display.webp?v=20261209)

## Set radar playback

Open **Controls → Settings → Playback**. Choose a time window or **Frames**, then set **Playback speed** and **Hold newest scan**. The green play icon indicates running playback. The yellow pause icon indicates paused playback. Tap either to change its state.

![Playback settings with the loop length and speed controls](/shots/hookecho-controls-playback.webp?v=20261209)

## See the national picture

Choose **Controls → National Overview** to see MRMS reflectivity with surface highs, lows, fronts, and troughs when available. Active tornado and severe thunderstorm warnings are prioritized. Tap a warning to open live local radar framed around its polygon, or tap a radar site to see its scan. Use **MRMS** from the local toolbar to add the composite to a local view.

Tap **SPC** to show the convective outlook. Use the adjacent day selector to choose **Day 1**, **Day 2**, or **Day 3**. Tap SPC again to hide the overlay. Reopening it restores your last choice in the session. National Overview starts with outlooks off. The outlook feed shows the current forecast even while replaying archived radar.

![The SPC button and Day 1, Day 2, and Day 3 outlook choices](/shots/hookecho-spc-outlook.webp?v=20261209)

## Compare a storm in Analysis

1. Choose **Controls → Analysis**. Four linked panes open on the same site and map position with reflectivity, velocity, correlation coefficient, and differential reflectivity.
2. Pan or zoom any pane to move all four maps. Use the previous scan, play/pause, and next scan controls to move them through the loop together.
3. Tap a pane to make it active. In **Controls**, use **Products** to change its product or **MRMS** for estimated hail size and rotation tracks. **Settings → Radar detail → Elevation** changes the tilt across the panes, using each product's available scans.
4. Read each pane's label and scan time. When the radar samples different products seconds apart, the pane can show a linked scan offset.
5. Choose **Controls → Radar** to return to one map. When replaying, **Go live** returns to current data.

![Four linked panes in HookEcho Analysis mode showing reflectivity, velocity, correlation coefficient, and differential reflectivity](/shots/hookecho-analysis.webp?v=20261209)

*Archived KTLX radar from the May 20, 2013 Moore event.*

## Next

- [Advanced storm analysis](/docs/storm-analysis/)
- [Reading the radar](/docs/reading-the-radar/)
- [Getting started](/docs/getting-started/)
