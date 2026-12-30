# Dallas replay · from a map to a cross-section

[Open the replay](https://app.hookecho.io/?dock=focus#goto=KFWS,-96.84,32.94,9.33,2019-10-21T02:26:00Z) · [Customize the workspace](workspace.md) · [Field guide](../README.md)

**Dallas–Fort Worth, Texas • Sunday, October 20, 2019 • KFWS**

Follow a band of echoes northeast of Dallas. First compare the measurements at one location, then look at how the echoes change with height. These are historical scans and warning polygons.

Use the full desktop browser app for this exercise. If setup opens, choose **Open sky**, keep **Midnight** and select **Use linked location**. The replay opens paused. If the clock shows UTC, look for **October 21**. The same scan was collected on Sunday evening in Dallas.

## Locate the band

[![Open sky layout showing the line of echoes from Dallas through Plano and McKinney. The replay clock reads 9:28:27 PM CDT.](open-sky.webp)](https://app.hookecho.io/?dock=focus#goto=KFWS,-96.84,32.94,9.33,2019-10-21T02:26:00Z)

1. Check **KFWS**, **Reflectivity** and **0.5°**. The scale is in dBZ. Find the bright band just east of Plano.
2. Step forward one scan with **Playback**. Watch the band move relative to the road shields. Step back to **9:28:27 PM CDT**.
3. Select a warning outline to read the historical bulletin. Check its validity period against the replay clock. Close the bulletin to continue.

## Compare the clocks

[Center the comparison](https://app.hookecho.io/?dock=focus#goto=KFWS,-96.776,32.945,9.55,2019-10-21T02:25:00Z) and select **Views → Dual**. Move one map and watch the other follow. Choose **Pin readings** and click inside the band near Plano.

![Dual view of Dallas with linked maps and a velocity timestamp 20.087 seconds later than reflectivity.](linked.webp)

Read the time in each pane. The two maps share a location and a playback position. The radar collected their data on different sweeps. Here velocity is **20.087 seconds later**. Check that offset before comparing a small, fast-moving feature.

Now choose **Views → Quad**. If you lose sight of the selector, open the magnifier and search for **Quad**.

![Dallas in four panes showing reflectivity, radial velocity, correlation coefficient and differential reflectivity with independent scales.](quad.webp)

| Pane | Question to ask at the pin |
| --- | --- |
| Reflectivity · REF | How much energy came back to the radar? |
| Radial velocity · VEL | How fast is the motion along the beam, and is it toward or away from KFWS? |
| Correlation coefficient · CC | How similar are the radar returns from the particles in this sample? |
| Differential reflectivity · ZDR | How do the horizontal and vertical returns compare? |

Each pane has its own units and color scale. Enlarge a pane using its corner brackets and select them again to restore the grid. [Radar terminology](https://hookecho.io/glossary/)

## Cut through the core

[Return to a single KFWS map](https://app.hookecho.io/?dock=focus#goto=KFWS,-96.79,32.923,9.52,2019-10-21T02:25:00Z). Choose **3D** with **Reflectivity** selected and wait for **Storm volume**. If the map tilts instead, check that you have one pane and a complete Level II scan, then try **Volume** on the floating toolbar.

![KFWS volume in 3D with the 50 dBZ threshold, 1× height and two groups of strong returns.](volume.webp)

1. Start at **1×** height and **50 dBZ** minimum return. Drag to orbit. Choose **Peak** to center the strongest return, then **Fit** to see the full area.
2. Choose **Draw slice**. In the overhead view, draw across the northern group of echoes from west of Plano toward Wylie. You can also tap the two endpoints.
3. Read the section from **A** to **B**. Open **Profile** at a point of interest and check **Source ray** for the underlying measurement. A blank level means no sample is shown there.
4. Try **2×** height. The storm looks taller, but the reported beam height stays the same. **Map** takes you back to the tilted radar. Select **2D** to flatten it.

![A 47.4 km slice with a 60.5 dBZ peak at 2.62 km and a 50 dBZ display threshold.](slice.webp)

In this **47.4 km section**, the strongest visible return measures **60.5 dBZ** at **2.62 km**. Your line may intersect different samples. If the section looks empty, lower **Minimum return** or choose **Reset slice** and cross a brighter part of the band.

The volume above spans **02:25:09–02:30:09 UTC** and combines **14 tilts**. The strongest return is **70.0 dBZ** at an estimated beam height of **8.96 km above KFWS**. That height describes the measurement. It cannot tell you the cloud top. [How the volume is built](../DATA.md#live-storm-volumes) · [Validation checks](../VOLUME_VALIDATION.md)

## Capture record

These screenshots come from the [running web viewer](https://app.hookecho.io/) on December 30, 2026. The dates below identify the weather. Replay links request a station, map center, zoom and a time near the scan. Verify the displayed time because archive availability and your saved preferences can affect what opens.

| View | NEXRAD Level II file | Displayed time in UTC |
| --- | --- | --- |
| [Dallas desktop](open-sky.webp), [editor](editor.webp), [palettes](palettes.webp) and [phones](workspace.md#fit-the-controls-to-your-hand) | `KFWS20191021_022431_V06` | Oct 21, 2019 · 02:28:27.532 REF |
| [Dual](linked.webp), [Quad](quad.webp) and [Tandem](phone-tandem.webp) | `KFWS20191021_022431_V06` | Same REF, 02:28:47.619 VEL |
| [Hurricane Ian cover](https://app.hookecho.io/?dock=focus#goto=KTBW,-82.37,26.59,8.68,2022-09-28T18:00:00Z) and [theme comparison](workspace.md#separate-the-map-from-the-radar) | `KTBW20220928_180148_V06` | Sep 28, 2022 · 18:05:20.217 REF |

Phone views use a touch browser viewport. The cover and comparison plates add type and framing around captured radar. The theme comparison holds the scan, product and map position constant.

Radar from NOAA NEXRAD via the Unidata archive. Historical warnings via the Iowa Environmental Mesonet. Map credits include © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), OpenMapTiles, OpenFreeMap and USGS The National Map for aerial imagery. [Data providers](../DATA.md) · [WxTools credits](../../crates/hookecho/data/colortables/wxtools/SOURCES.md)
