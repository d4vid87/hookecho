# HookEcho roadmap

[Current features](docs/README.md) · [Release history](CHANGELOG.md) · [Discuss a feature](https://github.com/d4vid87/hookecho/discussions)

## In the 0.13.0 viewer

- Eight practice lessons use archived radar from Moore, Oklahoma.
- Local Radar, the national mosaic and linked Analysis share one toolbar. Layers brings together cell tracks, surface observations, satellite and tropical forecasts.
- Forecast tools range from an hourly planner to point soundings and ensemble comparisons.
- Every saved place has its own watch radius. Alert polygon fill fades at a configurable zoom while outlines and labels stay visible.

## Validation and distribution

| Area | What still needs work | How to help |
| --- | --- | --- |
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
