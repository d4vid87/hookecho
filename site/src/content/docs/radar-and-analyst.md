---
title: Radar and Analysis modes
description: Switch between local radar, the national MRMS map, and four linked radar products.
order: 2
---

## Read local radar

**Radar** opens one live map. A mint radar sweep marks the selected station. Nearby stations appear as white masts, then as dots when you zoom out to the national view. Tap a mast or dot to switch stations, or open **Controls → Radar sites**. To change the active marker, choose **Map & colors → Site**.

The bottom toolbar shows icons above the labels for **Play** or **Pause**, **Rain**, **Velocity**, **MRMS**, and **SPC**. Tap **Places** to search or manage saved locations. **Controls → Settings** groups **Playback**, **Display**, and **Warning preferences**.

**Source** and **Tilt** share one button just to the right of **Controls**. On live NEXRAD radar, choose **Auto**, **Level II**, or **Level III** under **Source**. Auto starts with Level III and switches to Level II as you zoom in and the volume becomes available. On Samsung Family Hub, Auto stays on Level III to limit memory use. You can still select Level II manually. The map status shows the source of the displayed scan.

Under **Tilt**, tap an available elevation in the grid. Choose Level II for higher elevations or Level III to stay on base reflectivity and velocity. Archived radar uses recorded Level II scans.

![The Controls drawer with map modes, Find a location, and Settings during archived replay](/shots/hookecho-radar-controls.webp?v=20261209)

## Switch between 2D and 3D

Choose **3D** above the map. In **Rain**, taller peaks show stronger radar returns. They do not measure storm altitude. Velocity and other products stay flat on the tilted map. Adjust the angle under **Controls → Settings → Display**. Select **2D** to return to a flat map with north at the top.

## Change the map and radar colors

Tap **Map & colors** on the bottom toolbar or choose **Controls → Map & colors**. Under **Map**, tap a thumbnail to change the background. Under **Rain** or **Velocity**, tap a color strip to save it. A checkmark shows your choice. To restore the default colors for one product, choose **Classic GRLevelX** in Rain or **Default** in Velocity.

**Obsidian** is the default map. It shows county lines and major Interstate and U.S. highway shields at regional zoom. Try **Highway Spine** for more road detail, **Nocturne** for town names, **Copper** for warm highway colors, **Tidal** for rivers and lakes, or **Frost** for a light background. Scroll down for satellite imagery and terrain. Changing the map keeps your radar colors and zoom.

![Map & colors showing rain color options beside the archived KTLX radar scan](/shots/hookecho-map-colors.jpg)

Use **Rain** and **Velocity** on the toolbar to switch the product shown on the map. Under **Controls → Settings → Display**, **Radar opacity** adjusts the layer's transparency and **Reduce motion** turns off animated map movement and pan inertia.

## Set radar playback

By default, live radar loops up to six frames at 10 frames per second and holds the newest scan for two seconds.

Open **Controls**. Use **−** and **+** beside **Frames** to set the live loop length and **Speed** to set frames per second. You can also tap a number to enter it. Changing the frame count switches from a timed loop to a fixed number of scans. Under **Settings → Playback**, choose 15, 30 or 60 minutes to use a timed loop, or adjust **Hold newest scan**.

When the loop is stopped, tap **Play** (the blue triangle) to start it. While the loop runs, tap **Pause** (two bars) to hold the current scan.

![Playback settings with the loop length and speed controls](/shots/hookecho-controls-playback.webp?v=20261213)

## See the national picture

Choose **Controls → National Overview** to see MRMS reflectivity with surface highs, lows, fronts, and troughs when available. Active tornado and severe thunderstorm warnings are prioritized. Tap a warning to open live local radar framed around its polygon, or tap a radar site to see its scan. Use **MRMS** from the local toolbar to add the composite to a local view.

Tap **SPC** to show the convective outlook. Use the adjacent day selector to choose **Day 1**, **Day 2**, or **Day 3**. Tap SPC again to hide the overlay. Reopening it restores your last choice in the session. National Overview starts with outlooks off. The outlook feed shows the current forecast even while replaying archived radar.

![The SPC button and Day 1, Day 2, and Day 3 outlook choices](/shots/hookecho-spc-outlook.webp?v=20261209)

## Compare a storm in Analysis

1. Choose **Controls → Analysis**. Four linked panes open on the same site and map position with reflectivity, velocity, correlation coefficient, and differential reflectivity.
2. Pan or zoom any pane to move all four maps. Use the previous scan, play/pause, and next scan controls to move them through the loop together.
3. Tap a pane to make it active. In **Controls**, use **Products** to change its product or **MRMS** for estimated hail size and rotation tracks. Choose an angle under **Tilt** on the toolbar to apply it across the panes where available.
4. Read each pane's label and scan time. When the radar samples different products seconds apart, the pane can show a linked scan offset.
5. Choose **Controls → Radar** to return to one map. When replaying, **Go live** returns to current data.

![Four linked panes in HookEcho Analysis mode showing reflectivity, velocity, correlation coefficient, and differential reflectivity](/shots/hookecho-analysis.webp?v=20261209)

*Archived KTLX radar from the May 20, 2013 Moore event.*

## Next

- [Advanced storm analysis](/docs/storm-analysis/)
- [Reading the radar](/docs/reading-the-radar/)
- [Getting started](/docs/getting-started/)
