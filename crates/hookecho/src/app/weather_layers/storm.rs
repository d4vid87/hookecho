//! Scan-matched storm tracks for the active radar pane. Warning polygons are
//! painted above these estimates and receive taps first.
mod arrivals;
mod ranking;

use super::{HookEchoApp, Layer};
use crate::render::mercator::{lonlat_to_world, Camera};
use crate::settings::PriorityRules;
use crate::ui::a11y::Named as _;
use crate::ui::{forecast_style as fs, priority};
use chrono::{DateTime, Utc};
use egui::{vec2, Color32, Painter, Pos2, Rect, RichText, Stroke, Ui};
use egui_phosphor::regular as ph;
use std::{sync::mpsc, time::Duration};
use wxdata::{
    clock::Instant,
    level3::{Cell, StormScan},
};

struct Request {
    target: DateTime<Utc>,
    abort: futures_util::future::AbortHandle,
    rx: mpsc::Receiver<Option<Vec<StormScan>>>,
}

impl Drop for Request {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

#[derive(Default)]
pub(super) struct State {
    site: String,
    scans: Vec<StormScan>,
    request: Option<Request>,
    checked: Vec<(DateTime<Utc>, Instant, bool)>,
    selected: Option<Cell>,
    history_hidden: bool,
    pinned_history: Vec<Cell>,
    arrivals: arrivals::Timeline,
    follow_pane: Option<usize>,
}

fn contiguous(a: &Cell, b: &Cell) -> bool {
    let (Some(t), Some(u)) = (a.time, b.time) else {
        return false;
    };
    let elapsed = (t - u).num_seconds().unsigned_abs() as f64 / 60.;
    a.id == b.id
        && elapsed <= 12.
        && crate::geo::great_circle([a.lon, a.lat], [b.lon, b.lat]).0 <= 3. + 3. * elapsed
}

pub(in crate::app) fn matched<'a>(scan: &'a StormScan, previous: &Cell) -> Option<&'a Cell> {
    let mut matches = scan.cells.iter().filter(|c| contiguous(previous, c));
    let cell = matches.next()?;
    matches.next().is_none().then_some(cell)
}

fn same_poll(a: DateTime<Utc>, b: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    // Streaming updates change the last radial timestamp within a single volume.
    a == b || [a, b].iter().all(|t| (now - *t).num_seconds().abs() <= 900)
}

impl State {
    fn scan(&self, target: DateTime<Utc>) -> Option<&StormScan> {
        self.scans
            .iter()
            .find(|s| s.time <= target && (target - s.time).num_seconds() <= 900)
    }
    fn selected<'a>(&self, scan: &'a StormScan) -> Option<&'a Cell> {
        let mut last = self.selected.as_ref()?;
        let t = last.time?;
        // Follow the same cell through cached scans, including a loop wrap.
        if t < scan.time {
            for s in self
                .scans
                .iter()
                .rev()
                .filter(|s| t < s.time && s.time < scan.time)
            {
                last = matched(s, last)?;
            }
        } else {
            for s in self
                .scans
                .iter()
                .filter(|s| scan.time < s.time && s.time < t)
            {
                last = matched(s, last)?;
            }
        }
        matched(scan, last).filter(|c| priority::cell_marker_visible(c))
    }
    fn history(&self, current: &Cell) -> Vec<Cell> {
        let Some(t) = current.time else {
            return vec![];
        };
        let mut rows = vec![current.clone()];
        let mut prev = current;
        for earlier in self.scans.iter().filter(|s| s.time < t).take(5) {
            let Some(c) = matched(earlier, prev) else {
                break;
            };
            rows.push(c.clone());
            prev = c;
        }
        rows
    }
    fn receive(&mut self, ctx: &egui::Context) {
        let Some(job) = self.request.as_ref() else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => None,
        };
        let target = job.target;
        self.request = None;
        self.checked.retain(|(t, _, _)| *t != target);
        self.checked.truncate(23);
        self.checked
            .insert(0, (target, Instant::now(), result.is_some()));
        if let Some(scans) = result {
            for s in scans {
                self.scans.retain(|existing| existing.time != s.time);
                self.scans.push(s);
            }
            self.scans
                .sort_by_key(|s| (s.time - target).num_seconds().unsigned_abs());
            self.scans.truncate(24);
            self.scans.sort_by_key(|s| std::cmp::Reverse(s.time));
        }
        ctx.request_repaint();
    }
}

