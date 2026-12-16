//! River flood gauges from NOAA's National Water Prediction Service (NWPS), for chase-relevant
//! flood awareness. A bounding-box query returns the gauges in view; each becomes a [`Gauge`] the
//! app draws as a flood-category colored droplet with a stage / forecast tooltip.
//!
//! Endpoint (no API key): `GET .../nwps/v1/gauges?bbox.xmin=<lon0>&bbox.ymin=<lat0>&
//! bbox.xmax=<lon1>&bbox.ymax=<lat1>&srid=EPSG_4326`. Stage/forecast come back as `-999` when
//! missing; flood category is a string (`action|minor|moderate|major|no_flooding|not_defined|
//! obs_not_current|fcst_not_current`).

use crate::alerts::USER_AGENT;

const GAUGES_URL: &str = "https://api.water.noaa.gov/nwps/v1/gauges";

/// NWS flood severity for a gauge. Anything not-defined / stale maps to [`FloodCat::Unknown`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloodCat {
    Major,
    Moderate,
    Minor,
    Action,
    NoFlooding,
    Unknown,
}

impl FloodCat {
    fn from_str(s: &str) -> Self {
        match s {
            "major" => FloodCat::Major,
            "moderate" => FloodCat::Moderate,
            "minor" => FloodCat::Minor,
            "action" => FloodCat::Action,
            "no_flooding" => FloodCat::NoFlooding,
            _ => FloodCat::Unknown, // not_defined, obs_not_current, fcst_not_current, ...
        }
    }
    /// Major-first sort key (0 = worst) so the app can prioritize / draw serious flooding on top.
    fn severity(self) -> u8 {
        match self {
            FloodCat::Major => 0,
            FloodCat::Moderate => 1,
            FloodCat::Minor => 2,
            FloodCat::Action => 3,
            FloodCat::NoFlooding => 4,
            FloodCat::Unknown => 5,
        }
    }
}

/// One river gauge with its current observed stage and (when available) forecast crest.
#[derive(Debug, Clone, PartialEq)]
pub struct Gauge {
    pub lid: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub cat: FloodCat,
    pub stage_ft: Option<f64>,
    pub forecast_ft: Option<f64>,
    pub forecast_cat: FloodCat,
}

/// Reject NWPS missing sentinels while preserving legitimate negative heights.
fn stage(v: Option<f64>) -> Option<f64> {
    v.filter(|f| *f > -900.0)
}

/// Parse an NWPS `gauges` JSON payload. Tolerant: skips entries missing lat/lon.
pub fn parse(json: &str) -> Vec<Gauge> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = v.get("gauges").and_then(|g| g.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for g in arr {
        let (Some(lat), Some(lon)) = (num(g, "latitude"), num(g, "longitude")) else {
            continue;
        };
        let obs = g.get("status").and_then(|s| s.get("observed"));
        let fcst = g.get("status").and_then(|s| s.get("forecast"));
        out.push(Gauge {
            lid: str_of(g, "lid"),
            name: str_of(g, "name"),
            lat,
            lon,
            cat: cat_of(obs),
            stage_ft: obs.and_then(status_height),
            forecast_ft: fcst.and_then(status_height),
            forecast_cat: cat_of(fcst),
        });
    }
    out
}

fn status_height(node: &serde_json::Value) -> Option<f64> {
    ["primary", "secondary"].into_iter().find_map(|key| {
        reading(
            &node[key],
            Quantity::Stage,
            node[format!("{key}Unit")].as_str()?,
        )
    })
}

fn cat_of(node: Option<&serde_json::Value>) -> FloodCat {
    node.and_then(|n| n.get("floodCategory"))
        .and_then(|c| c.as_str())
        .map_or(FloodCat::Unknown, FloodCat::from_str)
}

fn str_of(m: &serde_json::Value, k: &str) -> String {
    m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn num(m: &serde_json::Value, k: &str) -> Option<f64> {
    m.get(k).and_then(|v| v.as_f64())
}

/// Fetch the gauges within a lat/lon bounding box `(lat0, lon0, lat1, lon1)`, sorted worst-first
/// and capped at 300. `USER_AGENT` identifies the app to NOAA.
pub async fn fetch_bbox(
    client: &reqwest::Client,
    lat0: f64,
    lon0: f64,
    lat1: f64,
    lon1: f64,
) -> anyhow::Result<Vec<Gauge>> {
    let body = client
        .get(crate::net::fetch_url(GAUGES_URL))
        .timeout(crate::net::FEED_TIMEOUT)
        .query(&[
            ("bbox.xmin", lon0.to_string()),
            ("bbox.ymin", lat0.to_string()),
            ("bbox.xmax", lon1.to_string()),
            ("bbox.ymax", lat1.to_string()),
            ("srid", "EPSG_4326".to_string()),
        ])
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let mut gauges = parse(&body);
    gauges.sort_by_key(|g| g.cat.severity());
    gauges.truncate(300);
    Ok(gauges)
}

/// Gauge heights are relative to this station's datum. Flows are normalized to cfs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    Stage,
    Flow,
}

