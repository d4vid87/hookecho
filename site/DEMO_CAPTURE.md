# HookEcho media capture · December 4, 2026

The Station Inspector images use the December 4 release candidate and the May 20, 2013 KTLX archive. The desktop captures show the station navigation and the local tools beside an archived Map Margin bulletin in a 1600 × 1000 viewport. The phone menu was captured separately at 430 × 932 in the browser and in the native Android emulator. The native layers image shows the Weather & map overlays submenu.

The other scenes retain their original capture provenance. The core replay uses source revision `1293f9d4`, the earlier Map Margin and Android release images use `1470839a`, and the December 4 desktop tour combines the Station Inspector capture with the existing MRMS, SPC, layout, four-tilt and radar stills.

## Scenes and provenance

- Radar playback, four-product analysis and four tilts use archived KTLX scans from the May 20, 2013 Moore, Oklahoma event. Historical warning polygons follow the archive time.
- The scientific gallery includes the Tuscaloosa (April 27, 2011), El Reno (May 31, 2013), Mayfield (December 11, 2021), and Hurricane Ian (September 28, 2022) archives. Each caption identifies its event.
- The twelve radar lesson cards show the station and UTC date for the archive linked from each lesson.
- The national view, MRMS, SPC and model captures show conditions or source availability at capture time on December 4, 2026. The regional mosaic and storm attributes show the KDGX radar area in Mississippi.
- The map-overlay screenshot shows tornado and severe thunderstorm warning outlines over the Moore archive. Map Margin shows an issued and expired tornado warning from the Iowa Environmental Mesonet archive. The Alerts guide draws illustrative boundaries over a separate capture of the same scan with operational alerts hidden.
- `phone-current` media and `docs/shots/mobile` show the archived Moore storm through the current mobile web interface.
- `android-current` media, `docs/shots/android`, and the Fastlane phone screenshots show Radar Focus, Station Inspector, and Map Margin in the native app over the same Moore archive. They were recorded in an Android 15 / API 35 Pixel 7 emulator, using debug-signed x86_64 APKs with release-optimized Rust 1.98.0 code. The 1080 × 2400 captures were cropped to the 1080 × 2208 app area and resized to 540 × 1104 for stills and movies, or 420 × 859 for the GIF and poster.

## Outputs

`scripts/shots/capture-web-showcase.cjs` stages the web scenes. `scripts/shots/encode-web-showcase.sh` encodes the website videos, posters, and GitHub GIFs. The GIFs of the single-site radar follow the 8 FPS cadence and hold the newest scan for two seconds. The guided replay uses its original half-second steps to match the captions. Full frames preserve the controls and show the recorded radar scans.

The website build copies the shared JPGs and hero GIF from `docs/shots`. Optimized WebP posters, responsive images, mobile movies and showcase assets are refreshed alongside those source images. `encode-mobile-showcase.sh` and `encode-android-showcase.sh` keep the mobile-browser and native Android media separate. Existing media aliases remain available with current images for incoming links. Press links point to the same GitHub gallery used by the README.

All screenshots and animations are recorded examples. The event date identifies the weather in a replay. The capture date identifies when the interface was recorded.
