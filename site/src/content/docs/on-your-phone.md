---
title: On your phone
description: Find mobile controls, save a location, check a storm and set up Android notifications.
order: 6
---

[Open radar in your phone browser](https://app.hookecho.io/) on iPhone or Android. For the native Android app, download `HookEcho-arm64-v8a.apk` from the [latest release](https://github.com/d4vid87/hookecho/releases/latest). It requires arm64 and Android 10 or newer. Follow the [installation steps](/docs/install/#android).

## Set up a place before you leave

1. In **Places**, search for a business with its city and state, or center the map and choose **Pin map center**. Check the marker before saving.
2. Save it as **Work**, **Custom** or another label. Choose its own radius, such as **20 mi**. Tap a saved place to return to that area.
3. Tap **Forecast** beside the place for a local forecast, or use the bottom toolbar’s [Forecast tools](/docs/forecast-tools/) for a forecast at the map center.

## Getting around

In **Sweep**, tap the legend beside **Play** to switch between **Reflectivity** and **Radial velocity**. Drag the timeline to review a scan. Tap the station code or a radar marker to change stations. The default bottom row includes **Radar**, **National** and **Analysis**.

Tap the interface name at the top to [switch layouts](/docs/getting-started/#change-the-interface) or choose **Customize bottom bar**. Use the arrows to move **Places** closer to your thumb. Tap an eye to hide a button, then **Done**. If you hide the entire bar, the same menu brings it back.

- Tap the combined **Source** and **Tilt** button to change the radar elevation. On live NEXRAD radar, choose **Auto**, **Level II**, or **Level III**. Tap an available angle in the grid.
- In the full web app, center live NEXRAD **Reflectivity** on a storm and tap **3D** to [inspect the volume](/docs/storm-analysis/#examine-hail-and-vertical-structure). Tap **Map** for the tilted map. In the native Android app, choose **Tilt** above the map. Use **Storm profile** with Level II reflectivity to check estimated beam heights. **2D** restores a flat, north-up map.
- Open **Controls** and tap **−** or **+** to change **Loop length** or **Speed**. Tap **Play** to see the result. Under **Settings → Playback**, choose a timed loop or adjust the hold on the newest scan.
- **National Overview** shows MRMS and active warnings across the country. Turn on **SPC** to choose a Day 1–3 outlook.
- **Analysis** opens four linked panes. Pinching or panning one pane keeps the others on the same place.
- Tap **Places** on the bottom toolbar to search for an address, use your location, or pin the center of the map. In **Original**, **Controls → Find a location** opens the same panel.
- Tap **Map & colors** to change the map, product palettes, station marker or alert shading.
- In **Layers**, turn on **Storm tracks** and tap a cell to inspect it. Choose **Map tools → Measure** to check the distance between two points.
- **Controls → Settings → Display** adjusts radar edges, opacity, and motion.
- **Warnings** opens the alert list. Tap a warning to read its details in the bottom sheet.

![Native HookEcho Android radar replaying the archived Moore storm](/shots/hookecho-android.webp?v=20261220)

*Native Android app on a Pixel 7 emulator. The button arrangement depends on your layout and shortcut settings.*

![Places in the mobile browser with address search, location access and a map-center pin](/shots/hookecho-mobile-location.webp?v=20261220)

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
