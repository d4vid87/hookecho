# Device checks before a stable release

Record the commit, APK signature/version, device model, OS/browser version, date,
and pass/fail evidence. A changed user agent in desktop Chrome is a simulation,
not a Family Hub hardware result. Keep a failed or untested device marked that way.

## Samsung Android phone

Run `scripts/checks/android-device.sh path/to/HookEcho-arm64-v8a.apk output-dir`
with one unlocked USB-debugging device connected. This installs an update without
clearing app data, checks launch and background/resume, and saves a screenshot,
memory report, and app logs. Never uninstall to work around a signature mismatch.

The real-activity instrumentation tests live in
`android/app/src/androidTest/.../DeviceSmokeTest.kt`. After building the native
library with `android/build.sh`, run `cd android && ./gradlew connectedDebugAndroidTest`
on an arm64 device using the same signing configuration as the installed app.
They exercise every shelf tab, native activity background/resume, offline speech,
and recoverable missing voice data. The native activity intentionally ends its process
on finish, so the runner leaves it open until results are reported. Gradle configures
this automatically; when using `adb shell am instrument`, pass
`-e waitForActivitiesToComplete false`. CI compiles the test APK; executing it
requires compatible hardware.

Then check these flows on the phone:

- Open radar, pan/zoom, play through the full loop, and switch stations while
  offline. The previous scan must keep its original station label until replaced.
- Start with no saved basemap. At Dallas–Fort Worth zoom 8.675, check that
  Obsidian shows Interstate shields, county lines and nearby radar masts.
  Tap a mast and verify the Sweep moves to that station. Zoom out to the
  national view and check that nearby sites become dots. Save another map
  and reopen the app to confirm the choice persists.
- Check that the bottom toolbar shows icons above their labels. On phones, verify
  that the tools sit above playback and the radar products.
- Open and close **Controls**. Verify **Radar sites**, **Find a location** and
  playback settings. Tap the combined **Source** and **Tilt** button just to the
  right of **Controls** to change the radar source and select an available elevation.
- Open **Places** from the bottom toolbar. Choose **Pin map center** and save it as
  **Home**. Tap the **Edit** pencil, change the radius and tap **Save changes**.
  Reopen the editor and check that Back returns to the list. With no saved style,
  verify that **Places → Map style** shows **Tile** and that the Home frame and
  radius ring use the same orange as **Pin**.
- Change **Frames** and **Speed** directly in Controls. Reopen the drawer and
  check both values. Check the **Level II** and **Level III** labels against
  the displayed scan before and after a source change. Switch to 3D and back
  to 2D. Verify the scan, site and map center stay in place.
- Switch among Radar, National Overview, and four-pane Analysis. Pan, zoom, play,
  and step linked scans. Check that station changes reach all four panes.
- Turn on SPC and choose Day 1, Day 2, and Day 3 on a narrow screen. Verify the checkmark follows the selected day. Toggle SPC
  off and back on to verify the last selected day returns.
- With playback stopped, check for a blue triangle above **Play**. Tap it and
  verify that the loop starts and two bars appear above **Pause**. Tap **Pause**
  to stop the loop and confirm **Play** returns.
- Open **Map & colors** directly from the toolbar on both narrow and wide screens.
  Change the map and both color schemes. Reset **Rain** to **Default** and verify
  its legend changes while **Velocity** keeps the selected colors.
- Open a dated replay and use Go live to return to the current scan.
- Change the system language to German and tap a warning notification and widget.
  The destination must be the saved point; restore the original language afterward.
- Check quiet hours across midnight. With deterministic test alerts, verify that
  warnings respect quiet hours and emergencies retain their existing bypass.
- Disable the foreground app, resume it, and reboot once with background alerts
  enabled. Verify service/worker recovery, notification delivery, and widget state.
- Interrupt connectivity during alert checks. Incomplete checks must be reported;
  received warnings must remain visible, and a complete successful check clears
  the incomplete status. Do not interpret a live day without alerts as a delivery test.
- Run playback for 30 minutes, including screen rotation and background/resume.
  Record crashes, temperature, memory growth, missing sectors, and control glitches.

## Samsung Family Hub

On the actual refrigerator browser, record the full model and browser version:

- With the previous viewer installed, visit `app.hookecho.io` and confirm it opens
  `/lite/`. Repeat in a fresh tab and check the embedded radar on `hookecho.io`.
  Confirm no full radar WASM or decode worker downloads during the update.
- Run the three-scan loop for 30 minutes. Switch stations, zoom, change between
  reflectivity and velocity, then reload and confirm the selected station.
- Check that an archive link offers a choice before loading the full app.
  On devices that support it, test the full viewer separately at `/?full=1`,
  including National Overview, four-pane Analysis and the SPC day picker.
- Interrupt and restore Wi-Fi. Verify recovery and check station and scan times.
- Leave the app visible past the appliance's normal sleep interval. Verify the
  screen remains awake where the browser/appliance permits it. Record any device
  setting needed; a mocked wake-lock API is not evidence that the appliance stays on.
- Save photos of the running UI and any startup/render error. Test reload and Retry.

## Release decision

Automated CI and platform packaging checks are mandatory for the exact commit.
Record the target-device results with the main release. An unavailable physical device remains an explicit
verification gap; browser simulation and Kotlin unit tests do not close it.

For rollback, download a previous immutable release from GitHub Releases and
verify its `SHA256SUMS`. Android updates must retain the same signing key; Android
may refuse a version-code downgrade, so keep a backup and do not erase app data.
