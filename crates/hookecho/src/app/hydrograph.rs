//! On-demand NWPS hydrographs at the selected point. A gauge is specific to its river.
use super::{
    forecast_briefing::{spawn, Job},
    hazards::refresh_row,
    HookEchoApp,
};
use crate::ui::{a11y::record_target, forecast_style as fs};
use chrono::{DateTime, Duration, Utc};
use egui::{pos2, vec2, Align2, Color32, FontId, RichText, Stroke, Ui};
use egui_phosphor::regular as ph;
use wxdata::{
    river::{self, Gauge, Quantity},
    tz::Tz,
};

type Time = DateTime<Utc>;
const OBS: Color32 = Color32::from_rgb(101, 210, 255);
const FC: Color32 = fs::GOLD;
const FLOOD: Color32 = Color32::from_rgb(255, 138, 150);

#[derive(Default)]
pub(super) struct Hydrograph {
    point: Option<[f64; 2]>,
    list: Option<Job<Vec<Gauge>>>,
    nearby: Vec<Gauge>,
    index: usize,
    detail: Option<Job<river::Hydrograph>>,
    graph: Option<river::Hydrograph>,
    selected: Option<Time>,
    error: Option<String>,
    retrieved: Option<Time>,
}

fn stamp(t: Time, tz: Option<Tz>) -> String {
    tz.map_or_else(
        || t.format("%b %-d %H:%M UTC").to_string(),
        |tz| {
            t.with_timezone(&tz)
                .format("%b %-d %-I:%M %p %Z")
                .to_string()
        },
    )
}

impl Hydrograph {
    pub(super) fn show(&mut self, app: &HookEchoApp, ui: &mut Ui, point: [f64; 2]) {
        ui.spacing_mut().item_spacing.y = 5.;
        fs::section(ui, ph::WAVES, "Nearby river gauges");
        let refresh = (self.nearby.is_empty()
            && self.error.is_some()
            && fs::action(ui, ph::ARROW_CLOCKWISE, "Retry gauge search", true))
            || self
                .retrieved
                .is_some_and(|t| Utc::now() - t > Duration::minutes(15));
        if self.point != Some(point) || (refresh && self.nearby.is_empty()) {
            let [lon, lat] = point;
            let http = app.http.clone();
            let job = spawn(app, ui.ctx(), async move {
                let dx = 0.5 / lat.to_radians().cos().max(0.2);
                let mut gauges = river::fetch_bbox(
                    &http,
                    (lat - 0.5).max(-90.),
                    (lon - dx).max(-180.),
                    (lat + 0.5).min(90.),
                    (lon + dx).min(180.),
                )
                .await?;
                let distance = |g: &Gauge| crate::geo::great_circle(point, [g.lon, g.lat]).0;
                gauges.retain(|g| !g.lid.is_empty() && distance(g) <= 50.);
                gauges.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
                anyhow::ensure!(!gauges.is_empty(), "No gauges found within 31 miles.");
                Ok(gauges)
            });
            *self = Self {
                list: Some(job),
                point: Some(point),
                ..Default::default()
            };
        }
        let mut load = refresh && !self.nearby.is_empty();
        if let Some(result) = self.list.as_ref().and_then(Job::take) {
            self.list = None;
            match result {
                Ok(gauges) => {
                    self.nearby = gauges;
                    load = true;
                }
                Err(e) => self.error = Some(e),
            }
        }
        if self.list.is_some() {
            crate::ui::loading(ui, "Finding nearby gauges…");
            return;
        }
        if !self.nearby.is_empty() {
            let old = self.index;
            let manual = refresh_row(ui, "Refresh river gauge", |ui| {
                let title = |g: &Gauge| {
                    let distance = crate::geo::great_circle(point, [g.lon, g.lat]).0;
                    format!(
                        "{}   ·   {} away",
                        g.lid,
                        crate::geo::fmt_distance(distance, false, 1)
                    )
                };
                ui.spacing_mut().button_padding.y = 10.;
                let picker = egui::ComboBox::from_id_salt("nwps_station")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(title(&self.nearby[old]))
                    .show_ui(ui, |ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        ui.spacing_mut().button_padding.y = 7.;
                        for (i, g) in self.nearby.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.index,
                                i,
                                format!("{}\n{}", title(g), g.name),
                            );
                        }
                    });
                record_target(&picker.response, "Select river gauge");
            });
            let gauge = &self.nearby[self.index];
            ui.label(RichText::new(&gauge.name).strong().size(15.).color(fs::INK));
            if load || manual || self.index != old {
                let http = app.http.clone();
                let lid = gauge.lid.clone();
                self.error = None;
                self.retrieved = None;
                self.graph = None;
                self.selected = None;
                self.detail = Some(spawn(app, ui.ctx(), async move {
                    river::fetch_graph(&http, &lid).await
                }));
            }
            if let Some(result) = self.detail.as_ref().and_then(Job::take) {
                self.detail = None;
                self.retrieved = Some(Utc::now());
                match result {
                    Ok(g) => self.graph = Some(g),
                    Err(e) => self.error = Some(e),
                }
            }
            if self.detail.is_some() {
                crate::ui::loading(ui, "Loading observations and forecast…");
            }
            if let Some(g) = &self.graph {
                let utc = app.settings.time_display == crate::settings::TimeDisplay::Utc;
                render(
                    ui,
                    g,
                    if utc { None } else { g.zone },
                    Utc::now(),
                    &mut self.selected,
                );
            }
            ui.hyperlink_to(
                format!("Open NOAA NWPS gauge  {}", ph::ARROW_SQUARE_OUT),
                format!(
                    "https://water.noaa.gov/gauges/{}",
                    gauge.lid.to_ascii_lowercase()
                ),
            );
            fs::caption(
                ui,
                "Check the river name. The nearest gauge may be in a different watershed.",
            );
        }
        if let Some(e) = &self.error {
            ui.colored_label(FC, e);
        }
    }
}

