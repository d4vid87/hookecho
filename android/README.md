# HookEcho for Android

[Install the latest APK](https://github.com/d4vid87/hookecho/releases/latest) · [Phone controls](https://hookecho.io/docs/on-your-phone/) · [Warning delivery](https://hookecho.io/docs/alerts-and-notifications/)

Choose a layout, theme and location to start on live radar. Phones start with the **Midnight** layout, an OLED black background and neon green highlights. Tap the hook in the compact station card to switch to **Arc**, **Beacon**, **Reel** or **Tandem**. [See all five phone layouts](../README.md#on-your-phone).

In Midnight, use **More → Places** to save a location and set its watch radius. **Layers** opens tracks, observations, satellite and tropical weather. Tap **Models** for forecast loops or **More → Forecast tools** for local guidance. The background notification service and widget are separate from the sound that plays while the live viewer is open.

The Android app is the **same Rust codebase** as the desktop build, compiled to a `cdylib`
(`libhookecho.so`) and loaded by a `GameActivity` — `android_main` in
[`crates/hookecho/src/lib.rs`](../crates/hookecho/src/lib.rs) is the entry point. Rust draws the
radar and shared map controls. Kotlin hosts native platform integrations, the background
alert service, and home-screen widgets.

GameActivity rather than NativeActivity for one reason — GameTextInput is the real system IME.
Its editor state is bridged into egui events by `platform::pump_ime`; nothing upstream does that
for you. It also requires an AppCompat theme (`res/values/themes.xml`) or the activity throws on
creation.

- **Target:** `arm64-v8a`, minSdk 29 (Android 10), Vulkan.
- **What differs from desktop:** storage routes to the app-private data dir
  ([`paths.rs`](../crates/hookecho/src/paths.rs)); file imports use Android's document picker and
  completed exports offer Save to files or Share ([`dialog.rs`](../crates/hookecho/src/dialog.rs)).
  The tray, gpsd GPS, and MP4 export (ffmpeg) are hidden. Field grids use the
  device's real texture cap.
- **Default viewer.** Tap the product above the timeline to change measurements. Tap the station for **Source & tilt**. Adjust loop length and speed in **More → Controls**.
- **Playback.** Drag the timeline to pause on a scan. Tap **Go live** to return to the latest scan, then tap Play to loop. **One scan** means the viewer is following updates with too little history to animate.
- **Radar source.** On Android phones, **Auto** keeps live NEXRAD rain intensity and velocity at the lowest elevation when you zoom. Use **More → Source & tilt → Level II** for full scans and additional elevations. The source also applies to both panes when comparing these products.
- **Phone navigation.** Open **More → Voice** for voice controls. Android Back dismisses the open menu or returns an expanded pane to the grid. In dual view, use the arrows on the second pane to swap the products.
- **Warning coverage.** When NOAA's map lacks a current bulletin, the app looks up the affected zones from the NWS feed. **Partial** means coverage remains incomplete for the map or a saved place. Received warnings stay visible while the app retries.
- **Shortcuts.** Use **More → Edit shortcuts** to assign three tools for each of the [five phone layouts](../docs/GUIDE.md#phone-interfaces).
- **Vertical structure.** Use **Storm profile** on Level II to check estimated beam heights. The [live storm volume](../docs/GUIDE.md#explore-a-live-storm-volume) opens in the full web app.
- **Optional workbench:** the alternate build retains the phone-specific layout and
  Compose shelf. See [workbench build options](../docs/technical-reference.md#optional-full-workbench).

## Android Auto weather

**Internal test branch only.** Install **HookEcho Auto Test** (`io.hookecho.HookEcho.autotest`) from the Google Play internal test track. The GitHub APK linked above is the regular app. You can keep it installed. The test copy starts with separate settings and permissions. It leaves `hookecho://` links to the regular app and does not use its Firebase push configuration.

This build adds a projected weather screen for Android Auto hosts supporting Car App API 7 or later. The phone supplies GPS and the network connection. Set it up **while parked**.

1. Open **HookEcho Auto Test** on the car display. On the phone, press and hold the **HookEcho Auto Test** launcher icon and choose **Android Auto**.
2. Review the location notice, tap **Start drive**, and allow precise location and notifications. If you decline, the car waits. Reopen the shortcut to retry. If Android no longer prompts, use the phone's app permission settings. Keep the **Android Auto location** notification channel enabled. Turning it off ends tracking.
3. Wait for GPS and a radar station with a scan age. The north-up map follows your position and switches between day and night with the car. Each new scan replaces the previous image. There is no radar playback or route guidance.
4. **Mute** silences car announcements. Saved-place alerts on the phone remain independent. Use **Stop** on the car, on the phone notification, or in the shortcut to end the drive. Disconnecting the car session also ends it. Start each new session explicitly.

The map uses NOAA single-station super-resolution base reflectivity over [USGS The National Map](https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer). It tries the two nearest NEXRAD sites within 230 km. Muted echoes are faded to keep roads legible. Gaps can occur near coverage edges or in poor reception. Radar marked **Stale** is at least 15 minutes old. The screen drops scans after 30 minutes. A missing fix pauses alerts and clears the map after 30 seconds.

HookEcho checks U.S. NWS warning polygons for tornadoes, severe thunderstorms, flash floods, floods, snow squalls, dust storms and extreme winds. Red outlines mark tornado warnings, teal marks flooding and amber marks other warnings. **Partial coverage** means some alerts could not be mapped or the response was incomplete. Blank areas never establish that conditions are safe.

With a reliable heading, a warning boundary within one mile straight ahead can trigger a heads-up. Your road may turn. Entry and significant upgrades can also trigger speech, with reported hail or wind when available. The bundled English voice runs on the phone. Audio focus, reception, warning coverage and GPS can affect delivery. Always follow official warnings.

The car runs a visible location service while connected and opted in, including while the screen is locked. It saves no GPS or trip history and does not request always-on location. NOAA receives a radar site and a region rounded to a grid. USGS receives tile coordinates. These requests can reveal the general area. Road tiles stay in memory for this drive. The NWS query is nationwide. No warning text is sent to a speech service.

### Testing Android Auto

Build the native app as described below. Run `./gradlew test` in `android`. With an ARM64-capable device or emulator, run

```sh
./gradlew connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.class=io.hookecho.HookEcho.CarSessionTest,io.hookecho.HookEcho.CarSpeechDeviceTest
```

Use the [Desktop Head Unit](https://developer.android.com/training/cars/testing/dhu) with a compatible Android Auto phone to check the host panel, automatic night mode, GPS movement, permission refusal, audio focus, stale scans, locked-phone updates and disconnection. Test on real hardware via a [trusted installation source](https://developer.android.com/training/cars/testing) such as Play internal testing. The direct APK alone cannot enable real-car testing for templated apps.

## Native viewer preview

Choose a layout, preview the theme, then search for a location, use GPS or pick a station. To revisit these choices from the map, tap **More → Set up workspace**.

<p align="center">
  <a href="../docs/shots/android/layout.webp"><img src="../docs/shots/android/layout.webp" alt="Choose your layout with Midnight selected above Arc, Beacon, Reel and Tandem" width="195"></a>
  <a href="../docs/shots/android/theme.webp"><img src="../docs/shots/android/theme.webp" alt="Choose your theme with a radar preview and Signal selected among ten themes" width="195"></a>
  <a href="../docs/shots/android/location.webp"><img src="../docs/shots/android/location.webp" alt="Choose your location by search, GPS or a radar station" width="195"></a>
  <a href="../docs/shots/android/compare.webp"><img src="../docs/shots/android/compare.webp" alt="Midnight’s Choose panes menu over KTLX radar with Single pane, Dual pane and Four panes" width="195"></a>
</p>

In **Midnight**, tap **Compare** to open the last screen shown here. Choose **Dual pane** to compare rain intensity and velocity, or **Four panes** for all four products. Rotate the phone to see two panes side by side. The **Partial** label in this capture means some alert areas may be missing from the map.

Captured in the signed [Android build c5fddfd2](https://github.com/d4vid87/hookecho/releases/tag/build-c5fddfd2063f534b0d8afc8cb804741ec3e448e8) on an Android 15 emulator.

## Build locally

The [device release checks](../docs/device-release-checks.md) cover the current native interface and alert integrations.

Prerequisites:

- Android SDK + NDK r26d (`26.3.11579264`, matching release CI); set `ANDROID_HOME` and `ANDROID_NDK_HOME`
- JDK 17+
- `rustup toolchain install 1.99.1 --profile minimal`
- `rustup target add --toolchain 1.99.1 aarch64-linux-android`
- `cargo install cargo-ndk`

Then, from the repo root:

```sh
RUSTUP_TOOLCHAIN=1.99.1 android/build.sh # release .so in a debug-signed APK
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```

Rust 1.99.1 matches the compiler validated in the November 11 release checks. A local
Rust 1.98.0 ARM64 build failed during JNI startup in the emulator; rebuilding the same
source with 1.99.1 passed. Keep the Java GameActivity dependency aligned with the version
bundled by the Rust `android-activity` crate.

`INSTALL=1 android/build.sh` installs it for you. The Rust library is always
optimised; `build.sh debug` builds an opt-level-0 `.so` with symbols for native crash
hunts, and `build.sh signed` produces a release-signed APK. `FEATURES=profiling
android/build.sh` enables the puffin server (see `crates/hookecho/src/profiling.rs`).

Gradle comes from the committed wrapper (`android/gradlew`), so the Gradle version is identical
locally and in CI. `versionCode`/`versionName` are derived from the workspace `Cargo.toml`
(0.13.0 → `130001`/`0.13.0`) — bump the crate version, not the Gradle file. A permanent
one-code offset ensures the stable 0.12.0 APK upgrades the already published beta's
`120000` code; subsequent patch releases keep increasing.

## F-Droid

The app qualifies: no proprietary dependencies, no Google Play Services, no telemetry. Store
listing text and screenshots live in
[`fastlane/metadata/android/en-US/`](fastlane/metadata/android/en-US/).

The recipe in `fdroiddata` (F-Droid's repo, not this one) needs a `sudo`/`prebuild` pair that
produces `libhookecho.so` before Gradle runs — verbatim:

```yaml
    sudo:
      - curl -sSf https://sh.rustup.rs -o /tmp/rustup.sh
      - sh /tmp/rustup.sh -y --default-toolchain 1.99.1 --profile minimal
      - . $HOME/.cargo/env
      - rustup target add aarch64-linux-android
      - cargo install cargo-ndk --version 4.1.2 --locked
    prebuild:
      - . $HOME/.cargo/env
      - cargo ndk -t arm64-v8a -o app/src/main/jniLibs --manifest-path ../Cargo.toml build --release --lib -p hookecho
    ndk: r26d
    subdir: app
    gradle:
      - yes
```

Notes for the MR: the toolchain is pinned (`1.99.1`, validated with release CI) and `cargo-ndk` is version-pinned
for reproducibility, and `Cargo.lock` is committed so the F-Droid build resolves the same crates
this repo builds against; the `.so` lands in `app/src/main/jniLibs/` and
a Gradle `preBuild` hook deletes anything in that directory that is not `libhookecho.so`.

## First run

Choose your layout, theme and location to open live radar. Choose **More → Places** to use the phone's
location, choose a saved place, or enter a U.S. street address, town, or ZIP code.
Use **Save** or **Save place** to keep a location and **Edit** to manage it. Use **Warnings** to read the affected area, timing, and
official bulletin. See the [user guide](../docs/GUIDE.md) for map and playback controls.

### Phone controls and warning notifications

The default radar dock keeps product, time, playback, scan count, legend and shortcuts visible.
Its height is 154 logical pixels on the single map and 98 in comparison mode. Large controls
retain the previous sizing.

1. Open **Warnings → Warning notifications** or **More → Places**.
2. Save a location and select its watch radius. **Pin only** uses just the saved point.
3. Choose **Push notifications → Enable HookEcho push**, then allow notifications. If you
   previously used Chrome, choose **Switch to HookEcho**. The existing connection stays
   active until the app receives a Firebase verification message.
4. Choose **Send push test** and close the app normally. The server schedules a test 15 seconds
   ahead. **Sync areas** updates the server now. Removing all places pauses monitoring.
   **Disconnect** removes the server subscription.

The optional [Android push service](../services/web-push/MOBILE.md) checks NWS warnings and
emergencies on the server. Firebase Cloud Messaging delivers directly to HookEcho through
Google Play services. Allow the Warnings and Emergencies channels. After Android Force stop,
launch HookEcho again before relying on delivery. Local quiet hours apply to on-device checks.
Running both methods can produce duplicate alerts. Builds without Firebase configuration
still offer Chrome push, and existing Chrome connections continue until switched or disconnected.

### Optional on-device checks

Choose **On-device checks** in Places and allow the app to show Android notifications.
**Send test** checks the app's Warnings channel. If delivery is blocked, use **Android settings**
to check permission and channels.

On-device checks are off by default. New opt-ins include warnings and emergencies. Select
**Also notify for watches** to include watches. Existing subscribers keep their previous
all-tier behavior. Quiet hours and vibration preferences still apply to weather events.
The background service posts a persistent status notification. Switching off stops it.
Saved coordinates are sent to the NWS point endpoint for zone-only coverage. No additional
account or external notification service is required.

This is on-device polling. Network conditions and Android background limits can delay or
prevent delivery. The foreground service polls `api.weather.gov` for saved places and zones
(60 s while something is warned, 5 min otherwise,
15 min when battery saver is enabled and no warning is active). A 15-minute WorkManager job
(`AlertWorker`) and an allow-while-idle alarm provide recovery paths; `BootReceiver` re-arms
them after a reboot. The alarm requests 5 min normally or 15 min in battery saver, using an
exact alarm when the user grants permission. Settings also offers a battery-optimization
exemption. These are requested intervals, not delivery guarantees: Android defers WorkManager
in Doze and limits even exact allow-while-idle alarms to at most one per nine minutes per app.
See [Android's idle-mode guidance](https://developer.android.com/training/monitoring-device-state/doze-standby).

Alarm and widget receivers enqueue unique WorkManager work and return without waiting on the
network. The service and workers share one in-process poll, including notification history;
widgets display that result instead of fetching the same alerts again. Each pass has a
45-second network budget and honors cancellation between requests and while reading bodies.
A pass shares a single active-alert snapshot across saved radii and polygon zones. Checks
include boundary intersections and exclude polygon holes. Point requests for centres and
perimeter samples also catch NWS alerts that lack geometry. These samples can miss a zone-only
alert between points. The 40-check budget continues unfinished areas on the next pass.
Places shows an incomplete result if a pass failed or skipped coverage.

On Android 15 and later, this app's `dataSync` foreground service has a background time allowance
(six hours per 24 hours). It stops when Android calls `onTimeout`; the enabled preference and
worker/alarm schedules remain intact. Neither those recovery paths nor an exemption bypasses
all OS limits. See [foreground-service timeouts](https://developer.android.com/develop/background-work/services/fgs/timeout).
ntfy.sh push (set a topic in Settings) remains an additional option.

The radar widget shows a saved picture of the foreground view, refreshed about every 5 min
(15 min in battery saver). Its caption labels the snapshot's save age; the radar inside the
picture can be older. The widget does not fetch radar while the app is closed.

## Status

Phases 0–1 of the port (lib split, Android entry, platform gating, storage, touch input, CI) are in
place. On-device polish (soft-keyboard IME, drawer toolbox, JNI GPS,
Play Store) is tracked as deferred work in the port plan. The APK build itself runs in the
release workflow; a physical device is needed to exercise the GUI.
