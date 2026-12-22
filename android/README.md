# HookEcho for Android

[Install the latest APK](https://github.com/d4vid87/hookecho/releases/latest) · [Phone controls](https://hookecho.io/docs/on-your-phone/) · [Warning delivery](https://hookecho.io/docs/alerts-and-notifications/)

Choose a layout, theme and location to start on live radar. **Cove** and **Signal** are preselected on phones. Tap the HookEcho logo to switch to Arc, Beacon, Reel or Tandem. Choose **More → Places** to search for a location and set its watch radius. **Layers** opens tracks, observations, satellite and tropical weather. Use **Forecast** for local guidance. The background notification service and widget are separate from the sound that plays while the live viewer is open.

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
- **Default viewer.** In Cove, tap the product above the timeline to change measurements or **Compare** for two or four panes. Tap the station for **Source & tilt**. Adjust loop length and speed in **Controls**.
- **Shortcuts.** Use **More → Edit shortcuts** to assign three tools for each of the [five phone layouts](../docs/GUIDE.md#phone-interfaces).
- **Vertical structure.** Use **Storm profile** on Level II to check estimated beam heights. The [live storm volume](../docs/GUIDE.md#explore-a-live-storm-volume) opens in the full web app.
- **Optional workbench:** the alternate build retains the phone-specific layout and
  Compose shelf. See [workbench build options](../docs/technical-reference.md#optional-full-workbench).

## Native viewer preview

These captures show the previous Sweep interface. See the [current phone guide](https://hookecho.io/docs/on-your-phone/) for Cove.

<p align="center">
  <img src="../docs/shots/android/map.jpg" alt="Sweep on Android with the KTLX archive open over Moore" width="24%">
  <img src="../docs/shots/android/switcher.webp" alt="Interface switcher with the seven new interfaces and Original" width="24%">
  <img src="../docs/shots/android/toolbar.webp" alt="Bottom bar editor showing drag handles and visibility controls" width="24%">
  <img src="../docs/shots/android/profile.webp" alt="Storm profile showing estimated beam heights and reflectivity with the bottom bar hidden" width="24%">
</p>

The [Moore replay](https://app.hookecho.io/#goto=KTLX,-97.49,35.34,9.9,2013-05-20T20:31:10Z) shows how much space you can recover by hiding the bar. The product legend and playback controls stay available. Open [Controls](../docs/shots/android/more.jpg) to change the speed.

Captured in the signed [Android build 555983ce](https://github.com/d4vid87/hookecho/releases/tag/build-555983cef8b283f3b15aa3f99d33d2537a777513) on a Pixel 7 emulator running Android 15. The [earlier replay video](../site/public/showcase/android-current.mp4) shows the December 9 interface.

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

Background alerting is opt-in from Settings. When it is on, a foreground service polls
`api.weather.gov` for your saved markers (60 s while something is warned, 5 min otherwise,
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
The 40-point request budget reserves saved-location centres before perimeter samples.
Unchecked or partly sampled locations are named as partial coverage and never reported as
an "All quiet" complete check.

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
