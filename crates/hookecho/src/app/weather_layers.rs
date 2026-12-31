//! Observation controls shared by the three lightweight workspaces.
use super::{HookEchoApp, LIGHTWEIGHT_VIEWER};
use crate::{
    settings::WeatherLayerPrefs,
    theme::glacier,
    ui::{a11y::Named as _, forecast_style as fs},
};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;

pub(super) mod obs;
pub(super) mod satellite;
pub(super) mod storm;
mod tropical;
mod cameras;
mod rotation;
mod catalog;
mod models;

#[derive(Default)]
pub(super) struct WeatherLayers {
    catalog: catalog::Catalog,
    storm: storm::State,
    pub(super) obs: obs::State,
    // An Almanac visit should never rewrite the user's saved Radar layers.
    pub(super) almanac_obs: bool,
    satellite: satellite::State,
    models: models::State,
    model_editor: bool,
    cameras: cameras::State,
    rotation: rotation::State,
    tropical_id: Option<String>,
    pub(super) open: bool,
    pub(super) restore_focus: bool,
    focus: Layer,
    entering: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) enum Layer {
    #[default]
    Storm,
    Obs,
    Sat,
    Tropical,
    Cameras,
    Models,
}

impl Layer {
    pub(super) const ALL: [Self; 6] = [Self::Storm, Self::Obs, Self::Sat, Self::Tropical, Self::Cameras, Self::Models];

    pub(super) fn appearance(self) -> (&'static str, &'static str, Color32, Color32) {
        match self {
            Self::Models => ("Models", ph::CLOUD_RAIN, fs::ACCENT, fs::PANEL),
            Self::Cameras => ("Cameras", ph::VIDEO_CAMERA, fs::ACCENT, glacier::TINT),
            Self::Storm => (
                "Storm tracks",
                ph::PATH,
                crate::workspace_style::NEON_GREEN,
                glacier::SELECTED,
            ),
            Self::Obs => (
                "Surface obs",
                ph::WIND,
                fs::ACCENT,
                fs::PANEL,
            ),
            Self::Sat => (
                "Satellite",
                ph::PLANET,
                Color32::from_rgb(208, 197, 255),
                Color32::from_rgb(54, 55, 94),
            ),
            Self::Tropical => (
                "Tropical",
                ph::HURRICANE,
                fs::GOLD,
                Color32::from_rgb(79, 55, 29),
            ),
        }
    }

    fn enabled(self, prefs: &WeatherLayerPrefs) -> bool {
        match self {
            Self::Storm => prefs.storm,
            Self::Obs => prefs.obs,
            Self::Sat => prefs.satellite,
            Self::Tropical => prefs.tropical,
            Self::Cameras => prefs.cameras,
            Self::Models => prefs.models,
        }
    }

    fn set(self, prefs: &mut WeatherLayerPrefs, on: bool) {
        match self {
            Self::Storm => prefs.storm = on,
            Self::Obs => prefs.obs = on,
            Self::Sat => prefs.satellite = on,
            Self::Tropical => prefs.tropical = on,
            Self::Cameras => prefs.cameras = on,
            Self::Models => prefs.models = on,
        }
    }
}

impl HookEchoApp {
    fn layer_slot(&self) -> usize {
        if self.lean_national_active() {
            1
        } else if self.analyst_open && !self.phone_active {
            2
        } else {
            0
        }
    }

    pub(super) fn layer_prefs(&self) -> &WeatherLayerPrefs {
        &self.settings.weather_layers[self.layer_slot()]
    }

    pub(super) fn layer_prefs_mut(&mut self) -> &mut WeatherLayerPrefs {
        let slot = self.layer_slot();
        &mut self.settings.weather_layers[slot]
    }

    pub(in crate::app) fn radar_hidden_by_layer(&self, pane: usize) -> bool {
        self.satellite_only(pane) || self.model_only(pane)
    }

    fn layers_paused(&self) -> bool {
        use super::national_timeline::Step;
        !LIGHTWEIGHT_VIEWER
            || self.embed
            || self.comparing_forecast()
            || (self.lean_national_active()
                && matches!(self.national_step(), Step::Projection(_) | Step::Lead(_)))
            || self
                .views
                .get(self.active)
                .is_some_and(|v| v.timeline.forecast_hour().is_some())
    }

    fn layer_local_radar(&self) -> bool {
        self.views
            .get(self.active)
            .is_some_and(|v| v.show_radar && v.site.is_some())
    }

    pub(super) fn layer_storm_on(&self) -> bool {
        self.layer_prefs().storm && !self.layers_paused() && self.layer_local_radar()
    }

