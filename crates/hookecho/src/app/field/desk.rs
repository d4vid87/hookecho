use super::compass::{Pick, Point};
use crate::workspace_style::NEON_GREEN;
use crate::app::{warning_tones, DisplayedOverlayFrame, HookEchoApp, RequestLane, ToastKind};
use crate::{
    geo,
    ui::{a11y::Named as _, forecast_style as fs, priority},
};
use chrono::{DateTime, Duration, Utc};
use egui::{Button, RichText, Ui};
use wxdata::overlay::{FeatureKind, GeoFeature};

// Polygon intersections are expensive on a road polyline. Reuse distances
// across repaints, but always recheck expiration against the displayed clock.
pub(super) struct Geometry {
    frame: DisplayedOverlayFrame,
    generations: (u64, u64),
    path: Vec<Point>,
    meters: Vec<(usize, f64)>,
}

fn intersections(path: &[Point], features: &[GeoFeature]) -> Vec<(usize, f64)> {
    let mut hits: Vec<_> = features
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            if f.kind != FeatureKind::Warning || f.rings.first().is_none_or(|r| r.len() < 3) {
                return None;
            }
            let m = if let [p] = path {
                f.distance_km(p[0], p[1]) * 1000.
            } else {
                wxdata::route::first_intersection_m(path, &f.rings)?
            };
            m.is_finite().then_some((i, m))
        })
        .collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits
}

pub(super) struct Note {
    at: DateTime<Utc>,
    point: Point,
    label: String,
}

fn note_export(notes: &[Note]) -> String {
    let features: Vec<_> = notes
        .iter()
        .map(|n| {
            serde_json::json!({
            "type":"Feature","geometry":{"type":"Point","coordinates":n.point},
            "properties":{"recorded_utc":n.at.to_rfc3339(),"observation":n.label}
            })
        })
        .collect();
    serde_json::json!({"type":"FeatureCollection","features":features}).to_string()
}

