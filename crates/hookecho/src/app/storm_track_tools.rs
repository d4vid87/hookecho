use super::Motion;
use crate::elevation::{self, BeamSite};
use crate::geo::{destination_point, great_circle};
use crate::render::mercator::{lonlat_to_world, world_to_lonlat};
use chrono::{DateTime, Duration, Utc};
use std::sync::mpsc;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum TrackTool {
    Roads,
    Coverage,
    Offices,
}

#[derive(Clone, PartialEq)]
pub(in crate::app) struct TrackPoint {
    pub point: [f64; 2],
    pub at: DateTime<Utc>,
}

pub(super) fn projected_track(motion: Motion<'_>, scan: DateTime<Utc>, live: bool) -> Vec<TrackPoint> {
    let Some(at) = motion.at.filter(|&at| at <= scan && scan - at <= Duration::minutes(15)) else {
        return Vec::new();
    };
    let Some(&origin) = motion.origins.first() else { return Vec::new(); };
    if !(-180.0..=180.0).contains(&origin[0]) || !(-85.0..=85.0).contains(&origin[1])
        || !(0.0..360.0).contains(&motion.direction) || !motion.speed.is_finite() || motion.speed <= 1.0 {
        return Vec::new();
    }
    let start = if live { scan.max(Utc::now()) } else { scan };
    let end = (at + Duration::minutes(crate::rain_arrival::MAX_MIN as i64))
        .min(motion.expires.unwrap_or(DateTime::<Utc>::MAX_UTC));
    if start >= end { return Vec::new(); }
    let make = |time: DateTime<Utc>| {
        let km = (time - at).num_milliseconds() as f64 / 3_600_000.0 * f64::from(motion.speed) * 1.852;
        let point = destination_point(origin, f64::from(motion.direction), km);
        TrackPoint { point: [(point[0] + 180.0).rem_euclid(360.0) - 180.0, point[1]], at: time }
    };
    let mut points: Vec<_> = (0..9).map(|slot| start + Duration::minutes(slot * 5))
        .take_while(|&time| time < end).map(make).collect();
    points.push(make(end));
    points
}

pub(in crate::app) struct Crossing {
    pub name: String,
    pub junction: Option<String>,
    pub at: DateTime<Utc>,
    pub point: [f64; 2],
    segment: [[f64; 2]; 2],
}

#[derive(Clone, Copy)]
enum BeamReading {
    Usable(f64),
    Blocked,
    Unknown,
}

#[derive(PartialEq)]
struct Office {
    office: String,
    state: Option<String>,
}

pub(super) struct TrackDetails {
    tool: TrackTool,
    scan: DateTime<Utc>,
    observed: [f64; 2],
    rx: mpsc::Receiver<anyhow::Result<TrackResult>>,
    work: futures_util::future::AbortHandle,
    result: Option<anyhow::Result<TrackResult>>,
}

enum TrackResult {
    Roads(Vec<Crossing>, bool),
    Coverage(String, Vec<(TrackPoint, BeamReading)>),
    Offices(TrackPoint, Option<Office>, TrackPoint, Option<Office>),
}

impl Drop for TrackDetails {
    fn drop(&mut self) { self.work.abort(); }
}

