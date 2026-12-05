<p align="center">
  <img src="../assets/brand/hookecho-logo.png" alt="HookEcho" width="320">
</p>

# HookEcho technical reference

[![CI](https://github.com/d4vid87/hookecho/actions/workflows/ci.yml/badge.svg)](https://github.com/d4vid87/hookecho/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/d4vid87/hookecho?sort=semver)](https://github.com/d4vid87/hookecho/releases)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](#license)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20Android%20%7C%20Web%20%7C%20macOS%20(experimental)-lightgrey)

This guide keeps HookEcho's detailed feature, data, integration, and development notes out of the
main [README](../README.md). Start there if you only want to open or install the radar.

### **[hookecho.io](https://hookecho.io/)** · **[Try it in your browser →](https://app.hookecho.io/)** · **[Discord](https://discord.gg/VNMW2Gyg4V)**

The whole app as wasm, on live data, with nothing to install.

If HookEcho is useful to you, please [give the project a star](https://github.com/d4vid87/hookecho/stargazers).

<a id="screenshots"></a>

![Current Radar view stepping through a KTLX archive replay](shots/radar-mode.gif?v=20261204)

<sub>**Radar Zeta — KTLX, May 20, 2013.** Recaptured December 4, 2026 over an archived storm; not live weather.</sub>

![Analyst Workstation advancing four linked radar products](shots/analyst-mode.gif?v=20261204)

<sub>**Analyst mode.** Linked four-pane comparison with an inspector. Radar restores the earlier single-map view.</sub>

![HRRR 10 m wind drawn as drifting particles across the CONUS](shots/wind.gif?v=20261204)

<sub>**Animated wind.** HRRR 10 m wind as drifting particles coloured by speed —
built from NOAA's free GRIB grids, so it needs no API key.</sub>

## Install

- **Linux**: download `HookEcho-x86_64.AppImage` from
  [Releases](https://github.com/d4vid87/hookecho/releases), `chmod +x`, run. The AppImage requires
  glibc 2.35 or newer (Ubuntu 22.04 or equivalent); it bundles the ALSA audio library and offline
  English voice. `hookecho --version` reports its revision, channel and build date; `--help` works
  without a display. Debian/Ubuntu users can install
  `hookecho_<version>_amd64.deb` from the same place
  (`sudo apt install ./hookecho_*.deb`) to get the menu entry and icon.
- **Windows**: grab the installer from [Releases](https://github.com/d4vid87/hookecho/releases) —
  `HookEcho-setup-x86_64.exe` (setup wizard) or `HookEcho-x86_64.msi`
  (MSI, for scripted/enterprise installs). A portable
  `hookecho-windows-x86_64.zip` is there too: unzip, run `hookecho.exe`.
- **Android** (arm64, Android 10+): sideload `HookEcho-arm64-v8a.apk` from
  [Releases](https://github.com/d4vid87/hookecho/releases) (`adb install -r …`, or open it on-device with
  "install unknown apps" enabled). The same Rust app as desktop,
  with a Material 3 phone UI — see [`android/README.md`](../android/README.md).
- **macOS** (experimental): `HookEcho-macos.zip` from
  [Releases](https://github.com/d4vid87/hookecho/releases). The build is made and smoke-tested in CI but has
  never been run on real Apple hardware, and it is ad-hoc signed, so Gatekeeper
  will ask before it opens. Homebrew users can build it instead:
  `brew install --HEAD d4vid87/hookecho/hookecho` (formula in
  [`packaging/homebrew`](../packaging/homebrew)). **macOS testers wanted** — there
  is no Apple hardware behind this project, so an
  [issue](https://github.com/d4vid87/hookecho/issues) saying what did or did not work is the only way this
  build stops being experimental.
- **Package managers**: manifests for
  [Flatpak](../packaging/flatpak), [Snap](../snap/snapcraft.yaml),
  [Homebrew](../packaging/homebrew), [winget](../packaging/winget) and the
  [AUR](../packaging/aur) live in the repo. None are published to their stores
  yet — building from these files works today; a `flatpak install hookecho` does not.
- **From source**: `cargo run --release` (needs a Rust toolchain; on Linux also
  ALSA/Wayland/GTK dev headers — see `.github/workflows/ci.yml`). Android builds
  via `android/build.sh` (NDK + `cargo-ndk`).

Version 0.12.0 and tested main builds use the stable channel. Main-branch
builds publish as the latest **Hookecho** release with an immutable `build-<commit>` tag after
CI and every platform package succeeds. All packages and `SHA256SUMS` are published
together; older releases stay public for rollback. The [releases page](https://github.com/d4vid87/hookecho/releases)
includes earlier releases for rollback. Container `:latest` follows tested main
builds and stable version tags; `:sha-<commit>` identifies an exact image.

First launch can choose a nearby radar from your location; you can also search
for a site. Everything else — map, theme, accent color, how warnings reach you —
has a default and lives in **Settings**. A short tour is optional.

## The interface

HookEcho opens in **Radar Zeta**, a full-bleed single map with a compact command
row at the top and playback and map tools along the bottom. **Layout** in the
playback dock switches between Radar, Chase, National overview, and Analysis.
Menu and search reach the weather layers, product catalog, and settings. Ctrl+K
opens search; Space plays or pauses radar. Escape dismisses an open panel before
hiding or restoring map controls.

**Analysis** opens the Analyst workbench with a toolbar for presets, pane count,
linked map/time, active pane and Inspector. **Layout → Radar** restores the
earlier single map; **Layout → Analysis** resumes its arrangement. The [interface guide](INTERFACE.md)
explains mode sessions and workspace persistence.

- **The menu** shows one task at a time. Alerts do not expand automatically.
- **Full playback controls** expand the compact dock to show the clock, play, a LIVE badge that
  snaps back to the newest scan, and a time track marked with one tick per volume
  and labelled by the hour, in the radar's own timezone. Drag it or click anywhere
  on it. The shaded stretch at the live end is the loop the play button cycles.
  Right-click the badge for the archive day, loop and playback speed.
- **The map edge** carries the color scale for the selected product.

| Radar mode | Analyst Workstation |
|---|---|
| ![Single map with the current compact playback dock](shots/radar-mode.jpg?v=20261204) | ![Four products with the inspector](shots/analyst-mode.jpg?v=20261204) |

Radar times read in **the selected radar's local time**, not Zulu — a KEPZ pane
shows MDT while a KTLX pane shows CDT, side by side. Settings → Units puts it
back to UTC if you'd rather work in Zulu.

Advanced product settings remain collapsed until requested. The Tools section
provides search for less common fields and actions.

[See the current product library](shots/products.jpg?v=20261204).

Search a place in the panel and it flies there, with a **Save marker** button
if you want to keep it. Markers are what the warning, lightning and rain-arrival
alerts watch. Tap one on the map to rename or remove it.

## Walkthrough

*Storm screenshots are historic events replayed through the app's own archive
timeline — the same scrubbing you'd do live. Forecast and national layers are
live data, captured as they came in. Captures use the current dark map and Shared edge advisory boundaries. Other basemaps
ship too, including satellite imagery.*

### Watching a storm

All six Level 2 moments on a GPU polar pipeline, with VCP-aware tilt selection,
velocity dealiasing, storm-relative velocity, and GRLevelX `.pal` color tables.
Reflectivity shows you the storm's structure; velocity shows you what it's doing —
the adjacent inbound and outbound velocities below reveal strong rotation; radar alone does not confirm a tornado on the ground.

| Reflectivity | Raw velocity |
|---|---|
| ![A classic supercell with a hook echo](shots/reflectivity.jpg?v=20261204) | ![Raw base velocity showing a rotation couplet in the El Reno storm](shots/velocity.jpg?v=20261204) |
| <sub>KBMX — Tuscaloosa, AL, 27 Apr 2011</sub> | <sub>KTLX — El Reno, OK, 31 May 2013</sub> |

Split the window into four panes and give each one its own product, cameras
linked — reflectivity, velocity, correlation coefficient and differential
reflectivity on the same storm at the same second. One action does the same
trick with four tilts instead, so you can see how a storm leans with height.
Cross-sections slice it vertically in any product — click two points and you get
the storm in profile, core and overhang and all.

| Four products at once | Derived hail signal |
|---|---|
| ![The same storm in reflectivity, velocity, correlation coefficient and differential reflectivity](shots/alltilts.jpg?v=20261204) | ![VIL density derived from an archived storm volume](shots/derived.jpg?v=20261204) |
| <sub>KTLX — Moore, OK, 20 May 2013</sub> | <sub>KPAH — Mayfield, KY, 11 December 2021</sub> |

Every screenshot in this section is a replay. The timeline reaches back to June
1991, so any archived storm loads the same way the live one does — a supercell
from fifteen years ago, or a hurricane coming ashore:

![Hurricane Ian's eyewall coming ashore over southwest Florida](shots/tropical.jpg?v=20261204)

<sub>**KTBW 0.5° reflectivity — Hurricane Ian, 28 September 2022.**</sub>

And because the archive is there, you can ask how the warnings did. The
verification lab scores an office's warnings for a day against the storm reports
that came in — POD, FAR, CSI, lead times, and the individual rows behind them,
including the reports nobody warned for (the red dots on the map). The
arbitration is the Iowa Environmental Mesonet's, so the numbers agree with the
published ones instead of being a private opinion.

![Warning verification for Norman, OK on 20 May 2013](shots/verify.jpg?v=20261204)

<sub>**KTLX — 20 May 2013.** OUN's warnings scored against that day's reports.</sub>

### Deciding which storm matters

Every tracked cell in one sortable table — hail size, tops, VIL, rotation flags —
and clicking a row flies you there. Alongside it, an active-alerts panel sorted
worst-first, with clickable NWS bulletins and parsed storm-motion vectors. Scrub
into the archive and the panel fills with the warnings that were actually in
force at that moment.

| Storm attributes | Archived warning reader |
|---|---|
| ![The storm attributes table listing tracked cells](shots/stormtable.jpg?v=20261204) | ![Archived Tuscaloosa tornado warning details in the current app](shots/alerts.jpg?v=20261204) |
| <sub>KDGX · Mississippi · December 4, 2026</sub> | <sub>Archived KBMX tornado warning · April 27, 2011</sub> |

[Selected-cell detail capture](shots/cellconsole.jpg?v=20261204).

![An archived tornado warning over the Moore storm](shots/warning-detail.jpg?v=20261204)

<sub>**Archived tornado warning reader.** KTLX — May 20, 2013. The IEM archive summary identifies the issuing office and historical warning time.</sub>

### Looking ahead

HRRR future radar rides the timeline's forecast tail, so scrubbing past the
present keeps going into the model. It is labeled the whole time it is on —
model output should never be mistaken for something a radar actually saw.

![Current HookEcho layout displaying the HRRR one-hour forecast reflectivity field](shots/hrrr.jpg?v=20261204)

<sub>**HRRR forecast layer.** One-hour forecast recorded on December 4, 2026.</sub>

Any point on the map gives you the plain NWS forecast for that spot, and the WPC
surface analysis draws the national weather map — fronts with their proper pips,
highs and lows with pressures.

| Surface analysis | Point forecast |
|---|---|
| ![Radar Zeta national view after enabling surface analysis](shots/fronts.jpg?v=20261204) | ![A seven-day forecast for a clicked point](shots/forecast.jpg?v=20261204) |
| <sub>WPC surface analysis with front lines over the national overview</sub> | <sub>Recorded NWS point forecast with the SPC risk summary</sub> |

Also on the forecast tail: **rotation tracks** (HRRR max updraft-helicity swaths
— where storms are forecast to rotate, accumulated across the hours you scrub
to) and near-surface **wildfire smoke**.

### The national picture

Every radar in the country stitched into one mosaic, updated every couple of
minutes — the view for "what's happening everywhere" rather than "what's
happening here" — plus rainfall accumulated over the last hour or day.

| National mosaic | 24-hour rainfall |
|---|---|
| ![MRMS composite reflectivity across the continental US](shots/mrms.jpg?v=20261204) | ![HookEcho displaying recorded 24-hour precipitation accumulation over Mississippi](shots/qpe.jpg?v=20261204) |
| <sub>MRMS composite reflectivity on December 4, 2026</sub> | <sub>Recorded 24-hour accumulation · December 4, 2026</sub> |

There is also a **multi-radar mosaic** built the other way round: instead of a
national 1 km product, every radar covering your view contributes its own base
reflectivity at full resolution, composited nearest-radar-wins so neighbouring
sites join without a seam. It shows which radars it used and how old the oldest
scan in it is, because radars scan on their own schedules and a composite is
never one instant.

![Base reflectivity from neighboring radars composited across central Mississippi](shots/mosaic.jpg?v=20261204)

<sub>Neighboring radars, one picture — live N0B composite</sub>

Alongside them: individual lightning flashes from the GOES satellite's lightning
mapper (fading as they age), cloud-to-ground lightning density, rotation tracks
and azimuthal shear, MESH hail size and 24-hour hail swaths, surface
precipitation type, and FLASH flash-flood recurrence intervals. Every gridded
layer draws its own scale and units.

## Features

### Warnings and alerting

- Each warning's `eventMotionDescription` is parsed into a storm-motion vector —
  warned-storm dot, projected 15/30/45/60-minute path, and ETA readouts to your
  saved locations.
- **Home marker with a watch radius**: mark one saved location as home and set
  how close a warning has to come (20 miles by default) — you're alerted when
  the polygon's *edge* reaches that ring, not only when it swallows your house.
  Every marker carries its own radius; home draws its ring on the map.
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
- Cross-sections in any moment, a CAPPI altitude slicer, and a 3D volume view.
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

![VIL density over the Mayfield supercell, computed from an archived 2021 volume](shots/derived.jpg?v=20261204)

<sub>VIL density over the Mayfield, KY supercell — computed here from the 11 Dec
2021 volume, four years after it was recorded.</sub>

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

A pane layout is a dozen clicks to rebuild — two sites, their products and
tilts, the overlays and field layers that go with them — and it is the same
dozen clicks every time. Save the arrangement from the command palette and
restore it in one.

Three are there on first run: **Chase** (reflectivity beside storm-relative
velocity, cameras locked), **National overview** (the MRMS mosaic under the
warnings), and **Analysis** (one storm at four heights). They adopt whichever
radar is on screen, and deleting them is final.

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

These captures show the current responsive web app in a 430 × 932 phone viewport,
recorded on December 4, 2026. They are browser captures, not native Android device tests.

![Current HookEcho mobile browser replaying archived Moore radar](shots/mobile/hero.gif?v=20261204)

<sub>**Mobile browser.** KTLX reflectivity from May 20, 2013, with the current
compact controls and the current warning boundaries.</sub>

![Current compact HookEcho radar controls in a mobile browser](shots/mobile/radar-mode.jpg?v=20261204)

**Current compact layout.** Playback and map controls stay close to the radar.
The site picker sorts nearby radar sites first.

[Map](shots/mobile/map.jpg?v=20261204) · [Layers](shots/mobile/layers.jpg?v=20261204) · [Alerts](shots/mobile/alerts.jpg?v=20261204) · [Station Inspector](shots/mobile/more.jpg?v=20261204-si)

#### Native Android captures

<img src="shots/android/map.jpg?v=20261204" alt="Current native Android HookEcho interface replaying archived Moore radar with the current warning boundaries" width="320">

Recorded December 4, 2026 in an Android 15 / API 35 Pixel 7 emulator, using an
x86_64 debug-signed APK with release-optimized Rust code. These show the actual
native Radar Focus layout, Station Inspector, and Map Margin over the KTLX archive from May 20, 2013.
They do not represent physical-device or signed-release validation.

[Playback GIF](shots/android/hero.gif?v=20261204) · [Layers](shots/android/layers.jpg?v=20261204-si) · [Alerts](shots/android/alerts.jpg?v=20261204) · [Station Inspector](shots/android/more.jpg?v=20261204-si)

The native Android build shares the radar data and renderer and also includes:

- Every tool window — soundings, cross-sections, settings, the site picker — is
  a full-screen surface, because that is what the compact width class is for.
- Real `WindowInsets`, including the keyboard, so a focused field rises above it.
- The real system IME through GameActivity: autocorrect, suggestions, and every
  language the phone has, instead of NativeActivity's raw ASCII key events.
- Predictive back: back dismisses the innermost surface, and with nothing open
  Android draws its own home-screen preview as you drag.
- Long-press to inspect, double-tap-drag to zoom, and haptics on the scrubber
  ticks, the sheet snaps and a new warning.
- Give it the width of a tablet or a landscape phone and the sheet becomes a
  docked side rail instead.
- Native GPS for chase mode, and opt-in background alerting: a foreground
  service watches your saved locations and notifies you with the app closed,
  tiered by watch / warning / emergency, tapping through to the storm.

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
credentials, and a topic prefix), then restart.

| Topic | Retained | What it carries |
|---|---|---|
| `<prefix>/status` | yes | the whole `--status` report as JSON, every five minutes |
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

A hosted build of `main` runs at **<https://app.hookecho.io/>** if you only
want to look at it.

The app also builds for wasm and runs on a canvas — the same `HookEchoApp`, not
a cut-down viewer. Build it and serve it:

```sh
cargo install wasm-bindgen-cli   # once
./scripts/web/build.sh
cargo run --release -- --serve 8080 --web-root web
```

Then open <http://localhost:8080>. Radar, the vector basemap, alerts and point
forecasts all work: the Level 2 buckets and `api.weather.gov` allow cross-origin
requests. **Live chunk streaming works too**, so a browser tab updates sweep by
sweep during a scan rather than waiting out the whole volume. Settings persist to
`localStorage`, and alert sounds and spoken warnings play through the browser's
own audio and `speechSynthesis`. "Use my location" and chase follow-me work too,
off the browser's own Geolocation, and "Post alerts to the desktop" posts real
browser notifications. Both permissions are asked for at the moment you turn the
thing on and never before. It is also **installable**: a manifest and a
service worker put it on the home screen or in its own window, and precache the
app shell so a launch with no signal still opens the map instead of a browser
error. Basemap tiles are cached too, so a second visit draws the map without
re-downloading geography that has not moved. Radar, satellite and everything else
through the proxy stay on the network, because a cached radar frame is a wrong
radar frame.

This is a **core viewer**, though, not parity.
Settings bundles, color tables and CSV/GPX exports import and export through the
browser's own file picker and downloads — an imported `.pal` has no path to live
at, so its content rides in the settings and survives a reload like everything
else there. There is still no filesystem, though, so volume caches are
memory-only and marker icons and custom alert sounds (both of which are files the
app reopens later) stay off; there is no camera or plugin support; and any feed whose host refuses
cross-origin requests simply doesn't load. Anything that needs those is on the
desktop and Android builds.

#### Hosting it yourself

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

Every action in the command palette is bindable, and the defaults are listed in
Settings → Hotkeys. `?` opens the cheat sheet over whatever is on screen. The
ones worth knowing before you look:

| Key | What it does |
| --- | --- |
| `←` `→` | step one frame |
| `R` | instant replay from the in-RAM buffer |
| `Page Up` / `Page Down` | tilt up / down |
| `1`–`6` | products: reflectivity, velocity, spectrum width, ZDR, PHI, CC |
| `Ctrl+S` | open and focus global search |
| `L` | the panel |
| `A` | the alert panel |
| `Z` | cycle the basemap |
| `M` | mute |
| `F3` | change site |
| `?` | cheat sheet |

The whole interface is reachable from the keyboard, and the widget tree is
published to screen readers (AT-SPI on Linux, UI Automation on Windows). There
is a **High contrast** theme in Settings → General for low vision and for
reading the screen in direct sun, an **OLED black** theme for night use, and
colorblind-safe reflectivity and velocity color tables in Settings → Palettes
(a viridis ramp whose brightness rises with dBZ, and a blue/orange diverging
velocity table — red/green diverging tables do not survive protan or deutan
vision).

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
- `scripts/shots` — the screenshot harness that produced everything above.

Also worth reading: [docs/GUIDE.md](GUIDE.md) — the task-by-task user
guide, "how do I actually do this"; [docs/DATA.md](DATA.md) — every feed the
app decodes, with its cadence, latency and whether it needs a key;
[ROADMAP.md](../ROADMAP.md) — what's next and what isn't planned;
[ARCHITECTURE.md](../ARCHITECTURE.md) — how the code is shaped;
[CONTRIBUTING.md](../CONTRIBUTING.md) — how the
workspace fits together and what a patch has to clear;
[CHANGELOG.md](../CHANGELOG.md) — what changed per release;
[docs/promotion.md](promotion.md) — how a release is cut and announced.

## Verification

Every data-backed feature has a headless CLI verifier (renders a PNG or prints a
report without opening a window), e.g.:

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

The mode screenshots and clips above were recaptured on December 4, 2026
from the current app over real archive and live data. The scientific gallery
uses the same current code; capture commands and provenance are documented in [`scripts/shots/README.md`](../scripts/shots/README.md).

## Community

Questions, chase reports and arguments about which product to look at:
**[Discord](https://discord.gg/VNMW2Gyg4V)**. Bugs and feature requests belong in
[issues](https://github.com/d4vid87/hookecho/issues); longer-form discussion in
[GitHub Discussions](https://github.com/d4vid87/hookecho/discussions).

## License

GPL-3.0-only — see [LICENSE](../LICENSE).
