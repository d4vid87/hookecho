use super::*;
use crate::render::mercator::{in_north_america, lonlat_to_world, world_to_lonlat};
use crate::ui::a11y::Named;
use wxdata::overlay::{AlertInfo, FeatureKind, StormMotion};

mod badge;
mod location;

const MOTION_MISSING: &str = "Storm motion not reported";
const NEARBY_KM: f64 = 25.0 * crate::geo::KM_PER_MILE;

#[derive(Clone)]
struct Place {
    label: String,
    point: [f64; 2],
}

enum LocationChoice {
    Search(Place),
    Saved(String),
}

impl LocationChoice {
    fn place(&self, markers: &[crate::settings::Marker]) -> Option<Place> {
        match self {
            Self::Search(place) => Some(place.clone()),
            Self::Saved(id) => markers.iter().find(|marker| &marker.id == id && valid_point([marker.lon, marker.lat]))
                .map(|marker| Place { label: marker.name.clone(), point: [marker.lon, marker.lat] }),
        }
    }
}

type PointStatus = ((u64, u64, u64), Instant, (u8, String));
type SearchResults = Result<wxdata::geocode::SearchChoices, String>;

#[derive(Default)]
pub(super) struct LeanWarnings {
    badge: Option<badge::Index>,
    place: Option<Place>,
    choice: Option<LocationChoice>,
    query: String,
    search: Option<Receiver<SearchResults>>,
    results: Option<SearchResults>,
    #[cfg(target_arch = "wasm32")]
    permission: Option<Receiver<bool>>,
    location_checked: bool,
    location_unavailable: bool,
    locating: Option<Instant>,
    #[cfg(target_arch = "wasm32")]
    refresh_fix: Option<Receiver<crate::gps::Fix>>,
    pub(in crate::app) location_open: bool,
    // Snapshot the order when opening, keeping targets still while new data arrives.
    saved_order: Vec<String>,
    pub(in crate::app) point_status: Option<PointStatus>,
    focus_search: bool,
    draft: Option<location::PlaceDraft>,
    show_styles: bool,
    // Only real device fixes can be saved with "Use my location". The map tool
    // also writes chase_pos when the user supplies a simulated chase point.
    device_fix: Option<([f64; 2], Instant)>,
    last_check: Option<Instant>,
    last_scope: Option<(Place, Option<String>)>,
    /// A polygon the user explicitly selected in National Overview.
    watched: Option<String>,
    pub(super) selected: Option<String>,
    covering: Vec<String>,
    nearby: Option<String>,
    saved_match: Option<(String, String)>,
    heard: std::collections::HashSet<String>,
    seen_feed: Option<DateTime<Utc>>,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export async function hookEchoLeanLocationGranted() {
    try { return (await navigator.permissions.query({name: 'geolocation'})).state === 'granted'; }
    catch (_) { return false; }
}")]
extern "C" {
    async fn hookEchoLeanLocationGranted() -> wasm_bindgen::JsValue;
}

fn valid_point([lon, lat]: [f64; 2]) -> bool {
    (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat)
}

fn bulletin_motion(alert: &AlertInfo) -> Option<(&StormMotion, f32)> {
    let motion = alert.motion.as_ref()?;
    ((0.0..=360.0).contains(&motion.deg) && motion.kt.is_finite() && motion.kt >= 0.0)
        .then_some((motion, (motion.deg + 180.0).rem_euclid(360.0)))
}

pub(super) fn motion_summary(alert: &AlertInfo) -> String {
    match bulletin_motion(alert) {
        None => MOTION_MISSING.into(),
        Some((motion, _)) if motion.kt == 0.0 => "Reported stationary".into(),
        Some((motion, heading)) => format!("Moving {} at {:.0} mph", crate::geo::compass(heading), motion.kt * 1.150_779),
    }
}

fn bearing_offset(motion: &StormMotion, heading: f32, point: [f64; 2]) -> Option<f64> {
    if motion.kt <= 1.0 { return None; }
    motion.points.iter().copied().filter(|origin| valid_point(*origin)).filter_map(|origin| {
        let (km, bearing) = crate::geo::great_circle(origin, point);
        let offset = (bearing - f64::from(heading) + 180.0).rem_euclid(360.0) - 180.0;
        (km > 0.1).then_some(offset.abs())
    }).min_by(f64::total_cmp)
}

fn nearby_tornado(alert: &AlertInfo, distance: f64, point: [f64; 2]) -> bool {
    tornado(alert) && distance <= NEARBY_KM
        && bulletin_motion(alert).and_then(|(motion, heading)| bearing_offset(motion, heading, point))
            .is_some_and(|offset| offset <= 45.0)
}

fn tornado(alert: &AlertInfo) -> bool {
    matches!(alert.event.as_str(), "Tornado Warning" | "Tornado Emergency")
}

pub(super) fn eligible(feature: &GeoFeature, now: DateTime<Utc>) -> Option<&AlertInfo> {
    let alert = feature.alert.as_ref()?;
    (feature.kind == FeatureKind::Warning && feature.rings.first().is_some_and(|ring| ring.len() >= 3)
        && alert.sent_at.is_none_or(|sent| sent <= now)
        && alert.expires.is_some_and(|expires| expires > now)).then_some(alert)
}

pub(super) fn sort_warning(a: &AlertInfo) -> (bool, u8, Option<DateTime<Utc>>) {
    (tornado(a), ui::alert_panel::severity_rank(&a.event), a.sent_at)
}

impl HookEchoApp {
    pub(super) fn start_lean_location(&mut self) {
        #[cfg(target_os = "android")]
        let rx = crate::platform::start_location();
        #[cfg(not(target_os = "android"))]
        let rx = crate::gps::spawn();
        self.lean_warnings.location_unavailable = rx.is_none();
        if rx.is_some() {
            self.gps_rx = rx;
            self.chase_mode = false;
        }
    }

