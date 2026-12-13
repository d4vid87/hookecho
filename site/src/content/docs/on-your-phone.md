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

The viewer opens in live Radar mode. Tap a radar marker on the map, or use **Controls → Radar sites** to change stations. The bottom toolbar shows icons above their labels. Its top row holds **Controls**, the combined **Source** and **Tilt** button, **Places**, and **Map & colors**. In the row below, tap **Play** or **Pause** to control the loop and **Rain** or **Velocity** to switch products.

- Tap the **Source** and **Tilt** button just to the right of **Controls**. On live NEXRAD radar, choose **Auto**, **Level II**, or **Level III**. Tap an available angle in the grid to change the radar elevation.
- Tap **3D** below **Warnings** to tilt the map. In **Rain**, peaks show radar intensity. Tap **2D** to return to a flat, north-up map.
- Open **Controls** and tap **−** or **+** to change **Frames** or **Speed** in frames per second. Under **Settings → Playback**, choose a timed loop or adjust the hold on the newest scan.
- **Controls → National Overview** shows MRMS and active warnings across the country. Turn on **SPC** to choose a Day 1–3 outlook.
- **Controls → Analysis** opens four linked panes. Pinching or panning one pane keeps the others on the same place.
- Tap **Places** on the bottom toolbar to search for an address, use your location, or pin the center of the map. **Controls → Find a location** opens the same panel.
- Tap **Map & colors** on the top row of the toolbar to change the background map, choose colors for **Rain** and **Velocity**, and pick a radar marker under **Site**.
- **Controls → Settings → Display** adjusts radar edges, opacity, and motion.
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
