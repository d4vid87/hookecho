# Device checks before a stable release

[Documentation](README.md) · [Verification](technical-reference.md#verification)

Record the commit, APK signature/version, device model, OS/browser version, date,
and pass/fail evidence. A changed user agent in desktop Chrome is a simulation,
not a Family Hub hardware result. Keep a failed or untested device marked that way.

## Default viewer smoke checks

Use a fresh test profile and a test location. Record the build identifier separately from the time of the displayed scan.

- Launch with fresh settings, select a layout, theme and location, then relaunch. Check that the chosen workspace opens directly. Reopen **Controls → Layout & theme** and verify saved places and palettes survive a change.
- Select a live station. Confirm MRMS starts off in **Radar**, loads on request and starts on in **National Overview**. Check the observation age before changing to **HRRR forecast** and checking its run and valid time.
- Check **Layers** in each of the three views. Enable **Surface obs** and **Satellite** separately and together, select a station and check the displayed report time. On a recorded storm, try **Storm tracks** and check for missing estimates.
- Pin a location in Analysis. Open **Forecast tools**, verify its target and compare all four **Storm environment** clocks. Choose **Restore radar panes**.
- With controlled alert fixtures, check a warning that intersects only a custom place’s radius, a warning outside all radii, and a watch. Only the first should trigger the foreground tone. Check a Special Weather Statement with a long area list and confirm its topic comes first in the bulletin and read-aloud text.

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
- Start with no saved basemap. At zoom 6.175 over Texas, check that Obsidian
  shows through Interstates and route shields. Center on Greenville, Texas at
  zoom 9. Follow I-30 east toward Sulphur Springs and I-20 toward Tyler. Check
  that the blue mainlines and repeated shields are distinct from US highways
  and that route numbers stay clear of radar masts. Pan back to Dallas at
  zoom 10 and check for connecting roads, ramps and county lines. Zoom into
  a neighborhood at zoom 13 and check street names and playback while panning.
  Tap a mast and verify the Sweep moves to that station. Zoom out to the
  national view and check that nearby sites become dots. Save another map
  and reopen the app to confirm the choice persists.
- Check that the bottom toolbar shows icons above their labels. On phones, verify
  that the view buttons stay visible below playback and the radar products.
  Tap the pencil and ruler at the far right of the bottom row. Verify the
  palette opens above the bar and tap the same button again to close it.
- Open **Controls** in Radar. Verify **Radar sites**, **Find a location** and
  **Radar loop** are immediately available. Toggle playback and check that the
  toolbar shows the same state. Close **Controls**. Tap **Source** and **Tilt** just to the
  right of **Controls** to change the radar source and select an available elevation.
- Open **Places** from the bottom toolbar. Choose **Pin map center** and save it as
  **Home**. Tap the **Edit** pencil, change the radius and tap **Save changes**.
  Reopen the editor and check that Back returns to the list. With no saved style,
  verify that **Places → Map style** shows **Tile** and that the Home frame and
  radius ring use the same orange as **Pin**.
- Change **Loop length** and **Speed** directly in Controls. Reopen the drawer and
  check both values. Check the **Level II** and **Level III** labels against
  the displayed scan before and after a source change. Switch to 3D and back
  to 2D. Verify the scan, site and map center stay in place.
- In **3D**, right-drag on desktop or twist two fingers on a phone. Tap the compass
  to face north without losing tilt. Check **Flat**, **Normal** and **High** on
  station Rain. Open **Storm profile** over a paused Level II storm, pan the
  map and check that the readings follow the crosshair. Confirm that closing
  the profile restores the peak setting. Level III should offer source guidance.
- Switch among **Radar**, **National Overview**, and **Analysis** directly on the
  bottom toolbar. Verify that only the active view is highlighted among the three.
- Open **Analysis** from **Radar**. Check that the top row shows reflectivity and
  velocity, with correlation coefficient and differential reflectivity below.
  Pan, zoom, play, step linked scans, and switch stations across all four panes.
  Change a product, pin a point, and enlarge a pane. Switch to **National Overview**
  and then back to **Analysis**. Verify all four original products are visible,
  the pin is cleared, and the Inline toolbar is still available.
- Turn on SPC and choose Day 1, Day 2, and Day 3 on a narrow screen. Verify the checkmark follows the selected day. Toggle SPC
  off and back on to verify the last selected day returns.
- With playback stopped, check for a blue triangle above **Play**. Tap it and
  verify that the loop starts and two bars appear above **Pause**. Tap **Pause**
  to stop the loop and confirm **Play** returns.
- Open **Map & colors** directly from the toolbar on both narrow and wide screens.
  Change the map and rain and velocity colors. Reset **Rain** to **Ben's BR** and verify
  its legend changes while **Velocity** keeps the selected colors.
- On a fresh install, open **Map & colors → Alerts**. Check for eleven styles
  with **Veil** selected, **Fill opacity** at 100% and **Fade-out zoom** at 7.35.
  Center a labeled alert at zoom 6.35. Zoom in and check that the fill clears
  at zoom 7.35. Zoom in further and verify the radar and map remain clear,
  the outline and label stay visible, and tapping inside opens the alert.
  Zoom back out to 6.35 and confirm the fill returns at 100% with the same
  radar station and layers. Check that **Fade-out zoom** spans 4.00 to 16.00.
  Tap **Use map** at 6.35 and confirm the fill clears without moving the map.
  Set it to 9.00 and confirm shading now fades from 8.00 to 9.00.
  Choose **Broadcast** and set **Fill opacity** to 0%. Check that the fill
  disappears and the outline and label stay visible. Reopen the app and verify
  it kept **Broadcast**, 0% and 9.00. Tap **Reset** and verify **Veil**, 100%
  and 7.35 return without changing the basemap or radar colors.
- With MRMS off, center live Radar on an alert at zoom 9 beyond the selected
  station’s range. If a closer NEXRAD station covers that point, confirm the
  station card offers it. Tap **Try** and verify the new station loads at the
  same map position and zoom with MRMS still off.
- In a fresh **Analysis** view, verify **Russian CC** and **WDT CU ZDR** are
  selected. Choose **NWS St. Louis CC** and **Classic ZDR**, then reopen the
  app and check both selections. Reset each product to its default and verify
  only its own legend changes.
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

- Record model, software version, browser user agent and test date. Include
  RF27CG5900SRAA and RF90F29EECRAA when hardware is available.
- Open the root app URL, a station link and the live radar embedded in
  `hookecho.io`. Confirm all open the full WebGL 2 viewer. Expand the embed
  and check the map still accepts touch input. Test `/?hub=1` on a generic UA.
- On RF27CG5900SRAA, open a saved `/#scene=` link and `/?hub=rf27` with
  browser bars visible. Tap Controls, Map & colors and Velocity. Check again
  after resuming. Verify the RF90 keeps the full available height.
- With live warnings and advisories visible, pinch from a local station to the
  widest view and back several times. Include a densely outlined coastline.
  Check alert colors, open an alert, switch to velocity and check the wake
  lock again. Auto should stay on Level III. Confirm manual Level II works.
- Leave live radar running for 30 minutes. Check up to four live frames,
  station changes, velocity, an archive link, National Overview, four-pane
  Analysis and the SPC day picker. Interrupt and restore Wi-Fi.
- Check that an idle decoder releases memory and resumes on the next scan.
  Open History when only one scan fits. Confirm the saved loop is unchanged.
- Leave the tab visible beyond the configured display timeout. Check that
  the screen stays on, wake lock loss recovers without input, and switching
  away and back reacquires the lock. Record any firmware limit. Browser
  emulation cannot verify physical screen power.
- Check that a direct `/lite/` bookmark still opens the optional Lite viewer.

## Release decision

Automated CI and platform packaging checks are mandatory for the exact commit.
Record the target-device results with the main release. An unavailable physical device remains an explicit
verification gap; browser simulation and Kotlin unit tests do not close it.

For rollback, download a previous immutable release from GitHub Releases and
verify its `SHA256SUMS`. Android updates must retain the same signing key; Android
may refuse a version-code downgrade, so keep a backup and do not erase app data.