    pub(super) fn lean_warning_place(&self) -> Option<[f64; 2]> {
        self.lean_warnings.place.as_ref().map(|place| place.point)
    }

    pub(super) fn lean_location_fix(&mut self, fix: crate::gps::Fix) {
        let (lon, lat) = fix.point;
        self.lean_warnings.device_fix = Some(([lon, lat], fix.expires));
        self.lean_warnings.location_unavailable = false;
    }

    fn clear_device_fix(&mut self) {
        if let Some(([lon, lat], _)) = self.lean_warnings.device_fix.take() {
            if self.chase_pos == Some((lon, lat)) {
                self.chase_pos = None;
            }
            self.lean_warnings.last_check = None;
        }
    }

    pub(super) fn lean_location_failed(&mut self) {
        self.clear_device_fix();
        if self.lean_warnings.locating.take().is_some() {
            self.lean_warnings.location_unavailable = true;
        }
    }

    pub(super) fn request_lean_fix(&mut self) {
        self.lean_warnings.location_unavailable = false;
        if self.gps_rx.is_none() {
            self.clear_device_fix();
            self.start_lean_location();
        } else {
            #[cfg(target_arch = "wasm32")]
            if self.lean_warnings.device_fix.is_none() && self.lean_warnings.refresh_fix.is_none() {
                self.lean_warnings.refresh_fix = crate::gps::refresh();
            }
        }
        self.lean_warnings.locating = self.gps_rx.as_ref().map(|_| Instant::now());
    }

    fn set_lean_location(&mut self, choice: Option<LocationChoice>) {
        self.lean_warnings.choice = choice;
        self.lean_warnings.watched = None;
        self.lean_warnings.last_scope = None;
        self.lean_warnings.last_check = None;
    }

    pub(super) fn open_lean_location(&mut self, marker: Option<String>) {
        if self.map_tools_active() {
            self.finish_map_tools();
        }
        if !self.lean_warnings.location_open {
            self.lean_warnings.saved_order.clear();
            self.marker_window.briefings.clear();
            self.marker_window.briefings_at = None;
        }
        self.lean_warnings.location_open = true;
        self.lean_warnings.focus_search = marker.is_none();
        self.lean_warnings.show_styles = false;
        self.lean_warnings.draft = marker
            .and_then(|id| self.settings.markers.iter().find(|m| m.id == id))
            .map(location::PlaceDraft::edit);
    }

    // Leave Search to the user. A spoken place name stays local until they submit.
    pub(super) fn prepare_place_search(&mut self, query: String) {
        self.open_lean_location(None);
        let state = &mut self.lean_warnings;
        state.query = query;
        state.search = None;
        state.results = None;
        state.locating = None;
        state.location_unavailable = false;
    }

