---
title: Alerts and notifications
description: Set a watch radius, read a bulletin and check which sounds and notifications can reach you.
order: 5
---

Tap **Places** on the bottom toolbar and select a saved place to check its warning coverage. To add one, choose **Use my location**, **Pin map center**, or **Save** beside an address result. Choose a label and tap **Save place**.

Each saved place has its own radius control. Choose **5**, **10**, **20** or **50 mi**, or enter a distance. Changes on the card save immediately. To make a place your **Home**, tap the **Edit** pencil, choose **Home**, then tap **Save changes**.

## When the warning tone plays

The default in-app sound is the eight-second EAS attention tone. While the live viewer is open, a new warning can sound if its area overlaps the watch radius of **any saved place**, including Home, Work and custom places. Set the radius to **0** to hear only warnings that cover the saved point. Viewing a radar station, searching for an address or using an unsaved GPS position won't trigger the tone.

A warning sounds once even if it covers several places. An official increase in severity can sound again. Watches and advisories stay silent. Opening the app, reconnecting or editing a place won't replay existing warnings.

To silence the tone, go to **Controls → Settings → Warning preferences** and turn on **Mute warning tone**. Your browser may need a tap on the map before it allows sound.

## Finding the warning that affects you

The map shows the selected location and any warning that applies to it. If a tornado warning and a severe thunderstorm warning overlap, **Warning details** opens the tornado warning first and lets you select the other warning below.

A tornado warning that covers the chosen location shows a red banner and briefly pulses the polygon. A nearby tornado warning can show a quiet banner if its edge is within 25 miles and the reported storm motion is toward the chosen place.

Open **Warnings** to see alerts in the map view and at your saved places. The number on the button counts active warnings when the feed is current. Each warning counts once, even when it covers multiple places. **Within watch radius** means the warning comes close to your saved point without covering it.

Warnings appear first. Tap a category to filter the list or use the search icon to find an event, area or saved place. **Show on map** zooms to the affected area. **Past hour** opens recent warning activity.

Tap a warning, watch, advisory or statement on the map to open its full bulletin on the right. On phones it opens from the bottom. Where alerts overlap, you can switch between them in the panel.

**Special Weather Statements** show the weather topic above the affected areas by default. If the issuing office leaves out the subject, HookEcho looks for the hazard or opening sentence in the bulletin. You can search for a topic like “snow” in **Warnings → All**. **Read aloud** covers the weather before listing the areas.

The panel shows the affected area, timing, official bulletin, and any storm motion the source reported. A warning panel shows **Storm motion not reported** when the bulletin omits it.

Use the area selector in **Warnings** to focus on saved places, the map, a state or all loaded alerts. The three quick filters show tornado, severe thunderstorm and flash flood warnings. Coverage varies by region. Changing the list filters leaves your sound preferences alone.

Open **Storm history** on one of these warnings to review the preceding hour of revisions, reports and available radar evidence. Select a replay time to inspect a nearby scan when available. Gaps can reflect missing data.

For a live tornado or severe thunderstorm watch, check the **SPC watch** section for the initial radar graphic and watch-wide probabilities. The graphic shows conditions at issuance. Use the current bulletin to check affected counties and expiration.

## Keep the radar visible under warnings

Choose **Map & colors → Alerts** to preview eleven polygon styles for warnings, watches and advisories. **Veil** starts at 100% fill strength. The shading fades between zoom levels 6.35 and 7.35. The outlines and any labels stay visible.

To choose a different cutoff, zoom to the scale where you want clear radar and tap **Use map**, or drag **Fade-out zoom**. Set **Fill opacity** to 0% to clear the fill at every zoom. Tap **Reset** to restore the defaults. These changes leave sound and delivery settings alone.

If the warning list says **Partial** or **Delayed**, see [how to check the feed](/docs/troubleshooting/#warnings-or-boundaries-are-missing).

## Reading storm tracks

For live tornado and severe thunderstorm warnings, a ring marks the reported storm position when recent motion data is available. The dashed blue line shows where the storm could move at the same speed and direction. **+15**, **+30** and **+45** count minutes from the report. The line ends earlier if the warning expires.

Under **Controls → Settings → Warning preferences**, choose **15 min**, **30 min**, **45 min** (default) or **Off**. Turning off tracks leaves the warning outlines visible.

See the [watch and warning guide](/alerts/) for the map outlines.

## Notification delivery

The in-app banner and tone work while the viewer is open. Where Web Push is enabled, open a saved place and select **Notify me about this place** to request notifications when the browser tab is closed. On iPhone and iPad, install HookEcho on the Home Screen first. Permissions and delivery depend on the device and browser.

## On your phone

Opt into the background service and Android notifies you with the app closed,
tiered watch / warning / emergency, and tapping through takes you to the storm.
Use Android notification settings to change notification sound or vibration. A home-screen
widget shows what's warned at your saved locations. See
[On your phone](/docs/on-your-phone/).

## On a machine you leave running

The desktop build keeps alerting from the tray. If you want the map itself
available elsewhere on your own network, `--serve` publishes it as a local HTTP
endpoint.

## Check your setup

Check the saved marker and its watch radius first. Then check sound and notification permissions on the device. If delivery fails, follow the [notification checklist](/docs/troubleshooting/#notifications-are-not-arriving).
