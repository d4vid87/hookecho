//! Search the same product registry as the workbench. Build only while browsing.
use super::*;
use crate::app::{commands::radar_favorite_id, OverlayToggle as O, PaletteAction as A};
use crate::tiles::BasemapStyle as Base;

#[derive(Default)]
pub(super) struct Catalog {
    query: String,
    tab: u8,
}
#[derive(Clone, Copy)]
enum Source {
    Group(Layer),
    Product(A),
    Canada(Base),
}

fn matches(query: &str, words: &str) -> bool {
    let haystack = words.to_lowercase();
    query
        .split_whitespace()
        .all(|word| haystack.contains(&word.to_lowercase()))
}

impl HookEchoApp {
    pub(in crate::app) fn browse_layers(&mut self, tab:u8) {
        self.inspect_weather_layer(Layer::Storm);
        self.weather_layers.catalog = Catalog{tab,query:String::new()};
    }
    pub(in crate::app) fn open_layer_controls(&mut self, ctx:&egui::Context, layer:Layer) {
        if layer==Layer::Storm && !self.layer_local_radar(){self.open_lean_radar(ctx);}
        if layer==Layer::Obs && self.almanac_active() {
            self.weather_layers.almanac_obs=true;
        } else {
            layer.set(self.layer_prefs_mut(),true);
        }
        if layer==Layer::Tropical{self.sync_layers_tropical();}
        self.weather_layers.catalog=Catalog::default();
        self.inspect_weather_layer(layer);
    }

