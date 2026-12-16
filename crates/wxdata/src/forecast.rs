//! NWS point forecast: the plain "what's the weather going to do here" product.
//!
//! Everything else in this app answers a radar question. This one answers the question a person
//! actually asks when they open a weather app, and it's the only NWS endpoint we use that returns
//! a forecast rather than an observation or a warning.
//!
//! The NWS grid stops at the US border, so when `/points` doesn't answer, [`fetch`] falls back to
//! the global [`crate::openmeteo`] forecast. That also covers a transient NWS 500 for a US point,
//! which now yields somebody's forecast instead of an error — the `office` field says which.

use crate::alerts::USER_AGENT;
use chrono::{DateTime, Utc};

const API: &str = "https://api.weather.gov";

/// Match the precision sent to the forecast API. A broad neighborhood cache can cross
/// forecast grids, time zones or a sharp precipitation boundary.
pub fn point_key(lat: f64, lon: f64) -> (i32, i32) {
    (
        (lat * 10_000.).round() as i32,
        (lon * 10_000.).round() as i32,
    )
}

/// One forecast period — a named half-day for the daily view, or one hour for the hourly strip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Period {
    pub start: DateTime<Utc>,
    /// "This Afternoon", "Tuesday Night" — empty for hourly periods.
    pub name: String,
    pub temp_f: f32,
    /// Chance of precipitation, when the grid publishes one.
    pub precip_pct: Option<u8>,
    /// "Scattered Showers And Thunderstorms".
    pub short: String,
    /// "10 to 15 mph".
    pub wind: String,
    /// Sustained wind in mph, parsed out of [`Period::wind`] for charting.
    ///
    /// This endpoint publishes wind as prose, not numbers, and it publishes no gust at all —
    /// gusts live in the raw gridpoint product, which is a different fetch. A range ("10 to 15")
    /// reads as its upper bound, which is what a wind chart should show.
    pub wind_mph: Option<f32>,
    /// Wind direction in degrees the wind blows *from*, parsed from the compass point.
    pub wind_deg: Option<f32>,
    pub is_day: bool,
    pub end: Option<DateTime<Utc>>,
    pub low_f: Option<f32>,
    pub gust_mph: Option<f32>,
    pub humidity_pct: Option<f32>,
    pub apparent_f: Option<f32>,
    /// Liquid equivalent for this hour only. Longer grid accumulations stay separate.
    pub precip_in: Option<f32>,
    pub detail: String,
}

/// Largest number of mph in a National Weather Service wind string.
///
/// The strings are "10 mph", "10 to 15 mph", or empty. Taking the maximum makes a plain speed
/// and the top of a range read the same way.
fn parse_wind_mph(s: &str) -> Option<f32> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .fold(None, |acc: Option<f32>, v| {
            Some(acc.map_or(v, |a| a.max(v)))
        })
}

/// A compass point ("NNW") as degrees the wind blows from.
fn parse_wind_deg(s: &str) -> Option<f32> {
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let s = s.trim();
    POINTS
        .iter()
        .position(|p| p.eq_ignore_ascii_case(s))
        .map(|i| i as f32 * 22.5)
}

