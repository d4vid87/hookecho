---
title: Reading the radar
description: Follow one echo through Rain, Velocity, Particle similarity and Drop shape. Learn what each pane measures and where readings can mislead.
order: 1.5
---

Open **Controls → Replay radar tour** to practice with the Moore, Oklahoma, storm. For a longer exercise, open a [historical storm](/storms/), pause on a scan, and choose **Analysis**. Pick one feature and tap it to pin the same point in all four panes. Inside an alert, choose **Pin readings** first.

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

For a live NEXRAD example, select **Level II** under **Source**, then choose an available **Tilt**. In **Rain**, open **Storm profile** in the tilted map controls (on the web choose **3D**, then **Map**). Then move the crosshair over the feature to compare readings by estimated beam height. The peaks in the ordinary Tilt map represent return strength. Use the profile for height information.

## Check for missing observations

A blank pane may mean the station never recorded that product. Older scans from before a site’s dual-polarization upgrade lack CC and ZDR. **Filtered** means a value fell outside the display limits. **No data** means there is no reading for that point. Check the [scan details](/docs/storm-analysis/#verify-the-scan) before drawing conclusions.

## Learn more from the National Weather Service

- [What radar shows](https://www.weather.gov/index.php/bmx/radar_aboutnwsradar_whatitshows): reflectivity and velocity.
- [Dual-polarization products](https://www.weather.gov/jan/dualpolupgrade-products): what CC and ZDR measure.
- [Tornado debris signatures](https://www.weather.gov/lmk/nws_radar_dualpol_tordebris): interpretation and limitations.
