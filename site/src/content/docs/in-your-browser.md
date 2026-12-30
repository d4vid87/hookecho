---
title: In your browser
description: HookEcho runs as a web app at app.hookecho.io — live data, nothing to install.
order: 7
---

[Open HookEcho](https://app.hookecho.io/) in a browser without an account or installation. New browser profiles start with **Midnight** on phones and **Station console** on larger screens. Both use the **Midnight** theme by default. Pick a location to go live. HookEcho remembers your choices in this browser.

On phones, tap the **HookEcho logo** to [switch between five layouts](/docs/on-your-phone/#getting-around). Use **More → Set up workspace** to change your layout or location. All five layouts offer 12 themes, with Midnight selected by default.

In Station console, choose **Views** beside **Playback** to [switch views](/docs/getting-started/#change-the-interface) with **Radar**, **National**, **Dual** and **Quad**. Use the layout icon beside **HOOKECHO** to switch templates and the **Edit layout** pencil to arrange the controls.

On desktop, open **Themes** to choose a map with matching controls. **Keep current location** preserves the area you’re viewing. Choose **Palettes** in any of the ten templates to change radar colors and alert styles. In Inset, use **Map & colors**.

## What you can do

In **Station console**, choose a station or product on the left. Use **Replay** in the top bar to explore past scans. In **Inset**, use **Locate me** or **Replay** at the top of the local radar map to find your position or replay a past date. Tap the product name below the station code to change measurements.

To [look inside a storm](/docs/storm-analysis/#examine-hail-and-vertical-structure), choose **Reflectivity** at a live NEXRAD station, center the storm and tap **3D**. The full web app combines several radar elevations from a completed Level II scan. During replay, **3D** opens the tilted map. Use **Profile** there to compare heights at a point.

| To use | Midnight on a phone | Inset on a larger screen |
| --- | --- | --- |
| Saved places | **More → Places** | **Places** |
| Radar source and elevation | Tap the station, then **Source & tilt** | **Source / Tilt** |
| Linked radar products | **Compare** for two or four panes | **Dual** or **Quad** |
| National mosaic | **More → National** | **National** |
| Forecast playback | **Models → Play loop** | **Layers → Models → Play loop** |
| Convective outlook | **More → SPC outlook** | **SPC** |

These paths use the default shortcuts. In Midnight, tap **More → Edit shortcuts** to put your most-used tools on the dock.

See [Radar and Analysis modes](/docs/radar-and-analyst/) for the controls shared with the installed viewer.

## On an old machine

If the main viewer is slow or WebGL is unavailable, try [HookEcho Lite](https://app.hookecho.io/lite/). It runs without WebGL and offers a six-scan loop, reflectivity or velocity, a NEXRAD station picker and three fixed zoom levels. It includes tornado, severe thunderstorm and flash flood warnings in view.

Return to the [main viewer](https://app.hookecho.io/) for panning, archived storms, [Forecast tools](/docs/forecast-tools/) and four-pane Analysis. For a Samsung Family Hub, start with the [Family Hub setup steps](/docs/troubleshooting/#samsung-family-hub-radar-and-screen-timeout).

## What's different

The browser asks before sharing your position. If that permission is unavailable, choose a saved Home location or search for a town or ZIP code. Keep the page open to receive in-app warning cues. Where Web Push is configured, a saved place can subscribe separately to notifications. See [Alerts and notifications](/docs/alerts-and-notifications/).

The viewer stores preferences in the current browser profile. Clearing site data can remove saved places and workspace choices. The browser loads some weather feeds through HookEcho’s proxy. See the [data source guide](https://github.com/d4vid87/hookecho/blob/main/docs/DATA.md) for details.

## Putting a radar on your own page

For a dashboard, use [the embedded viewer](https://app.hookecho.io/?embed). It hides the surrounding controls and reduces work while the frame is off screen.

```html
<iframe src="https://app.hookecho.io/?embed" title="HookEcho radar" width="800" height="500"></iframe>
```

Use [deep links](https://github.com/d4vid87/hookecho/blob/main/docs/technical-reference.md#deep-links) to choose a station, product and time. Check the visible timestamp when sharing an archived storm.
