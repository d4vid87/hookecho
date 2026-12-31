# Device checks before a stable release

[Documentation](README.md) · [Verification](technical-reference.md#verification)

Record the commit, APK signature/version, device model, OS/browser version, date,
and pass/fail evidence. A changed user agent in desktop Chrome is a simulation,
not a Family Hub hardware result. Keep a failed or untested device marked that way.

## Default viewer smoke checks

Use a fresh test profile and a test location. Record the build identifier separately from the time of the displayed scan.

- Launch with fresh settings. Check that the **Midnight** theme is preselected, with **Open sky** on desktop web and native desktop and the Midnight phone layout on phones. Skip setup in a separate fresh desktop browser profile and verify Open sky opens with Midnight. Complete **Layout → Theme → Location** and verify live radar opens immediately. Relaunch and check that setup stays closed. Reopen **More → Set up workspace** on phones or **Controls → Layout & theme** on larger screens and verify saved places and palettes survive a change.
- Check the neon green selection as you switch between Radar, National, Dual and Quad. On local radar, change product, source, tilt and gate filter above the map. Verify the right scale matches the active product and palette. Relaunch with a legacy desktop profile and confirm Inset appears without resetting pins, theme, locations or phone layout.
- Check Clearline on a fresh desktop profile. Collapse the shortcuts and verify that the station controls remain accessible over the map while the time and warning controls remain available. Expand the row, narrow the window and check overflow pins in **More** against the saved order.
- During playback, wheel in and out over a station near a highway. Check that the marker, hover target and road labels stay aligned and the map remains visible. Run the [Midnight wheel zoom benchmark](radar-performance.md#wheel-zoom-with-midnight) at 4 and 8 fps and check that the 95th percentile of moving frame intervals stays at or below 20 ms.
- On native desktop, switch through all ten diagrams beside **HOOKECHO**. Confirm that Station console has a left rail, Linked radar opens two panes from one, and Panorama puts playback above the map. Resize a divider, shrink the window to 720 × 480 and restore it. Select a product, switch tabs and reopen the app. Check the layout, theme and saved places. Hover over the layout, microphone, colors, product and playback controls and verify each shows one tooltip.
- Press **E** on native desktop. Dock Layers to the right, drag it to the left, undo and redo, then group it with Products. Float a tab, dock it again, pin it and verify it cannot be closed until unpinned. Move a tab to a drawer and toggle it. Change shortcut order, try switching templates and choose **Keep editing**. Save and restart. Make a second draft, cancel and verify the saved version returns. Restore just this template and verify that a second edited template is unchanged.
- During desktop setup, check for ten layouts, Open sky first, and no pin editor. After setup, open **Layouts → Full map** and press **T** to move Places first. Save, switch views and relaunch. Verify the order persists. Check that **Field Mode** is the ninth shortcut by default. Verify it opens and closes with one click and leaves GPS and recording off. Remove all pins, open **Field Mode** from **More**, close it and reopen **Customize**. Check **Reset → Cancel** retains the empty set and **Reset → Done** restores all nine pins with Layers, MRMS and SPC first. Test **T**, the separate timeline and 3D Dock.
- Select a live station. Confirm MRMS starts off in **Radar**, loads on request and starts on in **National Overview**. Check the observation age before changing to **HRRR forecast** and checking its run and valid time.
- Check **Layers** in each of the three views. Enable **Surface obs** and **Satellite** separately and together, select a station and check the displayed report time. On a recorded storm, try **Storm tracks** and check for missing estimates.
- Pin a location in Analysis. Open **Forecast tools**, verify its target and compare all four **Storm environment** clocks. Choose **Restore radar panes**.
- With controlled alert fixtures, check a warning that intersects only a custom place’s radius, a warning outside all radii, and a watch. Only the first should trigger the foreground tone. Check a Special Weather Statement with a long area list and confirm its topic comes first in the bulletin and read-aloud text.

### Push-to-talk with a physical microphone

Use a test profile on each desktop OS, Android and a supported browser on HTTPS or localhost.
Record pass or fail separately for each device. See [Voice commands](voice-commands.md).

- Open **Voice** on KFWS Reflectivity. Confirm no model downloads until you choose **Download English**. Deny microphone access and check that the product and playback stay unchanged. Grant access, then press again on Android.
- Hold the mic, wait for **Listening**, say “storm relative velocity” and release. Verify the mic turns off and KFWS switches to SRV without **Apply**. Choose **Undo** within six seconds and verify Reflectivity returns.
- With a keyboard, hold **M**, say “velocity” and release. Repeat with “reflectivity”. Verify typing M in a search field, pressing modifier shortcuts and auto-repeat never start a recording.
- Say “dual view”, “quad”, “3D”, “2D”, “national” and “radar”. Verify the controls follow each command immediately and the station replay returns. In a linked view, hold W and D, then release. Both maps should move together and stop. Say “zoom in” and “zoom out” and repeat with **Z** and **X**, then **Page Up** and **Page Down**. Check that both maps zoom one level per command, without an Apply prompt. Hold each key and verify zoom stops on release. Type WASDZX in Places and press Page Up or Page Down. Verify the map stays still.
- Say “save this place as School”. Check the coordinates and cancel. Repeat, apply, and verify a single marker survives a reload. “Save pin as Park” should require a pinned reading. “Add Dallas Texas” should fill Places without starting an online search.
- Hold past five seconds. Verify capture ends and a recognized product switches once. In separate recordings, press Escape or switch away before release. Verify capture stops and nothing changes.
- With the pack installed, disconnect the network while a scan is loaded. Verify a product switches immediately and “next scan” asks for confirmation. Reconnect, remove the pack and reopen Voice. Verify the download is offered again.

### Compass field checks

Run `HOOKECHO_BASE_URL=http://127.0.0.1:4357/ node scripts/web/compass.mjs` against a built local viewer. The test uses simulated positions and a local route response. Set `HOOKECHO_TEST_OSRM` to an OSRM origin to test a provider with the Oklahoma City and Norman fixtures.

- Open **Field mode** from the pinned shortcut, the unpinned menu and Midnight’s **More → Controls**. Start off the California coast with KBHX. Check that the pin matches the initial map center, including on a clean phone. Verify it never silently falls back to zero coordinates. Switch panes and verify the correct site and scan.
- Deny GPS, pick a reference and a target, then move each independently. Compare distance and true bearing with **Map tools → Measure**. Allow GPS, simulate loss of fix, disconnect and check that tracking ends. Repeat with a physical Android device and desktop gpsd. Check that the Android location listener stops in the background, resumes on return, and stays off after disconnect. Check that readings older than two minutes are unavailable.
- Compare a historical tracked storm with its Level III source. Confirm that missing motion, excessive uncertainty and lost identity withhold estimates. Scrub between scans and check time labels and cell identity.
- Use test polygons covering a pin, overlapping its radius and outside it. Check individual bulletins, holes, expiration and delayed coverage. Add stops across a polygon without a route server. Verify coordinates go to the routing provider only after **Calculate road route**.
- Log observations without GPS, undo one, and verify the remaining coordinates and timestamps in the GeoJSON. Verify a saved map, interrupt a download, and reopen a dated radar snapshot offline on web. Verify no more than six completed scans through the selected frame are saved, even late in the UTC day. Check the warnings status after reconnecting.

### Live volume in the full web app

Run the [live volume checks](VOLUME_VALIDATION.md#run-locally) in a desktop browser and repeat the interaction checks on a physical phone. Record the station, map center, volume identifier and ray times. Keep the optional workbench’s GPU tests separate.

- Choose a live NEXRAD site near visible echoes. From a single flat **Reflectivity** map, open **3D**. Check that the station and center match. The newest completed Level II file can lag the map’s partial scans.
- Orbit and select **Find peak**. Change **Height** and verify the same gate’s dBZ, beam height and ray time stay fixed. Open **Slice**, move it north or south and select a bar in **Vertical profile**. Check the gate’s UTC time and open **Source ray** to inspect its range and elevation.
- Interrupt the network after a successful load. Choose **Refresh** and check that **Refresh failed** appears while the age of the previous scan keeps advancing. Restore connectivity and choose **Retry**. Use **Map**, pan and reopen **Volume**. Check the new center.
- Return to **2D**. Test **3D** separately during archive playback, on Velocity and in linked Analysis. Confirm the map tilts and no current live volume replaces the selected data.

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
  Tap a mast and verify the active station marker moves to it. Zoom out to the
  national view and check that nearby sites become dots. Save another map
  and reopen the app to confirm the choice persists.
- Start in **Midnight**. Check that the phone dock clears the system gesture area.
  Tap the **HookEcho logo** to switch through all [five layouts](GUIDE.md#phone-interfaces).
  Rotate in each layout, including a landscape launch. Check that the desktop toolbar
  stays hidden. Switch hands in **Arc**, check a place in **Beacon**, toggle forecast
  playback in **Reel** and swap products in **Tandem**. Return to **Midnight**.
- In **More → Touch layout**, move the scale and thumb controls left, enlarge buttons,
  move playback above the product and reorder shortcuts. Save, rotate and relaunch.
  Verify each orientation keeps its own choices. Reset, interrupt Save with a system
  gesture and tap Cancel. Check that the saved arrangement survives.
- On a tablet, choose **Customize → Touch layout → Touch dock** in portrait.
  Verify landscape still uses the desktop toolbar. Return to desktop in portrait
  and confirm saved pane arrangements and the current station are intact.
- In **Storm volume → Display settings → Arrange controls**, move the selectors
  below the scene and choose a height. Check Save and Cancel, rotate and draw
  a slice. In Split, interrupt a divider drag and confirm the width rolls back.
- Use **More → Edit shortcuts** to replace Layers with Places. Relaunch, verify the
  change persists only for Midnight, then restore the defaults. Try **More → Map tools**.
- Tap the station, open **Display filter** on reflectivity and change the cutoff.
  Verify that the scale follows the value. Reset to 16 dBZ. Select **Radial velocity**
  above the timeline and check that site search remains available. Switch back to rain.
- Use **Source & tilt** in the station sheet to select a source and elevation.
- Open **More → Places**. Choose **Pin map center** and save it as
  **Home**. Tap the **Edit** pencil, change the radius and tap **Save changes**.
  Reopen the editor and check that Back returns to the list. With no saved style,
  verify that **Places → Map style** shows **Tile** and that the Home frame and
  radius ring use the same orange as **Pin**.
- Change **Loop length** and **Speed** directly in Controls. Reopen the drawer and
  check both values. Check the **Level II** and **Level III** labels against
  the displayed scan before and after a source change. Pause, choose **Tilt**
  above the map and return to **2D**. Verify the scan, site and center stay in place.
- In **Tilt**, twist two fingers to turn the map. Tap the compass
  to face north without losing tilt. Check **Flat**, **Normal** and **High** on
  station Rain. Open **Storm profile** over a paused Level II storm, pan the
  map and check that the readings follow the crosshair. Confirm that closing
  the profile restores the peak setting. Level III should offer source guidance.
- From **Midnight**, open **Compare → Four panes**. Check that the top row shows
  reflectivity and velocity, with correlation coefficient and differential reflectivity
  below. Pan, zoom, play, step linked scans and switch stations across all four panes.
  Change a product, pin a point and enlarge a pane. Return to **Single pane**.
  Open **More → National** and return to local radar. Verify shortcuts are preserved.
- Turn on SPC and choose Day 1, Day 2, and Day 3 on a narrow screen. Verify the checkmark follows the selected day. Toggle SPC
  off and back on to verify the last selected day returns.
- Back in **Radar**, tap the green Play triangle. Verify the loop starts,
  the timeline moves and a red Pause button replaces Play. Tap again to stop
  the loop. Drag the timeline and check the station clock against the scan.
- Open **Map & colors** from **More** on both narrow and wide phones.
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
  browser bars visible. Open **Controls** and **Map & colors**, then select
  **Radial velocity** from the **Inset** product menu. Check again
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
