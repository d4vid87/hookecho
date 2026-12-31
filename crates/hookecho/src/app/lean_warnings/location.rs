//! Search, saved places and appearance share one sheet in the lightweight viewer.
#[path = "editor.rs"]
mod editor;
use super::*;
use crate::theme::glacier;
pub(super) use editor::{Origin, PlaceDraft};
use egui::{vec2, Button, Color32, FontId, Frame, RichText, Stroke, Ui};
use egui_phosphor::regular as ph;

const SECONDARY: Color32 = Color32::from_rgb(181, 201, 219);
const BORDER: Color32 = Color32::from_rgb(61, 83, 100);
const PANEL: Color32 = Color32::BLACK;
const FIELD: &str = "Business, U.S. address, city or ZIP code";

fn icon(glyph: &str) -> RichText {
    RichText::new(glyph).size(19.0).color(glacier::ACCENT)
}

fn input_frame(focused: bool) -> Frame {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 13))
        .stroke(Stroke::new(
            1.,
            if focused { glacier::ACCENT } else { BORDER },
        ))
        .fill(Color32::BLACK)
        .corner_radius(9)
}

fn chip(label: &str, selected: bool) -> Button<'_> {
    Button::new(RichText::new(label).size(14.).color(if selected {
        glacier::ACCENT
    } else {
        SECONDARY
    }))
    .fill(if selected {
        glacier::SELECTED
    } else {
        Color32::BLACK
    })
    .stroke(Stroke::new(
        1.,
        if selected {
            glacier::ACCENT
        } else {
            Color32::from_rgb(47, 65, 80)
        },
    ))
    .corner_radius(8)
}

fn action(glyph: &str, label: &str, w: f32) -> Button<'static> {
    Button::new((
        icon(glyph),
        RichText::new(label).size(if w < 160. { 13. } else { 14. }),
    ))
    .gap(6.)
    .min_size(vec2(w, 46.))
    .corner_radius(9)
    .wrap()
}

fn primary(label: &str) -> Button<'static> {
    Button::new(
        RichText::new(label)
            .size(15.)
            .strong()
            .color(glacier::ON_ACCENT),
    )
    .fill(glacier::ACCENT)
    .stroke(Stroke::NONE)
    .corner_radius(9)
}

fn header(ui: &mut Ui, state: &mut LeanWarnings) -> bool {
    ui.horizontal(|ui| {
        if (state.draft.is_some() || state.show_styles)
            && ui
                .add(glacier::header_button(ph::CARET_LEFT))
                .named("Back to locations")
                .clicked()
        {
            state.draft = None;
            state.show_styles = false;
        }
        let title = if let Some(draft) = &state.draft {
            draft.title()
        } else if state.show_styles {
            "Map style"
        } else {
            "Places"
        };
        ui.heading(RichText::new(title).size(19.).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = ui
                .add(glacier::header_button(ph::X))
                .named("Done")
                .clicked();
            if state.draft.is_none()
                && !state.show_styles
                && ui
                    .add(
                        Button::new((icon(ph::SWATCHES), "Map style"))
                            .gap(6.)
                            .corner_radius(9)
                            .frame_when_inactive(false),
                    )
                    .named("Place map style")
                    .clicked()
            {
                state.locating = None;
                state.show_styles = true;
            }
            close
        })
        .inner
    })
    .inner
}

