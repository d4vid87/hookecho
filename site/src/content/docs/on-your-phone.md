---
title: On your phone
description: Find mobile controls, save a location, check a storm and set up Android notifications.
order: 6
---

[Open radar in your phone browser](https://app.hookecho.io/) on iPhone or Android. For the native Android app, download `HookEcho-arm64-v8a.apk` from the [latest release](https://github.com/d4vid87/hookecho/releases/latest). It requires arm64 and Android 10 or newer. Follow the [installation steps](/docs/install/#android).

## Getting around

Phones start with the **Midnight** layout and its OLED black theme. Choosing a location in setup starts live playback automatically. Tap **Rain intensity** above the timeline to change products, drag the slider to review a scan or tap **Play** to resume. Tap the clock for the archive. The crosshair finds your location.

Tap the **HookEcho logo** at the top left to switch layouts while keeping your map. HookEcho saves this choice separately from your desktop layout.

| Layout | What to try |
| --- | --- |
| **Midnight** | Open **Layers** for satellite and storm tracks, **Models** for forecast loops or **Compare** for two or four panes. |
| **Arc** | Tap **+** for a fan of shortcuts. The arrows move it to the other hand. |
| **Beacon** | Select a saved place to check nearby alerts. Use **Radius** to change the area you watch. |
| **Reel** | Step through radar scans. On live radar, tap **Forecast** to play model hours, then **Radar** to return. |
| **Tandem** | Pan two linked radar products together. Rotate for a side-by-side view or choose four panes from the grid. |

Use **More → Edit shortcuts** to assign three tools to the current layout. Selecting a tool already on the bar swaps its position. **Restore layout shortcuts** brings back the defaults. Tap **More → Set up workspace** to change your layout or starting location. All five layouts offer 12 themes, with Midnight selected by default.

## Set up a place before you leave

1. In Midnight, choose **More → Places**. Search for a business with its city and state, or center the map and choose **Pin map center**. Check the marker before saving.
2. Save it as **Work**, **Custom** or another label. Give each place its own radius, such as **20 mi**. Tap a saved place to return to that area.
3. Tap **Forecast** beside the place for a local forecast, or open [Forecast tools](/docs/forecast-tools/) for the map center.

## Inspect a storm

- Tap the **station** to check scan age, adjust the display filter or open **Source & tilt** for the elevation grid.
- In the full web app, center live NEXRAD **Reflectivity** on a storm and tap the cube to [inspect the volume](/docs/storm-analysis/#examine-hail-and-vertical-structure). Tap **Map** for the tilted map. On Android, the cube opens the tilted map. **Storm profile** shows estimated beam heights on Level II reflectivity.
- **Models** starts with HRRR simulated reflectivity. Tap **Play loop** to advance forecast hours. Check the run and valid times. Choose **Overlay observed radar** to compare forecasts with measurements.
- **Warnings** opens the alert list. Tap an alert to see its details. **Partial** means some alert areas may be missing from the map. **Backup** means the alternate NOAA feed is in use. It can show affected areas without the full bulletin and does not trigger warning tones.
- Open **More** for tools outside your shortcuts. Use **National** for a countrywide mosaic, **Map tools** to measure distance or sketch a track, and **Map & colors** for radar palettes and alert shading.

## Notifications with the app closed

In the native Android app, turn on the background alert service and the phone tells you about warnings for
your saved locations whether or not HookEcho is running, tiered watch / warning
/ emergency, with a tornado emergency arriving at urgent priority. Tapping a
notification opens the app at that storm. Android is asked for notification
permission only at the moment you switch an alert feature on — never at install.

A **home-screen widget** shows current radar and what's warned at your saved
locations, and there's a **quick-settings tile** for a one-swipe look.

For the browser app, check [Web Push availability and permissions](/docs/alerts-and-notifications/#notification-delivery). On iPhone, add the site to the Home Screen before requesting notifications.

## Keeping it fast

Use **Auto** for a quick first scan. The viewer can show a recent cached scan with its age while the latest scan loads. Use a shorter playback window or fewer frames if the loop is slow on your connection.
