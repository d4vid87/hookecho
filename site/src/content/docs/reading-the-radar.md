---
title: Reading the radar
description: Follow one echo through Rain, Velocity, Particle similarity and Drop shape. Learn what each pane measures and where readings can mislead.
order: 1.5
---

Open a [historical storm](/storms/), pause on a scan and choose **Analysis**. Tap one feature to pin the same point in all four panes. Inside an alert, choose **Pin readings** first.

## Start with Rain

**Rain intensity** shows reflectivity in [dBZ](/glossary/dbz/). A radar sends a pulse and measures how much energy comes back. Larger dBZ values mean stronger echoes. The size, number and type of particles all affect the return.

Read the scale above the map. You can change the colors in **Map & colors → Rain** without changing the numbers. Try following the edge of a band of echoes through several scans. Is it approaching your pin, moving past it or weakening?

## Compare motion in Velocity

**Radial velocity** measures motion along the beam. Find the selected radar site first. Negative readings are toward that site and positive readings are away. Motion across the beam can produce very little radial velocity.

A neighboring pair of strong inbound and outbound readings can suggest rotation. Check the same area on adjacent scans and compare it with the structure in Rain. A pair of colors by itself cannot establish a tornado.

## Look at the particles

Two more panes use [dual polarization](/glossary/dual-pol/) to compare the signal returned in horizontal and vertical orientations.

| Pane | What it measures | How to read it |
| --- | --- | --- |
| **Particle similarity** (CC) | Correlation between the returned signals | Values near 1 indicate similar returns. Lower values can occur in a mixture of particles, including melting precipitation or debris. |
| **Drop shape** (ZDR) | Difference between horizontal and vertical reflectivity in dB | Positive values can indicate wider, flatter drops. Near-zero values can occur with rounder or tumbling particles. |

For a strong echo, compare CC and ZDR at the pin. These measurements can help investigate hail, but neither gives hail size. For an estimate, use **Layers → Storm tracks** and select a tracked cell.

Low CC near strong reflectivity and rotation can support a debris signature. A low value alone cannot identify debris. Follow official warnings without waiting to see a radar signature. The [advanced analysis guide](/docs/storm-analysis/) walks through the checks.

## Change the height you sample

A station scans at a series of elevation angles, called **tilts**. The beam climbs with distance, so even a low tilt can sample high above a distant town.

Select **Level II** under **Source**, then choose an available **Tilt** to see one elevation. To compare several elevations at once, try one of these views.

- **Live 3D volume.** In the full web app, center a storm on live NEXRAD reflectivity, tap **3D** and select a return. Choose [Slice](/docs/storm-analysis/#examine-hail-and-vertical-structure) to see how the echo changes with height. Check the measurement times because the radar scans different heights in sequence.
- **Storm profile.** For a replay or a native app, open the tilted reflectivity map and select **Storm profile**. Move the crosshair over the feature to compare estimated beam heights above the radar. On the tilted map, taller **Intensity peaks** mean stronger returns on one sweep.

## Check for missing observations

A blank pane may mean the station never recorded that product. Older scans from before a site’s dual-polarization upgrade lack CC and ZDR. **Filtered** means a value fell outside the display limits. **No data** means there is no reading for that point. Check the [scan details](/docs/storm-analysis/#verify-the-scan) before drawing conclusions.

## Learn more from the National Weather Service

- [What radar shows](https://www.weather.gov/index.php/bmx/radar_aboutnwsradar_whatitshows): reflectivity and velocity.
- [Dual-polarization products](https://www.weather.gov/jan/dualpolupgrade-products): what CC and ZDR measure.
- [Tornado debris signatures](https://www.weather.gov/lmk/nws_radar_dualpol_tordebris): interpretation and limitations.
