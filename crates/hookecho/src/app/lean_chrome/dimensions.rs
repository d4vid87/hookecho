//! The two sampling workspaces share the map's station, pin, acquisition cut,
//! product palette and timeline. Never infer weather from rendered pixels.
use super::HookEchoApp;
use crate::{
    app::display_units,
    colormap::ColorTable,
    geo::destination_point,
    render::mercator::world_to_lonlat,
    settings::RadarDataLevel,
    timefmt::fmt_clock,
    timeline::Timeline,
    ui::a11y::{record_target, Named as _},
    workspace_style::{Colorway, Ink},
};
use chrono::{DateTime, Utc};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Rect, Sense, Stroke, StrokeKind, Ui,
};
use std::sync::{Arc, Weak};
use wxdata::{
    clock::Instant,
    level2::{self, Moment, NativeGateSample, Scan},
    tz::Tz,
};

type Point = [f64; 2];
type Gate = Option<NativeGateSample>;

fn value(gate: Gate) -> Option<f32> {
    gate.filter(|g| !g.folded && !g.below_threshold)?
        .value
        .filter(|v| v.is_finite())
}

fn missing(gate: Gate) -> &'static str {
    match gate {
        None => "No coverage",
        Some(g) if g.folded => "Range folded",
        Some(_) => "Below threshold",
    }
}

fn color(table: &ColorTable, v: f32, fallback: Color32) -> Color32 {
    table
        .sample(v)
        .map_or(fallback, |[r, g, b, _]| Color32::from_rgb(r, g, b))
}

struct Product {
    moment: Moment,
    factor: f32,
    units: &'static str,
    table: ColorTable,
    tz: Option<Tz>,
}

impl Product {
    fn name(&self) -> &'static str {
        match self.moment {
            Moment::Velocity => "Raw VEL",
            _ => self.moment.short_name(),
        }
    }

    fn number(&self, v: f32) -> String {
        let decimals = if self.moment == Moment::CorrelationCoefficient {
            3
        } else {
            1
        };
        format!("{:.decimals$}", v * self.factor)
    }

    fn display(&self, gate: Gate) -> String {
        value(gate).map_or_else(|| "—".into(), |v| self.number(v))
    }
}

fn label(
    p: &Painter,
    x: f32,
    y: f32,
    align: Align2,
    text: impl ToString,
    size: f32,
    ink: Color32,
) -> Rect {
    p.text(pos2(x, y), align, text, FontId::proportional(size), ink)
}

fn shade(p: &Painter, r: Rect, a: Color32, b: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.left_top(), a);
    mesh.colored_vertex(r.right_top(), a);
    mesh.colored_vertex(r.left_bottom(), b);
    mesh.colored_vertex(r.right_bottom(), b);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    p.add(mesh);
}

fn guides(p: &Painter, plot: Rect, c: Ink, steps: usize, tick: impl Fn(f32) -> String) {
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let y = plot.bottom() - t * plot.height();
        p.hline(
            plot.x_range(),
            y,
            Stroke::new(1., c.border.gamma_multiply(0.55)),
        );
        label(
            p,
            plot.left() - 8.,
            y,
            Align2::RIGHT_CENTER,
            tick(t),
            10.5,
            c.muted(),
        );
    }
}

impl HookEchoApp {
    fn dimensions_ink(&self, ascent: bool) -> Ink {
        let mut ink = self.settings.colorway.ink();
        if self.settings.colorway == Colorway::Midnight {
            ink.accent = if ascent {
                Color32::from_rgb(208, 182, 255)
            } else {
                crate::workspace_style::MIDNIGHT_ACCENT
            };
        }
        ink
    }

    fn sample_point(&self, pane: usize) -> Point {
        self.analysis_pin.unwrap_or_else(|| {
            let (x, y) = self.views[pane].camera.center;
            world_to_lonlat(x.rem_euclid(1.), y).into()
        })
    }

    fn sample_product(&self, pane: usize) -> Result<Product, &'static str> {
        let view = &self.views[pane];
        if !view.show_radar || view.site.is_none() || view.timeline.forecast_hour().is_some() {
            return Err("Select a station scan to sample radar.");
        }
        if view.custom_product.is_some() || view.moment == Moment::SpecificDifferentialPhase {
            return Err("Select a measured product like REF or VEL.");
        }
        let (factor, units) = display_units(view.moment, &self.settings);
        Ok(Product {
            moment: view.moment,
            factor,
            units,
            table: view
                .appearance
                .table(&self.palettes, view.moment, self.settings.theme),
            tz: self.settings.tz_for(view.site.as_deref()),
        })
    }

    fn matching_scan(&self, pane: usize) -> bool {
        let v = &self.views[pane];
        v.displayed_station() == v.site.as_deref()
            && !v.product_unavailable()
            && !self.lightweight_waiting_for_fresh_radar(pane)
            && self.station_measurement_is_painted(pane)
    }
}

// A slot follows its scan allocation, including revisions of a partial live scan.
// Keep only sampled scalars so this UI cannot pin volumes in the decoder cache.
#[derive(Clone)]
struct SampleKey {
    scan: Weak<Scan>,
    point: Point,
    moment: Moment,
    cut: Option<i64>,
}

