//! NOAA regional forecast grids, including HRRR and RRFS simulated radar.
//!
//! Fetch the individual GRIB2 message via the model's `.idx` byte offsets.
//! Reproject the Lambert grid onto the regular lat/lon grid used by the MRMS
//! renderer. Preserve peak reflectivity, interpolate temperature and hourly QPF.

use crate::alerts::USER_AGENT;
use crate::field::{
    DataClass, DataStamp, FieldDescriptor, FieldFamily, FieldFrame, FieldId, MissingData,
    ModelDefinition, QualitySummary, SamplingPolicy, ValueKind,
};
use crate::mrms::MrmsField;
use chrono::{DateTime, Datelike, Timelike, Utc};
use futures_util::StreamExt;

const BUCKET: &str = "https://noaa-hrrr-bdp-pds.s3.amazonaws.com";
const RAP_BUCKET: &str = "https://noaa-rap-pds.s3.amazonaws.com";
const NAM_BUCKET: &str = "https://noaa-nam-pds.s3.amazonaws.com";
/// The National Blend of Models, in GRIB2 with `.idx` sidecars. Not `noaa-nbm-pds`: that bucket
/// republished as per-element GeoTIFF, which would need a TIFF decoder to read one field.
const NBM_BUCKET: &str = "https://noaa-nbm-grib2-pds.s3.amazonaws.com";
const RRFS_BUCKET: &str = "https://noaa-rrfs-ops-pds.s3.amazonaws.com";

pub static REFLECTIVITY_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.hrrr.composite-reflectivity"),
    source: "NOAA HRRR",
    family: FieldFamily::Model,
    display_name: "HRRR composite reflectivity",
    short_name: "HRRR Future Radar",
    search_aliases: &["future radar", "forecast radar", "refc", "dbz"],
    units: "dBZ",
    value_kind: ValueKind::Scalar,
    palette_key: "reflectivity",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: true,
};

pub static CAPE_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.mesoscale.cape"),
    source: "NOAA regional models",
    family: FieldFamily::Model,
    display_name: "Surface convective available potential energy",
    short_name: "CAPE",
    search_aliases: &["instability", "environment", "hrrr", "rap"],
    units: "J/kg",
    value_kind: ValueKind::Scalar,
    palette_key: "cape",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: true,
};

pub static TEMP_2M_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.hrrr.temperature-2m"),
    source: "NOAA HRRR",
    family: FieldFamily::Model,
    display_name: "HRRR 2 m temperature",
    short_name: "HRRR temperature",
    search_aliases: &["surface temperature", "analysis", "forecast"],
    units: "K",
    value_kind: ValueKind::Scalar,
    palette_key: "temperature",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: true,
};

pub static SRH_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.mesoscale.srh"),
    source: "NOAA regional models",
    family: FieldFamily::Model,
    display_name: "Storm-relative helicity",
    short_name: "SRH",
    search_aliases: &["shear", "environment", "hrrr", "rap"],
    units: "m²/s²",
    value_kind: ValueKind::Scalar,
    palette_key: "srh",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: true,
};

pub static UPDRAFT_HELICITY_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.hrrr.updraft-helicity-swath"),
    source: "NOAA HRRR",
    family: FieldFamily::Model,
    display_name: "HRRR updraft helicity swath",
    short_name: "Future Rotation Tracks",
    search_aliases: &["uh", "rotation", "storm track"],
    units: "m²/s²",
    value_kind: ValueKind::Accumulation,
    palette_key: "updraft-helicity",
    sampling: SamplingPolicy::Nearest,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};

pub static SNOWFALL_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.hrrr.snowfall"),
    source: "NOAA HRRR",
    family: FieldFamily::Model,
    display_name: "HRRR accumulated snowfall",
    short_name: "Forecast Snowfall",
    search_aliases: &["snow", "accumulation", "asnow"],
    units: "m",
    value_kind: ValueKind::Accumulation,
    palette_key: "snowfall",
    sampling: SamplingPolicy::Nearest,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};

pub static SMOKE_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.hrrr.smoke"),
    source: "NOAA HRRR",
    family: FieldFamily::Model,
    display_name: "HRRR near-surface smoke",
    short_name: "Wildfire Smoke",
    search_aliases: &["mass density", "air quality", "fire"],
    units: "kg/m³",
    value_kind: ValueKind::Scalar,
    palette_key: "smoke",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: false,
};

pub static THUNDER_PROBABILITY_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("model.nbm.thunder-probability"),
    source: "NOAA NBM",
    family: FieldFamily::Model,
    display_name: "NBM thunder probability",
    short_name: "Thunder Probability",
    search_aliases: &["tstm", "lightning", "nbm"],
    units: "%",
    value_kind: ValueKind::Probability,
    palette_key: "thunder-probability",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: false,
};

/// Which model to pull a field from.
///
/// HRRR is the forecast model this module was written for. RAP is here for its **f00 analysis**:
/// the same fields, assimilated from observations rather than projected forward, which is what
/// people mean when they ask for "mesoanalysis" (SPC's own surface objective analysis is RAP plus
/// surface obs). It costs one URL and one grid spacing — everything downstream is identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Model {
    #[default]
    Hrrr,
    Rap,
    /// Operational RRFS v1, hourly with extended forecasts every six hours.
    Rrfs,
    /// HRRR's pressure-level file. Not offered as a user-facing source — it exists for the
    /// effective-layer parameters, which need real columns.
    HrrrPressure,
    /// Archived NAM CONUS nest. Retain the identifier for older scenes.
    NamNest,
    /// National Blend of Models, CONUS domain. Statistically post-processed guidance rather than
    /// a raw model: no updraft helicity, but the calibrated probabilities nobody else publishes.
    Nbm,
}

impl Model {
    pub fn definition(self) -> ModelDefinition {
        match self {
            Self::Hrrr => ModelDefinition {
                id: "hrrr",
                label: "HRRR",
                provider: "NOAA",
                base_url: BUCKET,
                cycle_hours: 1,
                max_forecast_hour: 48,
                grid: "3 km Lambert conformal CONUS",
                regrid_resolution_deg: 0.04,
                index_suffix: ".idx",
                expected_latency_minutes: None,
                domain: "CONUS",
                ensemble: false,
            },
            Self::HrrrPressure => ModelDefinition {
                id: "hrrr-pressure",
                label: "HRRR pressure",
                grid: "3 km Lambert conformal CONUS pressure levels",
                ..Self::Hrrr.definition()
            },
            Self::Rap => ModelDefinition {
                id: "rap",
                label: "RAP",
                provider: "NOAA",
                base_url: RAP_BUCKET,
                cycle_hours: 1,
                max_forecast_hour: 51,
                grid: "13 km Lambert conformal North America",
                regrid_resolution_deg: 0.15,
                index_suffix: ".idx",
                expected_latency_minutes: None,
                domain: "North America",
                ensemble: false,
            },
            Self::Rrfs => ModelDefinition {
                id: "rrfs-v1",
                label: "RRFS v1",
                provider: "NOAA",
                base_url: RRFS_BUCKET,
                cycle_hours: 1,
                max_forecast_hour: 84,
                grid: "3 km Lambert conformal CONUS",
                regrid_resolution_deg: 0.04,
                index_suffix: ".idx",
                expected_latency_minutes: None,
                domain: "CONUS",
                ensemble: false,
            },
            Self::NamNest => ModelDefinition {
                id: "nam-conus-nest",
                label: "NAM 3 km nest (archive)",
                provider: "NOAA",
                base_url: NAM_BUCKET,
                cycle_hours: 6,
                max_forecast_hour: 60,
                grid: "3 km Lambert conformal CONUS nest",
                regrid_resolution_deg: 0.04,
                index_suffix: ".idx",
                expected_latency_minutes: None,
                domain: "CONUS",
                ensemble: false,
            },
            Self::Nbm => ModelDefinition {
                id: "nbm",
                label: "NBM",
                provider: "NOAA",
                base_url: NBM_BUCKET,
                cycle_hours: 1,
                max_forecast_hour: 264,
                grid: "2.5 km CONUS blend",
                regrid_resolution_deg: 0.035,
                index_suffix: ".idx",
                expected_latency_minutes: None,
                domain: "CONUS",
                ensemble: false,
            },
        }
    }

    pub fn validate_forecast_hour(self, hour: u16) -> anyhow::Result<()> {
        anyhow::ensure!(
            self != Self::NamNest,
            "NAM has retired. Select RRFS or HRRR for live forecasts."
        );
        anyhow::ensure!(
            hour <= self.definition().max_forecast_hour,
            "{} forecast hour {hour} exceeds F{}",
            self.label(),
            self.definition().max_forecast_hour
        );
        Ok(())
    }

    pub fn supports_forecast_hour(self, cycle_hour: u32, hour: u16) -> bool {
        match self {
            Self::Hrrr | Self::HrrrPressure => {
                hour <= 18 || cycle_hour.is_multiple_of(6) && hour <= 48
            }
            Self::Rap => hour <= 21 || cycle_hour % 6 == 3 && hour <= 51,
            Self::Rrfs => hour <= 18 || cycle_hour.is_multiple_of(6) && hour <= 84,
            Self::NamNest | Self::Nbm => hour <= self.definition().max_forecast_hour,
        }
    }