impl HookEchoApp {
    fn field_geometry(&mut self, origin: Option<Point>) {
        let frame = self.archive_warning_frame();
        let generations = (self.overlay_gen, self.archive_warning_generation);
        let path = if let Some(ref point) = origin {
            std::slice::from_ref(point)
        } else {
            self.routes
                .first()
                .map_or(self.route_waypoints.as_slice(), |r| r.points.as_slice())
        };
        if self
            .compass
            .geometry
            .as_ref()
            .is_some_and(|g| g.frame == frame && g.generations == generations && g.path == path)
        {
            return;
        }
        let meters = if origin.is_none() && path.len() < 2 {
            vec![]
        } else {
            intersections(path, self.active_alert_features())
        };
        self.compass.geometry = Some(Geometry {
            frame,
            generations,
            path: path.to_vec(),
            meters,
        });
    }
    fn field_hits(&self) -> impl Iterator<Item = (f64, &GeoFeature)> {
        let now = self.archive_warning_frame().warning_time();
        let features = self.active_alert_features();
        self.compass
            .geometry
            .iter()
            .flat_map(|g| g.meters.iter())
            .filter_map(move |&(idx, m)| {
                let f = features.get(idx)?;
                priority::map_visible(f, now).then_some((m, f))
            })
    }
    fn field_health(&self, point: Option<Point>) -> &'static str {
        let frame = self.archive_warning_frame();
        if frame != DisplayedOverlayFrame::Live {
            return self
                .archive_warning_notice(frame)
                .unwrap_or("Replay · archived alerts only");
        }
        let feed = self.request_health(RequestLane::Feed("Weather alerts"));
        if feed.last_success.is_none() {
            "Waiting for alert data"
        } else if feed.last_update_failed()
            || feed
                .last_success
                .is_some_and(|age| age > feed.freshness_window)
        {
            "Delayed · alerts may be outdated"
        } else if self.alert_coverage.nws_backup {
            "Backup · coverage may be incomplete"
        } else if point.is_some_and(|[lon, lat]| {
            self.alert_coverage
                .covers_watch(warning_tones::watch_bounds(lon, lat, self.compass.miles))
        }) {
            "Live · loaded alerts"
        } else {
            "Loaded polygons only · coverage may be partial"
        }
    }
    pub(super) fn watch_ui(&mut self, ui: &mut Ui, origin: Option<Point>) {
        ui.strong("Watch radius");
        let metric = self.metric();
        ui.horizontal(|ui| {
            for miles in [5., 10., 25., 50.] {
                if ui
                    .selectable_label(
                        self.compass.miles == miles,
                        geo::fmt_distance(miles * geo::KM_PER_MILE, metric, 0),
                    )
                    .clicked()
                {
                    self.compass.miles = miles;
                }
            }
        });
        let Some(_) = origin else {
            return;
        };
        ui.colored_label(fs::GOLD, self.field_health(origin));
        self.field_geometry(origin);
        let mut near = std::collections::BTreeMap::new();
        for (m, f) in self.field_hits() {
            let Some(a) = &f.alert else { continue };
            let km = m / 1000.;
            if km <= self.compass.miles * geo::KM_PER_MILE {
                let hit = near
                    .entry(a.id.clone())
                    .or_insert((km, a.event.clone(), a.expires));
                hit.0 = hit.0.min(km);
            }
        }
        let mut list: Vec<_> = near.into_iter().collect();
        list.sort_by(|(_, a), (_, b)| a.0.total_cmp(&b.0));
        if list.is_empty() {
            ui.label("No matching polygons loaded here. Check official alerts.");
        }
        for (id, (km, name, expires)) in list {
            let status = if km == 0. {
                "At reference".into()
            } else {
                format!("Within radius · {} away", geo::fmt_distance(km, metric, 1))
            };
            let expiry = expires.map_or(String::new(), |t| {
                format!(" · until {} UTC", t.format("%H:%M"))
            });
            if ui
                .add_sized(
                    [ui.available_width(), 60.],
                    Button::new(format!("{name}  ›\n{status}{expiry}")),
                )
                .clicked()
            {
                self.open_alert_popup(&id);
            }
        }
    }
    pub(super) fn route_ui(&mut self, ui: &mut Ui, origin: Option<Point>) {
        let stops = self.route_waypoints.len();
        ui.strong(format!("Route · {stops} stops"));
        let target = self.compass.reading.as_ref().map(|r| r.point);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Button::new("Add stops").selected(self.compass.pick == Pick::Stop))
                .named("Add field stops")
                .clicked()
            {
                self.compass.pick = if self.compass.pick == Pick::Stop {
                    Pick::None
                } else {
                    Pick::Stop
                };
            }
            let add = ui
                .add_enabled(origin.is_some(), Button::new("Add reference"))
                .named("Add reference")
                .clicked();
            let add_target = ui
                .add_enabled(target.is_some(), Button::new("Add target"))
                .clicked();
            let undo = ui
                .add_enabled(stops > 0, Button::new("Undo"))
                .named("Undo route stop")
                .clicked();
            let clear = ui
                .add_enabled(stops > 0, Button::new("Clear"))
                .named("Clear field route")
                .clicked();
            if add || undo || clear || add_target {
                if add_target {
                    self.route_waypoints.extend(target);
                }
                self.routes.clear();
                self.route_rx = None;
                if add {
                    if let Some(p) = origin {
                        self.route_waypoints.push(p);
                    }
                }
                if undo {
                    self.route_waypoints.pop();
                }
                if clear {
                    self.route_waypoints.clear();
                    self.compass.pick = Pick::None;
                }
            }
        });
        self.field_geometry(None);
        let route = self.routes.first();
        let path = route.map_or(self.route_waypoints.as_slice(), |r| r.points.as_slice());
        if path.len() >= 2 {
            let km = path
                .windows(2)
                .map(|s| geo::great_circle(s[0], s[1]).0)
                .sum::<f64>();
            let desc = route.map_or("Straight segments · not roads".into(), |r| {
                format!("Road route · ~{:.0} min", r.duration_s / 60.)
            });
            ui.colored_label(
                NEON_GREEN,
                format!("{} · {desc}", geo::fmt_distance(km, self.metric(), 1)),
            );
            ui.small(self.field_health(None));
            let frame = self.archive_warning_frame();
            let now = frame.warning_time();
            let hit = self.field_hits().next();
            if let Some((m, f)) = hit {
                ui.colored_label(
                    fs::GOLD,
                    format!(
                        "First crossing · {} at {}",
                        f.title,
                        geo::fmt_distance(m / 1000., self.metric(), 1)
                    ),
                );
                let expires = f.alert.as_ref().and_then(|a| a.expires);
                if let Some(r) = route.filter(|_| frame == DisplayedOverlayFrame::Live) {
                    ui.add(
                        egui::Slider::new(&mut self.compass.delay, 0..=120).text("Depart in min"),
                    );
                    if let Some((eta, _)) = wxdata::route::arrival_window(
                        r,
                        m,
                        m,
                        now + Duration::minutes(self.compass.delay),
                    ) {
                        let status = match expires {
                            Some(t) if eta >= t => "after listed expiry",
                            Some(_) => "before listed expiry",
                            None => "expiry unknown",
                        };
                        ui.label(format!("~{} UTC · {status}", eta.format("%H:%M")));
                        ui.small("Approximate entry using average trip speed.");
                    }
                }
            } else {
                ui.label("No crossing found in loaded polygons.");
            }
            if let Some(s) = self.route_field_exposure() {
                ui.label(s);
            }
        } else {
            ui.label("Choose Add stops, then tap two or more points on the map.");
        }
        ui.small("For parked use or passengers. A crossing check cannot establish route safety.");
        ui.collapsing("Road routing & export", |ui| {
            ui.label("Calculate sends stops to your chosen OSRM server.");
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.route_endpoint)
                    .hint_text("OSRM server URL"),
            );
            if ui
                .add_enabled(
                    self.route_waypoints.len() >= 2
                        && self.route_rx.is_none()
                        && !self.settings.route_endpoint.trim().is_empty(),
                    Button::new("Calculate road route"),
                )
                .named("Calculate road route")
                .clicked()
            {
                self.fetch_route(ui.ctx());
            }
            if ui
                .add_enabled(
                    !self.routes.is_empty(),
                    Button::new("Export routes · GeoJSON"),
                )
                .named("Export field routes")
                .clicked()
            {
                self.export_routes();
            }
        })
        .header_response
        .named("Road routing and export");
    }
    pub(super) fn log_ui(&mut self, ui: &mut Ui, origin: Option<Point>) {
        ui.strong("Observation log");
        ui.small("Set the pin where it happened. Entries use the current UTC clock and stay in this session until exported.");
        ui.add(
            egui::TextEdit::singleline(&mut self.compass.draft)
                .hint_text("Details or measurement")
                .char_limit(180),
        );
        ui.add_enabled_ui(origin.is_some(), |ui| {
            ui.horizontal_wrapped(|ui| {
                for name in ["Rain", "Hail", "Wind", "Visibility", "Note"] {
                    if ui.button(name).named(&format!("Log {name}")).clicked() {
                        if let Some(point) = origin {
                            let draft = std::mem::take(&mut self.compass.draft);
                            self.compass.notes.push(Note {
                                point,
                                at: Utc::now(),
                                label: format!("{name} {}", draft.trim()).trim().into(),
                            });
                        }
                    }
                }
            });
        });
        if !self.compass.notes.is_empty() {
            ui.horizontal(|ui| {
                if ui.button("Undo last").named("Undo observation").clicked() {
                    if let Some(n) = self.compass.notes.pop() {
                        self.compass.draft = n.label;
                    }
                }
                if ui
                    .button("Export GeoJSON")
                    .named("Export observations")
                    .clicked()
                {
                    self.field_save(
                        "observations.geojson",
                        "geojson",
                        note_export(&self.compass.notes),
                    );
                }
            });
            for n in self.compass.notes.iter().rev().take(5) {
                ui.label(
                    RichText::new(format!("{} UTC · {}", n.at.format("%H:%M:%S"), n.label))
                        .color(NEON_GREEN),
                );
                ui.small(format!("{:.4}°   {:.4}°", n.point[1], n.point[0]));
            }
        }
        ui.separator();
        ui.add_enabled_ui(self.gps_rx.is_some() || self.settings.chase_log, |ui| {
            ui.checkbox(&mut self.settings.chase_log, "Record GPS track");
        });
        if self.gps_rx.is_some() {
            ui.checkbox(&mut self.chase_mode, "Follow GPS on map");
        }
        if !self.chase_track.points.is_empty() {
            if ui
                .button(format!(
                    "Save GPS track · {} · GPX",
                    geo::fmt_distance(self.chase_track.km(), self.metric(), 1)
                ))
                .clicked()
            {
                self.field_save("chase.gpx", "gpx", self.chase_track.to_gpx());
            }
            if ui.button("Clear GPS track").clicked() {
                self.chase_track.clear();
            }
        }
    }
    fn field_save(&mut self, name: &str, ext: &str, data: String) {
        match crate::dialog::save_bytes(name, ext, data.as_bytes()) {
            crate::dialog::Saved::Where(w) => {
                self.toast(ToastKind::Success, format!("Saved to {w}"))
            }
            crate::dialog::Saved::Failed(e) => self.toast(ToastKind::Error, e),
            crate::dialog::Saved::Cancelled => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_distances_keep_holes_and_check_whole_segments() {
        let f = GeoFeature {
            kind: FeatureKind::Warning,
            title: String::new(),
            detail: String::new(),
            alert: None,
            stroke: [0; 4],
            fill: [0; 4],
            rings: vec![
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]],
            ],
        };
        let features = &[f];
        assert_eq!(intersections(&[[0.2, 0.2]], features)[0].1, 0.);
        assert!(intersections(&[[0.5, 0.5]], features)[0].1 > 10000.);
        assert!(intersections(&[[0.45, 0.5], [0.55, 0.5]], features).is_empty());
        let m = intersections(&[[-1., 0.5], [2., 0.5]], features)[0].1;
        assert!((110000.0..112000.).contains(&m));
    }
    #[test]
    fn field_note_preserves_event_position_and_time() {
        let note = Note {
            at: DateTime::UNIX_EPOCH,
            point: [-97., 35.],
            label: "Hail".into(),
        };
        let json: serde_json::Value = serde_json::from_str(&note_export(&[note])).unwrap();
        let event = &json["features"][0];
        assert_eq!(
            event["properties"]["recorded_utc"],
            "1970-01-01T00:00:00+00:00"
        );
        assert_eq!(
            event["geometry"]["coordinates"],
            serde_json::json!([-97., 35.])
        );
    }
}