    pub(super) fn new_lean_pin(&mut self, lon: f64, lat: f64) {
        self.open_lean_location(None);
        self.lean_warnings.focus_search = false;
        let point = [overlay::longitude_near(lon, 0.0), lat];
        self.lean_warnings.draft = Some(location::PlaceDraft::new("", point, location::Origin::Map));
    }

    pub(super) fn lean_warning_feed_changed(&mut self) {
        self.lean_warnings.badge = None;
        self.lean_warnings.point_status = None;
        self.marker_window.briefings_at = None;
        self.lean_warnings.last_check = None;
    }

    pub(in crate::app) fn watch_lean_warning(&mut self, id: &str) {
        if let Some(alert) = self.alert_features.iter().filter_map(|feature| feature.alert.as_ref())
            .find(|alert| alert.id == id)
        {
            self.lean_warnings.watched = Some(alert.event_key());
            self.lean_warnings.last_check = None;
        }
    }

    pub(super) fn update_lean_warnings(&mut self, ctx: &egui::Context) {
        if !self.lean_warnings.location_checked {
            self.lean_warnings.location_checked = true;
            if self.gps_rx.is_none() {
                #[cfg(target_arch = "wasm32")]
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.lean_warnings.permission = Some(rx);
                    let ctx = ctx.clone();
                    self.spawner.spawn(async move {
                        let _ = tx.send(hookEchoLeanLocationGranted().await.as_bool().unwrap_or(false));
                        ctx.request_repaint();
                    });
                }
                #[cfg(target_os = "android")]
                { self.gps_rx = crate::platform::watch_location_if_allowed(); }
                #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
                { self.gps_rx = crate::gps::spawn(); }
            }
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(granted) = self.lean_warnings.permission.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.lean_warnings.permission = None;
            if granted && self.gps_rx.is_none() {
                self.start_lean_location();
            }
        }

