use super::*;
use crate::render::mercator::{in_north_america, lonlat_to_world, world_to_lonlat};
use crate::ui::a11y::Named;
use wxdata::overlay::{AlertInfo, FeatureKind, StormMotion};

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

type SearchResults = Result<Vec<(String, String, f64, f64)>, String>;

#[derive(Default)]
pub(super) struct LeanWarnings {
    place: Option<Place>,
    choice: Option<LocationChoice>,
    query: String,
    search: Option<Receiver<SearchResults>>,
    results: Option<SearchResults>,
    #[cfg(target_arch = "wasm32")]
    permission: Option<Receiver<bool>>,
    location_checked: bool,
    location_unavailable: bool,
    location_open: bool,
    edit_location: Option<String>,
    last_check: Option<Instant>,
    last_scope: Option<(Place, Option<String>)>,
    /// A polygon the user explicitly selected in National Overview.
    watched: Option<String>,
    selected: Option<String>,
    details: bool,
    covering: Vec<String>,
    nearby: Option<String>,
    motion: Option<([f64; 2], f32)>,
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

fn bulletin_arrow(alert: &AlertInfo) -> Option<([f64; 2], f32)> {
    let (motion, heading) = bulletin_motion(alert)?;
    if motion.kt <= 0.0 { return None; }
    motion.points.iter().copied().find(|point| valid_point(*point)).map(|origin| (origin, heading))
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

fn eligible(feature: &GeoFeature, now: DateTime<Utc>) -> Option<&AlertInfo> {
    let alert = feature.alert.as_ref()?;
    (feature.kind == FeatureKind::Warning && feature.rings.first().is_some_and(|ring| ring.len() >= 3)
        && alert.expires.is_none_or(|expires| expires > now)).then_some(alert)
}

fn sort_warning(a: &AlertInfo) -> (bool, u8, Option<DateTime<Utc>>) {
    (tornado(a), ui::alert_panel::severity_rank(&a.event), a.sent_at)
}

impl HookEchoApp {
    fn start_lean_location(&mut self) {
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

    fn set_lean_location(&mut self, choice: Option<LocationChoice>) {
        self.lean_warnings.choice = choice;
        self.lean_warnings.watched = None;
        self.lean_warnings.last_scope = None;
        self.lean_warnings.last_check = None;
    }

    pub(super) fn open_lean_location(&mut self, marker: Option<String>) {
        self.lean_warnings.location_open = true;
        self.lean_warnings.edit_location = marker;
    }

    pub(super) fn lean_warning_feed_changed(&mut self) {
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

        let in_local_live_view = !self.lean_national_active() && !self.analyst_open
            && self.views[self.active].timeline.following;
        let state = &mut self.lean_warnings;
        if let Some(result) = state.search.as_ref().and_then(|rx| rx.try_recv().ok()) {
            state.search = None;
            state.results = Some(result.and_then(|mut results| {
                results.retain(|(_, _, lat, lon)| in_north_america(*lon, *lat));
                if results.is_empty() { Err("No matches in the North America map area".into()) } else { Ok(results) }
            }));
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if state.last_check.is_some_and(|time| time.elapsed() < Duration::from_secs(1)) {
            return;
        }
        state.last_check = Some(Instant::now());
        state.place = state.choice.as_ref().and_then(|choice| choice.place(&self.settings.markers))
            .or_else(|| self.chase_pos.map(|(lon, lat)| [lon, lat])
            .filter(|point| valid_point(*point))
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
        state.nearby = nearby.map(|(_, alert, _)| alert.event_key());

        let watched = state.watched.as_deref().and_then(|key|
            features.iter().copied().find(|(_, alert)| alert.event_key() == key));
        let focus = watched.or_else(|| covering.first().copied())
            .or_else(|| nearby.map(|(feature, alert, _)| (feature, alert)));
        state.motion = focus.and_then(|(_, alert)| bulletin_arrow(alert));
        let targets = state.place.clone().filter(|_| watched.is_none() && in_local_live_view).and_then(|place| {
            let frame = focus.or_else(|| nearest.map(|(feature, alert, _)| (feature, alert)));
            let key = frame.map(|(_, alert)| alert.event_key());
            let same = state.last_scope.as_ref().is_some_and(|(prior, prior_key)| prior.label == place.label
                && crate::geo::great_circle(prior.point, place.point).0 < 5.0
                && (prior_key == &key || key.is_none()));
            if same { return None; }
            state.last_scope = Some((place.clone(), key));
            Some((place, frame.map(|(feature, _)| feature.clone())))
        });
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        let complete = health.error.is_none() && health.last_success.is_some_and(|age| age <= health.freshness_window);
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
        if !pulse.is_empty() {
            self.play_alert_urgent(&crate::settings::AlertSound::Chime);
            if !self.settings.reduce_motion && !ui::motion::reduced() {
                for key in pulse {
                    self.warning_pulse.pulse_event(key, Instant::now());
                }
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

    pub(in crate::app) fn lean_map_actions(&mut self, ui: &mut egui::Ui, national: bool) -> bool {
        use egui_phosphor::regular as ph;
        let spacing = ui.spacing().item_spacing;
        let width = ((ui.available_width() - spacing.x) / 2.0).max(1.0);
        let action = |ui: &mut egui::Ui, enabled, icon, name| {
            ui.add_enabled(enabled, egui::Button::new((icon, name))
                .wrap().min_size(egui::vec2(width, 44.0))).named(name).clicked()
        };
        egui::Grid::new("lightweight_map_actions").num_columns(2).spacing(spacing)
            .min_col_width(width).max_col_width(width).show(ui, |ui| {
                let site = action(ui, !national, ph::BROADCAST, "Radar sites");
                let location = action(ui, true, ph::MAP_PIN, "Find a location");
                ui.end_row();
                let details = action(ui, self.lean_primary_warning().is_some(), ph::WARNING, "Warning details");
                if site { self.site_dialog = Some(Default::default()); }
                if location { self.open_lean_location(None); }
                if details {
                    self.lean_warnings.selected = self.lean_primary_warning().map(AlertInfo::event_key);
                    self.lean_warnings.details = true;
                }
                site || location || details
            }).inner
    }

    fn lean_location_dialog(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "android")]
        {
            if crate::platform::take_back_pressed() && self.lean_warnings.edit_location.take().is_none() {
                self.lean_warnings.location_open = false;
            }
            crate::platform::set_back_consumed(self.lean_warnings.location_open);
        }
        if !self.lean_warnings.location_open { return; }
        let edit = self.lean_warnings.edit_location.as_deref()
            .and_then(|id| crate::settings::marker_index(&self.settings.markers, id));
        let modal = egui::Modal::new(egui::Id::new("lightweight_location")).show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 42.0).clamp(150.0, 320.0);
            ui.set_width(width);
            ui.spacing_mut().interact_size.y = 36.0;
            ui.heading(if edit.is_some() { "Edit saved place" } else { "Check a location" });
            let close = egui::ScrollArea::vertical().id_salt(edit.is_some())
                .max_height((ctx.content_rect().height() - 120.0).max(48.0))
                .show(ui, |ui| match edit {
                    Some(i) => self.lean_edit_location(ui, i, ctx),
                    None => self.lean_find_location(ui, ctx),
                }).inner;
            ui.button("Done").named("Done").clicked() || close
        });
        self.lean_warnings.location_open = !(modal.inner || modal.should_close());
        self.mobile_occlusion.push(modal.response.rect);
    }

    fn lean_find_location(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        if let Some(place) = &self.lean_warnings.place { ui.strong(&place.label); }
        let mut close = false;
        let mut locate = false;
        let mut clear = false;
        let mut save = None;
        ui.horizontal_wrapped(|ui| {
            locate = ui.button("Use my location").named("Use my location").clicked();
            if let Some(LocationChoice::Search(place)) = &self.lean_warnings.choice {
                clear = ui.button("Clear location").named("Clear location").clicked();
                if ui.button("Save place").named("Save place").clicked() {
                    save = Some(place.clone());
                }
            }
        });
        if self.lean_warnings.location_unavailable {
            ui.weak("Device location unavailable");
        } else if self.gps_rx.is_some() && self.chase_pos.is_none() {
            ui.weak("Waiting for device location");
        }
        ui.separator();
        let label = ui.label("U.S. street address, town, or ZIP code");
        let searching = self.lean_warnings.search.is_some();
        let response = ui.add_enabled(!searching, egui::TextEdit::singleline(&mut self.lean_warnings.query)
            .desired_width(ui.available_width())).labelled_by(label.id);
        ui::a11y::record_target(&response, "U.S. street address, town, or ZIP code");
        if response.changed() { self.lean_warnings.results = None; }
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let has_query = !self.lean_warnings.query.trim().is_empty();
        let submit = ui.add_enabled(!searching && has_query, egui::Button::new("Find place"))
            .named("Find place").clicked();
        if searching { ui.weak("Searching…"); }
        let mut selected = None;
        match &self.lean_warnings.results {
            Some(Ok(results)) => {
                for (label, address, lat, lon) in results {
                    ui.horizontal(|ui| {
                        let place = || Place { label: label.clone(), point: [*lon, *lat] };
                        if ui.button("Save").named(&format!("Save {address}")).clicked() {
                            save = Some(place());
                        }
                        if ui.add(egui::Button::new(address).wrap()).named(address).clicked() {
                            selected = Some(place());
                        }
                    });
                }
            }
            Some(Err(error)) => { ui.weak(error); }
            None => {}
        }
        if let Some(place) = selected {
            self.show_lean_location(LocationChoice::Search(place), ctx);
            close = true;
        }
        if let Some(place) = save.filter(|place| valid_point(place.point)) {
            self.save_lean_location(place, ctx);
        }

        ui.separator();
        let metric = self.metric();
        if let Some(home) = self.settings.markers.iter_mut().find(|marker| marker.home) {
            if ui::marker_window::watch_radius(ui, "Home radius", &mut home.alert_radius_mi, metric) {
                self.request_settings_save();
                ctx.request_repaint();
            }
        } else {
            ui.weak("Save a place and set it as Home to show its watch radius.");
        }
        if !self.settings.markers.is_empty() {
            ui.strong("Saved places");
        }
        let mut view = None;
        for marker in &self.settings.markers {
            ui.push_id(&marker.id, |ui| ui.horizontal(|ui| {
                if ui.button("Edit").named(&format!("Edit {}", marker.name)).clicked() {
                    self.lean_warnings.edit_location = Some(marker.id.clone());
                }
                let label = if marker.home { format!("{} · Home", marker.name) } else { marker.name.clone() };
                if ui.add_enabled(in_north_america(marker.lon, marker.lat), egui::Button::new(label).wrap())
                    .named(&format!("View radar at {}", marker.name)).clicked()
                {
                    view = Some(marker.id.clone());
                }
            }));
        }
        if let Some(id) = view {
            self.show_lean_location(LocationChoice::Saved(id), ctx);
            close = true;
        }
        if matches!(self.undo_history.back(), Some((UndoEntry::Marker { .. }, _)))
            && ui.button("Undo remove").named("Undo remove").clicked()
        {
            self.undo_workspace_action(ctx);
            self.request_settings_save();
            self.lean_warnings.last_check = None;
        }
        if clear {
            self.set_lean_location(None);
            let state = &mut self.lean_warnings;
            state.place = None;
            state.query.clear();
            state.results = None;
            state.search = None;
            state.covering.clear();
            state.nearby = None;
            state.selected = None;
            state.details = false;
            state.motion = None;
            ctx.request_repaint();
            return true;
        }
        if locate {
            self.set_lean_location(None);
            if self.gps_rx.is_none() || self.chase_pos.is_none() {
                self.start_lean_location();
            }
        }
        if !searching && has_query && (submit || enter) {
            self.lean_warnings.results = None;
            let query = self.lean_warnings.query.trim().to_owned();
            let http = self.http.clone();
            let ctx = ctx.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            self.lean_warnings.search = Some(rx);
            self.spawner.spawn(async move {
                let _ = tx.send(wxdata::geocode::search_results(&http, &query).await);
                ctx.request_repaint();
            });
        }
        close
    }

    fn lean_edit_location(&mut self, ui: &mut egui::Ui, i: usize, ctx: &egui::Context) -> bool {
        let marker = &self.settings.markers[i];
        let on_map = in_north_america(marker.lon, marker.lat);
        let mut view = false;
        let mut forecast = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Back to locations").named("Back to locations").clicked() {
                self.lean_warnings.edit_location = None;
            }
            view = ui.add_enabled(on_map, egui::Button::new("View radar here")).named("View radar here").clicked();
            forecast = ui.button("Forecast details").named("Forecast details").clicked();
        });
        if !on_map { ui.weak("This place is outside the North America map area."); }
        let metric = self.metric();
        let marker = &mut self.settings.markers[i];
        let mut remove = None;
        if ui::marker_window::marker_editor(ui, marker, i, &self.marker_icon_tex, metric, &mut remove) {
            ui::marker_window::set_home(&mut self.settings.markers, i);
            self.lean_warnings.last_check = None;
            self.request_settings_save();
        }
        if let Some(index) = remove {
            let marker = self.settings.markers.remove(index);
            if matches!(&self.lean_warnings.choice, Some(LocationChoice::Saved(id)) if *id == marker.id) {
                self.set_lean_location(None);
            }
            self.lean_warnings.edit_location = None;
            self.lean_warnings.last_check = None;
            self.push_undo(UndoEntry::Marker { marker, index });
            self.record_interaction("delete_marker");
            self.request_settings_save();
            return false;
        }
        if view {
            let id = self.settings.markers[i].id.clone();
            self.show_lean_location(LocationChoice::Saved(id), ctx);
        }
        if forecast {
            let marker = &self.settings.markers[i];
            self.fetch_point_forecast(ctx, marker.lon, marker.lat);
        }
        view || forecast
    }

