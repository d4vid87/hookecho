//! `--status`: what the weather is doing at the places you care about, printed to a terminal.
//!
//! The spots are your saved markers (home first), a `LAT,LON` given on the command line, or the
//! default radar site if you have neither. For each one: the nearest station's current conditions
//! and any active NWS alert whose polygon comes within that marker's watch radius.
//!
//! The report is a plain serializable struct so the `--serve` HTTP endpoint and the Home Assistant
//! component read exactly what the terminal prints — one collector, three renderings.

use crate::geo::KM_PER_MILE;
use serde::Serialize;
use wxdata::overlay::AlertInfo;

/// A place to report on.
#[derive(Debug, Clone)]
pub struct Spot {
    pub marker_id: Option<String>,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub radius_mi: f64,
    pub home: bool,
}

/// One alert, trimmed to what a status line can show.
#[derive(Debug, Clone, Serialize)]
pub struct AlertBrief {
    pub event: String,
    /// Expiry in the machine's local time, `HH:MM`, when the alert carries one.
    pub until: Option<String>,
    /// 0 if the polygon covers the spot, else how far its edge is.
    pub distance_km: f64,
    /// 0 plain … 3 tornado emergency / PDS (see `wxdata::alerts::escalation`).
    pub escalation: u8,
}

/// Everything known about one spot right now.
#[derive(Debug, Clone, Serialize)]
pub struct SpotStatus {
    /// Unix seconds when this report was assembled, independent of observation time.
    pub collected_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker_id: Option<String>,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub home: bool,
    pub station: Option<String>,
    pub temp_f: Option<f32>,
    pub dewpoint_f: Option<f32>,
    pub rh: Option<f32>,
    pub wind_kt: Option<f32>,
    pub gust_kt: Option<f32>,
    pub wind_dir: Option<String>,
    pub pressure_in: Option<f32>,
    pub alerts: Vec<AlertBrief>,
    /// False when fallback point lookups cannot establish coverage throughout the watch radius.
    pub alerts_complete: bool,
    /// The closest storm cell the nearest radar's algorithms are tracking, if there is one.
    /// Absent — not zero — when nothing is being tracked: "no storms" and "the feed is down"
    /// must not both read as a distance of nought.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nearest_cell: Option<CellBrief>,
}

/// A storm cell, as much of it as a dashboard needs.
#[derive(Debug, Clone, Serialize)]
pub struct CellBrief {
    /// SCIT id, e.g. "O7".
    pub id: String,
    pub distance_km: f64,
    /// Bearing from the spot to the cell, degrees clockwise from north.
    pub bearing_deg: f64,
    pub max_dbz: Option<f32>,
    pub hail_in: Option<f32>,
    /// Present when the radar flagged a tornadic vortex signature on this cell.
    pub tvs: Option<String>,
}

/// How to print the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Multi-line, one block per spot.
    Human,
    /// A single line for the home spot — status bars (polybar, i3, tmux).
    Line,
    /// The full report as JSON.
    Json,
}

/// The spots to report on: an explicit `LAT,LON`, else the saved markers (home first), else the
/// default radar site.
pub fn spots(settings: &crate::settings::Settings, point: Option<&str>) -> Vec<Spot> {
    if let Some(point) = point {
        let Some((lat, lon)) = parse_point(point) else { return Vec::new() };
        return vec![Spot {
            marker_id: None,
            name: format!("{lat:.3},{lon:.3}"),
            lat,
            lon,
            radius_mi: crate::settings::default_alert_radius_mi(),
            home: true,
        }];
    }
    if !settings.markers.is_empty() {
        let mut out: Vec<Spot> = settings
            .markers
            .iter()
            .map(|m| Spot {
                marker_id: Some(m.id.clone()),
                name: m.name.clone(),
                lat: m.lat,
                lon: m.lon,
                radius_mi: m.alert_radius_mi,
                home: m.home,
            })
            .collect();
        // Home first: `--line` reports it, and it leads the human output.
        out.sort_by_key(|s| !s.home);
        return out;
    }
    let site = wxdata::sites::site_by_id(&settings.default_site)
        .or_else(|| wxdata::sites::site_by_id("KTLX"));
    site.map(|s| {
        vec![Spot {
            marker_id: None,
            name: s.id.to_string(),
            lat: s.latitude as f64,
            lon: s.longitude as f64,
            radius_mi: crate::settings::default_alert_radius_mi(),
            home: true,
        }]
    })
    .unwrap_or_default()
}

