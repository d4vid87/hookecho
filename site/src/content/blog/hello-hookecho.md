---
title: "Hello, HookEcho"
description: "A free, open-source weather radar app that talks straight to the public NOAA feeds — why it exists, and who it's for."
date: 2026-08-26
image: /shots/hookecho-radar.webp?v=20261216
---

Every radar app on your phone is somebody's business model. The data underneath
them is free — the United States operates 150-odd Doppler radars and publishes
every sweep of every one of them, for nothing, to anyone — and yet the way most
people see that data is through an app that wants a subscription, an account, or
a look at where you've been.

HookEcho is what happens when you cut all of that out. It's a radar viewer that
talks to the NOAA and National Weather Service feeds directly, from your own
machine. No account. No subscription. No telemetry. The source is available under GPL 3.0.

## Weather radar for everyone

There are two kinds of radar software. The consumer apps show you a blob of
green and a chance of rain. The professional ones — the ones storm chasers and
broadcast meteorologists use — show you everything, and expect you to already
know what a correlation coefficient is.

HookEcho tries to be one program that's both, by putting the depth where you go
looking for it instead of in your way.

Open it and it finds your nearest radar and starts the loop. That's the whole of
setup: one question, and it answers that one itself if you let it use your
location. If all you want is to know whether the rain is going to reach you
before you get home, you are already done.

Choose **Analysis** on the bottom toolbar for four linked panes, Level II elevations, dual-polarization products, and additional storm tools. **National Overview** shows the MRMS mosaic and current warnings. **SPC** adds a Day 1–3 outlook, and past scans are available from the NOAA archive back to June 1991.

## What it runs on

Windows, macOS, Linux, Android — and the browser, where the whole thing runs as
WebAssembly on live data with nothing to install. Try it at
[app.hookecho.io](https://app.hookecho.io) before you download anything.

## Where the data comes from

NEXRAD Level II and III supply local radar. MRMS supplies the national mosaic and gridded products. The NWS provides warnings and SPC supplies convective outlooks. The app renders the radar on your device. Its browser build uses a weather proxy where upstream requests require it.

## Start here

- [Getting started](/docs/getting-started/) — the ten-second version.
- [Reading the radar](/docs/reading-the-radar/) — what the colours mean.
- [The source](https://github.com/d4vid87/hookecho) — it's all there.

If something's broken or missing, [say
so](https://github.com/d4vid87/hookecho/issues). That's the whole feedback
mechanism, and it works.
