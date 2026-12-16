//! Archived storm-based warning polygons from the Iowa Environmental Mesonet (IEM).
//!
//! The `sbw.py` GeoJSON service returns every storm-based warning valid at a given instant, so
//! scrubbing the archive timeline can overlay the warnings that were actually in effect then —
//! a "time machine" for warning polygons. Decoded into the same [`GeoFeature`] type as live
//! alerts, styled via [`alerts::event_style`].

use crate::alerts;
use crate::overlay::{for_each_feature, polygons_of, AlertInfo, GeoFeature};
use chrono::{DateTime, Datelike, TimeDelta, Utc};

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
    status: RevisionStatus,
    product_id: Option<String>,
}

impl Revision {
    fn active_at(&self, time: DateTime<Utc>) -> bool {
        !matches!(self.status, RevisionStatus::Cancelled | RevisionStatus::Upgraded)
            && self.begin.is_some_and(|begin| begin <= time) && self.end.is_some_and(|end| time < end)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RevisionStatus { Issued, Revised, Cancelled, Upgraded, Expiring }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WarningEventKind { Issued, Revised, Escalated, Upgraded, Cancelled, Expired, Ended }

impl WarningEventKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Issued => "Warning issued",
            Self::Revised => "Warning revised",
            Self::Escalated => "Warning threat upgraded",
            Self::Upgraded => "Warning replaced by upgrade",
            Self::Cancelled => "Warning cancelled",
            Self::Expired => "Warning expired",
            Self::Ended => "Warning ended",
        }
    }
}

pub struct WarningEvent<'a> {
    pub at: DateTime<Utc>,
    pub kind: WarningEventKind,
    pub feature: &'a GeoFeature,
    pub product_id: Option<&'a str>,
}

/// Polygon revisions spanning one bounded archive request window.
pub struct WarningWindow {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    revisions: Vec<Revision>,
    events: Vec<(DateTime<Utc>, WarningEventKind, usize)>,
}

impl WarningWindow {
    pub fn covered_until(&self) -> DateTime<Utc> { self.end }

    pub fn features_at(&self, time: DateTime<Utc>) -> Option<Vec<GeoFeature>> {
        (self.start <= time && time < self.end).then(|| {
            self.revisions
                .iter()
                .filter(|revision| revision.active_at(time))
                .map(|revision| revision.feature.clone())
                .collect()
        })
    }

    /// Test a report against the event's footprint at occurrence, including all
    /// disjoint parts. Outside the window we do not know whether it matched.
    pub fn event_contains_at(&self, event: &str, at: DateTime<Utc>, lon: f64, lat: f64) -> Option<bool> {
        (self.start <= at && at < self.end).then(|| self.revisions.iter().any(|revision| {
            revision.active_at(at)
                && revision.feature.alert.as_ref().is_some_and(|alert| alert.id == event)
                && revision.feature.contains(lon, lat)
        }))
    }

    /// One event can have multiple footprint parts. Spatial consumers filter first, then dedupe.
    pub fn events(&self) -> impl Iterator<Item = WarningEvent<'_>> {
        self.events.iter().map(|&(at, kind, index)| WarningEvent {
            at,
            kind,
            feature: &self.revisions[index].feature,
            product_id: (kind != WarningEventKind::Ended || self.revisions[index].status == RevisionStatus::Upgraded)
                .then(|| self.revisions[index].product_id.as_deref()).flatten(),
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
        .filter(|revision| !matches!(revision.status, RevisionStatus::Cancelled | RevisionStatus::Upgraded))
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
        if !matches!(get("significance"), "" | "W") {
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
        let status = match get("status") {
            "NEW" => RevisionStatus::Issued,
            "CAN" => RevisionStatus::Cancelled,
            "UPG" => RevisionStatus::Upgraded,
            "EXP" => RevisionStatus::Expiring,
            "" if begin == issue => RevisionStatus::Issued,
            _ => RevisionStatus::Revised,
        };
        let product_id = get("product_id");
        let product_id = (!product_id.is_empty() && product_id.len() <= 64
            && product_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'))
            .then(|| product_id.to_owned());
        // eventid arrives as a number or a string depending on the service version.
        let eventid = props
            .get("eventid")
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v.to_string())
            })
            .unwrap_or_default();
        // IEM identifies an event rather than a CAP message. Use the same event key where its
        // source fields identify it, without inventing a raw P-VTEC line or an issuing office.
        let id = archive_event_key(props, &eventid, issue, product_id.as_deref()).unwrap_or_else(|| format!(
            "{}-{}-{}-{}", get("wfo"), phenom, eventid,
            issue.or(begin).map(|time| time.to_rfc3339()).unwrap_or_default()
        ));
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
            statement_headline: None,
            county_codes: Vec::new(), nws_inline: false,
            vtec: None,
            id,
            event: event.clone(),
            headline,
            area: get("locations").to_owned(),
            description: detail.clone(),
            instruction: String::new(),
            provenance: Some(crate::overlay::AlertProvenance::new(
                "Iowa Environmental Mesonet",
                get("wfo"),
            )),
            sent_at: begin,
            timing: None,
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
                status,
                product_id: product_id.clone(),
            });
        }
    })?;
    Ok(out)
}

