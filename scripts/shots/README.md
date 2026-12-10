# HookEcho media capture

The website and GitHub guides share their current browser captures in
`site/public/shots/`, replay videos and posters in `site/public/showcase/`, and
historical case cards in `site/public/education/`. See
[the capture record](../../site/DEMO_CAPTURE.md) for the scenes, data times, and
viewport sizes used in this set.

## Capture the browser viewer

Build the lightweight bundle with `./scripts/web/build.sh`, then serve `web/`
with a local server. Open the viewer in a fresh browser profile so saved places
and personal settings stay out of the captures.

- Use the May 20, 2013 KTLX archive for the Radar and linked Analysis loops.
  Confirm the intended product and scan displayed before capturing each frame.
- Capture Controls, Display, Playback, and Find a location at desktop and
  mobile viewport widths. Capture both playback states and the open SPC day
  picker.
- Use the displayed data time when captioning the MRMS and SPC captures.
  Confirm that a warning in an archive example belongs to that archived scan.
- Use the replay links in the built site's `radar-education.json` for case
  thumbnails. Verify each station, archive date, and displayed product.

Encode stills as WebP and recordings as H.264 MP4. Mobile clips can also include
WebM. Keep captured controls visible and label browser captures as browser media.

## Capture native Android

Capture the installed APK separately on a test device or emulator. The encoder
expects ten PNGs named `00.png` through `09.png`, their `capture.json` record,
and the raw menu captures. Run
`./scripts/shots/encode-android-showcase.sh FRAMES CAPTURES` to produce the
native video, poster, README gallery, and Fastlane store images.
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
