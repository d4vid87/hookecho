# HookEcho media capture

Use the [GitHub gallery](../../docs/shots/showcase/README.md) for the full-size screenshots, the animated Sweep loop and its reduced-motion still. The website uses smaller copies in `site/public/shots/`, videos and posters in `site/public/showcase/` and historical case cards in `site/public/education/`. See
[the capture record](../../site/DEMO_CAPTURE.md) for the scenes, data times, and
viewport sizes used in this set.

## Capture the browser viewer

Build the lightweight bundle with `./scripts/web/build.sh`, then serve `web/`
with a local server. Open the viewer in a fresh browser profile so saved places
and personal settings stay out of the captures.

- Use the May 20, 2013 KTLX archive for the Radar and linked Analysis loops.
  Confirm the intended product and scan displayed before capturing each frame.
- Capture the interface gallery and bottom bar editor in Sweep. Pin a point
  in Prism and compare Quad, Wipe and Ascent. Keep the time on each map visible.
- Capture Controls, Display, Playback and Places on desktop. Include both
  playback states and the open SPC day picker.
- For the [phone gallery](../../docs/shots/showcase/README.md#phone-layouts),
  start in a fresh phone viewport and capture setup with Midnight selected.
  Replay Moore, tap the logo to change layouts and capture Midnight, Arc with the
  fan open, Beacon, Reel and Tandem. Wait for the basemap, scans and archived
  warnings in every pane. Keep the clocks and product labels visible.
  Save the six WebP files under `docs/shots/showcase/phone-*.webp`.
- For a live volume, record station, center, scan interval, tilt count, height
  scale and threshold. Use the [standalone viewer](../../docs/VOLUME_VALIDATION.md#run-the-standalone-preview)
  for repeatable archive examples. Label those separately from live 3D.
- Use the displayed data time when captioning the MRMS and SPC captures.
  Confirm that a warning in an archive example belongs to that archived scan.
- Use the replay links in the built site's `radar-education.json` for case
  thumbnails. Verify each station, archive date, and displayed product.

Encode stills as WebP and recordings as H.264 MP4. Mobile clips can also include
WebM. Keep captured controls visible and label browser captures as browser media.

## Capture native Android

Capture the installed APK separately on a test device or emulator. For the
[Android guide](../../android/README.md#native-viewer-preview), save the three
setup screens and Midnight’s **Compare** sheet as `layout.webp`, `theme.webp`,
`location.webp` and `compare.webp` in `docs/shots/android/`. Keep system bars
visible and record the APK revision and Android version.

For video and store images, the encoder
expects ten PNGs named `00.png` through `09.png`, their `capture.json` record,
and the raw menu captures. Run
`./scripts/shots/encode-android-showcase.sh FRAMES CAPTURES` to produce the
native video, poster, stills and Fastlane store images.
Set `ANDROID_CAPTURE_CROP=width:height:x:y` for the captured device's app insets.
Record the device or emulator, APK type, archive source, and capture date.

The older `shoot.sh` desktop scenes and the web showcase scripts remain
available for the optional full workbench. Its Station Inspector and
four-tilt captures predate the current lightweight viewer.

## Verify

Inspect the output at full size. Check that frame times and warning status
match the caption and that the images show only test data. From the repository
root run `./scripts/shots/shoot.sh check`. From `site/` run `npm test`,
`npm run build`, and `npm run test:site`.