    /// The GRIB2 file for a cycle + forecast hour.
    fn url(self, date: &str, cycle_hour: u32, fh: u8) -> String {
        let base = self.definition().base_url;
        match self {
            Model::Hrrr => {
                format!("{base}/hrrr.{date}/conus/hrrr.t{cycle_hour:02}z.wrfsfcf{fh:02}.grib2")
            }
            // The pressure-level file: full mandatory levels with dewpoint and with U and V as
            // separate messages, which the surface file and RAP's awp130 both lack.
            Model::HrrrPressure => {
                format!("{base}/hrrr.{date}/conus/hrrr.t{cycle_hour:02}z.wrfprsf{fh:02}.grib2")
            }
            // awp130 is the 13 km CONUS pressure/surface product — the one with CAPE and helicity.
            Model::Rap => {
                format!("{base}/rap.{date}/rap.t{cycle_hour:02}z.awp130pgrbf{fh:02}.grib2")
            }
            Model::Rrfs => format!(
                "{base}/rrfs.{date}/{cycle_hour:02}/rrfs.t{cycle_hour:02}z.2dfld.3km.f{fh:03}.conus.grib2"
            ),
            Model::NamNest => format!(
                "{base}/nam.{date}/nam.t{cycle_hour:02}z.conusnest.hiresf{fh:02}.tm00.grib2"
            ),
            // `co` is the CONUS domain; the forecast hour is three digits here, not two.
            Model::Nbm => format!(
                "{base}/blend.{date}/{cycle_hour:02}/core/blend.t{cycle_hour:02}z.core.f{fh:03}.co.grib2"
            ),
        }
    }

    /// Hours between cycles. Walking back an hour at a time past a model that runs every six only
    /// ever finds 404s.
    fn cycle_hours(self) -> u32 {
        self.definition().cycle_hours
    }

    /// Regular-grid cell size (degrees) for the regrid: a shade coarser than the model's native
    /// spacing, so the scatter fills every target cell instead of leaving a grid of holes.
    /// HRRR is ~3 km, RAP ~13 km.
    fn res_deg(self) -> f64 {
        self.definition().regrid_resolution_deg
    }

    pub fn label(self) -> &'static str {
        self.definition().label
    }
}

/// A decoded HRRR forecast field plus its run/valid times.
pub struct HrrrForecast {
    pub field: MrmsField,
    /// Model cycle (run) initialization time (UTC).
    pub run: DateTime<Utc>,
    /// Forecast hour past the run.
    pub fcst_hour: u8,
}

impl HrrrForecast {
    /// Valid time = run + forecast hour.
    pub fn valid(&self) -> DateTime<Utc> {
        self.run + chrono::Duration::hours(self.fcst_hour as i64)
    }

    /// Wrap future radar in the common field metadata path.
    pub fn into_reflectivity_frame(self) -> FieldFrame {
        self.into_frame(&REFLECTIVITY_DESCRIPTOR, Model::Hrrr)
    }

    pub fn into_frame(
        self,
        descriptor: &'static FieldDescriptor,
        model: Model,
    ) -> FieldFrame {
        let date = self.run.format("%Y%m%d").to_string();
        let source_identity = model.url(&date, self.run.hour(), self.fcst_hour);
        self.into_frame_with_identity(descriptor, source_identity)
    }

    pub fn into_swath_frame(
        self,
        descriptor: &'static FieldDescriptor,
        model: Model,
    ) -> FieldFrame {
        let date = self.run.format("%Y%m%d").to_string();
        let first = model.url(&date, self.run.hour(), 1);
        let last = model.url(&date, self.run.hour(), self.fcst_hour);
        self.into_frame_with_identity(descriptor, format!("{first} … {last}"))
    }

    fn into_frame_with_identity(
        self,
        descriptor: &'static FieldDescriptor,
        source_identity: String,
    ) -> FieldFrame {
        let valid_time = self.valid();
        FieldFrame::new(
            descriptor,
            self.field,
            DataStamp {
                source_identity,
                issue_time: Some(self.run),
                run_time: Some(self.run),
                valid_time,
                received_time: Utc::now(),
                class: if self.fcst_hour == 0 {
                    DataClass::Analysis
                } else {
                    DataClass::Forecast
                },
                quality: QualitySummary::Unknown,
                available_members: None,
            },
        )
    }
}

/// Fetch the REFC forecast for `fcst_hour` from the most recent available HRRR run.
/// Tries recent cycles (allowing for the ~1–2 h data latency), newest first.
pub async fn fetch_forecast(http: &reqwest::Client, fcst_hour: u8) -> anyhow::Result<HrrrForecast> {
    fetch_reflectivity(http, Model::Hrrr, fcst_hour).await
}

/// Forecast quantities available in the map layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapProduct {
    Reflectivity,
    Precipitation,
    Temperature,
}

/// Fetch a map field, initialization time and optional accumulation start.
/// A pinned run never falls back to an adjacent cycle during playback.
pub async fn fetch_map_field(
    http: &reqwest::Client,
    model: Model,
    product: MapProduct,
    fh: u16,
    run: Option<DateTime<Utc>>,
) -> anyhow::Result<(MrmsField, DateTime<Utc>, Option<u16>)> {
    anyhow::ensure!(matches!(model, Model::Hrrr | Model::Rrfs), "select HRRR or RRFS");
    let (var, level, min_valid, start) = match product {
        MapProduct::Reflectivity => {
            let level = if model == Model::Rrfs {
                "entire atmosphere (considered as a single layer)"
            } else {
                "entire atmosphere"
            };
            ("REFC", level, -30.0, None)
        }
        MapProduct::Precipitation => {
            anyhow::ensure!(fh > 0, "hourly precipitation begins at F001");
            ("APCP", "surface", 0.0, Some(fh - 1))
        }
        MapProduct::Temperature => ("TMP", "2 m above ground", 0.0, None),
    };
    let hour = fh.try_into()?;
    if let Some(run) = run {
        anyhow::ensure!(
            run.minute() == 0 && run.second() == 0 && run.nanosecond() == 0
                && model.supports_forecast_hour(run.hour(), fh),
            "invalid regional run or lead"
        );
        let field = fetch_run_field(http, model, run, hour, var, level, min_valid).await?;
        return Ok((field, run, start));
    }
    let fc = fetch_field(http, model, var, level, hour, min_valid).await?;
    Ok((fc.field, fc.run, start))
}

/// Instantaneous simulated composite reflectivity, in dBZ.
pub async fn fetch_reflectivity(
    http: &reqwest::Client,
    model: Model,
    fh: u8,
) -> anyhow::Result<HrrrForecast> {
    let (field, run, _) = fetch_map_field(http, model, MapProduct::Reflectivity, fh.into(), None).await?;
    Ok(HrrrForecast { field, run, fcst_hour: fh })
}

/// Liquid equivalent of all precipitation in the hour ending at `fh`.
/// GRIB2 APCP in kg/m² is numerically equal to mm of water. F000 has no interval.
pub async fn fetch_precipitation(
    http: &reqwest::Client,
    model: Model,
    fh: u8,
) -> anyhow::Result<(HrrrForecast, u16)> {
    let (field, run, _) = fetch_map_field(http, model, MapProduct::Precipitation, fh.into(), None).await?;
    Ok((HrrrForecast { field, run, fcst_hour: fh }, u16::from(fh - 1)))
}

/// The same REFC grid as `fetch_forecast`, pinned to a loop's model run.
/// Never substitute an adjacent cycle for a missing frame.
pub async fn fetch_forecast_at_run(
    http: &reqwest::Client, run: DateTime<Utc>, hour: u8,
) -> anyhow::Result<HrrrForecast> {
    reflectivity_at_run(http, run, hour, -30.).await
}

/// Fetch any single HRRR surface field for `fcst_hour` by variable + level idx strings, regridding
/// with `min_valid` as the drop threshold (REFC uses −30 dBZ; CAPE 0; SRH −∞ so negatives survive).
/// Walks back up to 6 cycles until a run has this forecast hour posted.
pub async fn fetch_field(
    http: &reqwest::Client,
    model: Model,
    var: &str,
    level: &str,
    fcst_hour: u8,
    min_valid: f64,
) -> anyhow::Result<HrrrForecast> {
    model.validate_forecast_hour(fcst_hour.into())?;
    let fh = fcst_hour;
    let now = Utc::now();
    let mut last_err = None;
    for run in field_cycles(model, now, fh) {
        match fetch_run_field(http, model, run, fh, var, level, min_valid).await {
            Ok(field) => {
                return Ok(HrrrForecast {
                    field,
                    run,
                    fcst_hour: fh,
                })
            }
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("no HRRR run found")))
}

/// One native-value station sample from a single HRRR cycle.
#[derive(Debug, Clone)]
pub struct PointTemperature {
    pub stamp: DataStamp,
    pub kelvin: f32,
}

/// Current HRRR f00 analysis plus 3 h and 6 h forecasts from that same run.
/// Unavailable forecast hours are omitted rather than silently substituted from another cycle.
pub async fn fetch_point_temperature_trace(
    http: &reqwest::Client,
    lon: f64,
    lat: f64,
) -> anyhow::Result<Vec<PointTemperature>> {
    let first = fetch_field(http, Model::Hrrr, "TMP", "2 m above ground", 0, f64::NEG_INFINITY).await?;
    let run = first.run;
    let sample = |forecast: HrrrForecast| {
        let frame = forecast.into_frame(&TEMP_2M_DESCRIPTOR, Model::Hrrr);
        Some(PointTemperature { kelvin: frame.sample(lon, lat).value?, stamp: frame.stamp })
    };
    let mut points: Vec<_> = sample(first).into_iter().collect();
    let later = futures_util::future::join_all([3, 6].map(|hour| {
        fetch_run_field(http, Model::Hrrr, run, hour, "TMP", "2 m above ground", f64::NEG_INFINITY)
    })).await;
    for (hour, field) in [3, 6].into_iter().zip(later) {
        if let Ok(field) = field {
            points.extend(sample(HrrrForecast { field, run, fcst_hour: hour }));
        }
    }
    anyhow::ensure!(!points.is_empty(), "no HRRR temperature data at station");
    Ok(points)
}

