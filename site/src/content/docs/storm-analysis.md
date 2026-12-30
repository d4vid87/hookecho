---
title: Inside a supercell
description: Follow the Moore, Oklahoma storm from a hook on the radar map to a cross section through its core.
order: 7
---

## Find the hook

On May 20, 2013, the radar east of Moore caught a narrow band of precipitation curling around a pocket of weaker echoes. Start at the red core and trace its lower edge into the white circle.

Switch to **Velocity**. Where do the greens and reds meet? Now choose **CC** and look for a patch of blue in the same circle. Keep that spot in mind as you open the replay.

The five views cover the same 52 × 28 km area. North is up. The small dot on the right marks the radar at **KTLX**.

[Read the National Weather Service case study ↗](https://www.weather.gov/oun/events-20130520)

## Pin a point

Open **Replay this storm** above. Check that the station reads **KTLX** and the date is May 20, 2013. If you landed on a single map, use **Views → Quad** in Open sky or Station console, **Quad** in Inset or **Compare → Four panes** in Midnight.

1. Set the lowest available **Tilt**. Select each pane title to assign reflectivity, radial velocity, correlation coefficient (CC) and differential reflectivity (ZDR). Open **Controls → Products** for the full list.
2. Zoom to the curved echo west of KTLX. The other maps follow. Hover to preview readings or hold **Alt** over the map for details from the underlying ray.
3. Choose **Pin** and tap the curl, even if a warning covers it. In clear space a single tap also works. Use the corner brackets to enlarge a pane and again to bring back its neighbors.

Advance one scan with **Next**. The pin stays on the ground. If the boundary has moved, take a second sample at its new position. Clear the marker with **×** above the grid.

## Check timing

The first low reflectivity sweep began at **20:25:11 UTC**. The velocity sweep began 18 seconds later. The 5.1° image came more than two minutes after the first sweep. Even within one sweep, the antenna reaches different parts of town at different times.

Open **Radar detail** and record the station, product, units, tilt and UTC time. Compare the ray times at your pin if available. When testing a second viewpoint with **Compare radars**, center the map on the target first. A farther station can sample well above the feature.

**Filtered** means a display rule excluded the value. **No data** indicates a missing product value there. **No sample** means the viewer could not match a reading. Leave all three out of calculations.

The overhead views use [this NOAA Level II volume](https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/KTLX20130520_202511_V06.gz). They hide missing gates and returns below 12 dBZ, using low-level reflectivity for the velocity, CC and ZDR masks. The app’s palette and filter settings can make your replay look different.

## Test rotation

At the same tilt, look for neighboring areas moving rapidly toward and away from the radar. Step backward and forward. A persistent, compact pair warrants a closer look. Check for abrupt jumps at the ends of the scale, where the radar can wrap a fast speed to the opposite sign.

On the velocity map, choose **Map tools → Pin A** and tap one side of the pair. Repeat with **Pin B** on the other side. Reopen the tools to read the values. For readings of −20 and +30 m/s, the difference is 50 m/s. Half that difference gives a rotational velocity estimate of 25 m/s. It describes motion sampled in the beam, well above many surface features.

For a storm-relative view, select a cell or warning and use its reported motion. Check **Display** for the source and time. An **Example** motion is illustrative. Clear it with **Reset motion** in Radar detail before studying a different cell.

A drop in CC can come from mixed precipitation. Look for agreement with a strong echo and tight rotation before considering airborne debris. See the [NWS debris signature guide](https://www.weather.gov/lmk/nws_radar_dualpol_tordebris). A hook alone cannot establish that a tornado touched down.

## Cut a slice

Compare **5.1°** with the low sweep in the lesson. Which part of the bright core persists? In the full web viewer, return to **Radar**, select Level II reflectivity and center the core. **3D** needs a complete volume. With a partial replay or on native platforms, use the tilted map’s **Profile** to inspect successive elevations.

1. Choose **Map tools → Draw 3D area** and frame the storm in a square 4–80 km across. On wide screens, **Split** keeps the map beside the volume. Drag to orbit. **Peak** finds the strongest return and **Fit** brings the whole box back.
2. Select an echo and open **Slice**. Move the east–west cut north and south until it crosses the strongest column. For a diagonal view use **Draw slice**, marking A and B at least 1 km apart. Read left to right from A. **Swing** rotates the line about its center.
3. In **Profile**, select a bar and expand **Source ray**. Check the beam depth, time and height above the radar. Under **Top → Altitude**, move through 500 m layers to see how the core shifts horizontally.

[![Fourteen sweeps pointing west from KTLX. Strong returns cluster below 2 km around 16 km from the radar. Large unsampled gaps separate the upper sweeps.](/learn/section.webp)](/learn/section.webp)

*Look about 16 km west of KTLX. The red returns sit low in the column. Each sloping line shows a separate pass of the antenna near 268.5°. The gaps between lines widen with distance. This plot leaves those gaps empty.*

A colored cell in HookEcho’s volume holds the strongest sampled return in its bin. The upper edge of the colored column depends on coverage and filtering. It cannot tell you the height of the cloud top. Compare ZDR and CC with reflectivity and check **Controls → MRMS** for a separately timed hail estimate. Color alone cannot size hailstones.

## Review evidence

Write down what stayed together across scans and what moved apart. Attach the site, elevation and time to each observation. In **Trends**, select a tracked storm and try **Load rotation & CC** when available. The charts can span several scans while the volume stays fixed. Mergers or splits can change a cell’s ID.

For a live comparison, **Loop scans** collects up to four completed volumes once two are available. **Back to live** exits the loop. In **Display → Ground layers**, warning outlines follow the volume completion time. Roads and aerial imagery may be newer than a historical storm.

Use [Storm environment](/docs/forecast-tools/#air-mass) to examine the air feeding a live cell. Check every field’s valid time before associating it with an archived storm.

> During a real warning, follow the [official tornado instructions](https://www.weather.gov/safety/tornado-ww) immediately. Never wait for a radar signature before taking shelter.
