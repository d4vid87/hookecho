//! Field measurements use a fixed reference unless the user chooses GPS.
//! The active pane supplies the site and scan. No camera or layer changes.
use crate::app::{weather_layers::storm, HookEchoApp};
use crate::{
    geo,
    render::mercator::{world_to_lonlat, Camera},
    ui::{a11y::Named as _, forecast_style as fs, priority},
};
use chrono::{DateTime, Utc};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, RichText, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;
use wxdata::level3::Cell;

pub(super) type Point = [f64; 2];
use crate::workspace_style::NEON_GREEN;
const SUN: Color32 = Color32::from_rgb(255, 218, 103);

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash, Debug)]
pub(in crate::app) enum Tab {
    #[default]
    Aim,
    Watch,
    Route,
    Log,
    Offline,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Pick {
    #[default]
    None,
    Pin,
    Target,
    Stop,
}

#[derive(Default)]
pub(in crate::app) struct Compass {
    pub(in crate::app) active: bool,
    pub(in crate::app) tab: Tab,
    pub(super) pick: Pick,
    pin: Point,
    source: String,
    pub(super) miles: f64,
    gps: bool,
    manual: Option<Point>,
    pub(super) reading: Option<Reading>,
    cells: Vec<Cell>,
    lock: Option<(String, Cell)>,
    lead: i64,
    pub(super) notes: Vec<super::desk::Note>,
    pub(super) draft: String,
    pub(super) delay: i64,
    pub(super) geometry: Option<super::desk::Geometry>,
}

pub(super) struct Reading {
    pub(super) point: Point,
    name: String,
    motion: Option<String>,
    projected: Option<Point>,
    time: Option<DateTime<Utc>>,
    strength: Option<f32>,
}

fn position(c: &Cell) -> Point {
    [c.lon, c.lat]
}
fn eligible(c: &Cell) -> bool {
    !c.id.is_empty()
        && c.lon.abs() <= 180.
        && c.lat.abs() <= 90.
        && priority::cell_marker_visible(c)
}
fn estimate(p: Point, deg: f32, kt: f32, minutes: i64) -> Option<Point> {
    if !(0.0..=360.).contains(&deg)
        || !(0.0..=200.).contains(&kt)
        || kt == 0.
        || ![5, 10, 15].contains(&minutes)
    {
        return None;
    }
    Some(geo::destination_point(
        p,
        deg as f64,
        kt as f64 * 1.852 * minutes as f64 / 60.,
    ))
}
fn dial(p: &Painter, center: Pos2, r: f32, angle: Option<f32>) {
    p.circle(
        center,
        r,
        fs::BASE,
        Stroke::new(1., Color32::from_rgb(65, 97, 121)),
    );
    for i in 0..48 {
        let d = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 48.);
        let major = i % 4 == 0;
        p.line_segment(
            [
                center + d * (r - 4.),
                center + d * (r - if major { 10. } else { 7. }),
            ],
            Stroke::new(1., if major { fs::MUTED } else { fs::EDGE }),
        );
    }
    p.text(
        center - vec2(0., r - 15.),
        Align2::CENTER_CENTER,
        "N",
        FontId::proportional(10.),
        SUN,
    );
    if let Some(a) = angle {
        let d = vec2(a.sin(), -a.cos());
        let normal = vec2(-d.y, d.x) * 6.;
        for (sign, color) in [(1., SUN), (-1., Color32::from_rgb(80, 113, 140))] {
            p.add(egui::Shape::convex_polygon(
                vec![
                    center + normal,
                    center + d * (r - 20.) * sign,
                    center - normal,
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
    p.circle(center, 4., fs::BASE, Stroke::new(1.5, NEON_GREEN));
}

impl Compass {
    pub(in crate::app) fn picking(&self) -> bool {
        self.active && self.pick != Pick::None
    }
}

impl HookEchoApp {
    pub(in crate::app) fn begin_compass(&mut self) {
        let center = self.views[self.active].camera.center;
        let (lon, lat) = world_to_lonlat(center.0, center.1);
        let c = &mut self.compass;
        if c.source.is_empty() {
            c.pin = [lon, lat];
            c.source = "Map pin".into();
            c.miles = 10.;
        }
        c.tab = Tab::Aim;
        c.pick = Pick::None;
        c.lead = 0;
    }
    pub(super) fn reference(&self) -> Option<Point> {
        if self.compass.gps {
            self.setup_fix()
        } else {
            Some(self.compass.pin)
        }
    }
    pub(in crate::app) fn field_tabs(&mut self, ui: &mut Ui) {
        self.compass.active = true;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let w = (ui.available_width() - 12.) / 5.;
            let tabs = [
                (Tab::Aim, ph::CROSSHAIR, "Target"),
                (Tab::Watch, ph::BELL, "Watch"),
                (Tab::Route, ph::PATH, "Route"),
                (Tab::Log, ph::NOTE_PENCIL, "Log"),
                (Tab::Offline, ph::DOWNLOAD_SIMPLE, "Offline"),
            ];
            for index in self.touch_prefs(ui.ctx()).tabs {
                let (which, icon, title) = tabs[index];
                let (r, response) = ui.allocate_exact_size(vec2(w, 48.), Sense::click());
                let response =
                    response.named_toggle(&format!("Field {title}"), self.compass.tab == which);
                if response.clicked() {
                    self.compass.tab = which;
                    self.compass.pick = Pick::None;
                }
                let selected = which == self.compass.tab;
                let color = if selected { NEON_GREEN } else { fs::INK };
                ui.painter().rect_filled(
                    r,
                    8.,
                    if selected {
                        crate::theme::glacier::SELECTED
                    } else if response.hovered() || response.has_focus() {
                        fs::EDGE
                    } else {
                        fs::BASE
                    },
                );
                ui.painter().text(
                    r.center() - vec2(0., 8.),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(19.),
                    color,
                );
                ui.painter().text(
                    r.center() + vec2(0., 11.),
                    Align2::CENTER_CENTER,
                    title,
                    FontId::proportional(12.),
                    color,
                );
            }
        });
    }
    pub(in crate::app) fn field_panel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 36.;
        let picking = self.compass.picking();
        let origin = self.reference();

        if self.compass.tab == Tab::Route {
            let cells = self.field_cells(origin);
            self.compass.reading = self.field_reading(&cells);
        }
        match self.compass.tab {
            Tab::Aim => {
                let cells = self.field_cells(origin);
                let reading = self.field_reading(&cells);
                self.target_ui(ui, origin, reading.as_ref(), &cells);
                self.compass.reading = reading;
                self.compass.cells = cells;
            }
            Tab::Watch => self.watch_ui(ui, origin),
            Tab::Route => self.route_ui(ui, origin),
            Tab::Log => self.log_ui(ui, origin),
            Tab::Offline => self.field_offline(ui),
        }
        if self.compass.picking() != picking {
            ui.ctx().request_repaint();
        }
        if matches!(self.compass.tab, Tab::Aim | Tab::Watch | Tab::Log) {
            ui.separator();
            self.origin_ui(ui, origin);
        }
        if self.compass.pick != Pick::None {
            let tip = match self.compass.pick {
                Pick::Pin => "Tap map to set your reference",
                Pick::Stop => "Tap map to add stops",
                _ => "Tap a point on the radar",
            };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(NEON_GREEN, tip);
                if ui
                    .button(if self.compass.pick == Pick::Stop {
                        "Done"
                    } else {
                        "Cancel"
                    })
                    .clicked()
                {
                    self.compass.pick = Pick::None;
                }
            });
        }
        if self.settings.share_position {
            ui.colored_label(fs::GOLD, "Position sharing enabled");
        }
    }
    fn field_cells(&self, origin: Option<Point>) -> Vec<Cell> {
        let Some((scan, _)) = self.field_scan() else {
            return vec![];
        };
        let mut cells: Vec<_> = scan.cells.iter().filter(|c| eligible(c)).cloned().collect();
        if let Some(p) = origin {
            cells.sort_by_cached_key(|c| (geo::great_circle(p, position(c)).0 * 1000.) as u64);
        }
        cells
    }
    fn field_reading(&mut self, cells: &[Cell]) -> Option<Reading> {
        let fixed = |point, name| Reading {
            point,
            name,
            motion: None,
            projected: None,
            time: None,
            strength: None,
        };
        if let Some(point) = self.compass.manual {
            return Some(fixed(point, "Map target".to_string()));
        }
        let view = &self.views[self.active];
        let site = view.site.as_deref()?;
        let Some(c) = cells.first() else {
            return if self.compass.lock.is_some() {
                None
            } else {
                wxdata::sites::site_by_id(site).map(|s| {
                    fixed(
                        [s.longitude as f64, s.latitude as f64],
                        format!("Radar site · {site}"),
                    )
                })
            };
        };
        let (scan, clock) = self.field_scan()?;
        let c = if let Some((station, previous)) = &self.compass.lock {
            if station != site {
                return None;
            }
            storm::matched(scan, previous).filter(|c| eligible(c))?
        } else {
            c
        };
        let time = c.time.unwrap_or(scan.time);
        let point = position(c);
        let mut reading = Reading {
            point,
            name: format!("Cell {} · {site}", c.id),
            strength: c.max_dbz,
            time: Some(time),
            motion: None,
            projected: None,
        };
        let now = if view.presented_as_live() {
            Utc::now()
        } else {
            clock
        };
        if priority::track_visible(c, &self.settings.priority_rules, now)
            && (-60..=900).contains(&(now - time).num_seconds())
        {
            if let (Some(d), Some(k)) = (c.mvt_deg, c.mvt_kt) {
                if estimate(point, d, k, 5).is_some() {
                    reading.motion = Some(format!(
                        "{} · {}",
                        geo::compass(d),
                        self.settings.priority_rules.format_track_speed(k)
                    ));
                    reading.projected = estimate(point, d, k, self.compass.lead);
                }
            }
        }
        if let Some((_, old)) = &self.compass.lock {
            if old.time != c.time {
                self.compass.lock = Some((site.to_owned(), c.clone()));
            }
        }
        Some(reading)
    }
    fn target_ui(
        &mut self,
        ui: &mut Ui,
        origin: Option<Point>,
        reading: Option<&Reading>,
        cells: &[Cell],
    ) {
        let metric = self.metric();
        let manual_value = self.compass.manual.and_then(|[lon, lat]| {
            let v = &self.views[self.active];
            if !v.show_radar
                || v.custom_product.is_some()
                || v.timeline.forecast_hour().is_some()
                || !self.station_measurement_is_painted(self.active)
            {
                return None;
            }
            let gate = wxdata::level2::sample_native_at(
                &v.volume.as_ref()?.scan,
                v.moment,
                v.tilt,
                lon,
                lat,
                v.selected_cut_ms(),
            )?;
            let value = gate.value.filter(|x| x.is_finite())?;
            Some(format!(
                "Raw {} · {value:.1} {}",
                v.moment.short_name(),
                v.moment.units()
            ))
        });
        let c = &mut self.compass;
        if let Some(t) = reading {
            let estimated = t.projected.is_some();
            fs::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(&t.name);
                    if let Some(raw) = manual_value {
                        ui.colored_label(NEON_GREEN, raw);
                    }
                    if let Some(dbz) = t.strength {
                        ui.colored_label(SUN, format!("{dbz:.0} dBZ"));
                    }
                });
                if let Some(point) = origin {
                    let (km, deg) = geo::great_circle(point, t.projected.unwrap_or(t.point));
                    let bearing = (km > 0.001).then_some(deg as f32);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 102.), Sense::hover());
                    let p = ui.painter();
                    dial(
                        p,
                        pos2(r.left() + 51., r.center().y),
                        48.,
                        bearing.map(f32::to_radians),
                    );
                    let left = r.left() + 113.;
                    for (dy, size, color, text) in [
                        (-27., 27., fs::INK, geo::fmt_distance(km, metric, 1)),
                        (
                            2.,
                            16.,
                            SUN,
                            bearing.map_or("At reference".to_string(), |a| {
                                format!(
                                    "{}  ·  {:03}° true",
                                    geo::compass(a),
                                    a.round() as i32 % 360
                                )
                            }),
                        ),
                        (
                            27.,
                            12.,
                            fs::MUTED,
                            if estimated {
                                "Estimated center"
                            } else if t.time.is_some() {
                                "Observed center"
                            } else {
                                "Straight line"
                            }
                            .into(),
                        ),
                    ] {
                        p.text(
                            pos2(left, r.center().y + dy),
                            Align2::LEFT_CENTER,
                            text,
                            FontId::proportional(size),
                            color,
                        );
                    }
                }
                if let Some(time) = t.time {
                    ui.separator();
                    ui.label(format!(
                        "Scan {} UTC  ·  {}",
                        time.format("%H:%M"),
                        t.motion
                            .as_ref()
                            .map_or("Motion unavailable".into(), |s| format!("Moving {s}"))
                    ));
                    if t.motion.is_some() {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
                            for n in [0, 5, 10, 15] {
                                let label = if n == 0 {
                                    "Scan".into()
                                } else {
                                    format!("+{n} min")
                                };
                                if ui
                                    .add_sized(
                                        [w, 36.],
                                        egui::Button::new(label).selected(c.lead == n),
                                    )
                                    .clicked()
                                {
                                    c.lead = n;
                                }
                            }
                        });
                        if estimated {
                            ui.small(format!(
                                "{} UTC estimate · not arrival time",
                                (time + chrono::Duration::minutes(c.lead)).format("%H:%M")
                            ));
                        }
                    } else {
                        c.lead = 0;
                    }
                }
            });
        } else {
            ui.colored_label(
                fs::GOLD,
                if c.lock.is_some() {
                    "Cell lost or scan unavailable. Select a new target."
                } else {
                    "Choose a point on the map to measure."
                },
            );
        }
        if cells.is_empty() && c.manual.is_none() && c.lock.is_none() {
            ui.label(
                RichText::new("No matched cell above 50 dBZ. Pick a radar return to measure it.")
                    .size(13.)
                    .color(fs::MUTED),
            );
        }
        if cells.is_empty() && c.manual.is_none() && c.lock.is_none() {
            if ui
                .add_sized(
                    [ui.available_width(), 40.],
                    egui::Button::new(
                        RichText::new(if c.pick == Pick::Target {
                            "Cancel target selection"
                        } else {
                            "Pick target on map"
                        })
                        .color(fs::BASE)
                        .strong(),
                    )
                    .fill(NEON_GREEN),
                )
                .named("Pick target")
                .clicked()
            {
                c.pick = if c.pick == Pick::Target {
                    Pick::None
                } else {
                    Pick::Target
                };
            }
            return;
        }
        ui.columns(2, |cols| {
            if cols[0]
                .add_sized(
                    [cols[0].available_width(), 40.],
                    egui::Button::new("Pick target").selected(c.pick == Pick::Target),
                )
                .named("Pick target")
                .clicked()
            {
                c.pick = Pick::Target;
            }
            let label = if cells.is_empty() {
                "Radar site".into()
            } else {
                format!("Next cell · {}", cells.len())
            };
            let w = cols[1].available_width();
            let response = cols[1].add_sized(
                [w, 40.],
                egui::Button::new(RichText::new(label).color(fs::BASE).strong()).fill(NEON_GREEN),
            );
            if response.clicked() {
                let index = if c.manual.is_some() {
                    0
                } else {
                    c.lock.as_ref().map_or(1, |(_, old)| {
                        cells
                            .iter()
                            .position(|x| x.id == old.id)
                            .map_or(0, |i| i + 1)
                    })
                };
                c.manual = None;
                c.pick = Pick::None;
                c.lead = 0;
                c.lock = cells.get(index % cells.len().max(1)).map(|x| {
                    (
                        self.views[self.active].site.clone().unwrap_or_default(),
                        x.clone(),
                    )
                });
            }
        });
        if (c.lock.is_some() || c.manual.is_some())
            && !cells.is_empty()
            && ui.link("Return to nearest cell").clicked()
        {
            c.manual = None;
            c.lock = None;
            c.lead = 0;
        }
    }
    fn origin_ui(&mut self, ui: &mut Ui, origin: Option<Point>) {
        let c = &mut self.compass;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("MEASURE FROM")
                    .color(fs::MUTED)
                    .size(11.)
                    .strong(),
            );
            ui.colored_label(NEON_GREEN, if c.gps { "Device GPS" } else { &c.source });
        });
        if let Some([lon, lat]) = origin {
            ui.small(format!("{lat:.4}°   {lon:.4}°"));
        } else {
            ui.colored_label(
                fs::GOLD,
                if self.gps_rx.is_some() {
                    "Waiting for a fresh GPS fix"
                } else {
                    "GPS unavailable. Use a map pin or retry."
                },
            );
        }
        let mut start = false;
        ui.columns(3, |cols| {
            let w = cols[0].available_width();
            if cols[0]
                .add_sized(
                    [w, 38.],
                    egui::Button::new("Set pin").selected(c.pick == Pick::Pin),
                )
                .named("Set field pin")
                .clicked()
            {
                c.pick = Pick::Pin;
            }
            if cols[1]
                .add_sized([w, 38.], egui::Button::new("GPS").selected(c.gps))
                .named("Use field GPS")
                .clicked()
            {
                c.gps = true;
                c.pick = Pick::None;
                start = self.gps_rx.is_none() || origin.is_none() || cfg!(target_os = "android");
            }
            egui::ComboBox::from_id_salt("field_places")
                .width(w)
                .selected_text("Places")
                .show_ui(&mut cols[2], |ui| {
                    if self.settings.markers.is_empty() {
                        ui.weak("No saved places");
                    }
                    if ui.button("Map center").clicked() {
                        let center = self.views[self.active].camera.center;
                        let (lon, lat) = world_to_lonlat(center.0, center.1);
                        c.pin = [lon, lat];
                        c.source = "Map pin".into();
                        c.miles = 10.;
                        c.gps = false;
                        c.pick = Pick::None;
                    }
                    for m in &self.settings.markers {
                        if ui.button(&m.name).clicked() {
                            c.gps = false;
                            c.pin = [m.lon, m.lat];
                            c.source = m.name.clone();
                            c.miles = m.alert_radius_mi;
                            c.pick = Pick::None;
                        }
                    }
                });
        });
        if start {
            self.gps_rx = None;
            self.start_lean_location();
        }
        if self.gps_rx.is_some()
            && ui
                .link("Disconnect GPS")
                .named("Disconnect field GPS")
                .clicked()
        {
            self.gps_rx = None;
            self.chase_mode = false;
            self.settings.chase_log = false;
            self.settings.gps_autoconnect = false;
            self.compass.gps = false;
            self.lean_location_failed();
        }
    }
    pub(in crate::app) fn compass_click(&mut self, point: Point, rect: Rect) -> bool {
        if !self.compass.active {
            return false;
        }
        let c = &mut self.compass;
        match c.pick {
            Pick::None if c.tab == Tab::Aim => {
                let view = &self.views[self.active];
                let at = crate::app::place_style::place_projection(&view.camera, rect);
                let tap = at(point[0], point[1]);
                let distance = |v: &Cell| at(v.lon, v.lat).distance(tap);
                let Some(cell) = c
                    .cells
                    .iter()
                    .take(16)
                    .filter(|v| distance(v) <= 15.)
                    .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                else {
                    return false;
                };
                c.manual = None;
                c.lock = Some((view.site.clone().unwrap_or_default(), cell.clone()));
                c.lead = 0;
            }
            Pick::None => return false,
            Pick::Pin => {
                c.pin = point;
                c.miles = 10.;
                c.source = "Map pin".into();
                c.gps = false;
            }
            Pick::Target => {
                c.manual = Some(point);
                c.lock = None;
                c.lead = 0;
            }
            Pick::Stop => {
                self.route_waypoints.push(point);
                self.routes.clear();
                self.route_rx = None;
                return true;
            }
        }
        c.pick = Pick::None;
        true
    }
}

