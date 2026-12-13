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

## Samsung Family Hub radar and screen timeout

Open [full radar for Family Hub](https://app.hookecho.io/?hub=1) in the
fridge browser and bookmark it. This link also works if the browser does
not identify itself as a Family Hub. Close old radar tabs first.

If the browser covers the bottom toolbar on a **Samsung RF27CG5900SR**,
bookmark [full radar for the RF27](https://app.hookecho.io/?hub=rf27).
This keeps **Controls**, **Velocity**, and **Map & colors** above the
browser buttons even if the fridge reports the full screen height.

The full viewer uses WebGL 2, keeps up to four live scans in memory, and
limits rendering to 30 frames per second on Family Hub. The playback
window may shrink for large scans. Your saved playback settings stay intact.

When you zoom out, the map draws fewer street details and simplifies tiny
alert outlines. Tap an alert to read it or zoom in for a closer look.
On live NEXRAD radar, **Auto** stays on Level III so zooming won't start a
large scan download. For additional elevations, tap **Source** and **Tilt**
next to **Controls** and select **Level II**.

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

1. Confirm that the place is saved as a marker and that your alert rules cover it.
2. Check notification permissions and sound settings in your device.
3. Keep the tab open for in-app alerts. When available, opt into Web Push for a saved place, or use the Android background alert service.
4. For the in-app warning tone, check **Controls → Settings → Warning preferences → Mute warning tone**.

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
