# HookEcho media capture

The current viewer gallery is shared by the repository and the website under
`site/public/shots/hookecho-*.webp`. The radar, Controls, Analysis, and mobile-browser
captures use the May 20, 2013 KTLX archive. National Overview and SPC use conditions
at capture time. Keep the captions tied to their data and capture environments.

The tools below also build the historical Radar Zeta, Station Inspector, and native
Android media. Review the output before committing. A successful screenshot command
only confirms that a file was written.

```sh
./scripts/shots/shoot.sh archive   # desktop archive stills and hero GIF
./scripts/shots/shoot.sh live      # desktop live-weather stills
./scripts/shots/shoot.sh check     # references and size budget
node scripts/shots/capture-web-showcase.cjs
./scripts/shots/encode-web-showcase.sh
node scripts/shots/capture-web-showcase.cjs /tmp/hookecho-showcase phone
./scripts/shots/encode-mobile-showcase.sh /tmp/hookecho-showcase/mobile-loop
./scripts/shots/encode-android-showcase.sh
```

`shoot.sh` runs the release binary under nested Xvfb with a scratch profile. Historic scenes use `HOOKECHO_GOTO`. Check that live scenes contain the advertised data. Web captures use archived KTLX for reproducible playback and active feeds for MRMS, storm attributes, and model layers. The `design` group captures Station Inspector and Map Margin. The `education` group uses the built site's `dist/radar-education.json` to match every lesson's camera and archive time. For a focused menu refresh, `inspector` captures the desktop menu and alert panel, and `phone-inspector` captures the compact menu. The encoder accepts `design`, `education`, `inspector` and `tour` as its optional second argument. Set `HOOKECHO_BASE_URL` to the candidate web app and `HOOKECHO_CAPTURE_GPU=1` in a hardware-backed Wayland session for the web capture. Source scenes are documented in `site/DEMO_CAPTURE.md`.

The mobile-web set uses a 430×932 browser viewport and the real May 20, 2013 KTLX archive. Convert the `phone` group's `mobile/` stills to JPGs in `docs/shots/mobile/`. The encoder keeps the entire viewport and writes the `phone-current` videos, poster, and mobile GIF from `mobile-loop/`. Captions identify whether the media came from a browser or the native Android app.

The native Android set in `docs/shots/android/` and the Fastlane store screenshots is captured separately from an installed APK. The Android encoder writes `android-current` videos/poster and an Android GIF without overwriting the mobile-web set. Supply ten fresh raw frames and a `capture.json` provenance record in `/tmp/hookecho-android-frames/`, with menu captures in `/tmp/`. The December 4, 2026 native set uses a Pixel 7 Android 15/API 35 emulator, a debug-signed native x86_64 APK with release-optimized Rust, and the default crop `1080:2208:0:132` on 1080×2400 screenshots. It depicts the same KTLX archive as the browser set, with the fine site ring and bold warning outlines. For another device, set `ANDROID_CAPTURE_CROP=width:height:x:y` after checking its insets. Preserve real-device app data and saved places. Record emulator captures as emulator evidence, never as physical-device testing or signed-release verification.

Before committing, inspect the full-size frames and the site at phone and desktop widths. Check that the radar scene is populated, labels and timestamps agree with captions, warning and forecast panels contain real data, and no personal notification or address appears. Then run `./scripts/shots/shoot.sh check`, `npm run build`, and `npm run test:site` from `site/`.
