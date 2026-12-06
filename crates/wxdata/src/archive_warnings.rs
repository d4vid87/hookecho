//! Archived storm-based warning polygons from the Iowa Environmental Mesonet (IEM).
//!
//! The `sbw.py` GeoJSON service returns every storm-based warning valid at a given instant, so
//! scrubbing the archive timeline can overlay the warnings that were actually in effect then —
//! a "time machine" for warning polygons. Decoded into the same [`GeoFeature`] type as live
//! alerts, styled via [`alerts::event_style`].

use crate::alerts;
use crate::overlay::{for_each_feature, polygons_of, AlertInfo, GeoFeature};
use chrono::{DateTime, TimeDelta, Utc};

const SBW_URL: &str = "https://mesonet.agron.iastate.edu/geojson/sbw.py";
const SBW_INTERVAL_URL: &str = "https://mesonet.agron.iastate.edu/api/1/vtec/sbw_interval.geojson";
const WINDOW_SECONDS: i64 = 30 * 60;

pub fn window_start(scan: i64) -> i64 {
    scan.div_euclid(WINDOW_SECONDS) * WINDOW_SECONDS
}

struct Revision {
    feature: GeoFeature,
    begin: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
}

impl Revision {
    fn active_at(&self, time: DateTime<Utc>) -> bool {
        self.begin.is_some_and(|begin| begin <= time) && self.end.is_some_and(|end| time < end)
    }
}

/// Polygon revisions spanning one bounded archive request window.
pub struct WarningWindow {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    revisions: Vec<Revision>,
}

impl WarningWindow {
    pub fn features_at(&self, time: DateTime<Utc>) -> Option<Vec<GeoFeature>> {
        (self.start <= time && time < self.end).then(|| {
            self.revisions
                .iter()
                .filter(|revision| revision.active_at(time))
                .map(|revision| revision.feature.clone())
                .collect()
        })
    }
}

/// Map an IEM `phenomena` code to a human phenomenon name (as used in NWS event strings).
fn phenomenon(code: &str) -> &'static str {
    match code {
        "TO" => "Tornado",
        "SV" => "Severe Thunderstorm",
        "FF" => "Flash Flood",
        "MA" => "Marine",
        "EW" => "Extreme Wind",
        "SQ" => "Snow Squall",
        "DS" => "Dust Storm",
        _ => "Special Weather",
    }
}

/// Parse an IEM `sbw.py` GeoJSON payload into styled warning features.
pub fn parse(json: &str) -> anyhow::Result<Vec<GeoFeature>> {
    Ok(revisions(json)?
        .into_iter()
        .map(|revision| revision.feature)
        .collect())
}

fn revisions(json: &str) -> anyhow::Result<Vec<Revision>> {
    let mut out = Vec::new();
    for_each_feature(json, |geom, props| {
        let get = |k: &str| props.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let time = |legacy, interval| {
            get(legacy)
                .parse::<DateTime<Utc>>()
                .or_else(|_| get(interval).parse::<DateTime<Utc>>())
                .ok()
        };
        if !matches!(get("significance"), "" | "W") || matches!(get("status"), "CAN" | "UPG") {
            return;
        }
        let phenom = get("phenomena");
        let event = [get("ps"), get("event_label")]
            .into_iter()
            .find(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} Warning", phenomenon(phenom)));
        let (kind, rgb) = alerts::event_style(&event);
        let expires = time("expire", "utc_expire");
        let issue = time("issue", "utc_issue");
        let begin = time("polygon_begin", "utc_polygon_begin").or(issue);
        let end = time("polygon_end", "utc_polygon_end").or(expires);
        // eventid arrives as a number or a string depending on the service version.
        let eventid = props
            .get("eventid")
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v.to_string())
            })
            .unwrap_or_default();
        let id = format!(
            "{}-{}-{}-{}",
            get("wfo"),
            phenom,
            eventid,
            issue
                .or(begin)
                .map(|time| time.to_rfc3339())
                .unwrap_or_default()
        );
        // The point service also exposes max_* tags from the event's lifetime, including later revisions.
        let headline = match (props.get("is_emergency").and_then(|v| v.as_bool()), phenom) {
            (Some(true), "TO") => "Tornado Emergency".into(),
            (Some(true), "FF") => "Flash Flood Emergency".into(),
            _ if props.get("is_pds").and_then(|v| v.as_bool()) == Some(true) => {
                format!("Particularly Dangerous Situation {event}")
            }
            _ => event.clone(),
        };
        let detail = format!(
            "{}\n\nWFO: {}\nIssued: {}\nExpires: {}\n\nIEM archive",
            headline,
            get("wfo"),
            begin.map(|time| time.to_rfc3339()).unwrap_or_default(),
            expires.map(|time| time.to_rfc3339()).unwrap_or_default(),
        );
        let alert = AlertInfo {
            references: Vec::new(),
            nws_inline: false,
            vtec: None,
            id,
            event: event.clone(),
            headline,
            // The archive supplies the footprint and issuing office, but no area name.
            area: String::new(),
            description: detail.clone(),
            instruction: String::new(),
            provenance: Some(crate::overlay::AlertProvenance::new(
                "Iowa Environmental Mesonet",
                get("wfo"),
            )),
            sent_at: begin,
            expires,
            max_hail_in: None,
            max_wind: None,
            tornado_detection: props
                .get("tornadotag")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            damage_threat: ["damagetag", "floodtag_damage"]
                .into_iter()
                .find_map(|key| props.get(key).and_then(|v| v.as_str()))
                .map(str::to_owned),
            source: Some("IEM archive".into()),
            motion: None,
        };
        for poly in polygons_of(geom) {
            let feature = GeoFeature {
                rings: poly,
                fill: [rgb[0], rgb[1], rgb[2], 45],
                stroke: [rgb[0], rgb[1], rgb[2], 235],
                kind,
                title: event.clone(),
                detail: detail.clone(),
                alert: Some(alert.clone()),
            };
            out.push(Revision {
                feature,
                begin,
                end,
            });
        }
    })?;
    Ok(out)
}

