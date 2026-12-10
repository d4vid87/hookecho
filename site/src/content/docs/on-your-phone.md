---
title: On your phone
description: The Android app — the same radar, in your pocket and out in the field.
order: 6
---

The Android build is the same Rust application as the desktop one, with an
interface built for a phone. Install it from
[Releases](https://github.com/d4vid87/hookecho/releases/latest) —
`HookEcho-arm64-v8a.apk`, arm64, Android 10 or newer. See
[Install](/docs/install/) for the two ways to sideload it.

## Getting around

The viewer opens in live Radar mode. Tap a radar marker on the map, or use **Controls → Radar sites** to change stations. On the toolbar, tap **Rain** or **Velocity** to switch products and the play button to start or pause the loop.

- **Controls → Settings → Radar detail** selects Auto, Level II, or Level III on live NEXRAD radar. Select Level II for more **Elevation** choices.
- **Controls → Settings → Playback** sets the loop window or frame count, playback speed, and the hold time on the newest scan.
- **Controls → National Overview** shows MRMS and active warnings across the country. Turn on **SPC** to choose a Day 1–3 outlook.
- **Controls → Analysis** opens four linked panes. Pinching or panning one pane keeps the others on the same place.
- **Controls → Find a location** searches U.S. addresses, towns, and ZIP codes and manages saved places.
- **Controls → Settings → Display** changes the basemap, radar colors, opacity, and motion.
- **Warnings** opens the alert list. Tap a warning to read its details in the bottom sheet.

![Native HookEcho Android radar replaying the archived Moore storm](/shots/hookecho-android.webp?v=20261209)

*Native Android app on a Pixel 7 emulator. Both the browser and installed viewer use the same map controls.*

![The Find a location dialog showing address search and saved places in the mobile browser](/shots/hookecho-mobile-location.webp?v=20261209)

## Notifications with the app closed

Turn on the background alert service and the phone tells you about warnings for
your saved locations whether or not HookEcho is running, tiered watch / warning
/ emergency, with a tornado emergency arriving at urgent priority. Tapping a
notification opens the app at that storm. Android is asked for notification
permission only at the moment you switch an alert feature on — never at install.

A **home-screen widget** shows current radar and what's warned at your saved
locations, and there's a **quick-settings tile** for a one-swipe look.

## Keeping it fast

Use **Auto** for a quick first scan. The viewer can show a recent cached scan with its age while the latest scan loads. Use a shorter playback window or fewer frames if the loop is slow on your connection.