impl TrackDetails {
    pub(super) fn start(
        app: &mut super::HookEchoApp,
        pane: usize,
        ctx: &egui::Context,
        tool: TrackTool,
        track: Vec<TrackPoint>,
        observed: [f64; 2],
        scan: DateTime<Utc>,
    ) -> Self {
        let http = app.http.clone();
        let view = &app.views[pane];
        let scope = view.displayed_station().and_then(wxdata::sites::site_by_id)
            .zip(view.volume.as_ref().filter(|_| view.retained_station.is_none()))
            .filter(|(site, _)| wxdata::sites::is_nexrad(site.id))
            .map(|(site, volume)| (site, volume.elevations.clone()));
        let template = app.pane_vtiles[pane].offline_template();
        let repaint = ctx.clone();
        ctx.request_repaint();
        let (tx, rx) = mpsc::channel();
        let work = app.spawner.spawn_abortable(async move {
            let result = wxdata::task::timeout(std::time::Duration::from_secs(70), async move {
                match tool {
                    TrackTool::Roads => track_places(&http, template, &track, 0.0).await
                        .map(|(crossings, _, complete)| TrackResult::Roads(crossings, complete)),
                    TrackTool::Coverage => {
                        let (site, mut elevations) = scope.ok_or_else(|| anyhow::anyhow!("WSR-88D elevation data is unavailable."))?;
                        elevations.retain(|elevation| elevation.is_finite());
                        elevations.sort_by(f32::total_cmp);
                        let beam = BeamSite {
                            lon: f64::from(site.longitude), lat: f64::from(site.latitude),
                            ground_m: f64::from(site.elevation_meters),
                            tower_m: wxdata::towers::tower_m(site.id), tilt_deg: 0.0,
                        };
                        let mut profile = Vec::new();
                        for point in track {
                            let reading = beam_at(&http, beam, &elevations, point.point).await;
                            profile.push((point, reading));
                        }
                        Ok(TrackResult::Coverage(site.id.to_owned(), profile))
                    }
                    TrackTool::Offices => {
                        let end = track.last().cloned().ok_or_else(|| anyhow::anyhow!("The track is unavailable."))?;
                        let current = TrackPoint { point: observed, at: track[0].at };
                        let office = |point| {
                            let http = &http;
                            async move { wxdata::afd::point_office(http, point).await.ok().map(|(office, state)| Office { office, state }) }
                        };
                        let (first, last) = futures_util::join!(office(current.point), office(end.point));
                        Ok(TrackResult::Offices(current, first, end, last))
                    }
                }
            }).await;
            let _ = tx.send(result.and_then(|value| value));
            repaint.request_repaint();
        });
        Self { tool, scan, observed, rx, work, result: None }
    }

    pub(super) fn office_moved(&self, scan: DateTime<Utc>, observed: [f64; 2]) -> bool {
        self.tool == TrackTool::Offices && self.result.is_some()
            && scan - self.scan >= Duration::seconds(60)
            && great_circle(observed, self.observed).0 >= 0.5
    }

    pub(super) fn poll(&mut self) {
        if self.result.is_none() {
            self.result = match self.rx.try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!("The request ended before returning data."))),
            };
        }
    }

    pub(super) fn show(
        &self, ui: &mut egui::Ui, scan: DateTime<Utc>, time: impl Fn(DateTime<Utc>) -> String,
        alerts: &[wxdata::overlay::GeoFeature],
    ) -> Option<crate::ui::warning_window::WarnCard> {
        let Some(result) = &self.result else {
            ui.spinner();
            ui.weak("Checking the projected track…");
            return None;
        };
        let result = match result {
            Ok(result) => result,
            Err(error) => { ui.weak(error.to_string()); return None; }
        };
        match result {
            TrackResult::Roads(crossings, complete) => {
                ui.strong("Estimated highway crossings");
                let mut visible = false;
                for crossing in crossings.iter().filter(|item| item.at >= scan) {
                    visible = true;
                    let (begin, end) = crossing_window(crossing.at);
                    ui.label(format!("{} · {}–{}", crossing.name, time(begin), time(end)));
                    if let Some(junction) = &crossing.junction {
                        ui.weak(format!("Near the junction with {junction}"));
                    }
                }
                if !visible { ui.weak(if *complete { "No named crossings found along this track." } else { "Road geometry is unavailable for part of this track." }); }
                if visible && !complete { ui.weak("Road coverage is partial."); }
            }
            TrackResult::Coverage(site, profile) => {
                ui.small(format!("{site} · Lowest usable beam above radar"));
                if profile.last().is_none_or(|(point, _)| point.at < scan) {
                    ui.weak("This projection has ended. Open beam coverage again for the current track.");
                }
                for (point, reading) in profile.iter().filter(|(point, _)| point.at >= scan) {
                    ui.label(format!("{} · {}", time(point.at), match reading {
                        BeamReading::Usable(km) => format!("{km:.1} km"),
                        BeamReading::Blocked => "Blocked".to_owned(),
                        BeamReading::Unknown => "Coverage unknown".to_owned(),
                    }));
                }
            }
            TrackResult::Offices(from, here, to, next) => {
                ui.strong("Forecast offices along track");
                let mut seen = std::collections::HashSet::new();
                for (label, point, office) in [("Current", from, here), ("Projected", to, next)] {
                    let Some(office) = office else { ui.weak(format!("{label} office unavailable")); continue; };
                    if label == "Projected" && here.as_ref() == Some(office) { continue; }
                    let state = office.state.as_deref().map(|state| format!(", {state}")).unwrap_or_default();
                    ui.label(format!("{label} · {}{state}", office.office));
                    for feature in alerts.iter().filter(|feature| feature.distance_km(point.point[0], point.point[1]) == 0.0) {
                        let Some(alert) = &feature.alert else { continue; };
                        let Some(vtec) = alert.vtec.as_deref().and_then(wxdata::vtec::Vtec::parse) else { continue; };
                        if vtec.office.strip_prefix('K').unwrap_or(&vtec.office) != office.office
                            || !seen.insert(alert.id.as_str()) { continue; }
                        if ui.button(&feature.title).clicked() {
                            return crate::ui::warning_window::WarnCard::from_feature(feature);
                        }
                    }
                }
            }
        }
        None
    }

    pub(super) fn paint(&self, painter: &egui::Painter, camera: crate::render::mercator::Camera, rect: egui::Rect, scan: DateTime<Utc>) {
        let Some(Ok(TrackResult::Roads(crossings, _))) = &self.result else { return; };
        for crossing in crossings.iter().filter(|item| item.at >= scan) {
            let segment = crossing.segment.map(|[lon, lat]| {
                let (x, y) = camera.world_to_screen(lonlat_to_world(lon, lat), (rect.width(), rect.height()));
                rect.min + egui::vec2(x, y)
            });
            if segment.iter().all(|point| point.is_finite()) {
                let painter = painter.with_clip_rect(rect);
                painter.line_segment(segment, egui::Stroke::new(5.0, egui::Color32::BLACK));
                painter.line_segment(segment, egui::Stroke::new(2.5, egui::Color32::GOLD));
            }
        }
    }
}