/// Up to six eligible cycles, newest first. Extended HRRR, RRFS and RAP leads
/// publish every six hours. Look back twelve hours so a complete prior cycle
/// is still a candidate while the newest extended run is being posted.
fn field_cycles(model: Model, now: DateTime<Utc>, fh: u8) -> impl Iterator<Item = DateTime<Utc>> {
    let step = model.cycle_hours();
    // One step back before the first candidate: a cycle is not on the wire the moment it is named.
    let base = now - chrono::Duration::hours(step as i64);
    let floored = base
        .with_hour(base.hour() / step * step)
        .unwrap_or(base)
        .with_minute(0)
        .unwrap()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    (0..12)
        .map(move |i| floored - chrono::Duration::hours((i * step) as i64))
        .filter(move |run| model.supports_forecast_hour(run.hour(), fh.into()))
        .take(6)
}

/// How many HRRR field fetches run at once. NOMADS is a shared public service; six is brisk
/// without being rude, and past that the regrid work dominates anyway.
const HRRR_CONCURRENCY: usize = 6;

/// Fetch several surface fields from ONE model cycle: walks back up to 6 runs and only returns
/// when every `(var, level, min_valid)` spec resolves against the same run. Composite parameters
/// (STP/SCP/EHI) must not mix ingredients from different cycles, and per-field [`fetch_field`]
/// calls can land on different ones when a newer run is mid-upload.
pub async fn fetch_fields_one_run(
    http: &reqwest::Client,
    model: Model,
    fcst_hour: u8,
    specs: &[(&str, &str, f64)],
) -> anyhow::Result<(DateTime<Utc>, Vec<MrmsField>)> {
    fetch_fields_one_run_capped(http, model, fcst_hour, specs, None).await
}

/// [`fetch_fields_one_run`] with an optional grid cap: each field is subsampled to at most
/// `max_dim` cells on its longest side *as it arrives*, so a deep stack of levels never has to be
/// resident at full resolution. A hundred-odd full HRRR grids is most of a gigabyte; the same
/// stack at 500 cells wide is tens of megabytes, and the parameters that need a deep stack are
/// smooth enough to be worth far less resolution than they cost.
pub async fn fetch_fields_one_run_capped(
    http: &reqwest::Client,
    model: Model,
    fcst_hour: u8,
    specs: &[(&str, &str, f64)],
    max_dim: Option<usize>,
) -> anyhow::Result<(DateTime<Utc>, Vec<MrmsField>)> {
    model.validate_forecast_hour(fcst_hour.into())?;
    let fh = fcst_hour;
    // Owned up front: the concurrent stream below must not borrow `specs` across an await, or
    // the whole future stops being `Send` and the app can't spawn it.
    let owned_specs: Vec<(String, String, f64)> = specs
        .iter()
        .map(|(v, l, m)| (v.to_string(), l.to_string(), *m))
        .collect();
    let now = Utc::now();
    let mut last_err = None;
    for run in field_cycles(model, now, fh) {
        let results: Vec<_> = futures_util::stream::iter(owned_specs.clone().into_iter().map(
            |(var, level, mv): (String, String, f64)| {
                let http = http.clone();
                async move {
                    let f = fetch_run_field(&http, model, run, fh, &var, &level, mv).await?;
                    Ok(match max_dim {
                        Some(cap) => f.subsampled(cap),
                        None => f,
                    })
                }
            },
        ))
        .buffered(HRRR_CONCURRENCY)
        .collect()
        .await;
        let mut fields = Vec::with_capacity(specs.len());
        let mut failed = None;
        for r in results {
            match r {
                Ok(f) => fields.push(f),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        match failed {
            None => return Ok((run, fields)),
            Some(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("no HRRR run found")))
}

/// Which wind the particle layer flies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum WindLevel {
    /// 10 m above ground — the wind you stand in, and what surface obs report.
    #[default]
    Surface,
    /// 500 mb — mid-level flow, roughly what steers storms. A quarter the bytes of 10 m.
    Steering,
}

impl WindLevel {
    /// The `.idx` level string. Both live in `wrfsfc`, so neither needs the much larger `wrfprs`
    /// file that [`crate::sounding`] pulls for a full profile.
    fn idx_level(self) -> &'static str {
        match self {
            WindLevel::Surface => "10 m above ground",
            WindLevel::Steering => "500 mb",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WindLevel::Surface => "10 m",
            WindLevel::Steering => "500 mb",
        }
    }
}

/// Fetch the `u`/`v` wind components for `level` as a matched pair from one model cycle.
///
/// This layer uses HRRR's surface/steering products; the environment model selector is separate.
///
/// `min_valid` is `-∞` for both: wind components are signed, and the regrid's threshold is a drop
/// test, so anything higher would silently delete every westward or southward vector.
pub async fn fetch_wind(
    http: &reqwest::Client,
    level: WindLevel,
    fcst_hour: u8,
) -> anyhow::Result<(DateTime<Utc>, MrmsField, MrmsField)> {
    let lvl = level.idx_level();
    let (run, mut fields) = fetch_fields_one_run(
        http,
        Model::Hrrr,
        fcst_hour,
        &[
            ("UGRD", lvl, f64::NEG_INFINITY),
            ("VGRD", lvl, f64::NEG_INFINITY),
        ],
    )
    .await?;
    anyhow::ensure!(fields.len() == 2, "expected u and v, got {}", fields.len());
    // `.buffered` preserves input order, but a wind field is unreadable if u and v ever swap, so
    // pop them back-to-front explicitly rather than trusting that at a distance.
    let v = fields.pop().unwrap();
    let u = fields.pop().unwrap();
    anyhow::ensure!(
        u.nx == v.nx && u.ny == v.ny,
        "u/v grid mismatch: {}x{} vs {}x{}",
        u.nx,
        u.ny,
        v.nx,
        v.ny
    );
    Ok((run, u, v))
}

/// Fetch one field across forecast hours `1..=through_hour` from a SINGLE model cycle and fold
/// them into one grid by elementwise max — the "swath" a max-per-hour field is meant to be read as.
///
/// HRRR's max fields (MXUPHL and friends) each cover one hour's window, so a single hour answers
/// "where was rotation strongest between F+2 and F+3" — useful, but the map chasers actually want
/// is the union: everywhere a rotating storm is forecast to pass between now and then. Hours come
/// from one run for the same reason [`fetch_fields_one_run`] exists.
pub async fn fetch_field_swath(
    http: &reqwest::Client,
    var: &str,
    level: &str,
    through_hour: u8,
    min_valid: f64,
) -> anyhow::Result<HrrrForecast> {
    let through = through_hour.clamp(1, 18);
    let now = Utc::now();
    let mut last_err = None;
    for back in 1..=6 {
        let run = (now - chrono::Duration::hours(back))
            .with_minute(0)
            .unwrap()
            .with_second(0)
            .unwrap()
            .with_nanosecond(0)
            .unwrap();
        // Up to 18 forecast hours, each its own ranged GRIB fetch. Sequentially that is 18
        // round trips stacked end to end; six at a time cuts the wall clock to roughly a third.
        // The fold is still ordered, and still all-or-nothing.
        // Each future owns its inputs (a `reqwest::Client` clone is a refcount bump): borrowed
        // ones make the combined future non-`Send`, which the app's tokio spawn requires.
        let results: Vec<_> =
            futures_util::stream::iter((1..=through).map(|fh| {
                let (http, var, level) = (http.clone(), var.to_string(), level.to_string());
                async move {
                    fetch_run_field(&http, Model::Hrrr, run, fh, &var, &level, min_valid).await
                }
            }))
            .buffered(HRRR_CONCURRENCY)
            .collect()
            .await;
        let mut acc: Option<MrmsField> = None;
        let mut failed = None;
        for r in results {
            match r {
                Ok(f) => match acc.as_mut() {
                    None => acc = Some(f),
                    Some(a) => merge_max(a, &f),
                },
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        match (failed, acc) {
            (None, Some(field)) => {
                return Ok(HrrrForecast {
                    field,
                    run,
                    fcst_hour: through,
                })
            }
            (e, _) => last_err = e.or(last_err),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("no HRRR run found")))
}

/// Fold `src` into `dst` by keeping the larger value per cell. Both come from the same run and
/// the same regrid parameters, so the grids are aligned; mismatched shapes are left alone rather
/// than producing a scrambled field.
fn merge_max(dst: &mut MrmsField, src: &MrmsField) {
    if dst.nx != src.nx || dst.ny != src.ny || dst.values.len() != src.values.len() {
        return;
    }
    for (d, s) in dst.values.iter_mut().zip(&src.values) {
        if s.is_nan() {
            continue;
        }
        if d.is_nan() || s > d {
            *d = *s;
        }
    }
}

async fn fetch_run_field(
    http: &reqwest::Client,
    model: Model,
    run: DateTime<Utc>,
    fh: u8,
    var: &str,
    level: &str,
    min_valid: f64,
) -> anyhow::Result<MrmsField> {
    let (bytes, submessage) = fetch_message(http, model, run, fh, var, level).await?;
    if (var == "TMP" && level == "2 m above ground")
        || (matches!(model, Model::Hrrr | Model::Rrfs) && matches!(var, "APCP" | "REFC"))
    {
        // A stale index or cached range can still yield an otherwise valid GRIB.
        // Check the identity before accepting a field under the requested run.
        crate::task::guarded(|| {
            let raw = grib_submessage(&bytes, submessage)?;
            let msg = gribberish::message::read_message(&raw, 0)
                .ok_or_else(|| anyhow::anyhow!("missing model GRIB"))?;
            let meta = gribberish::message_metadata::MessageMetadata::try_from(&msg)
                .map_err(|e| anyhow::anyhow!("model metadata: {e:?}"))?;
            let valid = run + chrono::Duration::hours(fh.into());
            let expected = match var {
                "APCP" => is_hourly_precipitation(&meta) && meta.forecast_end_date == Some(valid),
                "REFC" => is_composite(&meta, model) && meta.forecast_date == valid,
                _ => is_temperature_2m(&meta) && meta.forecast_date == valid,
            };
            anyhow::ensure!(
                expected && meta.reference_date == run,
                "unexpected {var} field, level or time"
            );
            Ok::<_, anyhow::Error>(())
        })
        .map_err(|_| anyhow::anyhow!("model metadata decode panicked"))??;
    }
    decode_model_async(bytes, model.res_deg(), min_valid, submessage).await
}

async fn fetch_message(
    http: &reqwest::Client,
    model: Model,
    run: DateTime<Utc>,
    fh: u8,
    var: &str,
    level: &str,
) -> anyhow::Result<(Vec<u8>, usize)> {
    let date = format!("{:04}{:02}{:02}", run.year(), run.month(), run.day());
    let base = model.url(&date, run.hour(), fh);

    // The .idx sidecar lists each message's start byte; find the one for this var+level.
    let idx = http
        .get(crate::net::fetch_url(&format!("{base}.idx")))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    // HRRR lists run totals first. RRFS lists hourly precipitation first.
    let request = if var == "APCP" && matches!(model, Model::Hrrr | Model::Rrfs) {
        let begin = fh
            .checked_sub(1)
            .ok_or_else(|| anyhow::anyhow!("no F000 precipitation"))?;
        let period = format!("{begin}-{fh} hour acc fcst");
        field_request_at(&idx, var, level, Some(&period))
    } else {
        field_request(&idx, var, level)
    };
    let (start, end, submessage) =
        request.ok_or_else(|| anyhow::anyhow!("no {var}:{level} in idx"))?;

    let bytes = crate::object_cache::fetch_range(http, &base, start, end).await?;

    Ok((bytes.bytes, submessage))
}

/// Find the `[start, end)` byte range of the message matching `var` (field 3) and `level`
/// (field 4) in a GRIB2 `.idx`. `end` is `None` when it's the last message (read to EOF).
pub(crate) fn field_byte_range(idx: &str, var: &str, level: &str) -> Option<(u64, Option<u64>)> {
    field_request(idx, var, level).map(|(start, end, _)| (start, end))
}

fn field_request(idx: &str, var: &str, level: &str) -> Option<(u64, Option<u64>, usize)> {
    field_request_at(idx, var, level, None)
}

fn field_request_at(
    idx: &str,
    var: &str,
    level: &str,
    period: Option<&str>,
) -> Option<(u64, Option<u64>, usize)> {
    let lines: Vec<&str> = idx.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() < 5 {
            continue;
        }
        if f[3] == var && f[4] == level && period.is_none_or(|p| f.get(5) == Some(&p)) {
            let start: u64 = f[1].parse().ok()?;
            let submessage = match f[0].split_once('.') {
                Some((_, index)) => index.parse::<usize>().ok()?.checked_sub(1)?,
                None => 0,
            };
            // The end is the next *distinct* offset. RAP's idx lists a message that packs several
            // fields (VUCSH/VVCSH) as sibling lines sharing one offset; taking the very next line
            // would build the empty byte range `start..start` and fetch nothing.
            let end = lines[i + 1..]
                .iter()
                .filter_map(|n| n.split(':').nth(1))
                .filter_map(|s| s.parse::<u64>().ok())
                .find(|&o| o > start);
            return Some((start, end, submessage));
        }
    }
    None
}

/// Build a standalone GRIB2 message for an indexed sibling, retaining shared grid and bitmap sections.
fn grib_submessage(raw: &[u8], wanted: usize) -> anyhow::Result<std::borrow::Cow<'_, [u8]>> {
    anyhow::ensure!(raw.len() >= 20 && &raw[..4] == b"GRIB" && raw[7] == 2, "invalid GRIB2 header");
    let length = usize::try_from(u64::from_be_bytes(raw[8..16].try_into()?))?;
    anyhow::ensure!(length >= 20 && length <= raw.len() && &raw[length - 4..length] == b"7777", "truncated GRIB2 message");
    if wanted == 0 { return Ok(std::borrow::Cow::Borrowed(&raw[..length])); }
    let mut sections: [Option<&[u8]>; 7] = [None; 7];
    let mut bitmap = None;
    let mut offset = 16;
    let mut index = 0;
    while offset < length - 4 {
        let rest = &raw[offset..length - 4];
        anyhow::ensure!(rest.len() >= 5, "truncated GRIB2 section header");
        let size = u32::from_be_bytes(rest[..4].try_into()?) as usize;
        anyhow::ensure!(size >= 5 && size <= rest.len(), "invalid GRIB2 section length");
        let section = &rest[..size];
        let number = usize::from(section[4]);
        anyhow::ensure!((1..=7).contains(&number), "invalid GRIB2 section number");
        if number == 6 {
            anyhow::ensure!(size >= 6, "truncated GRIB2 bitmap");
            sections[6] = Some(match section[5] {
                0 => { bitmap = Some(section); section }
                254 => bitmap.ok_or_else(|| anyhow::anyhow!("GRIB2 bitmap reference has no predecessor"))?,
                255 => section,
                _ => anyhow::bail!("predefined GRIB2 bitmaps are unsupported"),
            });
        } else if number < 7 {
            sections[number] = Some(section);
        } else {
            if index == wanted {
                anyhow::ensure!([1, 3, 4, 5, 6].iter().all(|&n| sections[n].is_some()), "incomplete GRIB2 submessage");
                let mut selected = raw[..16].to_vec();
                for section in sections.into_iter().flatten() { selected.extend_from_slice(section); }
                selected.extend_from_slice(section);
                selected.extend_from_slice(b"7777");
                let size = (selected.len() as u64).to_be_bytes();
                selected[8..16].copy_from_slice(&size);
                return Ok(std::borrow::Cow::Owned(selected));
            }
            index += 1;
            // Product, packing and bitmap sections belong to this sibling, unlike the shared grid.
            sections[4..].fill(None);
        }
        offset += size;
    }
    anyhow::bail!("GRIB2 submessage {} is absent", wanted + 1)
}

pub(crate) async fn decode_model_async(
    bytes: Vec<u8>, resolution: f64, min_valid: f64, submessage: usize,
) -> anyhow::Result<MrmsField> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Each grid holds full decode/projection scratch; six parallel downloads need fewer CPU slots.
        static DECODES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(
            if cfg!(target_os = "android") { 1 } else { 2 },
        );
        crate::task::blocking_limited(&DECODES, move || decode_model(&bytes, resolution, min_valid, submessage)).await?
    }
    #[cfg(target_arch = "wasm32")]
    {
        let payload = postcard::to_allocvec(&(&bytes, resolution, min_valid, submessage))?;
        match crate::wasm_worker::decode_model(payload).await {
            Ok(wire) => postcard::from_bytes(&wire).map_err(Into::into),
            Err(crate::wasm_worker::Error::Unavailable) => decode_model(&bytes, resolution, min_valid, submessage),
            Err(error) => anyhow::bail!("{error}"),
        }
    }
}

