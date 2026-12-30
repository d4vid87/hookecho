---
title: Advanced storm analysis
description: Compare four linked radar products, explore a live 3D storm volume and check the measurements behind a slice.
order: 2.5
---

Start with a question about one storm. Use **Analysis** to compare measurements and revisit the same feature through successive scans.

## Build the workspace

1. In **Radar**, tap a station marker or tap the station code beside the scan time to select a radar near the storm.
2. Select **Quad** in Inset or **Compare → Four panes** in Midnight. Four panes open with **reflectivity**, **velocity**, **correlation coefficient (CC)**, and **differential reflectivity (ZDR)**. Their map positions and playback are linked.
3. Tap a pane’s title to see product codes and descriptions and choose a measurement. Open **Controls → Products** for additional fields.
4. Choose an elevation under **Tilt** to apply it across the panes where available. Tap the corner brackets to enlarge one pane or restore the grid. **Radar** returns to the local map.

![Four linked radar products in the HookEcho Analysis workspace](/shots/hookecho-analysis.webp?v=20261220)

*Archived KTLX radar from the May 20, 2013 Moore event.*

To compare two products over the same street, select **Dual** and pin a point. For local and national map controls, see [Radar and Analysis modes](/docs/radar-and-analyst/).

## Compare readings at one point

Hover over a feature to preview all four readings at the same location. Hold **Alt** while hovering over a radar pane for details from the original scan, including the beam height and sampling time where available.

Tap an empty spot on the map to pin that location. To sample inside a warning, choose **Pin** first, then tap the location. Use **Previous**, **Play**, and **Next** to compare scans. The pin stays at the same coordinates as the storm moves. Tap another empty spot to move the pin or the amber **×** above the maps to clear it.

**Filtered** means a measurement falls outside the display limits. **No data** means the product has no value at that point. **No sample** means a matching reading is unavailable. Leave these out of numerical comparisons.

## Verify the scan

Before comparing a pattern, establish what each pane is showing.

| Check | What to record |
| --- | --- |
| Source | Radar site and product. A different site views the storm from a different direction. |
| Scan time | Read each pane's displayed scan time and any reported linked scan offset. The products can be sampled seconds apart. |
| Product and units | Read the product name and its legend. A palette color is not a measurement on its own. |
| Tilt and range | Record the selected elevation angle and the storm's distance from the radar. |
| Processing | Note storm-relative velocity, thresholds, smoothing, or other enabled settings when comparing views. |

If the app reports old data, or a pane has no valid scan, resolve that before interpreting apparent changes. Use [Troubleshooting](/docs/troubleshooting/) for loading and freshness problems. In Inset, **Archive** returns playback to the newest available scan. Check its timestamp.

Open **Radar detail** to check the UTC time beside each available tilt. Center the feature and expand **Compare radars at map center** to compare estimated 0.5° beam heights above sea level. Live ages show when the feed received data. Archive availability and terrain blockage can be unknown.

## Investigate rotation and debris

Begin with storm shape in reflectivity, then examine the corresponding velocity pattern. Compare successive scans rather than relying on one frame. Storm-relative velocity is another view of the same motion with the storm's estimated translation removed; note when it is enabled.