impl HookEchoApp {
    fn storm_layer_source(&self) -> Option<(&str, DateTime<Utc>)> {
        if !self.layer_storm_on() && !self.compass.active {
            return None;
        }
        let v = self.views.get(self.active)?;
        let site = v.displayed_station()?;
        if Some(site) != v.site.as_deref()
            || !wxdata::sites::is_nexrad(site)
            || wxdata::sites::site_by_id(site).is_none()
        {
            return None;
        }
        if v.timeline.forecast_hour().is_some() {
            return None;
        }
        Some((site, v.presented_time().or_else(|| v.displayed_time())?))
    }

    pub(super) fn sync_layers_storm(&mut self, ctx: &egui::Context) {
        let Some((site, target)) = self.storm_layer_source() else {
            self.weather_layers.storm.request = None;
            self.weather_layers.storm.arrivals.cancel();
            self.follow_cell = None;
            return;
        };
        let site = site.to_owned();
        let display = self.weather_layers.open && self.weather_layers.focus == Layer::Storm;
        let state = &mut self.weather_layers.storm;
        if !display {
            state.arrivals.cancel();
        }
        if state.site != site {
            self.follow_cell = None;
            *state = State {
                site: site.clone(),
                ..Default::default()
            };
        }
        state.receive(ctx);
        if state.follow_pane != Some(self.active) || self.monitor.is_some() {
            self.follow_cell = None;
        }
        let view = &self.views[self.active];
        let live = view.presented_as_live() && !view.timeline.playing;
        let clock = if live { Utc::now() } else { target };
        if self.follow_cell.as_ref().is_some_and(|(_, last, _)| {
            last.time
                .is_none_or(|t| (clock - t).num_seconds().unsigned_abs() > 900)
                && state
                    .scan(target)
                    .is_none_or(|s| (clock - s.time).num_seconds().unsigned_abs() > 900)
        }) {
            self.follow_notice = Some(("Track unavailable · Follow ended".into(), Instant::now()));
            self.follow_cell = None;
        }
        if let Some(scan) = state.scan(target) {
            let selected = state.selected(scan);
            // Advance only an explicitly chosen, unambiguous SCIT track. Never infer
            // a replacement from the nearest echo when a cell disappears or splits.
            for pane in &mut self.views {
                if pane.displayed_station() == Some(site.as_str()) {
                    pane.advance_cell_motion(scan);
                }
            }
            if let Some((_, last, _)) = self.follow_cell.as_ref() {
                match selected {
                    Some(cell) if cell.id == last.id && cell.time == last.time => {}
                    Some(cell) if cell.id == last.id => {
                        let view = &mut self.views[self.active];
                        view.camera_motion.cancel();
                        view.camera.center = lonlat_to_world(cell.lon, cell.lat);
                        self.follow_cell = Some((site.clone(), cell.clone(), Instant::now()));
                    }
                    _ => {
                        self.follow_notice =
                            Some((format!("Lost {} · Follow ended", last.id), Instant::now()));
                        self.follow_cell = None;
                    }
                }
            }
            if let Some(next) = selected
                .filter(|_| {
                    state
                        .selected
                        .as_ref()
                        .is_some_and(|last| last.time != Some(scan.time))
                })
                .cloned()
            {
                state.selected = Some(next);
            }
        }
        if state
            .request
            .as_ref()
            .is_some_and(|job| (job.target - target).num_seconds().abs() > 3600)
        {
            state.request = None;
        }
        if state.request.is_some() {
            return;
        }
        let now = Utc::now();
        if let Some((_, at, ok)) = state
            .checked
            .iter()
            .find(|(t, _, _)| same_poll(*t, target, now))
        {
            let archived = (now - target).num_seconds() > 1200;
            if *ok && archived && state.scan(target).is_some() {
                return;
            }
            let interval = Duration::from_secs(60);
            if at.elapsed() < interval {
                ctx.request_repaint_after(interval.saturating_sub(at.elapsed()));
                return;
            }
        }
        let cached = state.scans.iter().map(|s| s.time).collect();
        let (tx, rx) = mpsc::channel();
        let http = self.http.clone();
        let ctx = ctx.clone();
        let abort = self.spawner.spawn_abortable(async move {
            let result = wxdata::level3::fetch_storm_scans(&http, &site, target, cached).await;
            if let Err(err) = &result {
                log::warn!("{site} storm cells: {err}");
            }
            let _ = tx.send(result.ok());
            ctx.request_repaint();
        });
        state.request = Some(Request { target, abort, rx });
    }

