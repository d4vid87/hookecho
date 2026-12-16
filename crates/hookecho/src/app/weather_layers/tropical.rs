//! Opt-in NHC overlays. The scheduler, map and bulletin reader share a single storm feed.
use super::{fs, ph, HookEchoApp};
use crate::{
    app::{HealthState, RequestLane},
    tropical_draw,
    ui::{a11y::Named as _, style, tropical_window::Product},
};
use egui::{Button, Ui};
use wxdata::tropical::{TropicalData, TropicalStorm};

const LANE: RequestLane = RequestLane::Feed("Tropical cyclones");
const WINDS: [Option<u8>; 4] = [None, Some(34), Some(50), Some(64)];

fn storm_title(storm: &TropicalStorm) -> String {
    let class = match storm.classification.as_str() {
        "HU" => "Hurricane",
        "TS" => "Tropical Storm",
        "TD" => "Tropical Depression",
        other => other,
    };
    format!("{class} {}", storm.name)
}

// Keep the storm selected across changes in feed order, including when one drops out.
fn selected_index(data: &TropicalData, id: Option<&str>) -> Option<usize> {
    if data.storms.is_empty() {
        return None;
    }
    Some(
        data.storms
            .iter()
            .position(|s| Some(s.id.as_str()) == id)
            .unwrap_or(0),
    )
}

impl HookEchoApp {
    pub(super) fn layer_tropical_on(&self) -> bool {
        self.layer_prefs().tropical
            && !self.layers_paused()
            && !(self.lean_national_active() && self.national_timeline.previewing())
            && self
                .views
                .get(self.active)
                .is_some_and(|view| view.timeline.following)
    }

    fn cancel_tropical_request(&self) -> bool {
        self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cancel(&LANE)
    }

    pub(super) fn sync_layers_tropical(&mut self) {
        let on = self.layer_tropical_on();
        if self.show_tropical == on {
            return;
        }
        self.show_tropical = on;
        if !on && self.cancel_tropical_request() {
            self.tropical_last_fetch = None;
        }
        self.rebuild_overlays();
    }

    pub(in crate::app) fn set_layer_tropical_options(&mut self, wind: Option<u8>, surge: bool) {
        let wind = wind.filter(|w| matches!(*w, 34 | 50 | 64));
        let wind_changed = wind != self.tropical_wind_kt;
        let surge_changed = surge != self.tropical_surge;
        if !wind_changed && !surge_changed {
            return;
        }
        self.tropical_wind_kt = wind;
        self.tropical_surge = surge;
        let cancelled = self.cancel_tropical_request();
        if let Some(data) = &mut self.tropical {
            // Do not leave the previous wind threshold on screen while the new one loads.
            if wind_changed {
                data.wind_radii.clear();
                for geometry in &mut data.geometry {
                    geometry.winds = 0..0;
                    geometry.hours.clear();
                }
            }
            if surge_changed {
                data.surge.clear();
            }
            if self.show_tropical {
                self.rebuild_overlays();
            }
        }
        // Removing a field (or changing preferences off-season) needs no download.
        if cancelled
            || (self.tropical.as_ref().is_some_and(|d| !d.storms.is_empty())
                && ((wind_changed && wind.is_some()) || (surge_changed && surge)))
        {
            self.tropical_last_fetch = None;
        }
    }

    pub(super) fn layers_tropical_subtitle(&self) -> String {
        if !self.layer_tropical_on() {
            return "Paused during replay".into();
        }
        match self.request_health(LANE).state() {
            HealthState::Failed => "NHC update failed".into(),
            HealthState::Fetching | HealthState::Waiting => "Checking NHC…".into(),
            HealthState::Stale => "NHC update overdue".into(),
            HealthState::Fresh => match self.tropical.as_ref().map(|d| d.storms.as_slice()) {
                Some([]) => "NHC · No active storms".into(),
                Some([storm]) => storm_title(storm),
                Some(storms) => format!("NHC · {} active storms", storms.len()),
                None => "Checking NHC…".into(),
            },
        }
    }