/// Fetch the storm-based warnings valid at `ts` (an RFC3339 UTC instant).
pub async fn fetch(client: &reqwest::Client, ts: &str) -> anyhow::Result<Vec<GeoFeature>> {
    let time = ts.parse::<DateTime<Utc>>()?;
    Ok(
        revisions(&fetch_json(client, SBW_URL, &[("ts", ts)]).await?)?
            .into_iter()
            .filter(|revision| revision.active_at(time))
            .map(|revision| revision.feature)
            .collect(),
    )
}

fn parse_window(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    baseline: &str,
    changes: &str,
) -> anyhow::Result<WarningWindow> {
    // The point request supplies polygons already active at the window start. Only later
    // revisions belong to the interval result, whose rows lack the point service's impact tags.
    let mut active = revisions(baseline)?;
    active.retain(|revision| revision.active_at(start));
    active.extend(revisions(changes)?.into_iter().filter(|revision| {
        revision
            .begin
            .is_some_and(|begin| start < begin && begin < end)
    }));
    Ok(WarningWindow {
        start,
        end,
        revisions: active,
    })
}

pub async fn fetch_window(
    client: &reqwest::Client,
    start: DateTime<Utc>,
) -> anyhow::Result<WarningWindow> {
    let end = (start + TimeDelta::seconds(WINDOW_SECONDS)).min(Utc::now());
    let start_text = start.to_rfc3339();
    let end_text = end.to_rfc3339();
    let baseline_query = [("ts", start_text.as_str())];
    let interval_query = [
        ("begints", start_text.as_str()),
        ("endts", end_text.as_str()),
        ("only_new", "false"),
    ];
    let (baseline, changes) = futures_util::try_join!(
        fetch_json(client, SBW_URL, &baseline_query),
        fetch_json(client, SBW_INTERVAL_URL, &interval_query),
    )?;
    parse_window(start, end, &baseline, &changes)
}

async fn fetch_json(
    client: &reqwest::Client,
    url: &str,
    query: &[(&str, &str)],
) -> anyhow::Result<String> {
    Ok(client
        .get(crate::net::fetch_url(url))
        .timeout(crate::net::FEED_TIMEOUT)
        .query(query)
        .header("User-Agent", alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?)
}

const BYPOINT_URL: &str = "https://mesonet.agron.iastate.edu/json/vtec_events_bypoint.py";

/// One archived VTEC event that covered a point. The by-point service matches on the county/zone
/// (UGC) the point falls in, not on the storm-based polygon, so these are "county was warned"
/// counts — the same basis NWS uses when it talks about how often a place gets warned.
#[derive(Debug, Clone, PartialEq)]
pub struct PointEvent {
    pub issue: chrono::DateTime<chrono::Utc>,
    /// VTEC phenomenon code (`TO`, `SV`, `FF`, …).
    pub phenomena: String,
    /// VTEC significance (`W` warning, `A` watch, `Y` advisory).
    pub significance: String,
    /// Full product name, e.g. "Tornado Warning".
    pub name: String,
}

/// A fold of [`PointEvent`]s into the numbers the climatology card shows. Warnings only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointSummary {
    pub total: usize,
    /// Warning counts per product name, most frequent first.
    pub by_name: Vec<(String, usize)>,
    /// Earliest year with a warning on record (IEM's archive starts ~1986).
    pub first_year: Option<i32>,
    /// Calendar day (UTC) with the most warnings, and how many.
    pub worst_day: Option<(chrono::NaiveDate, usize)>,
    /// Year with the most warnings, and how many.
    pub busiest_year: Option<(i32, usize)>,
}

