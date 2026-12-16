# Moore radar lesson

`ktlx.bin` is an offline teaching sample of NOAA NEXRAD Level II data from
KTLX, Oklahoma, on May 20, 2013. These are historical radar observations.
The four planes below occupy 24,192 bytes each, in order, with no header.

| Plane | NOAA volume | Native sweep interval, UTC | Encoding |
| --- | --- | --- | --- |
| 0 | [20:25:11](https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/KTLX20130520_202511_V06.gz) | 20:25:11.750–20:25:28.362 | Reflectivity |
| 1 | [20:33:46](https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/KTLX20130520_203346_V06.gz) | 20:33:46.077–20:34:02.682 | Reflectivity |
| 2 | [20:38:00](https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/KTLX20130520_203800_V06.gz) | 20:38:00.553–20:38:17.155 | Reflectivity |
| 3 | [20:38:00](https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/KTLX20130520_203800_V06.gz) | 20:38:17.773–20:38:31.810 | Radial velocity |

All planes use the lowest tilt (about 0.53°). Each pixel samples the native
gate at its center. Reflectivity uses unsigned whole dBZ with 0 for missing,
range-folded or below 10 dBZ. Velocity uses signed whole knots (negative toward
the radar, positive away), with −128 for missing or range-folded data. Velocity
uses the transmitted values without dealiasing.

Each 252 × 96 grid runs left to right, top to bottom, north up. Square Web
Mercator pixels span −98.08° to −97.02° longitude with center latitude 35.355°.
The north and south edges are approximately 35.519502° and 35.190162°.

## Rebuild the sample

Run from the workspace root on a native Linux host with the Rust toolchain,
curl and gzip. The sampler is a standalone utility and stays out of the viewer.

```sh
set -eu
cargo build --locked -p wxdata
data="$PWD/crates/hookecho/data/tour"
tmp=$(mktemp -d)
rustc --edition 2021 -L dependency=target/debug/deps \
  --extern wxdata=target/debug/libwxdata.rlib "$data/sample.rs" -o "$tmp/sample"
cd "$tmp"
for time in 202511 203346 203800; do
  key="KTLX20130520_${time}_V06"
  curl -fsS "https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/$key.gz" -o "$key.gz"
  gzip -d "$key.gz"
done
./sample
cmp ktlx.bin "$data/ktlx.bin"
```

The SHA-256 digest of the 96,768-byte sample is
`a180ff49502c6e17bb0648abfec370e8acd52f26d6d07a12cb54bc2b1aa72311`.

## Other exercises

The warning overlay uses the [Iowa Environmental Mesonet storm-based warning
archive at 20:25:11 UTC](https://mesonet.agron.iastate.edu/geojson/sbw.py?ts=2013-05-20T20%3A25%3A11Z).
The Norman office's tornado warning OUN.TO.W.0026 had a scheduled expiration
of 20:45 UTC. Its 20:23 polygon was replaced at 20:33, so the outline is only
used on the 20:25 scan.

Surface observations come from the [IEM ASOS archive](https://mesonet.agron.iastate.edu/request/download.phtml)
for May 20, 2013. The layer pairs each station's most recent observation with
the 20:38 radar scan. Local times use CDT (UTC−5). Temperatures and wind
speeds are rounded to whole degrees Fahrenheit and miles per hour.

| Station | UTC | Temperature °F | Wind, degrees and knots |
| --- | --- | --- | --- |
| KOKC | 20:37 | 71.6 | 04019G26KT |
| KOUN | 20:35 | 78.8 | 19003KT |
| KTIK | 20:37 | 73.4 | 34031G35KT |

The Hourly chart is a separate illustrative exercise with fictional rain
chances. No live alert, saved place, or forecast is created by these examples.
