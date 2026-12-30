# HookEcho field guide

[Open radar](https://app.hookecho.io/) · [Install](https://hookecho.io/docs/install/) · [Choose your workspace](https://app.hookecho.io/?setup) · [Troubleshoot](https://hookecho.io/docs/troubleshooting/)

Choose a layout, theme and location to open live radar. On a phone, start in **Midnight** and tap the HookEcho logo to [switch layouts](GUIDE.md#phone-interfaces). The desktop web app opens in **Station console**. Use **Layouts** to switch workspaces. Both start with the **Midnight** theme.

## Pick a starting point

| I want to… | Start here | Then try |
| --- | --- | --- |
| Set up my phone | [See the five layouts](../README.md#on-your-phone) | [Edit shortcuts](GUIDE.md#phone-interfaces) · [Android setup](../android/README.md#native-viewer-preview) |
| Use voice commands | [Set up push-to-talk](voice-commands.md) | [Check microphone and download settings](voice-commands.md#privacy-and-troubleshooting) |
| Set up a larger screen | [Compare desktop interfaces](GUIDE.md#desktop-interfaces) | [Choose your pinned tools](GUIDE.md#customize-the-top-bar) |
| See what’s near home | [Find a place and play recent scans](GUIDE.md#watch-a-storm-near-a-place) | [Set a watch radius](GUIDE.md#save-and-edit-places) |
| Understand a warning | [Read the bulletin and timing](GUIDE.md#read-warning-information) | [Adjust the shading](GUIDE.md#adjust-alert-polygons) |
| Learn to read radar | [Replay the Moore storm](https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z) | [Compare rain, wind and dual-pol measurements](https://hookecho.io/docs/reading-the-radar/) |
| Track a cell in the field | [Turn on tracks and station plots](GUIDE.md#follow-a-cell-and-check-its-surroundings) | [Measure a distance or sketch a track](GUIDE.md#use-map-tools) |
| Plan around rain | [Compare hourly forecasts](GUIDE.md#plan-with-forecast-tools) | [Check model spread and storm trends](https://hookecho.io/docs/forecast-tools/) |
| Study a storm | [Pin readings in four panes](GUIDE.md#compare-four-radar-products) | [Compare sampled heights](GUIDE.md#check-how-a-storm-changes-with-height) |
| Look inside a storm | [Orbit a live Level II volume on the web](GUIDE.md#explore-a-live-storm-volume) | [Inspect a vertical slice and its source measurements](INTERFACE.md#live-storm-volume-controls) |
| Replay a case | [Open archived radar](GUIDE.md#open-archived-radar) | [Verify source, scan time, units and tilt](https://hookecho.io/docs/storm-analysis/#verify-the-scan) |

## Viewer reference

- [Voice commands](voice-commands.md) explains optional on-device push-to-talk, supported phrases and microphone permissions.
- [Replay the screenshots](shots/showcase/README.md) opens the archived Moore and Hurricane Ian examples.
- [User guide](GUIDE.md) walks through the default viewer on the web, desktop and Android.
- [Interface guide](INTERFACE.md) maps controls to tasks and explains the optional workbench separately.
- [Data sources](DATA.md) lists providers, time stamps, coverage and credentials. [Worldwide radar](worldwide-radar.md) covers regional differences.
- [How 3D uses radar data](DATA.md#live-storm-volumes) explains scan age, gaps and estimated heights. [Validation results](VOLUME_VALIDATION.md) document the measurement and rendering checks.
- [Mobile controls](https://hookecho.io/docs/on-your-phone/), [browser options](https://hookecho.io/docs/in-your-browser/) and [notification delivery](https://hookecho.io/docs/alerts-and-notifications/) cover platform differences.
- [Radar glossary](https://hookecho.io/glossary/) explains the abbreviations used on the maps.

## Build and integrate

Start with the [technical reference](technical-reference.md) for installation, build options, commands, keyboard shortcuts and the repository layout. Some integrations require the [optional full workbench](INTERFACE.md#optional-full-workbench).

| Task | Reference |
| --- | --- |
| Host a local viewer or consume data | [HTTP API](local-api.md) · [Browser builds](technical-reference.md#in-a-browser) · [Deep links](technical-reference.md#deep-links) |
| Connect a dashboard | [Home Assistant warning light and wall card](home-assistant/README.md) · [MQTT](technical-reference.md#over-mqtt) |
| Extend a workstation | [Placefile plugins](plugins.md) · [Settings sync](sync.md) · [Camera replay](camera-replay.md) |
| Add or inspect a field | [Field registry](field-registry.md) · [Source contracts](source-contracts.md) |
| Test a change | [Verification](technical-reference.md#verification) · [Map motion](map-motion-refinements.md) · [Device release checks](device-release-checks.md) |
| Maintain a release | [Changelog](../CHANGELOG.md) · [Promotion automation](promotion.md) |

## Design and engineering records

These documents capture proposals, measurements and earlier implementations. Use the guides above to check which controls ship today.

- **Radar freshness** — [Investigation](radar-freshness-2026-11.md), [platform checks](radar-freshness-platforms-2026-11.md), [source review](radar-freshness-research-2026-11.md), [reliability progress](radar-reliability-progress.md).
- **Workspace design** — [Analyst roadmap](us-analyst-roadmap.md), [implementation evidence](us-analyst-implementation.md), [interface audit](analyst-ui-audit.md), [Radar Zeta workspace](radar-workspace.md), [usability changes](ui-friendliness.md).
- **Architecture comparisons** — [Public-data alternatives](public-data-alternatives.md), [integration](rea-integration.md), [follow-up](rea-followup.md), [performance](rea-performance-audit.md), [verification](rea-next-improvements.md), [reliability](rea-reliability-followup.md).
- **Concepts** — [Website studies](website-design-studies.md), [Analyst mockups](analyst-ui-mockups.html), [mobile prototype](prototypes/mobile-product.html).
