# Where the data comes from

[Documentation](README.md) · [Viewer guide](GUIDE.md) · [Source contracts](source-contracts.md)

## Which time should I check?

| View | Clock to use | Why it matters |
| --- | --- | --- |
| Station radar and Analysis | Time of the displayed product and elevation | Linked panes can differ by seconds. A retained image keeps its original station and time. |
| [Live 3D](#live-storm-volumes) | Scan interval and the selected ray’s time in UTC | A completed Level II volume can trail the map. Measurements at different elevations can be minutes apart. |
| National Overview | MRMS valid time and individual layer times | The radar mosaic, surface fronts and 250 hPa winds update separately. |
| National model forecasts | Run time plus forecast lead | A 09:00 run at +3 h is valid at noon in the same time zone. Warnings remain live. |
| Warnings | Bulletin issue, hazard start and expiration | A map loop can show old scans alongside current alerts. Archived radar uses historical warnings where available. |
| Layers → Models | Forecast valid time | Model playback and radar playback run independently. Check the run and valid time after changing models. |
| Forecast tools | Location, valid time and model run | Latest guidance updates independently of scan playback. A briefing marked **Replay** uses historical time. |

This inventory spans the default viewer and the optional workbench. Native clients
generally read upstream directly. Browser/PWA clients use the allowlisted
same-origin feed proxy where required; `--serve` provides the local equivalent.
Optional provider keys belong to the user.

Observation age is time since acquisition, not time since download. Publication,
first-seen, receipt and product-generation clocks are different. Cadence depends
on scan strategy and upstream conditions; the values below are descriptive, not
latency guarantees. See the [checked primary sources](radar-freshness-research-2026-11.md)
and [measurement report](radar-freshness-2026-11.md).

## Radar

| Feed | Source | Delivery / timing meaning | Key |
| --- | --- | --- | --- |
| Level II archive | `unidata-nexrad-level2` on AWS | Completed volumes; selected moment/tilt time comes from radial acquisition. The old `noaa-nexrad-level2` bucket retired September 1, 2025. | no |
| Level II live chunks | `unidata-nexrad-level2-chunks` | Incremental sweeps, including supplemental low-level revisits. Acquisition bounds, chunk Last-Modified and receipt are tracked separately. Missing or retained sectors are not new observations. | no |
| Level II alternate | Iowa Environmental Mesonet recent volumes | Alternate delivery of the selected station's observations; “Iowa State” identifies the provider, not the radar's location. | no |
| Level III products | Unidata S3 and NWS `tgftp` `sn.last` | PDB generation/volume clocks are distinct from message transmission. DVL/EET generation fields carry volume-end time per the ICD. `sn.last` is mutable and revalidated on a short cache policy. | no |
| TDWR | Unidata S3 Level III tilts TZ0–2 / TV0–2 | Product generation time is available; individual beam acquisition times are unavailable. Separate product/tilt clocks can differ. | no |
| N0B multi-radar mosaic | Unidata S3, nearby sites | Independently timed single-site products; constituent sites can disagree in age. | no |
| MRMS national mosaic and fields | NOAA MRMS on AWS | Product valid time from GRIB metadata; cadence varies by product. A mosaic's valid time does not prove every contributing observation has that age. | no |
| Regional and worldwide radar | National providers, EUMETNET OPERA/ODIM, regional composites and RainViewer fallback | Capability, attribution, source time and geographic availability differ. This is not worldwide equivalent-resolution single-site Level II coverage. See `world_radar.rs`, `opera.rs`, `dwd.rs`, `eccc.rs` and regional adapters. | depends on provider |

Immutable archive objects remain cacheable. Day listings, live chunk discovery
and mutable latest pointers have bounded freshness; the service worker does not
cache radar/proxy responses. User-requested offline packs remain a separate
feature. Upstream Last-Modified is HTTP object metadata, not observation time.

In the local viewer, **Auto** uses the base Level III product first and loads Level II
when zoomed in. The radar status names the station, scan time, and source of the
image on screen. On live NEXRAD sites, use the toolbar’s **Source** and **Tilt**
button to select Auto, Level II, or Level III and an available elevation for the scan and product.

### Live storm volumes

The [full web viewer](GUIDE.md#explore-a-live-storm-volume) uses a single NEXRAD station’s latest completed Level II scan or a selected complete archive file. Reflectivity opens first. The station map can already show incoming sweeps from the next scan. While visible, the volume checks for a new file every minute. Its age starts at the last included ray for the displayed product. **Stale** appears at 15 minutes. **Refresh failed** means the previous volume may still be on screen.

| What the viewer shows | How to interpret it |
| --- | --- |
| Velocity | The signed sample with the greatest absolute radial speed per cell. Negative means toward the radar. Positive means away. Raw velocities can alias. |
| Correlation | The lowest measured correlation coefficient per cell. A lower **Maximum CC** hides larger values. Weak signals can also have low correlation. |
| Reflectivity | The strongest measured return whose radar sample center falls in that cell. The grid spans 80 × 80 km horizontally and 0–18 km above the radar, with 500 m spacing. One strong sample can color a whole cell. |
| Lit volume | Nearby echoes blend visually. A tap reports a contributing measured sample. Check **Profile** or the flat slice for gaps that smoothing can conceal. |
| An empty space | Lower **Minimum return** to check for weak echoes. Unsampled cells remain empty in the data. No readings are borrowed from previous scans. |
| **Beam height** | Estimated height of the selected beam center above the radar using a 4/3 Earth-radius model. Local ground elevation may differ. The highest displayed sample cannot establish cloud-top height. |
| **Ray time** and **Vertical profile** | Check the time at each height. The radar scans one elevation at a time, and the storm can move between sweeps. The volume does not adjust for this movement. |

**Ascent** and **Storm profile** sample the available tilts at a point in the displayed scan. The volume’s **Vertical profile** instead shows the selected product’s winning sample in each grid cell above the selected position. These values can differ, especially along a sharp edge. Optional peaks on the tilted map encode the strength of a single sweep.

See the [volume control reference](INTERFACE.md#live-storm-volume-controls) and [validation results](VOLUME_VALIDATION.md) for source measurements, sampling tests and limitations.

## Warnings, outlooks and reports

| Feed | Source | Cadence | Latency | Key |
| --- | --- | --- | --- | --- |
| Active alerts | `api.weather.gov/alerts/active` | polled while live | varies with refresh, connectivity and boundary lookup | no |
| U.S. alert backup | [NOAA watch, warning and advisory maps](https://mapservices.weather.noaa.gov/eventdriven/rest/services/WWA/watch_warn_adv/MapServer) | source updates about every 5 minutes | boundaries may lag the NWS bulletin | no |
| Archived warning polygons | IEM `sbw.py` GeoJSON | on demand, any past instant | archival | no |
| SPC Day 1–3 outlooks | SPC static GeoJSON | per outlook issue | minutes | no |
| SPC mesoscale discussions | NWS map service | as issued | minutes | no |
| WPC excessive rainfall outlook | WPC map service | per issue | minutes | no |
| Local storm reports (live + archive) | IEM `lsr.geojson` | as filed | minutes to hours (human-filed) | no |
| Tornado climatology (1950–2022) | SPC severe-weather database CSV | annual | archival | no |
| NWS damage surveys | DAT ArcGIS Feature Server | days after the storm | days | no |
| ProbSevere v3 | NOAA/CIMSS | ~2 min | ~2–4 min | no |
| Aviation SIGMET/AIRMET | aviationweather.gov | as issued | minutes | no |
| Winter storm severity index | WPC map service | per day/issue | minutes | no |

**Backup** appears when HookEcho uses NOAA’s storm and county maps after a failed, empty, stale or slow national NWS response. Coverage can be incomplete. Map records lack full bulletin text and revision history, so warning tones pause during backup and the app retries NWS automatically. **Delayed** means the latest refresh failed or is stale. Check [weather.gov](https://www.weather.gov/) for official updates.

The **SPC** day picker requests and refreshes the selected operational outlook.
An outlook can contain a valid all-area status from SPC and no polygons. Archived
radar times apply to archived warning polygons; an enabled SPC overlay still
shows the current operational outlook.

## Observations

| Feed | Source | Cadence | Latency | Key |
| --- | --- | --- | --- | --- |
| METAR station plots | aviationweather.gov | hourly (plus specials) | minutes | no |
| Nearest-station conditions | `api.weather.gov` observations | ~hourly | minutes | no |
| NDBC buoys and coastal stations | `latest_obs.txt` | ~hourly | ~1 h | no |
| mPING precipitation type | OU/NSSL mPING API | as reported | minutes | **yes** (free) |
| PIREPs | aviationweather.gov | as filed | minutes | no |
| Hurricane-hunter HDOBs | NWS `tgftp` recon bulletins | 30 s in-storm | ~2–5 min | no |
| River flood gauges | NOAA NWPS | ~15 min–1 h | ~1 h | no |
| Air quality (AQI) | AirNow (EPA) | hourly | ~1 h | **yes** (free) |
| Personal weather stations | WeatherFlow Tempest | 1 min | seconds | **yes** (yours) |
| Personal weather stations | Weather Underground | ~5 min | minutes | **yes** (yours) |
| Storm spotter positions | Spotter Network placefile | 1 min | ~1 min | no |
| Radiosonde soundings (RAOB) | University of Wyoming | 00Z / 12Z | 1–2 h | no |
| GOES GLM lightning | GOES-East/West on AWS, netCDF-4 granules | 20 s | **~40 s** | no |
| Snowfall analysis (NOHRSC) | NOHRSC gridded GRIB2 | 4×/day (00/06/12/18Z) | ~1–3 h | no |

## Models and forecasts

| Feed | Source | Cadence | Latency | Key |
| --- | --- | --- | --- | --- |
| Ensemble point forecasts (GEFS, IFS, AIFS) | Open-Meteo ensemble API | model dependent | check run and valid times | no |
| HRRR future radar (REFC) | HRRR on AWS, byte-range GRIB2 | hourly runs, F00–F18 | **~1–2 h** behind the run hour | no |
| HRRR fields (wind, CAPE, SRH, snow, smoke) | same | hourly runs | ~1–2 h | no |
| Regional simulated reflectivity, precipitation and 2 m temperature | NOAA HRRR and RRFS 3 km grids on AWS | hourly, longer runs every 6 hours | varies by forecast hour | no |
| RAP mesoanalysis | RAP on AWS | hourly runs | ~1 h | no |
| NWS point forecast | `api.weather.gov` gridpoints | ~hourly | minutes | no |
| Point forecast outside the US | Open-Meteo (ECMWF/GFS/ICON) | hourly | minutes | no |
| Area forecast discussions | `api.weather.gov` products | per issue (~2×/day + updates) | minutes | no |
| Surface fronts | WPC `CODSUS` bulletin | ~4×/day | ~1 h | no |
| GFS and GEFS | NOAA `noaa-gfs-bdp-pds` and `noaa-gefs-pds` on AWS | every 6 hours | varies by forecast hour | no |
| ECMWF IFS and EPS mean | [ECMWF Open Data](https://www.ecmwf.int/en/forecasts/datasets/open-data) on Google Cloud | every 6 hours | varies by grid and forecast hour | no |
| Tropical cyclones (positions, cones, tracks, wind radii) | NHC `CurrentStorms.json` + MapServer | per advisory (6 h, plus intermediates) | minutes | no |
| Storm surge | NHC map service | per advisory | minutes | no |

**Layers → Models** reads GRIB2 fields from the newest available run with the requested forecast hour. It checks the field, level, run and valid time. Readings use the forecast grid before color mapping. **Play loop** pins that run and uses its published spacing and horizon. A missing lead shortens the loop. If only one step is available, playback stops on that step.

| Product | Models | What the map shows |
| --- | --- | --- |
| Simulated composite reflectivity (REFC) | HRRR, RRFS, GFS | Instantaneous simulated reflectivity in dBZ. Values below 5 dBZ stay transparent. |
| Estimated reflectivity | Euro (ECMWF IFS), EPS mean | Surface estimate in dBZ from the instantaneous total precipitation rate (`tprate`). EPS averages all 51 members before conversion. |
| Estimated reflectivity | GEFS mean | Surface estimate in dBZ from the ensemble mean accumulation divided by its 3- or 6-hour interval. |
| Precipitation (APCP or tp) | HRRR, RRFS | Water equivalent in the **hour ending** at the selected lead |
| Precipitation (APCP or tp) | GFS, ECMWF IFS, EPS mean | Total water equivalent **since the run began** |
| Precipitation (APCP) | GEFS mean | Published mean for the preceding 3 or 6 hours. For example, +9 h covers +6 to +9 and +12 h covers +6 to +12. |
| Air temperature (TMP or 2t) | All six | Instantaneous temperature 2 meters above ground |

The **Estimated reflectivity** maps use the Marshall–Palmer rain relation `Z = 200 R^1.6`, with surface rate `R` in mm/h and reflectivity in dBZ given by `10 log10(Z)` for positive rates. This estimates a surface rain echo. The simulated composite uses the strongest echo in a vertical column. Surface estimates can miss hail, snow and intensity peaks, especially after averaging across members or hours.

Accumulations start at the first positive forecast hour. NOAA reports water mass in kg/m², equivalent to depth in mm. HookEcho converts ECMWF totals from meters to mm. The map uses a logarithmic scale starting at 0.1 mm. Fahrenheit settings show depth in inches and Celsius settings show mm. The [NOAA GFS inventory](https://www.nco.ncep.noaa.gov/pmb/products/gfs/gfs.t00z.pgrb2.0p25.f003.shtml) lists composite reflectivity and total precipitation separately.

| Model | Forecast hours available in the layer | Grid or statistic |
| --- | --- | --- |
| HRRR and RRFS | Hourly to 48 and 84 hours respectively | 3 km regional data, with runs beyond 18 hours at 00, 06, 12 and 18 UTC |
| GFS | Hourly to 120, then every 3 hours to 384 | 0.25° |
| ECMWF IFS | Every 3 hours to 144, then every 6 hours to 360 | 0.1° surface grid cropped to North America |
| GEFS mean | Every 3 hours to 240, then every 6 hours to 384 | NOAA mean of 30 perturbations, 0.25° then 0.5° after day 10 |
| EPS mean | Every 3 hours to 144, then every 6 hours to 360 | 0.25° mean of the control and all 50 perturbations from one run |

The longer ECMWF forecasts use 00 or 12 UTC runs. The EPS layer requires all 51 fields. Downloads vary with the field and forecast hour, from about 18 MB for temperature to roughly 33 MB for some precipitation totals. ECMWF forecasts © ECMWF, provided under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). HookEcho computes the EPS mean, crops the detailed IFS surface field and renders both on the map.

In **Layers**, Tropical checks the NHC storm list every 15 minutes while enabled on a live map. An empty list skips the map requests. With active storms, the app looks up layer IDs in the service catalog and requests cones and forecast points. It requests wind polygons only for the selected threshold and surge polygons only when you enable surge.

In a place forecast, expanding **Station and model history** requests HRRR, RTMA and GFS temperature samples. Reopening the chart at the same point within 15 minutes reuses the results. The GFS series includes f00 from the three preceding six-hour cycles and f00–f12 from the newest usable cycle. Missing objects leave gaps. The chart and exports distinguish run time from valid time.

## Analysis and verification

| Feed | Source | Cadence | Latency | Key |
| --- | --- | --- | --- | --- |
| CONUS RTMA / URMA temperature, dewpoint, pressure, 10 m U/V wind, 10 m gust, surface visibility, and one-hour precipitation | [NOAA NOMADS RTMA filter](https://nomads.ncep.noaa.gov/gribfilter.php?ds=rtma2p5) / [NCEP RTMA system](https://emc.ncep.noaa.gov/emc/pages/numerical_forecast_systems/rtma.php) | hourly analysis; precipitation uses separate RTMA/URMA GRIB objects and labels the interval end | valid-data age shown from decoded frame | no |
| Warning verification (POD, FAR, CSI, lead time) | IEM "Cow" (`mesonet.agron.iastate.edu`) | on demand, per office and day | the report database's own lag (days) | no |
| Ionospheric electric field (PPEF) | NOAA/NCEI PPEF model | 5 min | ~1 h ahead (a forecast) | no |
| Ground electric field | a field mill you run and point the app at | yours | yours | no |

## Imagery, maps and cameras

| Feed | Source | Cadence | Latency | Key |
| --- | --- | --- | --- | --- |
| GOES ABI imagery | NOAA Cloud and Moisture Imagery, visible C02, infrared C13 and mid-level water vapor C09 | varies by scene | check the image timestamp | no |
| Basemap (vector and raster) | OpenMapTiles / Carto | static | — | no |
| Basemap (Mapbox styles) | Mapbox | static | — | **yes** (yours) |
| Basemap (MapTiler styles) | MapTiler | static | — | **yes** (yours) |
| FAA WeatherCams | FAA (US only, thick in Alaska) | ~10 min stills | minutes | no |
| Caltrans highway cameras | Caltrans, 12 districts | live HLS or periodic stills | seconds to minutes | no |
| Windy webcams (global) | Windy | ~10 min | minutes | **yes** (free) |
| Wildfire perimeters and incidents | WFIGS ArcGIS | daily perimeters | ~1 day | no |
| Street-address geocoding | U.S. Census Geocoder | on demand | Approximate street-segment coordinates | no |
| Business, town, ZIP code and place geocoding | OpenStreetMap Nominatim | on demand | Place match, subject to provider coverage | no |
| NOAA Weather Radio audio | third-party relays you supply | live | seconds | no |

Address and place searches send the entered query to the corresponding provider.
The HookEcho proxy handles these lookups without shared response caching.

## Optional services and credentials

Core radar and warning feeds require no personal provider key. Some overlays depend on separate services. Check the **Key** column before troubleshooting an empty layer. Coverage and service availability vary by location.

The viewer uses GOES GLM and MRMS for lightning products where supported. It does not include a Blitzortung feed or a paid radar tier.

### What leaves the device

- A feed request can include a station, map region, coordinates or time. An address lookup includes the search text.
- Desktop update checks contact GitHub Releases. An optional AI discussion digest sends the requested discussion text to Anthropic with your configured key.
- [Settings sync](sync.md) uses the connected Google Drive app folder. Synced settings can include provider keys. Review the sync guide before enabling it on another device.
- Configured notification destinations such as ntfy, Discord, Slack and Matrix receive the notifications you enable.

## Keys

Configure personal provider keys in the relevant settings. Never include keys, credentials or saved-place coordinates in a public issue. See [source contracts](source-contracts.md) for provider-specific requirements and [worldwide radar](worldwide-radar.md) for region-specific access.