    pub(super) fn layers_tropical_detail(&mut self, ui: &mut Ui) {
        if !self.layer_tropical_on() {
            fs::caption(
                ui,
                "NHC tracks are current. Return to live radar to see them.",
            );
            return;
        }
        let health = self.request_health(LANE);
        ui.horizontal(|ui| {
            fs::section(ui, ph::HURRICANE, "NHC tropical");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !health.fetching,
                        Button::new((ph::ARROW_CLOCKWISE, "Refresh")),
                    )
                    .named("Refresh tropical data")
                    .clicked()
                {
                    self.tropical_last_fetch = None;
                    ui.ctx().request_repaint();
                }
            });
        });
        let fresh = health.state() == HealthState::Fresh;
        if !fresh {
            ui.colored_label(
                if health.fetching {
                    fs::ACCENT
                } else {
                    fs::GOLD
                },
                self.layers_tropical_subtitle(),
            );
        }
        if let Some(age) = health.last_success {
            let minutes = age.as_secs() / 60;
            fs::caption(ui, format!("Last checked {minutes} min ago · Every 15 min"));
        }
        if let Some(data) = self.tropical.as_ref() {
            if let Some(index) = selected_index(data, self.weather_layers.tropical_id.as_deref()) {
                let mut selected = index;
                if data.storms.len() > 1 {
                    egui::ComboBox::from_id_salt("tropical_storm")
                        .width(ui.available_width())
                        .selected_text(storm_title(&data.storms[index]))
                        .show_ui(ui, |ui| {
                            for (i, storm) in data.storms.iter().enumerate() {
                                ui.selectable_value(&mut selected, i, storm_title(storm));
                            }
                        })
                        .response
                        .named("Select tropical storm");
                } else {
                    ui.strong(storm_title(&data.storms[index]));
                }
                let storm = &data.storms[selected];
                if self.weather_layers.tropical_id.as_deref() != Some(storm.id.as_str()) {
                    self.weather_layers.tropical_id = Some(storm.id.clone());
                }
                let wind = if storm.intensity_kt > 0. {
                    self.settings
                        .priority_rules
                        .format_track_speed(storm.intensity_kt)
                } else {
                    "—".into()
                };
                let pressure = storm
                    .pressure_mb
                    .map_or("—".into(), |p| format!("{p:.0} mb"));
                fs::metrics(
                    ui,
                    &[
                        ("Sustained wind", &wind, fs::GOLD),
                        ("Pressure", &pressure, fs::INK),
                    ],
                );
                if fs::action(
                    ui,
                    ph::CROSSHAIR,
                    &format!("Show {} on map", storm.name),
                    true,
                ) {
                    for (i, view) in self.views.iter_mut().enumerate() {
                        if i == self.active || self.link_cameras {
                            view.camera_motion.cancel();
                            tropical_draw::frame_track(&mut view.camera, storm, self.last_viewport);
                            view.camera_placed = true;
                            view.recenter_on_ready = false;
                        }
                    }
                    self.weather_layers.open = false;
                }
                let mut open = None;
                ui.columns(2, |cols| {
                    for (col, product) in cols
                        .iter_mut()
                        .zip([Product::Advisory, Product::Discussion])
                    {
                        let label = match product {
                            Product::Advisory => "NHC advisory",
                            Product::Discussion => "NHC discussion",
                        };
                        if col
                            .add_enabled(
                                product.url(storm).is_some(),
                                Button::new(product.label())
                                    .min_size(egui::vec2(col.available_width(), 40.)),
                            )
                            .named(label)
                            .clicked()
                        {
                            open = Some(product);
                        }
                    }
                });
                if let Some(product) = open {
                    let id = storm.id.clone();
                    self.weather_layers.open = false;
                    self.tropical_window.open = true;
                    self.tropical_window.storm_id = Some(id.clone());
                    self.tropical_window.product = product;
                    self.fetch_tropical_text(&id, product);
                    return;
                }
                let geometry = data.geometry.get(selected);
                if !storm.points.is_empty() {
                    fs::caption(ui, "Dots mark forecast centers. +12 h means 12 hours after the advisory. Cat = hurricane category, TS = tropical storm, TD = tropical depression.");
                }
                if geometry.is_none_or(|g| g.cones.is_empty()) {
                    fs::caption(ui, "Forecast cone unavailable for this storm.");
                }
                if fresh
                    && self.tropical_wind_kt.is_some()
                    && geometry.is_none_or(|g| g.winds.is_empty())
                {
                    fs::caption(ui, "No wind field available at this speed for this storm.");
                }
                if fresh && self.tropical_surge && data.surge.is_empty() {
                    fs::caption(ui, "No storm surge map available.");
                }
            } else if fresh {
                fs::card(ui, |ui| {
                    ui.strong("No active storms");
                    fs::caption(ui, "Tracks and cones appear here when the National Hurricane Center issues advisories.");
                });
            }
        }
        ui.separator();
        ui.strong("Forecast wind field");
        fs::caption(
            ui,
            "The shaded cone shows uncertainty in the center’s path. Winds can reach beyond it.",
        );
        let index = WINDS
            .iter()
            .position(|w| *w == self.tropical_wind_kt)
            .unwrap_or(0);
        let wind = fs::tabs(ui, &["Off", "34 kt", "50 kt", "64 kt"], index).unwrap_or(index);
        let mut surge = self.tropical_surge;
        style::toggle(ui, &mut surge, "Potential storm surge");
        if wind != index || surge != self.tropical_surge {
            self.set_layer_tropical_options(WINDS[wind], surge);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tropical_selection_tracks_ids_across_feed_changes() {
        let mut data = TropicalData::default();
        assert_eq!(selected_index(&data, None), None);
        for name in ["Alpha", "Beta"] {
            data.storms.push(TropicalStorm {
                id: name.into(),
                name: name.into(),
                classification: "TS".into(),
                intensity_kt: 42.,
                lat: 18.,
                lon: -79.,
                pressure_mb: None,
                points: vec![],
                advisory_url: None,
                discussion_url: None,
            });
        }
        assert_eq!(storm_title(&data.storms[0]), "Tropical Storm Alpha");
        assert_eq!(selected_index(&data, Some("Beta")), Some(1));
        data.storms.swap(0, 1);
        assert_eq!(selected_index(&data, Some("Beta")), Some(0));
        data.storms.remove(0);
        assert_eq!(selected_index(&data, Some("Beta")), Some(0));
    }
}
