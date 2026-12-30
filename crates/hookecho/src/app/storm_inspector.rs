//! Map-anchored storm-cell details and point arrival estimates.

use super::{DisplayedOverlayFrame, HookEchoApp, MapTool, MapView, PaneOverlay, PaneSession};
use crate::{
    geo::arrival_eta_min,
    render::mercator::{lonlat_to_world, Camera},
    timefmt::fmt_clock,
    ui::a11y::Named as _,
};
use chrono::{DateTime, Duration, Utc};
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use std::sync::{Arc, Weak};
use wxdata::{
    clock::Instant,
    level2::Moment,
    level3::Cell,
    overlay::{FeatureKind, GeoFeature},
};

pub(super) mod time_marks;

#[path = "storm_track_tools.rs"]
pub(super) mod storm_track_tools;
use storm_track_tools::{projected_track, TrackDetails, TrackTool};

type CameraCapture = (u64, Option<DateTime<Utc>>);

#[derive(Default)]
pub(super) struct StormInspector {
    selection: Option<Selection>,
    picking: bool,
    target: Option<[f64; 2]>,
    slots: [Option<StormSlot>; 2],
    labels: Option<FocusedLabels>,
    camera_focus: Option<[f64; 2]>,
    camera_captures: std::collections::BTreeMap<u64, Option<DateTime<Utc>>>,
    camera_capture_check: Option<std::sync::mpsc::Receiver<Vec<CameraCapture>>>,
    camera_capture_checked: Option<Instant>,
    track_details: Option<TrackDetails>,
    ground_focus: Option<[f64; 2]>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Selection {
    pane: usize,
    source: Source,
    anchor: Option<[f64; 2]>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Source {
    Warning(String),
    Cell { station: String, id: String },
}

#[derive(PartialEq, Eq, Debug)]
enum WarningLink { Revision, Successor }

fn warning_relationship(
    same_event: bool, predecessors: &std::collections::HashSet<&str>, references: &[String],
) -> Option<WarningLink> {
    if same_event { return Some(WarningLink::Revision); }
    references.iter().any(|id| predecessors.contains(wxdata::alerts::cap_id(id)))
        .then_some(WarningLink::Successor)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct StormSlot {
    selection: Selection,
    label: String,
    site: Option<String>,
    camera: Camera,
    moment: Moment,
    custom_product: Option<String>,
    tilt: usize,
    srv: bool,
    session: PaneSession,
    viewed_at: DateTime<Utc>,
    reviewed_message: Option<String>,
}

impl StormSlot {
    fn capture(selection: &Selection, view: &MapView, label: String) -> Option<Self> {
        if view.retained_station.is_some() {
            return None;
        }
        let mut session = PaneSession::capture(view);
        if !session.following {
            let reference: DateTime<Utc> = if let Some(painted) = view.painted_frame_details() {
                let moment: Moment = serde_json::from_value(painted["moment"].clone()).ok()?;
                let tilt = usize::try_from(painted["tilt_index"].as_u64()?).ok()?;
                if moment != view.moment
                    || tilt != view.tilt
                    || painted["site"]
                        .as_str()
                        .is_some_and(|site| view.site.as_deref() != Some(site))
                {
                    return None;
                }
                let reference = painted["volume_reference_time"]
                    .as_str()?
                    .parse::<DateTime<Utc>>()
                    .ok()?;
                session.cut = painted["selected_cut_end_ms"]
                    .as_i64()
                    .map(|cut| (cut, moment, tilt));
                session.cut_volume_ms = Some(reference.timestamp_millis());
                reference
            } else {
                view.timeline.seek_target?
            };
            session.time = Some(reference);
            session.date = reference.date_naive();
            // Restore the exact pinned cut as a still, independent of the prior cut loop cursor.
            session.cut_playback = false;
            session.cut_index = 0;
        }
        Some(Self {
            selection: selection.clone(),
            label,
            site: view.site.clone(),
            camera: view.camera,
            moment: view.moment,
            custom_product: view.custom_product.clone(),
            tilt: view.tilt,
            srv: view.srv,
            session,
            viewed_at: Utc::now(),
            reviewed_message: None,
        })
    }

    fn restore(&self, view: &mut MapView) {
        view.site.clone_from(&self.site);
        view.camera = self.camera;
        view.camera_motion.cancel();
        view.camera_placed = true;
        view.recenter_on_ready = false;
        view.moment = self.moment;
        view.custom_product.clone_from(&self.custom_product);
        view.tilt = self.tilt;
        view.srv = self.srv;
        if self.session.following {
            view.timeline.go_head();
            view.follow_low_cut = self.session.follow_low_cut;
            view.cut_selection = None;
            view.recovery_cut = None;
        } else {
            view.frame_request.cancel();
            view.loading = false;
            self.session.restore(view);
        }
    }
}

struct FocusedLabels {
    basemap: Weak<crate::labelplace::BasemapLabels>,
    revision: u64,
    motion: Option<(i64, i64, u32, u32)>,
    origin: Option<[f64; 2]>,
    places: Arc<crate::labelplace::FocusedPlaces>,
}

impl StormInspector {
    pub(super) fn load() -> Self {
        let slots = read_pinned_storms().filter(|json| json.len() <= 32 * 1024)
            .and_then(|json| serde_json::from_str::<(u8, [Option<StormSlot>; 2])>(&json).ok())
            .filter(|(version, _)| *version == 1).map(|(_, slots)| slots).unwrap_or_default();
        Self { slots, ..Default::default() }
    }

    fn save_slots(&self) -> Result<(), String> {
        let json = serde_json::to_string(&(1u8, &self.slots)).map_err(|error| error.to_string())?;
        write_pinned_storms(&json)
    }

    pub(super) fn clear_selection(&mut self) {
        self.selection = None;
        self.target = None;
        self.picking = false;
        self.labels = None;
        self.camera_focus = None;
        self.track_details = None;
        self.ground_focus = None;
    }

    pub(super) fn ground_focus(&self) -> Option<[f64; 2]> { self.ground_focus }

    pub(super) fn needs_live_reports(&self) -> bool {
        self.ground_focus.is_some() || self.slots.iter().flatten().any(|slot| slot.session.following)
    }

    pub(super) fn camera_catalog_bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let [lon, lat] = self.camera_focus?;
        let dx = 1.0 / lat.to_radians().cos().abs().max(0.1);
        Some((
            (lon - dx).max(-180.0),
            (lat - 1.0).max(-90.0),
            (lon + dx).min(180.0),
            (lat + 1.0).min(90.0),
        ))
    }

    pub(super) fn select_warning(&mut self, pane: usize, event: String, anchor: Option<[f64; 2]>) {
        if let Some(selection) = &mut self.selection {
            if selection.pane == pane
                && matches!(&selection.source, Source::Warning(current) if *current == event)
            {
                selection.anchor = anchor.or(selection.anchor);
                return;
            }
        }
        self.clear_selection();
        self.selection = Some(Selection {
            pane,
            source: Source::Warning(event),
            anchor,
        });
    }

    pub(super) fn pick_warning_arrival(&mut self, pane: usize, event: String) {
        self.select_warning(pane, event, None);
        self.target = None;
        self.picking = true;
    }

    pub(super) fn select_cell(&mut self, pane: usize, station: &str, cell: &Cell) {
        self.clear_selection();
        self.selection = Some(Selection {
            pane,
            source: Source::Cell {
                station: station.to_owned(),
                id: cell.id.clone(),
            },
            anchor: Some([cell.lon, cell.lat]),
        });
    }

    pub(super) fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    /// Only an explicit arrival estimate gets a floating inspector for a warning.
    /// An ordinary bulletin selection is used solely to focus map labels.
    fn shows_inspector(&self) -> bool {
        self.has_selected_cell() || self.picking || self.target.is_some()
    }

    pub(super) fn clear_bulletin_focus(&mut self) {
        if self.has_selection() && !self.shows_inspector() {
            self.clear_selection();
        }
    }

    pub(super) fn has_selected_cell(&self) -> bool {
        self.selection.as_ref().is_some_and(|selection| matches!(selection.source, Source::Cell { .. }))
    }

    pub(super) fn is_picking(&self, pane: usize) -> bool {
        self.picking
            && self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.pane == pane)
    }

    pub(super) fn cancel_pick(&mut self) -> bool {
        let was_picking = std::mem::take(&mut self.picking);
        if was_picking
            && self.target.is_none()
            && self
                .selection
                .as_ref()
                .is_some_and(|selection| matches!(&selection.source, Source::Warning(_)))
        {
            self.clear_selection();
        }
        was_picking
    }

    pub(super) fn place_target(&mut self, pane: usize, ll: [f64; 2]) -> bool {
        if !self.is_picking(pane) {
            return false;
        }
        self.picking = false;
        self.target = Some(ll);
        true
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_pinned_storms() -> Option<String> {
    let path = crate::paths::config_dir()?.join("pinned-storms-v1.json");
    if std::fs::metadata(&path).ok()?.len() > 32 * 1024 { return None; }
    std::fs::read_to_string(path).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn write_pinned_storms(json: &str) -> Result<(), String> {
    let path = crate::paths::config_dir().ok_or("Configuration folder unavailable")?;
    std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    crate::settings::atomic_write(&path.join("pinned-storms-v1.json"), json.as_bytes()).map_err(|error| error.to_string())
}

#[cfg(target_arch = "wasm32")]
const PINNED_STORMS_KEY: &str = "hookecho-pinned-storms-v1";

#[cfg(target_arch = "wasm32")]
fn read_pinned_storms() -> Option<String> {
    web_sys::window()?.local_storage().ok()??.get_item(PINNED_STORMS_KEY).ok()?
}

#[cfg(target_arch = "wasm32")]
fn write_pinned_storms(json: &str) -> Result<(), String> {
    let store = web_sys::window().and_then(|window| window.local_storage().ok().flatten()).ok_or("Browser storage unavailable")?;
    store.set_item(PINNED_STORMS_KEY, json).map_err(|error| format!("{error:?}"))
}

#[derive(Clone, Copy)]
struct Motion<'a> {
    at: Option<DateTime<Utc>>,
    direction: f32,
    speed: f32,
    origins: &'a [[f64; 2]],
    expires: Option<DateTime<Utc>>,
    source: &'static str,
}

fn warning_motion(feature: &GeoFeature) -> Option<Motion<'_>> {
    let info = feature.alert.as_ref()?;
    let motion = info.motion.as_ref()?;
    Some(Motion {
        at: motion.observed_at,
        direction: (motion.deg + 180.0).rem_euclid(360.0),
        speed: motion.kt,
        origins: &motion.points,
        expires: info.expires,
        source: "Published warning motion",
    })
}

fn in_focus_path(motion: Motion<'_>, scan: DateTime<Utc>, point: [f64; 2]) -> bool {
    estimate(motion, Some(scan), point).is_ok_and(|(_, minutes)| minutes <= 15)
}

fn matches_warning(feature: &GeoFeature, event: &str) -> bool {
    feature
        .alert
        .as_ref()
        .is_some_and(|info| info.event_key() == event)
}

fn report_matches_scan(report: &wxdata::spc::StormReport, scan: DateTime<Utc>, live: bool) -> bool {
    report.valid_time.is_some_and(|at| at <= scan && scan - at <= Duration::minutes(15))
        && (live || report.known_at(scan))
}

#[derive(Clone, Copy)]
enum NearbyCamera<'a> {
    Weather(&'a wxdata::webcams::CamSite),
    Highway(&'a wxdata::dotcams::DotCam),
}

impl NearbyCamera<'_> {
    fn faa_id(self) -> Option<u64> {
        match self {
            Self::Weather(site) if site.link.is_none() => site.cameras.iter().find(|cam| !cam.out_of_order).map(|cam| cam.id),
            _ => None,
        }
    }

    fn position(self) -> [f64; 2] {
        match self {
            Self::Weather(cam) => [cam.lon, cam.lat],
            Self::Highway(cam) => [cam.lon, cam.lat],
        }
    }

    fn label(self, distance: f64, metric: bool) -> String {
        let (name, agency) = match self {
            Self::Weather(cam) => (
                cam.name.as_str(),
                if cam.link.is_some() {
                    "Windy.com"
                } else {
                    "FAA"
                },
            ),
            Self::Highway(cam) => (cam.name.as_str(), cam.agency.as_str()),
        };
        format!(
            "{name} · {agency} · {}",
            crate::geo::fmt_distance(distance, metric, 0)
        )
    }
}

fn nearby_cameras<'a>(
    origin: [f64; 2],
    weather: &'a [wxdata::webcams::CamSite],
    highway: &'a [wxdata::dotcams::DotCam],
) -> Vec<(f64, NearbyCamera<'a>)> {
    let sources = weather
        .iter()
        .filter(|site| {
            site.cameras
                .iter()
                .any(|cam| !cam.out_of_order && (site.link.is_some() == cam.image_url.is_some()))
        })
        .map(NearbyCamera::Weather)
        .chain(
            highway
                .iter()
                .filter(|cam| cam.image_url.is_some() || cam.stream_url.is_some())
                .map(NearbyCamera::Highway),
        );
    let mut nearest = Vec::new();
    for source in sources {
        let [lon, lat] = source.position();
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            continue;
        }
        let distance = crate::geo::great_circle(origin, [lon, lat]).0;
        if !distance.is_finite() || distance > 100.0 {
            continue;
        }
        nearest.push((distance, source));
    }
    nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
    nearest
}