/// Parse a `vtec_events_bypoint.py` payload.
pub fn parse_point_events(json: &str) -> anyhow::Result<Vec<PointEvent>> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let mut out = Vec::new();
    for e in v["events"].as_array().into_iter().flatten() {
        let get = |k: &str| e.get(k).and_then(|x| x.as_str()).unwrap_or("");
        let Ok(issue) = chrono::DateTime::parse_from_rfc3339(get("issue")) else {
            continue;
        };
        out.push(PointEvent {
            issue: issue.with_timezone(&chrono::Utc),
            phenomena: get("phenomena").to_string(),
            significance: get("significance").to_string(),
            name: get("name").to_string(),
        });
    }
    Ok(out)
}

/// Fold events into per-name / per-year / worst-day counts, counting warnings (`significance == "W"`)
/// only — watches cover whole regions for hours and would swamp the picture.
pub fn summarize(events: &[PointEvent]) -> PointSummary {
    use std::collections::HashMap;
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    let mut by_year: HashMap<i32, usize> = HashMap::new();
    let mut by_day: HashMap<chrono::NaiveDate, usize> = HashMap::new();
    let mut total = 0;
    for e in events.iter().filter(|e| e.significance == "W") {
        total += 1;
        *by_name.entry(e.name.as_str()).or_default() += 1;
        *by_year.entry(chrono::Datelike::year(&e.issue)).or_default() += 1;
        *by_day.entry(e.issue.date_naive()).or_default() += 1;
    }
    let mut by_name: Vec<(String, usize)> = by_name
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    // Count descending, then name so equal counts keep a stable order.
    by_name.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    PointSummary {
        total,
        by_name,
        first_year: by_year.keys().copied().min(),
        worst_day: by_day.into_iter().max_by_key(|&(d, n)| (n, d)),
        busiest_year: by_year.into_iter().max_by_key(|&(y, n)| (n, y)),
    }
}