fn archive_event_key(
    props: &serde_json::Map<String, serde_json::Value>, eventid: &str,
    issue: Option<DateTime<Utc>>, product_id: Option<&str>,
) -> Option<String> {
    let get = |key| props.get(key).and_then(serde_json::Value::as_str);
    let wfo = get("wfo")?;
    let phenomenon = get("phenomena")?;
    let significance = get("significance").filter(|value| *value == "W")?;
    let office = match wfo.len() {
        4 => wfo,
        3 => product_id?.split('-').nth(1).filter(|full| full.ends_with(wfo))?,
        _ => return None,
    };
    if office.len() != 4 || !office.bytes().all(|byte| byte.is_ascii_uppercase())
        || phenomenon.len() != 2 || !phenomenon.bytes().all(|byte| byte.is_ascii_uppercase())
    {
        return None;
    }
    let etn = eventid.parse::<u16>().ok().filter(|value| (1..=9999).contains(value))?;
    let declared_year = props.get("year").and_then(|value|
        value.as_i64().and_then(|year| u16::try_from(year).ok()).or_else(|| value.as_str()?.parse().ok()));
    let issue_year = issue.and_then(|time| u16::try_from(time.year()).ok());
    if declared_year.zip(issue_year).is_some_and(|(a, b)| a != b) { return None; }
    let year = declared_year.or(issue_year).filter(|year| (2000..=2099).contains(year))?;
    Some(crate::vtec::Vtec {
        action: crate::vtec::Action::parse(get("status").unwrap_or_default()),
        office: office.to_owned(), phenomenon: phenomenon.to_owned(), significance: significance.to_owned(), etn, year,
    }.event_key())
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
    let mut revisions_at_window = revisions(baseline)?;
    revisions_at_window.retain(|revision| revision.active_at(start));
    for revision in revisions(changes)? {
        let Some(begin) = revision.begin.filter(|&begin| start <= begin && begin < end) else { continue; };
        if begin == start {
            if let Some(previous) = revisions_at_window.iter_mut().find(|previous| previous.begin == revision.begin
                && previous.status == revision.status
                && previous.feature.alert.as_ref().map(|info| &info.id) == revision.feature.alert.as_ref().map(|info| &info.id)
                && previous.feature.rings == revision.feature.rings)
            {
                if previous.product_id.is_none() { previous.product_id = revision.product_id; }
                if let Some(info) = previous.feature.alert.as_mut().filter(|info| info.area.is_empty()) {
                    if let Some(change) = revision.feature.alert { info.area = change.area; }
                }
                continue;
            }
        }
        revisions_at_window.push(revision);
    }
    let events = warning_events(start, end, &revisions_at_window);
    Ok(WarningWindow { start, end, revisions: revisions_at_window, events })
}

