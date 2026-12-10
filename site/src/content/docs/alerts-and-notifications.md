---
title: Alerts and notifications
description: Get told when weather is coming to a place you care about, without watching the screen.
order: 5
---

Open **Controls → Find a location** to use your position or search by U.S. address, town, or ZIP code. Select a result to open its radar, or choose **Save** to name it for later. Select a saved place to see its map and warning coverage. Use **Edit** to set it as Home or adjust the Home watch radius.

## Finding the warning that affects you

The map shows the selected location and any warning that applies to it. If a tornado warning and a severe thunderstorm warning overlap, **Warning details** opens the tornado warning first and lets you select the other warning below.

A tornado warning that covers the chosen location shows a red banner, briefly pulses the polygon, and can play a short alert tone. A nearby tornado warning can show a quiet banner if its edge is within 25 miles and the reported storm motion is toward the chosen place. **Controls → Settings → Warning preferences → Mute warning tone** silences the in-app tone.

Select a polygon or open **Warnings** to read the affected area, timing, official bulletin, and any storm motion the source reported. A warning panel shows **Storm motion not reported** when the bulletin omits it.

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

Save a marker, check notification permission
in your operating system. Where the site has Web Push enabled, open a saved
place and select **Notify me about this place** for closed-tab delivery. On
iPhone and iPad, install HookEcho on the Home Screen first. Android background
alerts need the background service enabled. If delivery fails, follow the
[notification checklist](/docs/troubleshooting/#notifications-are-not-arriving).