fn search_bar(ui: &mut Ui, state: &mut LeanWarnings) -> bool {
    let label = ui.label(RichText::new(FIELD).size(14.0).color(SECONDARY));
    let wide = ui.available_width() >= 380.0;
    let button_width = if wide { 96.0 } else { 48.0 };
    ui.horizontal(|ui| {
        let id = ui.make_persistent_id("location_text");
        let focused = ui.memory(|m| m.has_focus(id));
        let frame = input_frame(focused);
        let edit = egui::TextEdit::singleline(&mut state.query)
            .id(id)
            .desired_width(ui.available_width() - button_width - ui.spacing().item_spacing.x)
            .font(FontId::proportional(16.0))
            .frame(frame)
            .hint_text(
                RichText::new(if wide {
                    "e.g. Central Library, Dallas, TX"
                } else {
                    "e.g. Dallas, TX"
                })
                .color(SECONDARY),
            );
        let response = ui.add(edit).labelled_by(label.id);
        if state.focus_search && !ui.is_sizing_pass() {
            state.focus_search = false;
            if ui.ctx().content_rect().width() >= 720.0 {
                response.request_focus();
            }
        }
        ui::a11y::record_target(&response, FIELD);
        if response.changed() {
            // A late reply for a previous query cannot populate the edited search.
            state.search = None;
            state.results = None;
            state.locating = None;
            state.location_unavailable = false;
        }
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let ready = state.search.is_none() && !state.query.trim().is_empty();
        let ink = glacier::ON_ACCENT;
        let glyph = RichText::new(ph::MAGNIFYING_GLASS).size(20.0).color(ink);
        let button = if wide {
            Button::new((
                glyph,
                RichText::new("Search").size(15.0).strong().color(ink),
            ))
        } else {
            Button::new(glyph)
        };
        let submit = ui
            .add_enabled(
                ready,
                button
                    .min_size(vec2(button_width, response.rect.height().max(44.0)))
                    .corner_radius(10)
                    .fill(glacier::ACCENT)
                    .stroke(Stroke::NONE),
            )
            .named("Find place");
        ready && (enter || submit.clicked())
    })
    .inner
}

fn forecast_button(ui: &mut Ui, name: &str) -> bool {
    let button = egui::Button::new(
        RichText::new("Forecast")
            .strong()
            .size(13.)
            .color(glacier::ACCENT),
    )
    .fill(glacier::TINT)
    .stroke(Stroke::new(1., glacier::EDGE))
    .min_size(vec2(76., 44.))
    .corner_radius(9);
    ui.add(button)
        .named(&format!("Forecast for {name}"))
        .clicked()
}

fn result_row(ui: &mut Ui, address: &str, suggested: bool) -> (bool, bool, bool) {
    let mut text = egui::text::LayoutJob::default();
    let (title, region) = address.split_once(',').unwrap_or((address, ""));
    text.append(
        title,
        0.0,
        egui::TextFormat::simple(FontId::proportional(16.0), Color32::WHITE),
    );
    if !region.is_empty() {
        text.append(
            &format!("\n{}", region.trim()),
            0.0,
            egui::TextFormat::simple(FontId::proportional(13.0), SECONDARY),
        );
    }
    ui.horizontal(|ui| {
        let save_width = if ui.available_width() >= 400.0 {
            80.0
        } else {
            46.0
        };
        let width = if suggested {
            ui.available_width()
        } else {
            ui.available_width() - save_width - 80. - 2. * ui.spacing().item_spacing.x
        };
        ui.spacing_mut().button_padding = vec2(10.0, 8.0);
        // Reserve both icons and the bookmark before laying out long place names.
        text.wrap.max_width = (width - 84.0).max(48.0);
        let galley = ui.painter().layout_job(text);
        let height = (galley.size().y + 20.0).max(58.0);
        let row = Button::new((icon(ph::MAP_PIN), egui::WidgetText::from(galley)))
            .right_text(icon(ph::CARET_RIGHT))
            .wrap()
            .corner_radius(9);
        let selected = ui
            .add_sized(vec2(width, height), row)
            .named(address)
            .clicked();
        // Confirm a spelling change on the map before offering "Save place".
        if suggested {
            return (selected, false, false);
        }
        let forecast = forecast_button(ui, address);
        let save = if save_width > 46.0 {
            Button::new((icon(ph::BOOKMARK_SIMPLE), "Save"))
        } else {
            Button::new(icon(ph::BOOKMARK_SIMPLE))
        };
        let saved = ui
            .add(save.min_size(vec2(save_width, 48.0)).corner_radius(9))
            .named(&format!("Save {address}"))
            .clicked();
        (selected, saved, forecast)
    })
    .inner
}

impl HookEchoApp {
    pub(in crate::app) fn save_place_settings(&mut self) {
        #[cfg(target_os = "android")]
        if self.settings.background_alerts
            && self.settings.markers.is_empty()
            && self.settings.alert_polygons.is_empty()
        {
            self.settings.background_alerts = false;
            crate::platform::set_background_alerts(false);
        }
        self.settings_checked = None;
        self.marker_window.briefings_at = None;
        self.lean_warnings.point_status = None;
        self.request_settings_save();
    }

