[![HookEcho • Open source weather radar • Hurricane Ian off southwest Florida on September 28, 2022. Open the archived KTBW radar.](docs/tour/hookecho.webp)](https://app.hookecho.io/?dock=focus#goto=KTBW,-82.37,26.59,8.68,2022-09-28T18:00:00Z)

<p align="center">
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-setup-x86_64.exe"><img src="docs/tour/download-windows.svg" width="154" alt="Download HookEcho for Windows (EXE · x64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-x86_64.AppImage"><img src="docs/tour/download-linux.svg" width="154" alt="Download HookEcho for Linux (AppImage · x64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-arm64-v8a.apk"><img src="docs/tour/download-android.svg" width="154" alt="Download HookEcho for Android (APK · ARM64)"></a>
  <a href="https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-macos.zip"><img src="docs/tour/download-macos.svg" width="154" alt="Download HookEcho for macOS (Experimental ZIP)"></a>
</p>

<p align="center">
  <strong><a href="https://app.hookecho.io/">Open&nbsp;live&nbsp;radar</a>&nbsp;&nbsp;&nbsp;<a href="docs/tour/README.md">Dallas&nbsp;replay</a> &nbsp; <a href="docs/README.md">Field&nbsp;guide</a>&nbsp;&nbsp;&nbsp;<a href="#get-hookecho">All&nbsp;downloads</a></strong>
</p>

**HookEcho** is free, open-source weather radar for browsers, desktop and Android. Watch recent scans near a saved place, read the warning that covers it, or rewind years of NEXRAD data to study a storm. No account required.

## What’s new

- **More room for radar.** Desktop apps and browsers start in Open sky with the Midnight theme. Use the diagram beside HOOKECHO to switch between [ten layouts](docs/tour/workspace.md). Drag a divider to give the radar more room.
- **Hands on the map.** Right-drag to rotate, pan with **W A S D** and hold **Z** or **X** to zoom. Select **2D** to point north again.
- **On-device voice.** Install the optional English pack, hold **M**, say “velocity” and release. [Voice commands](docs/voice-commands.md) also work inside Storm volume on the web.

[See all changes](CHANGELOG.md) · [View the latest build](https://github.com/d4vid87/hookecho/releases/latest)

## Compare four views of one storm

**Dallas, Texas · October 20, 2019 · 9:28 PM CDT**

Find Plano in all four panes. The top row shows reflectivity and radial velocity. The bottom row shows correlation coefficient and differential reflectivity. Pan or zoom any pane to follow the same spot across all four products.

[![Dallas radar in Quad view with rain intensity and radial velocity above particle similarity and drop shape.](docs/tour/quad.webp)](https://app.hookecho.io/?dock=focus#goto=KFWS,-96.776,32.945,9.55,2019-10-21T02:25:00Z)

[Open the Dallas replay](https://app.hookecho.io/?dock=focus#goto=KFWS,-96.776,32.945,9.55,2019-10-21T02:25:00Z) and choose **Views → Quad**. The [guided replay](docs/tour/README.md#compare-the-clocks) shows how to pin a reading and check why velocity was sampled 20 seconds after reflectivity.

## Cut through the storm in 3D

On the web, open a complete Level II reflectivity scan and choose **3D**. Rotate the volume, lower **Minimum return** to reveal weaker echoes, or draw a line across the map to see a vertical slice.

[![Dallas Storm volume from 14 radar tilts. Two clusters of echoes rise above the Midnight map with a 50 dBZ threshold.](docs/tour/volume.webp)](docs/tour/README.md#cut-through-the-core)

This Dallas volume combines **14 tilts** collected over five minutes. Select an echo and open **Profile** to see which heights the radar actually sampled. [Try the slice tools](docs/tour/README.md#cut-through-the-core) · [How heights are estimated](docs/DATA.md#live-storm-volumes)

## Make the map yours

[![Hurricane Ian on September 28, 2022. The same KTBW scan on Midnight’s black map, Porcelain’s light map and Orbit’s aerial imagery.](docs/tour/maps.webp)](docs/tour/workspace.md#separate-the-map-from-the-radar)

**One scan, three of twelve themes.** Follow the roads around Fort Myers as the background changes. The radar colors stay put. To change those too, search the WxTools collection and choose a separate palette for each product.

[Choose a workspace](https://app.hookecho.io/?setup) · [Rearrange panels](docs/tour/workspace.md#build-a-station-desk) · [Browse radar colors](docs/tour/workspace.md#choose-a-product-palette)

## On your phone

[![Five phone layouts showing the Dallas replay. Midnight with playback, Arc with a shortcut fan, Beacon with places, Reel with a timeline and Tandem with two maps.](docs/tour/pocket.webp)](docs/tour/workspace.md#fit-the-controls-to-your-hand)

Tap the logo to switch layouts. **Midnight** starts with the radar loop. Put three tools within thumb reach in **Arc**, watch saved places in **Beacon**, step through time in **Reel** or stack two products in **Tandem**.

[Full-size phone views](docs/tour/workspace.md#fit-the-controls-to-your-hand) · [Edit touch controls](docs/GUIDE.md#touch-layout) · [Android installation](android/README.md)

## Beyond a single radar

| Task | Where to start |
| --- | --- |
| Watch a route or a place | [Save a location](docs/GUIDE.md#save-and-edit-places), set its radius and [read the full warning](docs/GUIDE.md#read-warning-information). |
| See the regional picture | Open [National](docs/GUIDE.md#see-the-country-or-check-an-outlook) for the MRMS mosaic. Add GOES imagery or compare [forecast models](docs/GUIDE.md#plan-with-forecast-tools). |
| Work in the field | Follow a cell in [Compass](docs/GUIDE.md#field-mode), measure distances and [sketch a track](docs/GUIDE.md#use-map-tools). |
| Present a replay | Prepare shots privately in [Broadcast Mode](docs/BROADCAST_MODE.md) and send the program feed to OBS from a local desk. |

**Check the timestamp.** Radar and warning feeds can lag or have gaps. Keep official weather alerts enabled. The images on this page show historical events. [Scan details and image credits](docs/tour/README.md#capture-record)

## Get HookEcho

[Run in your browser](https://app.hookecho.io/) or try the [lightweight viewer](https://app.hookecho.io/lite/) if your device struggles with the full map.

| Platform | Latest downloads |
| --- | --- |
| Windows · x64 | [Installer](https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-setup-x86_64.exe) · [MSI](https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-x86_64.msi) · [Portable ZIP](https://github.com/d4vid87/hookecho/releases/latest/download/hookecho-windows-x86_64.zip) |
| Linux · x86-64 | [AppImage](https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-x86_64.AppImage) · [Debian / Ubuntu](https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-amd64.deb) |
| Android 10+ · ARM64 | [APK](https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-arm64-v8a.apk) |
| macOS · experimental | [ZIP](https://github.com/d4vid87/hookecho/releases/latest/download/HookEcho-macos.zip) |

[Install and verify](https://hookecho.io/docs/install/) · [SHA256 checksums](https://github.com/d4vid87/hookecho/releases/latest/download/SHA256SUMS) · [Older versions](https://github.com/d4vid87/hookecho/releases) · [Troubleshooting](https://hookecho.io/docs/troubleshooting/)

**Privacy.** No ads or app telemetry. The microphone is optional and voice recognition runs locally. Location searches reach [external providers](docs/DATA.md). Saved places and preferences stay local unless you turn on [sync](docs/sync.md) or share them.

## Build with us

HookEcho’s Rust core powers the radar. The desktop web workspace uses React and FlexLayout. [Build from source](docs/technical-reference.md#install), explore the [architecture](ARCHITECTURE.md) or connect a project through the [local API](docs/local-api.md), [Home Assistant](docs/home-assistant/README.md) or [plugins](docs/plugins.md).

[Report a bug](https://github.com/d4vid87/hookecho/issues/new/choose) · [Discussions](https://github.com/d4vid87/hookecho/discussions) · [Discord](https://discord.gg/VNMW2Gyg4V) · [Contribute](CONTRIBUTING.md) · [Roadmap](ROADMAP.md) · [GPL v3](LICENSE)
