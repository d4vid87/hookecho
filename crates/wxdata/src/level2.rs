//! Level 2 acquisition and sweep binning.
//!
//! Pipeline: AWS archive listing -> download an Archive II volume -> decode to a
//! [`Scan`] -> bin a chosen moment of one sweep into a dense polar grid the GPU can
//! sample. The binned grid is deliberately simple (fixed azimuth bins, `u8` values)
//! so the render side is a single texture upload.

use nexrad_model::data::{DataMoment, MomentData, MomentValue, Sweep};
use std::path::PathBuf;

/// Re-exported so the app can name decoded volumes without depending on `nexrad-model`.
pub use nexrad_model::data::Scan;

/// Retained encoded gate payload bytes, excluding radial/sweep metadata and allocator overhead.
pub fn scan_gate_bytes(scan: &Scan) -> usize {
    scan.sweeps().iter().flat_map(|sweep| sweep.radials()).map(|radial| {
        [radial.reflectivity(), radial.velocity(), radial.spectrum_width(), radial.differential_reflectivity(), radial.differential_phase(), radial.correlation_coefficient()]
            .into_iter().flatten().map(|moment| moment.raw_values().len()).sum::<usize>()
            + radial.clutter_filter_power().map_or(0, |moment| moment.raw_values().len())
    }).sum()
}

/// Explicit Level 2 source. IEM has recent volumes; S3 also supplies historical archives.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Level2Provider {
    #[default]
    S3,
    Iem,
}

const IEM_BASE: &str = "https://mesonet-nexrad.agron.iastate.edu/level2/raw";

fn valid_iem_site(site: &str) -> bool {
    site.len() == 4 && site.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Normalize only well-formed ONDAS filenames; the suffix keeps caches source-specific.
fn iem_identifier(site: &str, filename: &str) -> Option<Identifier> {
    if !valid_iem_site(site) || !filename.is_ascii() || filename.len() != 24
        || !filename.starts_with(site) || filename.as_bytes()[4] != b'_'
        || filename.as_bytes()[13] != b'_' || !filename.ends_with(".bz2")
        || !filename[5..13].bytes().all(|b| b.is_ascii_digit())
        || !filename[14..20].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    chrono::NaiveDateTime::parse_from_str(&filename[5..20], "%Y%m%d_%H%M%S").ok()?;
    Some(Identifier::new(format!("{site}{}_IEM.bz2", &filename[5..20])))
}

fn iem_volume_url(name: &str) -> anyhow::Result<Option<String>> {
    if !name.contains("_IEM") {
        return Ok(None);
    }
    anyhow::ensure!(name.is_ascii() && name.len() == 27, "invalid IEM volume identifier");
    let site = &name[..4];
    let filename = format!("{site}_{}.bz2", &name[4..19]);
    anyhow::ensure!(
        iem_identifier(site, &filename).is_some_and(|id| id.name() == name),
        "invalid IEM volume identifier"
    );
    Ok(Some(format!("{IEM_BASE}/{site}/{filename}")))
}

fn parse_iem_listing(site: &str, body: &str, date: chrono::NaiveDate) -> Vec<Identifier> {
    let mut ids: Vec<_> = body.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let size = fields.next()?.parse::<u64>().ok()?;
        let filename = fields.next()?;
        if size == 0 || fields.next().is_some() {
            return None;
        }
        let id = iem_identifier(site, filename)?;
        (id.date_time()?.date_naive() == date).then_some(id)
    }).collect();
    ids.sort_by(|a, b| a.name().cmp(b.name()));
    ids.dedup_by(|a, b| a.name() == b.name());
    ids
}

/// Which radar moment to extract from a sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Moment {
    Reflectivity,
    Velocity,
    SpectrumWidth,
    DifferentialReflectivity,
    DifferentialPhase,
    /// Specific differential phase — not transmitted; derived from [`Moment::DifferentialPhase`]
    /// at bin time by [`crate::kdp`].
    SpecificDifferentialPhase,
    CorrelationCoefficient,
}

impl Moment {
    /// All moments, in toolbox/hotkey display order (REF..RHO).
    pub const ALL: [Moment; 7] = [
        Moment::Reflectivity,
        Moment::Velocity,
        Moment::SpectrumWidth,
        Moment::DifferentialReflectivity,
        Moment::DifferentialPhase,
        Moment::SpecificDifferentialPhase,
        Moment::CorrelationCoefficient,
    ];

    /// Short product code shown on toolbox buttons and accepted on the CLI.
    pub fn short_name(&self) -> &'static str {
        match self {
            Moment::Reflectivity => "REF",
            Moment::Velocity => "VEL",
            Moment::SpectrumWidth => "SW",
            Moment::DifferentialReflectivity => "ZDR",
            Moment::DifferentialPhase => "PHI",
            Moment::SpecificDifferentialPhase => "KDP",
            Moment::CorrelationCoefficient => "CC",
        }
    }

    /// Physical units label for the legend and threshold slider.
    pub fn units(&self) -> &'static str {
        match self {
            Moment::Reflectivity => "dBZ",
            Moment::Velocity | Moment::SpectrumWidth => "m/s",
            Moment::DifferentialReflectivity => "dB",
            Moment::DifferentialPhase => "deg",
            Moment::SpecificDifferentialPhase => "deg/km",
            Moment::CorrelationCoefficient => "",
        }
    }

    /// Parse a short code (case-insensitive); `None` if unrecognized.
    pub fn from_code(code: &str) -> Option<Moment> {
        if code.eq_ignore_ascii_case("RHO") {
            return Some(Moment::CorrelationCoefficient); // legacy code, pre-CC rename
        }
        Moment::ALL
            .iter()
            .copied()
            .find(|m| m.short_name().eq_ignore_ascii_case(code))
    }

    /// Position in [`Moment::ALL`] — a stable index for per-moment arrays.
    pub fn index(self) -> usize {
        Moment::ALL.iter().position(|m| *m == self).unwrap()
    }

    pub(crate) fn select<'a>(
        &self,
        radial: &'a nexrad_model::data::Radial,
    ) -> Option<&'a MomentData> {
        match self {
            Moment::Reflectivity => radial.reflectivity(),
            Moment::Velocity => radial.velocity(),
            Moment::SpectrumWidth => radial.spectrum_width(),
            Moment::DifferentialReflectivity => radial.differential_reflectivity(),
            // KDP rides on the phase field: it is what the derivative is taken of, so sweep
            // selection and gate geometry are decided by ΦDP's presence.
            Moment::DifferentialPhase | Moment::SpecificDifferentialPhase => {
                radial.differential_phase()
            }
            Moment::CorrelationCoefficient => radial.correlation_coefficient(),
        }
    }

    /// Physical value range used to normalize gate values into the 2..=255 `u8` band.
    /// 0 = below-threshold (transparent), 1 = range-folded.
    pub fn value_range(&self) -> (f32, f32) {
        match self {
            Moment::Reflectivity => (-32.0, 95.0),            // dBZ
            Moment::Velocity => (-127.0, 127.0),              // m/s (pre-dealias)
            Moment::SpectrumWidth => (0.0, 63.0),             // m/s
            Moment::DifferentialReflectivity => (-7.9, 7.9),  // dB
            Moment::DifferentialPhase => (0.0, 360.0),        // deg
            Moment::SpecificDifferentialPhase => (-2.0, 8.0), // deg/km
            Moment::CorrelationCoefficient => (0.0, 1.05),
        }
    }
}

/// Encode native physical data without first quantizing to the 8-bit display band.
pub fn encode_display16(value: f32, min: f32, max: f32) -> u16 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min { return 0; }
    2 + (((value - min) / (max - min)).clamp(0.0, 1.0) * 65533.0).round() as u16
}

/// A sweep resampled onto a fixed azimuth grid, ready for GPU upload.
///
/// `data` is row-major `[az_bin][gate]`, one `u8` per gate:
/// `0` below threshold, `1` range folded, `2..=255` linearly maps the moment's
/// [`Moment::value_range`].
#[derive(Debug, Clone)]
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub struct BinnedSweep {
    pub moment: Moment,
    pub az_bins: usize,
    pub gate_count: usize,
    #[cfg_attr(target_arch = "wasm32", serde(with = "crate::worker_array"))]
    pub data: Vec<u8>,
    /// Optional display encoding from native physical values: 0 missing, 1 folded.
    pub data16: Option<Vec<u16>>,
    pub first_gate_km: f32,
    pub gate_interval_km: f32,
    pub radar_lat: f32,
    pub radar_lon: f32,
    pub elevation_deg: f32,
    /// Inverse of `value_range`, for the shader/legend to recover physical units.
    pub value_min: f32,
    pub value_max: f32,
}

/// The first UTC day with volumes in the AWS NEXRAD archive.
///
/// Nothing before this exists to be asked for, so it is where a date picker has to stop. The
/// early years are legacy pre-dual-pol Type-1 messages, which decode but carry reflectivity
/// and velocity only.
pub const ARCHIVE_START: chrono::NaiveDate = match chrono::NaiveDate::from_ymd_opt(1991, 6, 5) {
    Some(d) => d,
    None => panic!("1991-06-05 is a real date"),
};

/// What a [`BinnedSweep`] holds at one gate, and where that gate is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateSample {
    /// Physical value in the moment's units; `None` when the gate is below threshold or the
    /// value is range-folded (see [`GateSample::folded`]).
    pub value: Option<f32>,
    /// The gate is range-folded — the radar saw a target it cannot place in range, which is a
    /// different statement from "nothing there".
    pub folded: bool,
    /// Azimuth from the radar, degrees clockwise from north.
    pub azimuth_deg: f32,
    /// Slant range from the radar along the beam, km.
    pub range_km: f32,
    /// Gate index along the radial — what a range-resolution argument is actually about.
    pub gate: usize,
}

/// One unquantized Level II gate sampled directly from the decoded radial.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeGateSample {
    pub value: Option<f32>,
    pub below_threshold: bool,
    pub folded: bool,
    pub azimuth_deg: f32,
    pub slant_range_km: f32,
    pub ground_range_km: f32,
    pub elevation_deg: f32,
    pub beam_height_ft: f64,
    pub gate: usize,
    pub gate_spacing_km: f32,
    pub collected_at: chrono::DateTime<chrono::Utc>,
}

/// Native gates shared by two transmitted moments, ready for a bounded scatterplot.
#[derive(Debug, Clone, PartialEq)]
pub struct MomentPairs {
    pub x: Moment,
    pub y: Moment,
    pub points: Vec<[f32; 2]>,
    pub pearson_r: f32,
    pub slope: f32,
    pub intercept: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeTimeSample {
    pub time: chrono::DateTime<chrono::Utc>,
    pub value: f32,
}

/// Native values at one fixed location across decoded timeline volumes.
pub fn native_time_series<'a>(
    scans: impl IntoIterator<Item = &'a Scan>,
    moment: Moment,
    tilt: usize,
    lon: f64,
    lat: f64,
) -> Vec<NativeTimeSample> {
    const MAX_SAMPLES: usize = 512;
    let mut samples = scans
        .into_iter()
        .filter_map(|scan| sample_native(scan, moment, tilt, lon, lat))
        .filter_map(|sample| {
            sample.value.map(|value| NativeTimeSample {
                time: sample.collected_at,
                value,
            })
        })
        .collect::<Vec<_>>();
    samples.sort_unstable_by_key(|sample| sample.time);
    samples.dedup_by_key(|sample| sample.time);
    if samples.len() > MAX_SAMPLES {
        samples.drain(..samples.len() - MAX_SAMPLES);
    }
    samples
}

/// Pair two transmitted moments over a geographic box without using display-resampled values.
pub fn moment_pairs_in_box(
    scan: &Scan,
    tilt: usize,
    x: Moment,
    y: Moment,
    a: [f64; 2],
    b: [f64; 2],
) -> Option<MomentPairs> {
    const MAX_POINTS: usize = 20_000;
    if x == y
        || matches!(x, Moment::SpecificDifferentialPhase)
        || matches!(y, Moment::SpecificDifferentialPhase)
    {
        return None;
    }
    let site = scan.site()?;
    let sweep = scan.sweeps().get(tilt)?;
    let elevation = sweep.elevation_angle_degrees()? as f64;
    let bounds = (
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    );
    let available = sweep
        .radials()
        .iter()
        .filter_map(|radial| x.select(radial))
        .map(|data| data.gate_count() as usize)
        .sum::<usize>();
    let stride = available.div_ceil(MAX_POINTS).max(1);
    let mut points = Vec::with_capacity(available.min(MAX_POINTS));
    let mut visited = 0usize;
    for radial in sweep.radials() {
        let (Some(xs), Some(ys)) = (x.select(radial), y.select(radial)) else {
            continue;
        };
        let y_values: Vec<_> = ys.iter().collect();
        for (gate, xv) in xs.iter().enumerate() {
            visited += 1;
            if !visited.is_multiple_of(stride) {
                continue;
            }
            let MomentValue::Value(xv) = xv else { continue };
            let slant = xs.first_gate_range_km()
                + (gate as f64 + 0.5) * xs.gate_interval_km();
            let y_gate = ((slant - ys.first_gate_range_km()) / ys.gate_interval_km()).floor();
            if y_gate < 0.0 {
                continue;
            }
            let Some(MomentValue::Value(yv)) = y_values.get(y_gate as usize) else {
                continue;
            };
            let ground = crate::xsection::ground_from_slant_km(slant, elevation);
            let (lon, lat) = destination_point(
                site.longitude() as f64,
                site.latitude() as f64,
                radial.azimuth_angle_degrees() as f64,
                ground,
            );
            if (bounds.0..=bounds.2).contains(&lon) && (bounds.1..=bounds.3).contains(&lat) {
                points.push([xv, *yv]);
            }
        }
    }
    let (pearson_r, slope, intercept) = linear_fit(&points)?;
    Some(MomentPairs {
        x,
        y,
        points,
        pearson_r,
        slope,
        intercept,
    })
}

fn linear_fit(points: &[[f32; 2]]) -> Option<(f32, f32, f32)> {
    let (mut mean_x, mut mean_y, mut m2_x, mut m2_y, mut covariance) =
        (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (index, &[x, y]) in points.iter().enumerate() {
        let count = (index + 1) as f64;
        let dx = f64::from(x) - mean_x;
        mean_x += dx / count;
        let dy = f64::from(y) - mean_y;
        mean_y += dy / count;
        m2_x += dx * (f64::from(x) - mean_x);
        m2_y += dy * (f64::from(y) - mean_y);
        covariance += dx * (f64::from(y) - mean_y);
    }
    if points.len() < 2 || m2_x <= 0.0 || m2_y <= 0.0 {
        return None;
    }
    let slope = covariance / m2_x;
    Some((
        (covariance / (m2_x * m2_y).sqrt()) as f32,
        slope as f32,
        (mean_y - slope * mean_x) as f32,
    ))
}

fn destination_point(lon: f64, lat: f64, bearing_deg: f64, km: f64) -> (f64, f64) {
    let angular = km / 6371.0088;
    let (bearing, lat0, lon0) = (
        bearing_deg.to_radians(),
        lat.to_radians(),
        lon.to_radians(),
    );
    let out_lat = (lat0.sin() * angular.cos()
        + lat0.cos() * angular.sin() * bearing.cos())
    .asin();
    let out_lon = lon0
        + (bearing.sin() * angular.sin() * lat0.cos())
            .atan2(angular.cos() - lat0.sin() * out_lat.sin());
    (out_lon.to_degrees(), out_lat.to_degrees())
}

/// Sample the nearest native radial and gate without palette encoding or display resampling.
pub fn sample_native(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    lon: f64,
    lat: f64,
) -> Option<NativeGateSample> {
    sample_native_at(scan, moment, tilt, lon, lat, None)
}

/// Sample the newest matching cut collected no later than `cut_end_ms`.
pub fn sample_native_at(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    lon: f64,
    lat: f64,
    cut_end_ms: Option<i64>,
) -> Option<NativeGateSample> {
    native_gate_sampler(scan, moment, tilt, cut_end_ms)?(lon, lat)
}

/// Select a cut once when several points will be sampled from it.
pub fn native_gate_sampler(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    cut_end_ms: Option<i64>,
) -> Option<impl Fn(f64, f64) -> Option<NativeGateSample> + '_> {
    if moment == Moment::SpecificDifferentialPhase {
        return None; // KDP is derived during binning; there is no transmitted native gate.
    }
    let site = scan.site()?;
    let sweep = selected_sweep_at(scan, moment, tilt, cut_end_ms)?;
    let elevation_deg = sweep.elevation_angle_degrees()?;
    let station = (f64::from(site.longitude()), f64::from(site.latitude()));
    Some(move |lon, lat| sample_native_cut(sweep, moment, elevation_deg, station, lon, lat))
}

