//! Point guidance for an explicitly requested model comparison. Preserve the original
//! hourly columns and their units so a saved case can be scored without refetching it.
use crate::global::{ensemble_distribution, exceedance_probability, EnsembleDistribution};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Time = DateTime<Utc>;
const SCHEMA: &str = "hookecho.point-ensembles.v1";
const ENDPOINT: &str = "https://ensemble-api.open-meteo.com/v1/ensemble";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    #[default]
    Gefs,
    Ifs,
    Aifs,
}

impl Model {
    pub const ALL: [Self; 3] = [Self::Gefs, Self::Ifs, Self::Aifs];

    pub fn name(self) -> &'static str {
        match self {
            Self::Gefs => "GEFS",
            Self::Ifs => "IFS",
            Self::Aifs => "AIFS",
        }
    }

    fn identifier(self) -> &'static str {
        match self {
            Self::Gefs => "ncep_gefs025",
            Self::Ifs => "ecmwf_ifs025_ensemble",
            Self::Aifs => "ecmwf_aifs025_ensemble",
        }
    }

    pub fn members(self) -> usize {
        if self == Self::Gefs {
            31
        } else {
            51
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quantity {
    #[default]
    Temperature,
    Precipitation(usize),
    Wind,
    Gusts,
}

impl Quantity {
    pub fn units(self) -> &'static str {
        match self {
            Self::Temperature => "°F",
            Self::Precipitation(_) => "in",
            Self::Wind | Self::Gusts => "mph",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Response {
    latitude: f64,
    longitude: f64,
    hourly_units: BTreeMap<String, String>,
    hourly: BTreeMap<String, Vec<Option<f64>>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    schema: String,
    request: String,
    pub lon: f64,
    pub lat: f64,
    pub received: Time,
    /// Latest fully published cycles reported around request time. The provider
    /// may stitch runs, so these are not per-hour initialization times.
    updates: BTreeMap<String, Time>,
    response: Response,
}

impl Snapshot {
    pub fn from_bytes(bytes: &[u8]) -> anyhow::Result<Self> {
        let data: Self = serde_json::from_slice(bytes)?;
        data.validate()?;
        Ok(data)
    }

    fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.schema == SCHEMA
                && self.request == request_url(self.lon, self.lat)
                && (-90.0..=90.0).contains(&self.lat)
                && (-180.0..=180.0).contains(&self.lon)
                && crate::verify::distance_km(
                    self.lon,
                    self.lat,
                    self.response.longitude,
                    self.response.latitude
                ) <= 80.,
            "Invalid ensemble case"
        );
        let time = self
            .response
            .hourly
            .get("time")
            .ok_or_else(|| anyhow::anyhow!("Missing timestamps"))?;
        anyhow::ensure!(
            (2..=169).contains(&time.len())
                && self
                    .response
                    .hourly_units
                    .get("time")
                    .is_some_and(|s| s == "unixtime")
                && self.response.hourly.values().all(|v| v.len() == time.len()),
            "Invalid ensemble time axis"
        );
        let mut previous = None;
        for &timestamp in time {
            let t = timestamp
                .and_then(|seconds| DateTime::from_timestamp(seconds as i64, 0))
                .ok_or_else(|| anyhow::anyhow!("Invalid timestamp"))?;
            let aligned = match previous {
                None => (t - self.received).abs() < Duration::hours(2),
                Some(before) => t - before == Duration::hours(1),
            };
            anyhow::ensure!(
                timestamp == Some(t.timestamp() as f64) && aligned,
                "Ensemble times must be hourly and start near the request time"
            );
            previous = Some(t);
        }
        anyhow::ensure!(
            Model::ALL.into_iter().any(|model| self
                .series(model, Quantity::Temperature)
                .iter()
                .flatten()
                .any(Option::is_some)),
            "No ensemble temperatures available"
        );
        Ok(())
    }

    pub fn update(&self, model: Model) -> Option<Time> {
        self.updates.get(model.identifier()).copied()
    }

    pub fn valid(&self, index: usize) -> Option<Time> {
        DateTime::from_timestamp(
            self.response
                .hourly
                .get("time")?
                .get(index)?
                .as_ref()
                .copied()? as i64,
            0,
        )
    }

    pub fn hours(&self) -> usize {
        self.response.hourly["time"].len()
    }

    fn column(&self, model: Model, member: usize, var: &str, unit: &str) -> Option<&[Option<f64>]> {
        let suffix = if member == 0 {
            String::new()
        } else {
            format!("_member{member:02}")
        };
        let key = format!("{var}{suffix}_{}", model.identifier());
        let units = self.response.hourly_units.get(&key)?;
        if units != unit && !(unit == "mph" && units == "mp/h") {
            return None;
        }
        Some(self.response.hourly.get(&key)?)
    }

    /// Member-major traces on one shared valid-time axis. A missing hour prevents
    /// aggregation, including for a member whose remaining precipitation is zero.
    pub fn series(&self, model: Model, quantity: Quantity) -> Vec<Vec<Option<f32>>> {
        (0..model.members())
            .map(|member| {
                let get = |var, units| self.column(model, member, var, units);
                let temp = get("temperature_2m", "°F");
                let precip = get("precipitation", "inch");
                let gust = get("wind_gusts_10m", "mph");
                let u = get("wind_u_component_10m", "mph");
                let v = get("wind_v_component_10m", "mph");
                (0..self.hours())
                    .map(|i| {
                        let value = match quantity {
                            Quantity::Temperature => temp?[i]?,
                            Quantity::Wind => u?[i]?.hypot(v?[i]?),
                            Quantity::Gusts => gust?[i]?,
                            Quantity::Precipitation(n @ (1 | 3 | 6 | 24)) => {
                                let start = i.checked_sub(n)?;
                                if self.valid(i)? - self.valid(start)? != Duration::hours(n as i64)
                                {
                                    return None;
                                }
                                precip?[start + 1..=i].iter().try_fold(0., |acc, &val| {
                                    Some(acc + val.filter(|v| *v >= 0.)?)
                                })?
                            }
                            Quantity::Precipitation(_) => return None,
                        };
                        let value = value as f32;
                        (value.is_finite() && (quantity == Quantity::Temperature || value >= 0.))
                            .then_some(value)
                    })
                    .collect()
            })
            .collect()
    }

    /// Meteorological direction from the vector mean. Never average degrees across north.
    pub fn wind_from(&self, model: Model, index: usize) -> Option<f32> {
        let (mut u, mut v, mut count) = (0., 0., 0.);
        for member in 0..model.members() {
            let get = |var| *self.column(model, member, var, "mph")?.get(index)?;
            if let (Some(a), Some(b)) = (get("wind_u_component_10m"), get("wind_v_component_10m")) {
                u += a;
                v += b;
                count += 1.;
            }
        }
        (count > 0. && u.hypot(v) >= 0.5 * count)
            .then(|| (-u).atan2(-v).to_degrees().rem_euclid(360.) as f32)
    }
}

pub fn summarize(
    traces: &[Vec<Option<f32>>],
    index: usize,
    threshold: f32,
) -> Option<(EnsembleDistribution, f32)> {
    let samples = traces.iter().map(|m| m.get(index).copied().flatten());
    Some((
        ensemble_distribution(samples.clone(), traces.len())?,
        exceedance_probability(samples, threshold)?.0,
    ))
}

async fn text(http: &reqwest::Client, url: &str) -> anyhow::Result<String> {
    Ok(http
        .get(crate::net::fetch_url(url))
        .timeout(crate::net::FEED_TIMEOUT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?)
}

async fn update(http: &reqwest::Client, model: Model) -> Option<(String, Time)> {
    let id = model.identifier();
    let data = text(
        http,
        &format!("https://api.open-meteo.com/data/{id}/static/meta.json"),
    )
    .await
    .ok()?;
    let value: serde_json::Value = serde_json::from_str(&data).ok()?;
    Some((
        id.into(),
        DateTime::from_timestamp(value.get("last_run_initialisation_time")?.as_i64()?, 0)?,
    ))
}

fn request_url(lon: f64, lat: f64) -> String {
    format!("{ENDPOINT}?latitude={lat:.4}&longitude={lon:.4}\
        &hourly=temperature_2m,precipitation,wind_u_component_10m,wind_v_component_10m,wind_gusts_10m\
        &models=gfs025,ecmwf_ifs025,ecmwf_aifs025&forecast_hours=169&timeformat=unixtime\
        &temperature_unit=fahrenheit&wind_speed_unit=mph&precipitation_unit=inch")
}

pub async fn fetch(http: &reqwest::Client, lon: f64, lat: f64) -> anyhow::Result<Snapshot> {
    let request = request_url(lon, lat);
    let (body, updates) = futures_util::join!(
        text(http, &request),
        futures_util::future::join_all(Model::ALL.map(|m| update(http, m)))
    );
    let body = body?;
    let snapshot = Snapshot {
        schema: SCHEMA.into(),
        request,
        lon,
        lat,
        received: Utc::now(),
        updates: updates.into_iter().flatten().collect(),
        response: serde_json::from_str(&body)?,
    };
    snapshot.validate()?;
    Ok(snapshot)
}

/// Single-case empirical CRPS and event Brier score. No skill estimate is implied.
pub fn scores(samples: &[f32], observed: f32, threshold: f32) -> Option<(f64, f64)> {
    if samples.len() < 2
        || !observed.is_finite()
        || !threshold.is_finite()
        || !samples.iter().all(|s| s.is_finite())
    {
        return None;
    }
    let n = samples.len() as f64;
    let p = samples.iter().filter(|&&s| s >= threshold).count() as f64 / n;
    let brier = (p - f64::from(observed >= threshold)).powi(2);
    let distance = samples
        .iter()
        .map(|&s| f64::from((s - observed).abs()))
        .sum::<f64>();
    let pair_distance = samples
        .iter()
        .flat_map(|&a| samples.iter().map(move |&b| f64::from((a - b).abs())))
        .sum::<f64>();
    Some((distance / n - pair_distance / (2. * n * n), brier))
}

#[derive(Debug, Serialize)]
pub struct Verification {
    pub temperature_f: f32,
    pub station: String,
    pub lon: f64,
    pub lat: f64,
    pub km: f64,
    pub at: Time,
    pub cutoff: Time,
}

fn nearest(
    observations: &[crate::metar::SurfaceOb],
    lon: f64,
    lat: f64,
    received: Time,
    valid: Time,
    cutoff: Time,
) -> Option<Verification> {
    observations
        .iter()
        .filter_map(|ob| {
            let at = DateTime::from_timestamp(ob.obs_time?, 0)?;
            let km = crate::verify::distance_km(lon, lat, ob.lon, ob.lat);
            let temperature_f = ob.temp_c? * 1.8 + 32.;
            (!ob.icao.is_empty()
                && at > received
                && at <= cutoff
                && (valid - at).abs() <= Duration::minutes(15)
                && km <= 25.
                && temperature_f.is_finite())
            .then(|| Verification {
                temperature_f,
                station: ob.icao.clone(),
                lon: ob.lon,
                lat: ob.lat,
                km,
                at,
                cutoff,
            })
        })
        .min_by(|a, b| {
            a.km.total_cmp(&b.km)
                .then((valid - a.at).abs().cmp(&(valid - b.at).abs()))
        })
}

pub async fn verify_temperature(
    http: &reqwest::Client,
    lon: f64,
    lat: f64,
    received: Time,
    valid: Time,
) -> anyhow::Result<Verification> {
    let cutoff = Utc::now();
    anyhow::ensure!(
        valid > received && valid <= cutoff,
        "Select an elapsed forecast hour"
    );
    let bounds = (
        (lat - 0.25).max(-90.),
        (lon - 0.5).max(-180.),
        (lat + 0.25).min(90.),
        (lon + 0.5).min(180.),
    );
    let through = cutoff.min(valid + Duration::minutes(15));
    let observations = crate::metar::fetch_bbox_at(http, bounds, through).await?;
    nearest(&observations, lon, lat, received, valid, cutoff)
        .ok_or_else(|| anyhow::anyhow!("No matching METAR within 25 km and 15 minutes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        let json = r#"{
            "latitude":32.75,"longitude":-96.75,
            "hourly_units":{"time":"unixtime","temperature_2m_ncep_gefs025":"°F","wind_u_component_10m_ncep_gefs025":"mp/h","wind_v_component_10m_ncep_gefs025":"mp/h","precipitation_ncep_gefs025":"inch","precipitation_member01_ncep_gefs025":"inch"},
            "hourly":{"time":[0,3600,7200,10800],"temperature_2m_ncep_gefs025":[60,61,62,63],"wind_u_component_10m_ncep_gefs025":[3,0,-3,null],"wind_v_component_10m_ncep_gefs025":[4,-5,0,5],"precipitation_ncep_gefs025":[1,0.1,0.2,0.3],"precipitation_member01_ncep_gefs025":[1,0.1,null,0.3]}
        }"#;
        Snapshot {
            schema: SCHEMA.into(),
            request: request_url(-96.8, 32.8),
            lon: -96.8,
            lat: 32.8,
            received: Time::from_timestamp(0, 0).unwrap(),
            updates: BTreeMap::new(),
            response: serde_json::from_str(json).unwrap(),
        }
    }

    #[test]
    fn missing_hours_invalidate_totals_and_calm_has_no_direction() {
        let mut snap = sample();
        snap.validate().unwrap();
        let precip = snap.series(Model::Gefs, Quantity::Precipitation(3));
        assert_eq!(precip[0][3], Some(0.6));
        assert_eq!(precip[1][3], None);
        assert_eq!(snap.series(Model::Gefs, Quantity::Wind)[0][0], Some(5.));
        assert_eq!(snap.wind_from(Model::Gefs, 1), Some(0.));
        assert_eq!(snap.wind_from(Model::Gefs, 2), Some(90.));
        assert_eq!(snap.wind_from(Model::Gefs, 3), None);
        snap.response.hourly.get_mut("time").unwrap()[3] = Some(14400.);
        assert!(snap.validate().is_err());
        assert_eq!(
            snap.series(Model::Gefs, Quantity::Precipitation(3))[0][3],
            None
        );
    }

    #[test]
    fn research_scores_require_valid_members_and_matched_observations() {
        assert_eq!(scores(&[0., 2.], 1., 1.), Some((0.5, 0.25)));
        assert_eq!(scores(&[1., 1.], 1., 1.), Some((0., 0.)));
        assert_eq!(scores(&[1.], 1., 1.), None);
        let valid = Time::from_timestamp(7200, 0).unwrap();
        let obs = crate::metar::parse(
            r#"[{"icaoId":"KDFW","lat":32.8,"lon":-96.8,"temp":10,"obsTime":7100}]"#,
        );
        let matched = nearest(&obs, -96.8, 32.8, valid - Duration::hours(1), valid, valid).unwrap();
        assert_eq!(matched.temperature_f, 50.);
        assert!(nearest(&obs, -94., 32.8, valid - Duration::hours(1), valid, valid).is_none());
        assert!(nearest(&obs, -96.8, 32.8, valid, valid, valid).is_none());
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_station_match() {
        let valid = Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            - Duration::hours(1);
        let station = verify_temperature(
            &reqwest::Client::new(),
            -96.85,
            32.85,
            valid - Duration::hours(12),
            valid,
        )
        .await
        .unwrap();
        assert!((station.at - valid).abs() <= Duration::minutes(15));
        assert!(station.km <= 25.);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_model_comparison() {
        let snap = fetch(&reqwest::Client::new(), -96.8, 32.8).await.unwrap();
        for model in Model::ALL {
            let values = snap.series(model, Quantity::Temperature);
            assert!(summarize(&values, 24, 50.).unwrap().0.available > 1);
        }
        Snapshot::from_bytes(&serde_json::to_vec(&snap).unwrap()).unwrap();
    }
}