        if self.lean_warnings.device_fix.is_some_and(|(_, expires)| Instant::now() > expires) {
            self.clear_device_fix();
        }
        if self.lean_warnings.locating.is_some_and(|at| at.elapsed() >= crate::gps::FIX_WAIT) {
            self.lean_warnings.locating = None;
            self.lean_warnings.location_unavailable = true;
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(rx) = self.lean_warnings.refresh_fix.take() {
            if self.lean_warnings.locating.is_some() && self.lean_warnings.device_fix.is_none() {
                match rx.try_recv() {
                    Ok(fix) if Instant::now() <= fix.expires => {
                        self.chase_pos = Some(fix.point);
                        self.lean_location_fix(fix);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.lean_warnings.refresh_fix = Some(rx),
                    _ => self.lean_location_failed(),
                }
            }
        }
        if let Some(([lon, lat], _)) = self.lean_warnings.device_fix.filter(|_| !self.tour.open && self.lean_warnings.locating.is_some()) {
            self.lean_warnings.locating = None;
            self.lean_warnings.search = None;
            self.lean_warnings.query.clear();
            self.lean_warnings.results = None;
            self.set_lean_location(None);
            if !self.lean_local_live() {
                self.center_lean_location(lon, lat, 9.0);
            }
            self.lean_warnings.draft = Some(location::PlaceDraft::new("", [lon, lat], location::Origin::Device));
        }
        let in_local_live_view = self.lean_local_live();
        let state = &mut self.lean_warnings;
        if let Some(result) = state.search.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("Search interrupted. Try again.".into())),
        }) {
            state.search = None;
            state.results = Some(result.and_then(|mut choices| {
                choices.results.retain(|(_, _, lat, lon)| in_north_america(*lon, *lat));
                if choices.results.is_empty() { Err("No matches in the North America map area".into()) } else { Ok(choices) }
            }));
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if state.last_check.is_some_and(|time| time.elapsed() < Duration::from_secs(1)) {
            return;
        }
        state.last_check = Some(Instant::now());
        state.place = state.choice.as_ref().and_then(|choice| choice.place(&self.settings.markers))
            .or_else(|| state.device_fix.map(|(point, _)| point)
            .map(|point| Place { label: "Current location".into(), point }))
            .or_else(|| self.settings.markers.iter().find(|marker| marker.home && valid_point([marker.lon, marker.lat]))
                .map(|home| Place {
                    label: if home.name == "Home" || home.name.is_empty() { "Home".into() } else { format!("Home · {}", home.name) },
                    point: [home.lon, home.lat],
                }));

        let now = Utc::now();
        let features: Vec<_> = self.alert_features.iter()
            .filter_map(|feature| eligible(feature, now).map(|alert| (feature, alert))).collect();
        let mut covering = Vec::new();
        let mut nearest: Option<(&GeoFeature, &AlertInfo, f64)> = None;
        let mut nearby: Option<(&GeoFeature, &AlertInfo, f64)> = None;
        if let Some(place) = &state.place {
            for &(feature, alert) in &features {
                let [lon, lat] = place.point;
                if feature.contains(lon, lat) {
                    covering.push((feature, alert));
                    continue;
                }
                if !tornado(alert) && alert.event != "Severe Thunderstorm Warning" { continue; }
                let distance = feature.distance_km(lon, lat);
                if distance > NEARBY_KM { continue; }
                if nearest.is_none_or(|(_, _, best)| distance < best) {
                    nearest = Some((feature, alert, distance));
                }
                if nearby.is_none_or(|(_, _, best)| distance < best)
                    && nearby_tornado(alert, distance, place.point)
                {
                    nearby = Some((feature, alert, distance));
                }
            }
        }
        covering.sort_by_key(|&(_, alert)| std::cmp::Reverse(sort_warning(alert)));
        let mut seen = std::collections::HashSet::new();
        covering.retain(|(_, alert)| seen.insert(alert.event_key()));
        state.covering = covering.iter().map(|(_, alert)| alert.event_key()).collect();
        state.nearby = nearby.map(|(_, alert, _)| alert.event_key()).filter(|key| !seen.contains(key));

        let watched = state.watched.as_deref().and_then(|key|
            features.iter().copied().find(|(_, alert)| alert.event_key() == key));
        let focus = watched.or_else(|| covering.first().copied())
            .or_else(|| nearby.map(|(feature, alert, _)| (feature, alert)));
        let targets = state.place.clone().filter(|_| watched.is_none() && in_local_live_view).and_then(|place| {
            let frame = focus.or_else(|| nearest.map(|(feature, alert, _)| (feature, alert)));
            let key = frame.map(|(_, alert)| alert.event_key());
            let same = state.last_scope.as_ref().is_some_and(|(prior, prior_key)| prior.label == place.label
                && crate::geo::great_circle(prior.point, place.point).0 < 5.0
                && (prior_key == &key || key.is_none()));
            if same { return None; }
            // An explicit selection has already centered the camera. Remember this
            // warning scope so only a subsequent change can reframe the map.
            let just_selected = state.choice.is_some() && state.last_scope.is_none();
            state.last_scope = Some((place.clone(), key));
            if just_selected { return None; }
            Some((place, frame.map(|(feature, _)| feature.clone())))
        });
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        let complete = !self.alert_coverage.nws_backup && !health.last_update_failed()
            && health.last_success.is_some_and(|age| age <= health.freshness_window);
        // Monitor all saved places independently of the current map and its filters.
        let saved = features.iter().filter_map(|&(feature, alert)| {
            let bounds = feature.bbox()?;
            let marker = self.settings.markers.iter()
                .filter(|m| warning_tones::warning_in_bounds(feature, bounds, m))
                .max_by_key(|m| feature.contains(m.lon, m.lat))?;
            Some((alert, marker, feature.contains(marker.lon, marker.lat)))
        }).max_by_key(|(alert, _, inside)| (sort_warning(alert), *inside));
        let previous = self.lean_warnings.saved_match.take();
        self.lean_warnings.saved_match = saved.map(|(alert, marker, inside)| {
            let scope = if inside { format!("{} is inside", marker.name) }
                else {
                    let mi = marker.alert_radius_mi;
                    let radius = if self.metric() { format!("{:.0} km", mi * crate::geo::KM_PER_MILE) }
                        else { format!("{mi:.0} mi") };
                    format!("Within {radius} of {} · Pin outside", marker.name)
                };
            (alert.event_key(), format!("{} · {scope}", alert.event))
        });
        let interrupt = self.tour.open && (!self.settings.setup_done || previous != self.lean_warnings.saved_match)
            && self.views[self.active].timeline.following && self.lean_warnings.saved_match.is_some();
        let mut pulse = Vec::new();
        if complete {
            let state = &mut self.lean_warnings;
            let previous = state.seen_feed.replace(now);
            for (_, alert) in covering {
                if !tornado(alert) || !state.heard.insert(alert.event_key()) { continue; }
                if previous.is_some_and(|last| alert.sent_at.is_some_and(|sent|
                    sent <= now && sent >= last - chrono::TimeDelta::minutes(1))) {
                    pulse.push(alert.event_key());
                }
            }
        } else {
            // Reconnection establishes a fresh baseline where outage timing is unknown.
            self.lean_warnings.seen_feed = None;
        }
        if interrupt {
            self.tour.dismiss();
            self.lean_warnings.selected = self.lean_warnings.saved_match.as_ref().map(|m| m.0.clone());
        }
        if !self.settings.reduce_motion && !ui::motion::reduced() {
            for key in pulse {
                self.warning_pulse.pulse_event(key, Instant::now());
            }
        }
        if let Some((place, feature)) = targets {
            if let Some(feature) = feature {
                self.fit_lean_warning(&feature, Some(place.point), ctx);
            } else {
                self.fit_lean_points(place.point, std::iter::empty(), ctx);
            }
            self.fetch_alerts(ctx);
        }
    }