fn sample_native_cut(
    sweep: &Sweep,
    moment: Moment,
    elevation_deg: f32,
    station: (f64, f64),
    lon: f64,
    lat: f64,
) -> Option<NativeGateSample> {
    if !lon.is_finite() || !lat.is_finite() {
        return None;
    }
    let (ground_range_km, bearing) = crate::xsection::dist_bearing(station.0, station.1, lon, lat);
    if !ground_range_km.is_finite() || !bearing.is_finite() || !elevation_deg.is_finite() {
        return None;
    }
    let delta =
        |angle: f32| ((angle as f64 - bearing + 180.0).rem_euclid(360.0) - 180.0).abs();
    let radial = sweep
        .radials()
        .iter()
        .filter(|radial| {
            let width = radial.azimuth_spacing_degrees() as f64;
            // Missing sectors must not inherit a reading from the nearest measured ray.
            moment.select(radial).is_some()
                && width.is_finite()
                && width > 0.0
                && width <= 360.0
                && delta(radial.azimuth_angle_degrees()) <= width * 0.5 + 1e-6
        })
        .min_by(|a, b| {
            delta(a.azimuth_angle_degrees()).total_cmp(&delta(b.azimuth_angle_degrees()))
        })?;
    let data = moment.select(radial)?;
    let slant_range_km =
        crate::xsection::slant_from_ground_km(ground_range_km, elevation_deg as f64);
    let gate = ((slant_range_km - data.first_gate_range_km()) / data.gate_interval_km()).floor();
    if gate < 0.0 || gate >= data.gate_count() as f64 {
        return None;
    }
    let gate = gate as usize;
    let (value, below_threshold, folded) = match data.iter().nth(gate)? {
        MomentValue::Value(value) => (Some(value), false, false),
        MomentValue::BelowThreshold => (None, true, false),
        MomentValue::RangeFolded => (None, false, true),
    };
    Some(NativeGateSample {
        value,
        below_threshold,
        folded,
        azimuth_deg: radial.azimuth_angle_degrees(),
        slant_range_km: slant_range_km as f32,
        ground_range_km: ground_range_km as f32,
        elevation_deg,
        beam_height_ft: crate::xsection::beam_height_km(slant_range_km, elevation_deg as f64)
            * 3280.84,
        gate,
        gate_spacing_km: data.gate_interval_km() as f32,
        collected_at: chrono::DateTime::from_timestamp_millis(radial.collection_timestamp())?,
    })
}

impl BinnedSweep {
    /// The gate under a ground position, or `None` when it falls outside this sweep.
    ///
    /// This is the inverse of the binning: ground distance and bearing from the radar, the
    /// slant range that ground distance implies at this tilt, and then the same azimuth-bin and
    /// gate-index arithmetic [`bin_sweep_opts`] used on the way in. Deliberately no
    /// interpolation — the question a readout answers is "what did the radar record *here*",
    /// and a blend of neighbouring gates is a number the radar never produced.
    pub fn sample_at(&self, lon: f64, lat: f64) -> Option<GateSample> {
        let (ground_km, bearing) =
            crate::xsection::dist_bearing(self.radar_lon as f64, self.radar_lat as f64, lon, lat);
        let slant = crate::xsection::slant_from_ground_km(ground_km, self.elevation_deg as f64);
        let gate =
            ((slant - self.first_gate_km as f64) / self.gate_interval_km.max(1e-6) as f64).floor();
        if gate < 0.0 || gate >= self.gate_count as f64 {
            return None;
        }
        let gate = gate as usize;
        let az = bearing.rem_euclid(360.0);
        let bin = ((az / 360.0 * self.az_bins as f64) as usize) % self.az_bins;
        let at = bin * self.gate_count + gate;
        let (code, span) = if let Some(precise) = &self.data16 {
            (*precise.get(at)?, 65533.0)
        } else {
            (*self.data.get(at)? as u16, 253.0)
        };
        // Both encodings reserve 0 and 1 for missing and folded data.
        let value = (code >= 2).then(|| {
            let t = (code - 2) as f32 / span;
            self.value_min + t * (self.value_max - self.value_min)
        });
        Some(GateSample {
            value,
            folded: code == 1,
            azimuth_deg: az as f32,
            range_km: slant as f32,
            gate,
        })
    }

    /// Height of the beam centre above the radar at `range_km`, in feet — the number that says
    /// whether a reading is near the ground or three miles up.
    pub fn beam_height_ft(&self, range_km: f32) -> f64 {
        crate::xsection::beam_height_km(range_km as f64, self.elevation_deg as f64) * 3280.84
    }
}

/// An AWS archive volume identifier (re-exported so callers needn't depend on `nexrad-data`).
pub use nexrad_data::aws::archive::Identifier;

/// The most recent volume identifier for `site`, checking today then yesterday.
///
/// The yesterday fallback covers the window just after 00Z when today's UTC day has
/// no volumes yet (e.g. evening in the US). `site` is the 4-letter ICAO id.
pub async fn latest_identifier(site: &str) -> anyhow::Result<Identifier> {
    Ok(latest_identifiers(site, 1).await?.remove(0))
}

/// The newest `n` volumes for `site`, newest first.
///
/// Callers can fall back when the newest response is unusable. The AWS archive normally publishes
/// completed volumes; incremental acquisition uses the separate live-chunk feed.
pub async fn latest_identifiers(site: &str, n: usize) -> anyhow::Result<Vec<Identifier>> {
    latest_identifiers_from(site, n, Level2Provider::S3).await
}

/// Select an explicit feed without silently mixing providers.
pub async fn latest_identifiers_from(site: &str, n: usize, provider: Level2Provider) -> anyhow::Result<Vec<Identifier>> {
    let today = chrono::Utc::now().date_naive();
    let out = recent_identifiers(today, n, |day| list_day(site, day, provider)).await?;
    if out.is_empty() {
        anyhow::bail!("no volumes for {site} today or yesterday");
    }
    crate::stats::radar_event("discovered", out[0].name(), serde_json::json!({"site": site, "provider": provider}));
    Ok(out)
}

async fn recent_identifiers<F: std::future::Future<Output = anyhow::Result<Vec<Identifier>>>>(
    today: chrono::NaiveDate,
    count: usize,
    mut list: impl FnMut(chrono::NaiveDate) -> F,
) -> anyhow::Result<Vec<Identifier>> {
    let mut out = Vec::new();
    let mut first_error = None;
    for day in [Some(today), today.pred_opt()].into_iter().flatten() {
        if out.len() >= count {
            break;
        }
        match list(day).await {
            Ok(ids) => out.extend(ids.into_iter().rev().take(count - out.len())),
            Err(error) => { first_error.get_or_insert(error); }
        }
    }
    if out.is_empty() {
        if let Some(error) = first_error {
            return Err(error);
        }
    }
    Ok(out)
}

/// Volumes ending on a specific UTC `date`, oldest first — enough of them to fill a loop.
///
/// The archive is bucketed by UTC day, so a naive listing of "today" is nearly empty just after
/// 00Z: for the first half hour of every UTC day the newest few volumes are all there is, and a
/// loop that wants the last fifteen minutes cannot be built from them. When the day is young this
/// borrows the tail of the previous day, which is where those minutes actually live.
///
/// Only for the current day, and only when it is short: a deliberate scrub back to a past date
/// should show that date, not a few hours of the one before it.
pub async fn list_volumes(site: &str, date: chrono::NaiveDate) -> anyhow::Result<Vec<Identifier>> {
    list_volumes_from(site, date, Level2Provider::S3).await
}

/// IEM exposes its recent rolling catalogue; older archives remain available through S3.
pub async fn list_volumes_from(site: &str, date: chrono::NaiveDate, provider: Level2Provider) -> anyhow::Result<Vec<Identifier>> {
    /// Roughly two hours at a severe-weather VCP — comfortably more than any loop window, and
    /// still one extra listing at most.
    const MIN_FRAMES: usize = 24;

    let ids = list_day(site, date, provider).await?;
    if ids.len() >= MIN_FRAMES || date != chrono::Utc::now().date_naive() {
        return Ok(ids);
    }
    let Some(prev) = date.pred_opt() else {
        return Ok(ids);
    };
    // A failed listing for yesterday is not a failure: today's frames are still perfectly good.
    let Ok(older) = list_day(site, prev, provider).await else {
        return Ok(ids);
    };
    Ok(with_previous_tail(older, ids, MIN_FRAMES))
}

/// Take just enough of `older` (oldest first) to bring `today` up to `min`, and put it in front.
pub(crate) fn with_previous_tail(
    mut older: Vec<Identifier>,
    today: Vec<Identifier>,
    min: usize,
) -> Vec<Identifier> {
    let keep = min.saturating_sub(today.len());
    older.drain(..older.len().saturating_sub(keep));
    older.extend(today);
    older
}

/// Recent day listings, so a site switch doesn't LIST the same S3 prefix two or three times over
/// (the head poll and the timeline listing both want today's).
///
/// ponytail: a flat map with a short TTL, swept of expired entries on insert — a session touches
/// a handful of site/day pairs at a time. Bound it by count if that ever stops being true.
type DayListCache = std::collections::HashMap<
    (Level2Provider, String, chrono::NaiveDate),
    (crate::clock::Instant, Vec<Identifier>),
>;
static DAY_LIST_CACHE: std::sync::OnceLock<std::sync::Mutex<DayListCache>> =
    std::sync::OnceLock::new();

/// Listing TTL. Volumes land every 4-6 minutes; 20 s is short enough that the head poll still
/// sees a new one promptly and long enough to collapse the burst a site switch makes.
const DAY_LIST_TTL: std::time::Duration = std::time::Duration::from_secs(20);

/// Whether an archive object name is a radar volume rather than one of the sidecar objects the
/// bucket carries alongside them.
///
/// `..._V06_MDM` is a Metadata Message file: the volume's metadata records with none of the
/// radials. It sorts in among the volumes and, taken for one, becomes a "newest volume" that is
/// really a few minutes older and has nothing to draw — which is how a site whose feed had
/// stopped ended up showing 09:55 when its last actual volume was 10:12.
fn is_volume(id: &Identifier) -> bool {
    !id.name().ends_with("_MDM") && id.date_time().is_some()
}

async fn list_day(site: &str, date: chrono::NaiveDate, provider: Level2Provider) -> anyhow::Result<Vec<Identifier>> {
    use nexrad_data::aws::archive;
    let key = (provider, site.to_string(), date);
    let cache = DAY_LIST_CACHE.get_or_init(Default::default);
    if let Ok(map) = cache.lock() {
        if let Some((at, ids)) = map.get(&key) {
            if at.elapsed() < DAY_LIST_TTL {
                crate::stats::bump(crate::stats::Counter::DayListHits);
                return Ok(ids.clone());
            }
        }
    }
    crate::stats::bump(crate::stats::Counter::DayListMisses);
    // Catalog names use the same byte-flight machinery as object downloads. Keeping one
    // shared payload type avoids a second async coordination implementation in the web bundle.
    let owned_site = site.to_owned();
    let body = crate::shared_read::bytes(format!("catalog:{provider:?}:{site}:{date}"), async move {
        let ids = match provider {
            Level2Provider::S3 => archive::list_files(&owned_site, &date).await
                .map_err(|e| anyhow::anyhow!("list_files({owned_site}, {date}): {e}"))?,
            Level2Provider::Iem => {
                anyhow::ensure!(valid_iem_site(&owned_site), "invalid IEM radar site");
                let url = format!("{IEM_BASE}/{owned_site}/dir.list");
                let body = reqwest::Client::new().get(crate::net::fetch_url(&url))
                    .timeout(crate::net::FEED_TIMEOUT).send().await?.error_for_status()?.text().await?;
                anyhow::ensure!(body.len() <= 1024 * 1024, "IEM catalogue too large");
                parse_iem_listing(&owned_site, &body, date)
            }
        };
        Ok(serde_json::to_vec(&ids.iter().map(Identifier::name).collect::<Vec<_>>())?)
    }).await?;
    let names: Vec<String> = serde_json::from_slice(&body)?;
    let mut ids: Vec<Identifier> = names.into_iter().map(Identifier::new).collect();
    ids.retain(is_volume);
    ids.sort_by_key(|id| id.date_time());
    if let Ok(mut map) = cache.lock() {
        // Scrubbing a week of dates across a few sites left every one of those listings here for
        // the life of the process; an expired entry can never be read, so drop it as we pass.
        map.retain(|_, (at, _)| at.elapsed() < DAY_LIST_TTL);
        while map.len() >= 64 {
            let oldest = map.iter().max_by_key(|(_, (at, _))| at.elapsed()).map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break; };
            map.remove(&oldest);
        }
        map.insert(key, (crate::clock::Instant::now(), ids.clone()));
    }
    Ok(ids)
}

/// Decode raw Archive II bytes to a [`Scan`], decompressing first if they are bzip2-packed.
///
/// The one decode path: the download, the on-disk cache and the fuzz target all come through here,
/// so a volume that decodes in one place decodes the same way in the others.
pub fn decode_volume(data: Vec<u8>) -> anyhow::Result<Scan> {
    decode_file(&nexrad_data::volume::File::new(data))
}

/// bzip2 decompression plus the message decode is tens of MB of pure CPU — callers on an async
/// worker must run this on a blocking thread, or it stalls every other fetch sharing that thread.
fn decode_file(file: &nexrad_data::volume::File) -> anyhow::Result<Scan> {
    // Anything shorter than the 24-byte Archive II volume header is not a volume. The decoder
    // slices past the header unconditionally and panics on a short buffer (found by
    // fuzz/fuzz_targets/level2_decode.rs); reject truncated responses before reaching it.
    const VOLUME_HEADER_LEN: usize = 24;
    if file.data().len() < VOLUME_HEADER_LEN {
        anyhow::bail!("volume is {} bytes, too short to be one", file.data().len());
    }
    let decompressed;
    let file = if file.compressed() {
        decompressed = file.clone().decompress().map_err(|e| anyhow::anyhow!("decompress: {e}"))?;
        &decompressed
    } else {
        file
    };
    let scan = file.scan().map_err(|e| anyhow::anyhow!("scan: {e}"))?;
    anyhow::ensure!(!scan.sweeps().is_empty(), "volume contains no radar sweeps");
    Ok(scan)
}