    fn save_lean_location(&mut self, place: Place, ctx: &egui::Context) {
        let id = crate::settings::new_marker_id();
        let [lon, lat] = place.point;
        self.settings.markers.push(crate::settings::Marker {
            id: id.clone(), name: place.label, lat, lon, icon: None,
            alert_radius_mi: crate::settings::default_alert_radius_mi(),
            video_url: String::new(), home: false,
        });
        self.request_settings_save();
        self.set_lean_location(Some(LocationChoice::Saved(id.clone())));
        self.open_lean_location(Some(id));
        self.lean_warnings.results = None;
        ctx.request_repaint();
    }

    fn show_lean_location(&mut self, choice: LocationChoice, ctx: &egui::Context) {
        let Some(place) = choice.place(&self.settings.markers).filter(|place| valid_point(place.point)) else { return; };
        let [lon, lat] = place.point;
        if matches!(choice, LocationChoice::Saved(_)) {
            if self.lean_national_active() || self.analyst_open { self.open_lean_radar(ctx); }
            let site = crate::geo::nearest_nexrad_site_id(lon, lat).unwrap_or_default();
            self.goto_view(&site, lon, lat, 9.0, None);
            self.views[self.active].camera_motion.cancel();
        } else {
            let center = lonlat_to_world(lon, lat);
            for (index, view) in self.views.iter_mut().enumerate() {
                if index == self.active || self.link_cameras {
                    view.camera.center = center;
                    view.camera.zoom = view.camera.zoom.max(9.0);
                    view.camera_motion.cancel();
                    view.camera_placed = true;
                }
            }
        }
        self.set_lean_location(Some(choice));
        ctx.request_repaint();
    }

