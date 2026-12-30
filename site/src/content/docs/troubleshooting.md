---
title: Get radar working
description: Separate a quiet sky from a stale feed, bring back a missing layer or find out why a notification stayed silent.
order: 10
---

## Scan status

Read the date and time beside the station first. Leave replay with **Go live** or, in Inset, **Archive**. Resume playback and move to the newest available scan. Set the product to rain and the source to **Auto**.

An empty map with a recent timestamp can be a perfectly good observation. Compare the view with a neighboring station. If both clocks have stopped, check the connection and whether a VPN or network filter is blocking weather feeds.

## Alert gaps

Open **Warnings**, choose **All** and clear any search or area filter. During loading, text may arrive before outlines. **Partial** indicates missing coverage. **Delayed** means a refresh failed and the viewer will retry. **Backup** can show areas without the full bulletin or sound.

For current warnings, check the [National Weather Service](https://www.weather.gov/) directly. If a polygon has an outline but no fill, zoom out or choose **Map & colors → Alerts → Reset**.

## Missing layers

Select the affected pane before opening **Layers**. Each view remembers its own choices. Switch from model playback to **Live radar**. In local radar, turn on **MRMS** and check the station card for a mosaic time or **Retry**. In National Overview the mosaic starts enabled.

For a blank outlook, turn on **SPC**, choose a day and zoom out. Check the valid period and whether a risk area reaches the map. For an archived scan, verify the product existed then. Early volumes can lack dual-polarization fields.

If **3D** opens a tilted map, check for a completed Level II reflectivity volume in the full browser app. A single sweep can arrive first. Use [Profile](/docs/storm-analysis/#cut-a-slice) while waiting.

## Small screens

Try a single fresh tab. In **Settings → Playback** cut the number of frames and shorten the loop. For browsers without WebGL 2 use [Lite](https://app.hookecho.io/lite/). Find hidden controls under **More** or restore a desktop shortcut with **T → Reset → Done**.

For Samsung, bookmark the [Family Hub viewer](https://app.hookecho.io/?hub=1). On an RF27CG5900SR with browser controls over the timeline, use the [RF27 layout](https://app.hookecho.io/?hub=rf27). The viewer caps rendering at 30 fps and keeps up to four recent scans. Auto stays with Level III to conserve memory.

Leave the tab visible and tap the screen to retry the wake lock. Extend the timeout under the fridge’s **Settings → Display**. The system can still put the panel to sleep.

## Silent alerts

Check that the affected point was saved before the warning arrived and that its radius overlaps the polygon. Look for **Mute warning tone** in Warning preferences. Check the app volume and any device focus mode.

For a closed tab, verify the place subscription and browser permissions. In Android, check the background service. An already active warning won’t sound just because you reopen the app. See [delivery options](/docs/alerts-and-notifications/#delivery).

## Get help

Before clearing browser storage, record your saved places and preferences. Clearing site data can erase both. Try another browser profile first to narrow down the cause.

[File a report](https://github.com/d4vid87/hookecho/issues/new) with your operating system, app build or browser version, layout, station, product, source and scan time with time zone. Describe the steps from opening the app through the unexpected result. Crop home addresses, coordinates and private links out of screenshots.