#[cfg(not(target_arch = "wasm32"))]
async fn decode_file_native(file: nexrad_data::volume::File, cache_file: Option<PathBuf>, name: String) -> anyhow::Result<Scan> {
    // Cancelled prefetches still finish CPU work; bound their decompressed volumes as well.
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(
        if cfg!(target_os = "android") { 1 } else { 2 },
    );
    crate::stats::radar_event("decode_queued", &name, serde_json::json!({"bytes": file.data().len()}));
    crate::task::blocking_limited(&SLOTS, move || {
        crate::stats::radar_event("decode_start", &name, serde_json::json!({}));
        let decoded = decode_file(&file);
        crate::stats::radar_event("decode_complete", &name, serde_json::json!({"ok": decoded.is_ok()}));
        let scan = decoded?;
        if let Some(path) = cache_file {
            use std::io::Write;
            if let Err(error) = crate::object_cache::write_atomic(&path, |out| out.write_all(file.data())) {
                log::warn!("Radar cache write failed: {error}");
            } else {
                crate::stats::radar_event("disk_cache_insert", &name, serde_json::json!({}));
            }
        }
        Ok(scan)
    }).await?
}

/// Decode raw Archive II bytes and re-encode the [`Scan`] as postcard, for the Web Worker.
///
/// The worker runs a second instance of this same wasm module, so both sides agree on the format
/// by construction — there is no version to negotiate. Exported to JS by `hookecho::decode_archive2`.
#[cfg(target_arch = "wasm32")]
pub fn decode_and_encode(bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let scan = decode_volume(bytes)?;
    postcard::to_allocvec(&scan).map_err(|e| anyhow::anyhow!("encode scan: {e}"))
}

/// The other half of [`decode_and_encode`], run on the main thread.
#[cfg(target_arch = "wasm32")]
pub fn scan_from_wire(bytes: &[u8]) -> anyhow::Result<Scan> {
    postcard::from_bytes(bytes).map_err(|e| anyhow::anyhow!("decode scan wire: {e}"))
}

/// Raw Archive II bytes for one volume, straight from the bucket.
pub async fn volume_bytes(id: Identifier) -> anyhow::Result<Vec<u8>> {
    let key = format!("volume:{}", id.name());
    let bytes = crate::shared_read::bytes(key, async move {
        let name = id.name().to_owned();
        crate::stats::radar_event("request_start", &name, serde_json::json!({"stage": "archive_object"}));
        let bytes = if let Some(url) = iem_volume_url(id.name())? {
            reqwest::Client::new().get(crate::net::fetch_url(&url))
                .timeout(crate::net::FEED_TIMEOUT).send().await?.error_for_status()?.bytes().await?.to_vec()
        } else {
            nexrad_data::aws::archive::download_file(id).await
                .map_err(|e| anyhow::anyhow!("download_file: {e}"))?.data().to_vec()
        };
        crate::stats::radar_event("download_complete", &name, serde_json::json!({"bytes": bytes.len()}));
        crate::stats::net(bytes.len());
        Ok(bytes)
    }).await?;
    Ok(bytes.as_ref().clone())
}

/// Decode raw Archive II bytes that came from somewhere other than the bucket — a browser's
/// offline pack, say. Same decode path (and the same Web Worker hop) `download_scan` uses.
pub async fn scan_from_volume_bytes(name: &str, bytes: Vec<u8>) -> anyhow::Result<Scan> {
    let _decode_timer = crate::stats::DecodeTimer::default();
    let file = nexrad_data::volume::File::new(bytes);
    #[cfg(not(target_arch = "wasm32"))]
    let scan = decode_file_native(file, None, name.to_owned()).await?;
    #[cfg(target_arch = "wasm32")]
    let scan = match crate::wasm_worker::decode_volume(file.data(), name).await {
        Ok(wire) => scan_from_wire(&wire)?,
        Err(crate::wasm_worker::Error::Unavailable) => decode_file(&file)?,
        Err(e) => anyhow::bail!("{e}"),
    };
    Ok(match scan.site() {
        Some(_) => scan,
        None => with_registry_site(scan, &name[..4.min(name.len())]),
    })
}

/// Download and decode a specific volume to a [`Scan`].
///
/// With `cache_dir` set the raw Archive II bytes are kept on disk, exactly as the bucket served
/// them: an archived volume never changes, so a scrub back through yesterday's outbreak is a file
/// read instead of a download. Raw bytes rather than a decoded scan because they're smaller, need
/// no serialization of their own, and go back through the same decode path either way. Pass `None`
/// to require a fresh response without consulting or inserting the disk cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadPhase { Downloading, Decoding }

pub async fn download_scan(id: Identifier, cache_dir: Option<PathBuf>) -> anyhow::Result<Scan> {
    download_scan_with_progress(id, cache_dir, |_| {}).await
}

pub async fn download_scan_with_progress(id: Identifier, cache_dir: Option<PathBuf>, progress: impl Fn(LoadPhase) + Send) -> anyhow::Result<Scan> {
    let name = id.name().to_string();
    // Validate normalized provider names before using them as disk paths, even on cache hits.
    iem_volume_url(&name)?;
    let cache_file = cache_dir.map(|d| d.join("volumes").join(&name));
    load_scan(&name, cache_file, progress, volume_bytes(id)).await
}

async fn load_scan(
    name: &str, cache_file: Option<PathBuf>, progress: impl Fn(LoadPhase),
    fetch: impl std::future::Future<Output = anyhow::Result<Vec<u8>>>,
) -> anyhow::Result<Scan> {
    if let Some(bytes) = cache_file.as_ref().and_then(|path| std::fs::read(path).ok()) {
        progress(LoadPhase::Decoding);
        match scan_from_volume_bytes(name, bytes).await {
            Ok(scan) => {
                crate::stats::radar_event("disk_cache_hit", name, serde_json::json!({}));
                return Ok(scan);
            }
            Err(error) => log::warn!("Invalid cached radar volume {name}; downloading again: {error}"),
        }
    }
    progress(LoadPhase::Downloading);
    let file = nexrad_data::volume::File::new(fetch.await?);
    progress(LoadPhase::Decoding);
    let _decode_timer = crate::stats::DecodeTimer::default();
    #[cfg(not(target_arch = "wasm32"))]
    let scan = decode_file_native(file, cache_file, name.to_owned()).await?;
    // In the browser that "async worker" is the thread drawing the map, so try the Web Worker
    // first. ponytail: no worker (old browser, `file://`, a worker that already trapped) means
    // inline decode, jank and all — a frozen map still beats no radar.
    #[cfg(target_arch = "wasm32")]
    let scan = match crate::wasm_worker::decode_volume(file.data(), name).await {
        Ok(wire) => scan_from_wire(&wire)?,
        Err(crate::wasm_worker::Error::Unavailable) => decode_file(&file)?,
        Err(e) => anyhow::bail!("{e}"),
    };
    // Legacy (pre-2008) volumes carry no volume data block, so the decoder can't name the radar.
    // The volume's own filename can: "KTLX19910605_162126".
    Ok(match scan.site() {
        Some(_) => scan,
        None => with_registry_site(scan, &name[..4.min(name.len())]),
    })
}

/// Attach registry site metadata to a scan that arrived without any — everything downstream
/// (binning, cross-sections, derived products) needs the radar's position.
pub(crate) fn with_registry_site(scan: Scan, id: &str) -> Scan {
    match crate::sites::site_by_id(id) {
        Some(entry) => Scan::with_site(
            entry.to_site(),
            scan.coverage_pattern().clone(),
            scan.sweeps().to_vec(),
        ),
        None => scan,
    }
}

/// List and download the most recent volume for `site` on `date`, decoding it to a [`Scan`].
///
/// Retained for the headless harness and tests. `date` a UTC calendar day.
pub async fn download_latest_scan(site: &str, date: chrono::NaiveDate) -> anyhow::Result<Scan> {
    let latest = list_volumes(site, date)
        .await?
        .pop()
        .ok_or_else(|| anyhow::anyhow!("no volumes for {site} on {date}"))?;
    download_scan(latest, None).await
}

/// Sorted, deduplicated elevation angles (degrees) of a scan's sweeps.
///
/// Split cuts and SAILS revisits at (nearly) the same angle collapse to one entry, so
/// the index into this list is the tilt the toolbox selects.
pub fn elevation_angles(scan: &Scan) -> Vec<f32> {
    let mut angles: Vec<f32> = scan
        .sweeps()
        .iter()
        .filter_map(|s| s.elevation_angle_degrees())
        .collect();
    angles.sort_by(f32::total_cmp);
    angles.dedup_by(|a, b| (*a - *b).abs() < 0.15);
    angles
}

/// Order cuts by their latest collected radial. A live revisit can borrow older azimuths until it
/// finishes; only radials that belong to the cut itself determine its time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutTime {
    pub elevation_number: u8,
    pub elevation_deg: f32,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
}

pub fn cut_chronology(scan: &Scan) -> Vec<CutTime> {
    let mut cuts: Vec<_> = scan
        .sweeps()
        .iter()
        .filter_map(|sweep| {
            let elevation_number = sweep.elevation_number();
            let elevation_deg = sweep.elevation_angle_degrees()?;
            let (first_ms, last_ms) = sweep
                .radials()
                .iter()
                .filter(|radial| radial.elevation_number() == elevation_number)
                .fold((i64::MAX, i64::MIN), |(first, last), radial| {
                    let time = radial.collection_timestamp();
                    (first.min(time), last.max(time))
                });
            (first_ms != i64::MAX).then_some(CutTime {
                elevation_number,
                elevation_deg,
                started_at_ms: first_ms,
                ended_at_ms: last_ms,
            })
        })
        .collect();
    cuts.sort_unstable_by_key(|cut| (cut.ended_at_ms, cut.elevation_number));
    cuts
}

/// The Doppler half of a split cut can also contain REF, but its shorter unambiguous
/// range can leave folded bands through valid echoes. Only suppress that duplicate
/// when the corresponding surveillance cut is actually available in this scan.
fn duplicate_split_ref(scan: &Scan, moment: Moment, number: u8, angle: f32, end_ms: i64) -> bool {
    use nexrad_model::data::WaveformType::{CDW, CDWO, CS};

    if moment != Moment::Reflectivity || number < 2 {
        return false;
    }
    let cuts = scan.coverage_pattern().elevation_cuts();
    let index = usize::from(number) - 1;
    let Some(cut) = cuts.get(index) else {
        return false;
    };
    // Some patterns follow one surveillance rotation with multiple Doppler rotations.
    // Stop at the first different tilt or non-Doppler cut so revisits stay independent.
    let mut first = index;
    while first > 0
        && matches!(cuts[first].waveform_type(), CDW | CDWO)
        && (cuts[first - 1].elevation_angle_degrees() - cut.elevation_angle_degrees()).abs() < 0.15
    {
        first -= 1;
    }
    if first == index || cuts[first].waveform_type() != CS {
        return false;
    }

    // Live scans may retain rays from a previous volume. Require the partner's own
    // REF and allow up to a minute per intervening rotation, never a future cut.
    let partner = (first + 1) as u8;
    let max_age_ms = 60_000 * (index - first) as i64;
    scan.sweeps().iter().any(|sweep| {
        sweep.elevation_number() == partner
            && sweep.elevation_angle_degrees().is_some_and(|a| (a - angle).abs() < 0.15)
            && sweep.radials().iter()
                .filter(|ray| ray.elevation_number() == partner && ray.reflectivity().is_some())
                .map(|ray| ray.collection_timestamp())
                .max()
                .is_some_and(|time| (0..=max_age_ms).contains(&end_ms.saturating_sub(time)))
    })
}

/// Whether this cut supplies an independent observation for display and playback.
pub fn cut_has_moment(scan: &Scan, cut: CutTime, moment: Moment) -> bool {
    scan.sweeps().iter().any(|sweep| {
        sweep.elevation_number() == cut.elevation_number
            && sweep
                .radials()
                .iter()
                .filter(|radial| radial.elevation_number() == cut.elevation_number)
                .map(|radial| radial.collection_timestamp())
                .max()
                == Some(cut.ended_at_ms)
            && sweep.radials().iter().any(|radial| {
                radial.elevation_number() == cut.elevation_number
                    && moment.select(radial).is_some()
            })
            && !duplicate_split_ref(scan, moment, cut.elevation_number, cut.elevation_deg, cut.ended_at_ms)
    })
}

/// Use the newest cut at a displayed tilt, while respecting split cuts that carry different
/// moments. SAILS/MRLE repeats share one tilt button but have distinct collection times.
fn selected_sweep(scan: &Scan, moment: Moment, tilt: usize) -> Option<&Sweep> {
    selected_sweep_at(scan, moment, tilt, None)
}

/// Acquisition bounds of the moment-bearing radials in the sweep actually selected for display.
/// Retained sectors keep their original times; these bounds are not publication or volume times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservationTime {
    pub elevation_number: u8,
    pub oldest_radial_ms: i64,
    pub newest_radial_ms: i64,
}

pub fn observation_time_at(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    cut_end_ms: Option<i64>,
) -> Option<ObservationTime> {
    let sweep = selected_sweep_at(scan, moment, tilt, cut_end_ms)?;
    let mut times = sweep.radials().iter()
        .filter(|radial| moment.select(radial).is_some())
        .map(|radial| radial.collection_timestamp());
    let first = times.next()?;
    let (oldest_radial_ms, newest_radial_ms) = times.fold((first, first), |(oldest, newest), time| {
        (oldest.min(time), newest.max(time))
    });
    Some(ObservationTime { elevation_number: sweep.elevation_number(), oldest_radial_ms, newest_radial_ms })
}

/// A streamed pass can carry retained rays from its predecessor. Only the new pass's
/// terminating radial can confirm it as a separate acquisition.
pub fn reflectivity_cut_end(scan: &Scan, angle: f32, require_end_radial: bool) -> Option<i64> {
    moment_cut_end(scan, Moment::Reflectivity, angle, require_end_radial)
}

pub fn moment_cut_end(scan: &Scan, moment: Moment, angle: f32, require_end_radial: bool) -> Option<i64> {
    use nexrad_model::data::RadialStatus;

    scan.sweeps()
        .iter()
        .filter(|sweep| {
            sweep.elevation_angle_degrees().is_some_and(|elevation| (elevation - angle).abs() < 0.15)
        })
        .filter_map(|sweep| {
            let radials = || sweep.radials().iter()
                .filter(|radial| radial.elevation_number() == sweep.elevation_number());
            let end = radials().max_by_key(|radial| radial.collection_timestamp())?;
            if require_end_radial && !matches!(end.radial_status(), RadialStatus::ElevationEnd | RadialStatus::ScanEnd) {
                return None;
            }
            radials().any(|radial| moment.select(radial).is_some())
                .then_some(end.collection_timestamp())
                .filter(|&time| !duplicate_split_ref(scan, moment, sweep.elevation_number(), angle, time))
        })
        .max()
}

