# Level II volume validation

**Status — research only.** The default viewer offers a tilted map with optional intensity peaks from one sweep. For a vertical reading, use **Rain → Tilt → Storm profile**. Heights are estimated above the radar. A taller peak in the map effect means stronger reflectivity.

## What matched

The [archive test](../crates/wxdata/src/volume3d.rs) checked three archived Level II files. It selects the latest available reflectivity sweep for each displayed elevation. The acquisition span covers the selected rays. The count of displayed elevations can differ from the number of cuts in a file.

| Station and volume start (UTC) | Elevations | Span | Revisited elevations | Beam samples compared | Matched CC or ZDR cuts |
| --- | ---: | ---: | ---: | ---: | ---: |
| KTLX 2013-05-20 20:25:11 | 14 | 249.200 s | 0 | 297,971 | 28 |
| KBMX 2025-03-15 23:05:59 | 15 | 359.248 s | 2 | 545,967 | 30 |
| KFWS 2025-01-10 01:04:04 | 14 | 239.890 s | 0 | 434,731 | 28 |

- At each cut boundary the newest selected radial was at or before the playhead. The test also checked one millisecond before and exactly at the end of each selected sweep. CC and ZDR pairing requires the same source sweep. The test checks matching elevation number, overlapping acquisition time and azimuth grid size.
- The Cartesian volume profile and vertical section agreed on all 1,278,669 beam samples across 54,000 columns per volume. The columns use azimuths 0.25° through 359.25° and ground ranges 1.07 through 150.07 km in one-degree and one-kilometer steps. Tolerances are 10⁻⁷ km for height and 10⁻⁴ dBZ for values. Both paths share display bins and a 4/3-Earth model. This measures internal consistency.
- A separate synthetic check compares height at 190 km and 6° against a law-of-sines calculation. Missing and folded gates stay out of the measured profile. Exact measured endpoints remain available beside large gaps.
- [MetPy 1.7.1 comparison](../scripts/checks/volume-reference.py) independently decoded each archive. All 22,261 measured gates and 14,024 missing or folded samples matched by elevation number, ray timestamp, azimuth, gate spacing and index. Missing and folded states are combined for this comparison. MetPy logged an unknown message type 32 on both 2025 files. The comparison covers REF data from message 31. It does not test the choice of geographic location, height, interpolation or GPU rendering.

## What still blocks a scientific volume

At each displayed elevation we compared a 31 × 31 grid centered on the radar, with 0.067° longitude and 0.055° latitude increments. Native sampling chooses the nearest transmitted ray within its footprint. The display uses half-degree rows and keeps the last eligible ray that wrote each row. The audit tracks the source of each row. The same range gate index was selected wherever both paths returned a sample.

| Station | Both measured | Different rays | Difference > 0.51 dBZ | Maximum difference | Native only | Display only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| KTLX | 4,878 | 162 | 141 | 16.78 dBZ | 7 | 134 |
| KBMX | 9,832 | 719 | 644 | 19.32 dBZ | 9 | 142 |
| KFWS | 7,529 | 620 | 539 | 41.75 dBZ | 6 | 99 |

All **1,324** differences above 0.51 dBZ involved a different ray. The threshold allows for truncation in the 8-bit display encoding. It is a diagnostic, not a scientific acceptance criterion. The test reports those differences even when all geometry and timing assertions pass. The 22 native-only and 375 display-only readings also need investigation. These samples describe three files only.

Before enabling a scientific volume in the viewer:

1. Preserve actual ray footprints and collection times. Compare native and gridded results at azimuth boundaries, gaps, overlaps, range edges and repeated cuts. Verify the first gate center and edge convention independently.
2. Validate geolocation, individual ray elevation and beam height against independent calculations over more stations and scan strategies. Include incomplete live scans, stale sectors and missing tilts. Keep unsupported areas empty.
3. Keep measured, interpolated and unsupported regions distinct. The experimental sampler can interpolate over gaps up to 4 km and extend edge samples by less than 1.5 km. Neither behavior establishes measured coverage.
4. Compare the rendered GPU slices and cursor values to independently decoded rays at true scale. Show acquisition span, available tilts and uncertainty. Verify memory limits, cancellation and interaction on physical devices.

## Reproduce from the repository root

The following uses Bash, Cargo, curl, gzip and uv. It downloads public archive files into a fresh temporary directory. MetPy runs in an isolated environment and adds no application dependency.

```bash
set -euo pipefail
out=$(mktemp -d)
base=https://unidata-nexrad-level2.s3.amazonaws.com
curl -fsSL "$base/2013/05/20/KTLX/KTLX20130520_202511_V06.gz" | gzip -dc > "$out/KTLX"
curl -fsSL "$base/2025/03/15/KBMX/KBMX20250315_230559_V06" -o "$out/KBMX"
curl -fsSL "$base/2025/01/10/KFWS/KFWS20250110_010404_V06" -o "$out/KFWS"
for site in KTLX KBMX KFWS; do
  HOOKECHO_VOLUME="$out/$site" HOOKECHO_GATE_CSV="$out/$site.csv" \
    cargo test --locked -p wxdata --lib recorded_volume_audit -- --ignored --nocapture
  uv run scripts/checks/volume-reference.py "$out/$site" "$out/$site.csv"
done
```

The CSV export is optional and refuses to overwrite existing files. Normal unit tests run offline without the archive files.
