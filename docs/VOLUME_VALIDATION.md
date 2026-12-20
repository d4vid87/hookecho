# Level II volume validation

**Status — research only.** The default viewer offers a tilted map with optional intensity peaks from one sweep. For a vertical reading, use **Rain → Tilt → Storm profile**. Heights are estimated above the radar. A taller peak in the map effect means stronger reflectivity.

## Live 3D preview

The opt-in web build adds **Rain → 3D → Live storm volume**. Center the map on nearby echoes and use a live NEXRAD station. The 80 km window stays fixed while the viewer is open. **Map** returns to the original view. Use **Slice** for a vertical section through a selected return and **Source ray** to check the sample time, geometry and estimated beam depth.

The preview requests the latest published Level II file through the radar catalog. Each minute while visible, it checks for a new object. A map showing streaming sweeps may be ahead of the volume. The age clock uses the last included reflectivity ray, with a stale indication at 15 minutes. A failed update keeps the last good view and shows a retry state. The minimum display filter starts at 35 dBZ or lower for weaker scenes. Changing the display threshold never changes the input gate values.

The [snapshot builder](../crates/wxdata/src/volume3d/native/snapshot.rs) requires a matching station and object start time, exactly one volume start and end, ray times within those boundaries, a span of at most 20 minutes and at least two distinct reflectivity elevations. A delimited file can still have gaps. No data are carried over from earlier sweeps to fill them. The live preview uses the same grid and renderer as the archive viewer. The normal release build does not include this entry point.

### Measured browser outputs

The browser worker returned the following two scans centered at 45.535° N, 122.965° W. Both used VCP 215 with 15 selected elevations. [Independent MetPy reconstruction](../scripts/checks/volume-preview.py) checked map placement from the file's radar coordinates, cut timing, occupancy, cell maxima, source gate identity and modeled heights. All 482,734 occupied cells matched across 1,922,308 qualifying gate observations. For these two captures, an independent grid traversal agreed on 39,050 pixel probes in ten views. MetPy reported unrecognized message 32. These comparisons use message 31 reflectivity.

| KRTX on Dec 20, 2026 · UTC file start | Gates | Cells | Peak dBZ | Multilevel profiles spanning >60 s | Maximum span | 95th percentile horizontal offset |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 02:49:04 | 959,404 | 241,448 | 59.5 | 25,697 / 25,826 | 360.511 s | 298.6 m |
| 02:56:15 | 962,904 | 241,286 | 60.0 | 25,611 / 25,829 | 360.415 s | 299.2 m |

**Timing and sampling.** The profile now gives the time between the earliest and latest winning gates. Reflectivity at different heights can represent different stages of a moving storm. There is no motion compensation. The offset is the horizontal distance from a winning gate to the grid node. It excludes navigation and propagation errors.