impl Quantity {
    pub fn units(self) -> &'static str {
        match self {
            Self::Stage => "ft",
            Self::Flow => "cfs",
        }
    }
}

#[derive(Debug, Default)]
pub struct Trace {
    pub issued: Option<chrono::DateTime<chrono::Utc>>,
    /// Keep missing readings so that the plot breaks across instrument outages.
    pub points: Vec<(chrono::DateTime<chrono::Utc>, Option<f64>)>,
}

#[derive(Debug)]
pub struct Hydrograph {
    pub quantity: Quantity,
    pub observed: Trace,
    pub forecast: Trace,
    pub zone: Option<crate::tz::Tz>,
    pub minor_flood: Option<f64>,
}

fn reading(n: &serde_json::Value, q: Quantity, units: &str) -> Option<f64> {
    let v = stage(n.as_f64())?;
    match (q, units.to_ascii_lowercase().as_str()) {
        (Quantity::Stage, "ft") => Some(v),
        (Quantity::Flow, "cfs") => Some(v),
        (Quantity::Flow, "kcfs") => Some(v * 1000.),
        _ => None,
    }
}

fn time(v: &serde_json::Value) -> Option<chrono::DateTime<chrono::Utc>> {
    v.as_str()?
        .parse()
        .ok()
        .filter(|t: &chrono::DateTime<chrono::Utc>| t.timestamp() > 0)
}

fn trace(node: &serde_json::Value, q: Quantity) -> Trace {
    let mut points = Vec::new();
    let key = ["primary", "secondary"].into_iter().find(|k| {
        let name = node[format!("{k}Name")].as_str().unwrap_or_default();
        name.eq_ignore_ascii_case(match q {
            Quantity::Stage => "Stage",
            Quantity::Flow => "Flow",
        })
    });
    if let Some(k) = key {
        let units = node[format!("{k}Units")].as_str().unwrap_or_default();
        if let Some(data) = node["data"].as_array() {
            for row in data {
                if let Some(at) = time(&row["validTime"]) {
                    points.push((at, reading(&row[k], q, units)));
                }
            }
            points.sort_by_key(|(t, _)| *t);
        }
    }
    Trace {
        issued: time(&node["issuedTime"]),
        points,
    }
}

fn parse_series(body: &serde_json::Value, meta: &serde_json::Value) -> anyhow::Result<Hydrograph> {
    use crate::tz::Tz;
    let zone = [meta, &body["observed"], &body["forecast"]]
        .into_iter()
        .filter_map(|s| s["timeZone"].as_str())
        .find_map(|name| {
            Some(match name {
                "EST5EDT" => Tz::America__New_York,
                "CST6CDT" => Tz::America__Chicago,
                "MST7MDT" => Tz::America__Denver,
                "MST7" => Tz::America__Phoenix,
                "PST8PDT" => Tz::America__Los_Angeles,
                "AKST9AKDT" => Tz::America__Anchorage,
                "HST10" => Tz::Pacific__Honolulu,
                "AST4" => Tz::America__Puerto_Rico,
                _ => name.parse().ok()?,
            })
        });
    let mut best = None;
    for quantity in [Quantity::Stage, Quantity::Flow] {
        let observed = trace(&body["observed"], quantity);
        let forecast = trace(&body["forecast"], quantity);
        let have_obs = observed.points.iter().any(|(_, v)| v.is_some());
        let have_fcst = forecast.points.iter().any(|(_, v)| v.is_some());
        if !have_obs && !have_fcst || (best.is_some() && !(have_obs && have_fcst)) {
            continue;
        }
        let key = match quantity {
            Quantity::Stage => "stage",
            Quantity::Flow => "flow",
        };
        let flood = &meta["flood"];
        let minor_flood = reading(
            &flood["categories"]["minor"][key],
            quantity,
            flood[format!("{key}Units")].as_str().unwrap_or_default(),
        );
        best = Some(Hydrograph {
            quantity,
            observed,
            forecast,
            zone,
            minor_flood,
        });
        if have_obs && have_fcst {
            break;
        }
    }
    best.ok_or_else(|| anyhow::anyhow!("No usable height or flow readings at this gauge."))
}