/// A single supported instrument Nyquist limit for the velocity-bearing radials in a sweep.
/// Mixed PRF sectors require a different correction algorithm; never infer the limit from gates.
pub fn sweep_nyquist_velocity(sweep: &Sweep) -> Option<f32> {
    let mut values = sweep.radials().iter().filter(|r| r.velocity().is_some());
    let first = values.next()?.nyquist_velocity_mps()?;
    (first.is_finite() && first > 0.0 && values.all(|r| r.nyquist_velocity_mps()
        .is_some_and(|value| value.is_finite() && (value - first).abs() < 0.005)))
        .then_some(first)
}

/// Require the selected velocity sweep itself to have ended. A streamed
/// revisit may include rays carried over from an earlier elevation number.
pub fn complete_velocity_cut(scan: &Scan, tilt: usize, cut_end_ms: Option<i64>) -> bool {
    use nexrad_model::data::{Radial, RadialStatus};
    let Some(sweep) = selected_sweep_at(scan, Moment::Velocity, tilt, cut_end_ms) else {
        return false;
    };
    let mut last = None;
    for ray in sweep.radials() {
        if ray.elevation_number() != sweep.elevation_number() {
            if ray.velocity().is_some() { return false; }
            continue;
        }
        if last.is_none_or(|old: &Radial| ray.collection_timestamp() > old.collection_timestamp()) {
            last = Some(ray);
        }
    }
    last.is_some_and(|end| matches!(end.radial_status(), RadialStatus::ElevationEnd | RadialStatus::ScanEnd))
}

/// Instrument limit for the selected velocity cut, when correction is supported.
pub fn nyquist_velocity_at(scan: &Scan, tilt: usize, cut_end_ms: Option<i64>) -> Option<f32> {
    sweep_nyquist_velocity(selected_sweep_at(scan, Moment::Velocity, tilt, cut_end_ms)?)
}

/// Require the same physical cut. Matching a nominal elevation alone can
/// accidentally pick a later split cut or a different low-level revisit.
pub fn shares_reflectivity_cut(scan: &Scan, moment: Moment, tilt: usize, end: Option<i64>) -> bool {
    selected_sweep_at(scan, moment, tilt, end)
        .zip(selected_sweep_at(scan, Moment::Reflectivity, tilt, end))
        .is_some_and(|(a, b)| std::ptr::eq(a, b))
}

pub(crate) fn selected_sweep_at(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    cut_end_ms: Option<i64>,
) -> Option<&Sweep> {
    let target = *elevation_angles(scan).get(tilt)?;
    scan.sweeps()
        .iter()
        .filter(|sweep| {
            sweep
                .elevation_angle_degrees()
                .is_some_and(|angle| (angle - target).abs() < 0.15)
        })
        .filter_map(|sweep| {
            let number = sweep.elevation_number();
            if cut_end_ms.is_some_and(|limit| {
                sweep.radials().iter()
                    .filter(|radial| radial.elevation_number() == number)
                    .map(|radial| radial.collection_timestamp())
                    .max().is_none_or(|end| end > limit)
            }) {
                return None;
            }
            sweep
                .radials()
                .iter()
                .filter(|radial| {
                    radial.elevation_number() == number && moment.select(radial).is_some()
                })
                .map(|radial| radial.collection_timestamp())
                .max()
                .filter(|&time| !duplicate_split_ref(scan, moment, number, target, time))
                .map(|time| (time, sweep))
        })
        .max_by_key(|(time, _)| *time)
        .map(|(_, sweep)| sweep)
}

/// Farthest gate available for the displayed moment, tilt and selected cut.
/// This is the scan's real data extent, not a station-wide nominal radius.
pub fn display_extent_km(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    cut_end_ms: Option<i64>,
) -> Option<f64> {
    selected_sweep_at(scan, moment, tilt, cut_end_ms)?
        .radials()
        .iter()
        .filter_map(|radial| moment.select(radial))
        .map(|data| {
            data.first_gate_range_km()
                + data.gate_count() as f64 * data.gate_interval_km()
        })
        .filter(|range| range.is_finite() && *range > 0.0)
        .reduce(f64::max)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AzimuthAge {
    Missing,
    Older,
    Current,
}

fn azimuth_bins(radial: &nexrad_model::data::Radial) -> impl Iterator<Item = usize> {
    let width = radial.azimuth_spacing_degrees();
    nexrad_level3::azimuth_rows(radial.azimuth_angle_degrees() - width * 0.5, width)
}

/// Recover the source ray that last wrote each REF row in bin_sweep_display.
/// Used only to separate azimuth selection from gate and encoding differences.
#[cfg(test)]
pub(crate) fn display_ref_rays(scan: &Scan, tilt: usize, rain: &BinnedSweep) -> Vec<Option<(i64, f32)>> {
    let mut sources = vec![None; rain.az_bins];
    let sweep = selected_sweep(scan, Moment::Reflectivity, tilt).unwrap();
    for ray in sweep.radials() {
        let Some(data) = Moment::Reflectivity.select(ray) else { continue };
        if data.gate_count() as usize != rain.gate_count {
            continue;
        }
        for bin in azimuth_bins(ray) {
            sources[bin] = Some((ray.collection_timestamp(), ray.azimuth_angle_degrees()));
        }
    }
    sources
}

/// Coverage of the displayed sweep in half-degree azimuths. The live object prefix identifies
/// this scan; retained gates keep their earlier collection timestamps.
pub fn azimuth_age(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    volume_start_ms: i64,
) -> Option<[AzimuthAge; 720]> {
    let sweep = selected_sweep(scan, moment, tilt)?;
    let mut ages = [AzimuthAge::Missing; 720];
    for radial in sweep.radials() {
        if moment.select(radial).is_none() {
            continue;
        }
        let age = if radial.collection_timestamp() >= volume_start_ms {
            AzimuthAge::Current
        } else {
            AzimuthAge::Older
        };
        for bin in azimuth_bins(radial) {
            let cell = &mut ages[bin];
            if *cell == AzimuthAge::Missing || age == AzimuthAge::Current {
                *cell = age;
            }
        }
    }
    Some(ages)
}

/// Which moments this volume actually carries, indexed by [`Moment::index`].
///
/// Not every radar sends everything: a TDWR has only reflectivity and velocity, and volumes from
/// before the 2011-13 dual-polarization upgrade have no ZDR/PHI/CC. The UI reads this so those
/// products are absent rather than selectable-and-blank.
pub fn available_moments(scan: &Scan) -> [bool; Moment::ALL.len()] {
    let mut got = [false; Moment::ALL.len()];
    for sweep in scan.sweeps() {
        for radial in sweep.radials() {
            for m in Moment::ALL {
                got[m.index()] |= m.select(radial).is_some();
            }
        }
        if got.iter().all(|g| *g) {
            break;
        }
    }
    got
}

/// Bin the sweep at tilt index `tilt` (into [`elevation_angles`]) for `moment`.
///
/// Use the latest acquisition of this moment, preferring the surveillance pass
/// for reflectivity when both halves of a split cut carry it.
pub fn bin_scan(scan: &Scan, moment: Moment, tilt: usize) -> anyhow::Result<BinnedSweep> {
    bin_scan_opts(scan, moment, tilt, false)
}

/// Like [`bin_scan`] but `dealias` unfolds aliased Doppler velocity (ignored for other moments).
pub fn bin_scan_opts(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    dealias: bool,
) -> anyhow::Result<BinnedSweep> {
    bin_scan_opts_at(scan, moment, tilt, dealias, None)
}

/// Bin the newest matching cut collected no later than `cut_end_ms`.
pub fn bin_scan_opts_at(
    scan: &Scan,
    moment: Moment,
    tilt: usize,
    dealias: bool,
    cut_end_ms: Option<i64>,
) -> anyhow::Result<BinnedSweep> {
    bin_scan_display_at(scan, moment, tilt, dealias, cut_end_ms, false)
}

pub fn bin_scan_display_at(scan: &Scan, moment: Moment, tilt: usize, dealias: bool, cut_end_ms: Option<i64>, precision: bool) -> anyhow::Result<BinnedSweep> {
    crate::stats::bump(crate::stats::Counter::SweepsBinned);
    let sweep = selected_sweep_at(scan, moment, tilt, cut_end_ms)
        .ok_or_else(|| anyhow::anyhow!("no sweep carries requested moment at this tilt"))?;

    let (lat, lon) = scan
        .site()
        .map(|s| (s.latitude(), s.longitude()))
        .ok_or_else(|| anyhow::anyhow!("scan has no site metadata"))?;

    bin_sweep_display(sweep, moment, lat, lon, dealias, precision)
}

/// Diagnostics accept public archive names or the exact structured live chunk key, never paths.
fn public_display_object(object: &str) -> bool {
    if !object.is_ascii() || object.len() > 128 || object.contains(['\\', '?', ':']) { return false; }
    if let Some((site, rest)) = object.split_once('/') {
        let Some((volume, chunk)) = rest.split_once('/') else { return false; };
        valid_iem_site(site) && !volume.is_empty() && volume.len() <= 3
            && volume.bytes().all(|byte| byte.is_ascii_digit())
            && volume.parse::<u16>().is_ok_and(|number| (1..=999).contains(&number))
            && chunk.len() == 21 && chunk.as_bytes()[15] == b'-' && chunk.as_bytes()[19] == b'-'
            && chunk[16..19].bytes().all(|byte| byte.is_ascii_digit())
            && matches!(chunk.as_bytes()[20], b'S' | b'I' | b'E')
            && chrono::NaiveDateTime::parse_from_str(&chunk[..15], "%Y%m%d-%H%M%S").is_ok()
    } else {
        object.len() >= 19 && valid_iem_site(&object[..4])
            && Identifier::new(object.to_owned()).date_time().is_some()
    }
}

/// A cut can carry six products. Keep all rays (including empty ones) so the
/// elevation, timestamps and velocity metadata stay identical for the worker.
/// Only the selected product's gates need to cross the thread boundary.
#[cfg(any(target_arch = "wasm32", test))]
fn display_sweep(sweep: &Sweep, moment: Moment) -> Sweep {
    let rays = sweep.radials().iter().map(|ray| {
        let product = |m| (moment == m).then(|| m.select(ray).cloned()).flatten();
        let phase = matches!(moment, Moment::DifferentialPhase | Moment::SpecificDifferentialPhase);
        nexrad_model::data::Radial::new(
            ray.collection_timestamp(),
            ray.azimuth_number(),
            ray.azimuth_angle_degrees(),
            ray.azimuth_spacing_degrees(),
            ray.radial_status(),
            ray.elevation_number(),
            ray.elevation_angle_degrees(),
            product(Moment::Reflectivity),
            product(Moment::Velocity),
            product(Moment::SpectrumWidth),
            product(Moment::DifferentialReflectivity),
            phase.then(|| ray.differential_phase().cloned()).flatten(),
            product(Moment::CorrelationCoefficient),
            None,
        ).with_nyquist_velocity_mps(ray.nyquist_velocity_mps())
    }).collect();
    Sweep::new(sweep.elevation_number(), rays)
}

/// Prepare the selected display field without occupying the thread drawing the map.
pub async fn prepare_display(
    scan: std::sync::Arc<Scan>,
    moment: Moment,
    tilt: usize,
    dealias: bool,
    cut_end_ms: Option<i64>,
    precision: bool,
    object: String,
) -> anyhow::Result<BinnedSweep> {
    // Only public source names enter diagnostics; an imported file may carry a private path.
    let object = if public_display_object(&object) { object } else { String::new() };
    crate::stats::radar_event("bin_queued", &object, serde_json::json!({"moment":moment, "tilt":tilt, "cut_end_ms":cut_end_ms}));
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::task::blocking(move || {
            crate::stats::radar_event("bin_start", &object, serde_json::json!({"moment":moment, "tilt":tilt, "cut_end_ms":cut_end_ms}));
            let result = bin_scan_display_at(&scan, moment, tilt, dealias, cut_end_ms, precision);
            crate::stats::radar_event("bin_complete", &object, serde_json::json!({"ok":result.is_ok()}));
            result
        }).await?
    }
    #[cfg(target_arch = "wasm32")]
    {
        let sweep = selected_sweep_at(&scan, moment, tilt, cut_end_ms)
            .ok_or_else(|| anyhow::anyhow!("no sweep carries requested moment at this tilt"))?;
        let site = scan.site().ok_or_else(|| anyhow::anyhow!("scan has no site metadata"))?;
        let payload = postcard::to_allocvec(&(display_sweep(sweep, moment), moment, site.latitude(), site.longitude(), dealias, precision))?;
        match crate::wasm_worker::bin_display(payload, &object).await {
            Ok(wire) => {
                let binned = postcard::from_bytes(&wire)?;
                crate::stats::bump(crate::stats::Counter::SweepsBinned);
                Ok(binned)
            }
            Err(crate::wasm_worker::Error::Unavailable) => bin_scan_display_at(&scan, moment, tilt, dealias, cut_end_ms, precision),
            Err(error) => anyhow::bail!("{error}"),
        }
    }
}

/// Worker entry point; the input and output use the same compiled domain model as the page.
#[cfg(target_arch = "wasm32")]
pub fn bin_display_worker(payload: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let (sweep, moment, lat, lon, dealias, precision): (Sweep, Moment, f32, f32, bool, bool) =
        postcard::from_bytes(&payload)?;
    let binned = bin_sweep_display(&sweep, moment, lat, lon, dealias, precision)?;
    Ok(postcard::to_allocvec(&binned)?)
}

/// Bin the lowest-elevation sweep of `scan` for `moment`.
pub fn bin_lowest_sweep(scan: &Scan, moment: Moment) -> anyhow::Result<BinnedSweep> {
    bin_scan(scan, moment, 0)
}

/// Which sweep a dealias continuity reference belongs to. The site is in the key so two panes on
/// two radars never hand each other a reference; the gate count is in it because a reference of a
/// different shape is unusable.
#[derive(PartialEq, Eq, Clone, Copy)]
struct DealiasKey {
    lat_e2: i32,
    lon_e2: i32,
    elevation_number: u8,
    gate_count: usize,
    nyquist_bits: u32,
    first_gate_bits: u32,
    gate_interval_bits: u32,
}

/// How far back a reference may be. A volume lands every 4-6 minutes; past about three of them
/// the wind field has moved on and anchoring to it is worse than anchoring to zero.
const DEALIAS_REF_MAX_AGE_MS: i64 = 15 * 60 * 1000;

/// ponytail: exactly one reference is kept, not one per tilt. The dealiased view is a tilt at a
/// time, so the entry that matters is nearly always the one that is here; changing tilt just
/// costs the first frame its reference, which is what the code did everywhere before. It is a
/// ~7 MB field, and one of them is cheap where six would not be. Key it into a small map if
/// flipping tilts on a folded storm turns out to matter.
#[allow(clippy::type_complexity)]
// The field is shared, never edited: an `Arc` so keeping it and handing it back both cost a
// pointer instead of a ~10 MB copy each.
static DEALIAS_REF: std::sync::Mutex<Option<(DealiasKey, i64, DealiasField)>> =
    std::sync::Mutex::new(None);

type DealiasField = std::sync::Arc<Vec<Option<f32>>>;

/// The previous pass over this tilt, if there is one and it is recent enough to mean anything.
/// A reference from *later* than this sweep is a scrub backwards through the timeline: skipped,
/// because "previous" is the only relationship the dealiaser can use.
fn take_dealias_reference(key: &DealiasKey, at: i64) -> Option<DealiasField> {
    let guard = DEALIAS_REF.lock().ok()?;
    let (k, t, field) = guard.as_ref()?;
    (k == key && at > *t && at - *t <= DEALIAS_REF_MAX_AGE_MS).then(|| field.clone())
}