    fn lean_warning_by_event(&self, key: &str) -> Option<&AlertInfo> {
        let now = Utc::now();
        self.alert_features.iter().filter_map(|feature| eligible(feature, now))
            .filter(|alert| alert.event_key() == key).max_by_key(|alert| alert.sent_at)
    }

    fn lean_primary_warning(&self) -> Option<&AlertInfo> {
        let state = &self.lean_warnings;
        state.covering.iter().map(String::as_str)
            .chain(state.watched.as_deref()).chain(state.nearby.as_deref())
            .find_map(|key| self.lean_warning_by_event(key))
    }

    pub(in crate::app) fn lean_warning_status(&mut self, ui: &mut egui::Ui) {
        let state = &self.lean_warnings;
        let covering = state.covering.first().and_then(|key| self.lean_warning_by_event(key));
        let nearby = state.nearby.as_ref().and_then(|key| self.lean_warning_by_event(key));
        let place = state.place.as_ref();
        let mut clicked = None;
        if let Some(alert) = covering.or(nearby) {
            let inside = covering.is_some();
            let urgent = inside && tornado(alert);
            let label = if urgent {
                "Tornado Warning for your location".to_owned()
            } else if !inside {
                "Tornado warning nearby · Your location is outside it".to_owned()
            } else {
                format!("Inside {}", alert.event)
            };
            let button = if urgent {
                egui::Button::new(egui::RichText::new(&label).strong().color(egui::Color32::WHITE))
                    .fill(egui::Color32::from_rgb(143, 27, 46))
            } else { egui::Button::new(&label) }.wrap();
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
        } else if let Some(place) = place {
            let health = self.request_health(RequestLane::Feed("Weather alerts"));
            let [lon, lat] = place.point;
            let status = if health.error.is_some() || health.last_success.is_some_and(|age| age > health.freshness_window) {
                "Current warning coverage unavailable"
            } else if health.last_success.is_none() {
                "Checking warnings"
            } else if self.alert_coverage.covers((lon, lat, lon, lat)) {
                "Outside active warning polygons"
            } else {
                "Warning coverage incomplete here"
            };
            ui.small(format!("{} · {status}", place.label));
        } else {
            ui.small("Choose a location to check warnings");
        }
        if let Some(alert) = nearby.filter(|_| covering.is_some_and(|warning| !tornado(warning))) {
            let label = "Tornado warning nearby · Your location is outside it";
            if ui.add(egui::Button::new(label).wrap()).named(label).clicked() {
                clicked = Some(alert.event_key());
            }
        }
        if let Some(key) = clicked {
            self.lean_warnings.selected = Some(key);
            self.lean_warnings.details = true;
        }
    }