    fn almanac_active(&self) -> bool {
        !self.phone_active && self.settings.layout == crate::workspace_style::Layout::Almanac && self.layer_slot() == 0
    }

    pub(super) fn layer_obs_on(&self) -> bool {
        let enabled = if self.almanac_active() {
            self.weather_layers.almanac_obs
        } else {
            self.layer_prefs().obs
        };
        self.monitor.as_ref().map_or(enabled, |m| m.temperature) && !self.layers_paused()
    }

    pub(super) fn layer_sat_on(&self) -> bool {
        self.layer_prefs().satellite && !self.layers_paused()
    }

    pub(super) fn weather_layer_count(&self) -> usize {
        usize::from(self.layer_storm_on())
            + usize::from(self.layer_obs_on())
            + usize::from(self.layer_sat_on())
            + usize::from(self.layer_model_on())
            + usize::from(self.layer_tropical_on())
            + usize::from(self.layer_cameras_on())
            + usize::from(self.rotation_layer_on())
    }

    pub(super) fn sync_weather_layers(&mut self, ctx: &egui::Context) {
        let prefs = self.layer_prefs_mut();
        if !matches!(prefs.band, 2 | 9 | 13) {
            prefs.band = 13;
        }
        prefs.opacity = prefs.opacity.min(100);
        self.sync_layers_storm(ctx);
        self.sync_layers_obs(ctx);
        self.sync_layers_sat(ctx);
        self.sync_layers_model(ctx);
        self.sync_layers_tropical();
        self.sync_layers_cameras();
        self.sync_rotation_layer(ctx);
    }

    pub(super) fn inspect_weather_layer(&mut self, layer: Layer) {
        self.lean_warnings.location_open = false;
        self.forecast_tools = Default::default();
        self.weather_layers.open = true;
        self.weather_layers.entering = true;
        self.weather_layers.focus = layer;
        self.weather_layers.model_editor = layer == Layer::Models;
    }

    pub(super) fn toggle_weather_layers(&mut self) {
        if self.weather_layers.open {
            self.weather_layers.open = false;
            return;
        }
        self.inspect_weather_layer(self.first_active_layer().unwrap_or(Layer::Storm));
    }

    fn first_active_layer(&self) -> Option<Layer> {
        std::iter::once(self.weather_layers.focus)
            .chain(Layer::ALL)
            .find(|&layer| match layer {
                Layer::Storm => self.layer_storm_on(),
                Layer::Obs => self.layer_obs_on(),
                Layer::Sat => self.layer_sat_on(),
                // Keep the detail and off switch reachable while viewing an archive.
                Layer::Tropical => self.layer_prefs().tropical,
                Layer::Cameras => self.layer_prefs().cameras,
                Layer::Models => self.layer_prefs().models,
            })
    }

