---
title: FAQ and glossary
description: Common questions, common problems, and where to find what all the abbreviations mean.
order: 9
---

## Questions

**Do I need an account or subscription?**

No. HookEcho is free and open source under GPL-3.0. The [web viewer](https://app.hookecho.io/) runs without signing in. Native clients generally contact providers directly. The browser uses a HookEcho proxy for some feeds. Address searches send your query to a geocoding service.

**What's a hook echo?**

It’s a hook-shaped pattern in reflectivity that can form as precipitation wraps around a rotating updraft. Learn how to check the [velocity and particle measurements](/docs/reading-the-radar/) at the same location.

**Can I try a storm when the weather is quiet?**

Yes. Open **Controls → Replay radar tour** for guided practice on archived scans, or choose a [historical storm](/storms/) and explore it yourself. Use **Go live** after a replay to return to current observations.

**Where does the data come from?**
The viewer uses NEXRAD Level II and Level III for individual radar sites, MRMS for the national mosaic and analysis grids, official National Weather Service warnings, and Storm Prediction Center outlooks.

**How do I change the SPC outlook day?**
Tap **SPC** on the bottom toolbar, then tap the day selector beside it. Choose **Day 1**, **Day 2**, or **Day 3**. SPC starts off in National Overview.

**Why is a street address marked approximate?**
In the radar app, the U.S. Census Geocoder estimates a point along a street segment for a numbered U.S. address. Check the result before using it to judge whether you're inside a warning. Town and ZIP code search in the app uses OpenStreetMap Nominatim. The forecast search on the HookEcho website uses Nominatim separately. Read the [privacy policy](/privacy/) for details.

**How far back does the archive go?**
The NEXRAD archive reaches back to June 1991. Coverage depends on the station and date. Scans recorded before a station’s dual-polarization upgrade lack CC and ZDR.

**Why does the SPC outlook stay current when I replay a storm?**
The viewer loads the current operational outlook. Historical radar and warning bulletins follow the archive time; the SPC outlook has its own issue and valid times.

## Things that look broken

Use [Troubleshooting](/docs/troubleshooting/) for missing scans, browser problems,
old timestamps, notifications, storage and a checklist for reporting bugs.

## Glossary

Start with the label or unit you see on the map.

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

Ask a question on [Discord](https://discord.gg/VNMW2Gyg4V) or [open an issue](https://github.com/d4vid87/hookecho/issues). For a radar problem, include the station, product, scan time and time zone. Remove any private location details from screenshots.