    pub(in crate::app) fn fit_lean_warning(
        &mut self, feature: &GeoFeature, place: Option<[f64; 2]>, ctx: &egui::Context,
    ) {
        let Some(origin) = place.or_else(|| warning_centroid(feature)) else { return; };
        let alert = feature.alert.as_ref();
        let event = alert.map(AlertInfo::event_key);
        let parts = self.alert_features.iter().filter(|part|
            event.as_ref().is_some_and(|key| part.alert.as_ref().is_some_and(|info| info.event_key() == *key)));
        let points: Vec<_> = std::iter::once(feature).chain(parts)
            .flat_map(|part| part.rings.first().into_iter().flatten().copied())
            .chain(alert.and_then(bulletin_motion).into_iter()
                .flat_map(|(motion, _)| motion.points.iter().copied())).collect();
        self.fit_lean_points(origin, points.into_iter(), ctx);
    }

    fn fit_lean_points(&mut self, origin: [f64; 2], points: impl Iterator<Item = [f64; 2]>, ctx: &egui::Context) {
        let (x, y) = lonlat_to_world(origin[0], origin[1]);
        let (mut xmin, mut ymin, mut xmax, mut ymax) = (x, y, x, y);
        for [lon, lat] in points.filter(|point| valid_point(*point)) {
            let (x, y) = lonlat_to_world(overlay::longitude_near(lon, origin[0]), lat);
            xmin = xmin.min(x);
            ymin = ymin.min(y);
            xmax = xmax.max(x);
            ymax = ymax.max(y);
        }
        let viewport = ctx.content_rect();
        let pixels = (viewport.width() - 92.0).max(120.0) as f64;
        let height = (viewport.height() - 220.0).max(100.0) as f64;
        let world_per_pixel = ((xmax - xmin) / pixels).max((ymax - ymin) / height);
        let zoom = (1.0 / (256.0 * world_per_pixel)).log2().clamp(2.0, 9.0);
        let center = ((xmin + xmax) * 0.5, (ymin + ymax) * 0.5);
        let view = &mut self.views[self.active];
        let (lon, lat) = world_to_lonlat(center.0, center.1);
        let lon = overlay::longitude_near(lon, 0.0);
        let site = crate::geo::nearest_nexrad_site_id(lon, lat);
        let live_site_covers_frame = view.site.as_deref().and_then(wxdata::sites::site_by_id)
            .is_some_and(|current| crate::geo::great_circle(
                [f64::from(current.longitude), f64::from(current.latitude)], [lon, lat],
            ).0 <= 230.0);
        if site.is_some() && !live_site_covers_frame {
            view.site = site;
        }
        view.camera = Camera::at_lonlat(lon, lat, zoom);
        view.camera_motion.cancel();
        view.camera_placed = true;
        ctx.request_repaint();
    }