impl SampleKey {
    fn new(scan: &Arc<Scan>, point: Point, moment: Moment, cut: Option<i64>) -> Self {
        Self {
            scan: Arc::downgrade(scan),
            point,
            moment,
            cut,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.scan.ptr_eq(&other.scan)
            && self.point == other.point
            && self.moment == other.moment
            && self.cut == other.cut
    }
}

#[derive(Clone)]
struct Reading {
    key: SampleKey,
    angle: f32,
    gate: Gate,
}

struct Slot {
    time: Option<DateTime<Utc>>,
    loaded: bool,
    gate: Gate,
}

impl Slot {
    fn clock(&self, tz: Option<Tz>) -> String {
        self.time
            .map_or_else(|| "—".into(), |t| fmt_clock(t, tz, false))
    }
}

// Keep the x-axis stable during one drag, even when scrubbing leaves the live loop.
fn window(t: &Timeline, count: usize) -> std::ops::Range<usize> {
    let Some((first, last)) = t.loop_bounds() else {
        return 0..0;
    };
    let head = t.playhead.min(t.frames.len() - 1);
    let start = first.min(head);
    let end = last.max(head) + 1;
    let left = head
        .saturating_sub(count / 2)
        .min(end.saturating_sub(count))
        .max(start);
    left..end.min(left + count)
}

impl HookEchoApp {
    fn pulse_samples(&self, pane: usize, ui: &Ui, range: std::ops::Range<usize>, angle: f32) -> Vec<Slot> {
        let view = &self.views[pane];
        let point = self.sample_point(pane);
        let id = ui.id().with("pulse_gates");
        let old = ui
            .data_mut(|d| d.remove_temp::<Vec<Reading>>(id))
            .unwrap_or_default();
        let mut cache = Vec::with_capacity(range.len());
        let mut slots = Vec::with_capacity(range.len());
        let live = view.live_head_id();
        for frame in &view.timeline.frames[range] {
            let mut slot = Slot {
                time: frame.date_time(),
                loaded: false,
                gate: None,
            };
            let shown = view.displays_frame(frame);
            let scan = if frame.site() != view.site.as_deref() {
                None
            } else if shown {
                view.volume.as_ref().map(|v| v.scan.clone())
            } else if live.as_ref() == Some(frame) {
                view.live_head.as_ref().map(|v| v.scan.clone())
            } else {
                self.scan_cache
                    .peek(frame.name())
                    .cloned()
                    .or_else(|| view.recent_scan(frame.name()))
            };
            if let Some(scan) = scan {
                let cut = if shown { view.selected_cut_ms() } else { None };
                let key = SampleKey::new(&scan, point, view.moment, cut);
                let cached = old.iter().find(|r| r.key.matches(&key) && r.angle == angle);
                if cached.is_some() || !self.gesture_live {
                    // Tilt indices shift across VCPs. Only compare like elevations.
                    slot.gate = if let Some(r) = cached {
                        r.gate
                    } else {
                        level2::elevation_angles(&scan)
                            .iter()
                            .position(|a| (*a - angle).abs() < 0.15)
                            .and_then(|tilt| {
                                level2::sample_native_at(
                                    &scan,
                                    view.moment,
                                    tilt,
                                    point[0],
                                    point[1],
                                    cut,
                                )
                            })
                    };
                    slot.loaded = true;
                    if let Some(g) = slot.gate {
                        slot.time = Some(g.collected_at);
                    }
                    cache.push(Reading {
                        key,
                        angle,
                        gate: slot.gate,
                    });
                }
            }
            slots.push(slot);
        }
        ui.data_mut(|d| d.insert_temp(id, cache));
        slots
    }