    fn storm_scan(&self) -> Option<(&StormScan, DateTime<Utc>)> {
        if !self.layer_storm_on() { return None; }
        self.field_scan()
    }

    pub(in crate::app) fn field_scan(&self) -> Option<(&StormScan, DateTime<Utc>)> {
        let (site, target) = self.storm_layer_source()?;
        let state = &self.weather_layers.storm;
        if site != state.site {
            return None;
        }
        let view = &self.views[self.active];
        let live = view.presented_as_live() && !view.timeline.playing;
        // Match the displayed scan even on a stalled live feed, but retire stale
        // projections against wall time. Replays age relative to the cursor.
        Some((state.scan(target)?, if live { Utc::now() } else { target }))
    }

    pub(super) fn layers_storm_subtitle(&self) -> String {
        if !self.layer_storm_on() {
            return "Motion, hail size, echo tops & VIL".into();
        }
        let Some((site, target)) = self.storm_layer_source() else {
            return "Select a local NEXRAD scan".into();
        };
        let Some((scan, _)) = self.storm_scan() else {
            let now = Utc::now();
            let failed = self
                .weather_layers
                .storm
                .checked
                .iter()
                .any(|(t, _, _)| same_poll(*t, target, now));
            return if failed {
                format!("{site} · No matching storm scan")
            } else {
                format!("{site} · Loading storm tracks…")
            };
        };
        let count = scan
            .cells
            .iter()
            .filter(|c| priority::cell_marker_visible(c))
            .count();
        let hidden = scan.cells.len() - count;
        let noun = if count == 1 { "cell" } else { "cells" };
        let time = crate::timefmt::fmt_clock(scan.time, self.settings.tz_for(Some(site)), false);
        if hidden > 0 {
            format!("{count} {noun} · {hidden} filtered · {time}")
        } else {
            format!("{site} · {count} {noun} · {time}")
        }
    }

