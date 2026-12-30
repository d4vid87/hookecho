# Replay the screenshots

Except for the Studio shortcut editor, the desktop captures show [HookEcho build 555983ce](https://github.com/d4vid87/hookecho/tree/555983cef8b283f3b15aa3f99d33d2537a777513) with the Signal theme. The desktop web viewer ran in fresh Chromium profiles on December 20, 2026 (US Central time). The dates below describe the weather observations. Replay links set the station, map and requested time. Choose the indicated interface after opening a link.

## Moore, Oklahoma · May 20, 2013

The [README loop](radar-loop.webp) combines 11 consecutive KTLX Level II reflectivity scans in Sweep. The volumes started between 20:03:56 and 20:46:30 UTC. Watch the hook move across Moore as the red warning boundaries change. The [reduced-motion still](radar.webp) shows the 20:29:45 UTC sweep. Both use the full 1480 × 850 map.

| Open the example | What to try |
| --- | --- |
| [Radar](https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z) | Select the tornado warning and open [Storm history](warning.webp). Compare the 3:01 and 3:23 p.m. CDT revisions. |
| [Controls](https://app.hookecho.io/#goto=KTLX,-97.159,35.38,10.5,2013-05-20T20:31:10Z) | Check the striped part of the station filter. Open [Controls](controls.webp) for loop speed or **Layout & theme**. |
| [Map & colors](https://app.hookecho.io/#goto=KTLX,-97.159,35.38,10.5,2013-05-20T20:31:10Z) | Select [Alerts](colors.webp). Zoom out past 7.35 to see Veil shading return while the outline and label stay visible. |
| [Linked panes](https://app.hookecho.io/#goto=KTLX,-97.48,35.386,10.38,2013-05-20T20:25:30Z) | Select **Prism**. Pin 35.343° N, 97.484° W in [Quad](analysis.webp) and compare all four readings. Reflectivity was sampled at 20:25:28 UTC and velocity at 20:25:43 UTC. |
| [Phone layouts](#phone-layouts) | Switch between five views of Moore in the mobile browser. |
| [Desktop setup](https://app.hookecho.io/?setup) | Choose a layout, theme and location. Choose **Layout** for the [gallery](interfaces.webp) or **Customize** for the [Studio shortcut editor](shortcuts.webp). The editor capture uses the archived KDMX test sweep with fixture timestamps and no basemap. |

| Prism · Wipe | Ascent · Storm profile |
| --- | --- |
| [![A draggable divider separates reflectivity and velocity over Moore](wipe.webp)](wipe.webp) | [![Pinned reflectivity by tilt with a south-to-north cross-section below the map](ascent.webp)](ascent.webp) |
| Move the divider to see the same stretch of road in two products. | Compare the beam heights at the same pin without moving the map. |

The three comparison captures use a 1580 × 926 viewport. The [guide to switching interfaces](../../GUIDE.md#choose-your-workspace) explains how to return to your previous view.

### Phone layouts

[Open setup](https://app.hookecho.io/?setup) in a phone browser to see the [five-layout picker](phone-setup.webp). The captures below use different themes. Tap the HookEcho logo to switch layouts while keeping the map in place.

- [Replay the 3:29 p.m. CDT scan](https://app.hookecho.io/#goto=KTLX,-97.49,35.34,9.9,2013-05-20T20:31:10Z). [Midnight](phone-midnight.webp), [Arc](phone-arc.webp), [Beacon](phone-beacon.webp) and [Reel](phone-reel.webp) show KTLX reflectivity over Moore in a 393 × 852 phone viewport. Compare the player, shortcuts and alert placement.
- [Replay the earlier comparison](https://app.hookecho.io/#goto=KTLX,-97.495,35.355,9.98,2013-05-20T20:25:30Z). Choose [Tandem](phone-tandem.webp) and check both clocks. The radar sampled reflectivity at 3:25:28 p.m. CDT and velocity at 3:25:43 p.m. CDT. The warning polygons belong to the May 20, 2013 archive.

The [native Android screenshots](../../../android/README.md#native-viewer-preview) show first launch and the **Compare** menu in the installed app.

### Inside the Moore storm

The [standalone archive preview](../../VOLUME_VALIDATION.md#run-the-standalone-preview) reads KTLX20130520_202511_V06.gz, a recording of 14 reflectivity tilts from 20:25:11 to 20:29:20 UTC. Select Moore, Oklahoma. The following views use 3× vertical exaggeration. The measured dBZ values and estimated heights above the radar stay the same when you change this setting.

| [Orbit the volume](3d.webp) | [Inspect an east–west slice](volume-slice.webp) |
| --- | --- |
| [![Peak inside the Moore volume](3d.webp)](3d.webp) | [![Slice 3 km south of the center of the Moore volume](volume-slice.webp)](volume-slice.webp) |
| Set **Minimum return** to 35 dBZ. **Find peak** selects 69.5 dBZ at 0.44 km above KTLX, sampled at 20:26:32 UTC. | Select **Slice**, set **North–south position** to 3 km S and lower the minimum to 25 dBZ. **Find peak** selects 67 dBZ at 5.75 km, sampled at 20:29:19 UTC. |

These are different measurements within one scan. Blank cells can indicate gaps in sampling. The highest colored cell cannot establish cloud-top height. Regular public archive playback opens the tilted map and [Storm profile](../../GUIDE.md#check-how-a-storm-changes-with-height).

## Florida and the national map

- [Replay Hurricane Ian](https://app.hookecho.io/#goto=KTBW,-82.225,26.976,7.55,2022-09-28T19:00:00Z) off southwest Florida on September 28, 2022. Choose **Reel** on a phone to step through the KTBW scans.
- Open [HookEcho](https://app.hookecho.io/) and select **National Overview** for the current mosaic. The [1480 × 980 capture](national.webp) shows NOAA MRMS at 00:18 UTC on December 21, 2026, with the 21:00 UTC surface analysis and 18:00 UTC GFS 250 hPa winds from December 20.

### Buffalo, New York · Live viewer capture

In the full web app, center live NEXRAD reflectivity on an area of interest and [open 3D](../../GUIDE.md#explore-a-live-storm-volume). The latest completed volume changes with time. The recorded example below shows KBUF centered on 42.800° N, 78.740° W, with 13 tilts from 00:15:26 to 00:21:38 UTC on December 21, 2026.

[![Live KBUF volume at 1× height with a 35 dBZ minimum and the peak return selected](volume-live.webp)](volume-live.webp)

**Find peak** selected 60.5 dBZ at an estimated 0.21 km above KBUF at 00:16:42 UTC. All three volume images use a 1300 × 880 viewport captured at 1.5× resolution.

## Data and map credits

Archived NEXRAD Level II data came from Unidata. Archived National Weather Service warning polygons came from the Iowa Environmental Mesonet. See [data sources](../../DATA.md) for coverage and timing and [volume validation](../../VOLUME_VALIDATION.md) for sampling checks.

Maps © [OpenMapTiles](https://openmaptiles.org/) © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright).
