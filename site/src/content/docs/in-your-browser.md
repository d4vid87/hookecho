---
title: In your browser
description: HookEcho runs as a web app at app.hookecho.io — live data, nothing to install.
order: 7
---

[Open HookEcho](https://app.hookecho.io/) in a browser without an account or installation. Choose a layout, a theme and a location. **Harbor** and **Signal** are preselected. Search for an address, city, ZIP or radar ID, use GPS, or pick a saved place or station. Selecting a location opens live radar. The preview uses archived data. Open **Controls → Layout & theme** to change your workspace later. Choose **Keep current location** to stay on the same area. Themes change the controls. Radar palettes and alert styles stay under **Map & colors**.

## What you can do

Choose a live radar site, switch between rain intensity and velocity, and see current warnings. Use **Places** on the bottom toolbar to search or manage saved places. The **Source** and **Tilt** button opens the radar source options and elevation grid. Use the bottom toolbar to switch between **Radar**, **National Overview**, and four linked **Analysis** panes. Under **Controls → Settings**, adjust playback, display, and warning preferences. Turn on **SPC** and select **Day 1**, **Day 2**, or **Day 3** to display the current convective outlook.

See [Radar and Analysis modes](/docs/radar-and-analyst/) for the controls shared with the installed viewer.

## On an old machine

If the main viewer is slow or WebGL is unavailable, try [HookEcho Lite](https://app.hookecho.io/lite/). It runs without WebGL and offers a six-scan loop, reflectivity or velocity, a NEXRAD station picker and three fixed zoom levels. It includes tornado, severe thunderstorm and flash flood warnings in view.

Return to the [main viewer](https://app.hookecho.io/) for panning, archived storms, [Forecast tools](/docs/forecast-tools/) and four-pane Analysis. For a Samsung Family Hub, start with the [Family Hub setup steps](/docs/troubleshooting/#samsung-family-hub-radar-and-screen-timeout).

## What's different

The browser asks before sharing your position. If that permission is unavailable, choose a saved Home location or search for a town or ZIP code. Keep the page open to receive in-app warning cues. Where Web Push is configured, a saved place can subscribe separately to notifications. See [Alerts and notifications](/docs/alerts-and-notifications/).

The viewer stores preferences in the current browser profile. Clearing site data can remove saved places and tutorial progress. The browser loads some weather feeds through HookEcho’s proxy. See the [data source guide](https://github.com/d4vid87/hookecho/blob/main/docs/DATA.md) for details.

## Putting a radar on your own page

For a dashboard, use [the embedded viewer](https://app.hookecho.io/?embed). It hides the surrounding controls and reduces work while the frame is off screen.

```html
<iframe src="https://app.hookecho.io/?embed" title="HookEcho radar" width="800" height="500"></iframe>
```

Use [deep links](https://github.com/d4vid87/hookecho/blob/main/docs/technical-reference.md#deep-links) to choose a station, product and time. Check the visible timestamp when sharing an archived storm.