fn decode_model(raw: &[u8], resolution: f64, min_valid: f64, submessage: usize) -> anyhow::Result<MrmsField> {
    crate::task::guarded(|| {
        let selected = grib_submessage(raw, submessage)?;
        decode_regrid_at_resolution(&selected, resolution, min_valid)
    }).unwrap_or_else(|_| anyhow::bail!("model GRIB decode panicked"))
}

#[cfg(any(target_arch = "wasm32", test))]
#[doc(hidden)]
pub fn decode_worker(payload: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    if let Some(global) = payload.strip_prefix(b"HE-GLOBAL\0") {
        return crate::global::decode_worker(global);
    }
    let (bytes, resolution, min_valid, submessage): (&[u8], f64, f64, usize) =
        postcard::from_bytes(&payload)?;
    postcard::to_allocvec(&decode_model(bytes, resolution, min_valid, submessage)?)
        .map_err(Into::into)
}

/// Decode a single-message HRRR GRIB2 (Lambert grid) and scatter-regrid onto a regular lat/lon
/// grid, keeping the max dBZ per target cell (reflectivity composites well under max).
pub(crate) async fn decode_regrid(
    raw: Vec<u8>,
    model: Model,
    min_valid: f64,
) -> anyhow::Result<MrmsField> {
    decode_model_async(raw, model.res_deg(), min_valid, 0).await
}

pub(crate) fn decode_regrid_at_resolution(
    raw: &[u8],
    resolution_deg: f64,
    min_valid: f64,
) -> anyhow::Result<MrmsField> {
    use gribberish::data_message::DataMessage;
    use gribberish::message::read_message;
    let msg = read_message(raw, 0).ok_or_else(|| anyhow::anyhow!("no GRIB2 message"))?;
    let dm = DataMessage::try_from(&msg).map_err(|e| anyhow::anyhow!("hrrr decode: {e:?}"))?;
    let time = dm.metadata.forecast_date;
    if (is_temperature_2m(&dm.metadata) || is_hourly_precipitation(&dm.metadata))
        && dm.metadata.projector.proj_name() == "lcc"
    {
        return regrid_continuous(&dm, resolution_deg, min_valid);
    }
    let (lats, lons) = dm.metadata.latlng();
    let data = dm.data;
    anyhow::ensure!(
        lats.len() == data.len() && lons.len() == data.len(),
        "hrrr latlng/data length mismatch"
    );

    regrid(&lats, &lons, &data, time, resolution_deg, min_valid)
}

