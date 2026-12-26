use super::*;
impl HookEchoApp {
    pub(super) fn field_panel(&mut self, ui: &mut egui::Ui) {
        ui.strong("Location & track");
        ui.small("Follow a cell in Layers → Storms in view to compare its projected motion with your route. Estimates only. Check official warnings.");
        if self.settings.share_position {
            ui.colored_label(egui::Color32::YELLOW, "Position sharing enabled");
        }
        if let Some((site, cell, _)) = &self.follow_cell {
            ui.label(format!("Target · {site} · {}", cell.id));
        }
        self.field_session(ui);
        ui.separator();
        ui.strong("Offline map");
        let pack = self.chasepack_ui();
        if let Some((done, total, errors, mb)) = pack.progress {
            ui.label(format!(
                "{done}/{total} tiles · {mb:.1} MB · {errors} errors"
            ));
        } else if pack.packable {
            ui.small(format!(
                "Current extent · zoom {}–{} · about {:.0} MB",
                pack.z_lo, pack.z_hi, pack.mb
            ));
            if ui.button("Cache map tiles").clicked() {
                self.start_chasepack();
            }
        } else {
            ui.weak("This map source is unavailable for offline storage.");
        }
        #[cfg(target_arch = "wasm32")]
        if ui.button("Save loaded scans offline").clicked() {
            self.save_offline_pack(ui.ctx());
        }
        ui.weak("Cached maps do not include live warnings.");
    }
    pub(super) fn field_session(&mut self, ui: &mut egui::Ui) {
        use crate::ui::style::toggle;
        let metric = self.metric();
        // Desktop streams from a local gpsd; Android polls the system LocationManager over
        // JNI (see platform.rs); the web watches the browser's own Geolocation. All three
        // feed the same `gps_rx` channel.
        if self.gps_rx.is_none() {
            let (label, tip) = if cfg!(target_os = "android") {
                (
                    "Enable location…",
                    "Follow your device's position (asks for the location permission)",
                )
            } else if cfg!(target_arch = "wasm32") {
                (
                    "Enable location…",
                    "Follow your position (asks the browser for the location permission)",
                )
            } else {
                (
                    "Connect GPS (gpsd)",
                    "Stream your live position from a local gpsd on :2947",
                )
            };
            if ui.button(label).on_hover_text(tip).clicked() {
                let rx = if cfg!(target_os = "android") {
                    crate::platform::start_location()
                } else {
                    crate::gps::spawn()
                };
                match rx {
                    Some(rx) => {
                        self.gps_rx = Some(rx);
                        self.chase_mode = true;
                    }
                    None => log::warn!("no position source available"),
                }
            }
        } else {
            // getLastKnownLocation is null until the first fix lands (cold start,
            // indoors, or permission still pending) — say so rather than look dead.
            if self.chase_pos.is_some() {
                ui.weak("📡 GPS connected");
            } else {
                ui.weak("📡 waiting for GPS fix…");
            }
            if ui.button("Disconnect GPS").clicked() {
                self.gps_rx = None;
                self.chase_mode = false;
                self.settings.chase_log = false;
                if LIGHTWEIGHT_VIEWER {
                    self.lean_location_failed();
                }
                // A deliberate disconnect is also a "not at launch, either".
                self.settings.gps_autoconnect = false;
            }
        }
        if toggle(ui, &mut self.chase_mode, "Follow my location").changed() && !self.chase_mode {
            self.chase_applied = None;
        }
        if self.chase_mode {
            match self
                .chase_pos
                .and_then(|(lon, lat)| crate::geo::nearest_site_id(lon, lat))
            {
                Some(s) => ui.weak(format!("nearest radar: {s}")),
                None => ui.weak("Waiting for a location"),
            };
        }
        toggle(ui, &mut self.settings.chase_log, "Record my route").on_hover_text(
            "Record a breadcrumb track of your GPS fixes, to draw on the map and save \
                     as GPX. In memory until you save it; nothing is uploaded.",
        );
        if !self.chase_track.points.is_empty() {
            ui.weak(format!(
                "{} points · {}",
                self.chase_track.points.len(),
                crate::geo::fmt_distance(self.chase_track.km(), metric, 0)
            ));
            let note_id = ui.id().with("field-note");
            let mut note = ui
                .data(|d| d.get_temp::<String>(note_id))
                .unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut note)
                    .hint_text("Waypoint note")
                    .char_limit(96),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("\u{1f4cd} Mark")
                    .on_hover_text("Name this spot in the track (saved into the GPX)")
                    .clicked()
                {
                    let n = self.chase_track.waypoints.len() + 1;
                    self.chase_track.mark(if note.trim().is_empty() {
                        format!("Mark {n}")
                    } else {
                        note.trim().into()
                    });
                    note.clear();
                }
                if ui.button("Save GPX…").clicked() {
                    let gpx = self.chase_track.to_gpx();
                    match crate::dialog::save_bytes("chase.gpx", "gpx", gpx.as_bytes()) {
                        crate::dialog::Saved::Where(w) => {
                            self.toast(ToastKind::Success, format!("Saved to {w}"))
                        }
                        crate::dialog::Saved::Failed(e) => {
                            self.toast(ToastKind::Error, format!("GPX save failed: {e}"))
                        }
                        crate::dialog::Saved::Cancelled => {}
                    }
                }
                if ui
                    .button("Clear")
                    .on_hover_text("Forget the track so far")
                    .clicked()
                {
                    self.chase_track.clear();
                }
            });
            ui.data_mut(|d| d.insert_temp(note_id, note));
        }
        ui.separator();
        ui.strong("Road route");
        ui.small("Pan to each stop and add it below. Calculate sends those coordinates to your chosen OSRM server.");
        ui.add(
            egui::TextEdit::singleline(&mut self.settings.route_endpoint)
                .hint_text("OSRM endpoint, for example https://router.example.com"),
        );

        ui.horizontal_wrapped(|ui| {
            let center = self.views[self.active].camera.center;
            let (lon, lat) = crate::render::mercator::world_to_lonlat(center.0, center.1);
            let mut add = None;
            if ui.button("Add map center").clicked() {
                add = Some([lon, lat]);
            }
            if let Some((x, y)) = self.chase_pos {
                if ui.button("Add GPS fix").clicked() {
                    add = Some([x, y]);
                }
            }
            if let Some((_, target, _)) = &self.follow_cell {
                if ui.button(format!("Add cell {}", target.id)).clicked() {
                    add = Some([target.lon, target.lat]);
                }
            }
            let undo = ui
                .add_enabled(
                    !self.route_waypoints.is_empty(),
                    egui::Button::new("Undo stop"),
                )
                .clicked();
            if undo || add.is_some() {
                self.routes.clear();
                self.route_rx = None;
                if undo {
                    self.route_waypoints.pop();
                }
                if let Some(point) = add {
                    self.route_waypoints.push(point);
                }
            }
        });
        ui.weak(format!("{} stops", self.route_waypoints.len()));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.settings.route_endpoint.trim().is_empty()
                        && self.route_waypoints.len() >= 2
                        && self.route_rx.is_none(),
                    egui::Button::new("Calculate route"),
                )
                .clicked()
            {
                self.fetch_route(ui.ctx());
            }
            if ui.button("Clear route").clicked() {
                self.route_waypoints.clear();
                self.routes.clear();
                self.route_rx = None;
            }
            if ui
                .add_enabled(
                    !self.routes.is_empty(),
                    egui::Button::new("Export GeoJSON…"),
                )
                .clicked()
            {
                self.export_routes();
            }
        });
        if let Some(route) = self.routes.first() {
            ui.weak(format!(
                "{} · about {} min{}",
                crate::geo::fmt_distance(route.distance_m / 1000.0, metric, 0),
                (route.duration_s / 60.0).round() as u64,
                if self.routes.len() > 1 {
                    format!(" · {} alternatives", self.routes.len() - 1)
                } else {
                    String::new()
                }
            ));
        }
        if let Some((warning, distance_m)) = self.route_warning_exposure() {
            ui.colored_label(
                egui::Color32::from_rgb(255, 185, 70),
                format!(
                    "⚠ Route intersects loaded {warning} in {}",
                    crate::geo::fmt_distance(distance_m / 1000.0, metric, 0)
                ),
            );
        }
        if let Some(exposure) = self.route_field_exposure() {
            ui.label(format!("Weather along route: {exposure}"));
        }
        if let Some((name, analysis)) = self.route_storm_analysis() {
            let closest = analysis.closest;
            let side = if closest.relative_bearing_deg < 0.0 {
                "left"
            } else {
                "right"
            };
            ui.label(format!(
                "{name}: closest approach {} in {:.0} min · {:.0}° {side}",
                crate::geo::fmt_distance(closest.separation_m / 1_000.0, metric, 1),
                closest.eta_s / 60.0,
                closest.relative_bearing_deg.abs()
            ));
            if let Some(crossing) = analysis.intersection {
                let difference = crossing.vehicle_eta_s - crossing.storm_eta_s;
                ui.colored_label(
                            egui::Color32::from_rgb(255, 185, 70),
                            format!(
                                "⚠ Projected path crosses route in {} · storm ETA {:.0} min, vehicle ETA {:.0} min ({:.0} min {})",
                                crate::geo::fmt_distance(
                                    crossing.route_distance_m / 1_000.0,
                                    metric,
                                    0
                                ),
                                crossing.storm_eta_s / 60.0,
                                crossing.vehicle_eta_s / 60.0,
                                difference.abs() / 60.0,
                                if difference >= 0.0 {
                                    "before vehicle"
                                } else {
                                    "after vehicle"
                                }
                            ),
                        );
            }
        }
    }
}
