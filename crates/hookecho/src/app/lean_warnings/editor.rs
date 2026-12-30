//! Edit a copy. Visiting a result, backing out or dismissing the sheet never creates a marker.
use super::*;
use crate::settings::{default_alert_radius_mi, marker_index, new_marker_id, Marker};
use crate::ui::marker_window::{builtin_icon, set_home};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app::lean_warnings) enum Origin {
    Saved,
    Device,
    Search,
    Map,
}

pub(in crate::app::lean_warnings) struct PlaceDraft {
    marker: Marker,
    origin: Origin,
    advanced: bool,
}

const TYPES: [(&str, &str, &str); 5] = [
    ("home", "Home", ph::HOUSE),
    ("work", "Work", ph::BRIEFCASE),
    ("place", "Custom", ph::MAP_PIN),
    ("car", "Car", ph::CAR),
    ("favorite", "Favorite", ph::STAR),
];

impl PlaceDraft {
    pub(in crate::app::lean_warnings) fn new(
        name: &str,
        [lon, lat]: [f64; 2],
        origin: Origin,
    ) -> Self {
        Self {
            marker: Marker {
                id: new_marker_id(),
                name: name.into(),
                lat,
                lon,
                icon: Some("builtin:place".into()),
                alert_radius_mi: default_alert_radius_mi(),
                video_url: String::new(),
                home: false,
            },
            origin,
            advanced: false,
        }
    }

    pub(in crate::app::lean_warnings) fn edit(marker: &Marker) -> Self {
        Self {
            marker: marker.clone(),
            origin: Origin::Saved,
            advanced: false,
        }
    }

    pub(super) fn title(&self) -> &'static str {
        if self.origin == Origin::Saved {
            "Edit place"
        } else {
            "Save a place"
        }
    }

    fn select(&mut self, key: &str) {
        self.marker.home = key == "home";
        // A promoted place gets the house from its Home flag. Demoting it
        // later must not leave a second house on the map.
        self.marker.icon = (!self.marker.home).then(|| format!("builtin:{key}"));
    }

    fn kind(&self) -> &str {
        if self.marker.home {
            return "home";
        }
        self.marker
            .icon
            .as_deref()
            .map_or("place", |v| v.strip_prefix("builtin:").unwrap_or(""))
    }

    fn suggested_name(&self) -> &'static str {
        match self.kind() {
            "work" => "Work",
            "home" => "Home",
            "car" => "Car",
            "favorite" => "Favorite",
            _ => "Saved place",
        }
    }

    fn save(&self, markers: &mut Vec<Marker>) -> Option<usize> {
        let mut place = self.marker.clone();
        if !valid_point([place.lon, place.lat])
            || !place.alert_radius_mi.is_finite()
            || place.alert_radius_mi < 0.
        {
            return None;
        }
        place.name = place.name.trim().to_owned();
        if place.name.is_empty() {
            let base = self.suggested_name();
            place.name = base.into();
            let mut number = 2;
            while markers
                .iter()
                .any(|m| m.id != place.id && m.name == place.name)
            {
                place.name = format!("{base} {number}");
                number += 1;
            }
        }
        let index = if self.origin == Origin::Saved {
            let idx = marker_index(markers, &place.id)?;
            markers[idx] = place;
            idx
        } else {
            markers.push(place);
            markers.len() - 1
        };
        if markers[index].home {
            for prior in markers
                .iter_mut()
                .filter(|m| m.id != self.marker.id && m.home)
            {
                if prior.icon.is_none() || prior.icon.as_deref() == Some("builtin:home") {
                    prior.icon = Some("builtin:place".into());
                }
            }
            set_home(markers, index);
        }
        Some(index)
    }

    fn type_picker(&mut self, ui: &mut Ui) {
        use crate::app::lean_chrome::colors::choice;
        let compact = ui.available_width() < 352.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if compact { 4. } else { 7. };
            let width = (ui.available_width() - ui.spacing().item_spacing.x * 4.) / 5.;
            for (key, label, glyph) in TYPES {
                let selected = self.kind() == key;
                let (rect, response) = choice(
                    ui,
                    vec2(width, 62.),
                    selected,
                    if key == "home" { "Set as Home" } else { label },
                );
                let color = if selected { glacier::ACCENT } else { SECONDARY };
                let paint = ui.painter_at(rect);
                paint.text(
                    rect.center() - vec2(0., 10.),
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    FontId::proportional(22.),
                    color,
                );
                paint.text(
                    rect.center() + vec2(0., 13.),
                    egui::Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(if compact { 11. } else { 13. }),
                    color,
                );
                if response.clicked() {
                    self.select(key);
                }
            }
        });
    }
}