    pub(in crate::app) fn lean_warning_shortcut(&mut self, ui: &mut egui::Ui) -> bool {
        use egui_phosphor::regular as ph;
        if let Some(alert) = self.lean_primary_warning() {
            let button = egui::Button::new((egui::RichText::new(ph::WARNING).size(19.).color(crate::ui::forecast_style::GOLD),
                egui::RichText::new(format!("{}  ·  Details", alert.event)).size(14.)))
                .wrap().corner_radius(10)
                .min_size(egui::vec2(ui.available_width(), 44.0));
            if ui.add(button).named("Warning details").clicked() {
                self.lean_warnings.selected = Some(alert.event_key());
                return true;
            }
        }
        false
    }

    fn lean_local_live(&self) -> bool {
        !self.lean_national_active() && !self.analyst_open && self.views[self.active].timeline.following
    }

    pub(super) fn selected_saved_place(&self) -> Option<&str> {
        match &self.lean_warnings.choice {
            Some(LocationChoice::Saved(id)) => Some(id),
            _ => None,
        }
    }

    pub(super) fn show_saved_place(&mut self, id: String, ctx: &egui::Context) {
        self.show_lean_location(LocationChoice::Saved(id), ctx);
    }

    fn show_lean_location(&mut self, choice: LocationChoice, ctx: &egui::Context) {
        let street = matches!(choice, LocationChoice::Search(_))
            && wxdata::geocode::is_street_address(&self.lean_warnings.query);
        self.show_lean_location_at(choice, ctx, street);
    }

    fn show_lean_location_at(&mut self, choice: LocationChoice, ctx: &egui::Context, street: bool) {
        let Some(place) = choice.place(&self.settings.markers).filter(|place| valid_point(place.point)) else { return; };
        let [lon, lat] = place.point;
        if self.phone_active || self.settings.layout.experience() {
            self.analysis_pin = None;
            self.analysis_pick = false;
        }
        self.center_lean_location(lon, lat, if street { 12.0 } else { 9.0 });
        self.set_lean_location(Some(choice));
        self.lean_warnings.place = Some(place);
        self.lean_warnings.query.clear();
        self.lean_warnings.results = None;
        self.lean_warnings.search = None;
        self.lean_warnings.locating = None;
        self.fetch_alerts(ctx);
        ctx.request_repaint();
    }

    pub(super) fn center_lean_location(&mut self, lon: f64, lat: f64, zoom: f64) {
        // A replay is tied to its original station and time. Change station only
        // on local live radar, without resetting playback or a tilted camera.
        if self.lean_local_live() {
            if let Some(site) = crate::geo::nearest_nexrad_site_id(lon, lat) {
                self.views[self.active].site = Some(site);
            }
        }
        let center = lonlat_to_world(lon, lat);
        for (index, view) in self.views.iter_mut().enumerate() {
            if index == self.active || self.link_cameras {
                view.camera.center = center;
                view.camera.zoom = zoom;
                view.camera_motion.cancel();
                view.camera_placed = true;
            }
        }
    }

    fn lean_warning_by_event(&self, key: &str) -> Option<&AlertInfo> {
        let now = Utc::now();
        self.alert_features.iter().filter_map(|feature| eligible(feature, now))
            .filter(|alert| alert.event_key() == key).max_by_key(|alert| alert.sent_at)
    }

    pub(super) fn phone_place(&self) -> Option<&str> {
        self.lean_warnings.place.as_ref().map(|p| p.label.as_str())
    }

    /// Only describe a place as covered when its point is actually inside the polygon.
    pub(super) fn phone_warning(&self) -> Option<(String, &str, &str)> {
        if !self.lean_local_live() || !self.filters.show_alerts { return None; }
        let alert = self.lean_primary_warning()?;
        let key = alert.event_key();
        let state = &self.lean_warnings;
        let scope = if state.covering.contains(&key) {
            "Place inside warning"
        } else if let Some((_, label)) = state.saved_match.as_ref().filter(|(id, _)| *id == key) {
            label.as_str()
        } else if state.nearby.as_ref() == Some(&key) {
            "Nearby warning"
        } else {
            "Selected warning"
        };
        Some((key, &alert.event, scope))
    }

    fn lean_primary_warning(&self) -> Option<&AlertInfo> {
        let state = &self.lean_warnings;
        state.covering.iter().map(String::as_str)
            .chain(state.saved_match.as_ref().map(|(key, _)| key.as_str()))
            .chain(state.watched.as_deref()).chain(state.nearby.as_deref())
            .find_map(|key| self.lean_warning_by_event(key))
    }