    pub(super) fn pulse_panel(&mut self, pane: usize, ui: &mut Ui, compact: bool) {
        let rect = ui.max_rect();
        let c = self.dimensions_ink(false);
        let p = ui.painter_at(rect);
        shade(&p, rect, c.surface, c.bg);
        let compact = compact || rect.width() < 620.;
        let r = rect.shrink2(if compact {
            vec2(12., 9.)
        } else {
            vec2(24., 17.)
        });
        let view = &self.views[pane];
        let title = if self.analysis_pin.is_some() {
            "AT PIN"
        } else {
            "AT CENTER"
        };
        let product = match self.sample_product(pane) {
            Ok(product) => product,
            Err(reason) => {
                label(
                    &p,
                    r.center().x,
                    r.center().y,
                    Align2::CENTER_CENTER,
                    reason,
                    13.,
                    c.muted(),
                );
                return;
            }
        };
        let graph = if compact {
            r.with_min_y(r.top() + 52.)
        } else {
            r.with_min_x(r.left() + (r.width() * 0.27).clamp(215., 315.))
        };
        let plot = graph
            .shrink2(vec2(0., 4.))
            .with_min_x(graph.left() + 32.)
            .with_min_y(graph.top() + if compact { 6. } else { 38. })
            .with_max_y(graph.bottom() - 23.);
        let id = ui.id().with("pulse_time");
        let response = ui
            .interact(graph, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let t = &view.timeline;
        let range = window(t, if self.phone_active && compact { 11 } else { 24 });
        let fixed = ui.data(|d| d.get_temp::<std::ops::Range<usize>>(id));
        let range = if response.dragged() || response.drag_stopped() {
            fixed
                .filter(|r| r.end <= t.frames.len() && !r.is_empty())
                .unwrap_or(range)
        } else {
            range
        };
        ui.data_mut(|d| d.insert_temp(id, range.clone()));
        let angle = view
            .volume
            .as_ref()
            .filter(|_| view.displayed_station() == view.site.as_deref())
            .and_then(|v| v.elevations.get(view.tilt))
            .copied();
        let slots = self.pulse_samples(pane, ui, range.clone(), angle.unwrap_or(0.5));
        let peak = slots
            .iter()
            .filter_map(|s| Some((value(s.gate)?, s)))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let current = slots
            .iter()
            .enumerate()
            .find(|(i, _)| view.displays_frame(&t.frames[range.start + i]));
        let painted = self.matching_scan(pane);
        let selected = current
            .filter(|(_, s)| painted && s.loaded)
            .map(|(i, s)| (i, s.gate));
        let gate = selected.and_then(|(_, g)| g);
        let name = product.name();
        let unit = product.units;
        let readout = product.display(gate);
        let top = r.top();
        let x = r.left();
        let status = if self.gesture_live && self.analysis_pin.is_none() {
            "Release to sample"
        } else if selected.is_none() {
            "Waiting for scan"
        } else {
            missing(gate)
        };
        let peak_line = peak.map_or_else(
            || if compact { status } else { "No peak sampled" }.to_string(),
            |(v, s)| {
                format!(
                    "Peak {} {unit}  ·  {}",
                    product.number(v),
                    s.clock(product.tz)
                )
            },
        );
        let summary = format!("{name}  ·  {title}");
        if compact {
            label(
                &p,
                x,
                top + 7.,
                Align2::LEFT_CENTER,
                summary,
                10.5,
                c.accent,
            );
            let readout = label(
                &p,
                x,
                top + 31.,
                Align2::LEFT_CENTER,
                format!("{readout} {unit}"),
                if r.width() < 307. { 18. } else { 21. },
                c.text,
            );
            label(
                &p,
                r.right(),
                top + 7.,
                Align2::RIGHT_CENTER,
                "Echo history",
                13.,
                c.text,
            );
            let summary = if r.right() - readout.right() < 165. {
                peak.map_or_else(
                    || status.to_owned(),
                    |(v, _)| format!("Peak {} {unit}", product.number(v)),
                )
            } else {
                peak_line
            };
            label(
                &p,
                r.right(),
                top + 31.,
                Align2::RIGHT_CENTER,
                summary,
                11.,
                c.muted(),
            );
        } else {
            label(
                &p,
                x,
                top + 10.,
                Align2::LEFT_CENTER,
                summary,
                12.,
                c.accent,
            );
            let readout_size = if readout.len() >= 6 { 38. } else { 44. };
            let center = top + 0.39 * r.height();
            let n = label(
                &p,
                x,
                center,
                Align2::LEFT_CENTER,
                &readout,
                readout_size,
                c.text,
            );
            label(
                &p,
                n.right() + 7.,
                center + 8.,
                Align2::LEFT_CENTER,
                unit,
                18.,
                c.muted(),
            );
            label(
                &p,
                x,
                top + 0.68 * r.height(),
                Align2::LEFT_CENTER,
                peak_line,
                13.,
                c.muted(),
            );
            let stamp = gate.map_or_else(
                || status.to_string(),
                |g| fmt_clock(g.collected_at, product.tz, true),
            );
            label(
                &p,
                x,
                r.bottom() - 11.,
                Align2::LEFT_CENTER,
                stamp,
                14.,
                c.text,
            );
            label(
                &p,
                graph.left(),
                top + 10.,
                Align2::LEFT_CENTER,
                "Echo history",
                17.,
                c.text,
            );
            let info = angle.map_or_else(
                || "Station history".into(),
                |a| {
                    format!(
                        "{} of {} loaded   ·   {a:.1}°",
                        slots.iter().filter(|s| s.loaded).count(),
                        slots.len()
                    )
                },
            );
            label(
                &p,
                r.right(),
                top + 10.,
                Align2::RIGHT_CENTER,
                info,
                12.,
                c.muted(),
            );
        }
        if !plot.is_positive() {
            return;
        }
        if slots.is_empty() {
            label(
                &p,
                plot.center().x,
                plot.center().y,
                Align2::CENTER_CENTER,
                "Waiting for the station timeline",
                12.,
                c.muted(),
            );
            return;
        }
        let hovered = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos());
        let step = plot.width() / slots.len() as f32;
        let hot = hovered.map(|pos| (((pos.x - plot.left()) / step) as usize).min(slots.len() - 1));
        history_chart(&p, plot, &slots, &product, c, selected.map(|(i, _)| i), hot);
        record_target(&response, "Scrub echo history");
        record_target(&response, &format!("History pane {} · {name} · {readout} {unit}", pane + 1));
        response.widget_info(|| {
            egui::WidgetInfo::slider(true, t.playhead as f64, "Scrub echo history")
        });
        if let Some(i) = hot {
            let s = &slots[i];
            let reading = if !s.loaded {
                "Select to load".into()
            } else if value(s.gate).is_none() {
                missing(s.gate).to_owned()
            } else {
                format!("{name}  {} {unit}", product.display(s.gate))
            };
            response
                .clone()
                .on_hover_text_at_pointer(format!("{}   ·   {reading}", s.clock(product.tz)));
        }
        if let Some(i) = hot.filter(|_| response.clicked() || response.dragged()) {
            let index = range.start + i;
            if index != t.playhead || t.playing {
                self.active = pane;
                self.autoplay_pending = false;
                let timeline = &mut self.views[pane].timeline;
                let replay = timeline.replay;
                timeline.scrub_to(index, 0.);
                // A pin scrub stays inside the selected replay. Resuming the loop
                // should not unexpectedly replace it with the whole archive day.
                if let Some((start, end)) = replay.filter(|&(a, b)| (a..=b).contains(&index)) {
                    timeline.replay = Some((start, end));
                    timeline.following = false;
                }
                crate::platform::haptic(crate::platform::Haptic::Tick);
            }
        }
    }
}

fn history_chart(
    p: &Painter,
    plot: Rect,
    slots: &[Slot],
    product: &Product,
    c: Ink,
    selected: Option<usize>,
    hot: Option<usize>,
) {
    let (mut min, mut max) = match product.moment {
        Moment::Reflectivity => (0., 80.),
        Moment::Velocity => (-30., 30.),
        Moment::CorrelationCoefficient => (0., 1.),
        moment => moment.value_range(),
    };
    for v in slots.iter().filter_map(|s| value(s.gate)) {
        min = min.min(v);
        max = max.max(v);
    }
    guides(p, plot, c, if plot.height() < 69. { 2 } else { 4 }, |t| {
        let n = (min + t * (max - min)) * product.factor;
        if product.moment == Moment::CorrelationCoefficient {
            format!("{n:.2}")
        } else {
            format!("{n:.0}")
        }
    });
    let step = plot.width() / slots.len() as f32;
    let every = (42. / step).ceil() as usize;
    for (i, s) in slots.iter().enumerate() {
        let x = plot.left() + (i as f32 + 0.5) * step;
        let on = selected == Some(i);
        let hot = hot == Some(i);
        let track = Rect::from_center_size(
            pos2(x, plot.center().y),
            vec2((step * 0.85).min(80.), plot.height() + 8.),
        );
        if on || hot {
            p.rect_filled(
                track,
                6,
                c.text.gamma_multiply(if on { 0.09 } else { 0.05 }),
            );
            p.rect_stroke(
                track,
                6,
                Stroke::new(1., if on { c.accent } else { c.muted() }),
                StrokeKind::Inside,
            );
        }
        let width = (step * 0.64).min(65.);
        if let Some(v) = value(s.gate) {
            let y =
                egui::remap_clamp(v, min..=max, plot.bottom()..=plot.top()).min(plot.bottom() - 2.);
            let bar = Rect::from_min_max(
                pos2(x - width * 0.5, y),
                pos2(x + width * 0.5, plot.bottom()),
            );
            let ink = color(&product.table, v, c.muted()).gamma_multiply(if on || hot {
                1.
            } else {
                0.8
            });
            shade(p, bar, ink, ink.lerp_to_gamma(c.surface, 0.85));
            p.hline(bar.x_range(), y, Stroke::new(1., ink));
        } else {
            let color = if s.loaded { c.muted() } else { c.border };
            p.hline(
                (x - width * 0.24)..=(x + width * 0.24),
                plot.bottom() - 1.,
                Stroke::new(2., color),
            );
        }
        if i % every == 0 {
            let clock = s.clock(product.tz);
            let short = clock
                .split_whitespace()
                .next()
                .unwrap_or("—")
                .trim_end_matches('Z');
            let x = x.clamp(plot.left(), plot.right().max(plot.left() + 16.) - 16.);
            label(
                p,
                x,
                plot.bottom() + 16.,
                Align2::CENTER_CENTER,
                short,
                11.,
                if on { c.text } else { c.muted() },
            );
        }
    }
}

#[derive(Clone)]
struct Tilt {
    index: usize,
    angle: f32,
    gate: Gate,
}

struct Column {
    key: SampleKey,
    tilts: Vec<Tilt>,
}

impl Column {
    fn new(key: SampleKey, scan: &Scan, elevations: &[f32]) -> Self {
        let [lon, lat] = key.point;
        let tilts = elevations
            .iter()
            .enumerate()
            .filter_map(|(index, &angle)| {
                let sample = level2::native_gate_sampler(scan, key.moment, index, key.cut)?;
                Some(Tilt {
                    index,
                    angle,
                    gate: sample(lon, lat),
                })
            })
            .collect();
        Self { key, tilts }
    }
}

fn height(gate: Gate) -> String {
    gate.map_or_else(
        || "—".into(),
        |g| format!("{:.2}", g.beam_height_ft / 3280.84),
    )
}

impl HookEchoApp {
    fn ascent_column(&self, pane: usize, ui: &Ui) -> Result<Arc<Column>, &'static str> {
        let view = &self.views[pane];
        if !view.site.as_deref().is_some_and(wxdata::sites::is_nexrad) {
            return Err("Select a NEXRAD station to see tilts.");
        }
        let Some(volume) = view.volume.as_ref().filter(|_| self.matching_scan(pane)) else {
            return Err("Waiting for a matching radar scan.");
        };
        if view.painted_nexrad_level() != Some(RadarDataLevel::LevelII) {
            return Err("Multiple tilts require Level II.");
        }
        let id = egui::Id::new("ascent_column");
        let key = SampleKey::new(
            &volume.scan,
            self.sample_point(pane),
            view.moment,
            view.selected_cut_ms(),
        );
        if let Some(cached) = ui
            .data(|d| d.get_temp::<Arc<Column>>(id))
            .filter(|p| p.key.matches(&key))
        {
            return Ok(cached);
        }
        if self.gesture_live {
            return Err("Release the map to sample.");
        }
        let column = Arc::new(Column::new(key, &volume.scan, &volume.elevations));
        ui.data_mut(|d| d.insert_temp(id, column.clone()));
        Ok(column)
    }

