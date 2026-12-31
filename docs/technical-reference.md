# HookEcho technical reference

[Documentation](README.md) · [Default viewer](GUIDE.md) · [Data sources](DATA.md) · [Release history](../CHANGELOG.md)

This reference covers the 0.13.0 source tree. Start with the [interface guide](INTERFACE.md) for the controls included in a standard installation. The [optional full workbench](#optional-full-workbench) adds specialist tools and integrations.

| Need | Go to |
| --- | --- |
| Choose a build | [Install](#install) · [Browser](#in-a-browser) · [Android](#native-android) |
| Inspect a storm | [Live 3D](#live-storm-volume) · [Workbench walkthrough](#walkthrough) · [Radar products](#products-computed-from-the-volume-itself) · [Keyboard](#keyboard) |
| Automate output | [Headless commands](#without-opening-the-app) · [Local service](#as-a-service) · [HTTP API](local-api.md) |
| Integrate | [Home Assistant](#in-home-assistant) · [MQTT](#over-mqtt) · [Extensions](#extending-it) · [Deep links](#deep-links) |
| Contribute | [Repository layout](#repository-layout) · [Verification](#verification) · [Device checks](device-release-checks.md) |

<a id="screenshots"></a>

See [the case files and UTC scan times](tour/README.md#capture-record) to reproduce the examples.

## Install

Use the [latest published release](https://github.com/d4vid87/hookecho/releases/latest). Match your download to `SHA256SUMS` from the same build. See the [installation guide](https://hookecho.io/docs/install/) for verification commands and update steps.

| Platform | Package | Notes |
| --- | --- | --- |
| Linux x86-64 | `HookEcho-x86_64.AppImage` | glibc 2.35 or newer. Run `chmod +x HookEcho-x86_64.AppImage` before launch. The package includes ALSA and the offline English voice. |
| Debian / Ubuntu | `HookEcho-amd64.deb` | Run `sudo apt install ./HookEcho-amd64.deb` for a menu entry and icon. |
| Windows x86-64 | `HookEcho-setup-x86_64.exe`, `HookEcho-x86_64.msi` or `hookecho-windows-x86_64.zip` | Use the setup wizard, deploy the MSI or extract the ZIP and run `hookecho.exe`. |
| Android 10+ arm64 | `HookEcho-arm64-v8a.apk` | Install on device or use `adb install -r HookEcho-arm64-v8a.apk`. See the [Android build guide](../android/README.md). |
| macOS (experimental) | `HookEcho-macos.zip` | Ad-hoc signed. For a source installation use `brew install --HEAD d4vid87/hookecho/hookecho`. |

From a source checkout, run `cargo run --release -p hookecho`. Linux builds require development headers for ALSA, Wayland and GTK. Check the [CI workflow](../.github/workflows/ci.yml) for the package list. For a native binary, `hookecho --version` reports the revision, channel and build date. Both `--version` and `--help` work without a display.

Packaging definitions live under [Flatpak](../packaging/flatpak), [Snap](../snap/snapcraft.yaml), [Homebrew](../packaging/homebrew), [winget](../packaging/winget) and the [AUR](../packaging/aur).

Main builds use `build-<commit>` release tags. Publication depends on CI and successful platform packaging. A complete build can become GitHub Latest while newer commits are still being tested. Rerunning an older main build cannot displace a newer release. Use the release’s commit to identify the version you tested. Container tags include `:latest` and `:sha-<commit>`.

## The interface

On desktop web, the first-run defaults are **Open sky** and the **Midnight** theme. [Layout map](tour/workspace.md) switches among ten docked templates. The pencil opens the panel editor, the paint palette changes the theme and the swatches control the radar colors. All twelve themes share a road renderer.

[Phones](#on-your-phone) start in the **Midnight** layout. Native desktop starts with **Open sky** and **Midnight**. The native layout picker uses the same [ten template definitions](../crates/hookecho/data/radar-layouts.json) as the web app. It renders them with egui and also offers **Inset** and saved layouts. For controls in other interfaces, see the [user guide](GUIDE.md#desktop-interfaces).

- **Follow a point.** In **Sweep**, tap an empty spot on the map. Switch to **Pulse** to scrub through recent reflectivity at the pin or **Ascent** to compare Level II elevations. **Prism** opens four linked products and offers a draggable **Wipe** comparison.
- **Choose shortcuts.** Use [Customize](GUIDE.md#customize-the-top-bar) or press **T** to pin and reorder up to nine shortcuts in Clearline, including **Field mode**. Unpinned tools stay in **More**.
- **[Compass](GUIDE.md#field-mode)** uses the active station’s Level III tracking scans, independently of the Storms overlay toggle. It selects strong cells above 50 dBZ from the preceding 15 minutes of scan time. The direction of travel is already decoded. Estimates advance the center at constant speed along a great circle for 5, 10 or 15 minutes from the observation, subject to the track quality and age filters. A lost selection cannot silently attach to a different cell. Watch and Route use the displayed warning frame and exclude expired polygons. Route entry time is proportional to distance on the first provider route.
- **Check a scan.** Tap the station code to change sites. The card gives the displayed scan’s time and source. On live NEXRAD, **Auto** typically starts with Level III and prepares Level II as you zoom in. Use **Source** and **Tilt** on the station card to select a source and elevation. Analysis defaults to Level II.
- **Play a loop.** In Sweep, use the player beside the product legend. Adjust **Loop length** and **Speed** in **Controls**. For a timed window or a different pause on the newest scan, open **Controls → Settings → Playback**.
- **Adjust the display.** On Reflectivity, tap the station’s **Display filter** scale to change the cutoff. **Map & colors** also controls palettes, the basemap, site marker and alert styling. **Settings → Display** adjusts radar edges, opacity and motion.
- **Add context.** Open **Places** for saved locations, **Layers** for station plots, satellite imagery, tracks and tropical guidance, or **Forecast tools** for point forecasts, model comparisons and briefings.

### Live storm volume

In the [full web app](https://app.hookecho.io/), center a storm on a single, flat
**Radar** map showing live NEXRAD **Reflectivity**. Choose **3D** to inspect the
latest completed Level II volume. Its clock can trail the partial sweeps on the
map. The viewer checks for a new file every minute while visible.

**Lit volume** is the default view. **Peak** locates the strongest measured return in the 80 × 80 km window.
**Slice** shows a west-to-east section through the selection. Check **Ray time**
for the measurement time and **Source ray** for beam depth. Each 500 m grid cell
retains its strongest gate. Heights are estimates above the radar. Gaps between
beams can leave cells empty, and the highest colored cell cannot establish cloud
height. See [volume controls](INTERFACE.md#live-storm-volume-controls) and
[validation results](VOLUME_VALIDATION.md#live-3d).

Choose **Map** to return to the tilted map. Pan and reopen **Volume**
to move the window. During replay, **3D** opens the selected complete Level II
file. Partial sweeps and linked comparisons stay on the tilted map.
Native apps call this **Tilt**.
Optional intensity peaks show the strength of a single sweep. For heights at a
point, use [Profile](GUIDE.md#check-how-a-storm-changes-with-height) on
Level II Reflectivity.

### Optional full workbench

Developers can run the full workbench with `cargo run --release -p hookecho --no-default-features`
or build that interface for the browser with `HOOKECHO_LIGHTWEIGHT=0 scripts/web/build.sh`.
The workbench guides below cover features outside the default
viewer, including legacy layouts, environment overlays, chase tools, and their
integrations. The [workbench interface reference](INTERFACE.md#optional-full-workbench)
describes its menus.

## Walkthrough

These workflows describe the optional full workbench.

### Watching a storm

All six Level 2 moments on a GPU polar pipeline, with VCP-aware tilt selection,
velocity dealiasing, storm-relative velocity, and GRLevelX `.pal` color tables.
Reflectivity shows storm structure. Adjacent strong inbound and outbound velocity
can reveal rotation. Radar alone cannot confirm a tornado on the ground.

Split the window into four panes and give each one its own product, cameras
linked — reflectivity, velocity, correlation coefficient and differential
reflectivity on the same storm. Check the acquisition offset in each pane. One action does the same
trick with four tilts instead, so you can see how a storm leans with height.
Cross-sections slice it vertically in any product — click two points and you get
the storm in profile, core and overhang and all.

The archive reaches back to June 1991 where scans are available. See the [radar
replay library](https://hookecho.io/storms/) for examples.

And because the archive is there, you can ask how the warnings did. The
verification lab scores an office's warnings for a day against the storm reports
that came in — POD, FAR, CSI, lead times, and the individual rows behind them,
including the reports nobody warned for (the red dots on the map). The
arbitration is the Iowa Environmental Mesonet's, so the numbers agree with the
published ones instead of being a private opinion.

### Deciding which storm matters

Every tracked cell in one sortable table — hail size, tops, VIL, rotation flags —
and clicking a row flies you there. Alongside it, an active-alerts panel sorted
worst-first, with clickable NWS bulletins and parsed storm-motion vectors. Scrub
into the archive and the panel fills with the warnings that were actually in
force at that moment.

### Looking ahead

HRRR future radar rides the timeline's forecast tail, so scrubbing past the
present keeps going into the model. It is labeled the whole time it is on —
model output should never be mistaken for something a radar actually saw.

Any point on the map gives you the plain NWS forecast for that spot, and the WPC
surface analysis draws the national weather map — fronts with their proper pips,
highs and lows with pressures.

Also on the forecast tail: **rotation tracks** (HRRR max updraft-helicity swaths
— where storms are forecast to rotate, accumulated across the hours you scrub
to) and near-surface **wildfire smoke**.

### The national picture

Every radar in the country stitched into one mosaic, updated every couple of
minutes — the view for "what's happening everywhere" rather than "what's
happening here" — plus rainfall accumulated over the last hour or day.

There is also a **multi-radar mosaic** built the other way round: instead of a
national 1 km product, every radar covering your view contributes its own base
reflectivity at full resolution, composited nearest-radar-wins so neighbouring
sites join without a seam. It shows which radars it used and how old the oldest
scan in it is, because radars scan on their own schedules and a composite is
never one instant.

Alongside them: individual lightning flashes from the GOES satellite's lightning
mapper (fading as they age), cloud-to-ground lightning density, rotation tracks
and azimuthal shear, MESH hail size and 24-hour hail swaths, surface
precipitation type, and FLASH flash-flood recurrence intervals. Every gridded
layer draws its own scale and units.

## Features

### Warnings and alerting

- The lightweight viewer uses the latest live tornado or severe thunderstorm
  warning’s `eventMotionDescription`. Time marks project the reported motion in
  15-minute increments for up to 45 minutes by default. An earlier warning
  expiration caps both the line and saved-place estimates. Missing, future,
  stationary or more than 15-minute-old reports produce no track. The workbench
  retains its separate 15/30/45/60-minute warning path.
- **Saved places** each have an independent radius, initially 20 miles. In the
  default viewer, the EAS attention tone can sound for a new live warning
  intersecting any saved radius. Watches and advisories stay silent. A zero-mile
  radius limits coverage to the point itself. [Alert delivery](https://hookecho.io/docs/alerts-and-notifications/)
  explains the difference between foreground audio and device notifications.
- **Special Weather Statements** put the subject above the affected areas.
  Selecting an alert opens one bulletin panel. Its **Read aloud** action
  presents the weather topic before the list of areas.

#### Additional notification options in the full workbench

- Escalation tiers (CONSIDERABLE → DESTRUCTIVE/observed tornado → **Tornado
  Emergency / PDS**) drive a pulsing polygon outline, priority sorting with red
  threat chips, a dedicated emergency siren, and `urgent`-priority phone push.
- Warnings are read aloud after the tone, on by default: which counties (with
  the state said in full), the towns in the path from the bulletin's own
  "Locations impacted" list, how far and which way it lies from your saved
  place, and the office's call to action. Piper's neural voice on the desktop
  when it is installed, otherwise the system speech engine, or Android's own TTS
  on the phone. One warning at a time — the tone finishes before the words
  start, and a pass that brings four warnings reads them in turn.
- Watched-location monitoring, a lightning proximity alarm (a strike within
  ~15 km of a saved spot), rain-arrival alerts ("rain in about 20 minutes"), and
  live NWS Local Storm Reports, minutes fresh.

### Storm analysis

- SCIT cell tracks, past tracks and arrival-time cones; hail and mesocyclone
  flags; a sortable attributes table for every tracked cell at once.
- Automatic **tornado debris signature** detection requires low correlation
  coefficient, high reflectivity, and a nearby low-level velocity couplet on the
  live volume. Repeated partial scans of the same location do not repeat the alert.
- NOAA **ProbSevere** per-storm severe/tornado/hail/wind probabilities.
- Cross-sections in any moment, a CAPPI altitude slicer and a separate **3D Reflectivity** window. The workbench uses a GPU raymarcher with adjustable quality and clipping planes. The [live web volume](#live-storm-volume) uses a measured grid with selectable source gates.
- **Copy CSV or save it to a file** from the cell table, the cross-section, the
  verification report, the sounding — indices and profile both — and the tornado
  climatology, so the numbers can leave the app and be checked somewhere else.

### Environment and forecast

- CAPE (surface-based or mixed-layer parcel) and storm-relative helicity (0–1 or
  0–3 km) as map overlays, from either the **HRRR forecast (3 km)** or the **RAP
  f00 analysis (13 km)** — the observed mesoanalysis, assimilated from obs rather
  than projected forward. Same switch drives the contour fields and the
  STP/SCP/EHI composites.
- Point soundings — Skew-T and hodograph — with derived **SBCAPE / LCL / SRH /
  SCP / STP / EHI** indices from real parcel ascent and Bunkers storm motion,
  and the **observed radiosonde ascent** from the nearest station drawn dashed
  beside the model profile (University of Wyoming archive, so an event replay
  gets that morning's real balloon, back to 1973).
- The VAD wind-profile hodograph, plus a time-height panel of wind barbs
  accumulated while the app runs, since the radar only publishes the latest.
- HRRR future radar (0–18 h), forecast rotation tracks, near-surface wildfire
  smoke, and 0–45 minute optical-flow extrapolation of the radar you're watching.
- A **model difference layer**: GFS minus ECMWF (MSLP, 500 hPa height, 2 m
  temperature, 10 m wind) and HRRR minus RAP (surface CAPE, storm-relative
  helicity), on one map. Where the two models agree it draws nothing, so what
  you see is the disagreement — and the layer names both valid times, because
  the two feeds rarely share a cycle.
- **Effective-layer** bulk shear, SRH and STP as gridded fields, solved per
  column on the HRRR's 25 hPa pressure ladder up to 100 hPa — deep enough that a
  buoyant parcel has an equilibrium level to be measured against, which is what
  the depth-dependent parameters need to exist at all.
- SPC Day 1–3 categorical outlooks plus Day-1 probabilistic tornado/wind/hail
  grids with the significant-severe hatch, and the WFO's **Area Forecast
  Discussion** in-app.

### Products computed from the volume itself

- **VIL, VIL density and echo tops**, integrated here from the stacked tilts
  rather than read from a Level 3 grid — so they work in **any archive replay**,
  at the volume's own resolution, with an echo-top threshold you can move.
- **Maximum expected hail size and probability of severe hail** (Witt et al.
  1998), with the melting-level and −20 °C heights the algorithm needs sourced
  automatically from HRRR instead of typed in by hand. Live only: those heights
  come from the current analysis, and applying today's freezing level to a storm
  from 2021 would be an answer with no meaning.

### Data the app decodes itself

- **Gridded Level 3**: Digital VIL, Enhanced Echo Tops and **Hydrometeor
  Classification** (rain / snow / hail / graupel / biological), via a
  from-scratch packet-16 decoder — BZIP2 symbology blocks, ICD float16
  thresholds, 0.25-km and 1-km bins, golden-tested against MetPy.
- **GOES satellite lightning**: individual flashes from the GLM, ~40 seconds
  behind real time. GLM sees in-cloud flashes a ground network never reports.
  The netCDF-4 granules go through a from-scratch minimal HDF5 reader
  (`crates/hdf5lite`), because the reference C library can't ship in the Android
  build.
- **METAR station plots** with US-convention wind barbs, flight-category colors
  and greedy decluttering — extended offshore and over the Great Lakes by the
  **NDBC buoy network**, where the airport network simply has no stations. Buoys
  also print their **wave height and dominant period**, which is the reason to
  look at one.
- **Wildfires**: active perimeters and incident points from the interagency
  **WFIGS** feed, with acres and containment on tap.
- **Air quality**: every **AirNow** monitor in view as an EPA-category dot with
  its AQI (free key in Settings).
- **TDWR terminal radars**: the FAA's airport radars, synthesized into volumes
  from their Level 3 tilt products, so all 44 of them behave like any other site.
- **NHC tropical** storms with forecast cones and Saffir–Simpson-colored track
  points, the **forecast wind field** at 34/50/64 kt, **potential storm surge**,
  and **hurricane-hunter flight tracks** with the measured SFMR surface wind.
- **SIGMET/AIRMET** hazard polygons and **PIREPs** — what pilots actually flew
  through, rather than what was forecast.
- **Winter**: HRRR forecast snowfall, the **NOHRSC observed snowfall analysis**
  (6/24/48/72 h), the **Winter Storm Severity Index** — how disruptive, not just
  how much — and **mPING** crowd reports of what is actually falling.
- **WPC Excessive Rainfall Outlook**, the flood half of a severe-weather day.

### Time machine

- Archive playback of any date since June 1991, with the warning polygons **and
  the local storm reports** that were actually in effect at the scrubbed instant.
  Volumes from before the dual-polarization upgrade simply don't offer ZDR/CC.
- A curated library of historic events, plus your own bookmarks.
- An in-RAM decode buffer with one-touch instant replay (`R`), and
  screenshot / GIF / MP4 loop export.

### Workspaces

In the optional workbench, save a pane arrangement from the command palette to
restore its sites, products, tilts and layers together. The three starter
workspaces are **Chase** (reflectivity beside storm-relative velocity),
**National overview** (MRMS with warnings) and **Analysis** (four reflectivity
tilts). Chase and Analysis use the active radar. Deleting a starter removes it
permanently. The [default viewer’s layouts](GUIDE.md#choose-your-workspace)
have a separate picker.

### What is on your disk

Everything the app downloads is cached and every cache is trimmed to a cap at
startup. Settings → Storage shows each one's size against that cap, with a
button to clear it and a button to open it. Nothing there is irreplaceable —
clearing a cache costs the next fetch and nothing else.

### Across your machines

- **Sign in with Google** (Settings → Sync) and your settings, saved locations,
  placefiles, palettes and API keys follow you to every machine. The data lives
  in your own Drive's hidden per-app folder — no HookEcho account, no server,
  and a scope that cannot see the rest of your Drive. Screen scale and device
  name stay local. One-time OAuth client setup: [docs/sync.md](sync.md).

### Out in the field

- **Chase mode**: live GPS (gpsd on desktop, the system location service on
  Android) drawn as a blue dot on the radar, a storm-relative HUD with closest
  approach and escape bearing, and offline "chase packs" of pre-downloaded
  basemap tiles. On desktop, **Connect GPS at launch** (Chase tab, or
  `gps_autoconnect` in settings.json) opens the gpsd stream every start, so a
  receiver on the dash needs no click; Disconnect GPS turns it back off.
- **Position sharing**: opt in and every HookEcho on the same network sees
  everyone else's dot, no account and no configuration (UDP broadcast on
  :41777). For devices that aren't on one network — the phone chasing on
  cellular, the desktop at home — set a relay URL in the same panel: any HTTP
  endpoint you host that takes `POST` of one position and returns `GET` of the
  list. There is no default relay; the endpoint sees your live position.
- **Streamer/OBS mode**: chrome-free UI (`F8`) and an auto-tour of active
  warnings (`F9`).
- Click anywhere for historical tornado tracks near that point (SPC 1950–2022)
  with an EF-scale histogram, plus how often that spot has actually been warned —
  warning counts by type, first year on record, busiest year and worst day.
- **NWS damage surveys**: the EF-rated damage points and surveyed track a survey
  crew filed after the storm, with photos, on the day your timeline is showing.
  Ground truth to lay over the hook you were watching.
- Listen to a **NOAA Weather Radio** relay while you watch (bring your county's
  stream URL — NOAA broadcasts on VHF and streams nothing itself).
- Draw on the map freehand to circle the storm you're talking about, and look
  through webcams to see what the sky actually looks like. The FAA's ~2,600
  airport cameras need no key but stop at the US border; a free **Windy** key in
  Settings adds their global network, which returns the 50 most popular cameras
  in view rather than every one of them.
- **Animated wind**: HRRR 10 m wind drawn as drifting particles, coloured by
  speed — the Windy look, built from NOAA's own free GRIB grids rather than
  licensed, so it needs no key and works offline of any paid API. CONUS only,
  because HRRR is. Model output, not observation, and the layer says so.
- **Minute-by-minute rain** for the spot you tapped: the next hour advected off
  the current scan, above the hourly forecast — when it starts, when it stops.
- **Share the view**: the palette copies a `hookecho://` link carrying the site,
  place, zoom and (when you're scrubbed back) the time. Opens the app right
  there — on Android, straight from the link.
- **Android home-screen widget**: what's warned at your saved locations, tap to
  open the map on it.
- **Per-layer opacity** in the Layer Manager, for field layers as well as
  placefiles, and the scrub bar now shades its forecast tail so a model hour
  never reads as radar.
- **Open this view in Windy** from the command palette when you want their
  models next to ours — same place, same zoom, matching overlay.
- **Live station cards**: click a surface station and get a floating,
  draggable card — a live highway camera on top, then the station's local clock
  and how stale its reading is, temperature with humidity and dewpoint, a wind
  dial with the trailing-gust ladder (10 s through 24 h), and the electric field.
  Open as many as you want, one per station.
  Airport METARs need no key; a **WeatherFlow Tempest** token or a **Weather
  Underground** key adds personal weather stations. Camera video is MJPEG decoded
  in-app, or HLS if you have `ffmpeg` installed — the card says so plainly when
  you don't, and everything else on it keeps working.
  Cameras come from the FAA and from **Caltrans**, whose twelve districts publish
  ~3,300 cameras keyless and stream video from most of them. No other state DOT
  publishes an open camera API, so that is the coverage, not a national map.
  The electric field is NOAA's **PPEF** model: the equatorial *ionospheric* field
  in mV/m, predicted from solar wind. That is space weather, not the storm over
  your head — for the kV/m a chaser means, point the card at a ground field
  mill's JSON in Settings and it charts that instead.
  On Android the cards work the same, minus live video: the camera shows its
  newest still instead, refreshed on the poll clock (a phone can't spawn ffmpeg,
  and a video decoder per open card is not what its battery is for).
- Multi-pane layouts, placefiles with icon sheets and a layer manager, a sensor
  dashboard, range rings, 7 themes with a custom accent color, and tray-based background alerting.

### On your phone

Tap the **HookEcho logo** to switch between the [five phone layouts](GUIDE.md#phone-interfaces).
Use **More → Edit shortcuts** to choose three tools for the active layout.
The phone and desktop layout choices are saved separately.

In **Midnight**, tap the product above the timeline to change measurements, the
clock for the archive or the crosshair for GPS. **Compare** opens linked panes.
In **Tandem**, rotate the phone to compare two products side by side or tap the
grid for four panes. Each product has its own scan time.

<p align="center">
  <a href="tour/phone-midnight.webp"><img src="tour/phone-midnight.webp" alt="Midnight with rain intensity above the player and Compare on the bottom row" width="265"></a>
  <a href="tour/phone-tandem.webp"><img src="tour/phone-tandem.webp" alt="Tandem displaying reflectivity and velocity over Dallas at different scan times" width="265"></a>
</p>

These [mobile browser captures](tour/workspace.md#fit-the-controls-to-your-hand) show the October 20, 2019 Dallas storm at KFWS. Select a warning to open the bulletin in a bottom sheet.

<a id="native-android-captures"></a>

#### Native Android

See the [Android setup screenshots](../android/README.md#native-viewer-preview), [build guide](../android/README.md#build-locally) and
[physical-device validation checklist](device-release-checks.md).

The native Android build shares the radar data and renderer. Platform integrations include:

- Real `WindowInsets`, including the keyboard, so a focused field rises above it.
- The real system IME through GameActivity: autocorrect, suggestions, and every
  language the phone has, instead of NativeActivity's raw ASCII key events.
- Predictive back: back dismisses the innermost surface, and with nothing open
  Android draws its own home-screen preview as you drag.
- Opt-in background alerting uses a foreground service to watch saved places.
  Tap a notification to open the warning.

### Without opening the app

`hookecho --status` prints what's happening at your saved locations — current
conditions from the nearest station and any active alert whose polygon comes
within that location's watch radius:

```
$ hookecho --status
Home: 74°F 62%rh SW 12kt (KOKC)
  ‼ Tornado Warning until 14:30
Cabin: 71°F 70%rh calm (KSWO)
```

Pass `LAT,LON` to report on somewhere you haven't saved, `--line` for a single
line about home (status bars), or `--json` for the whole report:

```sh
hookecho --status 35.3,-97.5
hookecho --status --line     # 74°F 62%rh SW 12kt · ‼ Tornado Warning until 14:30
hookecho --status --json
```

Home Assistant, without leaving the machine hookecho runs on:

```yaml
command_line:
  - sensor:
      name: Home weather alerts
      command: "hookecho --status --json"
      value_template: "{{ (value_json | selectattr('home') | first).alerts | count }}"
      scan_interval: 300
```

polybar:

```ini
[module/hookecho]
type = custom/script
exec = hookecho --status --line
interval = 300
```

tmux:

```
set -g status-right '#(hookecho --status --line) | %H:%M'
```

### As a service

`hookecho --serve` answers the same questions over HTTP, for the machine with no
display attached:

The versioned routes and authentication options are in the [local API reference](local-api.md).

```sh
hookecho --serve             # http://127.0.0.1:8080
hookecho --serve 9000 --bind 0.0.0.0
```

Opening it in a browser gives a dashboard rather than a list of links: the radar
nearest home, conditions and alerts for every saved location, and the closest
storm being tracked — refreshing itself, so a spare monitor on the wall stays
current with nobody touching it. Point `--web-root` at the browser build instead
and you get the full app there.

| Endpoint | What it returns |
| --- | --- |
| `/status.json` | conditions and nearby alerts for every saved location |
| `/alerts.json` | alerts only |
| `/obs.json` | conditions only |
| `/cells.json?site=KTLX` | every storm cell the radar's algorithms track — hail size, tops, VIL, TVS, forecast track |
| `/health.json` | version, uptime and how stale the answers are, for a container health check |
| `/snapshot.png?site=KTLX` | a radar render — `&product=VEL`, `&basemap=none`, `&size=512` (256–2048), `&zoom=6.5`, `&tilt=1`, `&palette=` (a built-in alternate's exact name, e.g. `Colorblind-safe (viridis)`) |
| `/loop.gif?site=KTLX` | the last half hour animating — same render knobs, plus `&frames=6` (2–12) and `&fps=2` |
| `/loop.mp4?site=KTLX` | the same loop as H.264, if ffmpeg is installed |
| `/national.png` | the MRMS national mosaic, rendered here rather than hotlinked |

JSON answers are cached for a minute, snapshots and loops for five, so polling it
every 30 seconds costs the upstream services nothing extra. A loop reuses the
frames it already rendered, so a poll five minutes later renders one new frame
rather than six — and two steps landing on the same volume become one frame, not
a stutter.

The server binds loopback and answers anyone who asks. Putting it on a network
(`--bind 0.0.0.0`, or a container port that isn't `127.0.0.1:`) means publishing
where you live, so set a token first — `serve_token` in settings.json, or
`--serve-token` on the command line, which wins:

```sh
curl -H 'Authorization: Bearer hunter2' http://boxname:8080/status.json
curl 'http://boxname:8080/snapshot.png?site=KTLX&token=hunter2'
```

Every route is behind it, `/metrics` and the CORS proxy included. The
`?token=` form is there for dashboards that can only fetch a URL and have no
place to put a header.

#### Publishing the pictures and nothing else

`--public` is the middle setting between "token or nothing" and an open image
API: callers with no token get exactly the frames hookecho.io embeds —
`/snapshot.png?site=`, `/loop.gif?site=` and `/loop.mp4?site=` for NEXRAD sites,
`/national.png` and `/health.json`, each with no parameter but an optional
`&product=REF|VEL` on the renders — and a `403 {"error":"presets
only"}` for everything else. The site registry is the allowlist, so there is no
preset file to maintain. A valid token still opens the full surface, which is
how the owner keeps `&size=2048` and `/status.json` on the same process.

Those renders carry warning polygons, a caption with the volume's own time, the
colour scale and city labels — a picture that travels to somebody else's timeline
has to say what it is.

This is what serves the imagery on hookecho.io. The origin stays on loopback and
Cloudflare reaches it through a tunnel, so nothing is exposed on the box itself:

```sh
cargo build --release
cloudflared tunnel login          # opens a browser, once per machine
scripts/img-origin/bootstrap.sh   # --port 8087 --hostname img.hookecho.io
```

That script is the whole recipe: it generates the token if there isn't one (0600, and
mirrored into settings.json), creates the tunnel and points the DNS record at it, writes
the four systemd user units — the origin, the tunnel, and a four-minute timer that keeps
the national mosaic warm — turns on lingering so they survive logout, and health-checks
the result. Every step checks before it acts, so running it again after a rebuild or a
reinstall is the supported way to use it rather than a thing to be careful about.

On a Linux host whose Mullvad VPN route times out on Cloudflare Tunnel port 7844,
run `scripts/img-origin/bootstrap.sh --mullvad-split-tunnel`. This option requires
`mullvad-exclude` and routes the image service's Cloudflare connector over the
host's regular internet connection using HTTP/2. Run the bootstrap with the same
flag on subsequent setups to keep this routing. After setup, run
`bash scripts/img-origin/check-public.sh` to confirm the production KFWS and TDJT
snapshots both decode.

The images ship `Cache-Control: public, max-age=300`, so Cloudflare answers the
repeat views and the box renders roughly one frame per site per five minutes.
`HOOKECHO_GPU_FALLBACK=1` forces the lavapipe software renderer, for a box with
no usable Vulkan device; leave it off where there's a GPU, the national mosaic is
7000×3500 and notices.

A request that arrives while a render is already running does not queue behind
it — it serves the copy on disk, however old, and returns immediately. That is
what a crawler walking a few hundred site pages does to a machine that renders
one frame at a time, and waiting politely in line is how one crawl becomes an
error page for everyone. The one case that has no answer is a frame that has
never been rendered, so warm the disk once after a deploy:

```sh
scripts/warm-presets.sh                       # ~255 stills, serial, ~20 minutes
scripts/warm-presets.sh https://img.hookecho.io
```

A four-minute timer re-fetching `/national.png` keeps the landing image warm at
the edge; the per-site frames are left to render on demand, which is one render
per site per five minutes at worst.

For a desktop widget rather than a server, `--snapshot` writes the same render
straight to a file:

```sh
hookecho --snapshot ~/.cache/radar.png KTLX --size 480 --zoom 7 --every 120
hookecho --snapshot ~/.cache/radar.jpg KTLX --size 1920x1080 --every 120
hookecho --snapshot ~/.cache/radar.webp KTLX --size 1920x1080 --every 120
hookecho --snapshot ~/.cache/radar.png KTLX --every 30 --on-change
hookecho --snapshot ./archive.webp KTLX --moment VEL --tilt 1 --date 2026-05-19 --time 21:30 --zoom 8
```

It renders, renames the finished file into place (so a widget polling on its own
clock never catches a half-written PNG, JPEG, or WebP), and repeats. Point conky, `feh
--reload`, or a wallpaper script at the file.
`--on-change` checks the latest NEXRAD volume identifier and leaves the file untouched
until a new volume is available; it requires `--every` and a NEXRAD site.
Archive `--date` and `--time` are UTC; `--on-change` applies only to live snapshots.
Snapshots keep their smoothed rendering by default; use `--no-smooth` for native-looking gates.

There's a container for it, if that's easier than a systemd unit:

```sh
docker run -d -p 127.0.0.1:8080:8080 \
  -v ~/.config/hookecho:/root/.config/hookecho \
  -v hookecho-cache:/root/.cache/hookecho \
  ghcr.io/d4vid87/hookecho:latest
```

`:latest` follows tested `main` builds and stable version tags. Exact images use
`:sha-<commit>`, and released versions are tagged
(`:0.7.0`). `docker build -t hookecho .` still works if you'd rather build it.

Mount your settings so it reports on your saved locations. The image is ~660 MB
because it carries Mesa's lavapipe software Vulkan driver — that's what renders
`/snapshot.png` with no GPU and no display attached.

**It binds loopback unless you tell it otherwise.** This endpoint says where you
live and what is warned there; `--bind 0.0.0.0` exposes that to everything on
your network, and there is no authentication in front of it. Put it behind a
reverse proxy if it needs to leave the machine.

### In Home Assistant

The `command_line` sensor above is the no-install path. For something richer
there's a custom component in [`custom_components/hookecho`](../custom_components/hookecho):
point it at a machine running `--serve` and you get, per saved location, a
device carrying temperature, dewpoint, humidity, wind, gust and pressure
sensors, an **alert count** sensor and an **alert active** binary sensor
(attributes: event, expiry, distance, escalation tier), a **nearest storm**
sensor giving the distance to the closest cell the radar is tracking
(attributes: cell id, bearing, max dBZ, hail size, TVS), plus one **radar
camera** entity showing the live snapshot.

A `generic` camera pointed at `/loop.gif` gives a dashboard card that animates:

```yaml
camera:
  - platform: generic
    name: Radar loop
    still_image_url: http://boxname:8080/snapshot.png?site=KTLX&token=hunter2
    stream_source: http://boxname:8080/loop.mp4?site=KTLX&token=hunter2
```

The nearest-storm sensor is the one to automate on: it answers "is a storm
coming" minutes before anybody issues a warning, and goes unavailable — never
zero — when nothing is being tracked.

Install via HACS as a custom repository, or copy the `custom_components/hookecho`
directory into your Home Assistant `config/custom_components/` and restart. Then
add the integration and give it the host and port. Polling is once a minute,
which is the server's own cache window.

Remember the server has to be reachable from Home Assistant — that means
`--bind 0.0.0.0` (or the container), and a network you're willing to expose your
saved locations on. Set `serve_token` if that network is not one you control.

### Over MQTT

If the rest of the house already talks to a broker, hookecho can talk to it too.
Set the broker under **Settings → Alerts → MQTT** (host, port, optional TLS and
credentials, and a topic prefix), then restart. New profiles use TLS on port 8883.
For credentials, enable TLS or use a numeric loopback address such as
`127.0.0.1` for a local broker. The client refuses remote plaintext logins.
Add a private broker CA to your system trust store before connecting.

| Topic | Retained | What it carries |
|---|---|---|
| `<prefix>/status` | yes | the whole `--status` report as JSON, every five minutes, with Unix seconds in `collected_at` |
| `<prefix>/availability` | yes | `online` after a successful status poll, `offline` on feed failure or an unexpected broker disconnect |
| `<prefix>/nearest` | yes | the closest tracked cell to your home location, or `null` |
| `<prefix>/alerts` | no | one message per alert as it is delivered — title, body, urgency, time |
| `<prefix>/local_warnings` | yes | desktop's latest verified NWS tornado and severe thunderstorm warnings covering Home, when **Publish local warning state** is enabled |

Alerts are not retained on purpose: a warning is an event, and a subscriber that
connects tomorrow must not be handed yesterday's tornado. `null` on `nearest` is
the honest answer for "nothing is being tracked" — a retained topic that simply
stopped updating looks the same as a dead app. The desktop warning snapshot has
`place` (the Home marker name, or `null`), `checked_at` (UTC), and `warnings`.
Each warning includes `id`, `event`, `area`, and `expires_at` (UTC). A successful
check with no qualifying warnings sends an empty list. On reconnect, desktop
resends its most recent successful check with its original timestamp so readers
can judge freshness. See the [Home Assistant warning light and wall display
recipe](home-assistant/README.md).

Desktop subscribes to `<prefix>/cmd/#` for mute, site, and product commands, and
to the strikes topic when configured. Restrict broker access to trusted clients.
The broker password stays in your settings file. `hookecho --serve` publishes
status and nearest-cell snapshots.

### In a browser

See [Radar performance](radar-performance.md) for measured startup, playback and volume rendering costs and how to repeat the checks.

[Open the hosted viewer](https://app.hookecho.io/) or build the WebAssembly bundle from this checkout. Match the CLI version to the `wasm-bindgen` crate in `Cargo.lock`. The build uses Bash, GNU command-line utilities, Node.js and npm. The first build installs the pinned esbuild package under `scripts/web/bundler` to bundle the browser and worker modules. Install Binaryen for the optimized bundle.

```sh
rustup target add wasm32-unknown-unknown
version="$(sed -n '/^name = "wasm-bindgen"$/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.lock)"
cargo install wasm-bindgen-cli --version "$version" --locked
./scripts/web/build.sh
cargo run --release -p hookecho -- --serve 8080 --web-root web
```

Open <http://127.0.0.1:8080/>. The local service provides the web files and an allowlisted proxy for weather feeds. For [workspace setup](GUIDE.md#choose-your-workspace), append `?setup` to the local URL.

The standard build includes the [live storm volume](#live-storm-volume). It loads
the viewer on demand. For repeatable 3D testing with archived data, run the
[local archive viewer](VOLUME_VALIDATION.md#interactive-archive-preview). The
separate `/lite/` route is a Canvas 2D viewer.

The web viewer uses browser storage for preferences, browser audio for alerts and speech synthesis for spoken bulletins. Location and notification access depend on browser permissions. See [notification delivery](https://hookecho.io/docs/alerts-and-notifications/#notification-delivery) for closed-tab requirements.

The service worker caches the app shell and basemap tiles. Live radar and weather requests through the proxy still need network access. Browser file imports and downloads use the file picker. Executable plugins and persistent paths to custom sound files require a native environment.

#### Hosting it yourself

Keep the generated `.wasm.br` and `.ttf.br` files next to their originals in
`web/dist/`. The built-in server and Pages Worker negotiate Brotli for clients
that advertise support. Other hosts can serve the original URLs unchanged.
If you configure precompressed delivery, preserve the original MIME type,
set `Content-Encoding: br` on compressed responses and vary both responses on
`Accept-Encoding`. Run `node scripts/web/check-assets.mjs https://your-host/`
to verify the decoded engine and font hashes.

The bundle is static files plus one CORS proxy — the feeds NOAA serves without
`Access-Control-Allow-Origin` need an origin of your own in front of them, or the
page loads and draws nothing. The proxy's rules (exact-match allowlist, GET only,
64 MB cap, narrowed content types) live once in `web/_worker.js/proxy-core.js`;
each host is a few lines of wiring around it.

The Worker also answers `/geo.json` with the visitor's rough position from
Cloudflare's own geo-IP, which is how the demo opens on the radar nearest you
instead of the configured default site. No third-party lookup and no browser
permission prompt; a `#goto=` deep link still wins. A host without it just opens
on the default.

The address bar is a permalink: the `#scene=` fragment follows the visible pane
arrangement as you pan, zoom and scrub. It carries each station, product, tilt,
camera, opacity, public layer selection and the camera/time links. Live views stay
live; a scrubbed arrangement carries each pane's displayed time. The Share page
and command palette also offer **Share live view** and **Share this exact time**
explicitly, through the platform share sheet or clipboard. Legacy `#goto=` links
continue to open normally.

**Cloudflare Pages** — `web/_worker.js/`, deployed by
`.github/workflows/demo.yml`. That's what `app.hookecho.io` is (`hookecho.pages.dev`
underneath). The website in `site/` deploys the same way from
`.github/workflows/site.yml`, to a second Pages project at
<https://hookecho.io/>.

Any other host works the same way if it can run one small function on
`/proxy/*`. A purely static host cannot: without the proxy the app opens, and
then sits empty.

### Extending it

Placefiles work as they do everywhere else — URLs, icon sheets, a layer manager with per-file
opacity and paint order. Beyond that, anything that can print a placefile can be a plugin: the app
runs your command on a cadence, hands it the current site, view box, product and **the instant on
screen** (so it works during an archive replay too), and draws what comes back. No SDK, no build
step, no language requirement — the shipped examples are a Python script and twenty lines of
shell. See [docs/plugins.md](plugins.md).

### Deep links

`hookecho://goto/…` opens the app at a place and, optionally, a time. The
desktop registers the scheme on install (Linux `.desktop`, Windows registry,
macOS bundle); on Android a notification tap uses the same path.

```
hookecho://goto/KTLX                                   # a radar site
hookecho://goto/KTLX,-97.28,35.33,9                    # site, lon, lat, zoom
hookecho://goto/,-97.28,35.33,9                        # no site: just the view
hookecho://goto/KTLX,-97.28,35.33,9,2013-05-20T20:00:00Z   # and an instant
hookecho://goto/KTLX,-97.28,35.33,9,VEL,1              # and a product and tilt
hookecho://goto/KTLX,-97.28,35.33,9,thr:25             # and a threshold, in dBZ
hookecho://goto/KTLX,-97.28,35.33,9,proj:merc,pitch:42.5,brg:273.0  # tilted map
```

The timestamp is RFC 3339 and puts the timeline where it was, so a link can
point at a moment in the archive rather than at "now". The trailing fields are
recognized by shape, not position: a timestamp, a product code (`VEL`, `ZDR`,
`CC`, …), a tilt index, a basemap (`bm:dark`), a threshold (`thr:25`, or
`thr:off` to turn one off), projection (`proj:merc` or `proj:globe`), pitch
(`pitch:0`–`pitch:60`), bearing (`brg:0`–`brg:360`) and `srv` can appear in any order, and any you leave
out keep whatever the person opening the link already had.

The threshold is in the product's own unit — dBZ for reflectivity, m/s for
velocity — so a link means the same thing whichever Units the recipient uses. It
applies to the product the link names, which is why `VEL,thr:15` thresholds
velocity rather than whatever happened to be showing.

The browser build takes the same thing in the URL fragment, which never leaves
the client — no server sees where you are looking:

```
https://app.hookecho.io/#goto=KTLX,-97.28,35.33,9,VEL
```

"Copy link to this view" in the command palette now shares the full scene as an
HTTPS link that works even when the recipient has not installed HookEcho. Native
handoffs also accept `hookecho://scene/<payload>` through the existing OS protocol
registration. The browser accepts `#scene=<payload>` at startup and when the hash
changes without a reload.

Scene links use a versioned, base64url JSON payload in the URL fragment, limited to
32 KiB before decoding and at most four panes. Unknown versions, invalid stations,
out-of-range cameras/products and private source selectors are rejected before
changing the current view. They contain no API keys, saved places, workspace
names, placefile URLs, custom palette tables or account preferences. A private or
key-required basemap shares as the public dark map. User-defined radar products
must be switched to a built-in product before sharing. Sharing map coordinates
is intentional: the recipient can see the location represented by the scene.

Exact-time sharing requires a loaded timestamp for each visible data pane and
opens paused. Historical radar and imagery still depend on upstream archive
availability; a scene link does not upload or permanently store weather data.
Layers without historical retrieval retain their normal source-time labels.

## Keyboard

In the default viewer, use these shortcuts with the map focused.

| Key | What it does |
| --- | --- |
| `I` | Open **Switch interface**. |
| `Shift+I` | Return to the previous interface in this session. |
| `T` | Edit top bar pins. |
| `M` | Hold to talk. Release to switch products or views, add places or review another [voice command](voice-commands.md). |
| `W` `A` `S` `D` | Pan up, left, down or right. Hold to move continuously. Combine keys to move diagonally. |
| `Page Up` or `Z` | Zoom in one level. Hold to keep zooming. |
| `Page Down` or `X` | Zoom out one level. Hold to keep zooming. |
| `Space` | Play or pause local radar and Analysis. |
| `←` `→` | Step through scans in Analysis. |

In the optional full workbench, open **Settings → Hotkeys** to change bindings
or press `?` for the shortcut list. These are the workbench defaults.

| Key | What it does |
| --- | --- |
| `←` `→` | step one frame |
| `R` | instant replay from the in-RAM buffer |
| `Page Up` / `Page Down` | tilt up / down |
| `1`–`7` | reflectivity, velocity, spectrum width, ZDR, PHI, KDP, CC |
| `Ctrl+K` or `Ctrl+S` | open command search (use Command on macOS) |
| `L` | the panel |
| `A` | the alert panel |
| `Z` | cycle the basemap |
| `M` | mute |
| `F3` | change site |
| `?` | cheat sheet |

The workbench exposes the widget tree to screen readers through AT-SPI on Linux
and UI Automation on Windows. **Settings → General** includes **High contrast**
and **OLED black** themes. **Settings → Palettes** offers a viridis ramp for
reflectivity and a blue/orange velocity scale.

## Repository layout

- `crates/hookecho` — the app: egui UI and wgpu render pipelines.
- `crates/wxdata` — data plumbing: Level 2 (AWS), MRMS, HRRR (future radar and
  environment fields), NWS alerts with storm motion and escalation, IEM archived
  warnings and live/archived storm reports, SPC outlooks and climatology, METAR,
  NHC tropical, aviation SIGMETs, Area Forecast Discussions, ProbSevere,
  placefiles, spotters, GOES GLM lightning, WPC surface fronts, NWS point
  forecasts, TDS detection, sounding indices, and CAPPI/cross-section/3D
  resampling.
- `crates/nexrad-level3` — from-scratch NEXRAD Level 3 (RPG) product decoder:
  storm-cell packets (15/19/20/23) and digital radial arrays (packet 16 —
  DVL/EET/HHC), golden-tested against MetPy.
- `crates/hdf5lite` — minimal read-only HDF5 reader, just enough for the
  netCDF-4 files NOAA publishes. Exists because the reference reader is a C
  library the Android build can't take; checked against h5py on real granules.
- `vendor/gribberish` — vendored GRIB2 decoder (PNG-packing and MRMS
  local-parameter fixes; grep `hookecho patch:`).
- `scripts/shots` — capture tools for the scientific gallery.
- `docs/tour` — [replay walkthrough and capture details](tour/README.md).

See the [documentation index](README.md) for feature guides and the [architecture](../ARCHITECTURE.md), [contribution guide](../CONTRIBUTING.md) and [roadmap](../ROADMAP.md) for development.

## Verification

The following examples render a PNG or print a report without opening a window. Live feed checks require network access.

```sh
cargo run --release -- --headless out.png KTLX --moment VEL --dealias
cargo run --release -- --headless-mrms mosaic.png
cargo run --release -- --headless-alerts                    # motion + escalation lines
cargo run --release -- --headless-archwarn 2013-05-20T20:00:00Z
cargo run --release -- --headless-env sbcape cape.png       # sbcape|mlcape|srh1|srh3
cargo run --release -- --headless-field preciptype ptype.png
cargo run --release -- --headless-l3grid hhc KTLX hca.png   # dvl|eet|hhc
cargo run --release -- --headless-metar KTLX
cargo run --release -- --headless-tropical
cargo run --release -- --headless-cappi KTLX 3 cappi.png
cargo run --release -- --headless-reports 2013-05-20T19:00Z 2013-05-20T21:00Z
cargo run --release -- --headless-afd KTLX
cargo run --release -- --headless-aviation
cargo run --release -- --headless-indices -97.5 35.3
cargo run --release -- --headless-glm                       # GOES satellite lightning
cargo run --release -- --headless-fronts                    # WPC surface analysis
cargo run --release -- --headless-hrrr uh 3 uh.png          # refc|uh|smoke
cargo run --release -- --headless-rules KTLX                # would your alert rules fire?
```

```sh
cargo test
```

See [capture instructions](../scripts/shots/README.md) for the scientific gallery and [device checks](device-release-checks.md) for physical hardware verification.

## Community

[GitHub Discussions](https://github.com/d4vid87/hookecho/discussions) and [Discord](https://discord.gg/VNMW2Gyg4V) are open for questions. File reproducible bugs and feature requests in [Issues](https://github.com/d4vid87/hookecho/issues).

## License

GPL-3.0-only — see [LICENSE](../LICENSE).
