<h1 align="center"><img src="crates/hookecho/data/mark.png" width="32" height="32" alt=""> HookEcho</h1>

<p align="center">
  <strong>Follow rain near home. Switch to four linked maps. Look inside a storm in 3D.</strong><br>
  Free, open-source weather radar for the web, Windows, Linux, Android and experimental macOS.
</p>

<p align="center">
  <a name="get-hookecho"></a>
  <a href="https://app.hookecho.io/"><img src="docs/downloads/live-radar.svg" width="360" alt="Open live radar"></a>
  <a href="https://app.hookecho.io/?setup"><img src="docs/downloads/workspace.svg" width="360" alt="Choose a workspace from Station console on desktop, 5 phone layouts and 12 themes"></a><br>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-setup-x86_64.exe"><img src="docs/downloads/windows.svg" width="360" alt="Download HookEcho for Windows (EXE, Windows 10+ x64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-x86_64.AppImage"><img src="docs/downloads/linux.svg" width="360" alt="Download HookEcho for Linux (AppImage, x86-64)"></a><br>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-arm64-v8a.apk"><img src="docs/downloads/android.svg" width="360" alt="Download HookEcho for Android (APK, Android 10+ ARM64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-macos.zip"><img src="docs/downloads/macos.svg" width="360" alt="Download HookEcho for macOS (ZIP, Intel, Experimental)"></a>
</p>

<a href="https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/shots/showcase/radar.webp">
    <img src="docs/shots/showcase/radar-loop.webp" width="100%" alt="Sweep plays 11 archived KTLX scans across Moore, Oklahoma. Red outlines mark the changing tornado warning area.">
  </picture>
</a>

<p align="center">
  <strong>Moore, Oklahoma</strong> &nbsp; · &nbsp; May 20, 2013 &nbsp; · &nbsp; 11 KTLX scans in Sweep &nbsp; · &nbsp;
  <a href="https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z">Replay this storm →</a>
</p>

## At the radar desk

[![Prism in Quad mode with one point pinned across reflectivity, velocity, correlation coefficient and differential reflectivity over Moore](docs/shots/showcase/analysis.webp)](https://app.hookecho.io/#goto=KTLX,-97.48,35.386,10.38,2013-05-20T20:25:30Z)

[Open the Moore scan](https://app.hookecho.io/#goto=KTLX,-97.48,35.386,10.38,2013-05-20T20:25:30Z), choose **Quad**. Pin a point in **Quad Pane** to read four measurements at the same location. The maps move together, but the radar samples them seconds apart. Here, the radar sampled velocity **14.7 seconds after** reflectivity.

| Rain intensity · REF | Radial velocity · VEL | Particle similarity · CC | Drop shape · ZDR |
| --- | --- | --- | --- |
| Find the strongest returns in dBZ. | Compare motion toward and away from the radar. | Look for regions where the radar sees a mixture of targets. | Compare horizontal and vertical reflectivity in dB. |

- **Compare two views.** Choose **Dual** to line up rain intensity and radial velocity at the same location.
- **Track a cell.** In [Layers](docs/GUIDE.md#follow-a-cell-and-check-its-surroundings), inspect peak dBZ, hail estimates, echo tops and vertically integrated liquid. Follow its motion or use [Map tools](docs/GUIDE.md#use-map-tools) to measure distance and sketch a projected track.
- **Check the surroundings.** Blend radar with visible, infrared or water vapor satellite imagery. Tap surface stations for temperature, dew point, wind, pressure and the original METAR. For tropical systems, compare the center track with wind and surge layers.
- **Prepare a broadcast.** On desktop, [Broadcast Mode](docs/BROADCAST_MODE.md) opens in **Presenter** with a large private Preview and output disarmed. Compare scans, draw on Preview, cue saved shots from Rundown and send Program to local OBS. Switch to Director for equal monitors. Use [Edit layout](docs/BROADCAST_MODE.md#customize-the-broadcast-desk) to save a different arrangement for each view or restore Midnight. Regular radar and Field Mode stay independent.
- **Test a forecast.** Compare storm trends, dew point, CAPE, helicity and cloud tops. Open a sounding or compare model spread at a pinned point. [Forecast tools guide](https://hookecho.io/docs/forecast-tools/) · [Data and coverage](docs/DATA.md)

> [!IMPORTANT]
> The examples above are recorded weather. For current conditions, check the station and scan age. Data and notifications can be delayed or unavailable. Keep an independent source of official warnings.

## Start with a place

**[Choose a layout and location](https://app.hookecho.io/?setup)** to start the local radar loop automatically. The desktop web app starts in **Station console**. Choose a product on the left, then open **Palettes** to [change its colors](docs/GUIDE.md#change-the-map-and-radar-colors). Browse the [ten radar templates](docs/GUIDE.md#dock-radar-panels) or choose **[Edit layout](docs/GUIDE.md#edit-a-radar-workspace)** to move and resize panels. On desktop, press **E** to open the editor. Choose from [12 map themes](docs/GUIDE.md#change-the-map-and-radar-colors) on desktop or mobile. **Midnight** is the default.

On station radar, choose **[Voice](docs/voice-commands.md)** to install the optional English pack. Hold **M** or the mic, say “velocity” and release. Products and views switch immediately. Try “dual view”, “3D” or “save this place as School”. Review the coordinates before saving. Use **W A S D** to pan the map. Tap **Z** to zoom in or **X** to zoom out. Hold either key to keep zooming. Say “zoom in” or “zoom out” for one level, or add “all the way” to reach the limit. Recognition runs on your device.

In [Storm volume on the web](docs/voice-commands.md#storm-volume-on-the-web), use the same pack and shortcut. Try “top view”, “draw a slice” or “show profile”. Volume product changes leave the map product alone.

### On your phone

Tap the **HookEcho logo** at the top left to switch layouts without moving the map. In **Midnight**, tap **Rain intensity** to change products, drag the timeline to review a scan or tap **Compare** for two or four linked maps.

<table>
<tr>
<td width="33%" align="center" valign="top">
  <a href="docs/shots/showcase/phone-setup.webp"><img src="docs/shots/showcase/phone-setup.webp" width="100%" alt="Phone setup with Midnight selected and all five layouts visible"></a><br>
  <strong>Setup</strong><br><sub>Pick your layout</sub>
</td>
<td width="33%" align="center" valign="top">
  <a href="docs/shots/showcase/phone-midnight.webp"><img src="docs/shots/showcase/phone-midnight.webp" width="100%" alt="Midnight displays the Moore radar loop above Layers, Models, Compare and More"></a><br>
  <strong>Midnight</strong><br><sub>Everyday radar</sub>
</td>
<td width="33%" align="center" valign="top">
  <a href="docs/shots/showcase/phone-arc.webp"><img src="docs/shots/showcase/phone-arc.webp" width="100%" alt="Arc with the one-handed fan open to Layers, Models and 3D view"></a><br>
  <strong>Arc</strong><br><sub>One-handed controls</sub>
</td>
</tr>
<tr>
<td align="center" valign="top">
  <a href="docs/shots/showcase/phone-beacon.webp"><img src="docs/shots/showcase/phone-beacon.webp" width="100%" alt="Beacon in a light theme with Places above the map and an alert card and Radius below"></a><br>
  <strong>Beacon</strong><br><sub>Places and alerts</sub>
</td>
<td align="center" valign="top">
  <a href="docs/shots/showcase/phone-reel.webp"><img src="docs/shots/showcase/phone-reel.webp" width="100%" alt="Reel with the 3:29 PM CDT scan selected and Radar and Forecast tabs above the map"></a><br>
  <strong>Reel</strong><br><sub>Radar and forecast loops</sub>
</td>
<td align="center" valign="top">
  <a href="docs/shots/showcase/phone-tandem.webp"><img src="docs/shots/showcase/phone-tandem.webp" width="100%" alt="Tandem links reflectivity above velocity over Moore, each with its own scan time and color scale"></a><br>
  <strong>Tandem</strong><br><sub>Linked comparisons</sub>
</td>
</tr>
</table>

[Replay Moore on your phone](https://app.hookecho.io/#goto=KTLX,-97.49,35.34,9.9,2013-05-20T20:31:10Z) to try the layouts above. The maps show **archived radar and warnings from May 20, 2013**. Rotate your phone in **Tandem** to compare rain and wind side by side.

Use **More → Edit shortcuts** to pick three tools for each layout. **More → Set up workspace** changes your layout or starting location. [Phone controls](docs/GUIDE.md#phone-interfaces) · [Android setup](android/README.md#native-viewer-preview)

### On larger screens

In **Inset**, choose the product below the station code, beside the radar source and tilt. Read the units and colors on the right edge of the map. Hover or drag along the scale for an exact value. Use the timeline below the map to step, play or restart the loop.

The **Clearline** toolbar keeps **Radar**, **National**, **Dual** and **Quad** one click away. Use the crosshair to center the map, **Replay** to explore a past storm and **Archive** to return to live radar. Hide or show the shortcut row with the arrow at the far right. Choose [Customize](docs/GUIDE.md#customize-the-top-bar) or press **T** to change your pins. **Settings → Layout & theme** lets you change the theme and starting location.

### Everyday checks

| What do you want to know? | Try this |
| --- | --- |
| Is rain heading my way? | Open **Places** under **More** in Midnight or on the top bar in Inset. Find a town, address or business. Check the pin and tap **Play** on rain intensity. [Follow a location](docs/GUIDE.md#watch-a-storm-near-a-place) |
| Does that warning cover my family? | Save Home, Work or a custom place. Set a radius for each, then tap the polygon for the affected area, timing and official instructions. [Read a bulletin](docs/GUIDE.md#read-warning-information) |
| When can I get outside? | Open **Forecast tools → Local forecast → Plan**. Pick how long you need and set limits for rain, temperature and gusts. [Plan a window](https://hookecho.io/docs/forecast-tools/) |

<p align="center">
  <a href="https://hookecho.io/docs/on-your-phone/">Using a phone</a> &nbsp; · &nbsp;
  <a href="https://app.hookecho.io/#goto=KTBW,-82.225,26.976,7.55,2022-09-28T19:00:00Z">Replay Hurricane Ian</a> &nbsp; · &nbsp;
  <a href="docs/shots/showcase/README.md">All captures and sources</a><br>
  <sub>Maps © <a href="https://openmaptiles.org/">OpenMapTiles</a> © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap contributors</a></sub>
</p>

## From a national view to a single storm

<table>
<tr>
<td width="50%"><a href="docs/shots/showcase/national.webp"><img src="docs/shots/showcase/national.webp" alt="National MRMS radar mosaic with surface fronts, pressure centers and jet stream winds"></a></td>
<td width="50%">
<h3>Where is the weather developing?</h3>
<p><b>National Overview</b> starts with the MRMS mosaic. Compare rain bands with fronts, pressure centers and jet stream winds. On desktop web, choose HRRR, Euro, GFS, RRFS, GEFS or EPS to start a reflectivity loop. Euro, GEFS and EPS show estimated surface reflectivity.</p>
<p>For a closer look, choose a nearby station. <b>Radar</b> starts with just that site. Tap <b>MRMS</b> to add the mosaic.</p>
</td>
</tr>
<tr>
<td><a href="docs/shots/showcase/warning.webp"><img src="docs/shots/showcase/warning.webp" alt="Archived tornado warning and storm history beside the Moore radar scan"></a></td>
<td>
<h3>What changed in the warning?</h3>
<p>Tap a warning, watch or advisory to read the official bulletin beside the map. In the Moore replay, open <b>Storm history</b> to compare four warning updates as the storm crossed town.</p>
<p><a href="docs/shots/showcase/colors.webp">Map &amp; colors → Alerts</a> offers eleven styles. Adjust the fill and its fade-out zoom while keeping outlines and labels visible.</p>
</td>
</tr>
<tr>
<td>
<a href="docs/shots/showcase/3d.webp"><img src="docs/shots/showcase/3d.webp" alt="Moore archive preview with the strongest return selected inside a 14-tilt Level II radar volume"></a>
<a href="docs/shots/showcase/volume-slice.webp"><img src="docs/shots/showcase/volume-slice.webp" alt="East–west slice through the same storm, with a 67 dBZ return sampled 5.75 km above the radar"></a>
</td>
<td>
<h3>How does the storm change with height?</h3>
<p>In the <a href="https://app.hookecho.io/">web app</a>, center a storm on live NEXRAD <b>Reflectivity</b> and tap <b>3D</b>. Orbit the latest completed Level II volume. Use <b>Find peak</b> to see a strong return hidden inside the storm, then move a <b>Slice</b> through it.</p>
<p><b>Moore, May 20, 2013.</b> These two views come from the <a href="docs/VOLUME_VALIDATION.md#interactive-archive-preview">separate archive preview</a>. The strongest return across 14 tilts was 69.5 dBZ just 0.44 km above the radar. In the slice 3 km south of center, a 67 dBZ return sits at 5.75 km. Heights are estimates, and each sample has its own time.</p>
<p>During regular replay or in an installed app, use <b>Storm profile</b> to check heights. Optional peaks on the tilted map show the strength of a single sweep.</p>
<p><a href="docs/GUIDE.md#explore-a-live-storm-volume">Explore a live volume →</a> · <a href="docs/GUIDE.md#check-how-a-storm-changes-with-height">Read a profile →</a></p>
</td>
</tr>
</table>

## Build and connect

[Architecture](ARCHITECTURE.md) · [Build from source](docs/technical-reference.md) · [Android](android/README.md) · [Local API](docs/local-api.md) · [Home Assistant](docs/home-assistant/README.md) · [Plugins](docs/plugins.md)

Found a problem? [Open an issue](https://github.com/d4vid87/hookecho/issues/new) with your platform, station and scan time. Remove private locations before sharing screenshots.

[Contributing](CONTRIBUTING.md) · [Roadmap](ROADMAP.md) · [Discussions](https://github.com/d4vid87/hookecho/discussions) · [Discord](https://discord.gg/VNMW2Gyg4V) · [GNU GPL v3](LICENSE)

---

<p align="center">
  <a href="https://app.hookecho.io/lite/">Lightweight viewer</a> &nbsp; · &nbsp;
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-x86_64.msi">Windows MSI</a> &nbsp; · &nbsp;
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/hookecho-windows-x86_64.zip">Windows portable ZIP</a> &nbsp; · &nbsp;
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-amd64.deb">Debian / Ubuntu DEB</a><br>
  <a href="docs/README.md">Field guide</a> &nbsp; · &nbsp;
  <a href="CHANGELOG.md">What’s new</a> &nbsp; · &nbsp;
  <a href="https://hookecho.io/docs/install/">Install and verify</a> &nbsp; · &nbsp;
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/SHA256SUMS">SHA256SUMS</a> &nbsp; · &nbsp;
  <a href="https://hookecho.io/docs/troubleshooting/">Troubleshooting</a> &nbsp; · &nbsp;
  <a href="https://github.com/d4vid87/hookecho/releases">Older builds</a>
</p>

<p align="center">
  <strong>Privacy</strong> &nbsp; · &nbsp; No account, ads or app telemetry. <a href="docs/DATA.md">Search providers</a> receive location queries.<br>
  Places and preferences stay on your device unless you enable sharing or <a href="docs/sync.md">sync</a>.
</p>
