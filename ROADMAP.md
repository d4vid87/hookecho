# HookEcho roadmap

[Current features](docs/README.md) · [Release history](CHANGELOG.md) · [Discuss a feature](https://github.com/d4vid87/hookecho/discussions)

## In the 0.13.0 viewer

- [First run](docs/GUIDE.md#choose-your-workspace) opens live radar after you choose a layout, theme and location. Phones start in **Cove** and larger screens in **Sweep**, both with **Signal**.
- On phones, tap the HookEcho logo to [switch among five layouts](README.md#on-your-phone). Set three shortcuts per layout with **More → Edit shortcuts**.
- [Switch interfaces](docs/INTERFACE.md#find-a-control) to follow a pinned point from **Sweep** to **Pulse** for recent history or **Ascent** for a height profile. Compare products in **Prism** with a draggable divider, or return to **Original** for Harbor.
- [Customize the bottom bar](docs/GUIDE.md#customize-the-bottom-bar) across local Radar, National Overview and Analysis. Keep frequently used tools together or hide the bar to give the map more room.
- [Live 3D in the full web app](docs/GUIDE.md#explore-a-live-storm-volume) combines measured NEXRAD Level II reflectivity from multiple elevations. Find the strongest return, slice through it and inspect the source ray’s time and estimated beam height. The tilted map and storm profile remain available on native devices.
- Layers brings together cell tracks, surface observations, satellite and tropical forecasts.
- Forecast tools range from an hourly planner to point soundings and ensemble comparisons.
- Every saved place has its own watch radius. Alert polygon fill fades at a configurable zoom while outlines and labels stay visible.

## Validation and distribution

| Area | What still needs work | How to help |
| --- | --- | --- |
| Live 3D | Check physical phone performance, selection accuracy and refresh recovery across browsers. | Follow the [live volume checks](docs/device-release-checks.md#live-volume-in-the-full-web-app) and record the browser, station, scan and map center. Compare with the [validation results](docs/VOLUME_VALIDATION.md#live-3d). |
| macOS | Verify the experimental Intel bundle and its ad-hoc signature on real Macs. | Record the model, OS and launch behavior in a [device report](docs/device-release-checks.md). |
| Android | Check tablet layouts, background delivery and device-specific screen insets. | Try the [phone guide](https://hookecho.io/docs/on-your-phone/) on a large screen or in landscape. |
| Distribution | Check store-specific requirements for each packaging target. | Review [submission steps](packaging/SUBMITTING.md) and verify the actual package before listing a channel. |

## Areas for further development

These are open design questions. Release dates and priorities depend on testing.

- **Satellite and offline use.** Evaluate direct GOES products for additional resolution and offline case files. Compare coverage, time alignment and storage costs with the [existing feeds](docs/DATA.md).
- **Storm environment.** Evaluate how surface observations affect effective-layer estimates in regions with sparse reports. Keep station time and distance visible.
- **Model comparisons.** Explore side-by-side fields at a shared valid time. Preserve each model’s cycle and distinguish measured values from interpolated ones.
- **Small screens.** Test intermediate sheet heights, larger controls and tablet-specific layouts with real storm replays.

## Project boundaries

HookEcho prioritizes public feeds, local preferences and optional connections under the user’s control. Native iOS distribution, a trained nowcasting model and a project-hosted account service are outside the current plan. Radial velocity remains station-specific because each radar measures motion along its own beam. See [data sources](docs/DATA.md) for network and licensing constraints.
