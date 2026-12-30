//! Bounded radar-derived storm history, tied to source objects rather than the replay cursor.
use super::HookEchoApp;
use crate::geo::{destination_point, fmt_distance, great_circle};
use crate::render::mercator::lonlat_to_world;
use crate::ui::a11y::Named as _;
use chrono::{DateTime, NaiveDate, Utc};
use std::collections::{BTreeMap, HashMap};
use std::sync::{mpsc, Arc};
use wxdata::celltrack::{self, Blob};
use wxdata::level2::{self, Identifier, Moment, Scan};
use wxdata::sites::{self, Network};

const REQUEST: &str = "storm_history_request";
const MAX_SCANS: usize = 12;

#[derive(Default)]
pub(super) struct StormHistory {
    session: Option<Session>,
}

struct Session {
    pane: usize,
    station: String,
    day: NaiveDate,
    job: mpsc::Receiver<Result<History, &'static str>>,
    abort: futures_util::future::AbortHandle,
    result: Option<Result<History, &'static str>>,
    replay: Option<CenteredLoop>,
}

struct CenteredLoop {
    previous: Option<(usize, usize)>,
    bounds: (usize, usize),
}

impl Drop for Session {
    fn drop(&mut self) { self.abort.abort(); }
}

struct Node {
    object: String,
    at: DateTime<Utc>,
    point: [f64; 2],
    radius_km: f64,
    parents: Vec<usize>,
    children: Vec<usize>,
    projection: Option<Projection>,
}

#[derive(Clone, Copy)]
struct Projection {
    origin: [f64; 2],
    direction: f64,
    km_per_min: f64,
    issued: DateTime<Utc>,
}

#[derive(Default)]
struct Lineage {
    nodes: Vec<Node>,
    previous: Vec<usize>,
}

struct History {
    nodes: Vec<Node>,
    path: Vec<usize>,
    by_object: HashMap<String, usize>,
    missing: usize,
    analyzed: usize,
    published: Option<PublishedTrack>,
}

#[derive(Clone, Copy)]
pub(super) struct PublishedTrack {
    pub origin: [f64; 2],
    pub observed: DateTime<Utc>,
    pub issued: DateTime<Utc>,
    pub expires: Option<DateTime<Utc>>,
    pub direction: f32,
    pub speed_kt: f32,
    pub source: &'static str,
}

impl PublishedTrack {
    fn projection(self) -> Option<Projection> {
        let km_per_min = f64::from(self.speed_kt) * 1.852 / 60.0;
        (self.observed <= self.issued && (0.1..=4.0).contains(&km_per_min)
            && (0.0..360.0).contains(&self.direction) && self.origin[0].abs() <= 180.0
            && self.origin[1].abs() <= 85.0).then_some(Projection { origin: self.origin, issued: self.observed,
                direction: f64::from(self.direction), km_per_min })
    }

    fn matches(self, anchor: &Node) -> bool {
        if self.issued > anchor.at || self.expires.is_some_and(|expires| anchor.at >= expires) { return false; }
        self.projection().is_some_and(|projection| {
            let minutes = (anchor.at - projection.issued).num_milliseconds() as f64 / 60_000.0;
            (0.0..=30.0).contains(&minutes) && great_circle(anchor.point,
                destination_point(projection.origin, projection.direction, minutes * projection.km_per_min)).0 <= 20.0
        })
    }

    fn miss(self, actual: &Node) -> Option<TrackMiss> {
        if actual.at <= self.issued || self.expires.is_some_and(|expires| actual.at >= expires) { return None; }
        let mut error = self.projection()?.miss(actual)?;
        error.issued = self.issued;
        error.source = self.source;
        Some(error)
    }
}