A low-CC area warrants comparison with both rotation and reflectivity at the same location. Low CC alone does not identify tornado debris. A debris signature can be less evident for weaker tornadoes or storms far from the radar. See the [NWS tornado debris example](https://www.weather.gov/lmk/nws_radar_dualpol_tordebris) for the combined interpretation.

> Follow official NWS warnings. Do not wait for a radar signature before acting on a warning, and do not treat a detection label as a confirmed tornado report.

On a **Velocity** map, open **Map tools → Pin A**, tap one return, then repeat with **Pin B**. Reopen Map tools to compare the readings. For opposing velocities, **Vrot** estimates half the difference. Check that both pins sample the same circulation.

Select a tracked cell or warning and choose **Use cell motion** or **Use warning motion** when available. Storm-relative velocity in 3D uses that motion for matching scans. Check the source and time in **Display**. An **Example** value is a placeholder. **Reset motion** in Radar detail clears the selection.

## Examine hail and vertical structure

Compare reflectivity with ZDR and CC. These products describe different properties of the returned signal; use them together instead of treating a single color or cutoff as a hail-size estimate. The [NWS dual-polarization reference](https://www.weather.gov/jan/dualpolupgrade-products) explains what the products measure.

Move through the available tilts and keep the feature geographically aligned. Remember that beam height increases with distance from the radar. Differences across tilts can reflect sampling geometry as well as storm structure.

**Does the strongest echo extend higher up?** In the [full web app](https://app.hookecho.io/), return to **Radar**, select **Reflectivity** (Rain) at a live NEXRAD station and center the storm. Tap **3D** to open the latest completed Level II scan in **Lit volume**. During replay, **3D** opens the selected scan when the map has a complete Level II file. Partial sweeps stay on the tilted map.

To focus on one storm, choose **Map tools → Draw 3D area** and drag across the echoes. The viewer frames a square from 4 to 80 km across. On screens at least 820 pixels wide, choose **Split** to keep the map beside the volume. Drag the divider or focus it and use the left and right arrow keys. **Expand** returns to the full volume.

1. By default, **3D** shows the full 80 × 80 km window around the map center. Drag to orbit and scroll or pinch to zoom. Tap an echo to inspect it. **Peak** zooms to the strongest return and **Fit** restores the overview. A marker labeled **Inside** means other echoes obscure the selection.
2. Choose **Slice** for an east–west section through the selection. Move **North–south position** to compare adjacent sections. Lower **Minimum return** to reveal weaker echoes.
3. Open **Profile** and select a bar in **Vertical profile**. Compare dBZ, estimated beam height above the radar and ray time across levels. Expand **Source ray** for the antenna angle, range and estimated beam depth.

Choose **Draw slice** to cut along a line you draw on the map. Drag or tap two points at least 1 km apart. The section reads from A to B. To center the cut on a return, tap it and choose **Profile → Slice through this echo**. Use **Swing** to rotate the section around its midpoint. **Outer shell** adds a translucent layer of weaker echoes around the core in 3D.

**Top → Altitude** isolates one 500 m layer above radar level. Slide through heights or select a profile bar. Tap **Altitude** again to see the highest visible return in each column. Unmeasured or filtered locations stay blank. Choose **ZDR** for differential reflectivity or **KDP** for an estimate of specific differential phase. Both use gates with at least 10 dBZ and 0.80 correlation. Older scans may lack these fields.

Use **Display → Ground layers** to toggle major roads, towns, boundaries, the radar site, warning outlines and cell tracks. Streets and imagery may be newer than the replay. Arrows extend reported motion by 15 minutes. Warning outlines use the volume completion time. These optional layers depend on network coverage.

Open **Trends**, pick a tracked cell and scrub the charts. The volume stays on the original scan while you compare reports. **Load rotation & CC** checks up to four recent scans for the strongest detected rotational velocity near the cell and a correlation reading at its center. A dash indicates missing data or no qualifying detection. Cell IDs can change when storms merge or split.

After two completed scans arrive, **Loop scans** plays up to four recent volumes. Choose **Back to live** to see the latest one. Moving the target or changing radar stations starts a new sequence.

![Moore storm in the archive preview with a 69.5 dBZ return selected inside the volume and its vertical profile](/shots/hookecho-volume.webp?v=20261220)

*KTLX over Moore, Oklahoma, May 20, 2013. This separate archive preview combines 14 tilts. The selected 69.5 dBZ return was sampled at an estimated 0.44 km above the radar.*

![East–west section of the same volume 3 km south of center with a strong return selected high in the storm](/shots/hookecho-volume-slice.webp?v=20261220)

*Move the slice 3 km south of center. Here the strongest return in the slice is 67 dBZ at an estimated 5.75 km above KTLX. The height setting stretches the picture 3× without changing the measurement.*

Each 500 m grid cell keeps its strongest measured return. A blank space can reflect missing coverage. The highest colored cell cannot establish cloud-top height. In this example the selected column spans about four minutes, enough time for the storm to move between measurements.

**For a replay or a native app**, choose Level II reflectivity and open **Profile** in the tilted map controls. On the web, tap **3D**, then **Map** if the volume opens. Move the crosshair to compare the same point across tilts. The optional **Intensity peaks** on the map show the strength of a single sweep.

Open **Controls → MRMS** in Analysis for estimated hail size or rotation tracks. Compare those fields with the radar panes and their source times. Read [Reading the radar](/docs/reading-the-radar/) for product definitions and interpretation limits.

## Add warning and scan context

- Open **Warnings** to read official bulletins. Use [Alerts and notifications](/docs/alerts-and-notifications/) to configure saved-place alerts.
- Step through neighboring scans to distinguish a persistent feature from a momentary one.
- Record the site, scan time, products, and tilts with your analysis.
- For a historical case, follow [Replay something that already happened](/docs/getting-started/#replay-something-that-already-happened). Check which products exist for that radar and date.

## Compare the surrounding environment

Open [Forecast tools → Storm environment](/docs/forecast-tools/#compare-the-atmosphere-around-the-storm) to link surface dew point, CAPE, helicity and infrared imagery. Sample the same point and record the valid time of each field. This guidance updates separately from radar playback. Choose **Restore radar panes** when you’re ready to compare radar products again.