    fn ascent_pick(&mut self, pane: usize, index: usize) {
        self.active = pane;
        let v = &mut self.views[pane];
        v.follow_low_cut = false;
        v.cut_selection = None;
        if v.timeline.cut_playback {
            v.timeline.enable_cut_playback(false);
        }
        v.tilt = index;
        v.clamp_tilt();
        v.clamp_tilt_to_moment();
    }

    pub(super) fn ascent_panel(&mut self, pane: usize, ui: &mut Ui, compact: bool) {
        let rect = ui.max_rect();
        // A landscape phone with room for a side panel can use the vertical list.
        let compact = compact && rect.height() < 245.;
        let c = self.dimensions_ink(true);
        let p = ui.painter_at(rect);
        shade(&p, rect, c.surface, c.bg);
        let r = rect.shrink2(if compact {
            vec2(12., 7.)
        } else {
            vec2(18., 16.)
        });
        let top = r.top();
        let x = r.left();
        let view = &self.views[pane];
        let tracker = if self.analysis_pin.is_some() {
            "Pin"
        } else {
            "Center"
        };
        label(
            &p,
            x,
            top + 13.,
            Align2::LEFT_CENTER,
            "Storm profile",
            if compact { 16. } else { 23. },
            c.text,
        );
        let result = self
            .sample_product(pane)
            .and_then(|product| self.ascent_column(pane, ui).map(|column| (product, column)));
        let (product, column) = match result {
            Ok(pair) => pair,
            Err(message) => {
                label(
                    &p,
                    x,
                    top + 48.,
                    Align2::LEFT_CENTER,
                    message,
                    13.,
                    c.muted(),
                );
                if self.settings.radar_data_level == RadarDataLevel::LevelIII
                    && view.timeline.following
                    && view.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
                {
                    let button = egui::Button::new(
                        egui::RichText::new("Use Level II").color(c.bg).size(14.),
                    )
                    .fill(c.accent)
                    .corner_radius(9);
                    if ui
                        .put(
                            Rect::from_min_size(pos2(x, top + 68.), vec2(128., 40.)),
                            button,
                        )
                        .named("Use Level II radar")
                        .clicked()
                    {
                        self.settings.radar_data_level = RadarDataLevel::LevelII;
                        self.settings_checked = None;
                        self.request_settings_save();
                    }
                }
                return;
            }
        };
        let active = view.tilt;
        let current = column
            .tilts
            .iter()
            .find(|t| t.index == active)
            .and_then(|t| t.gate);
        let reading = format!("{} {}", product.display(current), product.units);
        let site = view.site.as_deref().unwrap_or_default();
        let detail = current.map_or_else(
            || format!("{tracker}  ·  No coverage here"),
            |g| format!("{tracker}  ·  {:.1} km from {site}", g.ground_range_km),
        );
        let product_name = product.name();
        let table = if compact {
            label(
                &p,
                r.right(),
                top + 13.,
                Align2::RIGHT_CENTER,
                format!("{product_name}   {reading}"),
                14.,
                c.accent,
            );
            label(
                &p,
                x,
                top + 37.,
                Align2::LEFT_CENTER,
                format!(
                    "{} km above {site}  ·  {tracker}  ·  Estimated",
                    height(current)
                ),
                12.,
                c.muted(),
            );
            r.with_min_y(top + 53.)
        } else {
            label(
                &p,
                r.right(),
                top + 13.,
                Align2::RIGHT_CENTER,
                product_name,
                12.,
                c.accent,
            );
            let num = label(
                &p,
                x,
                top + 62.,
                Align2::LEFT_CENTER,
                height(current),
                34.,
                c.text,
            );
            label(
                &p,
                num.right() + 5.,
                top + 67.,
                Align2::LEFT_CENTER,
                "km",
                15.,
                c.muted(),
            );
            label(
                &p,
                r.right(),
                top + 63.,
                Align2::RIGHT_CENTER,
                reading,
                17.,
                c.accent,
            );
            label(
                &p,
                x,
                top + 94.,
                Align2::LEFT_CENTER,
                detail,
                13.,
                c.muted(),
            );
            label(
                &p,
                x + 8.,
                top + 131.,
                Align2::LEFT_CENTER,
                "Tilt",
                12.,
                c.muted(),
            );
            label(
                &p,
                x + 62.,
                top + 131.,
                Align2::LEFT_CENTER,
                "km",
                12.,
                c.muted(),
            );
            label(
                &p,
                r.right() - 10.,
                top + 131.,
                Align2::RIGHT_CENTER,
                format!("{product_name}  {}", product.units),
                12.,
                c.muted(),
            );
            p.hline(r.x_range(), top + 146., Stroke::new(1., c.border));
            label(
                &p,
                x,
                r.bottom() - 9.,
                Align2::LEFT_CENTER,
                if r.width() < 223. {
                    "Estimated height above radar"
                } else {
                    "Estimated beam centers above radar"
                },
                12.,
                c.muted(),
            );
            r.with_min_y(top + 150.).with_max_y(r.bottom() - 31.)
        };
        if !table.is_positive() {
            return;
        }
        if column.tilts.is_empty() {
            label(
                &p,
                x,
                table.center().y,
                Align2::LEFT_CENTER,
                "No matching tilts in this scan.",
                13.,
                c.muted(),
            );
            return;
        }
        let mut pick = None;
        let selected = ui.id().with(("profile_tilt", compact));
        let changed = ui.data_mut(|d| {
            let next = (active, column.tilts.len());
            let previous = d.get_temp::<(usize, usize)>(selected);
            d.insert_temp(selected, next);
            previous != Some(next)
        });
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("ascent_list")
                .max_rect(table)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.shrink_clip_rect(table);
        let row_height = (table.height() / column.tilts.len() as f32).clamp(35., 54.);
        egui::ScrollArea::new([compact, !compact])
            .auto_shrink([false, false])
            .min_scrolled_height(0.)
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                let size = if compact {
                    vec2(82., (table.height() - 6.).max(44.))
                } else {
                    vec2(ui.available_width().min(table.width() - 6.), row_height)
                };
                ui.with_layout(
                    if compact {
                        egui::Layout::left_to_right(egui::Align::Min)
                    } else {
                        egui::Layout::top_down(egui::Align::Min)
                    },
                    |ui| {
                        for n in 0..column.tilts.len() {
                            let tilt = &column.tilts[if compact {
                                n
                            } else {
                                column.tilts.len() - 1 - n
                            }];
                            let on = active == tilt.index;
                            let angle = format!("{:.1}°", tilt.angle);
                            let (row, response) = ui.allocate_exact_size(size, Sense::click());
                            if on && changed {
                                response.scroll_to_me(None);
                            }
                            if !ui.is_rect_visible(row) {
                                continue;
                            }
                            let detail = tilt.gate.map_or_else(
                                || missing(None).to_owned(),
                                |g| {
                                    let reading = if value(Some(g)).is_some() {
                                        format!("{} {}", product.display(Some(g)), product.units)
                                    } else {
                                        missing(Some(g)).into()
                                    };
                                    format!(
                                        "{reading}  ·  {} km above {site}  ·  {}",
                                        height(Some(g)),
                                        fmt_clock(g.collected_at, product.tz, true)
                                    )
                                },
                            );
                            let response = response
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .named_toggle_hint(
                                    &format!("Select elevation {angle}"),
                                    on,
                                    &detail,
                                );
                            if response.clicked() {
                                pick = Some(tilt.index);
                            }
                            let p = ui.painter_at(row);
                            if on || response.hovered() || response.has_focus() {
                                p.rect_filled(
                                    row.shrink(2.),
                                    8,
                                    if on {
                                        c.selected()
                                    } else {
                                        c.text.gamma_multiply(0.06)
                                    },
                                );
                                if on {
                                    p.rect_stroke(
                                        row.shrink(2.),
                                        8,
                                        Stroke::new(1., c.accent.gamma_multiply(0.65)),
                                        StrokeKind::Inside,
                                    );
                                }
                            }
                            let ink = if on { c.accent } else { c.text };
                            let y = row.center().y;
                            let track = if compact {
                                label(
                                    &p,
                                    row.center().x,
                                    y - 19.,
                                    Align2::CENTER_CENTER,
                                    angle,
                                    13.,
                                    ink,
                                );
                                label(
                                    &p,
                                    row.center().x,
                                    y + 15.,
                                    Align2::CENTER_CENTER,
                                    product.display(tilt.gate),
                                    13.,
                                    ink,
                                );
                                Rect::from_min_size(
                                    pos2(row.left() + 10., y - 4.),
                                    vec2(row.width() - 20., 4.),
                                )
                            } else {
                                label(&p, row.left() + 9., y, Align2::LEFT_CENTER, angle, 13., ink);
                                label(
                                    &p,
                                    row.left() + 62.,
                                    y,
                                    Align2::LEFT_CENTER,
                                    height(tilt.gate),
                                    13.,
                                    ink,
                                );
                                label(
                                    &p,
                                    row.right() - 8.,
                                    y,
                                    Align2::RIGHT_CENTER,
                                    product.display(tilt.gate),
                                    13.,
                                    ink,
                                );
                                Rect::from_min_size(
                                    pos2(row.left() + 111., y - 3.),
                                    vec2((row.width() - 171.).max(0.), 6.),
                                )
                            };
                            p.rect_filled(track, 3, c.text.gamma_multiply(0.08));
                            if let Some(v) = value(tilt.gate) {
                                let (min, max) = if product.moment == Moment::Reflectivity {
                                    (0., 80.)
                                } else {
                                    product.moment.value_range()
                                };
                                let fraction = egui::remap_clamp(v, min..=max, 0.03..=1.);
                                let bar = track.with_max_x(track.left() + fraction * track.width());
                                p.rect_filled(bar, 3, color(&product.table, v, c.muted()));
                            }
                        }
                    },
                );
            });
        if let Some(index) = pick {
            self.ascent_pick(pane, index);
        }
    }
}