    // Keep time-sensitive warnings on the map even when Places is closed.
    pub(in crate::app) fn lean_warning_status(&mut self, ui: &mut egui::Ui) {
        let state = &self.lean_warnings;
        if !self.views[self.active].timeline.following
            && (!state.covering.is_empty() || state.saved_match.is_some() || state.nearby.is_some()) {
            ui.small("Current warnings · Independent of replay");
        }
        let covering = state.covering.first().and_then(|key| self.lean_warning_by_event(key));
        let nearby = state.nearby.as_ref().and_then(|key| self.lean_warning_by_event(key));
        let place = state.place.as_ref();
        let mut clicked = None;
        let nearby_label = |alert: &AlertInfo| state.saved_match.as_ref()
            .filter(|(key, _)| *key == alert.event_key())
            .map_or("Nearby tornado warning · Pin outside polygon", |(_, label)| label.as_str());
        if let Some(alert) = covering.or(nearby) {
            let inside = covering.is_some();
            let urgent = inside && tornado(alert);
            let label = if urgent {
                format!("Tornado Warning · {} is inside", place.map_or("Pin", |p| p.label.as_str()))
            } else if !inside {
                nearby_label(alert).to_owned()
            } else {
                format!("{} · {} is inside", alert.event, place.map_or("Pin", |p| p.label.as_str()))
            };
            let button = if urgent {
                egui::Button::new(egui::RichText::new(&label).strong().color(egui::Color32::WHITE))
                    .fill(egui::Color32::from_rgb(143, 27, 46))
            } else { egui::Button::new(&label) }.wrap().min_size(egui::vec2(0.0, 44.0));
            if ui.add(button).named(&label).clicked() { clicked = Some(alert.event_key()); }
            if let Some(place) = place {
                let summary = match bulletin_motion(alert) {
                    Some((motion, heading)) if motion.kt > 0.0 => match bearing_offset(motion, heading, place.point) {
                        Some(offset) if offset <= 45.0 => "Reported motion toward this location".to_owned(),
                        Some(offset) if offset >= 135.0 => "Reported motion away from this location".to_owned(),
                        _ => format!("Reported motion {}", crate::geo::compass(heading)),
                    },
                    _ => motion_summary(alert),
                };
                ui.small(format!("{} · {summary}", place.label));
            }
        }
        if let Some(alert) = nearby.filter(|_| covering.is_some_and(|warning| !tornado(warning))) {
            let label = nearby_label(alert);
            if ui.add(egui::Button::new(label).wrap()).named(label).clicked() {
                clicked = Some(alert.event_key());
            }
        }
        if let Some((key, label)) = &state.saved_match {
            if self.lean_warning_by_event(key).is_some()
                && covering.is_none_or(|a| a.event_key() != *key)
                && nearby.is_none_or(|a| a.event_key() != *key)
                && ui.add(egui::Button::new(label.as_str()).wrap().min_size(egui::vec2(0.,44.))).named(label).clicked() {
                clicked = Some(key.clone());
            }
        }
        if let Some(key) = clicked {
            self.lean_warnings.selected = Some(key);
        }
    }

    pub(in crate::app) fn lean_warning_details(&mut self, ctx: &egui::Context) {
        self.lean_location_dialog(ctx);
        let Some(key) = self.lean_warnings.selected.take() else { return };
        // Open the live bulletin even when the radar timeline is paused. Keep
        // other warnings at this pin available in the same panel.
        let covering = &self.lean_warnings.covering;
        let include_others = covering.contains(&key);
        let cards: Vec<_> = std::iter::once(&key)
            .chain(covering.iter().filter(|other| include_others && **other != key))
            .filter_map(|event| self.lean_warning_by_event(event))
            .filter_map(|alert| ui::warning_window::WarnCard::for_id(&self.alert_features, &alert.id, true))
            .collect();
        if let Some(first) = cards.first() {
            self.acknowledge_local_warning(&first.info.event_key());
            self.warning_context.clear_point();
            self.open_bulletin_panel(ui::warning_window::WarningPopup::new(cards, true));
        }
    }