fn motion_clock(motion: Motion<'_>, scan: Option<DateTime<Utc>>)
    -> Result<(DateTime<Utc>, DateTime<Utc>), &'static str> {
    let at = motion.at.ok_or("Motion observation time is unavailable.")?;
    let scan = scan.ok_or("Waiting for the displayed radar scan.")?;
    if at > scan {
        return Err("Motion was observed after this radar scan.");
    }
    if scan - at > Duration::minutes(15) {
        return Err("Motion is too old for this radar scan.");
    }
    if !motion.direction.is_finite()
        || !(0.0..360.0).contains(&motion.direction)
        || !motion.speed.is_finite()
        || motion.speed <= 1.0
    {
        return Err("Usable storm motion is unavailable.");
    }
    Ok((at, scan))
}

fn estimate(
    motion: Motion<'_>,
    scan: Option<DateTime<Utc>>,
    target: [f64; 2],
) -> Result<(DateTime<Utc>, i64), &'static str> {
    let (at, scan) = motion_clock(motion, scan)?;

    let valid_point = |point: &[f64; 2]| {
        (-180.0..=180.0).contains(&point[0]) && (-90.0..=90.0).contains(&point[1])
    };
    // Use the storm-cone geometry and the same 45-minute limit as rain-arrival estimates.
    let arrivals = motion
        .origins
        .iter()
        .filter(|point| valid_point(point))
        .filter_map(|point| {
            arrival_eta_min(
                *point,
                motion.direction,
                motion.speed,
                target,
                15.0,
                f64::from(crate::rain_arrival::MAX_MIN),
            )
            .map(|min| at + Duration::milliseconds((60_000.0 * min).round() as i64))
        });
    arrivals
        .filter(|arrival| *arrival >= scan && motion.expires.is_none_or(|end| *arrival < end))
        .min()
        .map(|arrival| (arrival, ((arrival - scan).num_seconds() + 59) / 60))
        .ok_or("Point is outside the projected path or its valid time.")
}