    pub(super) fn weather_layer_stamp(&mut self, ctx: &egui::Context, map: Rect, toolbar: Rect) {
        if !self.phone_active || self.analysis_grid() { self.model_stamp(ctx, map, toolbar); }
        if !self.layer_sat_on() {
            return;
        }
        let Some(stamp) = self.layer_sat_stamp() else {
            return;
        };
        let at = pos2(map.center().x, toolbar.top() - 7.);
        let p = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                "layers_stamp".into(),
            ))
            .with_clip_rect(map);
        let galley = p.layout_no_wrap(stamp, FontId::proportional(12.), fs::INK);
        let rect = Align2::CENTER_BOTTOM.anchor_size(at, galley.size());
        p.rect(
            rect.expand2(vec2(7., 3.)),
            6,
            fs::BASE,
            Stroke::new(1., fs::EDGE),
            StrokeKind::Inside,
        );
        p.galley(rect.min, galley, fs::INK);
    }

    pub(super) fn show_weather_layers(&mut self, ctx: &egui::Context, map: Rect, toolbar: Rect) {
        let phone = map.width() < 630.;
        let frame = egui::Frame::new()
            .fill(fs::BASE)
            .stroke(Stroke::new(1., glacier::EDGE))
            .corner_radius(14)
            .inner_margin(glacier::PANEL_PADDING);
        let width = (map.width() - frame.total_margin().sum().x - 2. * glacier::GAP)
            .clamp(120., if phone { 390. } else { 324. });
        let room = toolbar.top() - map.top() - if phone { 42. } else { 115. };
        if self.weather_layers.model_editor && !self.layer_prefs().models {
            self.weather_layers.model_editor = false;
        }
        let editing_model = self.weather_layers.model_editor && !self.layers_paused();
        let height = if phone {
            room.min(map.height() * if editing_model { 0.68 } else { 0.56 })
        } else {
            room
        };
        let align = if phone {
            Align2::CENTER_BOTTOM
        } else {
            Align2::RIGHT_BOTTOM
        };
        let entering = std::mem::take(&mut self.weather_layers.entering);
        #[cfg(target_arch = "wasm32")]
        if entering {
            crate::platform::dockCameraVideo();
        }
        let mut close = !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let slot = super::lean_chrome::arrange::native_slot(ctx, "Layers");
        let width = slot.map_or(width, |r| r.width()-frame.total_margin().sum().x);
        let height = slot.map_or(height, |r| r.height()-frame.total_margin().sum().y);
        let area = egui::Area::new("weather_layers".into())
            .order(egui::Order::Foreground)
            .constrain_to(slot.unwrap_or(map))
            .anchor(if slot.is_some(){Align2::LEFT_TOP}else{align}, if slot.is_some(){egui::Vec2::ZERO}else{vec2(
                    if phone { 0. } else { -12. },
                    toolbar.top() - map.bottom() - glacier::GAP,
            )})
            .show(ctx, |ui| {
                frame
                    .shadow(egui::Shadow {
                        offset: [0, 4],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(115),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width);
                        // An anchored Area reuses the previous frame's small, closed
                        // height. Let the scroll viewport expand with layer details.
                        ui.set_max_height(height.max(70.));
                        fs::apply(ui);
                        ui.spacing_mut().interact_size.y = glacier::TARGET;
                        let top = ui.cursor().top();
                        ui.horizontal(|ui| {
                            if editing_model {
                                if ui.add(glacier::header_button(ph::CARET_LEFT)).named("All layers").clicked() {
                                    self.weather_layers.model_editor = false;
                                }
                                ui.heading(egui::RichText::new("Models").size(19.).strong());
                            } else {
                                ui.label(egui::RichText::new(ph::STACK).size(20.).color(fs::ACCENT));
                                ui.heading(egui::RichText::new("Layers").size(19.).strong());
                            }
                            if self.analyst_open {
                                fs::caption(ui, format!("Pane {}", self.active + 1));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let x = ui.add(glacier::header_button(ph::X)).named("Close Layers");
                                    if entering {
                                        x.request_focus();
                                    }
                                    close |= x.clicked();
                                    if editing_model {
                                        let label = if width < 315. { "Hide" } else { "Hide layer" };
                                        if ui.add(egui::Button::new((ph::EYE_SLASH, label))).named("Hide model layer").clicked() {
                                            self.layer_prefs_mut().models = false;
                                            self.weather_layers.model_editor = false;
                                        }
                                    }
                                },
                            );
                        });
                        ui.separator();
                        let header = ui.cursor().top() - top;
                        ui.spacing_mut().interact_size.y = glacier::TARGET;
                        let mut scroller = egui::ScrollArea::vertical()
                            .auto_shrink([false, editing_model || !phone || self.first_active_layer().is_none()])
                            .max_height((height - header).max(40.));
                        scroller = scroller.id_salt(("layers_scroll", editing_model));
                        if entering {
                            scroller = scroller.vertical_scroll_offset(0.);
                        }
                        scroller.show(ui, |ui| self.layer_menu(ui, phone));
                    });
            });
        #[cfg(target_arch = "wasm32")]
        let bounds = super::lean_chrome::arrange::panel(ctx, "Layers panel", &area.response);
        #[cfg(not(target_arch = "wasm32"))]
        let bounds = area.response.rect;
        self.mobile_occlusion.push(bounds);
        if close {
            self.weather_layers.open = false;
            self.weather_layers.restore_focus = true;
            ctx.request_repaint();
        }
    }

    fn layer_menu(&mut self, ui: &mut Ui, phone: bool) {
        if self.layers_paused() {
            fs::section(ui, ph::PAUSE, "Observations paused during forecast");
            fs::caption(
                ui,
                "Return to live radar to resume your layers. Your selections are saved.",
            );
            if self.lean_national_active()
                && fs::action(ui, ph::BROADCAST, "Return to live radar", true)
            {
                self.set_national_source(false);
            }
            return;
        }
        if self.weather_layers.model_editor {
            self.layers_models_detail(ui);
            return;
        }
        if self.layer_catalog(ui) {return;}
        let local = self.layer_local_radar();
        let count = Layer::ALL.len() as f32;
        let height = if phone { 90. } else { count * 56. };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        for (i, layer) in Layer::ALL.into_iter().enumerate() {
            let row = if phone {
                let w = rect.width() / count;
                Rect::from_min_size(rect.min + vec2(i as f32 * w, 0.), vec2(w, height))
                    .shrink2(vec2(1., 0.))
            } else {
                Rect::from_min_size(rect.min + vec2(0., i as f32 * 56.), vec2(rect.width(), 54.))
            };
            let remote = layer == Layer::Storm && !local;
            let on = if layer == Layer::Obs { self.layer_obs_on() } else { !remote && layer.enabled(self.layer_prefs()) };
            let subtitle = if !on {
                match layer {
                    Layer::Storm if remote => "Open local radar".into(),
                    Layer::Storm => "Motion, hail & intensity".into(),
                    Layer::Obs => "Temperature, dew point & wind".into(),
                    Layer::Sat => "GOES imagery under radar".into(),
                    Layer::Tropical => "NHC tracks, cones, wind & surge".into(),
                    Layer::Models => "Radar, precipitation & temperature".into(),
                    Layer::Cameras => "Chasers, weather & highways".into(),
                }
            } else {
                match layer {
                    Layer::Storm => self.layers_storm_subtitle(),
                    Layer::Obs => self.layers_obs_subtitle(),
                    Layer::Sat => self.layers_sat_subtitle(),
                    Layer::Tropical => self.layers_tropical_subtitle(),
                    Layer::Cameras => self.layers_cameras_subtitle(),
                    Layer::Models => self.layers_models_subtitle(),
                }
            };
            let focused = on && self.weather_layers.focus == layer;
            if let Some(value) = layer_control(
                ui,
                row,
                layer,
                &subtitle,
                phone,
                LayerState {
                    on,
                    focused,
                    remote,
                },
            ) {
                if remote {
                    self.open_lean_radar(ui.ctx());
                }
                if layer == Layer::Obs && self.almanac_active() {
                    self.weather_layers.almanac_obs = value;
                } else {
                    layer.set(self.layer_prefs_mut(), value);
                }
                if layer == Layer::Models && value {
                    self.weather_layers.model_editor = true;
                }
                if layer == Layer::Tropical {
                    self.sync_layers_tropical();
                }
                self.weather_layers.focus = if value {
                    layer
                } else {
                    self.first_active_layer().unwrap_or(Layer::Storm)
                };
                ui.ctx().request_repaint();
            }
        }
        ui.separator();
        if local {
            self.rotation_controls(ui);
        }
        ui.add_space(3.);
        let Some(layer) = self.first_active_layer() else {
            if self.rotation_layer_on() { return; }
            fs::caption(
                ui,
                "Choose a layer to add it to this map. Close the menu to keep exploring.",
            );
            return;
        };
        self.weather_layers.focus = layer;
        ui.push_id(layer, |ui| {
            ui.spacing_mut().item_spacing.y = glacier::GAP;
            ui.spacing_mut().interact_size.y = glacier::TARGET;
            match layer {
                Layer::Storm => self.layers_storm_detail(ui),
                Layer::Obs => self.layers_obs_detail(ui),
                Layer::Sat => self.layers_sat_detail(ui),
                Layer::Tropical => self.layers_tropical_detail(ui),
                Layer::Cameras => self.lean_camera_controls(ui),
                Layer::Models => fs::caption(ui, "Tap Models to change the forecast."),
            }
        });
    }
}