impl Lineage {
    fn add(&mut self, object: &str, at: DateTime<Utc>, cells: &[Blob]) {
        if self.previous.first().is_some_and(|&index| at <= self.nodes[index].at) {
            // A repeated or out-of-order acquisition cannot establish continuity.
            self.previous.clear();
            return;
        }
        let first = self.nodes.len();
        for cell in cells.iter().filter(|cell| cell.lon.is_finite() && cell.lat.is_finite()
            && cell.lon.abs() <= 180.0 && cell.lat.abs() <= 85.0 && cell.area_km2 > 0.0) {
            let point = [cell.lon, cell.lat];
            let radius_km = (cell.area_km2 / std::f64::consts::PI).sqrt().clamp(1.0, 15.0);
            let parents: Vec<_> = self.previous.iter().copied().filter(|&index| {
                let prior = &self.nodes[index];
                let elapsed = (at - prior.at).num_milliseconds() as f64 / 60_000.0;
                if !(0.15..=12.0).contains(&elapsed) { return false; }
                let (distance, _) = great_circle(prior.point, point);
                let footprint = prior.radius_km + radius_km;
                if distance > (elapsed * 3.0 + footprint).min(42.0) { return false; }
                let expected = prior.projection.map_or(prior.point, |projection| {
                    destination_point(prior.point, projection.direction, projection.km_per_min * elapsed)
                });
                let tolerance = if prior.projection.is_some() { 1.5 * elapsed } else { 2.0 * elapsed };
                great_circle(expected, point).0 <= (footprint + tolerance).min(32.0)
            }).collect();
            let index = self.nodes.len();
            for &parent in &parents { self.nodes[parent].children.push(index); }
            self.nodes.push(Node { object: object.to_owned(), at, point, radius_km, parents, children: Vec::new(), projection: None });
        }
        for index in first..self.nodes.len() {
            let node = &self.nodes[index];
            if let [parent] = node.parents.as_slice() {
                let parent = &self.nodes[*parent];
                if parent.children.len() == 1 {
                    self.nodes[index].projection = Projection::between(parent, node);
                }
            }
        }
        self.previous = (first..self.nodes.len()).collect();
    }

    fn finish(self, object: &str, target: [f64; 2], missing: usize, analyzed: usize,
        published: Option<PublishedTrack>) -> Result<History, &'static str> {
        let mut candidates = self.nodes.iter().enumerate().filter(|(_, node)| node.object == object)
            .map(|(index, node)| (index, great_circle(target, node.point).0))
            .filter(|&(_, distance)| distance <= 20.0).collect::<Vec<_>>();
        candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
        let Some(&(anchor, distance)) = candidates.first() else {
            return Err("No radar-tracked reflectivity core within 20 km of the selected point.");
        };
        if candidates.get(1).is_some_and(|&(_, second)| second - distance < 1.5) {
            return Err("Two cores are near this point. Select the center of the storm you want to follow.");
        }
        let nodes = self.nodes;
        let published = published.filter(|track| track.matches(&nodes[anchor]));
        let mut path = vec![anchor];
        let mut current = anchor;
        while let [parent] = nodes[current].parents.as_slice() {
            if nodes[*parent].children.len() > 1 { break; }
            current = *parent;
            path.push(current);
        }
        path.reverse();
        current = anchor;
        while let [child] = nodes[current].children.as_slice() {
            if nodes[*child].parents.len() > 1 { break; }
            current = *child;
            path.push(current);
        }
        let by_object = path.iter().map(|&index| (nodes[index].object.clone(), index)).collect();
        Ok(History { nodes, path, by_object, missing, analyzed, published })
    }
}

impl Projection {
    fn between(previous: &Node, current: &Node) -> Option<Self> {
        let elapsed = (current.at - previous.at).num_milliseconds() as f64 / 60_000.0;
        let (km, direction) = great_circle(previous.point, current.point);
        let km_per_min = km / elapsed;
        // A near-stationary centroid has no useful along-track direction.
        (0.1..=4.0).contains(&km_per_min).then_some(Self { origin: current.point, direction, km_per_min, issued: current.at })
    }

    fn miss(self, actual: &Node) -> Option<TrackMiss> {
        let minutes = (actual.at - self.issued).num_milliseconds() as f64 / 60_000.0;
        if !(0.15..=30.0).contains(&minutes) { return None; }
        let predicted = destination_point(self.origin, self.direction, minutes * self.km_per_min);
        let (km, bearing) = great_circle(predicted, actual.point);
        let delta = (bearing - self.direction).to_radians();
        Some(TrackMiss { issued: self.issued, observed: actual.at, along: km * delta.cos(), cross: km * delta.sin(),
            source: "Reconstructed from earlier reflectivity centers" })
    }
}

struct TrackMiss {
    issued: DateTime<Utc>,
    observed: DateTime<Utc>,
    along: f64,
    cross: f64,
    source: &'static str,
}

impl History {
    fn status(&self, object: &str) -> Option<&Node> {
        self.by_object.get(object).map(|&index| &self.nodes[index])
    }