    pub(in crate::app) fn lean_warning_details(&mut self, ctx: &egui::Context) {
        self.lean_location_dialog(ctx);
        if !self.lean_warnings.details { return; }
        let state = &self.lean_warnings;
        let alert = state.selected.as_ref().and_then(|key| self.lean_warning_by_event(key))
            .or_else(|| self.lean_primary_warning());
        let mut open = true;
        let mut next = None;
        let mut bulletin = None;
        let width = (ctx.content_rect().width() - 20.0).clamp(240.0, 400.0);
        let sheet = egui::Window::new("Warning details").id(egui::Id::new("lean-warning-details"))
            .open(&mut open).default_width(width).max_width(width).resizable(false).collapsible(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
                ui.set_max_width(width);
                let Some(alert) = alert else { ui.label("This warning is no longer active."); return; };
                ui.heading(&alert.event);
                let key = alert.event_key();
                if let Some(place) = &state.place {
                    let inside = state.covering.contains(&key);
                    let status = if inside { "Inside this warning" } else { "Outside this warning" };
                    ui.label(format!("{status} · {}", place.label));
                }
                ui.strong(motion_summary(alert));
                if let Some(expires) = alert.expires {
                    let site = state.place.as_ref().and_then(|place| crate::geo::nearest_nexrad_site_id(place.point[0], place.point[1]));
                    let local = site.as_deref().or(self.views[self.active].site.as_deref()).and_then(wxdata::tz::site_tz);
                    ui.label(format!("Expires {}", crate::timefmt::fmt_date_clock(expires, local)));
                } else {
                    ui.label("Expiration unavailable");
                }
                for other in state.covering.iter().filter(|other| **other != key) {
                    if let Some(warning) = self.lean_warning_by_event(other) {
                        if ui.button(&warning.event).named(&warning.event).clicked() {
                            next = Some(other.clone());
                        }
                    }
                }
                if ui.button("Official bulletin").named("Official bulletin").clicked() {
                    bulletin = Some(alert.id.clone());
                }
            });
        self.lean_warnings.details = open && bulletin.is_none();
        if let Some(key) = next { self.lean_warnings.selected = Some(key); }
        if let Some(id) = bulletin { self.open_alert_popup(&id); }
        if let Some(sheet) = sheet { self.mobile_occlusion.push(sheet.response.rect); }
    }

    pub(super) fn paint_lean_warning_motion(&self, painter: &egui::Painter, camera: &Camera, rect: egui::Rect) {
        let viewport = (rect.width(), rect.height());
        let (center_lon, _) = world_to_lonlat(camera.center.0, camera.center.1);
        let to_screen = |point: [f64; 2]| {
            let world = lonlat_to_world(overlay::longitude_near(point[0], center_lon), point[1]);
            camera.world_visible(world).then(|| {
                let (x, y) = camera.world_to_screen(world, viewport);
                (world, rect.min + egui::vec2(x, y))
            }).filter(|(_, screen)| rect.contains(*screen))
        };
        // Saved locations already draw their own icon and name at these coordinates.
        if let Some(place) = self.lean_warnings.place.as_ref().filter(|place|
            !self.settings.markers.iter().any(|marker| place.point == [marker.lon, marker.lat])) {
            if let Some((_, position)) = to_screen(place.point) {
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
        let Some((origin, heading)) = self.lean_warnings.motion else { return; };
        let Some((world, position)) = to_screen(origin) else { return; };
        let (dx, dy) = camera.heading_on_screen(world, f64::from(heading), viewport);
        let arrow = egui::vec2(dx, dy).normalized() * 38.0;
        painter.arrow(position, arrow, egui::Stroke::new(6.0, egui::Color32::from_rgb(15, 24, 40)));
        painter.arrow(position, arrow, egui::Stroke::new(3.0, egui::Color32::WHITE));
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
    fn missing_motion_has_no_arrow_or_proximity_projection() {
        let alert = warning();
        assert_eq!(motion_summary(&alert), "Storm motion not reported");
        assert!(bulletin_arrow(&alert).is_none());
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
        assert_eq!(bulletin_arrow(&alert), Some(([-98.0, 35.0], 90.0)));
        assert_eq!(motion_summary(&alert), "Moving E at 35 mph");
    }
}