/// `"35.3,-97.5"` → `(lat, lon)`.
fn parse_point(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    let (lat, lon) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// Fetch conditions and alerts for every spot.
///
/// Share the alert deadline with independent, bounded optional lookups. Keep
/// completed observations and inline warnings if zone resolution times out.
pub async fn collect(http: &reqwest::Client, spots: &[Spot]) -> anyhow::Result<Vec<SpotStatus>> {
    use futures_util::{stream, StreamExt};
    use std::collections::{HashMap, HashSet};
    use tokio::time::{timeout_at, Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(24);
    let points: Vec<_> = spots.iter().map(|s| (s.lat, s.lon)).collect();
    let sites: HashSet<_> = spots.iter().filter_map(|s| crate::geo::nearest_nexrad_site_id(s.lon, s.lat)).collect();
    let mut observations = vec![None; spots.len()];
    let mut cells = HashMap::new();
    let mut progress = None;
    let alerts = wxdata::alerts::collect_status_alerts(http, &points, &mut progress);
    let radar = async {
        let mut jobs = stream::iter(sites).map(|site| async move {
            let data = wxdata::level3::fetch_cells(http, &site).await;
            (site, data)
        }).buffer_unordered(3);
        while let Some((site, data)) = jobs.next().await { cells.insert(site, data); }
    };
    let batch = &wxdata::obs::LatestBatch::default();
    let weather = async {
        let mut jobs = stream::iter(spots.iter().enumerate()).map(|(i, spot)| async move {
            (i, observation(http, spot, batch).await)
        }).buffer_unordered(4);
        while let Some((i, data)) = jobs.next().await { observations[i] = data; }
    };
    let (result, _, _) = tokio::join!(
        timeout_at(deadline, alerts), timeout_at(deadline, radar), timeout_at(deadline, weather)
    );
    let complete = result.unwrap_or(Ok(false))?;
    let feats = progress.ok_or_else(|| anyhow::anyhow!("alert feed timed out"))?;
    let areas = alert_areas(&feats);
    Ok(spots.iter().zip(observations).map(|(spot, ob)| {
        status_for(spot, ob, nearby_alerts(spot, &areas), nearest_cell(spot, &cells), complete)
    }).collect())
}

struct AlertArea<'a> {
    feature: &'a wxdata::overlay::GeoFeature,
    bounds: (f64, f64, f64, f64),
}

fn alert_areas(features: &[wxdata::overlay::GeoFeature]) -> Vec<AlertArea<'_>> {
    features.iter().filter_map(|feature| {
        Some(AlertArea { feature, bounds: feature.bbox()? })
    }).collect()
}

