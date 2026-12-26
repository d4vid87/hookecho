//! Presets compose existing tools. The stored layout is the starting arrangement,
//! independent of the panes the user opens or focuses during a session.
use super::*;
use crate::{
    app::weather_layers::Layer,
    render::FieldLayer as FL,
    workspace_style::{active, Layout},
};
use egui::{pos2, vec2, Align2, FontId, Rect, RichText, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use Layout::*;

const PRODUCTS: [(Moment, &str, &str); 4] = [
    (Moment::Reflectivity, "REF", "Rain"),
    (Moment::Velocity, "VEL", "Velocity"),
    (Moment::CorrelationCoefficient, "CC", "Particle mix"),
    (Moment::DifferentialReflectivity, "ZDR", "Drop shape"),
];

pub(super) fn key(ui: &mut Ui, r: Rect, label: &str, name: &str, on: bool) -> egui::Response {
    key_with_hint(ui, r, label, name, on, name)
}

pub(super) fn key_with_hint(
    ui: &mut Ui, r: Rect, label: &str, name: &str, on: bool, hint: &str,
) -> egui::Response {
    let c = active();
    let res = ui
        .interact(r, ui.id().with(name), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = res.hovered() || res.has_focus();
    if hot || on {
        ui.painter()
            .rect_filled(r.shrink(2.), 7, if on { c.accent } else { c.selected() });
    }
    let size = if label.chars().count() == 1 {
        18.
    } else if r.height() > 40. {
        15.
    } else {
        12.5
    };
    ui.painter_at(r).text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        if on {
            c.bg
        } else if hot {
            c.accent
        } else {
            c.text
        },
    );
    res.named_toggle_hint(name, on, hint)
}
pub(super) fn cells(r: Rect, i: usize, n: usize) -> Rect {
    let w = r.width() / n as f32;
    Rect::from_min_size(r.min + vec2(w * i as f32, 0.), vec2(w, r.height()))
}
pub(super) fn frame(ui: &Ui, r: Rect) {
    let c = active();
    ui.painter().rect(
        r,
        10,
        c.surface,
        Stroke::new(1., c.border),
        StrokeKind::Inside,
    );
}
impl HookEchoApp {
    pub(super) fn compare(&mut self, ctx: &egui::Context, count: usize) {
        let pin = self.analysis_pin;
        self.open_lean_analysis(ctx);
        self.set_pane_count(count);
        self.active = self.active.min(count - 1);
        self.analysis_pin = pin;
        self.analysis_focus = false;
    }
    pub(super) fn apply_layout(&mut self, ctx: &egui::Context) {
        let l = self.settings.layout;
        if l.experience() || l == Harbor {
            self.apply_interface(ctx, l);
            return;
        }
        self.open_lean_radar(ctx);
        let map = &mut self.views[0];
        map.camera.set_orientation(0., 0.);
        perspective::clear(ctx);
        if l.panes() > 1 || l == Atlas {
            self.compare(ctx, l.panes().max(2));
        }
        match l {
            Stratus | Atlas => {
                self.link_times = false;
                self.lock_source_frame = false;
                self.link_cameras = l == Stratus;
                let idx = usize::from(l == Stratus);
                let view = &mut self.views[idx];
                view.show_radar = false;
                if l == Atlas {
                    view.camera =
                        crate::app::lean_modes::national_camera(atlas_rects(ctx.content_rect())[0]);
                    view.fields_on.insert(FL::Mrms);
                    self.views[1].moment = Moment::Reflectivity;
                    self.active = 1;
                } else {
                    view.fields_on.insert(FL::GoesC13);
                    view.satellite.follow_radar = true;
                }
                self.rebuild_overlays();
            }
            Summit | Section => {
                let v = &mut self.views[0];
                v.camera_placed = true;
                v.camera.set_globe(false);
                v.camera.set_orientation(perspective::DEFAULT_TILT_DEG, 0.);
                v.moment = Moment::Reflectivity;
                perspective::preset(ctx, l == Section);
                #[cfg(all(feature = "experimental-volume", target_arch = "wasm32"))]
                if let Some((site, lon, lat)) = self
                    .volume_focus()
                    .filter(|_| self.views[0].timeline.following)
                {
                    if l == Section {
                        crate::storm_volume::section(site, lon, lat);
                    } else {
                        crate::storm_volume::open(site, lon, lat);
                    }
                }
            }
            Fieldbook => self.layer_prefs_mut().obs = true,
            _ => {}
        }
        ctx.request_repaint();
    }
    pub(super) fn product_strip(&mut self, ui: &mut Ui, r: Rect, vertical: bool, plain: bool) {
        for (i, (m, code, label)) in PRODUCTS.iter().copied().enumerate() {
            let t = if vertical {
                Rect::from_min_size(
                    r.min + vec2(0., i as f32 * r.height() / 4.),
                    vec2(r.width(), r.height() / 4.),
                )
            } else {
                cells(r, i, 4)
            };
            let v = &self.views[self.active];
            if key(
                ui,
                t,
                if plain { label } else { code },
                &format!("Product {code}"),
                v.show_radar && v.moment == m,
            )
            .clicked()
            {
                if self.analyst_open {
                    self.select_analysis_product(m, false, ui.ctx());
                } else {
                    self.apply_palette(PaletteAction::SetMoment(m, false), ui.ctx());
                }
            }
        }
    }
    pub(super) fn scrub_line(&mut self, ui: &mut Ui, r: Rect) {
        let c = active();
        let t = &mut self.views[self.active].timeline;
        let n = t.frames.len();
        let r0 = r.shrink2(vec2(8., 0.));
        let y = r.center().y;
        ui.painter()
            .hline(r0.x_range(), y, Stroke::new(2., c.border));
        if n < 2 {
            return;
        }
        let last = (n - 1) as f32;
        let x = r0.left() + r0.width() * t.playhead.min(n - 1) as f32 / last;
        ui.painter()
            .hline(r0.left()..=x, y, Stroke::new(2., c.secondary));
        if self.settings.layout == Reel {
            for j in 0..n.min(100) {
                let x = r0.left() + r0.width() * j as f32 / last.min(99.);
                ui.painter()
                    .vline(x, (y - 6.)..=(y + 6.), Stroke::new(1., c.muted()));
            }
        }
        ui.painter().circle_filled(pos2(x, y), 5., c.accent);
        let res = ui
            .interact(r, ui.id().with("scrub"), egui::Sense::click_and_drag())
            .named("Scrub radar scans");
        if let Some(p) = res
            .interact_pointer_pos()
            .filter(|_| res.dragged() || res.clicked())
        {
            t.scrub_to(
                (((p.x - r0.left()) / r0.width()).clamp(0., 1.) * last).round() as usize,
                0.,
            );
            self.autoplay_pending = false;
        }
    }
    pub(super) fn transport(&mut self, ui: &mut Ui, w: f32, page: &mut Option<ControlsPage>) {
        let l = self.settings.layout;
        let c = active();
        let phone = w < 565.;
        let ctx = ui.ctx().clone();
        let h = if phone || l == Pocket { 38. } else { 32. };
        let space = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 3.;
        if l == Reel {
            let (_, time) = ui.allocate_space(vec2(w, if phone { 36. } else { 48. }));
            frame(ui, time);
            let clock = self.views[self.active]
                .presented_time()
                .map_or("Waiting for scan".into(), |t| {
                    crate::timefmt::fmt_clock(t, self.active_tz(), true)
                });
            ui.painter().text(
                time.left_center() + vec2(12., 0.),
                Align2::LEFT_CENTER,
                clock,
                FontId::proportional(16.),
                c.secondary,
            );
            self.scrub_line(ui, time.with_min_x(time.left() + 164.));
        }
        if matches!(l, Beacon | Pocket) && ctx.content_rect().height() > 500. {
            let (_, shelf) = ui.allocate_space(vec2(w, 45.));
            frame(ui, shelf);
            let a = shelf.with_max_x(shelf.left() + w * 0.16);
            if key(
                ui,
                a,
                if self.views[self.active].timeline.playing {
                    ph::PAUSE
                } else {
                    ph::PLAY
                },
                "Quick playback",
                true,
            )
            .clicked()
            {
                self.toggle_radar_loop();
            }
            let mut strip = shelf.with_min_x(a.right());
            if l == Pocket {
                let places = shelf.with_min_x(shelf.right() - w * 0.16);
                if key(ui, places, ph::MAP_PIN, "Nearby places", false).clicked() {
                    self.open_lean_location(None);
                }
                strip.max.x = places.left();
            }
            self.product_strip(ui, strip, false, l == Beacon && w > 430.);
        }
        let (_, r) = ui.allocate_space(vec2(w, h));
        frame(ui, r);
        let compact = w < 820.;
        let full = match l {
            Beacon | Pocket => ctx.content_rect().height() <= 500.,
            Horizon | Relay => ctx.content_rect().width() <= 585. || self.map_margin_open(),
            Reel | Magnet | Outlook => {
                ctx.content_rect().height() <= 480. || self.map_margin_open()
            }
            _ => true,
        };
        let products = if full { (w * 0.44).min(200.) } else { 0. };
        if full {
            self.product_strip(ui, r.with_max_x(r.left() + products), false, false);
        }
        let controls = if l == Reel {
            (w - products).min(w.max(650.) * 0.58)
        } else {
            (w - products).min(if compact { 244. } else { 378. })
        };
        if l == Reel && w - products - controls > 115. {
            let steps = r
                .with_min_x(r.left() + products)
                .with_max_x(r.right() - controls);
            for (i, label) in [
                ph::SKIP_BACK,
                if self.views[self.active].timeline.playing {
                    ph::PAUSE
                } else {
                    ph::PLAY
                },
                ph::SKIP_FORWARD,
            ]
            .iter()
            .enumerate()
            {
                if key(
                    ui,
                    cells(steps, i, 3),
                    label,
                    ["Previous scan", "Play or pause", "Next scan"][i],
                    false,
                )
                .clicked()
                {
                    self.autoplay_pending = false;
                    if i == 1 {
                        self.toggle_radar_loop()
                    } else {
                        self.views[self.active].timeline.step(i as i32 - 1);
                    }
                }
            }
        }
        let end = r.with_min_x(r.right() - controls);
        if end.left() - r.left() - products > 55. && l != Reel {
            self.scrub_line(
                ui,
                r.with_min_x(r.left() + products + 3.)
                    .with_max_x(end.left() - 3.),
            );
        }
        let items = if compact {
            [
                ph::COLUMNS,
                ph::SQUARES_FOUR,
                ph::CROSSHAIR,
                ph::CLOUD,
                ph::CALENDAR_BLANK,
            ]
        } else {
            ["Dual", "Quad", "GPS", "Satellite", "Archive"]
        };
        for (i, name) in [
            "Dual panes",
            "Four panes",
            "Locate with GPS",
            "Satellite layers",
            "Archive scans",
        ]
        .iter()
        .enumerate()
        {
            let on = match i {
                0 => self.views.len() == 2,
                1 => self.views.len() == 4,
                3 => self.layer_sat_on(),
                _ => false,
            };
            let res = key(ui, cells(end, i, 5), items[i], name, on);
            if res.clicked() {
                *page = None;
                match i {
                    0 | 1 => {
                        if on {
                            self.open_lean_radar(&ctx);
                        } else {
                            self.compare(&ctx, if i == 0 { 2 } else { 4 });
                        }
                    }
                    2 => {
                        self.weather_layers.open = false;
                        self.open_lean_location(None);
                        self.request_lean_fix();
                    }
                    3 => self.inspect_weather_layer(Layer::Sat),
                    _ => {}
                }
            }
            if i == 4 { self.archive_menu(&res); }
        }
        ui.spacing_mut().item_spacing.y = space;
    }
    pub(super) fn archive_menu(&mut self, res: &egui::Response) {
        let width = (res.ctx.content_rect().width() - 36.).clamp(200., 346.);
        egui::Popup::from_toggle_button_response(res)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(width)
            .frame(super::national::surface().inner_margin(12))
            .show(|ui| {
                ui.set_width(width);
                let height = (ui.ctx().content_rect().height() - 96.).max(100.);
                ui.set_max_height(height);
                let mut library = |ui: &mut Ui| {
                    if self.event_library(ui) {
                        ui.close();
                    }
                };
                if height < 410. {
                    egui::ScrollArea::vertical().max_height(height).show(ui, library);
                } else {
                    library(ui);
                }
            });
    }

    pub(super) fn preset_panels(&mut self, root: &mut Ui) {
        let l = self.settings.layout;
        let map = root.available_rect_before_wrap();
        let ctx = root.ctx().clone();
        let c = active();
        let panel = egui::Frame::NONE
            .fill(c.surface)
            .stroke(Stroke::new(1., c.border));
        if self.map_margin_open() || self.lean_national_active() {
            return;
        }
        if matches!(l, Meridian | Vector | Briefing | Watchtower) && map.width() > 850. {
            let side = if l == Briefing {
                egui::Panel::right("briefing")
            } else {
                egui::Panel::left("workspace_side")
            };
            side.resizable(false)
                .exact_size(match l {
                    Vector => 160.,
                    Briefing => 282.,
                    _ => 232.,
                })
                .frame(panel.inner_margin(14))
                .show(root, |ui| {
                    ui.visuals_mut().override_text_color = Some(c.text);
                    ui.spacing_mut().item_spacing.y = 8.;
                    ui.heading(RichText::new(l.name()).size(22.).color(c.accent));
                    ui.label(self.warnings_health_label());
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if l == Vector {
                            for i in 0..self.views.len() {
                                let v = &self.views[i];
                                ui.colored_label(c.secondary, v.moment.short_name());
                                ui.label(
                                    v.presented_time().map_or("Waiting for scan".into(), |t| {
                                        crate::timefmt::fmt_clock(t, self.active_tz(), true)
                                    }),
                                );
                            }
                            ui.separator();
                            if row(ui, "Pin readings") {
                                self.analysis_pick = true;
                            }
                        }
                        if l == Briefing {
                            let ([lon, lat], label) = self.forecast_target();
                            ui.colored_label(
                                c.secondary,
                                format!("{label}  ·  {lat:.2}°, {lon:.2}°"),
                            );
                            if row(ui, "Local forecast") {
                                self.fetch_point_forecast(&ctx, lon, lat);
                            }
                            if row(ui, "Forecast sounding") {
                                self.fetch_sounding(lon, lat);
                            }
                            let mut selected = None;
                            let now = Utc::now();
                            for f in &self.alert_features {
                                if let Some(a) = f.alert.as_ref().filter(|a| {
                                    a.expires.is_some_and(|e| e > now)
                                        && f.contains(lon, lat)
                                        && row(ui, &a.event)
                                }) {
                                    selected = Some(a.event_key());
                                }
                            }
                            if let Some(key) = selected {
                                self.lean_warnings.selected = Some(key);
                            }
                        }
                        if row(ui, "Warnings & bulletins") {
                            self.open_station_alerts();
                        }
                        if l == Meridian || l == Vector {
                            if row(ui, "Weather layers") {
                                self.toggle_weather_layers();
                            }
                            if row(ui, "Linked comparison") {
                                self.open_lean_analysis(&ctx);
                            }
                            if row(ui, "Forecast tools") {
                                self.toggle_forecast_tools();
                            }
                        }
                        if l != Vector {
                            ui.separator();
                            ui.colored_label(c.secondary, "SAVED PLACES");
                            let mut chosen = None;
                            for m in &self.settings.markers {
                                let hit = self.alert_features.iter().any(|f| {
                                    f.alert
                                        .as_ref()
                                        .is_some_and(|a| a.expires.is_some_and(|e| e > Utc::now()))
                                        && f.bbox().is_some_and(|b| {
                                            crate::app::warning_tones::warning_in_bounds(f, b, m)
                                        })
                                });
                                if row(ui, &format!("{}    {:.0} mi", m.name, m.alert_radius_mi)) {
                                    chosen = Some(m.clone());
                                }
                                if hit {
                                    ui.colored_label(c.warning, "Warning in radius");
                                }
                            }
                            if let Some(m) = chosen {
                                self.center_lean_location(m.lon, m.lat, 9.);
                                self.setup_place(m.name, [m.lon, m.lat]);
                            }
                            if row(ui, "Manage places") {
                                self.open_lean_location(None);
                            }
                        }
                    });
                });
        }
        if matches!(l, Horizon | Relay) && map.width() > 585. {
            for left in [true, false] {
                let side = if left {
                    egui::Panel::left("products")
                } else {
                    egui::Panel::right("utilities")
                };
                side.resizable(false)
                    .exact_size(if l == Relay { 54. } else { 48. })
                    .frame(panel)
                    .show(root, |ui| {
                        let r = ui.available_rect_before_wrap();
                        let zone = Rect::from_center_size(
                            r.center(),
                            vec2(
                                r.width(),
                                r.height().min(if l == Relay { 215. } else { 164. }),
                            ),
                        );
                        if left {
                            self.product_strip(ui, zone, true, false);
                        } else {
                            for (i, (icon, name)) in [
                                (ph::MAP_PIN, "Find place"),
                                (ph::STACK, "Layers menu"),
                                (ph::CLOUD_SUN, "Forecast menu"),
                                (ph::LAYOUT, "Appearance"),
                            ]
                            .iter()
                            .enumerate()
                            {
                                let t = Rect::from_min_size(
                                    zone.min + vec2(0., i as f32 * zone.height() / 4.),
                                    vec2(zone.width(), zone.height() / 4.),
                                );
                                if key(ui, t, icon, name, false).clicked() {
                                    match i {
                                        0 => self.open_lean_location(None),
                                        1 => self.toggle_weather_layers(),
                                        2 => self.toggle_forecast_tools(),
                                        _ => self.tour.start(),
                                    }
                                }
                            }
                        }
                    });
            }
        }
        if matches!(l, Reel | Magnet | Outlook | Gallery) && map.height() > 480. {
            egui::Panel::top("product_strip")
                .exact_size(if l == Gallery { 58. } else { 39. })
                .resizable(false)
                .frame(panel)
                .show(root, |ui| {
                    let r = ui.available_rect_before_wrap();
                    let v = &self.views[self.active];
                    if l == Gallery {
                        let time = v.presented_time().map_or("Waiting for scan".into(), |t| {
                            crate::timefmt::fmt_clock(t, self.active_tz(), true)
                        });
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            format!("{}    {time}", v.site.as_deref().unwrap_or("")),
                            FontId::proportional(26.),
                            c.accent,
                        );
                    } else {
                        self.product_strip(
                            ui,
                            Rect::from_center_size(
                                r.center(),
                                vec2(r.width().min(470.), r.height()),
                            ),
                            false,
                            false,
                        );
                    }
                });
        }
        let collapsed = map.width() <= 850.
            && matches!(l, Meridian | Vector | Briefing | Watchtower)
            || map.width() <= 585. && l == Relay;
        if (collapsed || matches!(l, Outlook | Fieldbook | Stratus)) && map.height() > 525. {
            egui::Panel::bottom("workspace_deck")
                .exact_size(44.)
                .resizable(false)
                .frame(panel)
                .show(root, |ui| {
                    let r = ui.available_rect_before_wrap();
                    let ([lon, lat], _) = self.forecast_target();
                    let items = match l {
                        Briefing => ["Local", "Sounding", "Alerts", "Models"],
                        Watchtower => ["Alerts", "Places", "Layers", "Forecast"],
                        Vector => ["Pin", "Layers", "Sounding", "Models"],
                        Meridian | Relay => ["Places", "Layers", "Forecast", "Alerts"],
                        Outlook => ["Forecast", "Sounding", "CAPE / SRH", "Models"],
                        Fieldbook => ["METAR", "Stations", "Places", "Forecast"],
                        _ => ["Visible", "Infrared", "Water vapor", "Blend"],
                    };
                    for (i, label) in items.iter().enumerate() {
                        let on = match (l, i) {
                            (Fieldbook, 1) => self.layer_obs_on(),
                            (Stratus, 0..=2) => self
                                .views
                                .get(1)
                                .is_some_and(|v| v.fields_on.contains(&BANDS[i])),
                            _ => false,
                        };
                        if key(ui, cells(r, i, 4), label, label, on).clicked() {
                            match (l, i) {
                                (Watchtower, 0) | (Briefing, 2) | (Meridian | Relay, 3) => {
                                    self.open_station_alerts()
                                }
                                (Watchtower, 1) | (Meridian | Relay, 0) => {
                                    self.open_lean_location(None)
                                }
                                (Watchtower, 2) | (Meridian | Relay | Vector, 1) => {
                                    self.toggle_weather_layers()
                                }
                                (Vector, 0) => self.analysis_pick = true,
                                (Outlook | Briefing, 1) | (Vector, 2) => {
                                    self.fetch_sounding(lon, lat)
                                }
                                (Outlook, 2) => self.lean_storm_environment(&ctx, [lon, lat], true),
                                (Outlook | Briefing | Vector, 3) => {
                                    self.open_forecast_lab(&ctx, lon, lat)
                                }
                                (Fieldbook, 0) => self.inspect_weather_layer(Layer::Obs),
                                (Fieldbook, 1) => {
                                    self.layer_prefs_mut().obs = !self.layer_prefs().obs
                                }
                                (Fieldbook, 2) => self.open_lean_location(None),
                                (Stratus, 3) => self.inspect_weather_layer(Layer::Sat),
                                (Stratus, _) => {
                                    if self.views.len() != 2 {
                                        self.compare(&ctx, 2);
                                    }
                                    self.link_times = false;
                                    self.lock_source_frame = false;
                                    let v = &mut self.views[1];
                                    v.show_radar = false;
                                    v.fields_on.clear();
                                    v.fields_on.insert(BANDS[i]);
                                    self.rebuild_overlays();
                                }
                                _ => self.fetch_point_forecast(&ctx, lon, lat),
                            }
                        }
                    }
                });
        }
        if l == Magnet && !self.drawer.is_open() && !self.weather_layers.open {
            let win = egui::Window::new(RichText::new("Instruments").color(c.text))
                .default_pos(map.right_top() + vec2(-202., 140.))
                .frame(panel.inner_margin(10).corner_radius(9))
                .resizable(false)
                .default_width(158.)
                .show(&ctx, |ui| {
                    if row(ui, "Forecast") {
                        self.toggle_forecast_tools();
                    }
                    if row(ui, "Observations") {
                        self.inspect_weather_layer(Layer::Obs);
                    }
                    if row(ui, "Saved places") {
                        self.open_lean_location(None);
                    }
                });
            if let Some(w) = win {
                self.mobile_occlusion.push(w.response.rect);
            }
        }
    }
}
const BANDS: [FL; 3] = [FL::GoesVisible, FL::GoesC13, FL::GoesMidWaterVapor];
fn row(ui: &mut Ui, s: &str) -> bool {
    let c = active();
    ui.add_sized(
        [ui.available_width(), 42.],
        egui::Button::new(RichText::new(s).color(c.text))
            .fill(c.bg)
            .stroke(Stroke::new(1., c.border))
            .corner_radius(8),
    )
    .named(s)
    .clicked()
}
pub(in crate::app) fn atlas_rects(full: Rect) -> Vec<Rect> {
    if full.width() > full.height() {
        let x = full.left() + full.width() * 0.68;
        vec![full.with_max_x(x - 1.), full.with_min_x(x + 1.)]
    } else {
        let y = full.top() + full.height() * 0.62;
        vec![full.with_max_y(y - 1.), full.with_min_y(y + 1.)]
    }
}