fn warning_events(
    start: DateTime<Utc>, end: DateTime<Utc>, revisions: &[Revision],
) -> Vec<(DateTime<Utc>, WarningEventKind, usize)> {
    let starts: std::collections::HashSet<_> = revisions.iter().filter_map(|revision|
        Some((revision.feature.alert.as_ref()?.id.as_str(), revision.begin?))).collect();
    let mut events = Vec::new();
    for (index, revision) in revisions.iter().enumerate() {
        let Some(alert) = &revision.feature.alert else { continue; };
        let kind = match revision.status {
            RevisionStatus::Issued => Some(WarningEventKind::Issued),
            RevisionStatus::Revised => Some(if revision.begin.and_then(|at| revisions.iter()
                .filter(|old| old.begin.is_some_and(|begin| begin < at) && old.end == Some(at))
                .filter_map(|old| old.feature.alert.as_ref().filter(|info| info.id == alert.id).map(alerts::escalation))
                .max()).is_some_and(|old| alerts::escalation(alert) > old)
            { WarningEventKind::Escalated } else { WarningEventKind::Revised }),
            RevisionStatus::Cancelled => Some(WarningEventKind::Cancelled),
            RevisionStatus::Upgraded => Some(WarningEventKind::Upgraded),
            RevisionStatus::Expiring => None,
        };
        if let Some((at, kind)) = revision.begin.zip(kind).filter(|(at, _)| start <= *at && *at < end) {
            events.push((at, kind, index));
        }
        if matches!(revision.status, RevisionStatus::Cancelled | RevisionStatus::Upgraded) {
            continue;
        }
        if let Some(at) = revision.end.filter(|at| start <= *at && *at <= end
            && !starts.contains(&(alert.id.as_str(), *at)))
        {
            // An early cancellation can rewrite the final expiry while leaving the last row CON.
            let kind = if revision.status == RevisionStatus::Expiring {
                WarningEventKind::Expired
            } else { WarningEventKind::Ended };
            events.push((at, kind, index));
        }
    }
    events.sort_unstable();
    events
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
        let markers: Vec<_> = window.events().map(|event| (event.at, event.kind)).collect();
        assert_eq!(markers, [
            (at("20:19:12"), WarningEventKind::Revised),
            (at("20:23:00"), WarningEventKind::Issued),
            (at("20:27:00"), WarningEventKind::Cancelled),
            (at("20:28:00"), WarningEventKind::Expired),
        ]);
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
        let event = active("20:12:25")[0].alert.as_ref().unwrap().event_key();
        let inside = |time| window.event_contains_at(&event, at(time), -97.25, 35.25);
        assert_eq!(inside("20:19:11"), Some(true));
        assert_eq!(inside("20:19:12"), Some(false));
        assert_eq!(inside("20:30:00"), None);
        assert_eq!(window.event_contains_at(&event, at("20:24:00"), -95.25, 35.25), Some(false));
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
    fn early_end_without_a_status_is_not_labelled_cancellation() {
        let issue = "2013-05-20T20:00:00Z";
        let end = "2013-05-20T20:13:00Z";
        let feature = revision(serde_json::json!({
            "wfo":"OUN", "phenomena":"TO", "significance":"W", "eventid":26,
            "status":"NEW", "utc_issue":issue, "utc_polygon_begin":issue,
            "utc_expire":"2013-05-20T20:30:00Z", "utc_polygon_end":end,
            "product_id":"201305202000-KOUN-WFUS54-TOROUN"
        }), -98.0);
        let collection = |features| serde_json::json!({"type":"FeatureCollection", "features":features}).to_string();
        let window = parse_window(issue.parse().unwrap(), "2013-05-20T20:30:00Z".parse().unwrap(),
            &collection(vec![feature.clone()]), &collection(vec![feature])).unwrap();
        let markers: Vec<_> = window.events().collect();
        assert_eq!(markers.len(), 2);
        assert_eq!(markers[0].kind, WarningEventKind::Issued);
        assert_eq!(markers[1].at, end.parse::<DateTime<Utc>>().unwrap());
        assert_eq!(markers[1].kind, WarningEventKind::Ended);
        assert_eq!(markers[0].product_id, Some("201305202000-KOUN-WFUS54-TOROUN"));
        assert!(markers[1].product_id.is_none());
    }

    #[test]
    fn archive_event_identity_matches_the_live_cap_warning() {
        let source = revision(serde_json::json!({"wfo":"OUN", "phenomena":"TO", "significance":"W",
            "status":"CON", "eventid":26, "year":2013, "utc_issue":"2013-05-20T20:01:00Z",
            "utc_polygon_begin":"2013-05-20T20:09:00Z", "utc_expire":"2013-05-20T20:45:00Z",
            "product_id":"201305202009-KOUN-WWUS54-SVSOUN"}), -98.0);
        let mut live = source.clone();
        live["properties"] = serde_json::json!({"id":"live-message-26", "event":"Tornado Warning",
            "parameters":{"VTEC":["/O.NEW.KOUN.TO.W.0026.130520T2001Z-130520T2045Z/"]}});
        let live = alerts::parse_alerts(&live.to_string()).unwrap().remove(0).alert.unwrap();
        let archived = parse(&source.to_string()).unwrap().remove(0).alert.unwrap();
        assert_eq!(archived.event_key(), live.event_key());
        let mut missing_office_identity = source;
        missing_office_identity["properties"].as_object_mut().unwrap().remove("product_id");
        let unverified = parse(&missing_office_identity.to_string()).unwrap().remove(0).alert.unwrap();
        assert_ne!(unverified.event_key(), live.event_key());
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