/// The threshold metadata is optional. A missing threshold must never be plotted as zero.
pub async fn fetch_graph(client: &reqwest::Client, lid: &str) -> anyhow::Result<Hydrograph> {
    anyhow::ensure!(
        !lid.is_empty() && lid.bytes().all(|b| b.is_ascii_alphanumeric()),
        "Invalid gauge ID"
    );
    let get = |suffix: &str, timeout| {
        let url = crate::net::fetch_url(&format!("{GAUGES_URL}/{lid}{suffix}"));
        async move {
            let text = client
                .get(url)
                .header("User-Agent", USER_AGENT)
                .timeout(timeout)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            Ok::<serde_json::Value, anyhow::Error>(serde_json::from_str(&text)?)
        }
    };
    let (body, meta) = futures_util::join!(
        get("/stageflow", crate::net::FEED_TIMEOUT),
        get("", std::time::Duration::from_secs(10))
    );
    parse_series(&body?, &meta.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_drops_missing_sentinels() {
        // One flooding gauge with a real stage + forecast, one stale gauge with -999 sentinels.
        let json = r#"{"gauges":[
            {"lid":"MAJT2","name":"Big River","latitude":33.1,"longitude":-97.2,
             "status":{"observed":{"primary":28.4,"primaryUnit":"ft","floodCategory":"major"},
                       "forecast":{"primary":31.0,"primaryUnit":"ft","floodCategory":"moderate"}}},
            {"lid":"DRYT2","name":"Dry Creek","latitude":32.5,"longitude":-96.8,
             "status":{"observed":{"primary":-999,"floodCategory":"obs_not_current"},
                       "forecast":{"primary":-999,"floodCategory":"fcst_not_current"}}}
        ]}"#;
        let g = parse(json);
        assert_eq!(g.len(), 2);
        // Find them by id (parse order is preserved; fetch_bbox is what sorts).
        let maj = g.iter().find(|x| x.lid == "MAJT2").unwrap();
        assert_eq!(maj.cat, FloodCat::Major);
        assert_eq!(maj.stage_ft, Some(28.4));
        assert_eq!(maj.forecast_ft, Some(31.0));
        assert_eq!(maj.forecast_cat, FloodCat::Moderate);
        let dry = g.iter().find(|x| x.lid == "DRYT2").unwrap();
        assert_eq!(dry.cat, FloodCat::Unknown);
        assert_eq!(dry.stage_ft, None);
        assert_eq!(dry.forecast_ft, None);
    }

    #[test]
    fn height_is_local_and_sentinels_break_lines() {
        let body = serde_json::json!({"observed":{"timeZone":"CST6CDT","primaryName":"Stage","primaryUnits":"ft",
          "data":[{"validTime":"2026-04-20T02:00:00Z","primary":-999},{"validTime":"2026-04-20T01:00:00Z","primary":-1.2}]},"forecast":{"issuedTime":"0001-01-01T00:00:00Z"}});
        let g = parse_series(&body, &serde_json::Value::Null).unwrap();
        assert_eq!(g.zone, Some(crate::tz::Tz::America__Chicago));
        assert_eq!(g.observed.points[0].1, Some(-1.2));
        assert_eq!(g.observed.points[1].1, None);
        assert!(g.forecast.issued.is_none() && g.minor_flood.is_none());
    }

    #[test]
    fn never_compares_kcfs_to_feet() {
        let body = serde_json::json!({"observed":{"primaryName":"Stage","primaryUnits":"ft","secondaryName":"Flow","secondaryUnits":"kcfs",
          "data":[{"validTime":"2026-04-20T02:00:00Z","primary":3,"secondary":1.5}]},"forecast":{"primaryName":"Flow","primaryUnits":"cfs",
          "data":[{"validTime":"2026-04-20T07:00:00Z","primary":2900}]}});
        let meta = serde_json::json!({"flood":{"flowUnits":"kcfs","categories":{"minor":{"flow":2.75,"stage":4.2}}}});
        let g = parse_series(&body, &meta).unwrap();
        assert_eq!(g.quantity, Quantity::Flow);
        assert_eq!(g.observed.points[0].1, Some(1500.));
        assert_eq!(g.forecast.points[0].1, Some(2900.));
        assert_eq!(g.minor_flood, Some(2750.));
    }

    // Live network check (NWPS is public; be gentle).
    #[tokio::test]
    #[ignore = "network"]
    async fn fetches_real_gauges() {
        let client = reqwest::Client::new();
        let g = fetch_bbox(&client, 32.0, -98.5, 33.5, -96.5).await.unwrap();
        eprintln!("{} gauges; first: {:?}", g.len(), g.first());
        assert!(!g.is_empty());
    }
}