struct LayerState {
    on: bool,
    focused: bool,
    remote: bool,
}

// Use separate hit targets so inspecting an enabled layer never turns it off.
fn layer_control(
    ui: &mut Ui,
    row: Rect,
    layer: Layer,
    subtitle: &str,
    phone: bool,
    LayerState {
        on,
        focused,
        remote,
    }: LayerState,
) -> Option<bool> {
    let (name, icon, color, tint) = layer.appearance();
    let mut main = row;
    let mut switch = row;
    if phone {
        main.max.y -= 44.;
        switch.min.y = main.bottom();
    } else {
        main.max.x -= 54.;
        switch.min.x = main.right();
    }
    let hit = if remote { row } else { main };
    let id = ui.id().with(layer);
    let inspect = ui
        .interact(hit, id, Sense::click())
        .named(if remote {
            "Open local radar for storm tracks"
        } else {
            name
        })
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let toggle = (!remote).then(|| {
        ui.interact(switch, id.with("switch"), Sense::click())
            .named_toggle(&format!("Toggle {name}"), on)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    let p = ui.painter_at(row);
    let hot = inspect.hovered() || toggle.as_ref().is_some_and(|t| t.hovered());
    let fill = if focused {
        glacier::SELECTED
    } else if hot {
        Color32::from_gray(32)
    } else {
        Color32::TRANSPARENT
    };
    let edge = if focused {
        Stroke::new(1., glacier::ACCENT)
    } else {
        Stroke::NONE
    };
    p.rect(row, 10, fill, edge, StrokeKind::Inside);
    let badge = if phone {
        main.center_top() + vec2(0., 15.)
    } else {
        main.left_center() + vec2(24., 0.)
    };
    p.rect_filled(
        Rect::from_center_size(badge, vec2(1., 1.) * if phone { 24. } else { 33. }),
        9,
        tint,
    );
    p.text(
        badge,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(if phone { 16. } else { 20. }),
        color,
    );
    if phone {
        let name = match layer {
            Layer::Storm if main.width() < 82. => "Tracks",
            Layer::Obs if main.width() < 56. => "Obs",
            Layer::Sat if main.width() < 56. => "GOES",
            Layer::Tropical if main.width() < 56. => "NHC",
            Layer::Cameras if main.width() < 56. => "Cams",
            Layer::Obs if main.width() < 82. => "Surface",
            _ => name,
        };
        fit_text(
            &p,
            main.center_bottom() - vec2(0., 9.),
            Align2::CENTER_CENTER,
            name,
            main.width() - 3.,
            12.5,
            fs::INK,
        );
    } else {
        let at = main.left_center() + vec2(52., 0.);
        fit_text(
            &p,
            at - vec2(0., 10.),
            Align2::LEFT_CENTER,
            name,
            main.width() - 52.,
            15.,
            fs::INK,
        );
        fit_text(
            &p,
            at + vec2(0., 10.),
            Align2::LEFT_CENTER,
            subtitle,
            main.width() - 52.,
            12.5,
            fs::MUTED,
        );
    }
    let center = switch.center();
    if remote {
        p.text(
            center,
            Align2::CENTER_CENTER,
            if phone {
                "Local ↗"
            } else {
                ph::ARROW_UP_RIGHT
            },
            FontId::proportional(if phone { 12. } else { 18. }),
            fs::ACCENT,
        );
    } else {
        p.rect_filled(
            Rect::from_center_size(center, vec2(35., 21.)),
            11,
            if on {
                fs::ACCENT
            } else {
                Color32::from_rgb(66, 86, 109)
            },
        );
        p.circle_filled(
            center + vec2(if on { 7. } else { -7. }, 0.),
            7.5,
            if on { glacier::ON_ACCENT } else { LABEL_OFF },
        );
    }
    for response in std::iter::once(&inspect).chain(toggle.as_ref()) {
        if response.has_focus() {
            p.rect_stroke(
                response.rect.shrink(1.),
                9,
                Stroke::new(1., fs::ACCENT),
                StrokeKind::Inside,
            );
        }
    }
    if inspect.clicked() {
        Some(true)
    } else if toggle.is_some_and(|t| t.clicked()) {
        Some(!on)
    } else {
        None
    }
}

const LABEL_OFF: Color32 = Color32::from_rgb(221, 231, 244);

fn fit_text(
    p: &egui::Painter,
    at: egui::Pos2,
    anchor: Align2,
    text: &str,
    width: f32,
    size: f32,
    color: Color32,
) {
    let mut galley = p.layout_no_wrap(text.into(), FontId::proportional(size), color);
    if galley.size().x > width {
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.into(),
            FontId::proportional((size * width / galley.size().x).max(11.)),
            color,
        );
        job.wrap.max_width = width.max(1.);
        job.wrap.max_rows = 1;
        galley = p.layout_job(job);
    }
    p.galley(anchor.anchor_size(at, galley.size()).min, galley, color);
}

fn readings(ui: &mut Ui, items: [(&str, String, Color32); 4]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.), Sense::hover());
    let p = ui.painter_at(rect);
    let edge = Stroke::new(1., fs::EDGE);
    p.rect(rect, 11, fs::PANEL, edge, StrokeKind::Inside);
    p.vline(rect.center().x, rect.y_range(), edge);
    p.hline(rect.x_range(), rect.center().y, edge);
    let w = rect.width() * 0.5;
    for (i, (label, value, ink)) in items.into_iter().enumerate() {
        let at = rect.min + vec2((i % 2) as f32 * w + 11., (i / 2) as f32 * 66.);
        fit_text(
            &p,
            at + vec2(0., 19.),
            Align2::LEFT_CENTER,
            label,
            w - 19.,
            12.5,
            fs::MUTED,
        );
        fit_text(
            &p,
            at + vec2(0., 43.),
            Align2::LEFT_CENTER,
            &value,
            w - 19.,
            19.,
            ink,
        );
    }
}