    pub(super) fn layers_storm_detail(&mut self, ui: &mut Ui) {
        let Some((scan, target)) = self.storm_scan() else {
            fs::caption(
                ui,
                "Tracks require a matching NEXRAD storm scan within 15 minutes of the radar frame.",
            );
            if self.weather_layers.storm.request.is_none()
                && self.storm_layer_source().is_some()
                && ui.button("Retry storm scan").clicked()
            {
                self.weather_layers.storm.checked.clear();
            }
            return;
        };
        let state = &self.weather_layers.storm;
        let mut cells: Vec<_> = scan
            .cells
            .iter()
            .filter(|c| priority::cell_marker_visible(c))
            .collect();
        cells.sort_by(|a, b| {
            b.max_dbz
                .partial_cmp(&a.max_dbz)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
        });
        let rules = &self.settings.priority_rules;
        let mut choose = None;
        if cells.is_empty() {
            fs::caption(
                ui,
                if scan.cells.is_empty() {
                    "No cells identified in this scan."
                } else {
                    "No cells above 50 dBZ. Weaker cells and cells without a measured peak are hidden."
                },
            );
        } else {
            let selected = state.selected(scan).cloned();
            ui.horizontal_wrapped(|ui| {
                let time = crate::timefmt::fmt_clock(
                    scan.time,
                    self.settings.tz_for(Some(&state.site)),
                    false,
                );
                ui.label(
                    RichText::new(format!("{}  ·  {time}", state.site))
                        .size(12.)
                        .color(fs::ACCENT),
                );
            });
            choose = self.storm_ranking(ui, &cells, target, selected.as_ref());
            if ui.button("Official bulletins").clicked() {
                self.weather_layers.open = false;
                self.open_station_alerts();
                return;
            }
            if let Some(c) = selected.as_ref() {
                let motion = match (c.mvt_deg, c.mvt_kt) {
                    (Some(d), Some(k)) => format!(
                        "Moving {} at {}",
                        crate::geo::compass(d),
                        rules.format_track_speed(k)
                    ),
                    _ => "Motion unavailable".into(),
                };
                ui.label(RichText::new(motion).size(18.).strong());
                if c.mvt_deg.is_some() && c.mvt_kt.is_some()
                    && ui.button("Use cell motion").named("Use cell motion").clicked() {
                    self.use_cell_motion(c.clone());
                    return;
                }
                let following = self.follow_cell.is_some();
                let label = if following {
                    "Stop following"
                } else {
                    "Follow cell"
                };
                if ui
                    .add(egui::Button::selectable(following, (ph::CROSSHAIR, label)))
                    .named_toggle("Follow cell", following)
                    .clicked()
                {
                    if following {
                        self.follow_cell = None;
                    } else {
                        let view = &mut self.views[self.active];
                        view.camera_motion.cancel();
                        view.camera_placed = true;
                        view.recenter_on_ready = false;
                        view.camera.center = lonlat_to_world(c.lon, c.lat);
                        self.weather_layers.storm.follow_pane = Some(self.active);
                        self.follow_cell = Some((
                            self.weather_layers.storm.site.clone(),
                            c.clone(),
                            Instant::now(),
                        ));
                        self.follow_notice = None;
                    }
                }
                if ui.button("Compare four products").clicked() {
                    self.views[self.active].camera.center = lonlat_to_world(c.lon, c.lat);
                    self.weather_layers.open = false;
                    self.phone_compare(ui.ctx(), 4);
                    return;
                }
                self.show_cell_arrivals(ui, c, target);
                super::readings(
                    ui,
                    [
                        ("Est. hail size", hail(c, " in"), fs::GOLD),
                        ("Peak reflectivity", value(c.max_dbz, " dBZ"), fs::INK),
                        (
                            "Echo top · 18 dBZ",
                            c.echo_top.map_or_else(
                                || "—".into(),
                                |(v, lower)| {
                                    format!("{}{}", if lower { "≥ " } else { "" }, height(v))
                                },
                            ),
                            fs::INK,
                        ),
                        ("VIL", value(c.vil, " kg/m²"), fs::INK),
                    ],
                );
                fs::caption(
                    ui,
                    format!(
                        "Echo top at center, MSL · Cell top {}",
                        c.top_kft.map_or_else(|| "—".into(), height)
                    ),
                );
                if let (Some(deg), Some(kt)) = (c.mvt_deg, c.mvt_kt) {
                    fs::caption(ui, format!("Motion toward {deg:03.0}° · {kt:.0} kt"));
                }
                fs::caption(ui,"VIL estimates liquid water in a column of the storm. A dash means the measurement is unavailable.");
                if fs::action(ui, ph::CHART_LINE, "View storm trends", true) {
                    let point = [c.lon, c.lat];
                    self.weather_layers.storm.pinned_history = self.weather_layers.storm.history(c);
                    self.open_layer_trends(point);
                    return;
                }
            } else {
                fs::caption(ui,"Tap a cell or its track on the map, or select a cell above. Only peaks above 50 dBZ are shown.");
            }
        }
        fs::caption(
            ui,
            "Blue shows past positions. Dashed amber marks estimated motion from the scan time.",
        );
        if let Some(cell) = choose {
            self.follow_cell = None;
            self.weather_layers.storm.selected = Some(cell);
        }
        if self.analyst_open {
            ui.collapsing("Track display & quality", |ui| {
                let state = &mut self.weather_layers.storm;
                let mut history = !state.history_hidden;
                ui.checkbox(&mut history, "Past positions");
                state.history_hidden = !history;
                let rules = &mut self.settings.priority_rules;
                ui.checkbox(&mut rules.track_line, "Projections");
                ui.checkbox(&mut rules.track_time_points, "Time marks");
                ui.add(
                    egui::Slider::new(&mut rules.track_horizon_min, 15..=60)
                        .step_by(15.)
                        .text("Lead · min"),
                );
                ui.add(egui::Slider::new(&mut rules.track_min_dbz, 50.0..=70.0).text("Min dBZ"));
                ui.add(egui::Slider::new(&mut rules.track_age_min, 1..=60).text("Age · min"));
                ui.add(egui::Slider::new(&mut rules.track_error_nm, 0.5..=20.).text("Error · nm"));
            });
        }
    }

