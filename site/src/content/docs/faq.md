---
title: Radar questions
description: Find out where a scan came from, what a map label means and why two weather displays can disagree.
order: 11
---

## Data sources

**Who collects the weather observations?**
Individual U.S. station views use NEXRAD data. The national mosaic combines observations through MRMS. The National Weather Service issues the warning bulletins. Convective outlooks come from the Storm Prediction Center.

**Is there a charge to view a storm?**
HookEcho is free to use without an account. The project publishes its source code under GPL-3.0.

**Why the name HookEcho?**
Precipitation can curl around a rotating updraft and draw a hook on a reflectivity map. Look for the curve on the lower flank in the Moore lesson.

## Differences

**Why does my address land next door?**
The U.S. Census Geocoder can interpolate a house number along a street. Town and ZIP searches use OpenStreetMap Nominatim. Move the marker to the correct building before saving it.

**Why is an outlook dated today during a replay?**
The radar clock and the operational outlook use separate schedules. Check the SPC issue and valid dates. Switching the outlook day changes the forecast period independently of the radar.

**Can I look up a storm from the 1990s?**
The NEXRAD record begins in June 1991. Coverage depends on the station and date. Early observations predate the instruments needed for correlation coefficient and differential reflectivity.

**Why does my neighbor see a different color?**
Compare the product, site, elevation, frame time and scale. Two palettes can assign different colors to exactly the same value. A phone may also be displaying a cached frame during a download.

## Map vocabulary

**dBZ** gives the logarithmic strength of a reflectivity return. [Read the scale](/glossary/dbz/) before comparing colors.

**CC** describes the similarity of two polarized signals. [Correlation coefficient](/glossary/cc/) helps distinguish uniform regions from mixtures.

**CAPE** estimates the energy available to rising air. [Learn about instability](/glossary/cape/) and why a high reading alone cannot predict a storm.

Browse the [full glossary](/glossary/) for product codes, units and radar processing terms.

## More help

For an example you can repeat, [work through the Moore storm](/docs/storm-analysis/). If a display stays blank, [trace the problem](/docs/troubleshooting/) before posting.

Read the [privacy policy](/privacy/) for location handling. For a question about controls, ask in the [HookEcho community](https://discord.gg/VNMW2Gyg4V) and include your screen layout and device type.