pub(super) fn radius(ui: &mut Ui, marker: &mut Marker, metric: bool) -> bool {
    let scale = if metric { crate::geo::KM_PER_MILE } else { 1. };
    let suffix = if metric { "km" } else { "mi" };
    let limit = if metric { 320. } else { 200. };
    let mut amount = marker.alert_radius_mi * scale;
    let before = amount;
    let label = if marker.home {
        "Home radius"
    } else {
        "Watch radius"
    };
    // Presets repeat on every card. Name the place for assistive technology
    // and keep the visible heading short enough for a phone.
    let target = if !marker.home && !marker.name.trim().is_empty() {
        format!("{} watch radius", marker.name.trim())
    } else {
        label.to_owned()
    };
    ui.horizontal(|ui| {
        let caption = ui.label(RichText::new(label).strong().size(15.));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let value = egui::DragValue::new(&mut amount)
                .range(0.0..=limit)
                .clamp_existing_to_range(false)
                .speed(1.)
                .max_decimals(0)
                .suffix(format!(" {suffix}"));
            let response = ui.add_sized(vec2(84., 44.), value).labelled_by(caption.id);
            ui::a11y::record_target(&response, &target);
        });
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let w = (ui.available_width() - 15.) / 4.;
        for v in if metric {
            [8, 16, 32, 80]
        } else {
            [5, 10, 20, 50]
        } {
            let active = amount.round() == f64::from(v);
            let text = format!("{v} {suffix}");
            if ui
                .add_sized(vec2(w, 44.), chip(&text, active))
                .named_toggle(&format!("{target} {text}"), active)
                .clicked()
            {
                amount = f64::from(v);
            }
        }
    });
    if ui.add_sized([ui.available_width(), glacier::TARGET], chip("Pin only", amount == 0.))
        .named_toggle(&format!("{target} pin only"), amount == 0.).clicked() {
        amount = 0.;
    }
    if !amount.is_finite() || amount == before {
        return false;
    }
    marker.alert_radius_mi = amount.clamp(0., limit) / scale;
    true
}

