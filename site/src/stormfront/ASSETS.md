# Homepage and weather dashboard artwork

- The simulated storm in `intro/` uses the opening frame of `site/src/landing/wall-cloud.frag` at time and lift zero. Desktop renders are 2048 × 1152 and 2880 × 1620. Portrait renders are 896 × 1792 and 1280 × 2560. Each uses 240 ray steps with full lighting and 10-bit AVIF at quality 62. The same frame covers startup, still mode, reduced motion and devices without WebGL 2. `wall-cloud.webp` and its portrait version provide the WebP fallback. `lift.webp` and its portrait version are earlier renders of the raised cloud.
- `moore-radar.webp`, `moore-analysis.webp` and `moore-3d.webp` are 1250-pixel exports of the archived HookEcho views in `docs/shots/showcase`. The live weather dashboard is at `/weather/`.

- `storm.webp` is an illustrative storm landscape created with image generation. The photo does not depict a current weather event.
- `mark.svg` is traced from the reflectivity sweep in the [May 3, 1999 KTLX Level II volume](https://unidata-nexrad-level2.s3.amazonaws.com/1999/05/03/KTLX/KTLX19990503_235621.gz). The tight curl is enlarged for legibility at small sizes.
- `lab-ref.webp` and `lab-vel.webp` show the same 0.5° scan from the [May 20, 2013 KTLX Level II volume](https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/KTLX20130520_202511_V06.gz). The images use custom color ramps and matching 40.5 km crops. Velocity is raw radial velocity and can alias.
- The replay uses the existing HookEcho videos in `site/public/showcase`. The captured warnings are historical.
- Font and icon license notices sit alongside the artwork in `site/public/stormfront`.