    fn miss(&self, object: &str) -> Option<TrackMiss> {
        let index = *self.by_object.get(object)?;
        let current = &self.nodes[index];
        if let Some(error) = self.published.and_then(|track| track.miss(current)) { return Some(error); }
        self.path.iter().map(|&prior| &self.nodes[prior])
            .take_while(|prior| prior.at < current.at)
            .filter_map(|prior| prior.projection.and_then(|forecast| forecast.miss(current)))
            .next()
    }

    fn events(&self) -> BTreeMap<DateTime<Utc>, (bool, bool, usize, usize)> {
        let mut events = BTreeMap::new();
        for &index in &self.path {
            let node = &self.nodes[index];
            let mut track = |node: &Node| {
                let split = node.children.len() > 1;
                let merge = node.parents.len() > 1;
                if split {
                    let row = events.entry(self.nodes[node.children[0]].at).or_insert((false, false, 0usize, 0usize));
                    row.0 = true;
                    row.2 = row.2.max(1);
                    row.3 = row.3.max(node.children.len());
                }
                if merge {
                    let row = events.entry(node.at).or_insert((false, false, 0usize, 0usize));
                    row.1 = true;
                    row.2 = row.2.max(node.parents.len());
                    row.3 = row.3.max(1);
                }
            };
            track(node);
            for &other in node.parents.iter().chain(&node.children) { track(&self.nodes[other]); }
        }
        events
    }
}

fn conus_station(station: &str) -> bool {
    sites::site_by_id(station).is_some_and(|site| (24.0..=51.0).contains(&site.latitude)
        && (-126.0..=-65.0).contains(&site.longitude))
}

fn scan_range(current: usize, total: usize) -> std::ops::Range<usize> {
    let first = current.saturating_sub(MAX_SCANS / 2).min(total.saturating_sub(MAX_SCANS));
    first..(first + MAX_SCANS).min(total)
}

impl HookEchoApp {
    pub(super) fn storm_history_button(&self, ui: &mut egui::Ui, pane: usize, point: [f64; 2], published: Option<PublishedTrack>) -> bool {
        let view = &self.views[pane];
        let available = !view.timeline.following && self.station_measurement_is_painted(pane) &&
            view.site.as_deref().is_some_and(conus_station) && view.timeline.forecast_hour().is_none()
            && view.timeline.frames.len() >= 2
            && view.painted_frame_details().is_some_and(|frame| frame["object"].is_string());
        let clicked = ui.add_enabled(available, egui::Button::new("Build storm history")).named("Build storm history")
            .on_hover_text("Analyze up to 12 archive volumes around the displayed storm")
            .on_disabled_hover_text("Select a painted archive scan at a continental U.S. radar")
            .clicked();
        if clicked {
            let token = self.pane_upload_tokens.get(&pane).copied().unwrap_or_default();
            ui.data_mut(|data| data.insert_temp(egui::Id::new(REQUEST), (pane, token, point, published)));
            ui.ctx().request_repaint();
        }
        clicked
    }

    fn start_storm_history(&mut self, ctx: &egui::Context, pane: usize, token: u64, point: [f64; 2], published: Option<PublishedTrack>) {
        let Some(view) = self.views.get(pane) else { return; };
        if view.timeline.following || !self.station_measurement_is_painted(pane)
            || self.pane_upload_tokens.get(&pane) != Some(&token) {
            self.toast(super::ToastKind::Info, "Radar scan changed. Pause on a scan to build storm history.");
            return;
        }
        let Some(station) = view.site.clone().filter(|station| conus_station(station)) else { return; };
        let day = view.timeline.date;
        let Some(volume) = view.volume.as_ref() else { return; };
        let Some(object) = view.painted_frame_details().and_then(|frame| frame["object"].as_str()).map(str::to_owned) else { return; };
        let Some(current) = view.timeline.frames.iter().position(|id| id.name() == object) else { return; };
        let cut_ms = view.selected_cut_ms().filter(|_| view.tilt == 0 && view.moment == Moment::Reflectivity);
        let inputs: Vec<_> = view.timeline.frames[scan_range(current, view.timeline.frames.len())].iter()
            .filter(|id| id.date_time().is_some() && !id.name().ends_with("_LIVE"))
            .cloned().map(|id| {
                let cached = if id.name() == volume.name { Some(Arc::clone(&volume.scan)) }
                    else { self.scan_cache.peek(id.name()).cloned() };
                (id, cached)
            }).collect();
        let network = sites::network(&station);
        if !sites::is_nexrad(&station) && network != Network::Tdwr { return; }
        self.close_storm_history();
        let http = self.http.clone();
        let repaint = ctx.clone();
        let (tx, job) = mpsc::channel();
        let abort = self.spawner.spawn_abortable(async move {
            let response = build_history(&http, network, inputs, &object, cut_ms, point, published).await;
            let _ = tx.send(response);
            repaint.request_repaint();
        });
        self.storm_history.session = Some(Session { pane, station, day, job, abort, result: None, replay: None });
    }