**Beam depth and aggregation.** The inspector estimates the height difference at the same slant range for elevation angles ±0.475° from beam center using the [NWS nominal half-power beamwidth](https://training.weather.gov/nwstc/NEXRAD/RADAR/Section1-2.html) and 4/3 Earth. The first KRTX capture gave median vertical depths of 347, 654 and 1,042 m at slant ranges 0–30, 30–60 and 60–100 km. In those bands the 95th percentile difference between a cell maximum and the arithmetic mean of its gate dBZ values was 8.50, 5.08 and 3.00 dBZ. This quantifies within-cell contrast. The average of logarithmic values has no role in constructing the display.

The same diagnostics on the KTLX, KBMX and KTLH archives below found maximum profile time spans of 246.014, 378.930 and 260.067 s. KBMX had 20,786 winning gates beyond 100 km with a median nominal vertical depth of 1,817 m. Neither the grid spacing nor the modeled beam extent establishes physical resolution or cloud-top height. Independent observations and additional atmospheric profiles are still needed.

### Run locally

Use the project's web toolchain, including the matching wasm-bindgen CLI and the wasm32-unknown-unknown target. The launcher serves the experimental build on loopback in its own web root.

```bash
scripts/web/volume-preview/live.sh
# In another shell, with Puppeteer available
out=$(mktemp -d)
HOOKECHO_CAPTURE="$out" node scripts/web/volume-preview/live-smoke.mjs
key=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["object"])' "$out/KRTX.json")
curl -fSL "https://unidata-nexrad-level2.s3.amazonaws.com/${key:4:4}/${key:8:2}/${key:10:2}/KRTX/$key" -o "$out/KRTX"
uv run scripts/checks/volume-preview.py "$out" "$out" --station KRTX
HOOKECHO_PREVIEW="$out" HOOKECHO_STATIONS=KRTX node --test scripts/web/volume-preview/{live,validation}.test.mjs
HOOKECHO_VOLUME="$out/KRTX" HOOKECHO_OBJECT="$key" cargo test --locked -p wxdata --features experimental-volume --lib recorded_completed -- --ignored
```

The live smoke test needs measured echoes in the Portland window. It captures the current object, so results change with the weather. It injects one failed refresh and checks recovery, retained controls, narrow layout and return to the map. The browser tests used Chromium WebGL2 with software rendering. A forced software WebGPU run failed at map buffer creation. Physical phone and cross-GPU validation remain open.

## Interactive archive preview

The [local preview](../scripts/web/volume-preview/) uses multiple measured reflectivity elevations. Select an archive, drag to orbit and click a return. **Slice** opens an east–west section through the selection. **Top** shows the uppermost visible sample at each location. **Find peak** selects the strongest return in the current view, including peaks hidden inside the volume. Open **Source ray** for the original cut, gate index, angles, range and horizontal offset. The profile includes dimmed samples below the current filter. Selecting one lowers the filter.

The [Rust exporter](../crates/wxdata/examples/volume_preview.rs) crops each observation in radar-relative coordinates before assigning gate centers to a 161 × 161 × 37 grid. The window spans 80 × 80 km and 0–18 km above the radar with 500 m spacing. Edge cells are clipped. A cell retains its strongest measured gate and its source time. An empty cell has no qualifying measurement. The display leaves those gaps open. The boxes represent the grid spacing, not physical beam width. Vertical exaggeration changes only the display.

[Independent MetPy reconstruction](../scripts/checks/volume-preview.py) checked 1,968,408 in-window gates. All 562,604 occupied cells matched the independently computed maximum and an actual source gate, including its timestamp. The reference checks every selected cut's acquisition interval. The two decoders share the same selection and propagation assumptions.

| Archive | Center east, north (km) | In-window gates | Occupied cells | Peak (dBZ) | Height shift, median / p95 / max (m) | Shifts ≥250 m |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| KTLX · May 20, 2013 | −15, 8 | 817,565 | 192,378 | 69.5 | 16.3 / 50.7 / 102.7 | 0 |
| KBMX · Mar 15, 2025 | −20, −76 | 280,307 | 137,844 | 65.0 | 98.6 / 250.9 / 333.3 | 7,087 |
| KTLH · Sep 26, 2024 | −28, −14 | 870,536 | 232,382 | 51.5 | 27.6 / 90.9 / 147.6 | 0 |

The sensitivity check changes the assumed effective Earth radius from 4/3 to 1× at fixed slant range and elevation for each winning gate. It does not regrid the volume or establish real atmospheric error bounds. In the Alabama example, 7,087 estimated heights shifted by at least half the vertical spacing. The highest visible sample cannot establish cloud-top height.

**Projection.** The browser uses CPU ray–box intersections with a shared depth and selection buffer. A [separate grid traversal](../scripts/web/volume-preview/validation.test.mjs) checked every seventh pixel along both axes in 15 views, including slices and top-down views. All 58,575 probes agreed on the first visible cell or empty space, including 8,093 returns. Chromium interaction checks passed at 1392 × 925 and in 393 × 852 touch emulation. Physical phone performance remains untested.

## Baseline display checks

The [archive test](../crates/wxdata/src/volume3d.rs) checked three archived Level II files. It selects the latest available reflectivity sweep for each displayed elevation. The acquisition span covers the selected rays. The count of displayed elevations can differ from the number of cuts in a file.

| Station and archive key time (UTC) | Elevations | Span | Revisited elevations | Beam samples compared | Matched CC or ZDR cuts |
| --- | ---: | ---: | ---: | ---: | ---: |
| KTLX 2013-05-20 20:25:11 | 14 | 249.200 s | 0 | 297,971 | 28 |
| KBMX 2025-03-15 23:05:59 | 15 | 359.248 s | 2 | 545,967 | 30 |
| KFWS 2025-01-10 01:04:04 | 14 | 239.890 s | 0 | 434,731 | 28 |

- At each cut boundary the newest selected radial was at or before the playhead. The test also checked one millisecond before and exactly at the end of each selected sweep. CC and ZDR pairing requires the same source sweep. The test checks matching elevation number, overlapping acquisition time and azimuth grid size.
- The Cartesian volume profile and vertical section agreed on all 1,278,669 beam samples across 54,000 columns per volume. The columns use azimuths 0.25° through 359.25° and ground ranges 1.07 through 150.07 km in one-degree and one-kilometer steps. Tolerances are 10⁻⁷ km for height and 10⁻⁴ dBZ for values. Both paths share display bins and a 4/3-Earth model. This measures internal consistency.
- A separate synthetic check compares height at 190 km and 6° against a law-of-sines calculation. Missing and folded gates stay out of the measured profile. Exact measured endpoints remain available beside large gaps.
- [MetPy 1.7.1 comparison](../scripts/checks/volume-reference.py) independently decoded each archive. All 22,261 measured gates and 14,024 missing or folded samples matched by elevation number, ray timestamp, azimuth, gate spacing and index. Missing and folded states are combined for this comparison. MetPy logged an unknown message type 32 on both 2025 files. The comparison covers REF data from message 31. It does not test the choice of geographic location, height, interpolation or GPU rendering.

## Why the original readings differed

At each displayed elevation we compared a 31 × 31 grid centered on the radar, with 0.067° longitude and 0.055° latitude increments. Native sampling chooses the nearest transmitted ray within its footprint. The display uses half-degree rows and keeps the last eligible ray that wrote each row. The audit tracks the source of each row. The same range gate index was selected wherever both paths returned a sample.

| Station | Both measured | Different rays | Difference > 0.51 dBZ | Maximum difference | Native only | Display only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| KTLX | 4,878 | 162 | 141 | 16.78 dBZ | 7 | 134 |
| KBMX | 9,832 | 719 | 644 | 19.32 dBZ | 9 | 142 |
| KFWS | 7,529 | 620 | 539 | 41.75 dBZ | 6 | 99 |

All **1,324** differences above 0.51 dBZ involved a different ray. The threshold allows for truncation in the 8-bit display encoding. The [assignment audit](../crates/wxdata/src/volume3d/native/tests.rs) traced 334 of the 375 display-only readings to locations outside the half-spacing support of every native ray. The other 41 and all 22 native-only cases had different row assignments, including empty rows.

## Sampling the original rays

Expanded to seven volumes, the same 31 × 31 test produced 2,103 value discrepancies over 0.51 dBZ, 81 native-only and 524 display-only readings. All 2,708 cases traced to differences in ray assignment (2,278) or gaps in angular support (430). These counts describe differences between sampling rules. The threshold is only a diagnostic. Production display bins are unchanged.

The [experimental sampler](../crates/wxdata/src/volume3d/native.rs) addresses three sources of error.

- **Range.** [NOAA ROC ICD 2620002T, Table XVII-B](https://www.roc.noaa.gov/public-documents/icds/2620002T.pdf#page=137) specifies range to the first gate center. Both previous paths treated it as the near edge. For a center of 2.125 km and spacing of 250 m, the first gate covers [2.000, 2.250) km. Moving the boundaries inward by half a gate changed 36,986 index selections among probes with a legacy gate. Using the actual ray elevation changed another 262 selections, with 36,900 net changes including edge losses. A changed index may still have the same reflectivity.
- **Direction and time.** Use the nearest eligible ray within half its reported angular spacing, breaking ties by earlier acquisition. This support convention does not estimate antenna beam width. Exclude retained sectors before the acquisition window and data after the playhead. Preserve below-threshold and folded codes separately. Skip interpolation and edge extension.
- **Repeated and split cuts.** Group by nominal elevation in the transmitted volume coverage pattern (VCP). Prefer surveillance REF over a companion Doppler cut, then choose the latest eligible sweep. KBMX previously selected cuts 19 and 12 at the same planned 0.396° angle. This policy selects 19 and 3 at about 0.396° and 0.483°. A missing or unknown plan is unsupported.

[Independent reference](../scripts/checks/volume-columns.py) uses MetPy 1.7.1 to decode the archives, the VCP to choose cuts, pyproj 3.8.0 for inverse geodesics on a 6,371 km sphere and the law of sines for slant range and height. Starting with only query coordinates, it checks every candidate azimuth, searches gate edges, and compares the chosen ray, timestamp, gate, value or state, slant range and estimated height. Each cut has 961 geographic probes plus 360 bearings including the north seam and ranges approaching 488 km.

| Volume | VCP | Cuts | Probes | Measured | Below threshold | Outside range | Angular gap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| KTLX | 12 | 14 | 18,494 | 5,438 | 8,330 | 3,745 | 981 |
| KBMX | 212 | 15 | 19,815 | 11,079 | 4,275 | 3,977 | 484 |
| KFWS | 12 | 14 | 18,494 | 8,459 | 5,690 | 3,948 | 397 |
| KTLH | 212 | 14 | 18,494 | 10,082 | 4,123 | 3,966 | 323 |
| KFTG | 35 | 9 | 11,889 | 1,908 | 8,798 | 1,133 | 50 |
| PAHG | 35 | 9 | 11,889 | 1,264 | 9,547 | 1,045 | 33 |
| PHKI | 215 | 9 | 11,889 | 520 | 10,196 | 1,048 | 125 |
| **Total** | | **84** | **110,964** | **38,750** | **50,959** | **18,862** | **2,393** |

All probes agreed. The largest height difference was 9.91 × 10⁻¹⁰ km at a 10⁻⁶ km tolerance. Both paths assume a 4/3 effective Earth radius, so this is numerical agreement under one model. Actual refraction and beam spread remain uncertain. No folded REF samples occurred in these probes. Synthetic tests cover folded gates.

**Partial acquisition.** The live scan merger retained 9,000–9,630 older radials as 90, 360, 719 and 720 rays from the first cut of a second KTLH archive arrived. With the actual new volume start time, all 23,040 queries matched the new data alone, including gaps. This is a replay of two consecutive archives. A separate KTLX replay removed cut 11 and reversed the other sweeps. On the 65 × 65 × 25 test grid, 2,119 previously occupied cells became empty. Cells whose maximum came from another cut stayed identical. For cut 11 alone, the first half matched a time-limited scan. Inserting the second half first, then the first half, then repeating the second half produced the original cut's maxima and source metadata. Live start-time detection and strategy changes still need field testing.

## What a voxel represents

On a 65 × 65 × 25 lattice spanning 300 × 300 × 18 km, a **point** queries the horizontal node and keeps the closest supported beam within half a vertical interval. A **peak** records the strongest measured REF gate whose center falls inside the cell. Empty cells stay empty. Each winner retains its cut, ray, timestamp, gate, slant range and estimated height above the radar.

MetPy independently projected **11,205,068** gate centers into the box. All **145,590** occupied cells agreed on the maximum and a valid winning gate. The point grid left 58,548 of those cells empty, and reported a value in 10 cells with no gate center. A ray footprint can reach a node across a cell edge. In 84,331 occupied cells the peak exceeded the point by more than 0.51 dBZ. The KTLX maximum was 69.5 dBZ versus 65 at sampled nodes, and KFTG was 52.5 versus 37.5. Peak aggregation favors stronger echoes and moves them to grid nodes for display. Never substitute a box maximum for a cursor reading.

### Resolution and memory

For each of the seven archives, compare the same box at three resolutions. The table counts cells with at least one gate center at or above 40 dBZ. A center miss means the node sample is absent or below 40 dBZ. These counts compare two aggregation rules and cannot be interpreted as missed storms. Offsets are the largest distances from a winning gate center to its displayed node, across all occupied cells.

| Nodes | Occupied | ≥40 dBZ | Center misses | Horizontal offset | Vertical offset | Peak storage |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 65 × 65 × 25 | 145,590 | 14,882 | 11,559 | 3.310 km | 375 m | 1.02–1.12 MB |
| 129 × 129 × 37 | 533,156 | 44,581 | 29,826 | 1.657 km | 250 m | 5.10–5.20 MB |
| 191 × 191 × 47 | 1,067,802 | 80,304 | 47,083 | 1.116 km | 196 m | 13.89–13.99 MB |

All three grids retained each volume's maximum. Uploading the 8-bit display texture introduced up to 0.251 dBZ of rounding error. Inspect the unquantized reading when comparing values against a threshold. Only the first resolution has been checked against the independent Python grid and GPU projections below.

Peak storage counts allocated cell and ray table capacity on x86-64. Each winner uses eight bytes for dBZ, ray ID and gate index. The shared ray table supplies the acquisition time, cut, geometry and angles. The grid rejects more than 65,535 selected rays. These sizes exclude the input scan, sampler, texture and rendering overhead. The original full-record layout required 5.92, 34.48 and 96.02 MB per grid respectively.

The compact layout reproduced all 14 point and peak CSV files byte for byte. All 21 resolution checks returned the same counts, maximum offsets and quantization errors. At the highest tested resolution this reduced peak grid storage by more than 85%.

## GPU projection

The [headless tests](../crates/hookecho/src/render3d_validation.rs) compared both grids from all seven stations on one NVIDIA RTX 4080. A diagnostic palette distinguishes all occupied texture indices after alpha blending. The tolerance is one byte per RGBA channel. The CPU and GPU use the same quantized texture and camera basis.

- **Horizontal slices.** Sampling the nearest endpoint-inclusive grid node fixed a half-cell shift near the edges. All 22,937,600 pixels in 350 slices at 256 × 256 agreed within tolerance, including 3,672,796 echo pixels.
- **Oblique views.** At true scale, test maximum projections at azimuth/elevation 30°/25° and 211°/8°, and a clipped first crossing at 131°/52° with index threshold 68. The CPU enumerates boundary intersections in double precision. The shader uses a direct camera ray basis and walks crossings in order when the test harness sets zero steps. Each method below has 42 views at 128 × 128 and 130,269 reference echo pixels.

| Traversal | Different pixels | Completely missed echoes | Extra echoes |
| --- | ---: | ---: | ---: |
| 96 fixed samples | 7,059 | 624 | 0 |
| 160 fixed samples | 4,195 | 359 | 0 |
| 256 fixed samples | 2,642 | 237 | 0 |
| Cell boundaries | 0 | 0 | 0 |

This checks rendering of the supplied discrete grid. It cannot validate what happened between observed rays, the physical height of an echo top, or accuracy on other GPUs.

## Before production integration

1. Expand the aggregation, location, timing and beam spread checks to additional ranges and VCPs. Examine different atmospheric assumptions and independent radar observations.
2. Check additional real incomplete volumes, folded data, missing cuts and mismatched source times. Keep unsupported data distinct from weak returns and any future interpolation.
3. Confirm cursor provenance and acquisition spans on the actual viewer, including edge-on views and clipping. Test other backends and physical phones. Bound memory, measure latency and handle cancellation before enabling the mode.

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

Continue in the same shell with the three files above. The second KTLH file is for the partial acquisition check only.

```bash
curl -fsSL "$base/2024/09/26/KTLH/KTLH20240926_230256_V06" -o "$out/KTLH"
curl -fsSL "$base/2024/09/26/KTLH/KTLH20240926_230807_V06" -o "$out/KTLH2"
curl -fsSL "$base/2025/01/01/KFTG/KFTG20250101_000017_V06" -o "$out/KFTG"
curl -fsSL "$base/2024/12/01/PAHG/PAHG20241201_000321_V06" -o "$out/PAHG"
curl -fsSL "$base/2024/07/04/PHKI/PHKI20240704_200418_V06" -o "$out/PHKI"

HOOKECHO_VOLUME="$out/KTLH" HOOKECHO_NEXT_VOLUME="$out/KTLH2" \
  cargo test --locked -p wxdata --lib partial_volume_ignores -- --ignored --nocapture

for site in KTLX KBMX KFWS KTLH KFTG PAHG PHKI; do
  export HOOKECHO_VOLUME="$out/$site"
  HOOKECHO_COLUMN_CSV="$out/$site-columns.csv" \
    cargo test --locked -p wxdata --lib recorded_native_columns -- --ignored --nocapture
  HOOKECHO_PEAK_CSV="$out/$site-peaks.csv" \
    cargo test --locked -p wxdata --lib recorded_grid_fidelity -- --ignored --nocapture
  uv run scripts/checks/volume-columns.py "$out/$site" "$out/$site-columns.csv" \
    --peaks "$out/$site-peaks.csv"
  cargo test --locked -p wxdata --lib recorded_resolution_sensitivity -- --ignored --nocapture
done
unset HOOKECHO_VOLUME
```

With a native wgpu adapter, run both rendering tests for each site. The native feature enables the validation harness. The interactive live entry point is web-only.

```bash
for site in KTLX KBMX KFWS KTLH KFTG PAHG PHKI; do
  HOOKECHO_VOLUME="$out/$site" cargo test --locked -p hookecho --features experimental-volume \
    --lib render3d::validation::measured_ -- --ignored --nocapture --test-threads=1
done
cargo test --locked -p hookecho --features experimental-volume \
  --lib gpu_volume_respects_palette_color_and_transparency -- --ignored
```

### Run the standalone preview

Use the KTLX, KBMX and KTLH files from above. The exporter writes to the ignored `target/volume-preview` directory. The server listens only on loopback at [port 4363](http://127.0.0.1:4363/). After the initial export, omit the argument to restart with the same files.

```bash
HOOKECHO_VOLUME="$out/KTLX" cargo test --locked -p wxdata --features experimental-volume \
  --lib recorded_interrupted -- --ignored --nocapture
scripts/web/volume-preview/run.sh "$out"
```

In a second shell, set `out` to the same archive directory.

```bash
uv run scripts/checks/volume-preview.py "$out" target/volume-preview
HOOKECHO_PREVIEW=target/volume-preview node --test scripts/web/volume-preview/validation.test.mjs
# Optional browser checks with Puppeteer 23.11.1 installed. Set CHROME_PATH for system Chromium.
node scripts/web/volume-preview/smoke.mjs
```