pub(super) fn saved_row(ui: &mut Ui, m: &Marker, metric: bool) -> (bool, bool, bool) {
    let symbol = builtin_icon(m.icon.as_deref(), m.home).unwrap_or(ph::MAP_PIN);
    let desc = if m.home {
        "Home"
    } else {
        TYPES
            .iter()
            .find(|(_, _, glyph)| *glyph == symbol)
            .map_or("Custom", |t| t.1)
    };
    let distance = crate::geo::fmt_distance(m.alert_radius_mi * crate::geo::KM_PER_MILE, metric, 0);
    let info = if m.home {
        "View radar here".to_owned()
    } else {
        format!("{desc}  ·  {distance} watch radius")
    };
    let color = if m.home {
        glacier::ACCENT
    } else if symbol == ph::BRIEFCASE {
        Color32::from_rgb(199, 181, 255)
    } else {
        SECONDARY
    };
    ui.horizontal(|ui| {
        let w = ui.available_width() - 124. - 2. * ui.spacing().item_spacing.x;
        let view = ui
            .add_enabled_ui(in_north_america(m.lon, m.lat), |ui| {
                let (rect, response) = ui.allocate_exact_size(vec2(w, 56.), egui::Sense::click());
                let response = response
                    .named(&format!("View radar at {}", m.name))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let paint = ui.painter_at(rect);
                if response.hovered() || response.has_focus() {
                    paint.rect_filled(rect, 9, glacier::TINT);
                }
                let p = rect.left_center() + vec2(22., 0.);
                paint.circle_filled(p, 19., color.gamma_multiply(0.16));
                paint.text(
                    p,
                    egui::Align2::CENTER_CENTER,
                    symbol,
                    FontId::proportional(21.),
                    color,
                );
                let name = if m.home && m.name != "Home" {
                    format!("Home · {}", m.name)
                } else {
                    m.name.clone()
                };
                for (s, y, size, ink) in [
                    (name, -10., 16., Color32::WHITE),
                    (info, 11., 12., SECONDARY),
                ] {
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        s,
                        FontId::proportional(size),
                        ink,
                    );
                    job.wrap.max_rows = 1;
                    job.wrap.max_width = (w - 58.).max(40.);
                    let galley = paint.layout_job(job);
                    let pos = rect.left_center() + vec2(52., y - galley.size().y * 0.5);
                    paint.galley(pos, galley, ink);
                }
                response.clicked()
            })
            .inner;
        let weather = forecast_button(ui, &m.name);
        let edit = ui
            .add(
                Button::new(icon(ph::PENCIL_SIMPLE))
                    .min_size(vec2(44., 44.))
                    .corner_radius(9),
            )
            .named(&format!("Edit {}", m.name))
            .clicked();
        (view, edit, weather)
    })
    .inner
}

impl HookEchoApp {
    /// A named voice pin has already been reviewed with its exact coordinates.
    /// Use the same marker defaults, persistence and selection as Save place.
    pub(in crate::app) fn save_voice_pin(&mut self, name: &str, point: [f64; 2]) -> bool {
        let draft = PlaceDraft::new(name, point, Origin::Map);
        let Some(i) = draft.save(&mut self.settings.markers) else {
            return false;
        };
        let id = self.settings.markers[i].id.clone();
        self.set_lean_location(Some(LocationChoice::Saved(id)));
        self.save_place_settings();
        true
    }

