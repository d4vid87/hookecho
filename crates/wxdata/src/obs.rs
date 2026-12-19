//! Surface observations from the nearest NWS/METAR station (api.weather.gov).
//!
//! `/points/{lat},{lon}` -> `observationStations` -> first station -> its 24h observation series.
//! All values are SI (degC, km/h, Pa, %) and any single value may be null (QC-flagged), so every
//! field is `Option<f32>`. `/points` can 404 offshore/OCONUS, surfaced as an error to the caller.

use crate::alerts::USER_AGENT;

const API: &str = "https://api.weather.gov";

/// One observation record (SI units; missing/QC-rejected values are `None`).
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub time: Option<chrono::DateTime<chrono::Utc>>,
    pub temp_c: Option<f32>,
    pub dewpoint_c: Option<f32>,
    pub rh: Option<f32>,
    pub wind_kmh: Option<f32>,
    pub gust_kmh: Option<f32>,
    pub wind_dir_deg: Option<f32>,
    pub pressure_pa: Option<f32>,
    pub slp_pa: Option<f32>,
}

/// A station and its recent observation series (newest first).
#[derive(Debug, Clone)]
pub struct StationObs {
    pub station_id: String,
    pub name: String,
    /// GeoJSON station coordinates (longitude, latitude), when the provider supplies them.
    pub location: Option<(f64, f64)>,
    pub obs: Vec<Observation>,
}

/// `properties.<field>.value` as f32, tolerating null / QC-rejected values.
fn val(props: &serde_json::Value, field: &str) -> Option<f32> {
    props.get(field)?.get("value")?.as_f64().map(|v| v as f32)
}

/// Parse an `/observations` GeoJSON FeatureCollection into records (order preserved: newest first).
pub fn parse_observations(json: &str) -> anyhow::Result<Vec<Observation>> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let feats = v
        .get("features")
        .and_then(|f| f.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for f in &feats {
        let Some(p) = f.get("properties") else {
            continue;
        };
        out.push(Observation {
            time: p
                .get("timestamp")
                .and_then(|t| t.as_str())
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&chrono::Utc)),
            temp_c: val(p, "temperature"),
            dewpoint_c: val(p, "dewpoint"),
            rh: val(p, "relativeHumidity"),
            wind_kmh: val(p, "windSpeed"),
            gust_kmh: val(p, "windGust"),
            wind_dir_deg: val(p, "windDirection"),
            pressure_pa: val(p, "barometricPressure"),
            slp_pa: val(p, "seaLevelPressure"),
        });
    }
    Ok(out)
}

/// The first `n` stations from a `/stations` FeatureCollection, nearest first (the API already
/// returns them in that order). GeoJSON coordinates are longitude, latitude.
type StationCandidate = (String, String, Option<(f64, f64)>);

fn station_ids(json: &str, n: usize) -> anyhow::Result<Vec<StationCandidate>> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let feats = v
        .get("features")
        .and_then(|f| f.as_array())
        .ok_or_else(|| anyhow::anyhow!("no nearby station"))?;
    let out: Vec<_> = feats
        .iter()
        .filter_map(|f| {
            let p = f.get("properties")?;
            let id = p.get("stationIdentifier")?.as_str()?.to_string();
            let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let location = f.pointer("/geometry/coordinates").and_then(|v| v.as_array())
                .and_then(|v| Some((v.first()?.as_f64()?, v.get(1)?.as_f64()?)))
                .filter(|(lon, lat)| lon.is_finite() && lat.is_finite()
                    && (-180.0..=180.0).contains(lon) && (-90.0..=90.0).contains(lat));
            Some((id, name.to_string(), location))
        })
        .take(n)
        .collect();
    if out.is_empty() {
        anyhow::bail!("no nearby station");
    }
    Ok(out)
}

/// How stale the closest station's newest observation may be before we walk to the next one.
/// Most ASOS sites report hourly, so two hours means "this station has actually gone quiet".
const STALE: chrono::Duration = chrono::Duration::hours(2);

/// How many stations to try before settling for the freshest of them.
const TRY_STATIONS: usize = 3;

/// Fetch a nearby station's ~24h observation series for `(lat, lon)`.
///
/// The closest station is the right answer until it goes offline, which small airfields do
/// routinely. Walk the nearest few and take the first with recent data; if all of them are stale,
/// return the freshest one seen rather than nothing.
pub async fn fetch_nearest(
    http: &reqwest::Client,
    lat: f64,
    lon: f64,
) -> anyhow::Result<StationObs> {
    fetch_nearby(http, lat, lon, None).await
}

/// One status poll owns a batch. Locations sharing a station also share its in-flight
/// lookup. The history view bypasses this cache and still requests the full series.
#[derive(Default)]
pub struct LatestBatch {
    stations: std::sync::Mutex<std::collections::HashMap<String, StationSlot>>,
}

type StationSlot = std::sync::Arc<futures_util::lock::Mutex<Option<Vec<Observation>>>>;

impl LatestBatch {
    pub async fn fetch(
        &self,
        http: &reqwest::Client,
        lat: f64,
        lon: f64,
    ) -> anyhow::Result<StationObs> {
        fetch_nearby(http, lat, lon, Some(self)).await
    }