async fn beam_at(http: &reqwest::Client, site: BeamSite, elevations: &[f32], target: [f64; 2]) -> BeamReading {
    let center = [site.lon, site.lat];
    let (distance, azimuth) = great_circle(center, target);
    if distance <= 0.0 || elevation::coverage_at(site, target, f64::NEG_INFINITY).is_none() || elevations.is_empty() {
        return BeamReading::Unknown;
    }
    let mut occult = f64::NEG_INFINITY;
    let antenna = site.ground_m + site.tower_m;
    let mut range = distance.min(0.25);
    loop {
        let [lon, lat] = destination_point(center, azimuth, range);
        let Some(height) = elevation::elevation_m(http, lat, lon).await else { return BeamReading::Unknown; };
        occult = occult.max(elevation::terrain_angle_deg(antenna, f64::from(height), range));
        if range >= distance { break; }
        range = (range + if range < 10.0 { 0.25 } else { 1.0 }).min(distance);
    }
    elevation::lowest_usable_beam(site, target, elevations, occult, 0.5)
        .map_or(BeamReading::Blocked, |beam| BeamReading::Usable(beam.center_km_agl))
}

pub(in crate::app) async fn track_places(
    http: &reqwest::Client, template: Option<String>, track: &[TrackPoint], radius_km: f64,
) -> anyhow::Result<(Vec<Crossing>, Vec<crate::vector_tiles::PlaceLabel>, bool)> {
    let cache = crate::paths::cache_dir().map(|dir| dir.join("vector"));
    let template = if let Some(template) = template { template }
        else { crate::vector_tiles::fetch_tilejson(http, cache.as_deref()).await
            .ok_or_else(|| anyhow::anyhow!("Road catalog is unavailable."))? };
    let mut ids = std::collections::BTreeSet::new();
    for pair in track.windows(2).filter(|pair| (pair[1].point[0] - pair[0].point[0]).abs() < 180.0) {
        let [lon1, lat1] = pair[0].point;
        let [lon2, lat2] = pair[1].point;
        let dy = (radius_km / 110.).max(0.02);
        let dx = (dy / lat1.abs().max(lat2.abs()).to_radians().cos().max(0.08)).max(0.02);
        ids.extend(crate::tiles::pack_tile_ids(lon1.min(lon2) - dx, lat1.min(lat2) - dy,
            lon1.max(lon2) + dx, lat1.max(lat2) + dy, 10, 10));
    }
    let mut complete = !ids.is_empty() && ids.len() <= 32;
    let mut roads = Vec::new();
    let mut towns = Vec::new();
    for id @ (z, x, y) in ids.into_iter().take(32) {
        let url = crate::vector_tiles::fill_template(&template, z, x, y);
        let path = cache.as_ref().map(|root| root.join(format!("{z}/{x}/{y}.pbf")));
        let tile = crate::tiles::load_tile_decoded(http, &url, path.as_deref(), move |bytes| async move {
            wxdata::task::blocking(move || crate::vector_tiles::track_geography(&bytes, id)).await?
        }).await;
        match tile {
            Ok((highways, places)) => {
                roads.extend(highways);
                towns.extend(places);
            }
            Err(_) => complete = false,
        }
    }
    Ok((find_crossings(track, &roads), towns, complete))
}