// Each mark is a measured gate at its estimated beam center. Never interpolate
// between elevations or bridge missing radials. Keep the sampling budget bounded
// on the browser's single UI thread, and reuse completed rows across loop laps.
const SPAN_KM: f64 = 75.;
const TOP_KM: f32 = 24.;

fn transect(point: Point, fraction: f64) -> Point {
    if fraction == 0.5 {
        point
    } else {
        destination_point(point, 0., SPAN_KM * (fraction - 0.5))
    }
}

#[derive(Clone)]
struct Trace {
    tilt: usize,
    samples: Vec<Gate>,
}

#[derive(Clone)]
struct Section {
    key: SampleKey,
    points: Vec<Point>,
    rows: Vec<Trace>,
}

impl Section {
    fn new(key: &SampleKey, intervals: usize) -> Self {
        let points = (0..=intervals)
            .map(|n| transect(key.point, n as f64 / intervals as f64))
            .collect();
        Self {
            key: key.clone(),
            points,
            rows: Vec::new(),
        }
    }

    fn advance(&mut self, column: &Column, active: usize) {
        let Some(scan) = self.key.scan.upgrade() else {
            return;
        };
        let start = Instant::now();
        let order = column
            .tilts
            .iter()
            .filter(|t| t.index == active)
            .chain(column.tilts.iter().filter(|t| t.index != active));
        for tilt in order {
            if self.rows.iter().any(|row| row.tilt == tilt.index) {
                continue;
            }
            let Some(sample) =
                level2::native_gate_sampler(&scan, self.key.moment, tilt.index, self.key.cut)
            else {
                continue;
            };
            let samples = self
                .points
                .iter()
                .map(|&[lon, lat]| sample(lon, lat))
                .collect();
            self.rows.push(Trace {
                tilt: tilt.index,
                samples,
            });
            if start.elapsed().as_millis() >= 2 {
                break;
            }
        }
    }
}

