---
title: Warnings near you
description: Learn why a storm can trigger a tone outside your neighborhood and how to tell which places a warning covers.
order: 9
---

## Coverage

Open **Places** and save a location. Check the pin against nearby streets. A radius of **0 mi** limits checks to the pin. A larger circle can intersect a warning even when the pin sits outside it. Adjust each place separately.

In **Warnings**, filter by map, saved places or state. Select **All** to broaden the list. Choose a bulletin and use **Show on map** to locate the boundary. Read the affected area, instructions and expiration. Overlapping alerts open with the tornado warning first.

> If a tornado warning covers you, [take shelter immediately](https://www.weather.gov/safety/tornado-ww). Keep multiple ways to receive official warnings.

## Sound rules

While live radar is open, a newly issued warning that overlaps any saved radius can trigger the eight-second attention tone. A search result or unsaved GPS location alone won’t activate it. Check **Work** and other saved points if you hear a tone far from home.

One warning covering several places sounds once. A severity increase can trigger it again. Watches and advisories stay quiet. Reconnecting, opening the app or moving a pin won’t play older warnings.

Under **Controls → Settings → Warning preferences**, use **Mute warning tone** for silent viewing. Filtering the alert list only changes which events you see.

## Map details

Select **Past hour** for recent activity or **Storm history** on a supported warning for earlier bulletins and reports. Check the issue time of an SPC watch graphic before comparing it with current radar.

A ring marks a reported storm position. The dashed line extends that motion for 15, 30 or 45 minutes from the report, stopping at expiration if earlier. The storm can change direction. Adjust the line under **Warning preferences**. If no motion was reported, consult the bulletin for the affected area.

In **Map & colors → Alerts**, the Veil fill fades between zoom 6.35 and 7.35. Zoom to a comfortable scale and choose **Use map** to set the cutoff. Set **Fill opacity** to zero to leave just the outlines across the map.

## Delivery

- **Web** · On a saved place, select **Notify me about this place** when offered and grant permission. On iPhone or iPad, add the site to your Home Screen and launch it there first.
- **Android app** · Choose push notifications for delivery with HookEcho closed. You can also use on-device checks. Enabling both may produce duplicate alerts.
- **Desktop** · Keep HookEcho running in the tray. Quitting the application ends its local monitoring.

## Push notifications on Android

1. Open **Warnings → Warning notifications** or **More → Places**. Save your watch areas.
2. Open **Push notifications**. Choose **Enable HookEcho push** or **Switch to HookEcho** and allow notifications. HookEcho checks Firebase delivery before switching an existing Chrome connection.
3. Return to HookEcho and check the saved area count. Choose **Send push test**, close HookEcho and look for the test after about 15 seconds.
4. Repeat on each phone you use. **Sync areas** sends changes now. **Disconnect** removes this phone’s subscription and saved areas from the server.

Push is optional. It checks for NWS warnings and emergencies about every 30 seconds and covers up to 20 saved areas. [How HookEcho handles your areas](/privacy/). Warnings with a boundary are checked against the saved circle or drawing. For zone-only warnings, the center or first drawn point determines coverage. A warning elsewhere in the area can be missed. Google Play services delivers messages directly to HookEcho. Android controls their sound. After using Android’s Force stop, reopen HookEcho to resume delivery. HookEcho’s local quiet hours apply to on-device checks only.

## Chrome push on Android

Existing Chrome connections keep working until you switch or disconnect. If your build only offers **Connect Chrome**, grant the site permission and keep Chrome notifications enabled. Chrome can filter these messages. Direct HookEcho push does not require Chrome.

## Test settings

Check the radius on each card, the app’s mute setting and the device volume. Interact with the browser page once to allow sound. Look for a feed status message. The backup feed can draw affected areas without sounding the tone.

If a message didn’t arrive, record the place label, time zone and bulletin ID. Use the [delivery checklist](/docs/troubleshooting/#silent-alerts) before changing your saved locations.