impl HookEchoApp {
    pub(in crate::app) fn paint_compass(&self, p: &Painter, cam: &Camera, rect: Rect) {
        let project = crate::app::place_style::place_projection(cam, rect);
        let at = |[lon, lat]: Point| project(lon, lat);
        let c = &self.compass;
        if c.tab == Tab::Route && self.routes.is_empty() {
            geo::paint_path(p, cam, rect, &self.route_waypoints, Stroke::new(2., SUN));
        }
        let Some(origin) = self.reference() else {
            return;
        };
        let base = at(origin);
        let halo = Color32::BLACK;
        if c.miles > 0. && matches!(c.tab, Tab::Aim | Tab::Watch) {
            // Five degrees on, five off. Draw each dash without allocating a ring per frame.
            let point =
                |deg: i32| geo::destination_point(origin, deg as f64, c.miles * geo::KM_PER_MILE);
            for deg in (0..360).step_by(10) {
                let dash = [point(deg), point(deg + 5)];
                geo::paint_path(p, cam, rect, &dash, Stroke::new(1.6, NEON_GREEN));
            }
        }
        if c.tab == Tab::Aim {
            for cell in c.cells.iter().take(16) {
                let xy = at(position(cell));
                if rect.contains(xy) {
                    p.circle(xy, 6., halo, Stroke::new(2., SUN));
                    p.text(
                        xy + vec2(0., -8.),
                        Align2::CENTER_BOTTOM,
                        &cell.id,
                        FontId::proportional(13.),
                        SUN,
                    );
                }
            }
            if let Some(t) = &c.reading {
                let point = t.projected.unwrap_or(t.point);
                for (w, color) in [(4., halo), (1.7, NEON_GREEN)] {
                    geo::paint_path(p, cam, rect, &[origin, point], Stroke::new(w, color));
                }
                if t.projected.is_some() {
                    let (km, dir) = geo::great_circle(t.point, point);
                    for i in 0..8 {
                        let line = [2 * i, 2 * i + 1]
                            .map(|j| geo::destination_point(t.point, dir, km * j as f64 / 16.));
                        geo::paint_path(p, cam, rect, &line, Stroke::new(2.5, SUN));
                    }
                }
                let end = at(point);
                if rect.contains(end) {
                    let corners = [vec2(0., -10.), vec2(10., 0.), vec2(0., 10.), vec2(-10., 0.)]
                        .map(|v| end + v);
                    p.add(egui::Shape::convex_polygon(
                        corners.to_vec(),
                        SUN,
                        Stroke::new(2., halo),
                    ));
                }
            }
        }
        if rect.contains(base) {
            p.circle(base, 11., halo, Stroke::new(1.8, NEON_GREEN));
            p.circle_filled(base, 6., NEON_GREEN);
            let label = if c.gps { "GPS" } else { "Pin" };
            let label = format!(
                "{label}  ·  {}",
                geo::fmt_distance(c.miles * geo::KM_PER_MILE, self.metric(), 0)
            );
            let font = FontId::proportional(12.);
            let galley = p.layout_no_wrap(label, font, NEON_GREEN);
            let size = galley.size() + vec2(16., 9.);
            let start = base
                + vec2(
                    if base.x + size.x + 18. < rect.right() {
                        16.
                    } else {
                        -size.x - 16.
                    },
                    -size.y * 0.5,
                );
            let tag = Rect::from_min_size(start, size);
            p.rect_filled(tag, 6., halo);
            p.galley(start + vec2(8., 4.5), galley, NEON_GREEN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compass_moves_toward_reported_bearing_once() {
        let p = [-97., 35.];
        let q = estimate(p, 90., 40., 15).unwrap();
        let (km, deg) = geo::great_circle(p, q);
        assert!((km - 18.52).abs() < 0.01 && (deg - 90.).abs() < 0.01);
    }
    #[test]
    fn compass_rejects_bad_motion_or_unsupported_lead() {
        for (d, k, m) in [
            (f32::NAN, 45., 5),
            (10., -1., 10),
            (100., 0., 5),
            (360., 20., 30),
            (450., 10., 5),
        ] {
            assert!(estimate([0., 0.], d, k, m).is_none());
        }
    }
}