    async fn readings(
        &self,
        id: &str,
        fetch: impl std::future::Future<Output = anyhow::Result<Vec<Observation>>>,
    ) -> anyhow::Result<Vec<Observation>> {
        let slot = self.stations.lock().unwrap_or_else(|e| e.into_inner())
            .entry(id.to_owned()).or_default().clone();
        let mut readings = slot.lock().await;
        if let Some(existing) = readings.as_ref() {
            return Ok(existing.clone());
        }
        let data = fetch.await?;
        *readings = Some(data.clone());
        Ok(data)
    }
}

async fn fetch_nearby(
    http: &reqwest::Client,
    lat: f64,
    lon: f64,
    batch: Option<&LatestBatch>,
) -> anyhow::Result<StationObs> {
    let get = |url: String| {
        let http = http.clone();
        async move {
            http.get(crate::net::fetch_url(&url))
            .timeout(crate::net::FEED_TIMEOUT)
                .header("User-Agent", USER_AGENT)
                .header("Accept", "application/geo+json")
                .send()
                .await?
                .error_for_status()?
                .text()
                .await
                .map_err(anyhow::Error::from)
        }
    };

    let points = get(format!("{API}/points/{lat:.4},{lon:.4}")).await?;
    let pv: serde_json::Value = serde_json::from_str(&points)?;
    let stations_url = pv
        .pointer("/properties/observationStations")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("no observation stations for this point"))?
        .to_string();

    let stations = get(stations_url).await?;
    let candidates = station_ids(&stations, TRY_STATIONS)?;

    let cutoff = chrono::Utc::now() - STALE;
    let mut best: Option<StationObs> = None;
    let mut last_err = None;
    for (station_id, name, location) in candidates {
        let limit = if batch.is_some() { 1 } else { 72 };
        let fetch = async {
            let json = get(format!("{API}/stations/{station_id}/observations?limit={limit}")).await?;
            parse_observations(&json)
        };
        let result = match batch {
            Some(batch) => batch.readings(&station_id, fetch).await,
            None => fetch.await,
        };
        let obs = match result {
            Ok(obs) => obs,
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };
        let newest = obs.first().and_then(|o| o.time);
        let candidate = StationObs {
            station_id,
            name,
            location,
            obs,
        };
        if newest.is_some_and(|t| t >= cutoff) {
            return Ok(candidate);
        }
        let better = best
            .as_ref()
            .and_then(|b| b.obs.first().and_then(|o| o.time))
            .is_none_or(|b| newest.is_some_and(|t| t > b));
        if better || best.is_none() {
            best = Some(candidate);
        }
    }
    best.ok_or_else(|| last_err.unwrap_or_else(|| anyhow::anyhow!("no nearby station")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn station_requests_are_shared_only_within_a_poll() {
        let batch = LatestBatch::default();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let lookup = || async {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            tokio::task::yield_now().await;
            Ok(Vec::new())
        };
        let (a, b) = tokio::join!(batch.readings("KOUN", lookup()), batch.readings("KOUN", lookup()));
        assert!(a.is_ok() && b.is_ok());
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        LatestBatch::default().readings("KOUN", lookup()).await.unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    const OBS: &str = r#"{"type":"FeatureCollection","features":[
        {"properties":{"timestamp":"2026-07-18T00:25:00+00:00",
          "temperature":{"unitCode":"wmoUnit:degC","value":24,"qualityControl":"V"},
          "dewpoint":{"unitCode":"wmoUnit:degC","value":22,"qualityControl":"V"},
          "relativeHumidity":{"unitCode":"wmoUnit:percent","value":88.6},
          "windSpeed":{"unitCode":"wmoUnit:km_h-1","value":11.16},
          "windGust":{"unitCode":"wmoUnit:km_h-1","value":null,"qualityControl":"Z"},
          "windDirection":{"unitCode":"wmoUnit:degree_(angle)","value":110},
          "barometricPressure":{"unitCode":"wmoUnit:Pa","value":101730},
          "seaLevelPressure":{"unitCode":"wmoUnit:Pa","value":101620}}}]}"#;

    #[test]
    fn parses_and_skips_nulls() {
        let o = parse_observations(OBS).unwrap();
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].temp_c, Some(24.0));
        assert_eq!(o[0].dewpoint_c, Some(22.0));
        assert_eq!(o[0].wind_kmh, Some(11.16));
        assert_eq!(o[0].gust_kmh, None, "null gust -> None");
        assert_eq!(o[0].wind_dir_deg, Some(110.0));
        assert_eq!(o[0].pressure_pa, Some(101730.0));
        assert!(o[0].time.is_some());
    }

    #[test]
    fn takes_the_nearest_few_stations_in_order() {
        let json = r#"{"type":"FeatureCollection","features":[
            {"geometry":{"coordinates":[-97.47,35.24]},"properties":{"stationIdentifier":"KOUN","name":"Norman"}},
            {"properties":{"name":"no id here"}},
            {"properties":{"stationIdentifier":"KOKC","name":"Oklahoma City"}},
            {"properties":{"stationIdentifier":"KPWA","name":"Wiley Post"}},
            {"properties":{"stationIdentifier":"KTIK","name":"Tinker"}}]}"#;
        let s = station_ids(json, TRY_STATIONS).unwrap();
        assert_eq!(s.len(), 3, "nearest three, id-less entries skipped");
        assert_eq!(s[0].0, "KOUN");
        assert_eq!(s[0].2, Some((-97.47, 35.24)));
        assert_eq!(s[2].0, "KPWA");
        assert_eq!(s[2].2, None);
        assert!(station_ids(r#"{"features":[]}"#, 3).is_err());
    }
}
