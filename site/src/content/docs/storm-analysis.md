---
title: Advanced storm analysis
description: Build a four-product workspace, verify the source and scan time, and investigate storm structure with linked views.
order: 2.5
---

Start with a question about one storm. Use **Controls → Analysis** to compare measurements and revisit the same feature through successive scans.

## Build the workspace

1. In **Radar**, tap a station marker or choose **Controls → Radar sites** to select a radar near the storm.
2. Select **Controls → Analysis**. Four panes open with **reflectivity**, **velocity**, **correlation coefficient (CC)**, and **differential reflectivity (ZDR)**. Their map positions and playback are linked.
3. Use play/pause or the previous and next scan buttons to revisit the same feature. Select a pane, then open **Controls → Products** to show a different radar product.
4. Open **Controls → Settings → Radar detail → Elevation** to compare available tilts across the panes. Choose **Controls → Radar** to return to a single map.

![Four linked radar products in the HookEcho Analysis workspace](/shots/hookecho-analysis.webp?v=20261209)

*Archived KTLX radar from the May 20, 2013 Moore event.*

For local and national map controls, see [Radar and Analysis modes](/docs/radar-and-analyst/).

## Verify the scan

Before comparing a pattern, establish what each pane is showing.

| Check | What to record |
| --- | --- |
| Source | Radar site and product. A different site views the storm from a different direction. |
| Scan time | Read each pane's displayed scan time and any reported linked scan offset. The products can be sampled seconds apart. |
| Product and units | Read the product name and its legend. A palette color is not a measurement on its own. |
| Tilt and range | Record the selected elevation angle and the storm's distance from the radar. |
| Processing | Note storm-relative velocity, thresholds, smoothing, or other enabled settings when comparing views. |

If the app reports old data, or a pane has no valid scan, resolve that before interpreting apparent changes. Use [Troubleshooting](/docs/troubleshooting/) for loading and freshness problems. **Go live** returns playback to the newest available scan; always check its timestamp.

## Investigate rotation and debris

Begin with storm shape in reflectivity, then examine the corresponding velocity pattern. Compare successive scans rather than relying on one frame. Storm-relative velocity is another view of the same motion with the storm's estimated translation removed; note when it is enabled.

A low-CC area warrants comparison with both rotation and reflectivity at the same location. Low CC alone does not identify tornado debris. A debris signature can be less evident for weaker tornadoes or storms far from the radar. See the [NWS tornado debris example](https://www.weather.gov/lmk/nws_radar_dualpol_tordebris) for the combined interpretation.

> Follow official NWS warnings. Do not wait for a radar signature before acting on a warning, and do not treat a detection label as a confirmed tornado report.

## Examine hail and vertical structure

Compare reflectivity with ZDR and CC. These products describe different properties of the returned signal; use them together instead of treating a single color or cutoff as a hail-size estimate. The [NWS dual-polarization reference](https://www.weather.gov/jan/dualpolupgrade-products) explains what the products measure.

Move through the available tilts and keep the feature geographically aligned. Remember that beam height increases with distance from the radar. Differences across tilts can reflect sampling geometry as well as storm structure.

Open **Controls → MRMS** in Analysis for estimated hail size or rotation tracks. Compare those fields with the radar panes and their source times. Read [Reading the radar](/docs/reading-the-radar/) for product definitions and interpretation limits.

## Add warning and scan context

- Open **Warnings** to read official bulletins. Use [Alerts and notifications](/docs/alerts-and-notifications/) to configure saved-place alerts.
- Step through neighboring scans to distinguish a persistent feature from a momentary one.
- Record the site, scan time, products, and tilts with your analysis.
- For a historical case, follow [Replay something that already happened](/docs/getting-started/#replay-something-that-already-happened). Check which products exist for that radar and date.

## Where the roadmap goes next

The [U.S. Analyst roadmap](https://github.com/d4vid87/hookecho/blob/main/docs/us-analyst-roadmap.md) describes the longer-term workstation direction: explicit data provenance, synchronized analysis, deeper radar products, satellite and model comparisons, and repeatable historical verification.

That document includes future work. Use the [current issue roadmap](/roadmap/) and [changelog](/changelog/) to distinguish planned capabilities from shipped changes; this guide covers the documented workflow available now.