    pub(super) fn paint_lean_location(&self, painter: &egui::Painter, camera: &Camera, rect: egui::Rect) {
        let viewport = (rect.width(), rect.height());
        let (center_lon, _) = world_to_lonlat(camera.center.0, camera.center.1);
        let to_screen = |point: [f64; 2]| {
            let world = lonlat_to_world(overlay::longitude_near(point[0], center_lon), point[1]);
            camera.world_visible(world).then(|| {
                let (x, y) = camera.world_to_screen(world, viewport);
                rect.min + egui::vec2(x, y)
            }).filter(|screen| rect.contains(*screen))
        };
        // Saved locations already draw their own icon and name at these coordinates.
        if let Some(place) = self.lean_warnings.place.as_ref().filter(|place|
            self.chase_pos != Some((place.point[0], place.point[1]))
            && !self.settings.markers.iter().any(|marker| place.point == [marker.lon, marker.lat])) {
            if let Some(position) = to_screen(place.point) {
                painter.circle_filled(position, 8.0, egui::Color32::from_rgb(14, 22, 36));
                painter.circle_filled(position, 5.0, egui::Color32::from_rgb(81, 207, 255));
                painter.circle_stroke(position, 5.0, egui::Stroke::new(1.0, egui::Color32::WHITE));
                let label = place.label.chars().take(27).collect::<String>();
                let text = painter.layout_no_wrap(label, egui::FontId::proportional(11.0), egui::Color32::WHITE);
                let label_x = (position.x + 10.0).min(rect.right() - text.size().x - 6.0).max(rect.left() + 5.0);
                let anchor = egui::pos2(label_x, position.y - text.size().y - 2.0);
                painter.rect_filled(egui::Rect::from_min_size(anchor, text.size()).expand(3.0), 3.0,
                    egui::Color32::from_rgb(14, 22, 36));
                painter.galley(anchor, text, egui::Color32::WHITE);
            }
        }
    }
}

impl HookEchoApp {
    pub(super) fn cancel_setup_fix(&mut self) { self.lean_warnings.locating = None; }

    pub(super) fn setup_fix(&self) -> Option<[f64; 2]> {
        self.lean_warnings.device_fix.map(|(p, _)| p)
    }

    pub(super) fn setup_locating(&self) -> bool {
        self.lean_warnings.locating.is_some()
    }

    pub(super) fn setup_place(&mut self, label: String, point: [f64; 2]) {
        self.set_lean_location(Some(LocationChoice::Search(Place { label, point })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning() -> AlertInfo {
        serde_json::from_value(serde_json::json!({
            "id": "test", "event": "Tornado Warning",
            "headline": "", "area": "", "description": "", "instruction": "",
        })).unwrap()
    }

    #[test]
    fn saved_warning_place_tracks_edits_and_does_not_retarget_after_deletion() {
        let marker: crate::settings::Marker = serde_json::from_value(serde_json::json!({
            "id": "work", "name": "Office", "lon": -97.44, "lat": 35.22,
        })).unwrap();
        let choice = LocationChoice::Saved(marker.id.clone());
        let mut places = vec![marker.clone(), crate::settings::Marker { id: "other".into(), ..marker }];
        places[0].name = "Clinic".into();
        places[0].lon = -97.6;
        let place = choice.place(&places).unwrap();
        assert_eq!((place.label.as_str(), place.point), ("Clinic", [-97.6, 35.22]));
        places.remove(0);
        assert!(choice.place(&places).is_none());
    }

    #[test]
    fn missing_motion_has_no_proximity_projection() {
        let alert = warning();
        assert_eq!(motion_summary(&alert), "Storm motion not reported");
        assert!(bulletin_motion(&alert).is_none());
        assert!(!nearby_tornado(&alert, 2.0, [-97.5, 35.0]));
    }

    #[test]
    fn quiet_banner_requires_both_the_polygon_edge_and_motion_toward_the_place() {
        let mut alert = warning();
        alert.motion = wxdata::alerts::parse_motion("270DEG...30KT...3500,9800");
        let point = [-97.5, 35.0];
        assert!(nearby_tornado(&alert, NEARBY_KM, point));
        assert!(!nearby_tornado(&alert, NEARBY_KM + 0.01, point));
        assert!(!nearby_tornado(&alert, 1.0, [-98.5, 35.0]));
        assert!(bearing_offset(alert.motion.as_ref().unwrap(), 90.0, [-98.5, 35.0]).unwrap() >= 135.0);
        assert_eq!(bulletin_motion(&alert).unwrap().1, 90.0);
        assert_eq!(motion_summary(&alert), "Moving E at 35 mph");
    }
}