fn put_dealias_reference(key: DealiasKey, at: i64, field: DealiasField) {
    if let Ok(mut guard) = DEALIAS_REF.lock() {
        *guard = Some((key, at, field));
    }
}

/// Bin one sweep's `moment` into a fixed azimuth grid.
pub fn bin_sweep(
    sweep: &Sweep,
    moment: Moment,
    radar_lat: f32,
    radar_lon: f32,
) -> anyhow::Result<BinnedSweep> {
    bin_sweep_opts(sweep, moment, radar_lat, radar_lon, false)
}

/// Like [`bin_sweep`] but `dealias` unfolds aliased Doppler velocity (ignored for other moments).
pub fn bin_sweep_opts(
    sweep: &Sweep,
    moment: Moment,
    radar_lat: f32,
    radar_lon: f32,
    dealias: bool,
) -> anyhow::Result<BinnedSweep> {
    bin_sweep_display(sweep, moment, radar_lat, radar_lon, dealias, false)
}

/// Process each azimuth independently, pairing the optional high-precision row
/// with its byte row. Keep scratch storage local to a batch (one batch on web).
fn display_rows<S>(
    data: &mut [u8],
    data16: Option<&mut [u16]>,
    gates: usize,
    parallel: bool,
    init: impl Fn() -> S + Send + Sync,
    fill: impl Fn(&mut S, usize, &mut [u8], Option<&mut [u16]>) + Send + Sync,
) {
    #[cfg(target_arch = "wasm32")]
    let _ = parallel;
    #[cfg(not(target_arch = "wasm32"))]
    if parallel {
        use rayon::prelude::*;
        let rows = data.par_chunks_mut(gates);
        if let Some(precise) = data16 {
            rows.zip(precise.par_chunks_mut(gates))
                .with_min_len(8)
                .enumerate()
                .for_each_init(init, |state, (bin, (row, hi))| fill(state, bin, row, Some(hi)));
        } else {
            rows.with_min_len(8)
                .enumerate()
                .for_each_init(init, |state, (bin, row)| fill(state, bin, row, None));
        }
        return;
    }
    let mut state = init();
    let mut precise = data16.unwrap_or_default().chunks_mut(gates);
    for (bin, row) in data.chunks_mut(gates).enumerate() {
        fill(&mut state, bin, row, precise.next());
    }
}

