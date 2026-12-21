---
title: Troubleshooting
description: Step-by-step checks for missing data, slow playback, notification problems and useful bug reports.
order: 8
---

## The map opens, but radar is missing

1. Check the selected radar, product and time. Press **Go live** to leave archive
   playback, then try **Rain** with **Source** set to **Auto** on the toolbar.
2. Read the scan timestamp. No coloured echoes with a recent timestamp can mean
   there is no precipitation; it does not necessarily mean the app is broken.
3. Try a neighbouring radar. A single radar can have missing or delayed scans.
4. Check your connection. HookEcho needs network access to public weather feeds.
   If several sites fail, try again after checking your network or VPN settings.

For an old event, not every radar, product or time is available. CC and ZDR are
not present in volumes recorded before that radar's dual-polarization upgrade.

**Missing a shortcut?** Tap the interface name at the top of the map and choose **Customize bottom bar**, or press **T**. Switch **Hidden** to **Visible** to bring the bar back. Under **All buttons**, tap the eye beside a shortcut and choose **Done**. Some shortcuts appear only in a specific mode, such as **Go live** during replay.

**Seeing a tilted map instead of a volume?** In the [full web app](https://app.hookecho.io/), choose local **Radar**, a live NEXRAD station and **Reflectivity**. Center the storm and tap **3D** or **Live storm volume**. A completed Level II scan can arrive later than the map’s latest sweep. In the native app or during replay, use [Storm profile](/docs/storm-analysis/#examine-hail-and-vertical-structure) for a point comparison.

## Warnings or boundaries are missing

1. Open **Warnings** and check the area selector and category filters. Choose **All** to include statements and search by event, area or topic.
2. Check the feed status. **Loading…** can show alerts before county boundaries arrive. **Partial** means some boundaries are unavailable. **Delayed** means the latest update failed. The app retries automatically.
3. If outlines are visible without shading, zoom out. The default fill fades away by zoom 7.35. **Map & colors → Alerts → Reset** restores the default style, fill and cutoff.
4. If coverage is uncertain, check [National Weather Service alerts](https://www.weather.gov/) directly.

## The national mosaic or a layer looks empty

Local **Radar** starts with the selected station. Tap **MRMS** and watch the station card for **Loading MRMS**, the mosaic time or **Retry**. **National Overview** starts with MRMS on. Switch from **HRRR forecast** back to **Live radar** for observations.

In **Analysis**, select the pane you want, then check **Layers**. Each view remembers its own switches. In **Storm environment**, compare valid times and pin a reading. A value of zero is different from **No data**.

## Samsung Family Hub radar and screen timeout

Open [full radar for Family Hub](https://app.hookecho.io/?hub=1) in the
fridge browser and bookmark it. This link also works if the browser does
not identify itself as a Family Hub. Close old radar tabs first.

If the browser covers the bottom toolbar on a **Samsung RF27CG5900SR**,
bookmark [full radar for the RF27](https://app.hookecho.io/?hub=rf27).
This keeps the bottom bar and playback controls above the
browser buttons even if the fridge reports the full screen height.

The full viewer uses WebGL 2, keeps up to four live scans in memory, and
limits rendering to 30 frames per second on Family Hub. The playback
window may shrink for large scans. Your saved playback settings stay intact.

When you zoom out, the map draws fewer street details and simplifies tiny
alert outlines. Tap an alert to read it or zoom in for a closer look.
On live NEXRAD radar, **Auto** stays on Level III so zooming won't start a
large scan download. For additional elevations, tap the combined **Source**
and **Tilt** button and select **Level II**.

Leave the radar tab visible. HookEcho requests a screen wake lock and
tries again if the browser releases it. If the browser declines, tap the
radar to retry. Under the fridge’s **Settings → Display**, choose the
longest available delay before the cover screen starts. The browser and
the fridge can still turn the screen off.

If the renderer crashes again, try one fresh tab and check for a Samsung
software update. [Lite](https://app.hookecho.io/lite/) is optional if
your browser does not support WebGL 2.

## The browser app is blank or slow

Reload the page and try a current browser. To reduce radar work, use local **Radar** and a shorter window or fewer frames under **Controls → Settings → Playback**. If the viewer still cannot run on your device, try [HookEcho Lite](https://app.hookecho.io/lite/).

Lite offers a smaller set of radar features. It does not provide archive replay;
see [the browser guide](/docs/in-your-browser/) before switching.

## The radar is showing an old time

Press **Go live** on the toolbar. Archive playback and a manually selected scan
show past conditions. If the newest scan itself is old, try another radar and
check your connection.

The map shows the scan's age and source. During live viewing HookEcho hides a scan after 15 minutes and shows **Waiting for fresh radar** while the place and warning polygons remain visible. Include the date and time zone in a bug report.

## Notifications are not arriving

1. In **Places**, check that the location is saved and its watch radius reaches the warning area. Watches and advisories stay silent.
2. Check notification permissions and sound settings in your device.
3. Keep the tab open for in-app alerts. When available, opt into Web Push for a saved place, or use the Android background alert service.
4. Turn off **Controls → Settings → Warning preferences → Mute warning tone** and tap the map to allow browser audio. Existing warnings stay quiet when you first open the viewer.

Delivery depends on the device, network and receiving service. Urgent priority
does not guarantee that a phone will sound through every quiet-hours setting.
See [Alerts and notifications](/docs/alerts-and-notifications/) for setup.

## The SPC map is empty

Turn on **SPC** and check which day is selected. Outlook polygons appear only over areas in that forecast. Zoom out or open **National Overview** to see the country, then turn on SPC and choose the day. HookEcho displays any all-area status supplied by SPC, such as **No Thunderstorms Forecast**.

## Report a problem we can reproduce

[Open a GitHub issue](https://github.com/d4vid87/hookecho/issues/new) and include:

- HookEcho version or build, operating system, and browser version if applicable.
- Radar ID, product and tilt, and whether you were viewing live or archived data.
- Date, time and time zone of the scan.
- The steps you took, what you expected, and what happened instead.
- A screenshot or the relevant error text, if available.

Remove API keys, webhook tokens and private saved-location details before
posting screenshots or logs. For a usage question, ask in
[Discord](https://discord.gg/VNMW2Gyg4V).