fn crossing_window(at: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = at - Duration::seconds(at.timestamp().rem_euclid(300))
        - Duration::nanoseconds(i64::from(at.timestamp_subsec_nanos()));
    (start, start + Duration::minutes(5))
}

fn segment_crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<f64> {
    let sub = |l: [f64; 2], r: [f64; 2]| [l[0] - r[0], l[1] - r[1]];
    let cross = |l: [f64; 2], r: [f64; 2]| l[0] * r[1] - l[1] * r[0];
    let ab = sub(b, a);
    let cd = sub(d, c);
    let det = cross(ab, cd);
    if det.abs() < 1e-16 { return None; }
    let ac = sub(c, a);
    let t = cross(ac, cd) / det;
    let u = cross(ac, ab) / det;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

fn find_crossings(track: &[TrackPoint], roads: &[crate::vector_tiles::NamedHighway]) -> Vec<Crossing> {
    let world = |[lon, lat]: [f64; 2]| {
        let (x, y) = lonlat_to_world(lon, lat);
        [x, y]
    };
    let mut crossings = Vec::new();
    for pair in track.windows(2).filter(|pair| (pair[1].point[0] - pair[0].point[0]).abs() < 180.0) {
        let (a, b) = (world(pair[0].point), world(pair[1].point));
        for road in roads {
            for edge in road.points.windows(2) {
                let Some(t) = segment_crossing(a, b, world(edge[0]), world(edge[1])) else { continue; };
                let (lon, lat) = world_to_lonlat(a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
                let point = [lon, lat];
                let at = pair[0].at + Duration::milliseconds(((pair[1].at - pair[0].at).num_milliseconds() as f64 * t).round() as i64);
                crossings.push(Crossing { name: road.name.clone(), junction: None, at, point, segment: [edge[0], edge[1]] });
            }
        }
    }
    crossings.sort_by(|a, b| (a.at, &a.name).cmp(&(b.at, &b.name)));
    let mut unique: Vec<Crossing> = Vec::new();
    for mut crossing in crossings {
        if unique.iter().any(|other| other.name == crossing.name && great_circle(other.point, crossing.point).0 < 2.0) { continue; }
        crossing.junction = crossing.segment.into_iter().filter(|&end| great_circle(end, crossing.point).0 < 2.0)
            .flat_map(|end| roads.iter().filter(move |other| other.points.iter().any(|&p|
                (p[0] - end[0]).abs() < 0.00001 && (p[1] - end[1]).abs() < 0.00001)))
            .find(|other| other.name != crossing.name).map(|other| other.name.clone());
        unique.push(crossing);
        if unique.len() == 8 { break; }
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_track_starts_at_the_displayed_scan_and_ends_at_warning_expiration() {
        let motion_time = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let scan = motion_time + Duration::minutes(10);
        let expires = motion_time + Duration::minutes(22);
        let motion = Motion {
            at: Some(motion_time),
            origins: &[[-98.6, 34.0]],
            direction: 90.0,
            speed: 20.0,
            expires: Some(expires),
            source: "fixture",
        };
        let points = projected_track(motion, scan, false);
        assert_eq!(points.iter().map(|point| point.at).collect::<Vec<_>>(),
            [scan, scan + Duration::minutes(5), scan + Duration::minutes(10), expires]);
        assert!(points[0].point[0] > motion.origins[0][0]);
        assert!(projected_track(motion, scan + Duration::minutes(6), false).is_empty());
    }

    #[test]
    fn highway_crossing_uses_the_track_clock_and_labels_a_connected_road() {
        use crate::vector_tiles::NamedHighway;
        let at = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let track = [
            TrackPoint { point: [-97.1, 33.0], at },
            TrackPoint { point: [-97.0, 33.0], at: at + Duration::minutes(5) },
        ];
        let roads = [
            NamedHighway { name: "I-44".into(), points: vec![[-97.05, 32.99], [-97.05, 33.01]] },
            NamedHighway { name: "US 70".into(), points: vec![[-97.05, 33.01], [-96.98, 33.01]] },
        ];
        let crossings = find_crossings(&track, &roads);
        assert_eq!(crossings.len(), 1);
        assert_eq!(crossings[0].junction.as_deref(), Some("US 70"));
        assert_eq!(crossing_window(crossings[0].at), (at, at + Duration::minutes(5)));
    }
}