pub fn bin_sweep_display(sweep: &Sweep, moment: Moment, radar_lat: f32, radar_lon: f32, dealias: bool, precision: bool) -> anyhow::Result<BinnedSweep> {
    let radials = sweep.radials();
    // Azimuth resolution: 0.5-degree (720 bins) covers both super-res and legacy;
    // legacy 1-degree radials fill the two adjacent bins they span.
    const AZ_BINS: usize = 720;

    // Gate geometry from the first radial that carries this moment.
    let sample = radials
        .iter()
        .find_map(|r| moment.select(r))
        .ok_or_else(|| anyhow::anyhow!("no radial carries the requested moment"))?;
    let gate_count = sample.gate_count() as usize;
    anyhow::ensure!(gate_count > 0, "the selected moment contains no gates");
    let first_gate_km = sample.first_gate_range_km() as f32;
    let gate_interval_km = sample.gate_interval_km() as f32;

    let (value_min, value_max) = moment.value_range();
    let span = (value_max - value_min).max(f32::EPSILON);

    let normalize = |v: f32| -> u8 {
        let t = ((v - value_min) / span).clamp(0.0, 1.0);
        2 + (t * 253.0) as u8
    };

    // Bucket the radials by azimuth bin first so each bin's output row can be filled
    // independently. Radials stay in scan order within a bin, so overlapping radials still
    // overwrite in the same order the single serial pass used — identical output.
    let mut by_bin: Vec<Vec<&_>> = vec![Vec::new(); AZ_BINS];
    for radial in radials {
        let Some(m) = moment.select(radial) else {
            continue;
        };
        // Skip radials with mismatched geometry (rare split-cut edge).
        if m.gate_count() as usize != gate_count {
            continue;
        }
        // A radial covers its azimuth spacing, not a point. At 720 bins a 0.5-degree super-res
        // radial lands in one bin, but a 1-degree legacy or ODIM radial spans two — filling only
        // the bin under its centre leaves every other row transparent, which draws a sweep of
        // stripes rather than a field.
        for bin in azimuth_bins(radial) {
            by_bin[bin].push(m);
        }
    }

    // Gather one radial's worth of raw f32 values into `row`. Below-threshold and range-folded
    // gates stay `None` — derived moments must not read them as measurements.
    let gather_row = |bin: usize, row: &mut [Option<f32>]| {
        for m in &by_bin[bin] {
            for (g, value) in m.iter().enumerate().take(gate_count) {
                if let MomentValue::Value(v) = value {
                    row[g] = Some(v);
                }
            }
        }
    };

    let mut data = vec![0u8; AZ_BINS * gate_count];
    let mut data16 = precision.then(|| vec![0u16; AZ_BINS * gate_count]);
    if moment == Moment::SpecificDifferentialPhase {
        // KDP is the range derivative of ΦDP, so it has to be taken on the physical field:
        // the u8 band quantizes 0..360 deg into 253 steps (~1.4 deg), which is the same order
        // as the per-gate phase change being measured. Differentiating that reads mostly
        // quantization staircase.
        display_rows(
            &mut data,
            data16.as_deref_mut(),
            gate_count,
            true,
            || (vec![None; gate_count], vec![None; gate_count]),
            |(phi, kdp), bin, row, mut precise| {
                if by_bin[bin].is_empty() {
                    return;
                }
                phi.fill(None);
                gather_row(bin, phi);
                crate::kdp::derive_row(phi, gate_interval_km, kdp);
                for (g, &v) in kdp.iter().enumerate() {
                    if let Some(v) = v {
                        row[g] = normalize(v);
                        if let Some(hi) = &mut precise {
                            hi[g] = encode_display16(v, value_min, value_max);
                        }
                    }
                }
            },
        );
    } else if dealias && moment == Moment::Velocity {
        // Gather the raw velocity field (m/s) into the az×gate grid, unfold it region-based,
        // then normalize. Below-threshold/range-folded gates stay None → code 0.
        let mut vel = vec![None; AZ_BINS * gate_count];
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            vel.par_chunks_mut(gate_count)
                .enumerate()
                .for_each(|(bin, row)| gather_row(bin, row));
        }
        #[cfg(target_arch = "wasm32")]
        for (bin, row) in vel.chunks_mut(gate_count).enumerate() {
            gather_row(bin, row);
        }
        let nyq = sweep_nyquist_velocity(sweep).ok_or_else(|| anyhow::anyhow!(
            "Velocity correction unavailable: missing or mixed instrument Nyquist limits. Select raw velocity."
        ))?;
        // Continuity: hand the previous pass over this same tilt to the dealiaser, so a storm
        // whose fastest air genuinely sits past the Nyquist velocity stays unfolded from volume
        // to volume instead of snapping to zero whenever the fast region becomes the biggest one.
        let key = DealiasKey {
            lat_e2: (radar_lat * 100.0) as i32,
            lon_e2: (radar_lon * 100.0) as i32,
            elevation_number: sweep.elevation_number(),
            gate_count,
            nyquist_bits: nyq.to_bits(),
            first_gate_bits: first_gate_km.to_bits(),
            gate_interval_bits: gate_interval_km.to_bits(),
        };
        let at = radials
            .iter()
            .map(|r| r.collection_timestamp())
            .min()
            .unwrap_or(0);
        let reference = take_dealias_reference(&key, at);
        let unfolded = crate::dealias::dealias_with_reference(
            &vel,
            AZ_BINS,
            gate_count,
            nyq,
            reference.as_ref().map(|r| r.as_slice()),
        );
        let unfolded: DealiasField = std::sync::Arc::new(unfolded);
        put_dealias_reference(key, at, unfolded.clone());
        for (i, v) in unfolded.iter().enumerate() {
            if let Some(v) = v {
                data[i] = normalize(*v);
                if let Some(precise) = &mut data16 { precise[i] = encode_display16(*v, value_min, value_max); }
            }
        }
    } else {
        let encode = |value| match value {
            MomentValue::BelowThreshold => 0,
            MomentValue::RangeFolded => 1,
            MomentValue::Value(v) => normalize(v),
        };
        let encode16 = |value| match value {
            MomentValue::BelowThreshold => 0,
            MomentValue::RangeFolded => 1,
            MomentValue::Value(v) => encode_display16(v, value_min, value_max),
        };
        // Decode each possible byte once per sweep. Use the same decoder for folded,
        // below-threshold and unscaled levels as for radials with other encodings.
        let lookup = (sample.data_word_size() == 8 && gate_count >= 256).then(|| {
            let levels = MomentData::from_fixed_point(
                256, 0, 1, 8, sample.scale(), sample.offset(), (0..=255).collect(),
            );
            let mut codes = [0; 256];
            let mut codes16 = [0; 256];
            for (i, value) in levels.iter().enumerate() {
                codes[i] = encode(value);
                if precision {
                    codes16[i] = encode16(value);
                }
            }
            (codes, codes16)
        });
        // Both encodings come directly from native levels, never from each other.
        display_rows(
            &mut data,
            data16.as_deref_mut(),
            gate_count,
            // A normal 8-bit lookup is memory-bound. Waking the whole CPU
            // pool costs more than filling a NEXRAD sweep on the decode thread.
            precision || lookup.is_none() || gate_count > 2048,
            || (),
            |_, bin, row, mut precise| {
                for m in &by_bin[bin] {
                    if let Some((codes, codes16)) = lookup.as_ref().filter(|_| {
                        m.data_word_size() == 8
                            && m.scale() == sample.scale()
                            && m.offset() == sample.offset()
                    }) {
                        if let Some(hi) = precise.as_deref_mut() {
                            for ((dst, dst16), &raw) in row.iter_mut().zip(hi).zip(m.raw_values()) {
                                *dst = codes[raw as usize];
                                *dst16 = codes16[raw as usize];
                            }
                        } else {
                            for (dst, &raw) in row.iter_mut().zip(m.raw_values()) {
                                *dst = codes[raw as usize];
                            }
                        }
                    } else {
                        for (g, value) in m.iter().enumerate().take(gate_count) {
                            row[g] = encode(value);
                            if let Some(hi) = &mut precise {
                                hi[g] = encode16(value);
                            }
                        }
                    }
                }
            },
        );
    }
    Ok(BinnedSweep {
        data16,
        moment,
        az_bins: AZ_BINS,
        gate_count,
        data,
        first_gate_km,
        gate_interval_km,
        radar_lat,
        radar_lon,
        elevation_deg: sweep.elevation_angle_degrees().unwrap_or(0.0),
        value_min,
        value_max,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bin_trace_identity_preserves_public_archives_and_live_chunks_only() {
        for object in ["KDMX20261118_120000_V06", "KDMX20261118_120000_IEM.bz2",
            "KDMX/999/20261118-120000-003-I", "KTLX/1/20261118-000000-001-S",
            "KTLX/1/20261118-000000-053-E"] {
            assert!(public_display_object(object), "public radar identity rejected: {object}");
        }
        for private in ["/home/user/private.bin", "C:\\private\\scan.bin", "../KDMX20261118_120000_V06",
            "https://bucket/KDMX/999/20261118-120000-003-I", "KDMX/999/20261118-120000-003-I?secret=1",
            "KDMX/999/private.txt", "KDMX/1000/20261118-120000-003-I",
            "KDMX/999/20261118-120000-003-I/private", "KDMX/999/20269999-120000-003-I",
            "KDMX/999/20261118-120000-003-X", "éééé/path", "20261118-120000-003-I"] {
            assert!(!public_display_object(private), "non-public identity accepted: {private}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn corrupt_volume_cache_refetches_once_then_reuses_the_repaired_file() {
        let root = std::env::temp_dir().join(format!("hookecho-volume-repair-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let name = "KDMX20261104_120000_V06";
        let path = root.join(name);
        let fixture = include_bytes!("../tests/data/kdmx-one-sweep.bin");
        std::fs::write(&path, b"AR2V").unwrap();
        let downloads = std::sync::atomic::AtomicUsize::new(0);
        let scan = load_scan(name, Some(path.clone()), |_| {}, async {
            downloads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(fixture.to_vec())
        }).await.unwrap();
        assert!(!scan.sweeps().is_empty());
        assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        // A complete header without records decodes structurally, but is not usable radar.
        std::fs::write(&path, &fixture[..24]).unwrap();
        load_scan(name, Some(path.clone()), |_| {}, async {
            downloads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(fixture.to_vec())
        }).await.unwrap();
        assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        let cached = load_scan(name, Some(path.clone()), |_| {}, async { panic!("a valid cache hit refetched") }).await.unwrap();
        assert_eq!(scan_gate_bytes(&cached), scan_gate_bytes(&scan));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn failed_downloads_do_not_poison_cache_and_disk_failures_preserve_valid_scans() {
        let root = std::env::temp_dir().join(format!("hookecho-volume-failure-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let name = "KDMX20261104_120000_V06";
        let path = root.join(name);
        let result = load_scan(name, Some(path.clone()), |_| {}, async { Ok(b"AR2V".to_vec()) }).await;
        assert!(result.is_err());
        assert!(!path.exists(), "invalid new bytes must never become a cache hit");
        std::fs::write(root.join("blocked"), b"not a directory").unwrap();
        let result = load_scan(name, Some(root.join("blocked").join(name)), |_| {}, async {
            Ok(include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec())
        }).await.unwrap();
        assert!(!result.sweeps().is_empty(), "disk cache failure must not lose downloaded weather");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    #[ignore = "requires the live IEM radar feed"]
    async fn iem_recent_volume_decodes() {
        let mut ids = latest_identifiers_from("KTLX", 2, Level2Provider::Iem).await.unwrap();
        let id = ids.pop().unwrap(); // Avoid the newest file while it may still be arriving.
        let scan = download_scan(id, None).await.unwrap();
        assert_eq!(scan.site().unwrap().identifier_string(), "KTLX");
        assert!(!scan.sweeps().is_empty());
        assert!(scan_gate_bytes(&scan) > 0);
    }

    #[test]
    fn iem_catalogue_validates_names_and_preserves_source_identity() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 10, 31).unwrap();
        let ids = parse_iem_listing("KTLX", concat!(
            "42 KTLX_20261031_193030.bz2\n",
            "43 KTLX_20261031_191524.bz2\n",
            "43 KTLX_20261031_191524.bz2\n",
            "42 KTLX_20261030_193030.bz2\n",
            "42 KDMX_20261031_193030.bz2\n",
            "42 ../KTLX_20261031_193030.bz2\n",
            "42 KTLX_20260230_193030.bz2\n",
            "42 KTLX_20261031_253030.bz2\n",
            "0 KTLX_20261031_192030.bz2\n",
            "42 KTLX_20261031_193030.bz2 extra\n",
            "invalid KTLX_20261031_193030.bz2\n",
        ), date);
        assert_eq!(ids.iter().map(Identifier::name).collect::<Vec<_>>(), [
            "KTLX20261031_191524_IEM.bz2", "KTLX20261031_193030_IEM.bz2"
        ]);
        assert_eq!(ids[0].site(), Some("KTLX"));
        assert_eq!(ids[0].date_time().unwrap().date_naive(), date);
        assert_eq!(iem_volume_url(ids[0].name()).unwrap().unwrap(),
            "https://mesonet-nexrad.agron.iastate.edu/level2/raw/KTLX/KTLX_20261031_191524.bz2");
        assert!(iem_volume_url("KTLX20261031_191524_V06").unwrap().is_none());
        for invalid in ["../KTLX20261031_191524_IEM.bz2", "KTLX20260230_191524_IEM.bz2",
            "KTLX20261031_251524_IEM.bz2", "KTLX20261031_191524_IEM.bz2/../x",
            "éé20261031_191524_IEM.bz2"] {
            assert!(iem_volume_url(invalid).is_err(), "{invalid}");
        }
        assert!(iem_identifier("../x", "../x_20261031_191524.bz2").is_none());
    }

    #[tokio::test]
    async fn iem_catalogue_cache_is_separate_from_s3() {
        let day = chrono::Utc::now().date_naive();
        let name = format!("KZZZ{}_120000", day.format("%Y%m%d"));
        let aws = Identifier::new(format!("{name}_V06"));
        let iem = Identifier::new(format!("{name}_IEM.bz2"));
        {
            let mut cache = DAY_LIST_CACHE.get_or_init(Default::default).lock().unwrap();
            cache.insert((Level2Provider::S3, "KZZZ".into(), day),
                (crate::clock::Instant::now(), vec![aws.clone()]));
            cache.insert((Level2Provider::Iem, "KZZZ".into(), day),
                (crate::clock::Instant::now(), vec![iem.clone()]));
        }
        assert_eq!(latest_identifiers("KZZZ", 1).await.unwrap()[0].name(), aws.name());
        assert_eq!(latest_identifiers_from("KZZZ", 1, Level2Provider::Iem).await.unwrap()[0].name(), iem.name());
        assert_ne!(aws.name(), iem.name(), "disk and decoded caches use these identifiers");
        let mut cache = DAY_LIST_CACHE.get().unwrap().lock().unwrap();
        cache.remove(&(Level2Provider::S3, "KZZZ".into(), day));
        cache.remove(&(Level2Provider::Iem, "KZZZ".into(), day));
    }

    use nexrad_model::data::{MomentData, Radial};

    /// The bucket carries a metadata-message sidecar next to the volumes. It parses as an
    /// identifier and sorts in among them, so nothing downstream notices it is not a volume.
    /// A sweep sampled at a point built from a known azimuth and range must hand back that
    /// azimuth, that range, and the value written into that gate. This is the whole inspector:
    /// if the inverse mapping is off, every number it shows is off with it.
    #[test]
    fn sampling_a_gate_inverts_the_binning() {
        let (az_bins, gate_count) = (720, 200);
        let mut sweep = BinnedSweep {
            data16: None,
            moment: Moment::Reflectivity,
            az_bins,
            gate_count,
            data: vec![0u8; az_bins * gate_count],
            first_gate_km: 0.0,
            gate_interval_km: 0.25,
            radar_lat: 35.0,
            radar_lon: -97.0,
            elevation_deg: 0.5,
            value_min: -32.0,
            value_max: 95.0,
        };
        // Write a known value into one gate: azimuth bin 180 (= 90 deg, due east), gate 100.
        let (want_az, want_gate) = (90.0_f64, 100usize);
        let code = 200u8;
        sweep.data[(want_az / 360.0 * az_bins as f64) as usize * gate_count + want_gate] = code;

        // Where is that gate on the ground? Slant range of its centre, converted back to ground.
        let slant = (want_gate as f64 + 0.5) * 0.25;
        let ground = crate::xsection::ground_from_slant_km(slant, 0.5);
        let (lon, lat) = destination(-97.0, 35.0, want_az, ground);

        let got = sweep
            .sample_at(lon, lat)
            .expect("point is inside the sweep");
        assert_eq!(got.gate, want_gate, "gate index");
        assert!(
            (got.azimuth_deg as f64 - want_az).abs() < 0.5,
            "azimuth {got:?}"
        );
        let want_value = -32.0 + (code - 2) as f32 / 253.0 * (95.0 - -32.0);
        assert!(
            (got.value.unwrap() - want_value).abs() < 0.01,
            "value {got:?}"
        );
    }

    #[test]
    fn native_sampling_preserves_the_radars_value_and_gate_metadata() {
        let scan = nexrad_data::volume::File::new(
            include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec(),
        )
        .scan()
        .expect("fixture decodes");
        let radial = &scan.sweeps()[0].radials()[100];
        let data = radial.reflectivity().expect("fixture has reflectivity");
        let (gate, expected) = data
            .iter()
            .enumerate()
            .find_map(|(gate, value)| match value {
                MomentValue::Value(value) => Some((gate, value)),
                _ => None,
            })
            .expect("fixture has a measured gate");
        let slant = data.first_gate_range_km() + (gate as f64 + 0.5) * data.gate_interval_km();
        let ground = crate::xsection::ground_from_slant_km(
            slant,
            scan.sweeps()[0].elevation_angle_degrees().unwrap() as f64,
        );
        let site = scan.site().unwrap();
        let (lon, lat) = destination(
            site.longitude() as f64,
            site.latitude() as f64,
            radial.azimuth_angle_degrees() as f64,
            ground,
        );
        let sample = sample_native(&scan, Moment::Reflectivity, 0, lon, lat).unwrap();
        assert_eq!(sample.value, Some(expected));
        assert_eq!(sample.gate, gate);
        assert!((sample.gate_spacing_km as f64 - data.gate_interval_km()).abs() < 1e-6);
        assert!((sample.slant_range_km as f64 - slant).abs() < data.gate_interval_km());
        assert!(sample.beam_height_ft > 0.0);
    }

    #[test]
    fn native_sampling_respects_ray_coverage_and_wraps_north() {
        let make_scan = |centers: &[f32], width: f32| {
            let radials = centers.iter().enumerate().map(|(index, &center)| {
                Radial::new(
                    1_000, index as u16, center, width,
                    nexrad_model::data::RadialStatus::ScanStart, 1, 0.5,
                    Some(MomentData::from_fixed_point(
                        1, 2125, 250, 8, 2.0, 66.0, vec![106u8],
                    )),
                    None, None, None, None, None, None,
                )
            }).collect();
            Scan::with_site(
                nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0),
                minimal_vcp(), vec![Sweep::new(1, radials)],
            )
        };
        let sample = |scan: &Scan, bearing| {
            let site = scan.site().unwrap();
            let (lon, lat) = destination(
                site.longitude() as f64, site.latitude() as f64, bearing, 2.25,
            );
            sample_native(scan, Moment::Reflectivity, 0, lon, lat)
        };

        let partial = make_scan(&[0.0, 0.5], 0.5);
        for bearing in [359.8, 0.0, 0.25, 0.5, 0.75] {
            assert!(sample(&partial, bearing).is_some(), "{bearing}");
        }
        for bearing in [359.7, 0.8, 90.0, 180.0] {
            assert!(sample(&partial, bearing).is_none(), "{bearing}");
        }
        let one_degree = make_scan(&[90.0], 1.0);
        for bearing in [89.5, 90.0, 90.5] {
            assert!(sample(&one_degree, bearing).is_some(), "{bearing}");
        }
        for bearing in [89.49, 90.51] {
            assert!(sample(&one_degree, bearing).is_none(), "{bearing}");
        }
        for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(sample(&make_scan(&[0.0], width), 0.0).is_none());
        }
        assert!(sample(&make_scan(&[f32::NAN], 0.5), 0.0).is_none());
        for (lon, lat) in [(f64::NAN, 35.35), (-97.28, f64::INFINITY)] {
            assert!(sample_native(&partial, Moment::Reflectivity, 0, lon, lat).is_none());
        }
    }

    #[test]
    fn native_moment_pairs_are_bounded_and_fitted() {
        let scan = nexrad_data::volume::File::new(
            include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec(),
        )
        .scan()
        .expect("fixture decodes");
        let pairs = moment_pairs_in_box(
            &scan,
            0,
            Moment::Reflectivity,
            Moment::CorrelationCoefficient,
            [-180.0, -90.0],
            [180.0, 90.0],
        )
        .expect("fixture has paired dual-pol gates");
        assert!((2..=20_000).contains(&pairs.points.len()));
        assert!(pairs
            .points
            .iter()
            .all(|point| point.iter().all(|v| v.is_finite())));
        assert!((-1.0..=1.0).contains(&pairs.pearson_r));
        assert!(pairs.slope.is_finite() && pairs.intercept.is_finite());
    }

    #[test]
    fn native_time_series_is_chronological_and_deduplicated() {
        let scan = nexrad_data::volume::File::new(
            include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec(),
        )
        .scan()
        .expect("fixture decodes");
        let radial = &scan.sweeps()[0].radials()[100];
        let data = radial.reflectivity().expect("fixture has reflectivity");
        let gate = data
            .iter()
            .position(|value| matches!(value, MomentValue::Value(_)))
            .expect("fixture has a measured gate");
        let slant = data.first_gate_range_km() + (gate as f64 + 0.5) * data.gate_interval_km();
        let ground = crate::xsection::ground_from_slant_km(
            slant,
            scan.sweeps()[0].elevation_angle_degrees().unwrap() as f64,
        );
        let site = scan.site().unwrap();
        let (lon, lat) = destination(
            site.longitude() as f64,
            site.latitude() as f64,
            radial.azimuth_angle_degrees() as f64,
            ground,
        );
        let samples = native_time_series(
            [&scan, &scan],
            Moment::Reflectivity,
            0,
            lon,
            lat,
        );
        assert_eq!(samples.len(), 1);
        assert!(samples[0].value.is_finite());
    }

    /// The two sentinel codes are not values, and must not be reported as one.
    #[test]
    fn below_threshold_and_range_folded_are_not_values() {
        let mut sweep = BinnedSweep {
            data16: None,
            moment: Moment::Velocity,
            az_bins: 720,
            gate_count: 10,
            data: vec![0u8; 720 * 10],
            first_gate_km: 0.0,
            gate_interval_km: 1.0,
            radar_lat: 35.0,
            radar_lon: -97.0,
            elevation_deg: 0.5,
            value_min: -127.0,
            value_max: 127.0,
        };
        sweep.data[1] = 1; // range folded, due north, gate 1
        let (lon, lat) = destination(-97.0, 35.0, 0.0, 1.5);
        let got = sweep.sample_at(lon, lat).unwrap();
        assert!(got.folded && got.value.is_none());

        let (lon, lat) = destination(-97.0, 35.0, 0.0, 3.5);
        let got = sweep.sample_at(lon, lat).unwrap();
        assert!(
            !got.folded && got.value.is_none(),
            "below threshold is not folded"
        );
    }

    /// Past the last gate there is no reading — not a clamped one at the edge of the sweep.
    #[test]
    fn a_point_beyond_the_last_gate_has_no_sample() {
        let sweep = BinnedSweep {
            data16: None,
            moment: Moment::Reflectivity,
            az_bins: 720,
            gate_count: 10,
            data: vec![9u8; 720 * 10],
            first_gate_km: 0.0,
            gate_interval_km: 1.0,
            radar_lat: 35.0,
            radar_lon: -97.0,
            elevation_deg: 0.5,
            value_min: -32.0,
            value_max: 95.0,
        };
        let (lon, lat) = destination(-97.0, 35.0, 45.0, 400.0);
        assert!(sweep.sample_at(lon, lat).is_none());
    }

    /// Walk `km` from a point along `bearing`, for placing test points at a known gate.
    fn destination(lon: f64, lat: f64, bearing_deg: f64, km: f64) -> (f64, f64) {
        let r = 6371.0088_f64;
        let (b, d) = (bearing_deg.to_radians(), km / r);
        let (p0, l0) = (lat.to_radians(), lon.to_radians());
        let p = (p0.sin() * d.cos() + p0.cos() * d.sin() * b.cos()).asin();
        let l = l0 + (b.sin() * d.sin() * p0.cos()).atan2(d.cos() - p0.sin() * p.sin());
        (l.to_degrees(), p.to_degrees())
    }

    #[tokio::test]
    async fn optional_archive_day_failure_preserves_available_volumes() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let newest = "KTLX20261130_000100_V06";
        let older = "KTLX20261129_235800_V06";
        let result = recent_identifiers(today, 2, |day| std::future::ready(
            if day == today { Ok(vec![Identifier::new(newest.into())]) }
            else { Err(anyhow::anyhow!("previous day unavailable")) }
        )).await.unwrap();
        assert_eq!(result.iter().map(Identifier::name).collect::<Vec<_>>(), [newest]);
        let result = recent_identifiers(today, 2, |day| std::future::ready(
            if day == today { Ok(Vec::new()) } else { Ok(vec![Identifier::new(older.into())]) }
        )).await.unwrap();
        assert_eq!(result.iter().map(Identifier::name).collect::<Vec<_>>(), [older]);
        assert!(recent_identifiers(today, 2, |_| std::future::ready(Err(anyhow::anyhow!("unavailable")))).await.is_err());
    }

    #[test]
    fn a_metadata_sidecar_is_not_a_volume() {
        assert!(is_volume(&Identifier::new("KTLH20260819_101257_V06".into())));
        assert!(!is_volume(&Identifier::new("KTLH20260819_095548_V06_MDM".into())));
        assert!(!is_volume(&Identifier::new("KTLX20261131_000000_V06".into())));
        // The newest object for a site whose feed had stopped was the sidecar, so "latest"
        // resolved to 09:55 while the last real volume was 10:12.
        let newest = ["KTLH20260819_095548_V06_MDM", "KTLH20260819_101257_V06"]
            .into_iter()
            .filter(|n| is_volume(&Identifier::new((*n).into())))
            .max();
        assert_eq!(newest, Some("KTLH20260819_101257_V06"));
    }

    /// Just after 00Z the current UTC day holds only a volume or two, which is not a loop. The
    /// missing minutes are at the end of yesterday, so they get borrowed — but only as many as
    /// are needed, and only ever in front.
    #[test]
    fn short_day_borrows_the_previous_evening() {
        let ids = |names: &[&str]| -> Vec<Identifier> {
            names
                .iter()
                .map(|n| Identifier::new(n.to_string()))
                .collect()
        };
        let older = ids(&["a1", "a2", "a3", "a4"]);
        let today = ids(&["b1", "b2"]);

        let merged = with_previous_tail(older.clone(), today.clone(), 4);
        let names: Vec<&str> = merged.iter().map(|i| i.name()).collect();
        assert_eq!(
            names,
            ["a3", "a4", "b1", "b2"],
            "newest of yesterday, then today"
        );

        // Enough frames already: yesterday contributes nothing.
        let merged = with_previous_tail(older, today, 2);
        let names: Vec<&str> = merged.iter().map(|i| i.name()).collect();
        assert_eq!(names, ["b1", "b2"]);
    }

    /// A truncated download shorter than the 24-byte volume header must return an error rather
    /// than panic inside the decoder (found by fuzzing).
    #[test]
    fn a_volume_too_short_to_be_one_is_an_error_not_a_panic() {
        assert!(decode_volume(Vec::new()).is_err());
        assert!(decode_volume(vec![0u8; 23]).is_err());
        assert!(decode_volume(b"AR2V0006.".to_vec()).is_err());
    }

    #[test]
    fn zero_gate_radials_return_an_error_before_chunking() {
        let data = MomentData::from_fixed_point(0, 2125, 250, 8, 2.0, 66.0, vec![]);
        let radial = Radial::new(0, 1, 0.0, 0.5, nexrad_model::data::RadialStatus::ScanStart, 1, 0.5,
            Some(data), None, None, None, None, None, None);
        let sweep = Sweep::new(1, vec![radial]);
        assert!(bin_sweep(&sweep, Moment::Reflectivity, 35.33, -97.28).is_err());
    }

    #[test]
    fn byte_lookup_matches_native_decoding_across_mixed_radials() {
        let radial = |angle: f32, bits, scale, offset| {
            let bytes = if bits == 8 {
                (0..=255).collect()
            } else {
                (0..=255u16).flat_map(u16::to_be_bytes).collect()
            };
            let moment = MomentData::from_fixed_point(256, 2125, 250, bits, scale, offset, bytes);
            Radial::new(0, 1, angle, 0.5, nexrad_model::data::RadialStatus::ScanStart, 1, 0.5,
                Some(moment), None, None, None, None, None, None)
        };
        for (scale, offset) in [(2.0, 66.0), (0.0, 0.0)] {
            let sweep = Sweep::new(1, vec![
                radial(0.0, 8, scale, offset),
                radial(0.5, 16, scale, offset),
                radial(1.0, 8, 3.5, 18.0),
                radial(1.5, 16, 3.5, 18.0),
            ]);
            let grid = bin_sweep(&sweep, Moment::Reflectivity, 35.33, -97.28).unwrap();
            assert_eq!(&grid.data[..256], &grid.data[256..512]);
            assert_eq!(&grid.data[512..768], &grid.data[768..1024]);
            assert_ne!(&grid.data[..256], &grid.data[512..768]);
            let precise = bin_sweep_display(&sweep, Moment::Reflectivity, 35.33, -97.28, false, true).unwrap();
            assert_eq!(precise.data, grid.data);
            let hi = precise.data16.unwrap();
            for (i, ray) in sweep.radials().iter().enumerate() {
                let expected: Vec<_> = ray.reflectivity().unwrap().iter().map(|gate| match gate {
                    MomentValue::BelowThreshold => 0,
                    MomentValue::RangeFolded => 1,
                    MomentValue::Value(v) => encode_display16(v, grid.value_min, grid.value_max),
                }).collect();
                assert_eq!(&hi[i * 256..(i + 1) * 256], expected);
            }
        }
    }

    #[test]
    fn streamed_kdp_keeps_overlaps_and_gaps_local_to_each_radial() {
        let radial = |angle, gates: [u16; 12]| {
            let bytes = gates.into_iter().flat_map(u16::to_be_bytes).collect();
            let phase = MomentData::from_fixed_point(12, 2125, 250, 16, 1.0, 0.0, bytes);
            Radial::new(0, 1, angle, 0.5, nexrad_model::data::RadialStatus::ScanStart, 1, 0.5,
                None, None, None, None, Some(phase), None, None)
        };
        let sweep = Sweep::new(1, vec![
            radial(0.0, [354,355,356,357,358,359,0,1,4,3,4,5]),
            // The second ray repairs the ninth gate but its non-measurements must
            // leave the other gates intact, including the wrap across a gap.
            radial(0.0, [0,1,0,1,0,1,0,1,2,0,1,0]),
            radial(0.5, [0,1,0,1,0,1,0,1,0,1,0,1]),
            radial(1.5, [20; 12]),
        ]);
        let moment = Moment::SpecificDifferentialPhase;
        let grid = bin_sweep_display(&sweep, moment, 35.33, -97.28, false, true).unwrap();
        assert_eq!(grid.data, bin_sweep(&sweep, moment, 35.33, -97.28).unwrap().data);
        let hi = grid.data16.unwrap();
        for (index, &code) in hi.iter().enumerate() {
            let expected = match index {
                4..=7 => Some(2.0),
                40..=43 => Some(0.0),
                _ => None,
            };
            assert_eq!(code, expected.map_or(0, |v| encode_display16(v, -2.0, 8.0)));
            assert_eq!(grid.data[index], expected.map_or(0, |v| 2 + ((v + 2.0) / 10.0 * 253.0) as u8));
        }
    }

    #[test]
    fn precise_display_preserves_sub_byte_values_and_classifications() {
        let raw = vec![0, 1, 107, 108];
        let moment = MomentData::from_fixed_point(4, 2125, 250, 8, 4.0, 66.0, raw);
        let radial = Radial::new(0, 90, 90.0, 0.5,
            nexrad_model::data::RadialStatus::ScanStart, 1, 0.5,
            Some(moment), None, None, None, None, None, None);
        let sweep = Sweep::new(1, vec![radial]);
        let legacy = bin_sweep(&sweep, Moment::Reflectivity, 35.33, -97.28).unwrap();
        let precise = bin_sweep_display(&sweep, Moment::Reflectivity, 35.33, -97.28, false, true).unwrap();
        let row = 180 * 4;
        assert!(legacy.data16.is_none());
        assert_eq!(legacy.data, precise.data);
        assert_eq!(legacy.data[row + 2], legacy.data[row + 3]);
        let values = precise.data16.unwrap();
        assert_eq!(&values[row..row + 2], &[0, 1]);
        assert_ne!(values[row + 2], values[row + 3]);
        for (code, value) in [(values[row + 2], 10.25), (values[row + 3], 10.5)] {
            let recovered = -32.0 + (code as f32 - 2.0) / 65533.0 * 127.0;
            assert!((recovered - value).abs() < 0.001);
        }
        assert_eq!(encode_display16(f32::NAN, -32.0, 95.0), 0);
    }

    // Build a one-radial sweep with a known reflectivity ramp and confirm binning
    // places it in the right azimuth row and normalizes values as documented.
    #[test]
    fn bins_reflectivity_into_correct_azimuth_row() {
        // 3 gates: below-threshold, range-folded, then a numeric 20 dBZ value.
        // from_fixed_point stores raw u8 and decodes as (raw - offset)/scale.
        // Pick scale/offset so raw 2..? map cleanly: value = (raw - offset)/scale.
        // offset=66, scale=2 -> raw=106 => (106-66)/2 = 20 dBZ.
        let raw = vec![0u8, 1u8, 106u8];
        let moment = MomentData::from_fixed_point(3, 2125, 250, 8, 2.0, 66.0, raw);
        let radial = Radial::new(
            0,    // collection_timestamp
            90,   // azimuth_number
            90.0, // azimuth_angle_degrees -> bin 180
            0.5,  // azimuth_spacing_degrees
            nexrad_model::data::RadialStatus::ScanStart,
            1,   // elevation_number
            0.5, // elevation_angle_degrees
            Some(moment),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let sweep = Sweep::new(1, vec![radial]);
        let binned = bin_sweep(&sweep, Moment::Reflectivity, 35.33, -97.28).unwrap();

        assert_eq!(binned.az_bins, 720);
        assert_eq!(binned.gate_count, 3);
        let row = 180 * 3; // az 90deg -> bin 180
        assert_eq!(binned.data[row], 0, "below threshold -> 0");
        assert_eq!(binned.data[row + 1], 1, "range folded -> 1");
        // 20 dBZ in range [-32, 95]: t = (20+32)/127 = 0.409 -> 2 + 0.409*253 = 105
        let expected = 2 + (((20.0f32 + 32.0) / 127.0) * 253.0) as u8;
        assert_eq!(binned.data[row + 2], expected, "20 dBZ normalization");
    }

    /// A 1-degree sweep (ODIM, and legacy WSR-88D cuts) must fill all 720 bins, not every other
    /// one. Half-empty azimuth rows drew DWD volumes as a spiral of stripes.
    #[test]
    fn one_degree_radials_leave_no_empty_azimuth_rows() {
        let radials = (0..360)
            .map(|i| {
                let raw = vec![106u8];
                let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, raw);
                Radial::new(
                    0,
                    i as u16,
                    (i as f32 + 0.5) * 1.0,
                    1.0,
                    nexrad_model::data::RadialStatus::ScanStart,
                    1,
                    0.5,
                    Some(data),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            })
            .collect();
        let binned =
            bin_sweep(&Sweep::new(1, radials), Moment::Reflectivity, 35.33, -97.28).unwrap();
        assert_eq!(binned.gate_count, 1);
        let empty = binned.data.iter().filter(|&&c| c == 0).count();
        assert_eq!(empty, 0, "every azimuth bin should carry the 20 dBZ value");
    }

    // A radial carrying only the given moment (others None).
    fn radial_with_at(moment: Moment, elevation: f32, collected_at: i64) -> Radial {
        radial_with_at_az(moment, elevation, collected_at, 0, 1)
    }

    fn radial_with_at_az(
        moment: Moment,
        elevation: f32,
        collected_at: i64,
        azimuth: u16,
        number: u8,
    ) -> Radial {
        let raw = vec![106u8];
        let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, raw);
        let (refl, vel) = match moment {
            Moment::Reflectivity => (Some(data), None),
            Moment::Velocity => (None, Some(data)),
            _ => (Some(data), None),
        };
        Radial::new(
            collected_at,
            azimuth,
            azimuth as f32 * 0.5,
            0.5,
            nexrad_model::data::RadialStatus::ScanStart,
            number,
            elevation,
            refl,
            vel,
            None,
            None,
            None,
            None,
            None,
        )
    }

    #[test]
    fn display_worker_retains_all_products_and_precision_without_unrelated_gates() {
        let ray = |n| MomentData::from_fixed_point(256, 2125, 250, 8, 2.0, 66.0,
            (0..=255u8).map(|b| b.wrapping_add(n)).collect());
        let phase = MomentData::from_fixed_point(256, 2125, 250, 16, 2.0, 0.0,
            (0..256u16).flat_map(u16::to_be_bytes).collect());
        let combined = Radial::new(
            10_000, 10, 5.0, 0.5, nexrad_model::data::RadialStatus::ScanStart, 1, 0.48,
            Some(ray(0)), Some(ray(1)), Some(ray(2)), Some(ray(3)), Some(phase), Some(ray(4)), None,
        ).with_nyquist_velocity_mps(Some(25.0));
        let sweep = Sweep::new(1, vec![
            combined,
            radial_with_at(Moment::Reflectivity, 0.52, 9_000),
        ]);
        let original_len = postcard::to_allocvec(&sweep).unwrap().len();
        for moment in Moment::ALL {
            let wire = postcard::to_allocvec(&display_sweep(&sweep, moment)).unwrap();
            assert!(wire.len() < original_len / 2);
            let decoded: Sweep = postcard::from_bytes(&wire).unwrap();
            assert_eq!(decoded.radials().len(), 2);
            for (before, after) in sweep.radials().iter().zip(decoded.radials()) {
                assert_eq!(before.collection_timestamp(), after.collection_timestamp());
                assert_eq!(moment.select(before), moment.select(after));
                assert_eq!(before.nyquist_velocity_mps(), after.nyquist_velocity_mps());
            }
            for precision in [false, true] {
                let bin = |cut| bin_sweep_display(cut, moment, 41.0, -93.0, false, precision).unwrap();
                let expected = bin(&sweep);
                let actual = bin(&decoded);
                assert_eq!(expected.elevation_deg, actual.elevation_deg);
                assert!(expected.data == actual.data, "{moment:?} changed");
                assert!(expected.data16 == actual.data16, "{moment:?} lost precision");
            }
        }
    }

    #[test]
    fn rotation_requires_the_selected_velocity_cut_to_finish_without_retained_rays() {
        let finished = |n, t| Radial::new(
            t, 1, 0.25, 0.5, nexrad_model::data::RadialStatus::ElevationEnd, n, 0.5,
            None, Some(MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![106u8])),
            None, None, None, None, None,
        );
        let old = Sweep::new(1, vec![finished(1, 1000)]);
        let new = Sweep::new(2, vec![radial_with_at_az(Moment::Velocity, 0.5, 2000, 0, 2)]);
        let scan = Scan::new(minimal_vcp(), vec![old, new]);
        assert!(complete_velocity_cut(&scan, 0, Some(1000)));
        assert!(!complete_velocity_cut(&scan, 0, None));
        let mixed = Sweep::new(2, vec![finished(1, 1000), finished(2, 2000)]);
        assert!(!complete_velocity_cut(&Scan::new(minimal_vcp(), vec![mixed]), 0, None));
    }

    #[test]
    fn sweep_nyquist_requires_consistent_metadata_only_on_velocity_radials() {
        let velocity = radial_with_at(Moment::Velocity, 0.5, 1_000);
        let known = velocity.clone().with_nyquist_velocity_mps(Some(25.0));
        let different = velocity.clone().with_nyquist_velocity_mps(Some(20.0));
        let reflectivity = radial_with_at(Moment::Reflectivity, 0.5, 1_000);

        for other in [velocity, different] {
            for radials in [vec![known.clone(), other.clone()], vec![other, known.clone()]] {
                assert_eq!(sweep_nyquist_velocity(&Sweep::new(1, radials)), None,
                    "missing or mixed velocity metadata cannot support correction");
            }
        }
        assert_eq!(sweep_nyquist_velocity(&Sweep::new(1, vec![
            reflectivity.clone(),
            known.clone(),
            reflectivity.clone().with_nyquist_velocity_mps(Some(30.0)),
            known,
        ])), Some(25.0), "REF-only radials do not constrain Doppler metadata");
        assert_eq!(sweep_nyquist_velocity(&Sweep::new(1, vec![reflectivity])), None);
        assert_eq!(sweep_nyquist_velocity(&Sweep::new(1, vec![])), None);
    }

    #[test]
    fn raw_velocity_remains_available_when_correction_metadata_is_missing_or_mixed() {
        let missing = radial_with_at(Moment::Velocity, 0.5, 1_000);
        let known = missing.clone().with_nyquist_velocity_mps(Some(25.0));
        let mixed = missing.clone().with_nyquist_velocity_mps(Some(20.0));
        for sweep in [Sweep::new(1, vec![missing]), Sweep::new(1, vec![known, mixed])] {
            for precision in [false, true] {
                let raw = bin_sweep_display(&sweep, Moment::Velocity, 35.33, -97.28, false, precision)
                    .expect("raw velocity does not require Nyquist metadata");
                assert!(raw.data[0] >= 2, "raw measured gate stays visible");
                let error = bin_sweep_display(&sweep, Moment::Velocity, 35.33, -97.28, true, precision)
                    .expect_err("correction must not guess a Nyquist limit from observed gates");
                assert!(error.to_string().contains("missing or mixed instrument Nyquist"));
            }
        }
    }

    // The display regression and reference-key regression both mutate the single continuity
    // cache; serialize those tests without constraining production cache access.
    static DEALIAS_TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn correction_uses_instrument_nyquist_without_reversing_unfolded_velocity() {
        let _serial = DEALIAS_TEST_SERIAL.lock().unwrap();
        // The largest observed speed is 10 m/s, but the instrument limit is 25 m/s.
        // Inferring Nyquist=10 from these gates folds the final +10 into -10 to match
        // the larger inbound region. With the actual metadata all four values stay raw.
        let velocity = MomentData::from_fixed_point(
            4, 2125, 250, 8, 2.0, 129.0, vec![109, 109, 109, 149],
        );
        let radial = Radial::new(
            0, 1, 0.0, 0.5, nexrad_model::data::RadialStatus::ScanStart, 1, 0.5,
            None, Some(velocity), None, None, None, None, None,
        ).with_nyquist_velocity_mps(Some(25.0));
        let sweep = Sweep::new(1, vec![radial]);
        let corrected = bin_sweep_display(&sweep, Moment::Velocity, 36.0, -98.0, true, true)
            .unwrap();
        let precise = corrected.data16.as_ref().unwrap();
        for (code, expected) in precise[..4].iter().zip([-10.0, -10.0, -10.0, 10.0]) {
            assert!(*code >= 2);
            let actual = corrected.value_min + (*code as f32 - 2.0) / 65533.0
                * (corrected.value_max - corrected.value_min);
            assert!((actual - expected).abs() < 0.005, "{actual} should remain {expected} m/s");
        }
    }

    fn minimal_vcp() -> nexrad_model::data::VolumeCoveragePattern {
        use nexrad_model::data::{PulseWidth, VolumeCoveragePattern};
        VolumeCoveragePattern::new(
            212,
            0,
            0.5,
            PulseWidth::Short,
            false,
            0,
            false,
            0,
            false,
            false,
            0,
            false,
            false,
            Vec::new(),
        )
    }

    // Two sweeps at ~0.5deg: a reflectivity-only surveillance cut and a velocity-only
    // Doppler cut (the classic split cut). elevation_angles collapses them to one tilt,
    // and bin_scan for VEL must pick the Doppler cut, not error on the surveillance cut.
    #[test]
    fn bin_scan_picks_split_cut_sweep_carrying_moment() {
        let surveillance = Sweep::new(1, vec![radial_with_at(Moment::Reflectivity, 0.48, 1_000)]);
        let doppler = Sweep::new(1, vec![radial_with_at(Moment::Velocity, 0.52, 2_000)]);
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0);
        let scan = Scan::with_site(site, minimal_vcp(), vec![surveillance, doppler]);

        assert_eq!(
            elevation_angles(&scan),
            vec![0.48],
            "split cut collapses to one tilt"
        );
        let cuts = cut_chronology(&scan);
        assert!(!cut_has_moment(&scan, cuts[0], Moment::Velocity));
        assert!(cut_has_moment(&scan, cuts[1], Moment::Velocity));
        assert!(
            bin_scan(&scan, Moment::Velocity, 0).is_ok(),
            "VEL found on Doppler cut"
        );
        assert!(
            bin_scan(&scan, Moment::Reflectivity, 0).is_ok(),
            "REF found on surveillance cut"
        );
    }

    #[test]
    fn split_cut_reflectivity_uses_surveillance_even_when_doppler_also_sends_ref() {
        // The KFWS fixture contains only the Doppler half of a real VCP 12 split.
        // Its REF must still work by itself. Supply a matching surveillance pass
        // and check that both display and sampling switch to that pass for REF.
        let single = decode_volume(include_bytes!("../tests/data/kfws-velocity-sweep.bin").to_vec()).unwrap();
        let doppler = &single.sweeps()[0];
        let rain = Moment::Reflectivity;
        let wind = Moment::Velocity;
        let cut = cut_chronology(&single)[0];
        assert_eq!(cut.elevation_number, 2);
        assert!(cut_has_moment(&single, cut, rain));
        assert_eq!(observation_time_at(&single, rain, 0, None).unwrap().elevation_number, 2);

        let at = cut.started_at_ms - 500;
        let pair = |time| {
            let ray = Radial::new(
                time, 1, 0.25, 0.5, nexrad_model::data::RadialStatus::ElevationEnd, 1, 0.48,
                Some(MomentData::from_fixed_point(3, 2125, 250, 8, 2.0, 66.0, vec![123, 0, 1])),
                None, None, None, None, None, None,
            );
            Scan::with_site(
                nexrad_model::meta::Site::new(*b"KFWS", 32.573, -97.303, 212, 0),
                single.coverage_pattern().clone(),
                vec![doppler.clone(), Sweep::new(1, vec![ray])],
            )
        };
        let scan = pair(at);
        assert!(!cut_has_moment(&scan, cut, rain));
        assert!(cut_has_moment(&scan, cut, wind));
        assert_eq!(reflectivity_cut_end(&scan, 0.5, true), Some(at));
        assert_eq!(moment_cut_end(&scan, wind, 0.5, false), Some(cut.ended_at_ms));
        assert_eq!(observation_time_at(&scan, wind, 0, None).unwrap().elevation_number, 2);
        for limit in [None, Some(at), Some(cut.ended_at_ms)] {
            assert_eq!(observation_time_at(&scan, rain, 0, limit).unwrap().newest_radial_ms, at);
            let grid = bin_scan_opts_at(&scan, rain, 0, false, limit).unwrap();
            assert_eq!(&grid.data[..3], &[122, 0, 1], "retain actual gaps and folding");
            let sample = sample_native_at(&scan, rain, 0, -97.3029, 32.593, limit).unwrap();
            assert_eq!(sample.value, Some(28.5));
            assert_eq!(sample.collected_at.timestamp_millis(), at);
        }
        // Retained rays from an older volume and future observations cannot mask this cut.
        for time in [at - 300_000, cut.ended_at_ms + 10_000] {
            let scan = pair(time);
            assert!(cut_has_moment(&scan, cut, rain));
            assert_eq!(observation_time_at(&scan, rain, 0, Some(cut.ended_at_ms)).unwrap().elevation_number, 2);
        }
    }

    #[test]
    fn display_extent_uses_selected_moment_and_cut() {
        let reflectivity = Sweep::new(1, vec![radial_with_at(Moment::Reflectivity, 0.48, 1_000)]);
        let velocity = Sweep::new(2, vec![radial_with_at_az(Moment::Velocity, 0.52, 2_000, 0, 2)]);
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0);
        let scan = Scan::with_site(site, minimal_vcp(), vec![reflectivity, velocity]);
        assert_eq!(display_extent_km(&scan, Moment::Reflectivity, 0, Some(1_000)), Some(2.375));
        assert_eq!(display_extent_km(&scan, Moment::Velocity, 0, Some(1_000)), None);
        assert_eq!(display_extent_km(&scan, Moment::Velocity, 0, Some(2_000)), Some(2.375));
    }

    #[test]
    fn observation_time_matches_selected_moment_cut_and_retained_sectors() {
        let old = Sweep::new(1, vec![radial_with_at(Moment::Reflectivity, 0.48, 1_000)]);
        let velocity = Sweep::new(2, vec![radial_with_at_az(Moment::Velocity, 0.50, 2_000, 0, 2)]);
        let revisit = Sweep::new(3, vec![
            radial_with_at(Moment::Reflectivity, 0.48, 1_000),
            radial_with_at_az(Moment::Reflectivity, 0.52, 3_000, 1, 3),
        ]);
        let scan = Scan::new(minimal_vcp(), vec![old, velocity, revisit]);
        assert_eq!(observation_time_at(&scan, Moment::Reflectivity, 0, None), Some(ObservationTime {
            elevation_number: 3, oldest_radial_ms: 1_000, newest_radial_ms: 3_000,
        }));
        assert_eq!(observation_time_at(&scan, Moment::Velocity, 0, None), Some(ObservationTime {
            elevation_number: 2, oldest_radial_ms: 2_000, newest_radial_ms: 2_000,
        }));
        assert_eq!(observation_time_at(&scan, Moment::Reflectivity, 0, Some(1_000)).unwrap().newest_radial_ms, 1_000);
        assert!(observation_time_at(&scan, Moment::Velocity, 0, Some(1_000)).is_none());
        assert!(observation_time_at(&scan, Moment::Reflectivity, 1, None).is_none());
    }

    #[test]
    fn repeated_low_cut_uses_newest_matching_sweep_for_display_and_probe() {
        let old = Sweep::new(1, vec![radial_with_at(Moment::Reflectivity, 0.48, 1_000)]);
        let velocity = Sweep::new(2, vec![radial_with_at_az(Moment::Velocity, 0.50, 2_000, 0, 2)]);
        let new = Sweep::new(3, vec![radial_with_at_az(Moment::Reflectivity, 0.52, 3_000, 0, 3)]);
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0);
        let scan = Scan::with_site(site, minimal_vcp(), vec![old, velocity, new]);

        assert_eq!(elevation_angles(&scan).len(), 1);
        let new_cut = cut_chronology(&scan).into_iter().find(|cut| cut.elevation_number == 3).unwrap();
        assert!(cut_has_moment(&scan, new_cut, Moment::Reflectivity));
        assert!(!cut_has_moment(&scan, new_cut, Moment::Velocity));
        assert_eq!(
            selected_sweep(&scan, Moment::Reflectivity, 0)
                .unwrap()
                .elevation_number(),
            3
        );
        assert_eq!(
            selected_sweep(&scan, Moment::Velocity, 0)
                .unwrap()
                .elevation_number(),
            2
        );
        assert_eq!(
            bin_scan(&scan, Moment::Reflectivity, 0)
                .unwrap()
                .elevation_deg,
            0.52
        );
        let sample = sample_native(&scan, Moment::Reflectivity, 0, -97.28, 35.35).unwrap();
        assert_eq!(sample.collected_at.timestamp_millis(), 3_000);
        assert_eq!(
            bin_scan_opts_at(&scan, Moment::Reflectivity, 0, false, Some(1_000))
                .unwrap()
                .elevation_deg,
            0.48,
        );
        let old = sample_native_at(&scan, Moment::Reflectivity, 0, -97.28, 35.35, Some(1_000))
            .unwrap();
        assert_eq!(old.collected_at.timestamp_millis(), 1_000);
        assert!(bin_scan_opts_at(&scan, Moment::Reflectivity, 0, false, Some(999)).is_err());
    }

    #[test]
    fn a_cut_with_later_radials_is_not_visible_at_an_earlier_playhead() {
        let old = Sweep::new(1, vec![radial_with_at(Moment::Reflectivity, 0.5, 500)]);
        let future = Sweep::new(2, vec![
            radial_with_at_az(Moment::Reflectivity, 0.5, 1_000, 0, 2),
            radial_with_at_az(Moment::Velocity, 0.5, 3_000, 1, 2),
        ]);
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0);
        let scan = Scan::with_site(site, minimal_vcp(), vec![old, future]);
        let sample = sample_native_at(&scan, Moment::Reflectivity, 0, -97.28, 35.35, Some(2_000))
            .unwrap();
        assert_eq!(sample.collected_at.timestamp_millis(), 500);
    }

    #[test]
    fn scan_progress_distinguishes_current_older_and_missing_azimuths() {
        let sweep = Sweep::new(1, vec![
            radial_with_at_az(Moment::Reflectivity, 0.5, 1_000, 0, 1),
            radial_with_at_az(Moment::Reflectivity, 0.5, 3_000, 1, 1),
        ]);
        let scan = Scan::new(minimal_vcp(), vec![sweep]);
        let age = azimuth_age(&scan, Moment::Reflectivity, 0, 2_000).unwrap();
        assert_eq!(age[0], AzimuthAge::Older);
        assert_eq!(age[1], AzimuthAge::Current);
        assert_eq!(age[2], AzimuthAge::Missing);
        assert!(azimuth_age(&scan, Moment::Velocity, 0, 2_000).is_none());
    }

    /// The AWS archive reaches back to June 1991 — a decade earlier than the app used to claim.
    /// Those volumes are gzip files of legacy (pre-2008, pre-dual-pol) Type-1 messages, so this
    /// is really a test that the whole legacy path still decodes.
    #[tokio::test]
    #[ignore = "network"]
    async fn caches_a_volume_to_disk_and_reads_it_back() {
        let dir = std::env::temp_dir().join(format!("hookecho-vol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let day = chrono::NaiveDate::from_ymd_opt(2013, 5, 20).unwrap();
        let id = list_volumes("KTLX", day).await.unwrap().pop().unwrap();
        let name = id.name().to_string();

        let first = download_scan(id.clone(), Some(dir.clone())).await.unwrap();
        let path = dir.join("volumes").join(&name);
        assert!(path.exists(), "the raw volume lands on disk");

        // Second time through must decode the same scan from the file; unplug the network by
        // trusting the byte count — a re-download would have to write the same bytes anyway, so
        // the real check is that the cached path produces an identical scan.
        let second = download_scan(id, Some(dir.clone())).await.unwrap();
        assert_eq!(first.sweeps().len(), second.sweeps().len());
        assert_eq!(elevation_angles(&first), elevation_angles(&second));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn decodes_a_1990s_legacy_volume() {
        let day = chrono::NaiveDate::from_ymd_opt(1991, 6, 5).unwrap();
        let scan = download_latest_scan("KTLX", day)
            .await
            .expect("1991 volume");
        let tilts = elevation_angles(&scan);
        assert!(!tilts.is_empty(), "legacy volume has tilts");
        let have = available_moments(&scan);
        assert!(have[Moment::Reflectivity.index()], "legacy REF");
        // Dual-polarization did not exist yet; the UI hides those products via available_moments.
        assert!(
            !have[Moment::CorrelationCoefficient.index()],
            "no dual-pol in 1991"
        );
        assert!(bin_scan_opts(&scan, Moment::Reflectivity, 0, false).is_ok());
    }

    /// The continuity reference is only handed back for the same tilt of the same radar, moving
    /// forward in time, within the age limit. Every other case has to come back `None` — a
    /// reference from the wrong sweep is worse than no reference at all.
    #[test]
    fn a_dealias_reference_is_only_reused_for_the_next_pass_over_the_same_tilt() {
        let _serial = DEALIAS_TEST_SERIAL.lock().unwrap();
        let key = DealiasKey {
            lat_e2: 3_552,
            lon_e2: -9_727,
            elevation_number: 1,
            gate_count: 2,
            nyquist_bits: 25.0f32.to_bits(),
            first_gate_bits: 2.125f32.to_bits(),
            gate_interval_bits: 0.25f32.to_bits(),
        };
        let field = vec![Some(1.0), Some(2.0)];
        let field = std::sync::Arc::new(field);
        put_dealias_reference(key, 100_000, field.clone());

        assert_eq!(take_dealias_reference(&key, 400_000), Some(field.clone()));
        assert_eq!(take_dealias_reference(&key, 100_000), None, "same instant");
        assert_eq!(take_dealias_reference(&key, 50_000), None, "scrubbed back");
        assert_eq!(
            take_dealias_reference(&key, 100_000 + DEALIAS_REF_MAX_AGE_MS + 1),
            None,
            "too old to mean anything"
        );
        let other_tilt = DealiasKey {
            elevation_number: 2,
            ..key
        };
        assert_eq!(take_dealias_reference(&other_tilt, 400_000), None);
        let other_site = DealiasKey {
            lat_e2: 4_100,
            ..key
        };
        assert_eq!(take_dealias_reference(&other_site, 400_000), None);
        for incompatible in [
            DealiasKey { nyquist_bits: 20.0f32.to_bits(), ..key },
            DealiasKey { first_gate_bits: 1.875f32.to_bits(), ..key },
            DealiasKey { gate_interval_bits: 1.0f32.to_bits(), ..key },
            DealiasKey { gate_count: 3, ..key },
        ] {
            assert!(take_dealias_reference(&incompatible, 400_000).is_none(),
                "different Nyquist or gate geometry cannot reuse the continuity reference");
        }
        assert_eq!(take_dealias_reference(&key, 400_000), Some(field));
    }
}