    pub(in crate::app) fn layers_storm_history(&self, ui: &mut Ui) -> bool {
        let state = &self.weather_layers.storm;
        let rows = &state.pinned_history;
        let Some(current) = rows.first() else {
            return false;
        };
        let tz = self.settings.tz_for(Some(&state.site));
        fs::section(
            ui,
            ph::CHART_LINE,
            &format!("{} · Cell {}", state.site, current.id),
        );
        fs::card(ui, |ui| {
            egui::Grid::new("layers_storm_history")
                .spacing(vec2(12., 6.))
                .show(ui, |ui| {
                    for l in ["Scan", "Hail (in)", "dBZ", "VIL"] {
                        ui.colored_label(fs::ACCENT, l);
                    }
                    ui.end_row();
                    for c in rows.iter().rev() {
                        let Some(time) = c.time else { continue };
                        ui.label(crate::timefmt::fmt_clock(time, tz, false));
                        ui.label(hail(c, ""));
                        ui.label(value(c.max_dbz, ""));
                        ui.label(value(c.vil, ""));
                        ui.end_row();
                    }
                });
        });
        fs::caption(
            ui,
            "Saved at selection · VIL in kg/m². ProbSevere uses its own storm IDs and clock.",
        );
        true
    }
}

fn height(kft: f32) -> String {
    let ft = (kft * 1000.).round() as i32;
    if ft < 1000 {
        format!("{ft} ft")
    } else {
        format!("{},{:03} ft", ft / 1000, ft % 1000)
    }
}

fn value(v: Option<f32>, unit: &str) -> String {
    v.map_or_else(|| "—".into(), |n| format!("{n:.0}{unit}"))
}
fn hail(c: &Cell, unit: &str) -> String {
    c.hail_in.map_or_else(
        || "—".into(),
        |n| format!("{}{n:.2}{unit}", if c.hail_below { "<" } else { "" }),
    )
}

const ICE: Color32 = Color32::from_rgb(134, 222, 247);
const DARK: Color32 = Color32::from_rgb(9, 23, 36);

fn distance2(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = ((point - a).dot(d) / d.length_sq().max(0.0001)).clamp(0., 1.);
    point.distance_sq(a + d * t)
}

// Share exactly the same geometry and quality gates between paint and hit testing.
struct Path {
    center: Pos2,
    past: Vec<Pos2>,
    future: Vec<(Pos2, u16)>,
}
impl Path {
    fn new(
        c: &Cell,
        rules: &PriorityRules,
        target: DateTime<Utc>,
        history: bool,
        cam: &Camera,
        rect: Rect,
    ) -> Self {
        let screen = |lon: f64, lat: f64| {
            let (x, y) =
                cam.world_to_screen(lonlat_to_world(lon, lat), (rect.width(), rect.height()));
            rect.min + vec2(x, y)
        };
        let center = screen(c.lon, c.lat);
        let mut past = Vec::new();
        if history {
            past.extend(c.past_track.iter().map(|&(lon, lat)| screen(lon, lat)));
            past.push(center);
        }
        let mut future = Vec::new();
        if rules.track_line && priority::track_visible(c, rules, target) {
            future.push((center, 0));
            for f in c
                .track
                .iter()
                .take_while(|f| f.minutes <= rules.track_horizon_min.clamp(15, 60))
            {
                let p = screen(f.lon, f.lat);
                if !p.is_finite() {
                    break;
                }
                future.push((p, f.minutes));
            }
        }
        Self {
            center,
            past,
            future,
        }
    }

    fn hit(&self, point: Pos2) -> Option<f32> {
        let center = self.center.distance_sq(point);
        if center <= super::super::tap_r2(16.) {
            return Some(center.sqrt() - 30.);
        }
        let d = self
            .past
            .windows(2)
            .map(|w| distance2(point, w[0], w[1]))
            .chain(
                self.future
                    .windows(2)
                    .map(|w| distance2(point, w[0].0, w[1].0)),
            )
            .reduce(f32::min)?;
        (d <= super::super::tap_r2(9.)).then_some(d.sqrt())
    }