/// A point forecast: named periods out ~7 days, plus hour-by-hour for the near term.
#[derive(Debug, Clone, Default)]
pub struct PointForecast {
    /// Which office and grid cell answered — worth showing, it's the provenance.
    pub office: String,
    /// The point's IANA zone, independent of the selected radar.
    pub timezone: Option<crate::tz::Tz>,
    pub issued: Option<DateTime<Utc>>,
    pub retrieved: DateTime<Utc>,
    pub grid_url: Option<String>,
    pub model_start: Option<DateTime<Utc>>,
    /// Exact intervals from the official grid. Never redistribute a six-hour total into hours.
    pub amounts: Vec<(DateTime<Utc>, DateTime<Utc>, f32)>,
    pub daily: Vec<Period>,
    pub hourly: Vec<Period>,
    /// Point rainfall guidance for the next 24 hours. Models are independent of the NWS forecast.
    pub models: Vec<ModelRain>,
    /// SPC Day-1 category at the point; `None` means the outlook could not be loaded.
    pub spc_risk: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelRain {
    pub name: &'static str,
    pub inches: Option<f32>,
}

fn parse_periods(body: &str) -> anyhow::Result<Vec<Period>> {
    let v: serde_json::Value = serde_json::from_str(body)?;
    let arr = v
        .pointer("/properties/periods")
        .and_then(|p| p.as_array())
        .ok_or_else(|| anyhow::anyhow!("forecast has no periods"))?;
    Ok(arr
        .iter()
        .filter_map(|p| {
            let start = p
                .get("startTime")
                .and_then(|s| s.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())?
                .with_timezone(&Utc);
            Some(Period {
                start,
                name: p
                    .get("name")
                    .and_then(|s| s.as_str())
                    .unwrap_or_default()
                    .to_string(),
                // Hourly periods are always °F from this API; the unit field says so explicitly.
                temp_f: p
                    .get("temperature")
                    .and_then(|t| t.as_f64())
                    .unwrap_or(f64::NAN) as f32,
                precip_pct: p
                    .pointer("/probabilityOfPrecipitation/value")
                    .and_then(|x| x.as_f64())
                    .filter(|p| (0.0..=100.0).contains(p))
                    .map(|x| x.round() as u8),
                short: p
                    .get("shortForecast")
                    .and_then(|s| s.as_str())
                    .unwrap_or_default()
                    .to_string(),
                wind: match (
                    p.get("windSpeed").and_then(|s| s.as_str()),
                    p.get("windDirection").and_then(|s| s.as_str()),
                ) {
                    (Some(s), Some(d)) if !d.is_empty() => format!("{d} {s}"),
                    (Some(s), _) => s.to_string(),
                    _ => String::new(),
                },
                humidity_pct: p
                    .pointer("/relativeHumidity/value")
                    .and_then(|v| v.as_f64())
                    .filter(|v| (0.0..=100.0).contains(v))
                    .map(|v| v as f32),
                wind_mph: p
                    .get("windSpeed")
                    .and_then(|s| s.as_str())
                    .and_then(parse_wind_mph),
                wind_deg: p
                    .get("windDirection")
                    .and_then(|s| s.as_str())
                    .and_then(parse_wind_deg),
                is_day: p.get("isDaytime").and_then(|b| b.as_bool()).unwrap_or(true),
                end: p
                    .get("endTime")
                    .and_then(|s| s.as_str())
                    .and_then(|s| s.parse().ok())
                    .filter(|t| *t > start),
                detail: p
                    .get("detailedForecast")
                    .and_then(|s| s.as_str())
                    .unwrap_or_default()
                    .to_string(),
                ..Period::default()
            })
        })
        .collect())
}

/// Fetch the forecast for `(lat, lon)`: `/points` resolves the grid cell, then the two forecast
/// URLs it hands back. Two round trips, same shape as [`crate::obs::fetch_nearest`].
pub async fn fetch(http: &reqwest::Client, lat: f64, lon: f64) -> anyhow::Result<PointForecast> {
    let (official, models, risk) = futures_util::join!(
        fetch_basic(http, lat, lon),
        fetch_models(http, lat, lon),
        fetch_spc_risk(http, lat, lon),
    );
    let mut forecast = official?;
    forecast.model_start = Some(models.0);
    forecast.models = models.1;
    forecast.spc_risk = risk;
    Ok(forecast)
}

/// Add comparisons after the basic forecast is already visible.
pub async fn enrich(
    http: &reqwest::Client,
    lat: f64,
    lon: f64,
    mut forecast: PointForecast,
) -> PointForecast {
    let (models, risk, ()) = futures_util::join!(
        fetch_models(http, lat, lon),
        fetch_spc_risk(http, lat, lon),
        fetch_grid(http, &mut forecast)
    );
    forecast.model_start = Some(models.0);
    forecast.models = models.1;
    forecast.spc_risk = risk;
    forecast
}

async fn fetch_models(
    http: &reqwest::Client,
    lat: f64,
    lon: f64,
) -> (DateTime<Utc>, Vec<ModelRain>) {
    let models = [
        ("Euro", "ecmwf_ifs025"),
        ("GFS", "gfs_seamless"),
        ("HRRR", "ncep_hrrr_conus"),
    ];
    let now = Utc::now().timestamp();
    let start = DateTime::from_timestamp(next_hour(now), 0).unwrap_or_else(Utc::now);
    let models =
        futures_util::future::join_all(models.into_iter().map(|(name, model)| async move {
            let result = async {
                let body = http
                    .get(crate::net::fetch_url(
                        "https://api.open-meteo.com/v1/forecast",
                    ))
                    .query(&[
                        ("latitude", lat.to_string()),
                        ("longitude", lon.to_string()),
                        ("hourly", "precipitation".into()),
                        ("models", model.into()),
                        ("forecast_hours", "26".into()),
                        ("timeformat", "unixtime".into()),
                    ])
                    .timeout(crate::net::FEED_TIMEOUT)
                    .send()
                    .await?
                    .error_for_status()?
                    .text()
                    .await?;
                let body: serde_json::Value = serde_json::from_str(&body)?;
                anyhow::Ok(rain_24h(&body, now))
            }
            .await;
            ModelRain {
                name,
                inches: result.unwrap_or(None),
            }
        }))
        .await;
    (start, models)
}

fn next_hour(now: i64) -> i64 {
    (now + 3599).div_euclid(3600) * 3600
}

fn rain_24h(body: &serde_json::Value, now: i64) -> Option<f32> {
    let hourly = body.get("hourly")?;
    let times = hourly.get("time")?.as_array()?;
    let rain = hourly.get("precipitation")?.as_array()?;
    const HOUR: i64 = 3600;
    // The values are sums for the hour ending at the timestamp. Start at the next full hour.
    let start = next_hour(now);
    let mut hours = [None; 24];
    for (time, value) in times.iter().zip(rain) {
        let Some(time) = time.as_i64() else { continue };
        if time <= start || time > start + 24 * HOUR || time.rem_euclid(HOUR) != 0 {
            continue;
        }
        let index = ((time - start) / HOUR - 1) as usize;
        let mm = value.as_f64().filter(|mm| mm.is_finite() && *mm >= 0.0)?;
        if hours[index].replace(mm).is_some() {
            return None;
        }
    }
    let inches = (hours.into_iter().sum::<Option<f64>>()? / 25.4) as f32;
    inches.is_finite().then_some(inches)
}

async fn fetch_spc_risk(http: &reqwest::Client, lat: f64, lon: f64) -> Option<String> {
    let layer = crate::spc::fetch_outlook_layer(http, 1, crate::spc::OutlookKind::Categorical)
        .await
        .ok()?;
    Some(
        layer
            .at(lon, lat)
            .category_code
            .unwrap_or("NONE")
            .to_owned(),
    )
}

/// Fetch the daily/hourly forecast without optional model or SPC requests.
pub async fn fetch_basic(
    http: &reqwest::Client,
    lat: f64,
    lon: f64,
) -> anyhow::Result<PointForecast> {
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

    let points = match get(format!("{API}/points/{lat:.4},{lon:.4}")).await {
        Ok(body) => body,
        Err(e) => {
            log::info!("NWS has no forecast for {lat:.3},{lon:.3} ({e}); using Open-Meteo");
            return crate::openmeteo::fetch(http, lat, lon).await;
        }
    };
    let pv: serde_json::Value = serde_json::from_str(&points)?;
    let str_at = |ptr: &str| pv.pointer(ptr).and_then(|v| v.as_str()).map(str::to_string);
    let Some(daily_url) = str_at("/properties/forecast") else {
        log::info!("NWS point {lat:.3},{lon:.3} carries no forecast grid; using Open-Meteo");
        return crate::openmeteo::fetch(http, lat, lon).await;
    };
    let hourly_url = str_at("/properties/forecastHourly");
    // Provenance the window prints verbatim, so it has to name the provider, not just the office.
    let office = match str_at("/properties/cwa") {
        Some(cwa) if !cwa.is_empty() => format!("NWS {cwa}"),
        _ => "NWS".to_string(),
    };

    let daily_body = match get(daily_url).await {
        Ok(body) => body,
        Err(_) => return crate::openmeteo::fetch(http, lat, lon).await,
    };
    let daily = parse_periods(&daily_body)?;
    if daily.is_empty() {
        return crate::openmeteo::fetch(http, lat, lon).await;
    }
    let issued = serde_json::from_str::<serde_json::Value>(&daily_body)?
        .pointer("/properties/updateTime")
        .and_then(|s| s.as_str())
        .and_then(|s| s.parse().ok());
    // The hourly grid 500s more often than the daily one; a missing strip shouldn't sink the
    // whole window.
    let hourly = match hourly_url {
        Some(u) => match get(u).await {
            Ok(body) => parse_periods(&body).unwrap_or_default(),
            Err(e) => {
                log::warn!("hourly forecast unavailable: {e}");
                Vec::new()
            }
        },
        None => Vec::new(),
    };

    Ok(PointForecast {
        office,
        daily,
        hourly,
        issued,
        retrieved: Utc::now(),
        timezone: str_at("/properties/timeZone").and_then(|tz| tz.parse().ok()),
        grid_url: str_at("/properties/forecastGridData")
            .filter(|url| url.starts_with("https://api.weather.gov/gridpoints/")),
        ..PointForecast::default()
    })
}

/// Additional NWS grid data is optional. Saved rows only need it for gust reminders.
pub async fn fetch_grid(http: &reqwest::Client, forecast: &mut PointForecast) {
    let Some(url) = &forecast.grid_url else {
        return;
    };
    let Ok(response) = http
        .get(crate::net::fetch_url(url))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .and_then(|r| r.error_for_status())
    else {
        return;
    };
    let Ok(body) = response.text().await else {
        return;
    };
    let Ok(grid) = serde_json::from_str::<serde_json::Value>(&body) else {
        return;
    };
    if let Some(properties) = grid.get("properties") {
        apply_grid(properties, forecast);
        forecast.grid_url = None;
    }
}

/// NWS grid values merge equal neighboring hours, including P1DT3H spans.
fn grid_interval(s: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let (start, duration) = s.split_once('/')?;
    let start = start.parse::<DateTime<Utc>>().ok()?;
    let duration = duration.strip_prefix('P')?;
    let (days, rest) = match duration.split_once('D') {
        Some((days, rest)) => (days.parse::<u32>().ok()?, rest),
        None => (0, duration),
    };
    let hours = if rest.is_empty() {
        0
    } else {
        rest.strip_prefix('T')?
            .strip_suffix('H')?
            .parse::<u32>()
            .ok()?
    };
    let duration = i64::from(days) * 24 + i64::from(hours);
    if !(1..=240).contains(&duration) {
        return None;
    }
    Some((
        start,
        start.checked_add_signed(chrono::Duration::hours(duration))?,
    ))
}

fn apply_grid(grid: &serde_json::Value, forecast: &mut PointForecast) {
    for key in [
        "windGust",
        "apparentTemperature",
        "quantitativePrecipitation",
    ] {
        let field = &grid[key];
        let Some(unit) = field["uom"].as_str().and_then(|s| s.split(':').next_back()) else {
            continue;
        };
        let Some(values) = field["values"].as_array() else {
            continue;
        };
        for v in values {
            let Some((start, end)) = v["validTime"].as_str().and_then(grid_interval) else {
                continue;
            };
            let Some(value) = v["value"]
                .as_f64()
                .map(|v| v as f32)
                .filter(|v| v.is_finite())
            else {
                continue;
            };
            if key == "quantitativePrecipitation" && unit == "mm" && value >= 0. {
                forecast.amounts.push((start, end, value / 25.4));
            }
            for p in &mut forecast.hourly {
                let until = p.end.unwrap_or(p.start + chrono::Duration::hours(1));
                if start > p.start || end < until {
                    continue;
                }
                match (key, unit) {
                    ("windGust", "km_h-1") if value >= 0. => p.gust_mph = Some(value / 1.609344),
                    ("windGust", "m_s-1") if value >= 0. => p.gust_mph = Some(value * 2.236936),
                    ("apparentTemperature", "degC") => p.apparent_f = Some(value * 1.8 + 32.),
                    ("quantitativePrecipitation", "mm")
                        if value >= 0. && start == p.start && end == until =>
                    {
                        p.precip_in = Some(value / 25.4)
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_rain_requires_every_hour_in_the_same_complete_window() {
        let times: Vec<_> = (0..=26).map(|hour| hour * 3600).collect();
        let mut rain = vec![25.4; times.len()];
        rain[0] = 50.8;
        rain[1] = 50.8;
        rain[26] = 50.8;
        let mut response = serde_json::json!({"hourly": {"time": times, "precipitation": rain}});
        assert_eq!(rain_24h(&response, 1), Some(24.0));
        assert_eq!(rain_24h(&response, 3600), Some(24.0));
        assert_eq!(rain_24h(&response, 100000), None);
        response["hourly"]["time"][8] = serde_json::json!(7 * 3600);
        assert_eq!(rain_24h(&response, 1), None);
        response["hourly"]["time"][8] = serde_json::json!(8 * 3600);
        response["hourly"]["precipitation"][8] = serde_json::Value::Null;
        assert_eq!(rain_24h(&response, 1), None);
    }

    const SAMPLE: &str = r#"{
      "properties": {
        "periods": [
          {
            "number": 1,
            "name": "This Afternoon",
            "startTime": "2026-07-25T15:00:00-05:00",
            "isDaytime": true,
            "temperature": 96,
            "temperatureUnit": "F",
            "probabilityOfPrecipitation": { "unitCode": "wmoUnit:percent", "value": 40 },
            "windSpeed": "10 to 15 mph",
            "windDirection": "S",
            "shortForecast": "Scattered Showers And Thunderstorms"
          },
          {
            "number": 2,
            "name": "Tonight",
            "startTime": "2026-07-25T19:00:00-05:00",
            "isDaytime": false,
            "temperature": 74,
            "temperatureUnit": "F",
            "probabilityOfPrecipitation": { "unitCode": "wmoUnit:percent", "value": null },
            "windSpeed": "5 mph",
            "windDirection": "",
            "shortForecast": "Mostly Clear"
          }
        ]
      }
    }"#;

    #[test]
    fn only_aligned_grid_amounts_are_hourly_and_gust_is_separate() {
        let mut f = PointForecast {
            hourly: parse_periods(SAMPLE).unwrap(),
            ..Default::default()
        };
        let props = serde_json::json!({
            "windGust": {"uom":"wmoUnit:km_h-1", "values":[{"validTime":"2026-07-25T20:00:00+00:00/P1DT1H","value":32.18688}]},
            "apparentTemperature": {"uom":"wmoUnit:degC","values":[{"validTime":"2026-07-25T20:00:00+00:00/PT1H","value":40}]},
            "quantitativePrecipitation": {"uom":"wmoUnit:mm","values":[
                {"validTime":"2026-07-25T20:00:00+00:00/PT3H","value":25.4},
                {"validTime":"2026-07-26T00:00:00+00:00/PT1H","value":0}
            ]}
        });
        apply_grid(&props, &mut f);
        assert_eq!(f.hourly[0].wind_mph, Some(15.));
        assert!((f.hourly[0].gust_mph.unwrap() - 20.).abs() < 0.001);
        assert_eq!(f.hourly[0].apparent_f, Some(104.));
        assert_eq!(f.hourly[1].apparent_f, None);
        assert_eq!(f.hourly[0].precip_in, None);
        assert_eq!(f.hourly[1].precip_in, Some(0.));
        assert_eq!(f.amounts[0].2, 1.);
    }

    #[test]
    fn parses_periods() {
        let p = parse_periods(SAMPLE).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "This Afternoon");
        assert_eq!(p[0].temp_f, 96.0);
        assert_eq!(p[0].precip_pct, Some(40));
        assert_eq!(p[0].wind, "S 10 to 15 mph");
        assert!(p[0].is_day);
        assert_eq!(p[0].short, "Scattered Showers And Thunderstorms");
    }

    #[test]
    fn null_precip_and_blank_direction_survive() {
        let p = parse_periods(SAMPLE).unwrap();
        assert_eq!(
            p[1].precip_pct, None,
            "null probability is absent, not zero"
        );
        assert_eq!(p[1].wind, "5 mph", "no direction, no leading space");
        assert!(!p[1].is_day);
    }

    #[test]
    fn start_times_are_utc_normalized() {
        let p = parse_periods(SAMPLE).unwrap();
        assert_eq!(p[0].start.to_rfc3339(), "2026-07-25T20:00:00+00:00");
    }

    #[test]
    fn missing_periods_is_an_error_not_a_panic() {
        assert!(parse_periods("{}").is_err());
        assert!(parse_periods("not json").is_err());
    }

    /// A range reads as its top; a plain speed reads as itself; prose without a number is None,
    /// not zero — a chart must not draw calm where the feed said nothing.
    #[test]
    fn wind_speed_comes_out_of_the_prose() {
        assert_eq!(parse_wind_mph("10 mph"), Some(10.0));
        assert_eq!(parse_wind_mph("10 to 15 mph"), Some(15.0));
        assert_eq!(parse_wind_mph(""), None);
        assert_eq!(parse_wind_mph("calm"), None);
    }

    #[test]
    fn compass_points_become_degrees() {
        assert_eq!(parse_wind_deg("N"), Some(0.0));
        assert_eq!(parse_wind_deg("E"), Some(90.0));
        assert_eq!(parse_wind_deg("SW"), Some(225.0));
        assert_eq!(parse_wind_deg("NNW"), Some(337.5));
        assert_eq!(parse_wind_deg(""), None);
        assert_eq!(parse_wind_deg("variable"), None);
    }
}