impl HookEchoApp {
    pub(super) fn use_cell_motion(&mut self, cell: Cell) {
        if let (Some(dir), Some(speed)) = (cell.mvt_deg, cell.mvt_kt) {
            self.use_storm_vector("Cell", dir, speed, cell.time, None, Some(&cell));
        }
    }

    pub(super) fn use_storm_vector(&mut self, source: &'static str, direction: f32, speed: f32,
        at: Option<DateTime<Utc>>, expires: Option<DateTime<Utc>>, cell: Option<&Cell>) -> bool {
        let v = &self.views[self.active];
        let m = Motion { at, direction, speed, origins: &[], expires, source };
        let Ok((observed, scan)) = motion_clock(m, v.presented_time()) else {
            self.toast(super::ToastKind::Info, "No valid motion within 15 min before this scan.");
            return false;
        };
        let until = expires.unwrap_or(observed + Duration::minutes(15)).min(observed + Duration::minutes(15));
        if speed > 200. || scan >= until || v.site.is_none() || v.site.as_deref() != v.displayed_station()
            || (v.timeline.following && Utc::now() >= until) {
            self.toast(super::ToastKind::Info, "Choose a current storm on a station radar.");
            return false;
        }
        let site = v.site.clone().unwrap();
        for pane in &mut self.views {
            if pane.site.as_ref() != Some(&site) || pane.displayed_station() != Some(site.as_str())
                || !pane.presented_time().is_some_and(|t| t >= observed && t < until)
                || (pane.timeline.following && Utc::now() >= until) { continue; }
            let previous = pane.motion_origin.as_ref().filter(|m| m.matches(pane))
                .map_or((pane.storm_dir_deg, pane.storm_speed_kt), |m| m.previous);
            pane.storm_dir_deg = direction;
            pane.storm_speed_kt = speed;
            pane.motion_origin = Some(crate::view::MotionOrigin {
                cell: cell.cloned().map(Box::new), previous, source, site: site.clone(),
                observed, until, direction, speed,
            });
        }
        self.toast(super::ToastKind::Info, format!("{source} · {direction:.0}° toward at {speed:.0} kt · Applied to storm velocity"));
        true
    }

    pub(super) fn sync_selected_warning(&mut self, event: String) {
        if self
            .storm_inspector
            .selection
            .as_ref()
            .is_some_and(|selection| {
                selection.pane == self.active
                    && matches!(&selection.source, Source::Warning(current) if *current == event)
            })
        {
            return;
        }
        let point = self
            .active_alert_features()
            .iter()
            .find(|feature| matches_warning(feature, &event))
            .and_then(super::warning_centroid);
        self.storm_inspector
            .select_warning(self.active, event, point);
    }

    pub(super) fn storm_slots_menu(&mut self, ui: &mut egui::Ui) -> bool {
        if self.storm_inspector.slots.iter().all(Option::is_none) {
            return false;
        }
        let mut requested = None;
        let mut reviewed = None;
        let mut changed = false;
        let mut updates = self.storm_inspector.slots.each_ref().map(|slot|
            slot.as_ref().filter(|slot| slot.session.following).map(|slot| self.storm_slot_updates(slot)));
        ui.separator();
        ui.label("Pinned storms");
        for (index, slot) in self.storm_inspector.slots.iter_mut().enumerate() {
            let Some(saved) = slot.as_ref() else {
                continue;
            };
            let site = saved.site.as_deref().unwrap_or("Radar");
            let clear = ui
                .horizontal(|ui| {
                    if ui
                        .button(format!("Storm {} · {} · {site}", index + 1, saved.label))
                        .named(&format!("Restore Storm {}", index + 1))
                        .clicked()
                    {
                        requested = Some((index, saved.clone()));
                    }
                    ui.button("Clear")
                        .on_hover_text(format!("Clear Storm {}", index + 1))
                        .clicked()
                })
                .inner;
            if let Some(update) = updates[index].take() {
                ui.weak(format!("Last reviewed {}", crate::timefmt::fmt_date_clock(saved.viewed_at, self.settings.tz_for(saved.site.as_deref()))));
                if !update.is_empty() { ui.label(update); }
                let label = format!("Mark Storm {} updates reviewed", index + 1);
                if ui.button("Mark reviewed").named(&label).clicked() { reviewed = Some(index); }
            }
            if clear {
                *slot = None;
                changed = true;
            }
        }
        if let Some(index) = reviewed {
            if let Some(slot) = &mut self.storm_inspector.slots[index] {
                slot.viewed_at = Utc::now();
                if let Source::Warning(event) = &slot.selection.source {
                    let latest = self.alert_features.iter().filter(|feature| matches_warning(feature, event))
                        .filter_map(|feature| feature.alert.as_ref()).max_by_key(|alert| alert.sent_at);
                    if let Some(alert) = latest { slot.reviewed_message = Some(alert.id.clone()); }
                }
                changed = true;
            }
        }
        if changed { self.save_storm_slots(); }
        let Some((_, mut saved)) = requested else {
            return false;
        };
        let pane = if super::chrome::compact(ui.ctx()) {
            self.active
        } else {
            saved.selection.pane.min(self.views.len() - 1)
        };
        saved.restore(&mut self.views[pane]);
        self.active = pane;
        self.warning_popup = None;
        self.detail = None;
        self.cell_popup = None;
        self.follow_cell = None;
        self.storm_inspector.clear_selection();
        saved.selection.pane = pane;
        self.storm_inspector.selection = Some(saved.selection);
        ui.ctx().request_repaint();
        true
    }

    fn save_storm_slots(&mut self) {
        if let Err(error) = self.storm_inspector.save_slots() {
            log::warn!("pinned storms could not be saved: {error}");
            self.toast(super::ToastKind::Info, "Pinned storms could not be saved on this device.");
        }
    }

