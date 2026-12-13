<p align="center"><img src="assets/brand/hookecho-logo.png" alt="HookEcho" width="300"></p>

# HookEcho

**Free, open-source weather radar for the web, desktop, and Android.**

Open live radar, see whether a warning covers your location, and follow the storm across the map. Switch radar sites directly on the map, see the country in National Overview, or compare four linked products in Analysis.

No account. No ads. No API key. Free and open source.

[Open live radar](https://app.hookecho.io/) · [Download the app](https://github.com/d4vid87/hookecho/releases) · [What's new](https://hookecho.io/changelog/) · [Visit the website](https://hookecho.io/) · [Get help](https://github.com/d4vid87/hookecho/issues)

![HookEcho radar with warning polygons in the May 20, 2013 Moore replay](site/public/shots/hookecho-radar.webp)

*The current browser interface shown over archived KTLX radar.*

[Watch a short playback of this archived scan sequence](site/public/showcase/moore-2013-single.mp4)

[Watch the Moore tornado radar replay](https://hookecho.io/watch/moore-2013/) · [Try four radar lessons](https://hookecho.io/storms/#radar-lessons) · [Follow HookEcho updates and RSS](https://hookecho.io/updates/)

[![Open the latest HookEcho historical radar replay](https://hookecho.io/replay-card.jpg)](https://hookecho.io/go/replay/card)

For Home Assistant weather displays and automations, [follow StormDesk](https://mystormdesk.com/updates/).

## Start here

1. [Open live radar](https://app.hookecho.io/). Tap **Places** on the bottom toolbar to use your position, pick a saved place, or search for a U.S. street address, town, or ZIP code.
2. Use **Rain** or **Velocity** to change the radar product. Tap a station marker to switch radars, or open **Controls → Radar sites**.
3. Tap **Warnings** or select a warning on the map. If a warning covers your location, tap its banner for the local expiration time and the storm motion reported in the bulletin.
4. Open **Controls** to change the live frame count and playback speed. **Settings → Playback** also lets you set a time window and hold the newest scan. Choose **Go live** to return from a replay.

## What you can do

### Local radar

The newest scan appears first. Once the other scans load, live radar loops up to six frames at 10 frames per second and holds the newest scan for two seconds by default. The status shows the scan time and age. A live scan older than 15 minutes gives way to **Waiting for fresh radar**.

On live NEXRAD radar, **Source** and **Tilt** share one button just to the right of **Controls**. Choose **Auto**, **Level II**, or **Level III** under **Source**. Auto starts with Level III and switches to Level II when you zoom in and a volume is ready. Tap an available angle under **Tilt**. On desktop, hold **Shift** and drag to frame an area.

To save a place, open **Places** on the bottom toolbar and choose **Use my location**, **Pin map center**, or **Save** on an address result. Choose a label and tap **Save place**. You can also open **Places** from **Controls → Find a location**.

Tap **Map & colors** on the bottom toolbar or open **Controls → Map & colors**. Tap a background map or a color strip for **Rain** or **Velocity**. To restore the original colors, choose **Classic GRLevelX** for Rain or **Default** for Velocity.

![Map & colors showing rain color options beside the archived KTLX radar scan](site/public/shots/hookecho-map-colors.jpg)

### National Overview and SPC outlooks

Choose **Controls → National Overview** for the national MRMS radar mosaic with active tornado and severe thunderstorm warnings, surface highs and lows, fronts, and troughs. Tap a warning to open it on local radar. The **MRMS** button also toggles the mosaic on the local map.

![National Overview with MRMS and surface analysis](site/public/shots/hookecho-national.webp)

Tap **SPC** to show the official convective outlook. Open the day menu next to it and choose **Day 1**, **Day 2**, or **Day 3**. The checkmark shows which day is active. Tap **SPC** again to hide it. Reopening it restores the last day selected in that session.

![The SPC outlook picker showing Day 1, Day 2, and Day 3](site/public/shots/hookecho-spc-outlook.webp)

### Four-pane Analysis

Choose **Controls → Analysis** for linked reflectivity, velocity, correlation coefficient, and differential reflectivity. Pan or zoom any pane to move all four together. Play the loop or step through linked scans. Open **Controls** for products, radar tools, and MRMS estimated hail size and rotation tracks. Choose an elevation under **Tilt** on the main toolbar.

![Four linked radar products shown over the archived Moore storm](site/public/shots/hookecho-analysis.webp)

### Warnings and bulletins

**Warnings** opens official warning information. The bulletin shows the affected area, timing, available impacts, and source text. Map Margin sits beside the map on desktop and opens as a sheet on phones. When the bulletin omits storm motion, the local view says **Storm motion not reported** and leaves the motion arrow off.

![Map Margin showing the affected counties and timing for an archived tornado warning](site/public/shots/hookecho-warning.webp)

### On your phone

On phones, the tools occupy the top row of the bottom toolbar. The row below holds playback and radar products. Install it from your browser's **Add to Home Screen** or **Install app** option, or download the native Android build.

<img src="site/public/shots/hookecho-mobile.webp" alt="HookEcho radar and controls in a mobile browser" width="285">
<img src="site/public/shots/hookecho-mobile-location.webp" alt="Find a location in HookEcho on a mobile browser" width="285">

[Phone instructions](https://hookecho.io/docs/on-your-phone/) · [Android build guide](android/README.md)

## Install the app

Open the [releases page](https://github.com/d4vid87/hookecho/releases), then choose the
file for your device.

| Your device | File to choose | What to do |
|---|---|---|
| Windows 10 or 11 | `HookEcho-setup-x86_64.exe` | Open the file and follow the installer. |
| Ubuntu or Debian Linux | `HookEcho-amd64.deb` | Double-click the file, or use the short command below. |
| Other 64-bit Linux computers | `HookEcho-x86_64.AppImage` | Make the file runnable, then open it. |
| Android 10 or newer | `HookEcho-arm64-v8a.apk` | Open the file and allow installation from your browser or Files app when asked. |
| Mac | `HookEcho-macos.zip` | Unzip it and open HookEcho. The Mac version is still experimental. |

For Ubuntu or Debian:

```sh
sudo apt install ./HookEcho-amd64.deb
```

For the AppImage:

```sh
chmod +x HookEcho-x86_64.AppImage
./HookEcho-x86_64.AppImage
```

Windows or Mac may warn that HookEcho is from an unknown developer. On Windows, choose **More
info → Run anyway**. On Mac, open **System Settings → Privacy & Security → Open Anyway**.

HookEcho 0.12.0 is the main release. Please [report anything that does not work](https://github.com/d4vid87/hookecho/issues/new).

## Alerts

HookEcho can show whether a warning polygon covers your current location, Home or a saved place. If location access is unavailable, use Home or search for a U.S. street address, town, or ZIP code. Open the warning for official instructions and local expiration. Native Android also offers opt-in background alerts and a home-screen alert widget. Delivery depends on device and network conditions.

## Privacy

HookEcho has no user accounts, ads, or app tracking. Radar, forecasts, and warnings come from
public weather services. Location search sends your query to the U.S. Census Geocoder or
OpenStreetMap Nominatim. Saved places and preferences stay on your device unless you connect a
syncing or alert service.

## Need help?

- If the map chose the wrong area, open **Places** or choose a different radar site.
- If radar looks old, check the scan age in the upper-left status. Choose **Go live** if you are viewing an archive.
- If an outlook looks empty, check the selected SPC day and any message from SPC. Some days have no outlook polygons.
- If location access was blocked, search manually or choose Home.
- If the installed app will not open, try the browser version first, then report your device and operating system.

Questions are welcome in [GitHub Issues](https://github.com/d4vid87/hookecho/issues) or on
[Discord](https://discord.gg/VNMW2Gyg4V).

## For technical users

The [technical reference](docs/technical-reference.md) covers advanced radar products, data
sources, workspaces, remote control, Home Assistant, MQTT, plugins, command-line options,
development, and testing.

- [User guide](docs/GUIDE.md)
- [Radar and Analyst interface](docs/INTERFACE.md)
- [Weather-data guide](docs/DATA.md)
- [Plugin guide](docs/plugins.md)
- [Sync guide](docs/sync.md)
- [Contributing](CONTRIBUTING.md)
- [Project roadmap](ROADMAP.md)

## License

HookEcho is free and open source under the [GNU GPL v3](LICENSE).