    pub(super) fn layer_catalog(&mut self, ui: &mut Ui) -> bool {
        let state = &mut self.weather_layers.catalog;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 82.).max(95.);
            let r = ui
                .add(
                    egui::TextEdit::singleline(&mut state.query)
                        .hint_text("Search layers and products")
                        .desired_width(width)
                        .char_limit(64),
                )
                .named("Search layers");
            if r.changed() && state.tab == 0 {
                state.tab = 1;
            }
            let action = if state.tab == 0 { "Browse" } else { "Done" };
            if ui.button(action).named(action).clicked() {
                if state.tab == 0 {
                    state.tab = 1;
                } else {
                    *state = Catalog::default();
                }
            }
        });
        if state.tab == 0 {
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [(1, "All"), (2, "Favorites"), (3, "Active")] {
                ui.selectable_value(&mut state.tab, i, label).named(label);
            }
        });
        let tab = state.tab;
        let q = state.query.clone();
        if tab == 3
            && !self.settings.grid_order.is_empty()
            && ui.button("Reset grid order").clicked()
        {
            self.settings.grid_order.clear();
            self.request_settings_save();
        }
        let mut items = Vec::new();
        for (l, name, tags) in [
            (Layer::Storm, "Storms in view", "tracks cells hail arrival"),
            (
                Layer::Obs,
                "Surface stations",
                "metar wind observations temperature",
            ),
            (Layer::Sat, "Satellite", "goes infrared visible water vapor"),
            (
                Layer::Models,
                "Models",
                "forecast hrrr rrfs gfs ecmwf gefs eps precipitation temperature reflectivity",
            ),
            (Layer::Cameras, "Cameras", "traffic chasers webcams"),
            (Layer::Tropical, "Tropical", "hurricane cone surge"),
        ] {
            if matches(&q, &format!("{name} {tags}")) {
                let on = if l == Layer::Obs {
                    self.layer_obs_on()
                } else {
                    l.enabled(self.layer_prefs())
                };
                items.push((
                    format!("group.{l:?}"),
                    name.to_string(),
                    on,
                    Source::Group(l),
                ));
            }
        }
        for (base, name) in [
            (Base::EcccRadarRain, "Canada · ECCC rain radar"),
            (Base::EcccRadarSnow, "Canada · ECCC snow radar"),
        ] {
            if matches(&q, name) {
                items.push((
                    format!("map.{base:?}"),
                    name.into(),
                    self.views[self.active].basemap == base,
                    Source::Canada(base),
                ));
            }
        }
        for row in self.palette_entries().iter() {
            let (key, tags) = match row.action {
                A::SetMoment(m, srv) => (radar_favorite_id(m, srv), format!("{m:?}")),
                A::ToggleField(f) => (
                    f.stable_id().to_string(),
                    f.descriptor()
                        .map(|d| {
                            format!(
                                "{} {} {}",
                                d.short_name,
                                d.source,
                                d.search_aliases.join(" ")
                            )
                        })
                        .unwrap_or_default(),
                ),
                A::ToggleOverlay(
                    t @ (O::Fires
                    | O::Gauges
                    | O::Aqi
                    | O::GlmLightning
                    | O::StormReports
                    | O::ProbSevere
                    | O::Fronts
                    | O::Strikes
                    | O::Watches
                    | O::Mds
                    | O::Alerts
                    | O::RadarSites
                    | O::RangeRings),
                ) => (format!("overlay.{}", t.slug()), format!("{t:?}")),
                _ => continue,
            };
            if matches(
                &q,
                &format!("{} {} {} {tags} {key}", row.category, row.label, row.desc),
            ) {
                items.push((
                    key,
                    row.label.clone(),
                    row.on.unwrap_or(false),
                    Source::Product(row.action),
                ));
            }
        }
        let favorites = &self.settings.favorite_fields;
        items.retain(|(key, _, on, _)| match tab {
            2 => favorites.contains(key),
            3 => *on,
            _ => true,
        });
        items.sort_by_key(|(key, ..)| {
            favorites
                .iter()
                .position(|k| k == key)
                .unwrap_or(usize::MAX)
        });
        if items.is_empty() {
            fs::caption(
                ui,
                match tab {
                    2 => "Star a layer in All to keep it here.",
                    _ => "No matching layers.",
                },
            );
        }
        let mut clicked = None;
        for (key, label, on, src) in items {
            ui.push_id(&key, |ui| {
                let fav = self.settings.favorite_fields.iter().position(|k| k == &key);
                ui.horizontal(|ui| {
                    if ui
                        .add_sized(
                            [34., 38.],
                            egui::Button::selectable(fav.is_some(), ph::STAR),
                        )
                        .named(&format!("Favorite {label}"))
                        .clicked()
                    {
                        self.settings.toggle_favorite_field(&key);
                        self.request_settings_save();
                    }
                    if let Some(i) = fav.filter(|i| tab == 2 && *i > 0) {
                        if ui
                            .button(ph::ARROW_UP)
                            .named(&format!("Move {label} up"))
                            .clicked()
                            && i < self.settings.favorite_fields.len()
                        {
                            self.settings.favorite_fields.swap(i, i - 1);
                            self.request_settings_save();
                        }
                    }
                    if ui
                        .add_sized(
                            [ui.available_width(), 38.],
                            egui::Button::selectable(on, &label).wrap(),
                        )
                        .named(&label)
                        .clicked()
                    {
                        clicked = Some((src, on));
                    }
                });
                if on {
                    if let Source::Product(A::ToggleField(f)) = src {
                        let stamp = self
                            .field_state(self.active, f)
                            .and_then(|s| s.metadata.as_ref())
                            .map(|(_, d)| d.valid_time);
                        let status = if let Some(t) = stamp {
                            format!(
                                "{} UTC · {}",
                                t.format("%b %d %H:%M"),
                                if self.field_aligned(self.active, f) {
                                    "aligned"
                                } else {
                                    "outside frame"
                                }
                            )
                        } else {
                            "Awaiting data".to_owned()
                        };
                        fs::caption(ui, &status);
                        if !self.lean_national_active() {
                            if tab == 3
                                && ui
                                    .small_button("Bring forward")
                                    .on_hover_text("Raise within this group of weather grids")
                                    .clicked()
                            {
                                self.settings.grid_order.retain(|s| s != f.slug());
                                self.settings.grid_order.push(f.slug().to_string());
                                self.request_settings_save();
                            }
                            let mut alpha =
                                self.settings.field_opacity.get(&f).copied().unwrap_or(1.) * 100.;
                            if ui
                                .add(
                                    egui::Slider::new(&mut alpha, 0.0..=100.)
                                        .suffix("%")
                                        .text("Opacity"),
                                )
                                .changed()
                            {
                                self.settings.field_opacity.insert(f, alpha / 100.);
                                self.request_settings_save();
                            }
                        }
                    }
                }
            });
        }
        if let Some((source, on)) = clicked {
            match source {
                Source::Product(a) => {
                    if matches!(a, A::ToggleField(..)) && self.lean_national_active() {
                        self.open_lean_radar(ui.ctx());
                        if on {
                            return true;
                        }
                    }
                    if matches!(a, A::SetMoment(..)) {
                        if self.worldwide_view() {
                            self.return_to_radar(ui.ctx());
                        }
                        if self.lean_national_active() {
                            self.open_lean_radar(ui.ctx());
                        }
                        self.views[self.active].show_radar = true;
                    }
                    self.apply_palette(a, ui.ctx());
                }
                Source::Group(l) => {
                    if l == Layer::Storm && !self.layer_local_radar() {
                        self.open_lean_radar(ui.ctx());
                    }
                    if l == Layer::Obs && self.almanac_active() {
                        self.weather_layers.almanac_obs = !on;
                    } else {
                        l.set(self.layer_prefs_mut(), !on);
                    }
                    if l == Layer::Tropical {
                        self.sync_layers_tropical();
                    }
                    if !on {
                        self.weather_layers.catalog = Catalog::default();
                        self.inspect_weather_layer(l);
                    }
                }
                Source::Canada(base) => {
                    if on {
                        self.return_to_radar(ui.ctx());
                    } else {
                        if !self.worldwide_view() {
                            self.open_worldwide_radar(ui.ctx());
                            self.drawer.resume();
                        }
                        crate::app::clear_worldwide_auto_source(ui.ctx(), self.active);
                        self.select_worldwide_source(base);
                        self.views[self.active].camera =
                            crate::render::mercator::Camera::at_lonlat(-96., 55., 4.);
                    }
                }
            }
        }
        true
    }
}

#[test]
fn search_accepts_unordered_aliases() {
    assert!(matches("  RAIN mrms ", "MRMS hourly rain"));
    assert!(!matches("snow forecast", "observed snow"));
}