/// Fetch every archived VTEC event that covered `(lon, lat)`. `sdate`/`edate` are `YYYY-MM-DD`.
pub async fn fetch_point_events(
    client: &reqwest::Client,
    lon: f64,
    lat: f64,
    sdate: &str,
    edate: &str,
) -> anyhow::Result<Vec<PointEvent>> {
    let body = client
        .get(crate::net::fetch_url(BYPOINT_URL))
        .timeout(crate::net::FEED_TIMEOUT)
        .query(&[
            ("lon", lon.to_string().as_str()),
            ("lat", lat.to_string().as_str()),
            ("sdate", sdate),
            ("edate", edate),
        ])
        .header("User-Agent", alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_point_events(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::FeatureKind;

    fn revision(properties: serde_json::Value, west: f64) -> serde_json::Value {
        serde_json::json!({"type":"Feature", "properties": properties,
            "geometry":{"type":"Polygon","coordinates":[[[west,35.0],[west+1.0,35.0],
                [west+1.0,36.0],[west,35.0]]]}})
    }

    #[test]
    fn warning_window_replays_issuance_updates_cancellation_and_rewind() {
        let ts = |hhmm: &str| format!("2013-05-20T{hhmm}Z");
        let at = |hhmm: &str| ts(hhmm).parse().unwrap();
        let baseline = revision(
            serde_json::json!({"wfo":"OUN", "phenomena":"TO", "significance":"W",
            "status":"NEW", "eventid":27, "issue":ts("19:56:00"), "expire":ts("20:39:00"),
            "polygon_begin":ts("19:56:00"), "polygon_end":ts("20:19:12"),
            "max_is_emergency":true}),
            -98.0,
        );
        let row = |status, id, begin, end, west| {
            revision(
                serde_json::json!({"wfo":"OUN",
            "phenomena":"TO", "significance":"W", "status":status, "eventid":id,
            "utc_polygon_begin":ts(begin), "utc_polygon_end":ts(end),
            "utc_issue":ts("19:56:00"), "utc_expire":ts("20:39:00")}),
                west,
            )
        };
        let revised = row("CON", 27, "20:19:12", "20:27:00", -97.0);
        let cancelled = row("CAN", 27, "20:27:00", "20:39:00", -97.0);
        let issued = row("NEW", 28, "20:23:00", "20:26:00", -96.0);
        let pending_expiry = row("EXP", 28, "20:26:00", "20:28:00", -96.0);
        let collection = |features| {
            serde_json::json!({"type":"FeatureCollection", "features":features}).to_string()
        };
        let window = parse_window(
            at("20:00:00"),
            at("20:30:00"),
            &collection(vec![baseline]),
            &collection(vec![revised, cancelled, issued, pending_expiry]),
        )
        .unwrap();
        let active = |hhmm| window.features_at(at(hhmm)).unwrap();
        let west = |features: Vec<GeoFeature>| {
            let mut result: Vec<_> = features
                .into_iter()
                .map(|f| f.bbox().unwrap().0 as i32)
                .collect();
            result.sort();
            result
        };
        assert_eq!(west(active("20:12:25")), [-98]);
        assert_eq!(
            alerts::escalation(active("20:12:25")[0].alert.as_ref().unwrap()),
            0,
            "lifetime maximum would leak a later emergency into the early view"
        );
        assert_eq!(west(active("20:19:11")), [-98]);
        assert_eq!(west(active("20:19:12")), [-97]);
        assert_eq!(west(active("20:23:00")), [-97, -96]);
        assert_eq!(
            west(active("20:27:00")),
            [-96],
            "scheduled expiry remains in force"
        );
        assert!(active("20:28:00").is_empty());
        assert_eq!(
            west(active("20:19:11")),
            [-98],
            "rewinding restores the earlier polygon"
        );
        assert!(window.features_at(at("20:30:00")).is_none());
    }

    #[test]
    fn parses_tornado_and_severe() {
        let json = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature",
             "geometry":{"type":"Polygon","coordinates":[[[-98,35],[-97,35],[-97,36],[-98,35]]]},
             "properties":{"wfo":"OUN","phenomena":"TO","significance":"W","eventid":42,
               "issue":"2013-05-20T19:56:00+00:00","expire":"2013-05-20T20:39:00+00:00"}},
            {"type":"Feature",
             "geometry":{"type":"Polygon","coordinates":[[[-96,34],[-95,34],[-95,35],[-96,34]]]},
             "properties":{"wfo":"OUN","phenomena":"SV","significance":"W","eventid":43,
               "issue":"2013-05-20T19:50:00+00:00","expire":"2013-05-20T20:30:00+00:00"}}]}"#;
        let feats = parse(json).unwrap();
        assert_eq!(feats.len(), 2);
        let tor = &feats[0];
        assert_eq!(tor.kind, FeatureKind::Warning);
        assert_eq!(tor.stroke, [255, 0, 0, 235], "Tornado Warning red");
        assert_eq!(tor.title, "Tornado Warning");
        let a = tor.alert.as_ref().unwrap();
        assert_eq!(a.id, "OUN-TO-42-2013-05-20T19:56:00+00:00");
        assert!(a.area.is_empty());
        assert_eq!(a.sent_at.unwrap().to_rfc3339(), "2013-05-20T19:56:00+00:00");
        assert!(a.expires.is_some());
        assert_eq!(feats[1].title, "Severe Thunderstorm Warning");
    }

    // Trimmed from a real vtec_events_bypoint.py response for -97.5,35.2 (Norman, OK).
    const BYPOINT: &str = r#"{"events":[
        {"issue":"1986-03-10T03:40:00Z","expire":"1986-03-10T04:15:00Z","eventid":5,
         "phenomena":"SV","significance":"W","wfo":"OUN","name":"Severe Thunderstorm Warning",
         "ph_name":"Severe Thunderstorm","sig_name":"Warning","ugc":"OKC027"},
        {"issue":"2013-05-20T19:56:00Z","expire":"2013-05-20T20:39:00Z","eventid":42,
         "phenomena":"TO","significance":"W","wfo":"OUN","name":"Tornado Warning",
         "ph_name":"Tornado","sig_name":"Warning","ugc":"OKC027"},
        {"issue":"2013-05-20T21:10:00Z","expire":"2013-05-20T21:45:00Z","eventid":43,
         "phenomena":"TO","significance":"W","wfo":"OUN","name":"Tornado Warning",
         "ph_name":"Tornado","sig_name":"Warning","ugc":"OKC027"},
        {"issue":"2013-05-20T14:00:00Z","expire":"2013-05-21T02:00:00Z","eventid":211,
         "phenomena":"TO","significance":"A","wfo":"OUN","name":"Tornado Watch",
         "ph_name":"Tornado","sig_name":"Watch","ugc":"OKC027"}]}"#;

    #[test]
    fn summarizes_point_warning_history() {
        let ev = parse_point_events(BYPOINT).unwrap();
        assert_eq!(ev.len(), 4);
        let s = summarize(&ev);
        assert_eq!(s.total, 3, "the watch is not counted");
        assert_eq!(
            s.by_name,
            vec![
                ("Tornado Warning".to_string(), 2),
                ("Severe Thunderstorm Warning".to_string(), 1)
            ]
        );
        assert_eq!(s.first_year, Some(1986));
        assert_eq!(s.busiest_year, Some((2013, 2)));
        let (day, n) = s.worst_day.unwrap();
        assert_eq!((day.to_string().as_str(), n), ("2013-05-20", 2));
    }
}