fn is_temperature_2m(meta: &gribberish::message_metadata::MessageMetadata) -> bool {
    use gribberish::templates::product::tables::FixedSurfaceType;
    (
        meta.discipline_value,
        meta.category_value,
        meta.parameter_value,
    ) == (0, 0, 0)
        && meta.first_fixed_surface_type == FixedSurfaceType::SpecifiedHeightLevelAboveGround
        && meta.first_fixed_surface_value == Some(2.0)
}

fn is_composite(meta: &gribberish::message_metadata::MessageMetadata, model: Model) -> bool {
    use gribberish::templates::product::tables::FixedSurfaceType::{
        EntireAtmosphere, EntireAtmosphereAsSingleLayer,
    };
    // Both .idx files label the field REFC but the GRIB2 codes differ.
    meta.discipline_value == 0
        && meta.category_value == 16
        && matches!(
            (model, meta.parameter_value, &meta.first_fixed_surface_type),
            (Model::Hrrr, 196, EntireAtmosphere) | (Model::Rrfs, 5, EntireAtmosphereAsSingleLayer)
        )
        && meta.statistical_process.is_none()
        && meta.forecast_end_date.is_none()
        && meta.probability_type.is_none()
        && meta.percentile_value.is_none()
}

fn is_hourly_precipitation(meta: &gribberish::message_metadata::MessageMetadata) -> bool {
    use gribberish::templates::product::tables::{FixedSurfaceType, TypeOfStatisticalProcessing};
    meta.discipline_value == 0
        && meta.category_value == 1
        && meta.parameter_value == 8
        && meta.first_fixed_surface_type == FixedSurfaceType::GroundOrWater
        && meta.probability_type.is_none()
        && meta.percentile_value.is_none()
        && meta.statistical_process == Some(TypeOfStatisticalProcessing::Accumulation)
        && meta.forecast_end_date == Some(meta.forecast_date + chrono::Duration::hours(1))
}

/// Project each display cell's centre onto the native Lambert grid to avoid
/// holes and the warm or wet bias of a maximum composite.
/// Only perimeter coordinates are needed to get the bounds of the CONUS grid.
fn regrid_continuous(
    dm: &gribberish::data_message::DataMessage,
    res_deg: f64,
    min_valid: f64,
) -> anyhow::Result<MrmsField> {
    let (xs, ys) = dm.metadata.xy();
    let (w, h) = (xs.len(), ys.len());
    anyhow::ensure!(
        w >= 2 && h >= 2 && w.checked_mul(h) == Some(dm.data.len()),
        "invalid native model grid"
    );
    let p = &dm.metadata.projector;
    let (mut west, mut east, mut south, mut north) = (180f64, -180f64, 90f64, -90f64);
    for (x, y) in xs
        .iter()
        .flat_map(|&x| [(x, ys[0]), (x, ys[h - 1])])
        .chain(ys.iter().flat_map(|&y| [(xs[0], y), (xs[w - 1], y)]))
    {
        let (lat, lon) = p.project_latlng(y, x);
        (west, east) = (west.min(lon), east.max(lon));
        (south, north) = (south.min(lat), north.max(lat));
    }
    let nx = ((east - west) / res_deg).ceil() as usize;
    let ny = ((north - south) / res_deg).ceil() as usize;
    anyhow::ensure!(
        nx > 0 && ny > 0 && nx <= 8192 && ny <= 8192,
        "invalid model map bounds"
    );
    let dlon = (east - west) / nx as f64;
    let dlat = (north - south) / ny as f64;
    let mut values = vec![f32::NAN; nx * ny];
    for (j, row) in values.chunks_exact_mut(nx).enumerate() {
        let lat = north - (j as f64 + 0.5) * dlat;
        for (i, value) in row.iter_mut().enumerate() {
            let lon = west + (i as f64 + 0.5) * dlon;
            // gribberish forward projection returns (northing, easting).
            let (y, x) = p.project_xy(lon, lat);
            let x = (x - xs[0]) / (xs[1] - xs[0]);
            let y = (y - ys[0]) / (ys[1] - ys[0]);
            if !(0.0..(w - 1) as f64).contains(&x) || !(0.0..(h - 1) as f64).contains(&y) {
                continue;
            }
            let k = y as usize * w + x as usize;
            let data = &dm.data;
            let corners = [data[k], data[k + 1], data[k + w], data[k + w + 1]];
            if corners.iter().all(|v| v.is_finite() && *v >= min_valid) {
                let [a, b, c, d] = corners;
                let top = a + x.fract() * (b - a);
                let bottom = c + x.fract() * (d - c);
                *value = (top + y.fract() * (bottom - top)) as f32;
            }
        }
    }
    Ok(MrmsField {
        values,
        nx,
        ny,
        lon_west: west,
        lon_east: east,
        lat_north: north,
        lat_south: south,
        time: dm
            .metadata
            .forecast_end_date
            .unwrap_or(dm.metadata.forecast_date),
    })
}