impl HookEchoApp {
    pub(super) fn ascent_section(&mut self, pane: usize, ui: &mut Ui, compact: bool) {
        let rect = ui.max_rect();
        let p = ui.painter_at(rect);
        let c = self.dimensions_ink(true);
        p.rect_filled(rect, 0, c.bg);
        let compact = compact || rect.width() < 490.;
        let r = rect.shrink2(if compact {
            vec2(12., 6.)
        } else {
            vec2(20., 10.)
        });
        let plot = r
            .with_min_y(r.top() + 28.)
            .with_min_x(r.left() + 26.)
            .with_max_y(r.bottom() - 18.);
        if !plot.is_positive() {
            return;
        }
        let view = &self.views[pane];
        label(
            &p,
            r.left(),
            r.top() + 8.,
            Align2::LEFT_CENTER,
            "South to north",
            if compact { 13. } else { 15. },
            c.text,
        );
        guides(&p, plot, c, if compact { 2 } else { 4 }, |t| {
            format!("{:.0}", t * TOP_KM)
        });
        for (x, dir) in [(plot.left(), "S"), (plot.right() - 4., "N")] {
            label(
                &p,
                x,
                r.bottom() - 4.,
                Align2::CENTER_CENTER,
                dir,
                11.,
                c.muted(),
            );
        }
        let result = self
            .sample_product(pane)
            .and_then(|product| self.ascent_column(pane, ui).map(|column| (product, column)));
        let (product, column) = match result {
            Ok(pair) => pair,
            Err(_) => {
                label(
                    &p,
                    plot.center().x,
                    plot.center().y,
                    Align2::CENTER_CENTER,
                    "75 km section  ·  Level II required",
                    12.,
                    c.muted(),
                );
                return;
            }
        };
        let site = view.site.as_deref().unwrap_or("radar");
        label(
            &p,
            r.right(),
            r.top() + 8.,
            Align2::RIGHT_CENTER,
            format!("{}   ·   km above {site}", product.name()),
            12.,
            c.muted(),
        );
        let id = egui::Id::new("ascent_transect");
        // Keep the sampling grid independent of the host width.
        let intervals = if self.phone_active && compact { 128 } else { 300 };
        let mut cache = ui
            .data_mut(|d| d.remove_temp::<Vec<Section>>(id))
            .unwrap_or_default();
        cache.retain(|s| s.key.scan.strong_count() > 0 && s.points.len() == intervals + 1);
        let mut section = if let Some(i) = cache.iter().position(|s| s.key.matches(&column.key)) {
            cache.swap_remove(i)
        } else {
            Section::new(&column.key, intervals)
        };
        section.advance(&column, view.tilt);
        let loading = section.rows.len() < column.tilts.len();
        if loading {
            ui.ctx().request_repaint();
        }
        let caption = if loading {
            "Sampling tilts…".into()
        } else if section.rows.len() == 1 {
            "75 km across  ·  1 tilt".to_string()
        } else {
            format!("75 km across  ·  {} tilts", section.rows.len())
        };
        label(
            &p,
            plot.center().x,
            r.bottom() - 4.,
            Align2::CENTER_CENTER,
            caption,
            11.,
            c.muted(),
        );
        let response = ui
            .interact(plot, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        record_target(&response, "Inspect south to north cross section");
        let pointer = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos());
        let mut hover = None;
        let mut mesh = Mesh::default();
        let dx = plot.width() / intervals as f32;
        let y = |gate: NativeGateSample| {
            plot.bottom() - plot.height() * (gate.beam_height_ft as f32 / 3280.84) / TOP_KM
        };
        let threshold = view.active_threshold();
        for trace in &section.rows {
            for (index, &gate) in trace.samples.iter().enumerate() {
                let Some((gate, v)) = gate.zip(value(gate)) else {
                    continue;
                };
                if threshold.is_some_and(|lower| v < lower) || y(gate) < plot.top() {
                    continue;
                }
                let at = pos2(plot.left() + index as f32 * dx, y(gate));
                mesh.add_colored_rect(
                    Rect::from_center_size(at, vec2(dx + 0.4, 2.5)),
                    color(&product.table, v, c.muted()),
                );
                if let Some(pos) = pointer {
                    let dist = at.distance_sq(pos);
                    if dist < 15. * 15. && hover.is_none_or(|(best, _, _, _, _)| dist < best) {
                        hover = Some((dist, at, index, trace.tilt, gate));
                    }
                }
            }
        }
        let empty = mesh.vertices.is_empty();
        if !empty {
            p.add(mesh);
        }
        let mut y0 = plot.top();
        while y0 < plot.bottom() {
            p.vline(
                plot.center().x,
                y0..=(y0 + 3.).min(plot.bottom()),
                Stroke::new(1., c.muted()),
            );
            y0 += 6.;
        }
        if let Some(gate) = column
            .tilts
            .iter()
            .find(|t| t.index == view.tilt)
            .and_then(|t| t.gate)
            .filter(|&g| y(g) >= plot.top())
        {
            p.circle_stroke(pos2(plot.center().x, y(gate)), 4., Stroke::new(1.5, c.text));
        }
        if empty && !loading {
            let status = if section
                .rows
                .iter()
                .any(|r| r.samples.iter().any(|g| g.is_some()))
            {
                "No visible returns along this line"
            } else {
                "Outside radar coverage"
            };
            p.rect_filled(
                Rect::from_center_size(plot.center(), vec2(206., 22.)),
                5,
                c.bg,
            );
            label(
                &p,
                plot.center().x,
                plot.center().y,
                Align2::CENTER_CENTER,
                status,
                12.,
                c.muted(),
            );
        }
        if let Some((_, at, index, tilt, gate)) = hover {
            p.circle_stroke(at, 5., Stroke::new(2., c.accent));
            let stamp = fmt_clock(gate.collected_at, product.tz, true);
            let info = format!(
                "{} {}   ·   {} km above {site}\n{:.1}°   ·   {stamp}\nSelect this tilt and pin",
                product.display(Some(gate)),
                product.units,
                height(Some(gate)),
                gate.elevation_deg
            );
            if response.clicked() {
                self.analysis_pin = Some(section.points[index]);
                self.ascent_pick(pane, tilt);
            }
            response.on_hover_text_at_pointer(info);
        }
        if cache.len() >= 6 {
            cache.remove(0);
        }
        cache.push(section);
        ui.data_mut(|d| d.insert_temp(id, cache));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_keeps_playhead_and_respects_live_window_and_archive_limits() {
        let mut timeline = Timeline::default();
        assert_eq!(window(&timeline, 11), 0..0);
        timeline.frames = (0..30)
            .map(|i| level2::Identifier::new(format!("KDMX20250518_01{i:02}00")))
            .collect();
        timeline.live_window = 6;
        timeline.playhead = 29;
        assert_eq!(window(&timeline, 11), 24..30);
        timeline.following = false;
        timeline.playhead = 12;
        assert_eq!(window(&timeline, 11), 7..18);
        timeline.replay = Some((10, 14));
        assert_eq!(window(&timeline, 11), 10..15);
    }

    #[test]
    fn transect_passes_through_the_same_measured_gate_as_the_column() {
        let scan = Arc::new(
            level2::decode_volume(
                include_bytes!("../../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec(),
            )
            .unwrap(),
        );
        let station = scan.site().unwrap();
        let start = [station.longitude() as f64, station.latitude() as f64];
        let point = destination_point(
            start,
            scan.sweeps()[0].radials()[100].azimuth_angle_degrees() as f64,
            20.,
        );
        let key = SampleKey::new(&scan, point, Moment::Reflectivity, None);
        let elevations = level2::elevation_angles(&scan);
        let column = Column::new(key.clone(), &scan, &elevations);
        let mut section = Section::new(&key, 32);
        section.advance(&column, 0);
        assert_eq!(column.tilts.len(), 1);
        assert!(column.tilts[0].gate.is_some());
        assert_eq!(section.rows[0].samples[16], column.tilts[0].gate);
        assert!(section.points[0][1] < point[1] && section.points[32][1] > point[1]);
        let future = SampleKey::new(&scan, point, Moment::Reflectivity, Some(0));
        assert!(!key.matches(&future));
        assert!(Column::new(future, &scan, &elevations).tilts.is_empty());
    }
}