    pub(super) fn lean_location_dialog(&mut self, ctx: &egui::Context) {
        if !self.lean_warnings.location_open {
            return;
        }
        #[cfg(target_os = "android")]
        {
            if crate::platform::take_back_pressed() {
                let s = &mut self.lean_warnings;
                if s.draft.take().is_none() && !s.show_styles {
                    s.location_open = false;
                    s.locating = None;
                    s.search = None;
                }
                s.show_styles = false;
            }
            crate::platform::set_back_consumed(self.lean_warnings.location_open);
            if !self.lean_warnings.location_open {
                return;
            }
        }
        let screen = ctx.content_rect();
        let side = screen.width() >= 1000.;
        let id = egui::Id::new("lightweight_location");
        let area = egui::Modal::default_area(id);
        let area = if side {
            area.anchor(egui::Align2::RIGHT_CENTER, vec2(-12., 0.))
        } else {
            area
        };
        let frame = Frame::new()
            .inner_margin(glacier::PANEL_PADDING)
            .corner_radius(16)
            .fill(PANEL)
            .stroke(Stroke::new(1., BORDER))
            .shadow(ctx.global_style().visuals.window_shadow);
        let room =
            screen.size() - frame.total_margin().sum() - egui::Vec2::splat(2. * glacier::GAP);
        let modal = egui::Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if side { 35 } else { 98 }))
            .show(ctx, |ui| {
                ui.set_width(room.x.clamp(180., 440.));
                let height = room.y.max(112.);
                ui.set_max_height(height);
                ui.spacing_mut().interact_size.y = glacier::TARGET;
                ui.spacing_mut().item_spacing = egui::Vec2::splat(glacier::GAP);
                glacier::apply(ui);
                let top = ui.cursor().top();
                let close = header(ui, &mut self.lean_warnings);
                ui.separator();
                let header_height = ui.cursor().top() - top;
                let editing = self.lean_warnings.draft.is_some();
                let style = self.lean_warnings.show_styles;
                let body = egui::ScrollArea::vertical()
                    .id_salt((editing, style))
                    .auto_shrink([false, true])
                    .max_height((height - header_height).max(42.))
                    .show(ui, |ui| {
                        if editing {
                            self.lean_edit_location(ui, ctx)
                        } else if style {
                            ui.label(
                                RichText::new("Choose a look for Home, Work and custom places.")
                                    .color(SECONDARY)
                                    .size(14.),
                            );
                            self.place_style_picker(ui);
                            false
                        } else {
                            self.lean_find_location(ui, ctx)
                        }
                    });
                close || body.inner
            });
        if modal.inner || modal.should_close() {
            let state = &mut self.lean_warnings;
            state.location_open = false;
            state.locating = None;
            state.search = None;
            state.draft = None;
            state.show_styles = false;
        }
        self.mobile_occlusion.push(modal.response.rect);
    }

    fn place_coverage(&mut self, ui: &mut Ui, place: &Place) {
        let state = &self.lean_warnings;
        let marker = self.settings.markers.iter().find(|m| match &state.choice {
            Some(LocationChoice::Saved(id)) => &m.id == id,
            None => state.device_fix.is_none() && m.home,
            _ => false,
        });
        let [lon, lat] = place.point;
        let (level, label) = self.forecast_warning_status((lon,lat), marker.map_or(0., |m| m.alert_radius_mi));
        let color = if level > 0 { Color32::from_rgb(255,211,143) } else { SECONDARY };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            ui.label(
                RichText::new(format!("{}  {}", ph::MAP_PIN, place.label))
                    .size(15.)
                    .strong(),
            );
            ui.label(RichText::new(label).size(13.).color(color));
        });
    }

    #[cfg(target_os = "android")]
    fn watch_notifications(&mut self, ui: &mut Ui) {
        use crate::platform;
        use std::time::{Duration, Instant};

        let count = self.settings.markers.len() + self.settings.alert_polygons.len();
        let enabled = self.settings.background_alerts;
        let id = ui.make_persistent_id("notification health");
        // Android permission may change outside the app. Poll only while the sheet
        // is visible and the user has opted in.
        let health = if enabled {
            let interval = Duration::from_secs(1);
            ui.ctx().request_repaint_after(interval);
            let cached = ui.data(|d| d.get_temp::<(Instant, Option<platform::AlertHealth>)>(id));
            cached.filter(|(at, _)| at.elapsed() < interval).unwrap_or_else(|| {
                let value = (Instant::now(), platform::alert_health());
                ui.data_mut(|d| d.insert_temp(id, value.clone()));
                value
            }).1
        } else {
            None
        };
        let ready = health.as_ref().is_some_and(|h| h.enabled && h.notifications);
        let status = match (enabled, ready, health.is_some()) {
            (false, _, _) => "Off",
            (_, true, _) => "On",
            (_, _, true) => "Blocked",
            _ => "Unknown",
        };
        ui.separator();
        if ui.add(action(ph::BELL, "Push notifications  ›", ui.available_width())
            .fill(glacier::SELECTED)
            .stroke(Stroke::new(1., glacier::ACCENT)))
            .named("Push notifications").clicked()
        {
            platform::open_watch_push();
        }
        ui.label(RichText::new("Get warnings even with HookEcho closed.").size(13.).color(SECONDARY));
        let toggle = action(ph::CLOCK, &format!("On-device checks   ·   {status}"), ui.available_width())
            .fill(if ready { glacier::SELECTED } else { PANEL })
            .stroke(Stroke::new(1., if ready { glacier::ACCENT } else { BORDER }));
        if ui.add_enabled(count > 0 || enabled, toggle)
            .named_toggle("On-device checks", enabled)
            .clicked()
        {
            self.settings.background_alerts = !enabled;
            platform::set_background_alerts(!enabled);
            self.request_settings_save();
            ui.data_mut(|d| d.remove::<(Instant, Option<platform::AlertHealth>)>(id));
            ui.ctx().request_repaint();
            return;
        }
        let hint = |ui: &mut Ui, text: &str| {
            ui.label(RichText::new(text).size(13.).color(SECONDARY));
        };
        if !enabled {
            hint(ui, if count == 0 {
                "Save a place to get warnings in its watch radius."
            } else {
                "Optional local polling. Using both methods can produce duplicate alerts."
            });
            return;
        }

        if let Some(h) = health.as_ref().filter(|_| ready) {
            let last = match h.since_poll {
                _ if h.incomplete => "Latest check incomplete".into(),
                None => "Waiting for first check".into(),
                Some(age) if age.as_secs() < 60 => "Checked just now".into(),
                Some(age) => format!("Last check {} min ago", age.as_secs() / 60),
            };
            let areas = if count == 1 { "1 saved area".into() } else { format!("{count} saved areas") };
            hint(ui, &format!("{areas}  ·  {last}"));
            let mut watches = h.watches;
            if ui.checkbox(&mut watches, "Also notify for watches")
                .named_toggle("Also notify for watches", h.watches).changed()
            {
                platform::toggle_watches();
                ui.data_mut(|d| d.remove::<(Instant, Option<platform::AlertHealth>)>(id));
            }
        } else if health.is_none() {
            hint(ui, "Could not read notification status.");
        } else {
            hint(ui, "Notifications blocked. Allow HookEcho and the Warnings channel in Android settings.");
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
            if ui.add_enabled(ready, chip("Send test", false).min_size(vec2(width, 44.)))
                .named("Send test notification").clicked()
            {
                platform::test_notification();
            }
            if ui.add(chip("Android settings", false).min_size(vec2(width, 44.)))
                .named("Android notification settings").clicked()
            {
                platform::open_notification_settings();
            }
        });
    }

    fn lean_find_location(&mut self, ui: &mut Ui, ctx: &egui::Context) -> bool {
        if search_bar(ui, &mut self.lean_warnings) {
            self.lean_warnings.location_unavailable = false;
            self.lean_warnings.results = None;
            self.lean_warnings.locating = None;
            let query = self.lean_warnings.query.trim().to_owned();
            let http = self.http.clone();
            let ctx = ctx.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            self.lean_warnings.search = Some(rx);
            self.spawner.spawn(async move {
                let _ = tx.send(wxdata::geocode::search_choices(&http, &query).await);
                ctx.request_repaint();
            });
        }
        let mut selected = None;
        let mut forecast = None;
        let mut save = None;
        if self.lean_warnings.search.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Searching…");
            });
        } else if let Some(results) = &self.lean_warnings.results {
            match results {
                Ok(choices) => {
                    if choices.suggested {
                        let prompt = ui.label(
                            RichText::new("Did you mean?")
                                .strong()
                                .color(glacier::ACCENT),
                        );
                        ui::a11y::record_target(&prompt, "Did you mean?");
                        ui.label(
                            RichText::new("Check the street spelling before selecting a location.")
                                .size(13.0)
                                .color(SECONDARY),
                        );
                    } else {
                        ui.label(
                            RichText::new("Select a match to center the map")
                                .color(glacier::ACCENT),
                        );
                    }
                    for (label, address, lat, lon) in &choices.results {
                        let (view, bookmark, weather) = result_row(ui, address, choices.suggested);
                        let place = || Place {
                            label: label.clone(),
                            point: [*lon, *lat],
                        };
                        if view {
                            selected = Some(LocationChoice::Search(place()));
                        }
                        if weather {
                            forecast = Some((place(), None));
                        }
                        if bookmark {
                            save = Some(place());
                        }
                    }
                }
                Err(error) => {
                    ui.colored_label(Color32::from_rgb(255, 211, 143), error);
                }
            }
        }

        ui.horizontal(|ui| {
            let w = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            if w < 150. {
                ui.spacing_mut().button_padding.x = 4.;
            }
            let locate = action(ph::CROSSHAIR, "Use my location", w)
                .fill(glacier::TINT)
                .stroke(Stroke::new(1., glacier::EDGE));
            if ui
                .add_enabled(self.lean_warnings.locating.is_none(), locate)
                .named("Use my location")
                .clicked()
            {
                self.lean_warnings.search = None;
                self.lean_warnings.results = None;
                self.request_lean_fix();
                ctx.request_repaint();
            }
            let (x, y) = self.views[self.active].camera.center;
            let (lon, lat) = world_to_lonlat(x.rem_euclid(1.), y);
            if ui
                .add_enabled(
                    valid_point([lon, lat]),
                    action(ph::MAP_PIN_PLUS, "Pin map center", w),
                )
                .named("Pin map center")
                .clicked()
            {
                self.lean_warnings.draft = Some(PlaceDraft::new("", [lon, lat], Origin::Map));
                self.lean_warnings.locating = None;
            }
        });
        if self.lean_warnings.location_unavailable {
            ui.colored_label(
                SECONDARY,
                "Location unavailable. Allow location access or search above.",
            );
        } else if self.lean_warnings.locating.is_some() {
            ui.colored_label(SECONDARY, "Waiting for device location…");
        }

        #[cfg(target_os = "android")]
        self.watch_notifications(ui);

        // The warning check also follows a device fix or Home without an explicit selection.
        if let Some(place) = self.lean_warnings.place.clone() {
            ui.separator();
            self.place_coverage(ui, &place);
            if !self
                .settings
                .markers
                .iter()
                .any(|m| [m.lon, m.lat] == place.point)
                && forecast_button(ui, &place.label)
            {
                forecast = Some((place.clone(), None));
            }
        }
        if let Some(place) = self
            .lean_warnings
            .choice
            .as_ref()
            .and_then(|choice| choice.place(&self.settings.markers))
        {
            let mut clear = false;
            ui.horizontal_wrapped(|ui| {
                if matches!(self.lean_warnings.choice, Some(LocationChoice::Search(_)))
                    && ui
                        .button((ph::BOOKMARK_SIMPLE, "Save place"))
                        .named("Save place")
                        .clicked()
                {
                    save = Some(place.clone());
                }
                clear = ui
                    .button("Clear location")
                    .named("Clear location")
                    .clicked();
            });
            if clear {
                self.set_lean_location(None);
                let state = &mut self.lean_warnings;
                state.place = None;
                state.query.clear();
                state.search = None;
                state.results = None;
                state.covering.clear();
                state.nearby = None;
                state.selected = None;
                ctx.request_repaint();
                return true;
            }
        }

        if let Some(place) = save.filter(|p| valid_point(p.point)) {
            self.lean_warnings.locating = None;
            self.lean_warnings.draft =
                Some(PlaceDraft::new(&place.label, place.point, Origin::Search));
        }
        if matches!(
            self.undo_history.back(),
            Some((UndoEntry::Marker { .. }, _))
        ) && ui.button("Undo remove").named("Undo remove").clicked()
        {
            self.undo_workspace_action(ctx);
            self.save_place_settings();
            self.lean_warnings.last_check = None;
        }
        ui.add_space(3.);
        ui.separator();
        if self.settings.markers.is_empty() {
            ui.label(RichText::new("Save your first place").size(16.).strong());
            ui.label(
                RichText::new(
                    "Search or pin the map center. Each saved place gets its own watch radius.",
                )
                .size(14.)
                .color(SECONDARY),
            );
        } else {
            ui.label(RichText::new("Saved places").size(16.).strong());
        }
        let metric = self.metric();
        let mut changed = false;
        let order = &mut self.lean_warnings.saved_order;
        let briefings = &self.marker_window.briefings;
        let mut positions: Vec<_> = self
            .settings
            .markers
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.home, m.id.clone()))
            .collect();
        positions.sort_by_key(|(_, home, id)| {
            (
                order.iter().position(|v| v == id).unwrap_or(usize::MAX),
                briefings.get(id).is_none_or(|b| b.alerts.is_empty()),
                !*home,
            )
        });
        if order.is_empty() && !briefings.is_empty() {
            *order = positions.iter().map(|p| p.2.clone()).collect();
        }
        let sound = self.settings.alert_sound && !self.settings.mute_alerts && self.settings.alert_volume > 0.;
        ui.small("Warnings count when a polygon touches your circle.");
        let label = if sound { "In-app sound on" } else { "In-app sound off" };
        if ui.add_sized([ui.available_width(), glacier::TARGET],
            Button::new((ph::SPEAKER_HIGH, format!("{label}  ·  Warning preferences"))))
            .named("Open warning preferences").clicked() {
            crate::app::lean_chrome::open_warning_preferences(ctx);
            return true;
        }
        let markers = &mut self.settings.markers;
        let mut edit = None;
        let mut first = true;
        for (i, _, _) in positions {
            let m = &mut markers[i];
            if !first {
                ui.separator();
            }
            first = false;
            ui.push_id(egui::Id::new(&m.id), |ui| {
                let (view, pencil, weather) = editor::saved_row(ui, m, metric);
                if weather {
                    forecast = Some((
                        Place {
                            label: m.name.clone(),
                            point: [m.lon, m.lat],
                        },
                        Some(m.id.clone()),
                    ));
                }
                if let Some(b) = briefings.get(&m.id) {
                    ui.spacing_mut().item_spacing.y = 4.;
                    let ink = if b.alerts.is_empty() {
                        SECONDARY
                    } else {
                        Color32::from_rgb(255, 158, 128)
                    };
                    ui.label(RichText::new(&b.alerts_status).size(12.).color(ink));
                    ui.label(RichText::new(&b.forecast).size(14.).color(Color32::WHITE));
                    if let Some(change) = &b.next_change {
                        ui.label(RichText::new(change).size(13.).color(glacier::ACCENT));
                    }
                    ui.label(RichText::new(&b.forecast_source).size(11.).color(SECONDARY));
                }
                if view {
                    selected = Some(LocationChoice::Saved(m.id.clone()));
                }
                if pencil {
                    edit = Some(m.id.clone());
                }
                changed |= editor::radius(ui, m, metric);
            });
        }
        if let Some((place, marker)) = forecast {
            self.fetch_point_forecast(ctx, place.point[0], place.point[1]);
            self.forecast_label = Some(place.label);
            self.forecast_marker = marker;
            return true;
        }
        if changed {
            self.marker_window.briefings_at = None;
            self.save_place_settings();
        }
        if let Some(id) = edit {
            self.lean_warnings.locating = None;
            self.open_lean_location(Some(id));
        }
        if let Some(choice) = selected {
            self.show_lean_location(choice, ctx);
            return true;
        }
        false
    }
}
