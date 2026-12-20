<h1 align="center">HookEcho</h1>

<p align="center">
  <strong>Follow the rain on your street. Study a storm one scan at a time.</strong><br>
  Free, open-source weather radar for the web, Windows, Linux, Android and experimental macOS.
</p>

<p align="center">
  <a name="get-hookecho"></a>
  <a href="https://app.hookecho.io/"><img src="docs/downloads/live-radar.svg" width="360" alt="Open live radar"></a>
  <a href="https://app.hookecho.io/?setup"><img src="docs/downloads/workspace.svg" width="360" alt="Choose your workspace"></a><br>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-setup-x86_64.exe"><img src="docs/downloads/windows.svg" width="360" alt="Download HookEcho for Windows (EXE, Windows 10+ x64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-x86_64.AppImage"><img src="docs/downloads/linux.svg" width="360" alt="Download HookEcho for Linux (AppImage, x86-64)"></a><br>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-arm64-v8a.apk"><img src="docs/downloads/android.svg" width="360" alt="Download HookEcho for Android (APK, Android 10+ ARM64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-macos.zip"><img src="docs/downloads/macos.svg" width="360" alt="Download HookEcho for macOS (ZIP, Intel, Experimental)"></a>
</p>

<a href="https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/shots/showcase/radar.webp">
    <img src="docs/shots/showcase/radar-loop.webp" width="100%" alt="Archived KTLX radar loop showing a storm moving across Moore, Oklahoma, on May 20, 2013. Red outlines mark tornado warnings.">
  </picture>
</a>

<p align="center">
  <strong>Moore, Oklahoma</strong> &nbsp; · &nbsp; May 20, 2013 &nbsp; · &nbsp; KTLX Level II archive &nbsp; · &nbsp;
  <a href="https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z">Replay this storm →</a>
</p>

## At the radar desk

[![Four synchronized views over Moore with rain intensity, radial velocity, particle similarity and drop shape](docs/shots/showcase/analysis.webp)](https://app.hookecho.io/#goto=KTLX,-97.48,35.386,10.38,2013-05-20T20:25:30Z)

[Open this archived scan](https://app.hookecho.io/#goto=KTLX,-97.48,35.386,10.38,2013-05-20T20:25:30Z), choose **Analysis** and pin a location. The panes move together. Compare each product’s scan time before interpreting the readings.

| Rain intensity · REF | Radial velocity · VEL | Particle similarity · CC | Drop shape · ZDR |
| --- | --- | --- | --- |
| Find the strongest returns in dBZ. | Compare motion toward and away from the radar. | Look for regions where the radar sees a mixture of targets. | Compare horizontal and vertical reflectivity in dB. |

- **Track a cell.** In [Layers](docs/GUIDE.md#follow-a-cell-and-check-its-surroundings), inspect peak dBZ, hail estimates, echo tops and vertically integrated liquid. Follow its motion or use [Map tools](docs/GUIDE.md#use-map-tools) to measure distance and sketch a projected track.
- **Check the surroundings.** Blend radar with visible, infrared or water vapor satellite imagery. Tap surface stations for temperature, dew point, wind, pressure and the original METAR. For tropical systems, compare the center track with wind and surge layers.
- **Test a forecast.** Compare storm trends, dew point, CAPE, helicity and cloud tops. Open a sounding or compare model spread at a pinned point. [Forecast tools guide](https://hookecho.io/docs/forecast-tools/) · [Data and coverage](docs/DATA.md)

> [!IMPORTANT]
> The examples above are recorded weather. For current conditions, check the station and scan age. Data and notifications can be delayed or unavailable. Keep an independent source of official warnings.

## Start with a place

**[Choose your workspace](https://app.hookecho.io/?setup).** New users start with **Sweep** and the **Signal** theme. Pick a location to go live. HookEcho remembers your choices.

Tap the interface name in the top bar or press **I** to explore [seven radar interfaces](docs/GUIDE.md#choose-your-workspace) or select **Original** for Harbor. **Shift+I** returns to the previous interface in this session. **Controls → Layout & theme** has all 27 layouts and 10 themes.

| What do you want to know? | Try this |
| --- | --- |
| Is rain heading my way? | Open **Places**, find a town, address or business and check the pin. Choose **Reflectivity** from the legend and tap **Play**. [Follow a location](docs/GUIDE.md#watch-a-storm-near-a-place) |
| Does that warning cover my family? | Save Home, Work or a custom place. Set a radius for each, then tap the polygon for the affected area, timing and official instructions. [Read a bulletin](docs/GUIDE.md#read-warning-information) |
| When can I get outside? | Open **Forecast tools → Local forecast → Plan**. Pick how long you need and set limits for rain, temperature and gusts. [Plan a window](https://hookecho.io/docs/forecast-tools/) |

<p align="center">
  <a href="https://app.hookecho.io/?setup"><img src="docs/shots/showcase/workspace.webp" width="23%" alt="Workspace picker showing Harbor and Signal"></a>
  <a href="docs/GUIDE.md#save-and-edit-places"><img src="docs/shots/showcase/places.webp" width="23%" alt="Places offers search, GPS and a pin at the map center"></a>
  <a href="docs/GUIDE.md#follow-a-cell-and-check-its-surroundings"><img src="docs/shots/showcase/layers.webp" width="23%" alt="Mobile Layers menu over the Moore storm"></a>
  <a href="https://app.hookecho.io/#goto=KTBW,-82.225,26.976,7.55,2022-09-28T19:00:00Z"><img src="docs/shots/showcase/hurricane.webp" width="23%" alt="Hurricane Ian’s eyewall reaches southwest Florida on September 28, 2022"></a>
</p>

<p align="center">
  <a href="https://hookecho.io/docs/on-your-phone/">Using a phone</a> &nbsp; · &nbsp;
  <a href="https://app.hookecho.io/#goto=KTBW,-82.225,26.976,7.55,2022-09-28T19:00:00Z">Replay Hurricane Ian</a> &nbsp; · &nbsp;
  <a href="docs/shots/showcase/README.md">All captures and sources</a><br>
  <sub>Maps © <a href="https://openmaptiles.org/">OpenMapTiles</a> © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap contributors</a></sub>
</p>

## From a national view to a single storm

<table>
<tr>
<td width="50%"><a href="docs/shots/showcase/national.webp"><img src="docs/shots/showcase/national.webp" alt="National radar, surface fronts and jet stream winds over North America on December 16, 2026"></a></td>
<td width="50%">
<h3>Where is the weather developing?</h3>
<p><b>National Overview</b> starts with the MRMS mosaic. Compare rain bands with fronts, pressure centers and jet stream winds. Switch to the HRRR forecast to see how a model expects the pattern to evolve.</p>
<p>For a closer look, choose a nearby station. <b>Radar</b> starts with just that site. Tap <b>MRMS</b> to add the mosaic.</p>
</td>
</tr>
<tr>
<td><a href="docs/shots/showcase/warning.webp"><img src="docs/shots/showcase/warning.webp" alt="Archived tornado warning and storm history beside the Moore radar scan"></a></td>
<td>
<h3>What changed in the warning?</h3>
<p>Tap a warning, watch or advisory to read the official bulletin beside the map. Special Weather Statements lead with the weather they describe. Use <b>Read aloud</b> to hear the bulletin.</p>
<p><a href="docs/shots/showcase/colors.webp">Map &amp; colors → Alerts</a> offers eleven styles. Adjust the fill and its fade-out zoom while keeping outlines and labels visible.</p>
</td>
</tr>
<tr>
<td><a href="docs/shots/showcase/3d.webp"><img src="docs/shots/showcase/3d.webp" alt="A tilted view of the Moore supercell with raised reflectivity peaks and camera controls"></a></td>
<td>
<h3>How does the storm change with height?</h3>
<p>Center live NEXRAD <b>Rain</b> on a storm and tap <b>3D</b> in the web app. Orbit the latest Level II volume, cut a slice and inspect the gate behind each return. Heights are estimates above the radar. On the tilted map, optional intensity peaks show the strength of a single sweep.</p>
<p><a href="docs/GUIDE.md#check-how-a-storm-changes-with-height">Read a storm profile →</a></p>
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
