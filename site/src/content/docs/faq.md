---
title: FAQ and glossary
description: Common questions, common problems, and where to find what all the abbreviations mean.
order: 9
---

## Questions

**Is it free? Is there an account?**
Yes, and no. HookEcho is open source under the GPL 3.0 licence. There's no account,
no subscription and no telemetry — the app talks to the public NOAA and National
Weather Service feeds directly from your machine.

**What's a hook echo?**
The signature the app is named after. A supercell's rotating updraft wraps
precipitation around itself, and on reflectivity that wrap draws a hook curling
off the back-right of the storm. It was one of the first radar signatures ever
tied to tornadoes, and it's still one of the first things a forecaster looks for.

**Where does the data come from?**
The viewer uses NEXRAD Level II and Level III for individual radar sites, MRMS for the national mosaic and analysis grids, official National Weather Service warnings, and Storm Prediction Center outlooks.

**How do I change the SPC outlook day?**
Tap **SPC** on the bottom toolbar, then tap the day selector beside it. Choose **Day 1**, **Day 2**, or **Day 3**. SPC starts off in National Overview.

**Why is a street address marked approximate?**
In the radar app, the U.S. Census Geocoder estimates a point along a street segment for a numbered U.S. address. Check the result before using it to judge whether you're inside a warning. Town and ZIP code search in the app uses OpenStreetMap Nominatim. The forecast search on the HookEcho website uses Nominatim separately. Read the [privacy policy](/privacy/) for details.

**How far back does the archive go?**
June 1991. Any archived storm loads the same way the live one does. Products
that didn't exist yet — CC and ZDR before the dual-pol upgrade around 2012 —
aren't there for old events.

**Why does the SPC outlook stay current when I replay a storm?**
The viewer loads the current operational outlook. Historical radar and warning bulletins follow the archive time; the SPC outlook has its own issue and valid times.

## Things that look broken

Use [Troubleshooting](/docs/troubleshooting/) for missing scans, browser problems,
old timestamps, notifications, storage and a checklist for reporting bugs.

## Glossary

Every radar word has its own page now, with the related ones linked from it:

[CAPE](/glossary/cape/),
[CC (correlation coefficient)](/glossary/cc/),
[dBZ](/glossary/dbz/),
[Dealiasing](/glossary/dealiasing/),
[Dual-pol](/glossary/dual-pol/),
[Level 2 / Level 3](/glossary/level-2-and-level-3/),
[MESH](/glossary/mesh/),
[MRMS](/glossary/mrms/),
[NEXRAD](/glossary/nexrad/),
[Reflectivity (Z)](/glossary/reflectivity/),
[SRH (storm-relative helicity)](/glossary/srh/),
[Storm-relative velocity](/glossary/storm-relative-velocity/),
[TDS (tornado debris signature)](/glossary/tds/),
[Tilt](/glossary/tilt/),
[VCP](/glossary/vcp/),
[Velocity (V)](/glossary/velocity/),
[VIL](/glossary/vil/),
[ZDR (differential reflectivity)](/glossary/zdr/), and
[hook echo](/glossary/hook-echo/) itself.

[The whole glossary is here.](/glossary/)

## Still stuck?

Ask in the [Discord](https://discord.gg/VNMW2Gyg4V) — someone is usually looking at the
same storm you are. For a bug or a feature request,
[open an issue](https://github.com/d4vid87/hookecho/issues).
