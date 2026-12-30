# HookEcho field guide

[Open the app](https://app.hookecho.io/) · [Get an installer](../README.md#get-hookecho) · [Control reference](INTERFACE.md) · [Troubleshooting](https://hookecho.io/docs/troubleshooting/)

## Start with local weather

In [setup](https://app.hookecho.io/?setup), choose a layout and a theme, then enter a city, ZIP code or radar ID. Recent scans play as they arrive. Check the station code and time before reading the map.

[![Open sky desktop web layout with the Dallas replay paused. A full-width radar map sits above six tabs and playback controls.](tour/open-sky.webp)](tour/README.md)

*Open sky on desktop web • Dallas, October 20, 2019. [Recreate this screen](tour/README.md#locate-the-band).*

- **Desktop browser** · Open sky places the controls underneath the map. Try **Products → Velocity** or **Views → Dual**. The diagram next to the logo switches layouts.
- **Phone** · Midnight puts playback within thumb reach. Tap the logo to [compare five layouts](tour/workspace.md#fit-the-controls-to-your-hand).
- **Installed desktop app** · In Inset, use the station and product selectors in the upper left. [Find a control](INTERFACE.md#find-a-control) or [inspect a vertical profile](GUIDE.md#check-how-a-storm-changes-with-height).

## Learn by doing

| Start here | What you’ll do |
| --- | --- |
| [Replay the Dallas storm](tour/README.md) | Match the pane clocks to the original scans, pin readings near Plano and draw a cross-section. |
| [Build a workspace](tour/workspace.md) | Choose a template, dock Layers beside the map and change a product palette. |
| [Compare Hurricane Ian maps](tour/workspace.md#separate-the-map-from-the-radar) | Keep the storm paused and switch from black to a light map or aerial imagery. |
| [Try push-to-talk](voice-commands.md) | Download English recognition, enable your microphone and say “quad view” or “zoom in”. |

## Check the weather where it matters

**At home** · [Find a place](GUIDE.md#watch-a-storm-near-a-place), [set its radius](GUIDE.md#save-and-edit-places) and [read a warning](GUIDE.md#read-warning-information). Adjust [polygon shading](GUIDE.md#adjust-alert-polygons) and check [notification delivery](https://hookecho.io/docs/alerts-and-notifications/). Keep an independent official alert source available.

**In the field** · [Follow a cell](GUIDE.md#follow-a-cell-and-check-its-surroundings), [measure a path](GUIDE.md#use-map-tools) or [open Compass](GUIDE.md#field-mode). Before heading out, check [point forecasts](GUIDE.md#plan-with-forecast-tools) and [model differences](GUIDE.md#compare-model-forecasts).

**At the desk** · [Find a past scan](GUIDE.md#open-archived-radar), [compare four products](GUIDE.md#compare-four-radar-products) and [inspect a live volume](GUIDE.md#explore-a-live-storm-volume). Use the [volume controls](INTERFACE.md#live-storm-volume-controls) to investigate a return or [prepare a broadcast](BROADCAST_MODE.md).

## Understand a reading

- [Reading radar](https://hookecho.io/docs/reading-the-radar/) and the [glossary](https://hookecho.io/glossary/) explain the terms on the product scales.
- [Data sources](DATA.md) and [worldwide coverage](worldwide-radar.md) explain where the measurements come from, when they update and what varies by region.
- [Volume sampling](DATA.md#live-storm-volumes) and [validation results](VOLUME_VALIDATION.md) cover time offsets, missing elevations and beam height.

## Build or integrate

| Goal | Documentation |
| --- | --- |
| Run your own copy | [Technical reference](technical-reference.md) · [Web build](technical-reference.md#in-a-browser) · [Android build](../android/README.md) · [Full workbench](INTERFACE.md#optional-full-workbench) |
| Connect another screen | [Deep links](technical-reference.md#deep-links) · [Local API](local-api.md) · [Home Assistant](home-assistant/README.md) · [MQTT](technical-reference.md#over-mqtt) |
| Extend HookEcho | [Plugins](plugins.md) · [Sync](sync.md) · [Camera replay](camera-replay.md) · [Field registry](field-registry.md) · [Source contracts](source-contracts.md) |
| Check a change | [Contributing](../CONTRIBUTING.md) · [Verification](technical-reference.md#verification) · [Motion tests](map-motion-refinements.md) · [Device checks](device-release-checks.md) |
| Follow development | [Changelog](../CHANGELOG.md) · [Roadmap](../ROADMAP.md) · [Release promotion](promotion.md) |

<details>
<summary>Engineering history and design studies</summary>

- Radar delivery — [Freshness](radar-freshness-2026-11.md), [platforms](radar-freshness-platforms-2026-11.md), [sources](radar-freshness-research-2026-11.md), [reliability](radar-reliability-progress.md).
- Workstations — [Goals](us-analyst-roadmap.md), [implementation](us-analyst-implementation.md), [audit](analyst-ui-audit.md), [Radar Zeta](radar-workspace.md), [usability](ui-friendliness.md).
- Engineering investigations — [Alternatives](public-data-alternatives.md), [integration](rea-integration.md), [follow-up](rea-followup.md), [performance](rea-performance-audit.md), [verification](rea-next-improvements.md), [reliability findings](rea-reliability-followup.md).
- Prototypes — [Website](website-design-studies.md), [analysis](analyst-ui-mockups.html), [mobile](prototypes/mobile-product.html).

</details>