    pub(super) fn lean_edit_location(&mut self, ui: &mut Ui, ctx: &egui::Context) -> bool {
        let metric = self.metric();
        let Some(draft) = self.lean_warnings.draft.as_mut() else {
            return false;
        };
        let idx = marker_index(&self.settings.markers, &draft.marker.id);
        if draft.origin == Origin::Saved && idx.is_none() {
            self.lean_warnings.draft = None;
            return false;
        }
        let m = &draft.marker;
        let on_map = in_north_america(m.lon, m.lat);
        let mut view = false;
        let mut forecast = false;
        let dirty = idx.is_some_and(|i| &self.settings.markers[i] != m);
        if draft.origin != Origin::Saved {
            let source = match draft.origin {
                Origin::Device => "Current location",
                Origin::Search => "Search result",
                _ => "Map pin",
            };
            ui.label(
                RichText::new(format!("{source}  ·  {:.4}, {:.4}", m.lat, m.lon))
                    .size(13.)
                    .color(SECONDARY),
            );
        }
        if draft.origin != Origin::Map {
            let check = draft.origin == Origin::Search;
            ui.horizontal(|ui| {
                let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                view = ui
                    .add_enabled(
                        on_map && !dirty,
                        action(ph::MAP_TRIFOLD, if check { "Check pin" } else { "View radar" }, width),
                    )
                    .named(if check { "Check pin" } else { "View radar here" })
                    .clicked();
                forecast = ui
                    .add_enabled(!dirty, action(ph::CLOUD_SUN, "Forecast", width))
                    .named("Forecast details")
                    .clicked();
            });
        }
        if !on_map {
            ui.weak("Outside the North America map area.");
        }
        ui.add_space(2.);
        draft.type_picker(ui);
        if draft.marker.home
            && self
                .settings
                .markers
                .iter()
                .any(|m| m.home && m.id != draft.marker.id)
        {
            ui.label(
                RichText::new("Your previous Home will stay in Saved places.")
                    .size(13.)
                    .color(SECONDARY),
            );
        }
        let hint = draft.suggested_name();
        let m = &mut draft.marker;
        let caption = ui
            .horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 18.;
                let label = ui.label(RichText::new("Place name").size(14.).color(SECONDARY));
                if dirty {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Unsaved changes")
                                .color(glacier::ACCENT)
                                .size(13.),
                        );
                    });
                }
                label
            })
            .inner;
        let name_id = egui::Id::new(("lean-place-name", &m.id));
        let focused = ui.memory(|mem| mem.has_focus(name_id));
        let name = ui
            .add(
                egui::TextEdit::singleline(&mut m.name)
                    .id(name_id)
                    .font(FontId::proportional(16.))
                    .desired_width(ui.available_width())
                    .frame(input_frame(focused))
                    .hint_text(hint),
            )
            .labelled_by(caption.id);
        ui::a11y::record_target(&name, "Place name");
        radius(ui, m, metric);
        if m.alert_radius_mi == 0.0 {
            ui.label(
                RichText::new("Only the point itself is watched.")
                    .color(SECONDARY)
                    .size(13.),
            );
        }
        ui.add_space(2.);
        let label = if draft.origin == Origin::Saved {
            "Save changes"
        } else {
            "Save place"
        };
        let save = ui
            .add_enabled_ui(valid_point([m.lon, m.lat]), |ui| {
                ui.add_sized([ui.available_width(), 46.], primary(label))
                    .named(label)
                    .clicked()
            })
            .inner;
        let mut remove = false;
        #[cfg(target_arch = "wasm32")]
        if let Some(i) = idx {
            ui.add_enabled_ui(!dirty, |ui| {
                ui::marker_window::web_push_button(ui, &self.settings.markers[i])
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            let arrow = if draft.advanced {
                ph::CARET_DOWN
            } else {
                ph::CARET_RIGHT
            };
            if ui
                .add(Button::new((arrow, "Advanced")).frame_when_inactive(false))
                .named_toggle("Advanced place settings", draft.advanced)
                .clicked()
            {
                draft.advanced = !draft.advanced;
            }
            if draft.origin == Origin::Saved {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let red = Color32::from_rgb(255, 162, 161);
                    remove = ui
                        .add(
                            Button::new((
                                RichText::new(ph::TRASH).color(red),
                                RichText::new("Remove").color(red),
                            ))
                            .frame_when_inactive(false),
                        )
                        .named("Remove place")
                        .clicked();
                });
            }
        });
        if draft.advanced {
            ui.columns(2, |cols| {
                for (ui, (text, val, a)) in cols.iter_mut().zip([
                    ("Latitude", &mut m.lat, 90.),
                    ("Longitude", &mut m.lon, 180.),
                ]) {
                    let cap = ui.label(text);
                    ui.add_sized(
                        [ui.available_width(), 44.],
                        egui::DragValue::new(val)
                            .range(-a..=a)
                            .speed(0.001)
                            .max_decimals(6),
                    )
                    .labelled_by(cap.id);
                }
            });
            let caption = ui.label("Video stream URL");
            ui.add(
                egui::TextEdit::singleline(&mut m.video_url)
                    .desired_width(ui.available_width())
                    .frame(input_frame(false))
                    .hint_text("Optional HLS or MJPEG URL"),
            )
            .labelled_by(caption.id);
            #[cfg(not(target_arch = "wasm32"))]
            if idx.is_some()
                && ui
                    .add_enabled(!dirty, Button::new("Upload custom icon…"))
                    .clicked()
            {
                crate::dialog::request_open(crate::dialog::ImportKind::MarkerIcon, m.id.clone());
                self.lean_warnings.draft = None;
                return false;
            }
        }
        if let Some(index) = idx.filter(|_| remove) {
            let marker = self.settings.markers.remove(index);
            self.settings.forecast_reminders.remove(&marker.id);
            if matches!(&self.lean_warnings.choice,Some(LocationChoice::Saved(id)) if *id==marker.id)
            {
                self.set_lean_location(None);
            }
            self.lean_warnings.draft = None;
            self.lean_warnings.last_check = None;
            self.push_undo(UndoEntry::Marker { marker, index });
            self.record_interaction("delete_marker");
            self.save_place_settings();
            return false;
        }
        if save {
            let Some(i) = draft.save(&mut self.settings.markers) else {
                return false;
            };
            let saved = &self.settings.markers[i];
            let id = saved.id.clone();
            let already_here = draft.origin == Origin::Map
                || self
                    .lean_warnings
                    .place
                    .as_ref()
                    .is_some_and(|p| p.point == [saved.lon, saved.lat]);
            let draft_origin = draft.origin;
            self.lean_warnings.draft = None;
            self.lean_warnings.last_check = None;
            self.save_place_settings();
            if draft_origin != Origin::Saved {
                if already_here {
                    self.set_lean_location(Some(LocationChoice::Saved(id)));
                    self.lean_warnings.query.clear();
                    self.lean_warnings.results = None;
                } else if on_map {
                    let street = draft_origin == Origin::Search
                        && wxdata::geocode::is_street_address(&self.lean_warnings.query);
                    self.show_lean_location_at(LocationChoice::Saved(id), ctx, street);
                }
            }
            return true;
        }
        if view || forecast {
            let place = idx
                .map(|i| &self.settings.markers[i])
                .unwrap_or(&draft.marker);
            let (lon, lat) = (place.lon, place.lat);
            if view {
                if let Some(i) = idx {
                    self.show_lean_location(
                        LocationChoice::Saved(self.settings.markers[i].id.clone()),
                        ctx,
                    );
                } else {
                    let zoom = if draft.origin == Origin::Search { 14. } else { 9. };
                    self.center_lean_location(lon, lat, zoom);
                }
            } else {
                self.fetch_point_forecast(ctx, lon, lat);
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_home_is_explicit_and_keeps_the_previous_place() {
        let mut places = Vec::new();
        let mut original = PlaceDraft::new("Cabin", [-95.9, 36.1], Origin::Map);
        original.select("home");
        original.marker.alert_radius_mi = 10.;
        original.save(&mut places).unwrap();
        let mut second = PlaceDraft::new("Main St", [-97.1, 35.3], Origin::Search);
        second.select("work");
        second.save(&mut places).unwrap();
        let id = places[1].id.clone();
        let mut draft = PlaceDraft::edit(&places[1]);
        draft.select("home");
        draft.marker.alert_radius_mi = 50.;
        assert!(places[0].home);
        assert_eq!(places[1].icon.as_deref(), Some("builtin:work"));
        places.reverse();
        assert_eq!(draft.save(&mut places), Some(0));
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].id, id);
        assert!(places[0].home);
        assert_eq!(places[0].alert_radius_mi, 50.);
        assert!(!places[1].home);
        assert_eq!(places[1].name, "Cabin");
        assert_eq!(places[1].icon.as_deref(), Some("builtin:place"));
        assert_eq!(places[1].alert_radius_mi, 10.);
        places.remove(0);
        assert_eq!(draft.save(&mut places), None);
        assert_eq!(places.len(), 1);
    }

    #[test]
    fn pin_defaults_are_distinguishable_and_invalid_edits_never_replace_a_place() {
        let mut places = Vec::new();
        for point in [[-97., 34.], [-98., 35.]] {
            PlaceDraft::new("", point, Origin::Map)
                .save(&mut places)
                .unwrap();
        }
        assert_ne!(places[0].name, places[1].name);
        let mut draft = PlaceDraft::edit(&places[0]);
        draft.select("home");
        draft.marker.lat = f64::NAN;
        assert_eq!(draft.save(&mut places), None);
        assert_eq!(places[0].lat, 34.);
        assert!(!places[0].home);
    }
}