fn render(
    ui: &mut Ui,
    g: &river::Hydrograph,
    zone: Option<Tz>,
    now: Time,
    selected: &mut Option<Time>,
) {
    let units = g.quantity.units();
    let value = |v: f64| match g.quantity {
        Quantity::Stage => format!("{v:.2} {units}"),
        Quantity::Flow => format!("{v:.0} {units}"),
    };
    let observed = g
        .observed
        .points
        .iter()
        .rev()
        .find_map(|(t, v)| v.filter(|_| *t <= now).map(|v| (*t, v)));
    let peak = g
        .forecast
        .points
        .iter()
        .filter_map(|(t, v)| v.filter(|_| *t >= now).map(|v| (*t, v)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    ui.columns(2, |cols| {
        for (col, (color, label, point)) in cols.iter_mut().zip([
            (OBS, "Last observed", observed),
            (FC, "Forecast high", peak),
        ]) {
            col.spacing_mut().item_spacing.y = 2.;
            col.label(RichText::new(label).size(13.).color(fs::MUTED));
            if let Some((t, v)) = point {
                col.label(RichText::new(value(v)).size(21.).color(color).strong());
                col.label(RichText::new(stamp(t, zone)).size(12.).color(fs::MUTED));
            } else {
                col.label(RichText::new("Unavailable").size(16.).color(fs::MUTED));
            }
        }
    });
    if observed.is_some_and(|(t, _)| now - t > Duration::hours(3)) {
        ui.colored_label(FC, "Observation is over three hours old.");
    }
    let Some(start) = observed
        .map(|(t, _)| t - Duration::hours(48))
        .or_else(|| peak.map(|_| now))
    else {
        return;
    };
    let end = g
        .forecast
        .points
        .iter()
        .rev()
        .find_map(|(t, v)| v.filter(|_| *t >= now).map(|_| *t))
        .unwrap_or(now)
        .max(start + Duration::hours(1));
    let mut bottom = f64::INFINITY;
    let mut top = f64::NEG_INFINITY;
    let shown = |t: Time, fc: bool| {
        if fc {
            (now..=end).contains(&t)
        } else {
            (start..=now).contains(&t)
        }
    };
    for (series, fc) in [(&g.observed, false), (&g.forecast, true)] {
        for &(t, v) in &series.points {
            if let Some(v) = v.filter(|_| shown(t, fc)) {
                bottom = bottom.min(v);
                top = top.max(v);
            }
        }
    }
    // Use evenly rounded ticks and leave space for the high and low markers.
    let quantum = if g.quantity == Quantity::Flow {
        1.
    } else {
        0.01
    };
    let step = (((top - bottom) / 3. / quantum).ceil() * quantum).max(quantum);
    bottom = (((bottom + top) / 2.) / quantum).round() * quantum - 2. * step;
    top = bottom + 4. * step;
    let axis = |v: f64| match g.quantity {
        Quantity::Stage => format!("{v:.2}"),
        Quantity::Flow => format!("{v:.0}"),
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 148.), egui::Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8., fs::BASE);
    let font = FontId::proportional(11.5);
    let mut plot = rect.shrink2(vec2(12., 12.));
    plot.min.x += painter
        .layout_no_wrap(axis(bottom.abs().max(top.abs())), font.clone(), fs::MUTED)
        .size()
        .x
        + 8.;
    plot.max.y -= 20.;
    let x = |t: Time| {
        plot.left()
            + plot.width() * (t - start).num_seconds() as f32
                / (end - start).num_seconds().max(1) as f32
    };
    let y = |v: f64| plot.bottom() - plot.height() * ((v - bottom) / (top - bottom)) as f32;
    let line = |v, color| {
        painter.line_segment(
            [pos2(plot.left(), y(v)), pos2(plot.right(), y(v))],
            Stroke::new(1., color),
        )
    };
    for i in 0..=4 {
        let tick = bottom + step * i as f64;
        line(tick, fs::EDGE);
        painter.text(
            pos2(plot.left() - 7., y(tick)),
            Align2::RIGHT_CENTER,
            axis(tick),
            font.clone(),
            fs::MUTED,
        );
    }
    for (t, align) in [
        (start, Align2::LEFT_CENTER),
        (start + (end - start) / 2, Align2::CENTER_CENTER),
        (end, Align2::RIGHT_CENTER),
    ] {
        if align == Align2::CENTER_CENTER && plot.width() < 215. {
            continue;
        }
        let fmt = if end - start >= Duration::days(3) {
            "%b %-d"
        } else {
            "%a %H:%M"
        };
        let tick = zone.map_or_else(
            || t.format(fmt).to_string(),
            |tz| t.with_timezone(&tz).format(fmt).to_string(),
        );
        painter.text(
            pos2(x(t), plot.bottom() + 18.),
            align,
            tick,
            font.clone(),
            fs::MUTED,
        );
    }
    if peak.is_some() && observed.is_some() {
        painter.line_segment(
            [pos2(x(now), plot.top()), pos2(x(now), plot.bottom())],
            Stroke::new(1., fs::MUTED),
        );
    }
    let mut nearest = None;
    let mut delta = f32::INFINITY;
    let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
    record_target(&response, "River gauge chart");
    if response.clicked_elsewhere() {
        *selected = None;
    }
    // Keep a tapped observation readable after the finger leaves the chart.
    let cursor_x = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos())
        .map(|p| p.x)
        .or_else(|| selected.map(x));
    for (series, fc, color) in [(&g.observed, false, OBS), (&g.forecast, true, FC)] {
        // Fill only contiguous segments, leaving instrument outages visible.
        let fill = painter.add(egui::Shape::Noop);
        let mut mesh = egui::Mesh::default();
        let mut last = None;
        for &(t, v) in &series.points {
            if !shown(t, fc) {
                continue;
            }
            let Some(v) = v else {
                last = None;
                continue;
            };
            let pt = pos2(x(t), y(v));
            if let Some((before, p)) = last {
                if t - before <= Duration::hours(if fc { 12 } else { 2 }) {
                    painter.line_segment([p, pt], Stroke::new(2., color));
                    let i = mesh.vertices.len() as u32;
                    for point in [p, pt] {
                        mesh.colored_vertex(point, color.gamma_multiply(0.36));
                        mesh.colored_vertex(
                            pos2(point.x, plot.bottom()),
                            color.gamma_multiply(0.025),
                        );
                    }
                    mesh.add_triangle(i, i + 1, i + 2);
                    mesh.add_triangle(i + 1, i + 2, i + 3);
                }
            }
            painter.circle_filled(pt, if fc { 2.5 } else { 1. }, color);
            if let Some(cursor_x) = cursor_x {
                let dist = (pt.x - cursor_x).abs();
                if dist < delta {
                    delta = dist;
                    nearest = Some((t, v, color, pt));
                }
            }
            last = Some((t, pt));
        }
        if !mesh.is_empty() {
            painter.set(fill, egui::Shape::mesh(mesh));
        }
        if let Some((t, v)) = if fc { peak } else { observed } {
            painter.circle(pos2(x(t), y(v)), 4., color, Stroke::new(1.5, fs::BASE));
        }
    }
    if let Some(v) = g.minor_flood.filter(|v| (bottom..=top).contains(v)) {
        line(v, FLOOD);
    }
    if let Some((t, v, color, pt)) = nearest {
        if response.clicked() {
            *selected = Some(t);
        }
        painter.vline(pt.x, plot.y_range(), Stroke::new(1., color));
        painter.circle(pt, 4., fs::BASE, Stroke::new(2., color));
        ui.label(
            RichText::new(format!("{} · {}", stamp(t, zone), value(v)))
                .size(13.)
                .color(color),
        );
    } else {
        fs::caption(
            ui,
            match g.quantity {
                Quantity::Stage => "Height above gauge datum (ft) · Select a point",
                Quantity::Flow => "Streamflow (cubic feet per second) · Select a point",
            },
        );
    }
    if let Some(v) = g.minor_flood {
        let reached = observed
            .into_iter()
            .chain(peak)
            .any(|(_, height)| height >= v);
        let color = if reached || (bottom..=top).contains(&v) {
            FLOOD
        } else {
            fs::MUTED
        };
        ui.colored_label(color, format!("Minor flood threshold · {}", value(v)));
    }
    if let Some(t) = g.forecast.issued.filter(|_| peak.is_some()) {
        fs::caption(ui, format!("Forecast issued {}", stamp(t, zone)));
    }
}