    fn storm_slot_updates(&self, slot: &StormSlot) -> String {
        use std::collections::HashSet;
        let point = match &slot.selection.source {
            Source::Cell { station, id } if self.cells_site.as_ref() == Some(station) => self.storm_cells.iter()
                .find(|cell| &cell.id == id && cell.time.is_some_and(|at| at >= slot.viewed_at - Duration::minutes(15)))
                .map(|cell| [cell.lon, cell.lat]).or(slot.selection.anchor),
            _ => slot.selection.anchor,
        };
        let now = Utc::now();
        let after_review = |at: Option<DateTime<Utc>>| at.is_some_and(|at| slot.viewed_at < at && at <= now);
        let features = self.alert_features.iter().chain(self.warning_context.retained_warning_features());
        let identity = |feature: &GeoFeature| {
            matches!(&slot.selection.source, Source::Warning(event) if matches_warning(feature, event))
        };
        let predecessors = features.clone().filter(|feature| identity(feature)).filter_map(|feature| feature.alert.as_ref())
            .map(|alert| wxdata::alerts::cap_id(&alert.id))
            .chain(slot.reviewed_message.as_deref().map(wxdata::alerts::cap_id)).collect::<HashSet<_>>();
        let relation = |feature: &GeoFeature| {
            feature.alert.as_ref().filter(|_| feature.kind == FeatureKind::Warning).and_then(|alert| {
                warning_relationship(identity(feature), &predecessors, &alert.references)
            })
        };
        let local: Vec<_> = features.filter(|feature| relation(feature).is_some()
            || point.is_some_and(|[lon, lat]| feature.contains(lon, lat))).collect();
        let warnings = local.iter().filter(|feature| relation(feature) == Some(WarningLink::Revision))
            .filter_map(|feature| feature.alert.as_ref().filter(|alert| after_review(alert.sent_at)))
            .map(|alert| (alert.id.as_str(), alert.sent_at)).collect::<HashSet<_>>().len();
        let successors = local.iter().filter(|feature| relation(feature) == Some(WarningLink::Successor))
            .filter_map(|feature| feature.alert.as_ref().filter(|alert| after_review(alert.sent_at)))
            .map(|alert| alert.event.as_str()).collect::<std::collections::BTreeSet<_>>();
        let reports = self.storm_reports.iter().filter(|report| after_review(report.issued_at) && report.known_at(now))
            .filter(|report| local.iter()
                .any(|feature| feature.distance_km(report.lon, report.lat) == 0.0)
                || point.is_some_and(|point| crate::geo::great_circle(point, [report.lon, report.lat]).0 <= 5.0))
            .map(|report| (report.product_id.as_deref(), report.valid_time, report.lat.to_bits(), report.lon.to_bits(), report.kind.label()))
            .collect::<HashSet<_>>().len();
        let scans = slot.site.as_ref().map_or(0, |site| {
            self.views.iter().filter(|view| view.site.as_ref() == Some(site))
                .flat_map(|view| view.timeline.frames.iter().map(|id| (id.name(), id.date_time())))
                .chain(self.scan_cache.iter().filter(|(name, _)| name.starts_with(site))
                    .map(|(name, _)| (name.as_str(), wxdata::level2::Identifier::new(name.to_string()).date_time())))
                .filter_map(|(name, time)| time.filter(|at| *at > slot.viewed_at).map(|_| name))
                .collect::<HashSet<_>>().len()
        });
        let mut updates = [(warnings, "warning revision"), (reports, "report"), (scans, "scan")]
            .into_iter().filter(|(count, _)| *count > 0)
            .map(|(count, label)| format!("{count} new {label}{}", if count == 1 { "" } else { "s" }))
            .collect::<Vec<_>>();
        if !successors.is_empty() {
            updates.push(format!("Linked successor: {}", successors.into_iter().collect::<Vec<_>>().join(", ")));
        }
        if ["Weather alerts", "Storm reports"].iter().any(|&feed| {
            let health = self.request_health(super::RequestLane::Feed(feed));
            health.error.is_some() || !health.last_success.is_some_and(|age| age <= health.freshness_window)
        }) {
            updates.push("Recent warning and report coverage is incomplete.".into());
        }
        updates.join(" · ")
    }

    fn inspector_cell(&self, idx: usize, live: bool) -> Option<&Cell> {
        let selection = self
            .storm_inspector
            .selection
            .as_ref()
            .filter(|selection| selection.pane == idx)?;
        let Source::Cell { station, id } = &selection.source else {
            return None;
        };
        let view = &self.views[idx];
        (live
            && self.filters.show_cells
            && self.cells_site.as_deref() == Some(station)
            && view.site.as_deref() == Some(station)
            && view.displayed_station() == Some(station))
        .then(|| self.storm_cells.iter().find(|cell| cell.id == *id))
        .flatten()
    }

