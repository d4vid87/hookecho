---
title: In your browser
description: HookEcho runs as a web app at app.hookecho.io — live data, nothing to install.
order: 7
---

[**app.hookecho.io**](https://app.hookecho.io) is the whole application compiled
to WebAssembly, running on live data, with nothing to install and no account.
It's the fastest way to try it, and it's a perfectly good way to *use* it.

## What you can do

Choose a live radar site, switch between rain intensity and velocity, and see current warnings. Use **Places** on the bottom toolbar to search or manage saved places. The **Source** and **Tilt** button opens the radar source options and elevation grid. Open **Controls** for **National Overview** or four linked **Analysis** panes. Under **Settings**, adjust playback, display, and warning preferences. Turn on **SPC** and select **Day 1**, **Day 2**, or **Day 3** to display the current convective outlook.

See [Radar and Analysis modes](/docs/radar-and-analyst/) for the controls shared with the installed viewer.

## On an old machine

[**app.hookecho.io/lite/**](https://app.hookecho.io/lite/) is a second, much
smaller page for hardware the full app asks too much of. It needs no WebGL and
downloads about seventy kilobytes instead of five megabytes, because it draws
the radar on the processor rather than the graphics card.

You get an animated loop of the last six scans, reflectivity or velocity, a
picker for every NEXRAD site, three fixed zoom levels, and the tornado, severe
thunderstorm and flash flood warnings currently in view. There's no panning, no
archive and no other product — for those, use the full app or the desktop build.

## What's different

The browser asks before sharing your position. If that permission is unavailable, choose a saved Home location or search for a town or ZIP code. Keep the page open to receive in-app warning cues. Where Web Push is configured, a saved place can subscribe separately to notifications. See [Alerts and notifications](/docs/alerts-and-notifications/).

Settings you change in the browser stay in that browser, on that machine.

## Putting a radar on your own page

Adding `?embed` to the URL strips the chrome and throttles the app when it
isn't visible, which is what you want inside an `<iframe>` on a dashboard. The
same `#goto` deep links the app uses for sharing work in the browser too, so you
can link straight to a site, a product and a moment in time.
