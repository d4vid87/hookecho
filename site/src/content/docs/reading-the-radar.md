---
title: Read a radar sweep
description: Learn what the colors measure, why a fast wind can look calm and how distance changes the view.
order: 5
---

## Echo strength

Imagine two showers lined up along a road. One paints a bright red stripe and the other appears green. Look at the scale first. On a reflectivity map, the higher **dBZ** value means more energy returned to the antenna.

Large particles can dominate a return. A patch of hail may look exceptionally bright. To estimate how long rain will last, follow the edges of the echo through several frames instead of judging by its brightest pixel.

## Wind direction

Switch to **Velocity** and find the radar site. Imagine drawing a line from it to your town. The reading tells you how quickly scatterers move along that line. Negative values point toward the antenna and positive values point away.

Wind blowing across the line can be fast while its measured radial speed is near zero. Try a second station and repeat the exercise. You have changed the viewing angle, which can change both the sign and magnitude of the reading.

Abrupt stripes that jump between opposite ends of the scale can occur when speed exceeds the measurable range. [Dealiasing](/glossary/dealiasing/) attempts to resolve those jumps.

## Particle clues

Dual-polarization radar compares horizontal and vertical signals. Pin a spot within a strong return and read these fields together.

- **CC** describes how closely the two signals agree. Uniform particles often give high correlation. Mixtures, weak signals and nonweather targets can reduce it.
- **ZDR** compares the horizontal and vertical return strengths in dB. Positive values often occur with wide, flattened drops.
- **KDP** tracks how the phase difference changes with distance along a ray. It can help locate heavy liquid precipitation.

For a worked comparison, try the [Moore replay](/docs/storm-analysis/). The [NWS product guide](https://www.weather.gov/jan/dualpolupgrade-products) explains common combinations.

## Beam height

Pick the lowest **Tilt** and move outward from the radar. The beam broadens and climbs relative to the ground. Even at a low elevation it may pass above a shallow shower far away. Hills can also interrupt the view.

Keep the pin still and raise the tilt. You’re sampling a higher part of the storm at a slightly different time. In **Radar detail**, check the reference for each height. A height above sea level includes the elevation of the station. A height above the antenna starts at the site itself.

## Blind spots

A wedge that stays empty through many frames may indicate blockage. Returns that cling to fixed features can be ground clutter. Examine an adjacent site and look at the unfiltered field before deciding an area is dry.

If CC and ZDR are missing throughout a historical case, check when the station received dual polarization. A change of palette cannot recover an observation the radar never recorded.