    fn show_ground_observations(
        &self,
        ui: &mut egui::Ui,
        pane: usize,
        (scan, frame): (DateTime<Utc>, DisplayedOverlayFrame),
        point: [f64; 2],
        warning: Option<&GeoFeature>,
        cell: Option<&Cell>,
    ) {
        use wxdata::spc::ReportKind;
        let live = frame == DisplayedOverlayFrame::Live;
        let time = |at| fmt_clock(at, self.settings.tz_for(self.views[pane].site.as_deref()), false);
        let text_distance = |km| crate::geo::fmt_distance(km, self.metric_in(pane), 1);
        let local = |[lon, lat]: [f64; 2]| {
            if let Some(warning) = warning {
                return warning.distance_km(lon, lat) == 0.0;
            }
            crate::geo::great_circle(point, [lon, lat]).0 <= 5.0
        };
        if let Some((hail, at)) = cell.and_then(|cell| cell.hail_in.zip(cell.time))
            .filter(|(_, at)| *at <= scan && scan - *at <= Duration::minutes(15))
        {
            ui.label(format!("Radar-estimated hail {hail:.2} in · SCIT · {} · {}", time(at), text_distance(0.0)));
        } else if let Some(frame) = self.field_state(pane, crate::render::FieldLayer::Mesh)
            .and_then(|state| state.frame.as_ref())
            .filter(|frame| frame.stamp.valid_time <= scan && scan - frame.stamp.valid_time <= Duration::minutes(15))
        {
            let sample = frame.sample(point[0], point[1]);
            if let Some(hail) = sample.value.filter(|size| *size > 0.0) {
                ui.label(format!("Radar-estimated hail {hail:.0} {} · MRMS MESH · {} · {}",
                    sample.units, time(sample.valid_time), text_distance(0.0)));
            }
        }
        if let Some(shown) = self.pane_shown.get(&pane).filter(|shown| shown.1 == Moment::Velocity && shown.5.is_none())
            .filter(|_| self.station_measurement_is_painted(pane))
        {
            if let Some(value) = self.views[pane].volume.as_ref()
                .and_then(|volume| volume.cached_display_sweep((shown.1, shown.2, shown.6, shown.8, shown.10)))
                .and_then(|sweep| sweep.sample_at(point[0], point[1]))
                .filter(|gate| !gate.folded).and_then(|gate| gate.value)
            {
                ui.label(format!("Radar radial velocity {value:+.1} m/s · {} · {}", time(scan), text_distance(0.0)));
            }
        }
        let reports = frame.reports(&self.storm_reports, &self.arch_lsr);
        let mut matched = false;
        for kind in [ReportKind::Hail, ReportKind::Wind] {
            let report = reports.iter().filter(|report| report.kind == kind && !report.magnitude.is_empty()
                && report_matches_scan(report, scan, live) && local([report.lon, report.lat]))
                .map(|report| (report, crate::geo::great_circle(point, [report.lon, report.lat]).0))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((report, distance)) = report {
                matched = true;
                let qualifier = match report.qualifier.as_deref() {
                    Some("M") => "Measured", Some("E") => "Estimated", _ => "Reported",
                };
                let source = report.source.as_deref().unwrap_or("NWS local storm report");
                let at = report.valid_time.map(&time).unwrap_or_default();
                ui.label(format!("{qualifier} {} {} · {source} · {at} · {}", kind.label().to_lowercase(), report.magnitude, text_distance(distance)));
            }
        }
        if live {
            let gust = self.stations.obs.iter().filter_map(|obs| {
                let at = obs.time?;
                let gust = obs.gust_kt?;
                let point_ob = [obs.lon, obs.lat];
                (at <= scan && scan - at <= Duration::minutes(15) && local(point_ob))
                    .then(|| (crate::geo::great_circle(point, point_ob).0, at, gust, &obs.id, obs.network.label()))
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((distance, at, gust, id, source)) = gust {
                matched = true;
                ui.label(format!("Measured gust {gust:.0} kt · {id} {source} · {} · {}", time(at), text_distance(distance)));
            }
        }
        if !matched { ui.weak("No matching ground observation in the 15 minutes before this scan."); }
    }

    pub(super) fn focused_basemap_labels(
        &mut self,
        idx: usize,
        overlay: &PaneOverlay,
        labels: &Arc<crate::labelplace::BasemapLabels>,
    ) -> Option<Arc<crate::labelplace::FocusedPlaces>> {
        if self.views[idx].camera.zoom < 6.0 {
            return None;
        }
        let selection = self
            .storm_inspector
            .selection
            .as_ref()
            .filter(|selection| selection.pane == idx)?;
        let cell = self.inspector_cell(idx, overlay.key.frame == DisplayedOverlayFrame::Live);
        let origin = cell.map(|cell| [cell.lon, cell.lat]);
        let cell_motion = cell.and_then(|cell| {
            Some(Motion {
                at: cell.time,
                direction: cell.mvt_deg?,
                speed: cell.mvt_kt?,
                origins: origin.as_slice(),
                expires: None,
                source: "Radar storm-cell tracking (SCIT)",
            })
        });
        let mut features = overlay
            .alerts
            .iter()
            .filter(|feature| match &selection.source {
                Source::Warning(event) => matches_warning(feature, event),
                Source::Cell { .. } => false,
            });
        let first = features.next();
        if first.is_none() && origin.is_none() {
            return None;
        }
        let motion = first.and_then(warning_motion).or(cell_motion);
        let scan = self.views[idx].presented_time();
        let active_motion = motion.zip(scan).filter(|(motion, scan)| {
            motion.at.is_some_and(|at| {
                at <= *scan
                    && *scan - at <= Duration::minutes(15)
                    && motion.expires.is_none_or(|end| *scan < end)
            })
        });
        let motion_key = active_motion.and_then(|(motion, scan)| {
            motion.at.map(|at| {
                (
                    at.timestamp(),
                    scan.timestamp(),
                    motion.direction.to_bits(),
                    motion.speed.to_bits(),
                )
            })
        });
        let weak = Arc::downgrade(labels);
        if let Some(cached) = &self.storm_inspector.labels {
            if cached.basemap.ptr_eq(&weak)
                && cached.revision == overlay.revision
                && cached.motion == motion_key
                && cached.origin == origin
            {
                return Some(Arc::clone(&cached.places));
            }
        }
        let parts: Vec<_> = first
            .into_iter()
            .chain(features)
            .filter_map(|feature| feature.bbox().map(|bounds| (bounds, feature)))
            .collect();
        let selected = labels
            .draw_order()
            .filter(|(_, label, first_pass)| {
                *first_pass && (label.city || label.shield != crate::vector_tiles::RoadShield::None)
            })
            .filter_map(|(key, label, _)| {
                let (lon, lat) =
                    crate::render::mercator::world_to_lonlat(label.world[0], label.world[1]);
                let near = parts.iter().any(|(bounds, feature)| {
                    let (west, south, east, north) = *bounds;
                    let local_lon = wxdata::overlay::longitude_near(lon, west);
                    local_lon >= west
                        && local_lon <= east
                        && lat >= south
                        && lat <= north
                        && feature.contains(lon, lat)
                }) || origin
                    .is_some_and(|origin| crate::geo::great_circle(origin, [lon, lat]).0 <= 8.0)
                    || active_motion
                        .is_some_and(|(motion, scan)| in_focus_path(motion, scan, [lon, lat]));
                near.then(|| (key, label.clone()))
            })
            .take(48)
            .collect();
        let places = Arc::new(crate::labelplace::FocusedPlaces::new(selected));
        self.storm_inspector.labels = Some(FocusedLabels {
            basemap: weak,
            revision: overlay.revision,
            motion: motion_key,
            origin,
            places: Arc::clone(&places),
        });
        Some(places)
    }
    pub(super) fn storm_inspector_available(&self, rect: Rect) -> bool {
        !self.embed && rect.width() >= 180.0 && rect.height() >= 220.0
    }

    pub(super) fn show_storm_inspector(
        &mut self,
        idx: usize,
        cam: Camera,
        rect: Rect,
        overlay: &PaneOverlay,
        painter: &egui::Painter,
    ) {
        if !self.storm_inspector.shows_inspector() || !self.storm_inspector_available(rect) || self.radar_only_active() {
            return;
        }
        if let Some(details) = &mut self.storm_inspector.track_details {
            details.poll();
        }
        if let Some(result) = self.storm_inspector.camera_capture_check.as_ref().and_then(|rx| {
            match rx.try_recv() {
                Ok(captures) => Some(captures),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Vec::new()),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            }
        }) {
            self.storm_inspector.camera_capture_check = None;
            self.storm_inspector.camera_captures.extend(result);
        }
        if self.storm_inspector.camera_capture_checked.is_some_and(|at| at.elapsed().as_secs() >= 300) {
            self.storm_inspector.camera_capture_checked = None;
            self.storm_inspector.camera_captures.clear();
        }
        let Some(selection) = self
            .storm_inspector
            .selection
            .as_ref()
            .filter(|s| s.pane == idx)
        else {
            return;
        };
        let view = &self.views[idx];
        let tz = self.settings.tz_for(view.site.as_deref());
        let time = |value| fmt_clock(value, tz, false);
        let mut cell_details = None;
        let mut close = false;
        let mut arm = false;
        let scan = view.presented_time();
        let live = overlay.key.frame == DisplayedOverlayFrame::Live;
        let picked = self.storm_inspector.target;
        let picking = self.storm_inspector.picking;
        if (self.map_margin_open() || self.detail.is_some()) && !picking {
            return;
        }
        let warning = match &selection.source {
            Source::Warning(key) => overlay.alerts.iter()
                // SPC watch boxes are separate map overlays. Never borrow one for a past scan.
                .chain(self.overlays.iter().filter(|f| live && f.kind == FeatureKind::WatchBox))
                .find(|feature| matches_warning(feature, key)),
            Source::Cell { .. } => None,
        };
        let cell = self.inspector_cell(idx, live);
        let storm_point = cell
            .map(|cell| [cell.lon, cell.lat])
            .or_else(|| warning.and_then(super::warning_centroid))
            .or(selection.anchor);
        let details_point = picked.or(storm_point);
        let mut slot_action = None;
        let mut browse_cameras = cell.is_some() && self.storm_inspector.camera_focus.is_some();
        let mut capture_requests = Vec::new();
        let mut camera_action = None;
        let mut neighbor_action = None;
        let mut track_action = None;
        let mut close_track = false;
        let mut track_warning = None;
        let mut ground_focus = None;
        let ctx = painter.ctx();
        let compact = super::chrome::compact(ctx);
        let width = (rect.width() - 24.0).min(288.0);
        let max_height = (rect.height() * 0.42).clamp(90.0, 220.0);
        let fallback_pos =
            rect.center_top() + Vec2::new(-width * 0.5, if compact { 142.0 } else { 92.0 });
        let card_at = if picking {
            fallback_pos
        } else {
            let Some(point) = details_point else {
                return;
            };
            let (x, y) = cam.world_to_screen(
                lonlat_to_world(point[0], point[1]),
                (rect.width(), rect.height()),
            );
            let anchor = rect.min + Vec2::new(x, y);
            if !rect.contains(anchor) {
                fallback_pos
            } else {
                painter.circle_filled(anchor, 5.0, Color32::from_rgb(11, 23, 33));
                painter.circle_stroke(anchor, 5.0, Stroke::new(1.5, Color32::WHITE));
                let x = if anchor.x + width + 22.0 <= rect.right() {
                    anchor.x + 12.0
                } else {
                    (anchor.x - width - 12.0).max(rect.left() + 10.0)
                };
                let min_y = rect.top() + if compact { 142.0 } else { 54.0 };
                let max_y = (rect.bottom() - max_height - 50.0).max(min_y);
                Pos2::new(x, (anchor.y - 22.0).clamp(min_y, max_y))
            }
        };

        let cell_origin = cell.map(|c| [c.lon, c.lat]);
        let motion = if let Some(feature) = warning.filter(|f| f.kind == FeatureKind::Warning) {
            warning_motion(feature)
        } else {
            cell.and_then(|c| {
                Some(Motion {
                    at: c.time,
                    direction: c.mvt_deg?,
                    speed: c.mvt_kt?,
                    origins: cell_origin.as_slice(),
                    expires: None,
                    source: "Radar storm-cell tracking (SCIT)",
                })
            })
        };
        let mut use_motion = false;
        if let Some((motion, scan)) = motion.zip(scan) {
            if let Some(&observed) = motion.origins.first() {
                if live && self.storm_inspector.track_details.as_ref()
                    .is_some_and(|details| details.office_moved(scan, observed)) {
                    track_action = Some(TrackTool::Offices);
                }
            }
        }
        if let Some((details, scan)) = self.storm_inspector.track_details.as_ref().zip(scan) {
            details.paint(painter, cam, rect, scan);
        }
        let area = egui::Area::new(egui::Id::new(("storm_inspector", idx)))
            .order(egui::Order::Foreground)
            .constrain_to(rect)
            .fixed_pos(card_at);
        let response = area.show(ctx, |ui| {
            ui.set_max_width(width);
            crate::ui::style::window(ctx).show(ui, |ui| {
                let row = if compact { 38.0 } else { 26.0 };
                ui.horizontal(|ui| {
                    ui.strong(if picking || picked.is_some() {
                        "Storm arrival"
                    } else {
                        "Storm cell"
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_sized([row, row], egui::Button::new("×"))
                            .on_hover_text("Close storm details")
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                let can_browse =
                    !picking && details_point.is_some() && cell.is_some();
                if can_browse {
                    let label = if browse_cameras {
                        "Back to storm"
                    } else {
                        "Nearby cameras"
                    };
                    if ui
                        .add(egui::Button::new(label).min_size(egui::vec2(0.0, row)))
                        .named(label)
                        .clicked()
                    {
                        browse_cameras = !browse_cameras;
                    }
                }
                egui::ScrollArea::vertical()
                    .max_height((max_height - row * if can_browse { 2.0 } else { 1.0 }).max(row))
                    .show(ui, |ui| {
                        if let Some(point) = details_point.filter(|_| can_browse && browse_cameras) {
                            let nearby = nearby_cameras(point, &self.webcams, &self.stations.cams);
                            if nearby.is_empty() {
                                ui.weak("No usable cameras in the loaded nearby catalogs.");
                            }
                            let motion_status = motion.ok_or("Storm motion is unavailable for this scan.")
                                .and_then(|motion| motion_clock(motion, scan).map(|_| motion));
                            let mut in_path = Vec::new();
                            let mut nearby_list = Vec::new();
                            for (distance, camera) in nearby {
                                if let Some((_, minutes)) = motion_status.ok()
                                    .and_then(|motion| estimate(motion, scan, camera.position()).ok()) {
                                    in_path.push((minutes, distance, camera));
                                } else if nearby_list.len() < 3 {
                                    nearby_list.push((distance, camera));
                                }
                            }
                            in_path.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
                            let now = Utc::now();
                            let mut unverified = Vec::new();
                            let mut ranked = Vec::new();
                            for (minutes, distance, camera) in in_path.into_iter().take(8) {
                                let id = camera.faa_id();
                                let capture = id.and_then(|id| self.storm_inspector.camera_captures.get(&id));
                                if let Some(id) = id.filter(|_| capture.is_none() && capture_requests.len() < 6) {
                                    capture_requests.push(id);
                                }
                                if live && capture.copied().flatten().is_some_and(|at| {
                                    (0..=900).contains(&(now - at).num_seconds())
                                }) {
                                    ranked.push((minutes, distance, camera));
                                } else {
                                    unverified.push((minutes, distance, camera, capture.copied().flatten().is_some()));
                                }
                            }
                            let mut row_button = |ui: &mut egui::Ui, label: String, camera| {
                                if ui
                                    .add(
                                        egui::Button::new(&label)
                                            .wrap()
                                            .min_size(egui::vec2(0.0, row)),
                                    )
                                    .named(&label)
                                    .clicked()
                                {
                                    camera_action = Some(camera);
                                }
                            };
                            if !ranked.is_empty() {
                                ui.strong("Recent captures in the path");
                                for (minutes, distance, camera) in ranked.into_iter().take(3) {
                                    let lower = (minutes.min(44) / 5) * 5;
                                    row_button(ui, format!("{} · about {lower}–{} min",
                                        camera.label(distance, self.metric_in(idx)), lower + 5), camera);
                                }
                            }
                            if !unverified.is_empty() {
                                ui.strong("In the path · capture unverified");
                                for (_, distance, camera, stale) in unverified.into_iter().take(3) {
                                    let status = if stale && live { "stale still" } else { "capture match unavailable" };
                                    row_button(ui, format!("{} · {status}", camera.label(distance, self.metric_in(idx))), camera);
                                }
                            }
                            if let Err(reason) = motion_status { ui.weak(reason); }
                            if !nearby_list.is_empty() {
                                ui.strong(if motion_status.is_ok() { "Nearby outside the projected path" } else { "Nearby cameras" });
                                for (distance, camera) in nearby_list {
                                    row_button(ui, camera.label(distance, self.metric_in(idx)), camera);
                                }
                            }
                            if !live {
                                ui.weak("Camera imagery is separate from radar history.");
                            }
                            return;
                        }
                        if let Some(details) = &self.storm_inspector.track_details {
                            close_track = ui.button("Back to storm").clicked();
                            if let Some(scan) = scan {
                                track_warning = details.show(ui, scan, time, &overlay.alerts);
                            }
                            return;
                        }
                        if !picking && motion.is_some() && idx == self.active {
                            let label = if cell.is_some() { "Use cell motion" } else { "Use warning motion" };
                            use_motion = ui.button(label).named(label).clicked();
                        }
                        if !picking && cell.is_some() {
                            if let Some([lon, lat]) = storm_point {
                                use wxdata::glm::GlmRate;
                                if live {
                                    if let Ok(feed) = self.glm.lock() {
                                        let rate = feed.local_rate(lon, lat, scan.unwrap_or_else(Utc::now));
                                        let text = match rate {
                                            GlmRate::Observed { satellite, flashes_per_minute, end } => format!(
                                                "{flashes_per_minute:.1} flashes/min · 30 mi · 10 min to {} · {}", time(end), satellite.name()),
                                            GlmRate::Incomplete(satellite, end) => format!(
                                                "Lightning rate unavailable · incomplete 10-min coverage · {} · last {}", satellite.name(), time(end)),
                                            GlmRate::Unavailable(satellite) => format!("Lightning rate unavailable · awaiting {} coverage", satellite.name()),
                                            GlmRate::OutsideCoverage => "Lightning rate unavailable · outside GLM coverage".into(),
                                        };
                                        ui.small(text);
                                    }
                                } else {
                                    ui.small("Lightning rate unavailable for archived scans");
                                }
                            }
                        }
                        if picking {
                            ui.label("Tap a point on this map to estimate storm arrival.");
                        } else if let Some(target) = picked {
                            if let Some(m) = motion {
                                let source = m.source;
                                let observed = m.at;
                                match estimate(m, scan, target) {
                                    Ok((arrival, minutes)) if !live || arrival >= Utc::now() => {
                                        ui.label(
                                            egui::RichText::new(format!("About {}", time(arrival)))
                                                .heading(),
                                        );
                                        ui.label(format!("{minutes} min from displayed scan"));
                                    }
                                    Ok(_) => {
                                        ui.label("The projected arrival time has passed.");
                                    }
                                    Err(reason) => {
                                        ui.label(reason);
                                    }
                                }
                                ui.small(observed.map_or_else(
                                    || source.to_owned(),
                                    |at| format!("{source} · {}", time(at)),
                                ));
                            } else {
                                ui.label("Storm motion is unavailable for this scan.");
                            }
                            arm = ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new("Choose another point"),
                                )
                                .clicked();
                        } else if let Some(cell) = cell {
                            ui.small(format!(
                                "Cell {} · Radar storm-cell tracking (SCIT)",
                                cell.id
                            ));
                            if let (Some(deg), Some(kt)) = (cell.mvt_deg, cell.mvt_kt) {
                                ui.label(format!(
                                    "Moving {} · {}",
                                    crate::geo::compass(deg),
                                    self.settings.priority_rules.format_track_speed(kt)
                                ));
                            }
                            if let Some(dbz) = cell.max_dbz {
                                ui.label(format!("Peak reflectivity {dbz:.0} dBZ"));
                            }
                            if let Some(size) = cell.hail_in {
                                ui.label(format!("Estimated hail {size:.2} in"));
                            }
                            if let Some(chance) = cell.poh {
                                ui.label(format!("Hail probability {chance}%"));
                            }
                            if let Some(chance) = cell.posh {
                                ui.label(format!("Severe hail probability {chance}%"));
                            }
                            arm = ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new("Estimate arrival here"),
                                )
                                .clicked();
                            if ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new("Full cell details"),
                                )
                                .clicked()
                            {
                                cell_details = Some(cell.clone());
                            }
                        } else {
                            ui.weak("This storm cell is unavailable at the displayed scan.");
                        }
                        if !picking && cell.is_some() {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                for (index, slot) in self.storm_inspector.slots.iter().enumerate() {
                                    let label = if slot.is_some() {
                                        format!("Replace Storm {}", index + 1)
                                    } else {
                                        format!("Pin as Storm {}", index + 1)
                                    };
                                    if ui
                                        .add(
                                            egui::Button::new(&label)
                                                .min_size(egui::vec2(0.0, row)),
                                        )
                                        .named(&label)
                                        .clicked()
                                    {
                                        slot_action = Some(index);
                                    }
                                }
                            });
                            if let Some(point) = storm_point {
                                neighbor_action = self.storm_neighbor_ui(ui, idx, point);
                                self.radar_inspection_controls(ui, idx, point);
                                let published = motion.and_then(|motion| {
                                    let [origin] = motion.origins else { return None; };
                                    let observed = motion.at?;
                                    let issued = match warning {
                                        Some(feature) => feature.alert.as_ref()?.sent_at?,
                                        None => observed,
                                    };
                                    Some(super::storm_history::PublishedTrack { origin: *origin, observed, issued,
                                        expires: motion.expires, direction: motion.direction, speed_kt: motion.speed,
                                        source: motion.source })
                                });
                                self.storm_history_button(ui, idx, point, published);
                                if let Some(scan) = scan {
                                    ui.collapsing("Ground observations", |ui| {
                                        ground_focus = Some(point);
                                        self.show_ground_observations(ui, idx, (scan, overlay.key.frame), point, warning, cell);
                                    });
                                }
                                if motion.is_some() {
                                    ui.horizontal_wrapped(|ui| {
                                        for (tool, label) in [
                                            (TrackTool::Roads, "Highway crossings"), (TrackTool::Coverage, "Beam coverage"),
                                            (TrackTool::Offices, "Forecast offices along track"),
                                        ] {
                                            if ui.button(label).named(label).clicked() { track_action = Some(tool); }
                                        }
                                    });
                                }
                            }
                        }
                    });
            });
        });
        let save_slot = slot_action.and_then(|index| {
            let label = if let Some(warning) = warning {
                warning.title.clone()
            } else if let Some(cell) = cell {
                format!("Cell {}", cell.id)
            } else {
                "Storm".into()
            };
            StormSlot::capture(selection, view, label).map(|mut slot| {
                slot.reviewed_message = warning.and_then(|feature| feature.alert.as_ref()).map(|alert| alert.id.clone());
                (index, slot)
            })
        });
        let camera_site = camera_action.map(|cam| match cam {
            NearbyCamera::Weather(cam) => (Some(cam.clone()), None),
            NearbyCamera::Highway(cam) => (None, Some(cam.clone())),
        });
        let track = track_action.zip(motion.zip(scan)).and_then(|(tool, (motion, scan))|
            Some((tool, projected_track(motion, scan, live), *motion.origins.first()?, scan)));
        if use_motion {
            if let Some(m) = motion {
                if let Some(cell) = cell {
                    self.use_cell_motion(cell.clone());
                } else {
                    self.use_storm_vector("Warning", m.direction, m.speed, m.at, m.expires, None);
                }
            }
            return;
        }
        self.mobile_occlusion.push(response.response.rect);
        self.storm_inspector.camera_focus = browse_cameras.then_some(details_point).flatten();
        if live && !capture_requests.is_empty() && self.storm_inspector.camera_capture_check.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            self.storm_inspector.camera_capture_check = Some(rx);
            self.storm_inspector.camera_capture_checked = Some(Instant::now());
            let http = self.http.clone();
            let ctx = ctx.clone();
            self.spawner.spawn(async move {
                let captures = futures_util::future::join_all(capture_requests.into_iter().map(|id| {
                    let http = &http;
                    async move {
                        let time = wxdata::webcams::latest_photo(http, id).await.ok().flatten().and_then(|photo| photo.captured_at);
                        (id, time)
                    }
                })).await;
                let _ = tx.send(captures);
                ctx.request_repaint();
            });
        }
        self.storm_inspector.ground_focus = ground_focus;
        if close_track { self.storm_inspector.track_details = None; }
        if let Some((tool, points, observed, scan)) = track.filter(|_| !close_track) {
            if points.is_empty() {
                self.toast(super::ToastKind::Info, "Usable storm motion is unavailable for this scan.");
            } else {
                self.storm_inspector.track_details = Some(TrackDetails::start(self, idx, ctx, tool, points, observed, scan));
            }
        }
        if let Some(card) = track_warning { self.open_warning_card(card, live); }
        if let Some((index, slot)) = save_slot {
            self.storm_inspector.slots[index] = Some(slot);
            self.save_storm_slots();
        } else if slot_action.is_some() {
            self.toast(
                super::ToastKind::Info,
                "Waiting for a displayed radar scan.",
            );
        }
        if let Some(action) = neighbor_action {
            self.apply_storm_neighbor(action, ctx);
        }
        if let Some((weather, highway)) = camera_site {
            if let Some(cam) = weather {
                self.open_webcam(&cam, ctx);
            }
            if let Some(cam) = highway {
                self.open_dotcam(&cam, ctx);
            }
        }
        if let Some(cell) = cell_details {
            self.active = idx;
            self.cell_popup = Some(cell);
            close = true;
        }
        if close {
            self.storm_inspector.clear_selection();
        } else if arm {
            self.cancel_velocity_pin_pick();
            self.tool = MapTool::Interrogate;
            self.storm_inspector.picking = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_successor_requires_the_official_predecessor_identity() {
        let predecessors = ["prior-cap-message"].into_iter().collect();
        assert_eq!(warning_relationship(true, &predecessors, &[]), Some(WarningLink::Revision));
        assert_eq!(warning_relationship(false, &predecessors, &["another-warning".into()]), None);
        assert_eq!(warning_relationship(false, &predecessors,
            &["https://api.weather.gov/alerts/prior-cap-message".into()]), Some(WarningLink::Successor));
    }

    #[test]
    fn storm_slot_restores_its_camera_and_archive_clock() {
        let time = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let camera = Camera::at_lonlat(-97.0, 33.0, 8.2);
        let mut view = super::super::MapView::new(Some("KFWS".into()), camera);
        view.timeline.following = false;
        view.timeline.seek_target = Some(time);
        view.tilt = 2;
        let mut inspector = StormInspector::default();
        inspector.select_warning(0, "test warning".into(), Some([-97.0, 33.0]));
        let mut slot = StormSlot::capture(
            inspector.selection.as_ref().unwrap(),
            &view,
            "Tornado Warning".into(),
        )
        .unwrap();
        slot.viewed_at = time;
        slot.reviewed_message = Some("last-cap-message".into());
        let saved = serde_json::to_string(&(1_u8, [Some(slot), None])).unwrap();
        let (_, [restored, _]): (u8, [Option<StormSlot>; 2]) = serde_json::from_str(&saved).unwrap();
        let slot = restored.unwrap();
        assert_eq!(slot.viewed_at, time);
        assert_eq!(slot.reviewed_message.as_deref(), Some("last-cap-message"));
        view.camera.zoom = 3.0;
        view.timeline.go_head();
        view.tilt = 0;
        slot.restore(&mut view);
        assert_eq!(view.camera, camera);
        assert_eq!(view.tilt, 2);
        assert_eq!(view.timeline.seek_target, Some(time));
        assert!(!view.timeline.following);
    }

    #[test]
    fn storm_slot_uses_the_painted_volume_reference_for_a_late_cut_across_midnight() {
        use nexrad_model::data::{
            MomentData, PulseWidth, Radial, RadialStatus, Scan, Sweep, VolumeCoveragePattern,
        };
        let reference = "2026-12-06T23:57:00Z".parse::<DateTime<Utc>>().unwrap();
        let late_cut = reference + Duration::minutes(4);
        let reflectivity = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![106]);
        let radial = Radial::new(
            late_cut.timestamp_millis(),
            0,
            0.0,
            0.5,
            RadialStatus::ScanStart,
            1,
            0.5,
            Some(reflectivity),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let vcp = VolumeCoveragePattern::new(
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
        );
        let scan = Arc::new(Scan::new(vcp, vec![Sweep::new(1, vec![radial])]));
        let mut view = MapView::new(Some("KDMX".into()), Camera::at_lonlat(-93.7, 41.7, 8.0));
        view.timeline.following = false;
        view.show_volume(Arc::clone(&scan), "KDMX-first".into(), reference);
        let cut = view.volume.as_ref().unwrap().cuts[0];
        view.cut_selection = Some((cut.ended_at_ms, view.moment, view.tilt));
        view.stage_presentation(1);
        view.acknowledge_presentation(1);
        assert_eq!(view.presented_time(), Some(late_cut));
        // A later volume has been decoded, but the previous cut still owns the painted view.
        view.show_volume(scan, "KDMX-second".into(), reference + Duration::minutes(5));
        let mut inspector = StormInspector::default();
        inspector.select_warning(0, "selected".into(), None);
        let slot = StormSlot::capture(
            inspector.selection.as_ref().unwrap(),
            &view,
            "Tornado Warning".into(),
        )
        .unwrap();
        slot.restore(&mut view);
        assert_eq!(view.timeline.seek_target, Some(reference));
        assert_eq!(view.timeline.date, reference.date_naive());
        let cut_recovery = view.recovery_cut.unwrap();
        assert_eq!(cut_recovery.volume_ms, reference.timestamp_millis());
        assert_eq!(cut_recovery.selection.0, cut.ended_at_ms);
    }

    #[test]
    fn camera_suggestions_skip_unavailable_cameras_and_choose_three_nearest() {
        use wxdata::dotcams::DotCam;
        let cam = |id: &str, lon: f64, usable: bool| DotCam {
            id: id.into(),
            agency: "fixture".into(),
            name: id.into(),
            route: String::new(),
            place: String::new(),
            lon,
            lat: 33.0,
            stream_url: None,
            image_url: usable.then(|| "https://example.com/still.jpg".into()),
        };
        let cameras = [
            cam("d", -97.40, true),
            cam("offline", -97.01, false),
            cam("b", -97.20, true),
            cam("a", -97.10, true),
            cam("c", -97.30, true),
            cam("distant", -101.0, true),
        ];
        let names: Vec<_> = nearby_cameras([-97.0, 33.0], &[], &cameras)
            .into_iter()
            .take(3)
            .map(|(_, camera)| match camera {
                NearbyCamera::Highway(camera) => camera.name.as_str(),
                NearbyCamera::Weather(_) => unreachable!(),
            })
            .collect();
        assert_eq!(names, ["a", "b", "c"]);
    }

    #[test]
    fn focus_path_requires_motion_valid_for_the_displayed_scan() {
        let at = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let start = [-97.0, 33.0];
        let motion = Motion {
            at: Some(at),
            direction: 90.0,
            speed: 60.0,
            origins: &[start],
            expires: None,
            source: "fixture",
        };
        let ahead = crate::geo::destination_point(start, 90.0, 18.0);
        let behind = crate::geo::destination_point(start, 270.0, 18.0);
        assert!(in_focus_path(motion, at, ahead));
        assert!(!in_focus_path(motion, at, behind));
        assert!(!in_focus_path(motion, at + Duration::minutes(16), ahead));
    }

    #[test]
    fn a_bulletin_never_opens_a_second_inspector_or_hides_explicit_tools() {
        let mut inspector = StormInspector::default();
        inspector.select_warning(0, "warning".into(), Some([-97., 35.]));
        assert!(!inspector.shows_inspector());
        inspector.clear_bulletin_focus();
        assert!(!inspector.has_selection());
        inspector.pick_warning_arrival(0, "warning".into());
        inspector.clear_bulletin_focus();
        assert!(inspector.shows_inspector());
        assert!(inspector.place_target(0, [-97., 35.]));
        inspector.clear_bulletin_focus();
        assert!(inspector.shows_inspector());
        inspector.select_cell(0, "KTLX", &Cell::default());
        inspector.clear_bulletin_focus();
        assert!(inspector.has_selected_cell());
        assert!(inspector.shows_inspector());
    }

    #[test]
    fn canceling_warning_arrival_clears_the_pending_selection() {
        let mut inspector = StormInspector::default();
        inspector.pick_warning_arrival(1, "tornado".into());
        assert!(inspector.is_picking(1));
        assert!(!inspector.place_target(0, [-97.0, 33.0]));
        assert!(inspector.cancel_pick());
        assert!(!inspector.has_selection());
    }

    #[test]
    fn arrival_uses_motion_time_and_requires_a_forward_fresh_target() {
        let at = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let origin = [-97.0, 33.0];
        let toward = crate::geo::destination_point(origin, 90.0, 37.04);
        let off_track = crate::geo::destination_point(origin, 0.0, 37.04);
        let motion = |stamp, expires| Motion {
            at: stamp,
            direction: 90.0,
            speed: 60.0,
            origins: std::slice::from_ref(&origin),
            expires,
            source: "fixture",
        };
        let scan = at + Duration::minutes(5);
        assert_eq!(
            estimate(motion(Some(at), None), Some(scan), toward),
            Ok((at + Duration::minutes(20), 15))
        );
        assert!(estimate(motion(Some(at), None), Some(scan), off_track).is_err());
        assert_eq!(
            estimate(motion(None, None), Some(scan), toward),
            Err("Motion observation time is unavailable.")
        );
        assert!(estimate(
            motion(Some(at), Some(at + Duration::minutes(18))),
            Some(scan),
            toward
        )
        .is_err());
        assert!(estimate(
            motion(Some(at), None),
            Some(at + Duration::minutes(16)),
            toward
        )
        .is_err());
    }
}