    pub(super) fn sync_storm_history(&mut self, ctx: &egui::Context) {
        if let Some((pane, token, point, published)) = ctx.data_mut(|data|
            data.remove_temp::<(usize, u64, [f64; 2], Option<PublishedTrack>)>(egui::Id::new(REQUEST))) {
            self.start_storm_history(ctx, pane, token, point, published);
        }
        let Some(session) = self.storm_history.session.as_mut() else { return; };
        if self.views.get(session.pane).is_none_or(|view| view.site.as_deref() != Some(session.station.as_str())
            || view.timeline.date != session.day || view.timeline.following) {
            self.close_storm_history();
            return;
        }
        if let Some(replay) = &session.replay {
            if self.views[session.pane].timeline.replay != Some(replay.bounds) { session.replay = None; }
        }
        if session.result.is_none() {
            match session.job.try_recv() {
                Ok(result) => session.result = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => session.result = Some(Err("Radar history processing stopped.")),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(session) = self.storm_history.session.as_ref() else { return; };
        let view = &self.views[session.pane];
        let object = view.painted_frame_details().and_then(|frame| frame["object"].as_str());
        let metric = self.metric_in(session.pane);
        let was_centered = session.replay.is_some();
        let mut open = true;
        let mut toggle = false;
        let rect = self.chrome_rect;
        let title = if was_centered { "Storm-centered replay" } else { "Storm history" };
        let response = egui::Window::new(title).id(egui::Id::new("storm_history_window"))
            .open(&mut open).constrain_to(rect).resizable(true).min_width(280.).default_width(300.0).vscroll(true)
            .show(ctx, |ui| {
                ui.label(format!("Pane {} · {} · {} UTC", session.pane + 1, session.station, session.day));
                match session.result.as_ref() {
                    None => { ui.spinner(); ui.weak("Analyzing nearby archive volumes…"); }
                    Some(Err(error)) => { ui.label(*error); }
                    Some(Ok(history)) => {
                        ui.weak(format!("45 dBZ reflectivity cores · {} volumes analyzed · {} unavailable", history.analyzed, history.missing));
                        ui.label(format!("{} linked storm positions", history.path.len()));
                        if ui.add_enabled(history.path.len() >= 2, egui::Button::new(
                            if was_centered { "Stop centered replay" } else { "Play centered replay" }))
                            .named(if was_centered { "Stop centered replay" } else { "Play centered replay" }).clicked() {
                            toggle = true;
                        }
                        if let Some(node) = object.and_then(|object| history.status(object)) {
                            let message = format!("Center observed {}", node.at.format("%H:%M:%S UTC"));
                            crate::ui::a11y::record_target(&ui.label(&message), &message);
                        } else {
                            ui.weak("No unambiguous center for the painted frame.");
                        }
                        ui.collapsing("Track forecast error", |ui| {
                            if let Some(error) = object.and_then(|object| history.miss(object)) {
                                ui.label(format!("Projected {} · observed {}", error.issued.format("%H:%M UTC"),
                                    error.observed.format("%H:%M UTC")));
                                ui.label(format!("{} {} of forecast", fmt_distance(error.along.abs(), metric, 1),
                                    if error.along >= 0.0 { "ahead" } else { "behind" }));
                                ui.label(format!("{} {} of track", fmt_distance(error.cross.abs(), metric, 1),
                                    if error.cross >= 0.0 { "right" } else { "left" }));
                                ui.weak(error.source);
                            } else { ui.weak("No earlier eligible projection for this center."); }
                        });
                        ui.collapsing("Split and merge history", |ui| {
                            let events = history.events();
                            if events.is_empty() { ui.weak("No split or merge candidates near this track."); }
                            for (at, (split, merge, parents, children)) in events {
                                let change = match (split, merge) {
                                    (true, true) => "Possible split and merge",
                                    (true, false) => "Possible split",
                                    _ => "Possible merge",
                                };
                                ui.label(format!("{} · {change} · {parents} parent / {children} child centers", at.format("%H:%M:%S UTC")));
                            }
                            ui.weak("The replay stops following at uncertain branches.");
                        });
                    }
                }
            });
        if let Some(response) = response { self.mobile_occlusion.push(response.response.rect); }
        if !open {
            self.close_storm_history();
        } else if toggle {
            if was_centered { self.stop_centered_replay(); }
            else { self.play_centered_history(ctx); }
        }
    }

    fn play_centered_history(&mut self, ctx: &egui::Context) {
        let Some(session) = &mut self.storm_history.session else { return; };
        let Some(Ok(history)) = &session.result else { return; };
        let view = &mut self.views[session.pane];
        let Some(first) = history.path.first().map(|&index| history.nodes[index].object.as_str()) else { return; };
        let Some(last) = history.path.last().map(|&index| history.nodes[index].object.as_str()) else { return; };
        let Some(from) = view.timeline.frames.iter().position(|id| id.name() == first) else { return; };
        let Some(to) = view.timeline.frames.iter().position(|id| id.name() == last) else { return; };
        if from >= to { return; }
        let previous = view.timeline.replay;
        view.timeline.scrub_to(from, 0.0);
        view.timeline.following = false;
        view.timeline.replay = Some((from, to));
        view.timeline.toggle_play();
        session.replay = Some(CenteredLoop { previous, bounds: (from, to) });
        ctx.request_repaint();
    }

    fn stop_centered_replay(&mut self) {
        let Some(session) = &mut self.storm_history.session else { return; };
        let Some(replay) = session.replay.take() else { return; };
        if let Some(view) = self.views.get_mut(session.pane) {
            if view.timeline.date == session.day && view.site.as_deref() == Some(session.station.as_str())
                && view.timeline.replay == Some(replay.bounds) {
                view.timeline.playing = false;
                view.timeline.replay = replay.previous;
                view.timeline.clear_station_pacing();
            }
        }
    }

    fn close_storm_history(&mut self) {
        self.stop_centered_replay();
        self.storm_history.session = None;
    }

    pub(super) fn storm_history_centering(&self, pane: usize) -> bool {
        self.storm_history.session.as_ref().is_some_and(|session| session.pane == pane
            && session.replay.is_some() && !self.views[pane].timeline.following)
    }

    pub(super) fn center_storm_replay(&mut self, pane: usize, staged: bool, draws_station_radar: bool) {
        if !draws_station_radar || self.gesture_live { return; }
        let Some(session) = self.storm_history.session.as_ref().filter(|session| session.pane == pane) else { return; };
        let Some(Ok(history)) = &session.result else { return; };
        let view = &mut self.views[pane];
        let object = if staged {
            view.volume.as_ref().map(|volume| volume.name.as_str())
        } else {
            view.painted_frame_details().and_then(|frame| frame["object"].as_str())
        };
        if let Some(node) = object.and_then(|object| history.status(object)) {
            view.camera.center = lonlat_to_world(node.point[0], node.point[1]);
            view.camera_motion.cancel();
        }
    }
}

async fn build_history(http: &reqwest::Client, network: Network, inputs: Vec<(Identifier, Option<Arc<Scan>>)>,
    selected: &str, selected_cut: Option<i64>, point: [f64; 2], published: Option<PublishedTrack>) -> Result<History, &'static str> {
    let mut lineage = Lineage::default();
    let mut missing = 0;
    let mut analyzed = 0;
    let cache = crate::paths::cache_dir();
    for (id, cached) in inputs {
        let name = id.name().to_owned();
        let cut = (name == selected).then_some(selected_cut).flatten();
        let frame = wxdata::task::timeout(std::time::Duration::from_secs(15), async {
            let scan = match cached {
                Some(scan) => scan,
                None if network == Network::Tdwr => Arc::new(crate::volume::prefetch_tdwr_archive(http, &id).await?),
                None => Arc::new(crate::volume::fetch(id, cache.clone()).await?),
            };
            let observed = level2::observation_time_at(&scan, Moment::Reflectivity, 0, cut)
                .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms))
                .ok_or_else(|| anyhow::anyhow!("missing reflectivity acquisition"))?;
            let sweep = level2::prepare_display(scan, Moment::Reflectivity, 0, false, cut, false, name.clone()).await?;
            wxdata::task::yield_now().await;
            let cells = wxdata::task::blocking(move || celltrack::find_cells(&sweep, 45.0).into_iter()
                .filter(|cell| great_circle(point, [cell.lon, cell.lat]).0 <= 160.0)
                .collect::<Vec<_>>()).await?;
            anyhow::Ok((observed, cells))
        }).await;
        if let Ok(Ok((at, cells))) = frame {
            lineage.add(&name, at, &cells);
            analyzed += 1;
        } else {
            lineage.previous.clear();
            missing += 1;
        }
        wxdata::task::yield_now().await;
    }
    lineage.finish(selected, point, missing, analyzed, published)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;

    fn core(lon: f64, lat: f64) -> Blob {
        Blob { lon, lat, dbz_max: 52.0, area_km2: 15.0 }
    }

    #[test]
    fn replay_keeps_observed_centers_and_forecast_uses_only_earlier_frames() {
        let start = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let mut history = Lineage::default();
        let points = [(-97.0, 35.0), (-96.95, 35.0), (-96.89, 34.99)];
        for (i, (lon, lat)) in points.into_iter().enumerate() {
            history.add(&i.to_string(), start + TimeDelta::minutes(5 * i as i64), &[core(lon, lat)]);
        }
        let history = history.finish("1", [-96.95, 35.0], 0, 3, None).unwrap();
        assert_eq!(history.path.len(), 3);
        assert_eq!(history.status("0").unwrap().point, [-97.0, 35.0]);
        assert_eq!(history.status("2").unwrap().point, [-96.89, 34.99]);
        assert!(history.miss("1").is_none());
        let miss = history.miss("2").unwrap();
        assert_eq!(miss.issued, start + TimeDelta::minutes(5));
        assert_eq!(miss.observed, start + TimeDelta::minutes(10));
        assert!(miss.along > 0.8 && miss.along < 1.0);
        assert!(miss.cross > 1.0 && miss.cross < 1.2);
    }

    #[test]
    fn split_and_merge_candidates_record_both_edges_and_stop_continuity() {
        let start = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let mut history = Lineage::default();
        history.add("parent", start, &[core(-97.0, 35.0)]);
        history.add("split", start + TimeDelta::minutes(5), &[core(-96.95, 35.05), core(-96.95, 34.95)]);
        history.add("merged", start + TimeDelta::minutes(10), &[core(-96.9, 35.0)]);
        assert_eq!(history.nodes[0].children, vec![1, 2]);
        assert_eq!(history.nodes[3].parents, vec![1, 2]);
        let history = history.finish("split", [-96.95, 34.95], 0, 3, None).unwrap();
        assert_eq!(history.path, vec![2]);
        assert_eq!(history.events().len(), 2);
        assert!(history.status("parent").is_none() && history.status("merged").is_none());
    }

    #[test]
    fn recorded_projection_is_used_only_after_issue_and_before_expiration() {
        let start = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let issued = start + TimeDelta::minutes(5);
        let expires = start + TimeDelta::minutes(15);
        let mut history = Lineage::default();
        for i in 0..4 {
            history.add(&i.to_string(), start + TimeDelta::minutes(i * 5), &[core(-97.0 + i as f64 * 0.04, 35.0)]);
        }
        let official = PublishedTrack { origin: [-96.96, 35.0], observed: issued, issued, expires: Some(expires),
            direction: 90.0, speed_kt: 42.0, source: "Published warning motion" };
        let history = history.finish("1", [-96.96, 35.0], 0, 4, Some(official)).unwrap();
        assert!(history.miss("1").is_none());
        assert_eq!(history.miss("2").unwrap().source, "Published warning motion");
        assert_ne!(history.miss("3").unwrap().source, "Published warning motion");
    }

    #[test]
    fn analysis_window_is_bounded_around_selected_scan() {
        assert_eq!(scan_range(5, 8), 0..8);
        assert_eq!(scan_range(55, 200), 49..61);
        assert_eq!(scan_range(199, 200), 188..200);
    }
}