fn nearby_alerts(spot: &Spot, areas: &[AlertArea<'_>]) -> Vec<AlertBrief> {
    let mut nearest = std::collections::HashMap::new();
    // Conservative padding for the same local projection as distance_km.
    let dy = spot.radius_mi * KM_PER_MILE / 111.0;
    let dx = dy / spot.lat.to_radians().cos().max(0.01);
    for area in areas {
        let (west, south, east, north) = area.bounds;
        let lon = wxdata::overlay::longitude_near(spot.lon, (west + east) / 2.0);
        if spot.lat < south - dy || spot.lat > north + dy || lon < west - dx || lon > east + dx {
            continue;
        }
        let f = area.feature;
        let Some(a) = f.alert.as_ref() else { continue };
        let km = f.distance_km(spot.lon, spot.lat);
        if km <= spot.radius_mi * KM_PER_MILE {
            let entry = nearest.entry(&a.id).or_insert_with(|| brief(a, km));
            entry.distance_km = entry.distance_km.min(km);
        }
    }
    let mut alerts: Vec<_> = nearest.into_values().collect();
    sort_alerts(&mut alerts);
    alerts
}

fn sort_alerts(alerts: &mut [AlertBrief]) {
    use crate::ui::alert_panel::severity_rank;
    alerts.sort_by(|a, b| {
        b.escalation.cmp(&a.escalation)
            .then_with(|| severity_rank(&b.event).cmp(&severity_rank(&a.event)))
            .then(a.distance_km.total_cmp(&b.distance_km))
            .then(a.event.cmp(&b.event))
    });
}

/// The closest tracked storm to `spot`, from the radar that covers it.
///
/// Cells are fetched per radar, not per spot, and memoized in `by_site` for this pass: three
/// markers in one county share one set of Level 3 round trips. A radar with nothing to say — or a
/// feed that is down — yields `None` rather than a zero.
fn nearest_cell(
    spot: &Spot,
    by_site: &std::collections::HashMap<String, Vec<wxdata::level3::Cell>>,
) -> Option<CellBrief> {
    let site = crate::geo::nearest_nexrad_site_id(spot.lon, spot.lat)?;
    by_site
        .get(&site)?
        .iter()
        // Standalone detections carry no cell id; they are not a storm to point at.
        .filter(|c| !c.title.is_empty())
        .map(|c| {
            let (km, bearing) = crate::geo::great_circle([spot.lon, spot.lat], [c.lon, c.lat]);
            (km, bearing, c)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(km, bearing, c)| CellBrief {
            id: c.title.clone(),
            distance_km: km,
            bearing_deg: bearing,
            max_dbz: c.max_dbz,
            hail_in: c.hail_in,
            tvs: c.tvs.clone(),
        })
}

/// The nearest station's latest observation, or `None` when there isn't one (offshore, OCONUS,
/// API down) — conditions are worth reporting when available and worth skipping when not.
///
async fn observation(
    http: &reqwest::Client,
    spot: &Spot,
    batch: &wxdata::obs::LatestBatch,
) -> Option<(String, wxdata::obs::Observation)> {
    match batch.fetch(http, spot.lat, spot.lon).await {
        Ok(s) => s.obs.into_iter().next().map(|o| (s.station_id, o)),
        Err(e) => {
            log::debug!("no observations for {}: {e}", spot.name);
            None
        }
    }
}

fn brief(a: &AlertInfo, distance_km: f64) -> AlertBrief {
    AlertBrief {
        event: a.event.clone(),
        until: a
            .expires
            .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string()),
        distance_km,
        escalation: wxdata::alerts::escalation(a),
    }
}

fn status_for(
    spot: &Spot,
    ob: Option<(String, wxdata::obs::Observation)>,
    alerts: Vec<AlertBrief>,
    nearest_cell: Option<CellBrief>,
    alerts_complete: bool,
) -> SpotStatus {
    let (station, o) = match ob {
        Some((id, o)) => (Some(id), Some(o)),
        None => (None, None),
    };
    SpotStatus {
        collected_at: chrono::Utc::now().timestamp(),
        marker_id: spot.marker_id.clone(),
        name: spot.name.clone(),
        lat: spot.lat,
        lon: spot.lon,
        home: spot.home,
        station,
        temp_f: o.as_ref().and_then(|o| o.temp_c).map(c_to_f),
        dewpoint_f: o.as_ref().and_then(|o| o.dewpoint_c).map(c_to_f),
        rh: o.as_ref().and_then(|o| o.rh),
        wind_kt: o.as_ref().and_then(|o| o.wind_kmh).map(kmh_to_kt),
        gust_kt: o.as_ref().and_then(|o| o.gust_kmh).map(kmh_to_kt),
        wind_dir: o
            .as_ref()
            .and_then(|o| o.wind_dir_deg)
            .map(|d| crate::geo::compass(d).to_string()),
        pressure_in: o
            .as_ref()
            .and_then(|o| o.slp_pa.or(o.pressure_pa))
            .map(|pa| pa / 3386.389),
        alerts,
        alerts_complete,
        nearest_cell,
    }
}

fn c_to_f(c: f32) -> f32 {
    c * 9.0 / 5.0 + 32.0
}

fn kmh_to_kt(kmh: f32) -> f32 {
    kmh / 1.852
}

/// Conditions as one phrase: `74°F 62%rh SW 12kt`. Empty when the station reported nothing.
fn conditions(s: &SpotStatus) -> String {
    let mut parts = Vec::new();
    if let Some(t) = s.temp_f {
        parts.push(format!("{t:.0}°F"));
    }
    if let Some(rh) = s.rh {
        parts.push(format!("{rh:.0}%rh"));
    }
    if let Some(kt) = s.wind_kt {
        let dir = s
            .wind_dir
            .as_deref()
            .map(|d| format!("{d} "))
            .unwrap_or_default();
        let gust = match s.gust_kt {
            Some(g) => format!(" G{g:.0}"),
            None => String::new(),
        };
        parts.push(if kt < 1.0 {
            "calm".to_string()
        } else {
            format!("{dir}{kt:.0}kt{gust}")
        });
    }
    parts.join(" ")
}

fn alert_phrase(a: &AlertBrief) -> String {
    let mark = if a.escalation >= 2 { "‼" } else { "⚠" };
    let until = match &a.until {
        Some(t) => format!(" until {t}"),
        None => String::new(),
    };
    let away = if a.distance_km > 0.5 {
        format!(" ({:.0} km away)", a.distance_km)
    } else {
        String::new()
    };
    format!("{mark} {}{until}{away}", a.event)
}

/// Multi-line report, one block per spot.
pub fn human(report: &[SpotStatus]) -> String {
    let mut out = String::new();
    for s in report {
        let mut head = format!("{}:", s.name);
        let c = conditions(s);
        if c.is_empty() {
            head.push_str(" no observations");
        } else {
            head.push(' ');
            head.push_str(&c);
        }
        if let Some(st) = &s.station {
            head.push_str(&format!(" ({st})"));
        }
        out.push_str(&head);
        out.push('\n');
        if !s.alerts_complete {
            out.push_str("  Alert coverage incomplete\n");
        }
        for a in &s.alerts {
            out.push_str(&format!("  {}\n", alert_phrase(a)));
        }
    }
    if out.is_empty() {
        out.push_str("no spots configured — add a marker or pass LAT,LON\n");
    }
    out
}

/// One line for the home spot (or the first one) — what a status bar has room for.
pub fn line(report: &[SpotStatus]) -> String {
    let Some(s) = report.iter().find(|s| s.home).or_else(|| report.first()) else {
        return String::new();
    };
    let c = conditions(s);
    let mut text = match s.alerts.first() {
        Some(a) if c.is_empty() => alert_phrase(a),
        Some(a) => format!("{c} · {}", alert_phrase(a)),
        None => c,
    };
    if !s.alerts_complete {
        if !text.is_empty() { text.push_str(" - "); }
        text.push_str("Alert coverage incomplete");
    }
    text
}

/// Fetch and print. Builds its own runtime — this runs instead of the GUI, not beside it.
pub fn run(spots: &[Spot], mode: Mode) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let report = rt.block_on(async {
        let http = reqwest::Client::new();
        collect(&http, spots).await
    })?;
    match mode {
        Mode::Human => print!("{}", human(&report)),
        Mode::Line => println!("{}", line(&report)),
        Mode::Json => println!("{}", serde_json::to_string_pretty(&report)?),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(name: &str, home: bool) -> Spot {
        Spot {
            marker_id: None,
            name: name.to_string(),
            lat: 35.5,
            lon: -97.5,
            radius_mi: 20.0,
            home,
        }
    }

    fn ob() -> wxdata::obs::Observation {
        wxdata::obs::Observation {
            time: None,
            temp_c: Some(23.3),
            dewpoint_c: Some(16.7),
            rh: Some(62.0),
            wind_kmh: Some(22.2),
            gust_kmh: None,
            wind_dir_deg: Some(225.0),
            pressure_pa: None,
            slp_pa: None,
        }
    }

    fn warning() -> AlertBrief {
        AlertBrief {
            event: "Tornado Warning".into(),
            until: Some("14:30".into()),
            distance_km: 0.0,
            escalation: 2,
        }
    }

    #[test]
    fn multipart_alert_uses_nearest_polygon_in_either_order() {
        let mut features = wxdata::alerts::parse_alerts(r#"{
          "type":"FeatureCollection","features":[{"type":"Feature",
          "properties":{"id":"alert1","event":"Tornado Warning"},
          "geometry":{"type":"MultiPolygon","coordinates":[
            [[[-97.4,35.4],[-97.3,35.4],[-97.3,35.6],[-97.4,35.6],[-97.4,35.4]]],
            [[[-97.6,35.4],[-97.45,35.4],[-97.45,35.6],[-97.6,35.6],[-97.6,35.4]]]
          ]}}]}"#).unwrap();
        assert_eq!(features.len(), 2);
        for _ in 0..2 {
            let alerts = nearby_alerts(&spot("Home", true), &alert_areas(&features));
            assert_eq!(alerts.len(), 1);
            assert_eq!(alerts[0].distance_km, 0.0);
            features.reverse();
        }
    }

    #[test]
    fn warning_outranks_nearby_advisory() {
        let mut entries = [warning(), warning()];
        entries[0].event = "Wind Advisory".into();
        entries[0].distance_km = 0.0;
        entries[0].escalation = 0;
        entries[1].distance_km = 5.0;
        entries[1].escalation = 0;
        sort_alerts(&mut entries);
        assert_eq!(entries[0].event, "Tornado Warning");
    }

    #[test]
    fn human_report_has_a_block_per_spot() {
        let report = vec![
            status_for(
                &spot("Home", true),
                Some(("KOKC".into(), ob())),
                vec![warning()],
                None,
                true,
            ),
            status_for(&spot("Cabin", false), None, vec![], None, true),
        ];
        let text = human(&report);
        assert_eq!(
            text,
            "Home: 74°F 62%rh SW 12kt (KOKC)\n  ‼ Tornado Warning until 14:30\nCabin: no observations\n"
        );
    }

    #[test]
    fn line_reports_home_even_when_it_is_not_first() {
        let report = vec![
            status_for(&spot("Cabin", false), None, vec![], None, true),
            status_for(
                &spot("Home", true),
                Some(("KOKC".into(), ob())),
                vec![warning()],
                None,
                true,
            ),
        ];
        assert_eq!(
            line(&report),
            "74°F 62%rh SW 12kt · ‼ Tornado Warning until 14:30"
        );
    }

    #[test]
    fn line_without_alerts_is_just_conditions() {
        let report = vec![status_for(
            &spot("Home", true),
            Some(("KOKC".into(), ob())),
            vec![],
            None,
            true,
        )];
        assert_eq!(line(&report), "74°F 62%rh SW 12kt");
        assert!(line(&[]).is_empty());
    }

    #[test]
    fn json_keeps_the_field_names_the_ha_component_reads() {
        let report = vec![status_for(
            &spot("Home", true),
            Some(("KOKC".into(), ob())),
            vec![warning()],
            None,
            false,
        )];
        let v: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&report).unwrap()).unwrap();
        assert_eq!(v[0]["name"], "Home");
        assert_eq!(v[0]["station"], "KOKC");
        assert_eq!(v[0]["home"], true);
        assert!((v[0]["temp_f"].as_f64().unwrap() - 73.94).abs() < 0.01);
        assert_eq!(v[0]["wind_dir"], "SW");
        assert_eq!(v[0]["alerts"][0]["event"], "Tornado Warning");
        assert_eq!(v[0]["alerts"][0]["escalation"], 2);
        assert_eq!(v[0]["alerts_complete"], false);
        // A station that reported nothing serializes as null, not as a zero.
        let empty = status_for(&spot("Cabin", false), None, vec![], None, true);
        let v = serde_json::to_value(&empty).unwrap();
        assert_eq!(v["alerts_complete"], true);
        assert!(v["temp_f"].is_null() && v["station"].is_null());
        // No tracked storms: the key is absent, so a consumer says "unavailable" rather than
        // reading a distance of zero as "on top of you".
        assert!(v.get("nearest_cell").is_none());
        let stormy = status_for(
            &spot("Home", true),
            None,
            vec![],
            Some(CellBrief {
                id: "O7".into(),
                distance_km: 12.5,
                bearing_deg: 220.0,
                max_dbz: Some(62.0),
                hail_in: Some(1.75),
                tvs: None,
            }),
            true,
        );
        let v = serde_json::to_value(&stormy).unwrap();
        assert_eq!(v["nearest_cell"]["id"], "O7");
        assert_eq!(v["nearest_cell"]["distance_km"], 12.5);
        assert_eq!(v["nearest_cell"]["hail_in"], 1.75);
    }

    #[test]
    fn missing_fields_shrink_the_phrase() {
        let sparse = wxdata::obs::Observation {
            temp_c: Some(10.0),
            ..ob()
        };
        let mut sparse = sparse;
        sparse.rh = None;
        sparse.wind_kmh = None;
        let s = status_for(
            &spot("Home", true),
            Some(("KXYZ".into(), sparse)),
            vec![],
            None,
            true,
        );
        assert_eq!(conditions(&s), "50°F");
    }

    #[test]
    fn explicit_point_beats_markers() {
        let mut settings = crate::settings::Settings::default();
        settings.markers.push(crate::settings::Marker {
            id: crate::settings::new_marker_id(),
            name: "Home".into(),
            lat: 1.0,
            lon: 2.0,
            icon: None,
            alert_radius_mi: 20.0,
            video_url: String::new(),
            home: true,
        });
        let s = spots(&settings, Some("35.3,-97.5"));
        assert_eq!(s.len(), 1);
        assert!((s[0].lat - 35.3).abs() < 1e-9 && (s[0].lon + 97.5).abs() < 1e-9);
        for invalid in ["not-a-point", "91,0", "0,181", "NaN,0", "0,inf"] {
            assert!(spots(&settings, Some(invalid)).is_empty());
        }
    }

    #[test]
    fn markers_report_home_first_and_empty_settings_use_the_default_site() {
        let mut settings = crate::settings::Settings::default();
        settings.markers = vec![
            crate::settings::Marker {
                id: crate::settings::new_marker_id(),
                name: "Cabin".into(),
                lat: 1.0,
                lon: 2.0,
                icon: None,
                alert_radius_mi: 30.0,
                video_url: String::new(),
                home: false,
            },
            crate::settings::Marker {
                id: crate::settings::new_marker_id(),
                name: "Home".into(),
                lat: 3.0,
                lon: 4.0,
                icon: None,
                alert_radius_mi: 20.0,
                video_url: String::new(),
                home: true,
            },
        ];
        let s = spots(&settings, None);
        assert_eq!(s[0].name, "Home");
        assert_eq!(s[1].radius_mi, 30.0);

        let bare = crate::settings::Settings::default();
        let s = spots(&bare, None);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, bare.default_site);
    }

    #[test]
    #[ignore = "network"]
    fn live_status_runs() {
        run(&[spot("Home", true)], Mode::Human).unwrap();
    }
}
