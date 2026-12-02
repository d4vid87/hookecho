# HookEcho media capture · December 2, 2026

The website and GitHub gallery use HookEcho commit `614f7975` with Radar Zeta controls, the Fine Line site ring, and unfilled warning polygons with bold storm-scale outlines. Desktop and scientific-gallery frames came from the local WASM build and real weather feeds in a 1600 × 1000 viewport. The responsive web showcase uses a 430 × 932 viewport.

## Scenes and provenance

- Radar playback, four-product analysis and four tilts use archived KTLX scans from the May 20, 2013 Moore, Oklahoma event. Historical warning polygons follow the archive time.
- The scientific gallery includes the Tuscaloosa (April 27, 2011), El Reno (May 31, 2013), Mayfield (December 11, 2021), and Hurricane Ian (September 28, 2022) archives. Each caption identifies its event.
- The twelve radar lesson cards show the station and UTC date for the archive linked from each lesson.
- The national view, MRMS, SPC and forecast captures show conditions or source availability on December 2, 2026. The one-hour HRRR forecast is valid at 5:00 p.m. CST. The 24-hour MRMS precipitation capture spans southern California and Arizona. The regional mosaic and the storm attributes show southern Arizona, centered near Tucson.
- The map-overlay screenshot shows tornado and severe thunderstorm warning outlines over the Moore archive. The Alerts guide draws its illustrative boundaries over a separate capture of the same scan with operational alerts hidden.
- `phone-current` media and `docs/shots/mobile` show the archived Moore storm through the current mobile web interface.
- `android-current` media, `docs/shots/android`, and the Fastlane phone screenshots show the native Radar Focus layout and Quiet Shelf menus replaying the same Moore archive. They were recorded in an Android 15 / API 35 Pixel 7 AVD, using an x86_64 debug-signed APK with release-optimized Rust 1.98.0 code. The 1080 × 2400 screencaps were cropped to the 1080 × 2208 app area and resized to 540 × 1104 for stills and movies, or 420 × 859 for the GIF and poster. These images show the emulator build.

## Outputs

`scripts/shots/capture-web-showcase.cjs` stages the web scenes, and `scripts/shots/encode-web-showcase.sh` encodes the website videos, posters and GitHub GIFs. The older native Xvfb workflow remains available in `scripts/shots/shoot.sh`, but its debug frames were not used for this refresh. Full frames are preserved so controls are not clipped; radar scans are not interpolated or synthesized.

The website build copies the shared JPGs and hero GIF from `docs/shots`. Optimized WebP posters, responsive images, mobile movies and showcase assets are refreshed alongside those source images. `encode-mobile-showcase.sh` and `encode-android-showcase.sh` keep the mobile-browser and native Android media separate. Existing media aliases remain available with current images for incoming links. Press links point to the same GitHub gallery used by the README.

All screenshots and animations are recorded examples. The event date identifies the weather in a replay. The capture date identifies when the interface was recorded.