    fn paint(&self, p: &Painter, rect: Rect, id: &str, selected: bool, marks: bool) {
        if !self.center.is_finite() {
            return;
        }
        let width = if selected { 2.5 } else { 1.6 };
        for pair in self.past.windows(2) {
            let line = [pair[0], pair[1]];
            p.line_segment(line, Stroke::new(width + 2., DARK));
            p.line_segment(line, Stroke::new(width, ICE));
        }
        let mut last_label = Rect::from_center_size(self.center, vec2(39., 23.));
        for pair in self.future.windows(2) {
            let (to, minutes) = pair[1];
            let from = pair[0].0;
            let line = to - from;
            let length = line.length();
            if !length.is_finite() || length < 0.01 {
                continue;
            }
            // Bound dashed geometry to the visible pane even at street zoom.
            let unit = line / length;
            let mid = (rect.center() - from).dot(unit);
            let radius = rect.size().length() * 0.5 + 3.;
            let start = (mid - radius).max(0.);
            let end = (mid + radius).min(length);
            if start >= end {
                continue;
            }
            let points = [from + unit * start, from + unit * end];
            p.line_segment(points, Stroke::new(width + 2., DARK.gamma_multiply(0.7)));
            p.extend(egui::Shape::dashed_line(
                &points,
                Stroke::new(width, fs::GOLD),
                7.,
                5.,
            ));
            if marks && rect.contains(to) {
                p.circle(
                    to,
                    if selected { 5. } else { 3. },
                    DARK,
                    Stroke::new(1.8, fs::GOLD),
                );
                let label = Rect::from_center_size(to + vec2(0., -17.), vec2(41., 17.));
                if selected && rect.contains_rect(label) && !last_label.intersects(label) {
                    p.rect_filled(label, 5., DARK);
                    p.text(
                        label.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("+{minutes}m"),
                        egui::FontId::proportional(11.5),
                        fs::GOLD,
                    );
                    last_label = label;
                }
            }
        }
        if rect.expand(16.).contains(self.center) {
            let tag = Rect::from_center_size(self.center, vec2(30., 21.));
            p.rect(
                tag,
                6.,
                if selected { ICE } else { DARK },
                Stroke::new(1.4, ICE),
                egui::StrokeKind::Inside,
            );
            p.text(
                self.center,
                egui::Align2::CENTER_CENTER,
                id,
                egui::FontId::proportional(13.),
                if selected { DARK } else { ICE },
            );
        }
    }
}

impl HookEchoApp {
    // Keep METAR labels clear of track points, including the +15/+30 tags.
    pub(in crate::app) fn reserve_storm_labels(
        &self,
        cam: &Camera,
        rect: Rect,
        blocked: &mut Vec<Rect>,
    ) {
        let Some((scan, target)) = self.storm_scan() else {
            return;
        };
        for cell in scan
            .cells
            .iter()
            .filter(|c| priority::cell_marker_visible(c))
        {
            let path = Path::new(
                cell,
                &self.settings.priority_rules,
                target,
                false,
                cam,
                rect,
            );
            for pos in std::iter::once(path.center).chain(path.future.iter().skip(1).map(|p| p.0)) {
                if rect.contains(pos) {
                    blocked.push(Rect::from_center_size(pos, vec2(44., 40.)));
                }
            }
        }
    }

    pub(in crate::app) fn paint_storm_layer(
        &self,
        p: &Painter,
        idx: usize,
        rect: Rect,
        cam: &Camera,
    ) {
        if idx != self.active {
            return;
        }
        let Some((scan, target)) = self.storm_scan() else {
            return;
        };
        let rules = &self.settings.priority_rules;
        let state = &self.weather_layers.storm;
        let selected = state.selected(scan);
        let p = p.with_clip_rect(rect);
        for c in scan
            .cells
            .iter()
            .filter(|c| priority::cell_marker_visible(c) && selected.is_none_or(|s| s.id != c.id))
            .chain(selected)
        {
            let path = Path::new(c, rules, target, !state.history_hidden, cam, rect);
            path.paint(
                &p,
                rect,
                &c.id,
                selected.is_some_and(|s| s.id == c.id),
                rules.track_time_points,
            );
        }
    }