/// Scatter native (lat, lon, value) triples onto a regular lat/lon grid (max per cell).
/// Pure + fixture-testable. Non-finite or below-`min_valid` samples are ignored.
/// `// ponytail: max-per-cell — for SRH this keeps the strongest (most positive) value per cell;`
/// `// negative (anticyclonic) SRH is retained only where no positive sample shares the cell.`
pub(crate) fn regrid(
    lats: &[f64],
    lons: &[f64],
    data: &[f64],
    time: DateTime<Utc>,
    res_deg: f64,
    min_valid: f64,
) -> anyhow::Result<MrmsField> {
    // Extent pass. min/max are associative, so the parallel reduce lands on the same bits as the
    // serial fold. The 1799x1059 native HRRR grid is ~1.9 M points.
    // Global grids are published on 0..360 longitudes. Wrapping here rather than at each caller
    // means one quad never straddles the antimeridian, which the map shader has no way to draw.
    let wrap = |lon: f64| if lon > 180.0 { lon - 360.0 } else { lon };
    let init = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let step = |acc: (f64, f64, f64, f64), k: usize| {
        if !lats[k].is_finite() || !lons[k].is_finite() {
            return acc;
        }
        (
            acc.0.min(wrap(lons[k])),
            acc.1.max(wrap(lons[k])),
            acc.2.min(lats[k]),
            acc.3.max(lats[k]),
        )
    };
    let join = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| {
        (a.0.min(b.0), a.1.max(b.1), a.2.min(b.2), a.3.max(b.3))
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (lonmin, lonmax, latmin, latmax) = {
        use rayon::prelude::*;
        (0..data.len())
            .into_par_iter()
            .fold(|| init, step)
            .reduce(|| init, join)
    };
    #[cfg(target_arch = "wasm32")]
    let (lonmin, lonmax, latmin, latmax) = {
        let _ = join;
        (0..data.len()).fold(init, step)
    };
    anyhow::ensure!(
        lonmax > lonmin && latmax > latmin,
        "hrrr grid has no finite extent"
    );

    let nx = (((lonmax - lonmin) / res_deg).ceil() as usize).max(1);
    let ny = (((latmax - latmin) / res_deg).ceil() as usize).max(1);
    let mut values = vec![f32::NAN; nx * ny];
    // Two phases: the per-sample cell index (the divisions, the expensive part) computes in
    // parallel, then a serial max-scatter. The scatter can't be split by output row without
    // rescanning the whole input per band, and max-per-cell is order-independent, so this is
    // bit-for-bit the serial result either way.
    let cell_of = |k: usize| -> Option<(usize, f32)> {
        let v = data[k];
        if !v.is_finite() || v < min_valid || !lats[k].is_finite() || !lons[k].is_finite() {
            return None;
        }
        let gx = (((wrap(lons[k]) - lonmin) / res_deg) as usize).min(nx - 1);
        // Row 0 is the northernmost latitude (matches MrmsField convention).
        let gy = (((latmax - lats[k]) / res_deg) as usize).min(ny - 1);
        Some((gy * nx + gx, v as f32))
    };
    #[cfg(not(target_arch = "wasm32"))]
    let cells: Vec<(usize, f32)> = {
        use rayon::prelude::*;
        (0..data.len())
            .into_par_iter()
            .filter_map(cell_of)
            .collect()
    };
    #[cfg(target_arch = "wasm32")]
    let cells = (0..data.len()).filter_map(cell_of);
    for (idx, v) in cells {
        let cell = &mut values[idx];
        *cell = if cell.is_nan() { v } else { cell.max(v) };
    }

    Ok(MrmsField {
        values,
        nx,
        ny,
        lon_west: lonmin,
        lon_east: lonmax,
        lat_north: latmax,
        lat_south: latmin,
        time,
    })
}

/// Observe one exact run and lead. Briefings retain the identity even when a later run arrives.
pub async fn exact_reflectivity(
    http: &reqwest::Client, run: DateTime<Utc>, hour: u8,
) -> anyhow::Result<(HrrrForecast, String)> {
    let forecast = reflectivity_at_run(http, run, hour, -35.).await?;
    let object = Model::Hrrr.url(&run.format("%Y%m%d").to_string(), run.hour(), hour);
    Ok((forecast, object))
}

async fn reflectivity_at_run(
    http: &reqwest::Client, run: DateTime<Utc>, hour: u8, min_valid: f64,
) -> anyhow::Result<HrrrForecast> {
    anyhow::ensure!(run.minute() == 0 && run.second() == 0 && run.nanosecond() == 0
        && Model::Hrrr.supports_forecast_hour(run.hour(), hour.into()), "Invalid HRRR run or lead");
    let field = fetch_run_field(http, Model::Hrrr, run, hour, "REFC", "entire atmosphere", min_valid).await?;
    Ok(HrrrForecast { field, run, fcst_hour: hour })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAP_SHEAR: &[u8] = include_bytes!("../tests/data/rap-shear-pair.grib2");

    #[test]
    fn rap_shear_siblings_decode_the_requested_component() {
        let index = "242.1:12686079:d=2026110400:VUCSH:0-6000 m above ground:anl:\n\
                     242.2:12686079:d=2026110400:VVCSH:0-6000 m above ground:anl:\n\
                     243:12834497:d=2026110400:PRES:tropopause:anl:\n";
        assert_eq!(field_request(index, "VVCSH", "0-6000 m above ground"),
            Some((12686079, Some(12834497), 1)));
        let first = grib_submessage(RAP_SHEAR, 0).unwrap();
        let second = grib_submessage(RAP_SHEAR, 1).unwrap();
        let u = gribberish::message::read_message(&first, 0).unwrap();
        let v = gribberish::message::read_message(&second, 0).unwrap();
        assert_eq!(u.variable_abbrev().unwrap(), "VUCSH");
        assert_eq!(v.variable_abbrev().unwrap(), "VVCSH");
        assert_eq!(u.forecast_date().unwrap(), v.forecast_date().unwrap());
        let u = u.data().unwrap();
        let v = v.data().unwrap();
        assert_eq!(u.len(), v.len());
        assert!(u.iter().zip(&v).any(|(u, v)| (u - v).abs() > 1.0));
        assert!(grib_submessage(RAP_SHEAR, 2).is_err());
    }

    #[test]
    fn temperature_samples_native_lambert_grid_at_display_cell_centres() {
        let msg = gribberish::message::read_message(RAP_SHEAR, 0).unwrap();
        let mut dm = gribberish::data_message::DataMessage::try_from(&msg).unwrap();
        // Use the fixture's real projection and replace shear with a temperature plane.
        let (xs, _) = dm.metadata.xy();
        for (i, value) in dm.data.iter_mut().enumerate() {
            *value = 270.0 + (i % xs.len()) as f64 * 0.05 + (i / xs.len()) as f64 * 0.02;
        }
        let field = regrid_continuous(&dm, 0.15, 0.0).unwrap();
        // Independent PROJ forward projections of Moore, New York and Seattle.
        for (lon, lat, expected) in [
            (-97.46, 35.38, 284.0494),
            (-73.98, 40.76, 292.7788),
            (-122.33, 47.60, 279.1294),
        ] {
            let actual = field.sample_bilinear(lon, lat).unwrap();
            assert!((actual - expected).abs() < 0.001, "{lon},{lat}: {actual}");
        }
        assert!(field.values[0].is_nan(), "outside the native domain");
        assert_eq!(field.time, dm.metadata.forecast_date);
    }

    #[test]
    fn model_worker_roundtrip_preserves_selected_component_and_grid() {
        let expected = decode_model(RAP_SHEAR, 0.5, f64::NEG_INFINITY, 1).unwrap();
        let payload = postcard::to_allocvec(&(RAP_SHEAR, 0.5, f64::NEG_INFINITY, 1usize)).unwrap();
        let actual: MrmsField = postcard::from_bytes(&decode_worker(payload).unwrap()).unwrap();
        assert_eq!((actual.nx, actual.ny, actual.time), (expected.nx, expected.ny, expected.time));
        assert_eq!((actual.lon_west, actual.lon_east, actual.lat_north, actual.lat_south),
            (expected.lon_west, expected.lon_east, expected.lat_north, expected.lat_south));
        assert!(actual.values.iter().zip(&expected.values)
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn submessage_validation_rejects_truncation_and_missing_bitmap() {
        assert!(grib_submessage(b"GRIB", 1).is_err());
        assert!(grib_submessage(&RAP_SHEAR[..RAP_SHEAR.len() - 1], 1).is_err());
        let mut invalid = RAP_SHEAR.to_vec();
        invalid[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(grib_submessage(&invalid, 1).is_err());
        let mut missing = RAP_SHEAR.to_vec();
        // This real message has no explicit bitmap to inherit at its second section 6.
        missing[74272 + 5] = 254;
        assert!(grib_submessage(&missing, 1).is_err());
    }

    #[test]
    fn selected_sibling_materializes_the_previous_explicit_bitmap() {
        fn section(number: u8, bytes: &[u8]) -> Vec<u8> {
            let mut section = ((bytes.len() + 5) as u32).to_be_bytes().to_vec();
            section.push(number);
            section.extend_from_slice(bytes);
            section
        }
        let bitmap = section(6, &[0, 0b1010_0000]);
        let mut raw = b"GRIB\0\0\0\x02\0\0\0\0\0\0\0\0".to_vec();
        for bytes in [section(1, &[]), section(3, &[]), section(4, &[]), section(5, &[]),
            bitmap.clone(), section(7, &[1]), section(4, &[]), section(5, &[]),
            section(6, &[254]), section(7, &[2])] { raw.extend_from_slice(&bytes); }
        raw.extend_from_slice(b"7777");
        let len = (raw.len() as u64).to_be_bytes();
        raw[8..16].copy_from_slice(&len);
        let selected = grib_submessage(&raw, 1).unwrap();
        assert!(selected.windows(bitmap.len()).any(|bytes| bytes == bitmap));
        assert_eq!(&selected[selected.len() - 10..selected.len() - 4], section(7, &[2]));
    }

    #[test]
    fn idx_range_finds_field() {
        let idx = "1:0:d=2026:REFC:entire atmosphere:1 hour fcst:\n\
                   2:396353:d=2026:RETOP:cloud top:1 hour fcst:\n\
                   3:500000:d=2026:ASNOW:surface:0-6 hour acc fcst:\n";
        assert_eq!(
            field_byte_range(idx, "REFC", "entire atmosphere"),
            Some((0, Some(396353)))
        );
        // Accumulations name a window in the forecast field, not a plain hour.
        assert_eq!(
            field_byte_range(idx, "ASNOW", "surface"),
            Some((500000, None))
        );
        // Last message → open-ended range; var+level disambiguates same-var different levels.
        let idx2 = "1:100:d=2026:CAPE:surface:\n\
                    2:5000:d=2026:CAPE:90-0 mb above ground:\n\
                    3:9000:d=2026:HLCY:3000-0 m above ground:\n";
        assert_eq!(
            field_byte_range(idx2, "CAPE", "surface"),
            Some((100, Some(5000)))
        );
        assert_eq!(
            field_byte_range(idx2, "CAPE", "90-0 mb above ground"),
            Some((5000, Some(9000)))
        );
        assert_eq!(
            field_byte_range(idx2, "HLCY", "3000-0 m above ground"),
            Some((9000, None))
        );
        // RAP packs some pairs into one message, listed as sibling lines at the same offset; the
        // range must run to the next distinct offset, not to the sibling.
        let rap = "241.1:100:d=2026:USTM:0-6000 m above ground:anl:\n\
                   241.2:100:d=2026:VSTM:0-6000 m above ground:anl:\n\
                   242.1:200:d=2026:VUCSH:0-6000 m above ground:anl:\n";
        assert_eq!(
            field_byte_range(rap, "USTM", "0-6000 m above ground"),
            Some((100, Some(200)))
        );
    }

    #[test]
    fn rap_and_hrrr_urls() {
        assert!(Model::Hrrr
            .url("20260728", 21, 0)
            .ends_with("hrrr.20260728/conus/hrrr.t21z.wrfsfcf00.grib2"));
        assert!(Model::Rap
            .url("20260728", 21, 0)
            .ends_with("rap.20260728/rap.t21z.awp130pgrbf00.grib2"));
        assert!(
            Model::Rap.res_deg() > Model::Hrrr.res_deg(),
            "13 km vs 3 km"
        );
        assert!(Model::Rrfs
            .url("20260920", 18, 2)
            .ends_with("rrfs.20260920/18/rrfs.t18z.2dfld.3km.f002.conus.grib2"));
    }

    #[test]
    fn operational_models_have_complete_unique_definitions() {
        let models = [
            Model::Hrrr,
            Model::Rap,
            Model::Rrfs,
            Model::Nbm,
        ];
        let mut ids = std::collections::HashSet::new();
        for model in models {
            let definition = model.definition();
            assert!(ids.insert(definition.id));
            assert!(definition.base_url.starts_with("https://"));
            assert!(definition.cycle_hours > 0);
            assert!(definition.max_forecast_hour > 0);
            assert_eq!(definition.index_suffix, ".idx");
            assert!(!definition.grid.is_empty());
            assert!(!definition.domain.is_empty());
        }
        assert!(Model::Hrrr.validate_forecast_hour(48).is_ok());
        assert!(Model::NamNest.validate_forecast_hour(0).is_err());
        assert!(Model::Hrrr.validate_forecast_hour(49).is_err());
        assert!(Model::Nbm.validate_forecast_hour(255).is_ok());
        assert!(Model::Hrrr.supports_forecast_hour(12, 48));
        assert!(!Model::Hrrr.supports_forecast_hour(13, 19));
        assert!(Model::Rap.supports_forecast_hour(9, 51));
        assert!(!Model::Rap.supports_forecast_hour(10, 22));
        assert!(Model::Rrfs.supports_forecast_hour(18, 84));
        assert!(!Model::Rrfs.supports_forecast_hour(19, 19));
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn rap_analysis_cape_decodes() {
        let http = reqwest::Client::new();
        let fc = fetch_field(&http, Model::Rap, "CAPE", "surface", 0, 0.0)
            .await
            .expect("RAP f00 CAPE");
        let finite: Vec<f32> = fc
            .field
            .values
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .collect();
        let max = finite.iter().copied().fold(f32::MIN, f32::max);
        eprintln!(
            "RAP {}x{} run {} — {} finite cells, max {max:.0} J/kg",
            fc.field.nx,
            fc.field.ny,
            fc.run,
            finite.len()
        );
        // A 13 km CONUS grid regridded at 0.14° should cover most of its own box, and surface CAPE
        // anywhere in the country tops out well under 10000 J/kg.
        assert!(finite.len() > fc.field.values.len() / 2, "coverage holes");
        assert!((0.0..10_000.0).contains(&max), "implausible CAPE {max}");

        // Cross-check against the HRRR analysis for the same hour: different models on different
        // grids won't match cell for cell, but their CONUS-wide peak CAPE should be the same order.
        let hrrr = fetch_field(&http, Model::Hrrr, "CAPE", "surface", 0, 0.0)
            .await
            .expect("HRRR f00 CAPE");
        let hmax = hrrr
            .field
            .values
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .fold(f32::MIN, f32::max);
        eprintln!("peak CAPE — RAP {max:.0} vs HRRR {hmax:.0} J/kg");
        let ratio = (max as f64 / hmax.max(1.0) as f64).max(hmax as f64 / max.max(1.0) as f64);
        assert!(ratio < 3.0, "RAP {max} and HRRR {hmax} disagree wildly");
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_hrrr_station_temperature_uses_one_cycle() {
        let points = fetch_point_temperature_trace(&reqwest::Client::new(), -97.3, 32.6)
            .await.expect("HRRR station temperature");
        eprintln!("HRRR station temperature: {} points from run {:?}", points.len(), points[0].stamp.run_time);
        assert!(points.iter().any(|point| point.stamp.class == DataClass::Analysis));
        let run = points[0].stamp.run_time;
        assert!(points.iter().all(|point| point.stamp.run_time == run
            && (240.0..330.0).contains(&point.kelvin)));
        assert!(points.windows(2).all(|pair| pair[0].stamp.valid_time < pair[1].stamp.valid_time));
    }

    #[test]
    fn only_instantaneous_composite_and_hourly_accumulation_qualify() {
        use gribberish::templates::product::tables::{
            FixedSurfaceType, TypeOfStatisticalProcessing,
        };
        let msg = gribberish::message::read_message(RAP_SHEAR, 0).unwrap();
        let mut m = gribberish::message_metadata::MessageMetadata::try_from(&msg).unwrap();
        m.category_value = 16;
        m.parameter_value = 196;
        m.first_fixed_surface_type = FixedSurfaceType::EntireAtmosphere;
        assert!(is_composite(&m, Model::Hrrr));
        assert!(!is_composite(&m, Model::Rrfs));
        m.parameter_value = 5;
        m.first_fixed_surface_type = FixedSurfaceType::EntireAtmosphereAsSingleLayer;
        assert!(is_composite(&m, Model::Rrfs));
        m.statistical_process = Some(TypeOfStatisticalProcessing::Maximum);
        assert!(!is_composite(&m, Model::Rrfs));
        m.category_value = 1;
        m.parameter_value = 8;
        m.first_fixed_surface_type = FixedSurfaceType::GroundOrWater;
        m.forecast_end_date = Some(m.forecast_date + chrono::Duration::hours(1));
        assert!(!is_hourly_precipitation(&m));
        m.statistical_process = Some(TypeOfStatisticalProcessing::Accumulation);
        assert!(is_hourly_precipitation(&m));
        m.forecast_end_date = Some(m.forecast_date + chrono::Duration::hours(3));
        assert!(!is_hourly_precipitation(&m));
    }

    #[test]
    fn hourly_index_rejects_totals_and_other_durations() {
        let idx = "84:10:d=x:APCP:surface:0-3 hour acc fcst:\n\
                   90:20:d=x:APCP:surface:2-3 hour acc fcst:\n\
                   91:30:d=x:APCP:surface:0-3 hour acc fcst:\n";
        assert_eq!(
            field_request_at(idx, "APCP", "surface", Some("2-3 hour acc fcst")),
            Some((20, Some(30), 0))
        );
        assert!(field_request_at(idx, "APCP", "surface", Some("1-2 hour acc fcst")).is_none());
    }

    #[tokio::test]
    async fn pinned_map_field_rejects_short_runs_and_partial_hours() {
        let http = reqwest::Client::new();
        let short = "2026-12-21T13:00:00Z".parse().unwrap();
        let partial = "2026-12-21T12:01:00Z".parse().unwrap();
        for m in [Model::Hrrr, Model::Rrfs] {
            for (p, h, run) in [
                (MapProduct::Reflectivity, 19, short),
                (MapProduct::Temperature, 6, partial),
                (MapProduct::Precipitation, 0, short),
            ] {
                assert!(fetch_map_field(&http, m, p, h, Some(run)).await.is_err());
            }
        }
    }

    #[tokio::test]
    async fn regional_products_reject_unsupported_leads_before_network() {
        let http = reqwest::Client::new();
        for (model, fh) in [(Model::Hrrr, 49), (Model::Rrfs, 85), (Model::Rap, 1)] {
            assert!(fetch_reflectivity(&http, model, fh).await.is_err());
            assert!(fetch_precipitation(&http, model, fh).await.is_err());
        }
        assert!(fetch_precipitation(&http, Model::Rrfs, 0).await.is_err());
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn regional_reflectivity_and_precipitation_live() {
        let http = reqwest::Client::new();
        for (model, fh) in [
            (Model::Rrfs, 3),
            (Model::Hrrr, 3),
            (Model::Rrfs, 0),
            (Model::Hrrr, 0),
            (Model::Hrrr, 1),
            (Model::Rrfs, 1),
            (Model::Hrrr, 48),
            (Model::Rrfs, 84),
        ] {
            let reflectivity = fetch_reflectivity(&http, model, fh).await.unwrap();
            let check = |fc: &HrrrForecast, min: f32, max: f32| {
                assert_eq!(fc.field.time, fc.valid());
                assert_eq!(fc.fcst_hour, fh);
                assert!(model.supports_forecast_hour(fc.run.hour(), fh.into()));
                let peak = fc.field.values.iter().copied().fold(f32::NAN, f32::max);
                eprintln!(
                    "{model:?} F{fh:03} run {} valid {} peak {peak}",
                    fc.run,
                    fc.valid()
                );
                assert!((min..max).contains(&peak));
                assert!(fc.field.values.iter().filter(|n| n.is_finite()).count() > 500_000);
            };
            check(&reflectivity, 0., 110.);
            if fh > 0 {
                let (fc, start) = fetch_precipitation(&http, model, fh).await.unwrap();
                assert_eq!(start, u16::from(fh - 1));
                check(&fc, 0., 500.);
            }
        }
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn regional_temperature_live() {
        let http = reqwest::Client::new();
        for (model, fh) in [
            (Model::Hrrr, 3),
            (Model::Rrfs, 3),
            (Model::Hrrr, 48),
            (Model::Rrfs, 84),
        ] {
            let fc = fetch_field(&http, model, "TMP", "2 m above ground", fh, 0.0)
                .await
                .unwrap_or_else(|e| panic!("{model:?} F{fh:03}: {e:#}"));
            let g = &fc.field;
            let point = g.sample_bilinear(-97.46, 35.38).expect("Moore, OK");
            let finite = g.values.iter().filter(|n| n.is_finite()).count();
            eprintln!(
                "{model:?} F{fh:03} run {} valid {} grid {}x{} {finite} finite Moore {point:.2} K",
                fc.run,
                fc.valid(),
                g.nx,
                g.ny
            );
            assert_eq!(g.time, fc.valid());
            assert_eq!(fc.fcst_hour, fh);
            assert!(model.supports_forecast_hour(fc.run.hour(), fh.into()));
            assert!((200.0..335.0).contains(&point));
            assert!(finite > 500_000);
            if fh == 3 {
                let (raw, index) =
                    fetch_message(&http, model, fc.run, fh, "TMP", "2 m above ground")
                        .await
                        .unwrap();
                let payload =
                    postcard::to_allocvec(&(raw, model.res_deg(), 0.0f64, index)).unwrap();
                let wire = decode_worker(payload).unwrap();
                let worker: MrmsField = postcard::from_bytes(&wire).unwrap();
                assert_eq!((worker.nx, worker.ny, worker.time), (g.nx, g.ny, g.time));
                assert!(worker
                    .values
                    .iter()
                    .zip(&g.values)
                    .all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }
    }

    /// `cargo test -p wxdata rrfs_operational_live -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "network"]
    async fn rrfs_operational_live() {
        let http = reqwest::Client::new();
        let forecast = fetch_field(&http, Model::Rrfs, "CAPE", "surface", 0, 0.0)
            .await
            .expect("RRFS CAPE");
        let finite = forecast
            .field
            .values
            .iter()
            .filter(|value| value.is_finite())
            .count();
        eprintln!(
            "RRFS {}x{} run {} — {finite} finite cells",
            forecast.field.nx, forecast.field.ny, forecast.run
        );
        assert!(finite > 1000);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn hrrr_wind_decodes_as_a_matched_pair() {
        let http = reqwest::Client::new();
        let (run, u, v) = fetch_wind(&http, WindLevel::Surface, 1)
            .await
            .expect("HRRR wind");
        assert_eq!((u.nx, u.ny), (v.nx, v.ny));

        let finite = u
            .values
            .iter()
            .zip(&v.values)
            .filter(|(a, b)| a.is_finite() && b.is_finite());
        let (mut n, mut max_kt) = (0usize, 0.0f32);
        let (mut neg_u, mut neg_v) = (0usize, 0usize);
        for (a, b) in finite {
            n += 1;
            max_kt = max_kt.max((a * a + b * b).sqrt() * 1.943_844);
            neg_u += (*a < 0.0) as usize;
            neg_v += (*b < 0.0) as usize;
        }
        let holes = 1.0 - n as f64 / u.values.len() as f64;
        // The whole-grid figure is dominated by the Lambert domain's corners, which fall outside
        // the model entirely and are supposed to be empty. The middle third is all inside CONUS,
        // so its empty fraction is the one that says whether the regrid leaves real holes.
        let (mut inner, mut inner_empty) = (0usize, 0usize);
        for y in u.ny / 3..u.ny * 2 / 3 {
            for x in u.nx / 3..u.nx * 2 / 3 {
                inner += 1;
                inner_empty += !u.values[y * u.nx + x].is_finite() as usize;
            }
        }
        eprintln!(
            "interior (middle third) — {:.2}% empty of {inner} cells",
            inner_empty as f64 / inner as f64 * 100.0
        );
        eprintln!(
            "HRRR 10 m wind {}x{} run {run} — {n} paired cells, {:.1}% empty, max {max_kt:.0} kt, \
             {:.0}% easterly, {:.0}% southerly",
            u.nx,
            u.ny,
            holes * 100.0,
            neg_u as f64 / n as f64 * 100.0,
            neg_v as f64 / n as f64 * 100.0,
        );

        assert!(
            n > u.values.len() / 2,
            "coverage holes: {:.1}% empty",
            holes * 100.0
        );
        // Both signs must survive `min_valid`: a CONUS-wide field always has wind blowing every way.
        assert!(neg_u > n / 20 && neg_v > n / 20, "one sign got clipped");
        // Surface wind peaks somewhere in the country, but not at jet-stream speeds.
        assert!(
            (10.0..120.0).contains(&max_kt),
            "implausible peak {max_kt} kt"
        );
        // The RAP trap, checked from the outside: identical components mean one field read twice.
        assert!(
            u.values
                .iter()
                .zip(&v.values)
                .any(|(a, b)| (a - b).abs() > 0.5),
            "u and v are the same field — submessage aliasing"
        );

        // `fetch_wind` pops the pair off a `.buffered()` stream assuming input order. A silent
        // swap there would point every vector 90 degrees wrong and still look like weather, so
        // pin it against single-field fetches that cannot be reordered. Same run, same hour.
        let lvl = WindLevel::Surface.idx_level();
        let solo_u = fetch_run_field(&http, Model::Hrrr, run, 1, "UGRD", lvl, f64::NEG_INFINITY)
            .await
            .expect("solo UGRD");
        assert_eq!((solo_u.nx, solo_u.ny), (u.nx, u.ny));
        let diff = solo_u
            .values
            .iter()
            .zip(&u.values)
            .filter(|(a, b)| a.is_finite() && b.is_finite())
            .filter(|(a, b)| (*a - *b).abs() > 0.01)
            .count();
        assert_eq!(
            diff, 0,
            "fetch_wind's `u` is not UGRD — the pair is swapped"
        );
    }

    #[test]
    fn wind_levels_map_to_idx_strings() {
        assert_eq!(WindLevel::Surface.idx_level(), "10 m above ground");
        assert_eq!(WindLevel::Steering.idx_level(), "500 mb");
    }

    #[test]
    fn regrid_scatters_into_regular_grid() {
        // Two points ~0.1° apart land in distinct cells; the higher dBZ wins its cell.
        let lats = vec![40.0, 40.0, 40.001];
        let lons = vec![-100.0, -99.9, -100.0];
        let data = vec![25.0, 50.0, 45.0]; // first and third share a cell → keep max (45)
        let f = regrid(&lats, &lons, &data, Utc::now(), 0.04, -30.0).unwrap();
        assert!(f.nx >= 2 && f.ny >= 1);
        let north_west = f.values[0]; // row 0 = north, col 0 = west
        assert!(
            (north_west - 45.0).abs() < 1e-3,
            "max-per-cell kept: {north_west}"
        );
    }

    #[test]
    fn regrid_min_valid_keeps_negatives_for_srh() {
        // A −50 SRH sample survives with min_valid = −∞ but is dropped at the REFC −30 threshold.
        // Two spread points give the grid a finite extent; the NW cell (row 0, col 0) is the −50.
        let lats = vec![41.0, 40.0];
        let lons = vec![-100.0, -99.0];
        let data = vec![-50.0, 20.0];
        let kept = regrid(&lats, &lons, &data, Utc::now(), 0.04, f64::NEG_INFINITY).unwrap();
        assert!(
            (kept.values[0] - -50.0).abs() < 1e-3,
            "negative SRH kept in NW cell: {}",
            kept.values[0]
        );
        let dropped = regrid(&lats, &lons, &data, Utc::now(), 0.04, -30.0).unwrap();
        assert!(dropped.values[0].is_nan(), "below-threshold dropped");
    }

    #[test]
    fn extended_temperature_keeps_a_fallback_when_new_run_is_incomplete() {
        let now = "2026-08-25T01:15:00Z".parse::<DateTime<Utc>>().unwrap();
        for (model, lead) in [(Model::Hrrr, 48), (Model::Rrfs, 84)] {
            let cycles: Vec<_> = field_cycles(model, now, lead).collect();
            assert_eq!(cycles.len(), 2);
            assert_eq!((cycles[0].day(), cycles[0].hour()), (25, 0));
            assert_eq!((cycles[1].day(), cycles[1].hour()), (24, 18));
            assert_eq!(field_cycles(model, now, 3).count(), 6);
        }
    }

    #[test]
    fn cycle_walks_follow_each_model_s_own_run_schedule() {
        let now = "2026-08-25T14:37:00Z".parse::<DateTime<Utc>>().unwrap();

        let hrrr: Vec<_> = field_cycles(Model::Hrrr, now, 0).collect();
        assert_eq!(hrrr[0].hour(), 13, "one hour back, on the hour");
        assert_eq!(hrrr[1].hour(), 12);
        assert_eq!(hrrr.len(), 6);

        // The nest runs 00/06/12/18: 14:37 minus a cycle is 08:37, which floors to 06z.
        let nam: Vec<_> = field_cycles(Model::NamNest, now, 0).collect();
        assert_eq!(nam[0].hour(), 6);
        assert_eq!(nam[1].hour(), 0);
        assert_eq!(nam[2].hour(), 18, "and back into yesterday");
        assert_eq!(nam[2].day(), 24);
        assert!(nam.iter().all(|c| c.hour() % 6 == 0));
    }

    #[test]
    fn the_new_sources_point_at_their_own_buckets() {
        let nam = Model::NamNest.url("20260825", 12, 6);
        assert!(nam.contains("noaa-nam-pds"));
        assert!(nam.ends_with("nam.t12z.conusnest.hiresf06.tm00.grib2"));
        // NBM forecast hours are three digits, and CONUS is the `co` domain.
        let nbm = Model::Nbm.url("20260825", 12, 6);
        assert!(nbm.contains("noaa-nbm-grib2-pds"));
        assert!(nbm.ends_with("blend.t12z.core.f006.co.grib2"));
    }

    #[test]
    fn future_radar_frame_carries_model_provenance() {
        let run = "2026-08-25T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let frame = HrrrForecast {
            field: MrmsField {
                values: vec![42.0],
                nx: 1,
                ny: 1,
                lon_west: -100.0,
                lon_east: -99.0,
                lat_north: 40.0,
                lat_south: 39.0,
                time: run + chrono::Duration::hours(3),
            },
            run,
            fcst_hour: 3,
        }
        .into_reflectivity_frame();
        assert_eq!(frame.descriptor.id, FieldId("model.hrrr.composite-reflectivity"));
        assert_eq!(frame.stamp.run_time, Some(run));
        assert_eq!(frame.stamp.valid_time, run + chrono::Duration::hours(3));
        assert_eq!(frame.stamp.class, DataClass::Forecast);
        assert!(frame.stamp.source_identity.ends_with("wrfsfcf03.grib2"));
        assert_eq!(frame.sample(-99.5, 39.5).value, Some(42.0));

        let analysis = HrrrForecast {
            field: MrmsField {
                values: vec![1_500.0],
                nx: 1,
                ny: 1,
                lon_west: -100.0,
                lon_east: -99.0,
                lat_north: 40.0,
                lat_south: 39.0,
                time: run,
            },
            run,
            fcst_hour: 0,
        }
        .into_frame(&CAPE_DESCRIPTOR, Model::Rap);
        assert_eq!(analysis.stamp.class, DataClass::Analysis);
        assert!(analysis.stamp.source_identity.contains("noaa-rap-pds"));
        assert_eq!(analysis.descriptor.units, "J/kg");

        let hrrr_analysis = HrrrForecast {
            field: MrmsField {
                values: vec![300.0], nx: 1, ny: 1,
                lon_west: -100.0, lon_east: -99.0,
                lat_north: 40.0, lat_south: 39.0, time: run,
            },
            run, fcst_hour: 0,
        }.into_frame(&TEMP_2M_DESCRIPTOR, Model::Hrrr);
        assert_eq!(hrrr_analysis.stamp.class, DataClass::Analysis);
        assert_eq!(hrrr_analysis.sample(-99.5, 39.5).value, Some(300.0));

        let swath = HrrrForecast {
            field: MrmsField {
                values: vec![75.0],
                nx: 1,
                ny: 1,
                lon_west: -100.0,
                lon_east: -99.0,
                lat_north: 40.0,
                lat_south: 39.0,
                time: run + chrono::Duration::hours(6),
            },
            run,
            fcst_hour: 6,
        }
        .into_swath_frame(&UPDRAFT_HELICITY_DESCRIPTOR, Model::Hrrr);
        assert!(swath.stamp.source_identity.contains("wrfsfcf01.grib2"));
        assert!(swath.stamp.source_identity.ends_with("wrfsfcf06.grib2"));
    }
}