    pub(in crate::app) fn storm_layer_hit(
        &self,
        idx: usize,
        pos: Pos2,
        rect: Rect,
        cam: &Camera,
    ) -> Option<Cell> {
        if idx != self.active {
            return None;
        }
        let (scan, target) = self.storm_scan()?;
        let rules = &self.settings.priority_rules;
        let state = &self.weather_layers.storm;
        let hit = scan
            .cells
            .iter()
            .filter(|c| priority::cell_marker_visible(c))
            .filter_map(|c| {
                let path = Path::new(c, rules, target, !state.history_hidden, cam, rect);
                path.hit(pos).map(|d| (d, c))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        hit.map(|(_, c)| c.clone())
    }

    pub(in crate::app) fn select_layer_cell(&mut self, cell: Cell) {
        self.follow_cell = None;
        self.weather_layers.storm.selected = Some(cell);
        self.detail = None;
        self.cell_popup = None;
        self.warning_popup = None;
        self.inspect_weather_layer(Layer::Storm);
    }
}

impl crate::view::MapView {
    pub(crate) fn advance_cell_motion(&mut self, scan: &StormScan) {
        let Some(origin) = self.motion_origin.as_ref() else { return };
        let Some(last) = origin.cell.as_deref() else { return };
        if scan.time <= origin.observed || !origin.matches(self)
            || self.presented_time().is_none_or(|t| t < scan.time || t >= origin.until) {
            return;
        }
        let next = matched(scan, last).filter(|cell| cell.time == Some(scan.time));
        let vector = next.and_then(|cell| Some((cell, cell.mvt_deg?, cell.mvt_kt?)))
            .filter(|(_, d, k)| (0.0..360.0).contains(d) && *k > 1. && *k <= 200.);
        if let Some((cell, direction, speed)) = vector {
            let origin = self.motion_origin.as_mut().unwrap();
            origin.observed = scan.time;
            origin.until = scan.time + chrono::Duration::minutes(15);
            origin.cell = Some(Box::new(cell.clone()));
            origin.direction = direction;
            origin.speed = speed;
            self.storm_dir_deg = direction;
            self.storm_speed_kt = speed;
        } else {
            self.clear_storm_motion();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_sweeps_share_a_poll_but_archive_jumps_do_not() {
        let now = DateTime::UNIX_EPOCH;
        assert!(same_poll(now, now - chrono::Duration::seconds(20), now));
        assert!(!same_poll(now, now - chrono::Duration::minutes(30), now));
    }
    #[test]
    fn loop_wrap_validates_intermediate_scans_and_preserves_pinned_history() {
        let mut state = State::default();
        for minutes in [20, 10, 0] {
            let time = DateTime::UNIX_EPOCH + chrono::Duration::minutes(minutes);
            state.scans.push(StormScan {
                time,
                cells: vec![Cell {
                    id: "H0".into(),
                    time: Some(time),
                    max_dbz: Some(60.),
                    ..Default::default()
                }],
            });
        }
        state.selected = Some(state.scans[0].cells[0].clone());
        state.pinned_history = state.history(state.selected.as_ref().unwrap());
        assert!(state.selected(&state.scans[2]).is_some());
        state.scans[1].cells.clear();
        assert!(state.selected(&state.scans[2]).is_none());
        assert_eq!(state.pinned_history.len(), 3);
    }
    #[test]
    fn tracks_are_tappable_past_and_future() {
        let path = Path {
            center: Pos2::ZERO,
            past: vec![egui::pos2(-80., 0.), Pos2::ZERO],
            future: vec![(Pos2::ZERO, 0), (egui::pos2(100., 20.), 15)],
        };
        assert!(path.hit(egui::pos2(-55., 4.)).is_some());
        assert!(path.hit(egui::pos2(50., 12.)).is_some());
        assert!(path.hit(egui::pos2(110., 75.)).is_none());
    }
    #[test]
    fn matching_rejects_future_stale_and_reused_ids() {
        let t = DateTime::UNIX_EPOCH;
        let state = State {
            scans: vec![StormScan {
                time: t,
                cells: vec![],
            }],
            ..Default::default()
        };
        assert!(state.scan(t - chrono::Duration::seconds(1)).is_none());
        assert!(state.scan(t + chrono::Duration::minutes(16)).is_none());
        assert!(state.scan(t).is_some());
        let a = Cell {
            id: "H0".into(),
            time: Some(t),
            ..Default::default()
        };
        let b = Cell {
            time: Some(t + chrono::Duration::minutes(6)),
            lat: 0.1,
            ..a.clone()
        };
        assert!(contiguous(&a, &b));
        assert!(!contiguous(
            &a,
            &Cell {
                lat: 5.,
                ..b.clone()
            }
        ));
        assert!(!contiguous(
            &a,
            &Cell {
                id: "M0".into(),
                ..b
            }
        ));
    }
}
