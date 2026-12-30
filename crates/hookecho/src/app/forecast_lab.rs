//! On-demand point forecasts and single-case research. No changes to map layers or alerts.
use super::{
    forecast_briefing::{spawn, Job},
    HookEchoApp,
};
use crate::{
    dialog::{self, ImportKind, Saved},
    ui::{
        a11y::Named,
        forecast_style::{self as fs, ACCENT as BLUE, GOLD},
    },
};
use chrono::Utc;
use egui::{pos2, vec2, Color32, RichText, Stroke, Ui};
use egui_phosphor::regular as icon;
use wxdata::{
    ensemble::{self, Model, Quantity, Snapshot, Verification},
    global::EnsembleDistribution,
    refs::{self, PrecipitationProbability},
};

type Traces = Vec<Vec<Option<f32>>>;

struct Request<T> {
    job: Option<Job<T>>,
    result: Option<Result<T, String>>,
}
impl<T> Default for Request<T> {
    fn default() -> Self {
        Self {
            job: None,
            result: None,
        }
    }
}
impl<T> Request<T> {
    fn start(&mut self, job: Job<T>) {
        self.job = Some(job);
        self.result = None;
    }
    fn poll(&mut self) -> bool {
        if let Some(result) = self.job.as_ref().and_then(Job::take) {
            self.result = Some(result);
            self.job = None;
            true
        } else {
            false
        }
    }
    fn show(&self, ui: &mut Ui) -> Option<&T> {
        if self.job.is_some() {
            ui.spinner();
        }
        match &self.result {
            Some(Ok(value)) => Some(value),
            Some(Err(error)) => {
                ui.colored_label(GOLD, error);
                None
            }
            None => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Lab {
    open: bool,
    point: [f64; 2],
    guidance: Request<Snapshot>,
    model: Model,
    quantity: Quantity,
    members: bool,
    hour: usize,
    threshold: f32,
    traces: [Traces; 3],
    station: Request<Verification>,
    message: String,
    rain: Request<PrecipitationProbability>,
    rain_options: (u8, u8, f32),
    imported: bool,
}

impl Lab {
    fn at(lon: f64, lat: f64) -> Self {
        Self {
            open: true,
            point: [lon, lat],
            hour: 24,
            threshold: 32.,
            rain_options: (12, 6, 0.5),
            ..Self::default()
        }
    }

    pub(super) fn install(&mut self, snapshot: Snapshot) {
        *self = Self::at(snapshot.lon, snapshot.lat);
        self.guidance.result = Some(Ok(snapshot));
        self.imported = true;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        if let Some(Ok(snapshot)) = &self.guidance.result {
            self.traces = Model::ALL.map(|model| snapshot.series(model, self.quantity));
            self.hour = self.hour.min(snapshot.hours() - 1);
        }
        self.station = Request::default();
    }

    fn refresh(&mut self, app: &HookEchoApp, ctx: &egui::Context) {
        let [lon, lat] = self.point;
        self.message.clear();
        self.imported = false;
        self.station = Request::default();
        let http = app.http.clone();
        self.guidance.start(spawn(app, ctx, async move {
            ensemble::fetch(&http, lon, lat).await
        }));
    }

    fn header(&mut self, app: &HookEchoApp, ctx: &egui::Context, ui: &mut Ui) {
        let compact = ui.available_width() < 455.;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.colored_label(BLUE, icon::MAP_PIN);
            ui.strong(format!("{:.3}°, {:.3}°", self.point[1], self.point[0]));
            let button = |ui: &mut Ui, glyph: &str, name: &str, enabled| {
                let label = if compact {
                    glyph.to_string()
                } else {
                    format!("{glyph}  {name}")
                };
                ui.add_enabled(
                    enabled,
                    egui::Button::new(RichText::new(label).size(if compact { 18. } else { 13. }))
                        .min_size(vec2(36., 36.)),
                )
                .named(name)
                .clicked()
            };
            if button(
                ui,
                icon::ARROW_CLOCKWISE,
                "Fetch latest",
                self.guidance.job.is_none(),
            ) {
                self.refresh(app, ctx);
            }
            if button(ui, icon::FOLDER_OPEN, "Open case", true) {
                dialog::request_open(ImportKind::Ensemble, "");
            }
            if let Some(Ok(snapshot)) = &self.guidance.result {
                if button(ui, icon::FLOPPY_DISK, "Save case", true) {
                    self.message = save_json("hookecho-ensembles.json", snapshot);
                }
            }
        });
        if !self.message.is_empty() {
            fs::caption(ui, &self.message);
        }
        ui.label(
            RichText::new("Experimental model comparison  ·  Research only")
                .size(13.)
                .color(GOLD),
        );
    }

    fn comparison(&mut self, app: &HookEchoApp, ctx: &egui::Context, ui: &mut Ui) {
        let Some(snapshot) = self.guidance.show(ui) else {
            return;
        };
        let received = snapshot.received.format("%b %-d, %Y %H:%M UTC").to_string();
        if self.imported {
            ui.colored_label(GOLD, format!("Saved case  ·  {received}"));
        }
        let previous = self.quantity;
        let variables = [
            Quantity::Temperature,
            if matches!(previous, Quantity::Precipitation(_)) {
                previous
            } else {
                Quantity::Precipitation(6)
            },
            Quantity::Wind,
            Quantity::Gusts,
        ];
        let labels = if ui.available_width() < 456. {
            ["Temp", "Precip", "Wind", "Gusts"]
        } else {
            ["Temperature", "Precipitation", "Wind", "Gusts"]
        };
        let index = variables.iter().position(|v| *v == previous).unwrap();
        if let Some(i) = fs::tabs(ui, &labels, index) {
            self.quantity = variables[i];
        }
        if let Quantity::Precipitation(ref mut duration) = self.quantity {
            ui.horizontal_wrapped(|ui| {
                fs::caption(ui, "Total over past");
                for n in [1, 3, 6, 24] {
                    ui.selectable_value(duration, n, format!("{n} h"));
                }
            });
        }
        if self.quantity != previous {
            self.threshold = match self.quantity {
                Quantity::Temperature => 32.,
                Quantity::Precipitation(_) => 0.5,
                Quantity::Wind => 20.,
                Quantity::Gusts => 40.,
            };
            self.rebuild();
        }
        let Some(Ok(snapshot)) = &self.guidance.result else {
            return;
        };
        let first = match self.quantity {
            Quantity::Precipitation(n) => n,
            _ => 0,
        };
        if first >= snapshot.hours() {
            ui.weak("Case too short for this window.");
            return;
        }
        let units = self.quantity.units();
        let previous_hour = self.hour;
        self.hour = self.hour.max(first);
        let mut selected = Model::ALL.iter().position(|m| *m == self.model).unwrap();
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 110.).max(150.);
            ui.allocate_ui_with_layout(
                vec2(width, 42.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    if let Some(index) = fs::tabs(ui, &Model::ALL.map(|m| m.name()), selected) {
                        selected = index;
                        self.model = Model::ALL[index];
                    }
                },
            );
            ui.checkbox(&mut self.members, "Members")
                .on_hover_text("Show all individual forecasts");
        });
        plume(
            ui,
            &self.traces[selected],
            self.members,
            &mut self.hour,
            snapshot,
            first,
            units,
        );
        ui.horizontal(|ui| {
            let last = snapshot.hours() - 1;
            let step = |ui: &mut Ui, enabled, glyph: &str, hint| {
                ui.add_enabled(enabled, egui::Button::new(glyph).min_size(vec2(36., 34.)))
                    .named(hint)
                    .clicked()
            };
            if step(
                ui,
                self.hour > first,
                icon::CARET_LEFT,
                "Earlier ensemble hour",
            ) {
                self.hour -= 1;
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 43.).max(72.);
            ui.add(egui::Slider::new(&mut self.hour, first..=last).show_value(false))
                .on_hover_text("Forecast hour");
            if step(
                ui,
                self.hour < last,
                icon::CARET_RIGHT,
                "Later ensemble hour",
            ) {
                self.hour += 1;
            }
        });
        if previous_hour != self.hour {
            self.station = Request::default();
        }
        let Some(valid) = snapshot.valid(self.hour) else {
            return;
        };
        let start = if first > 0 {
            format!(
                "{} – ",
                snapshot
                    .valid(self.hour - first)
                    .unwrap()
                    .format("%b %-d %H:%M")
            )
        } else {
            String::new()
        };
        ui.label(
            RichText::new(format!(
                "{}  {start}{}",
                icon::CLOCK,
                valid.format("%b %-d %H:%M UTC")
            ))
            .color(BLUE)
            .strong(),
        );
        let decimals = if first > 0 { 2 } else { 1 };
        let value = |n: f32| format!("{n:.decimals$} {units}");
        if let Some((d, _)) = ensemble::summarize(&self.traces[selected], self.hour, self.threshold)
        {
            fs::metrics(
                ui,
                &[
                    ("10th pct.", &value(d.percentile_10), fs::INK),
                    ("Median", &value(d.median), GOLD),
                    ("90th pct.", &value(d.percentile_90), fs::INK),
                ],
            );
        } else {
            fs::caption(ui, "No members available for this hour.");
        }
        fs::section(ui, icon::CHART_BAR, "Model comparison");
        fs::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Members at or above");
                ui.add(
                    egui::DragValue::new(&mut self.threshold)
                        .speed(if first > 0 { 0.01 } else { 1.0 })
                        .range(if self.quantity == Quantity::Temperature {
                            -150.0..=200.0
                        } else {
                            0.0..=400.0
                        })
                        .suffix(format!(" {units}")),
                );
            });
            for (model, traces) in Model::ALL.into_iter().zip(&self.traces) {
                let color = if model == self.model { BLUE } else { fs::INK };
                let Some((d, p)) = ensemble::summarize(traces, self.hour, self.threshold) else {
                    fs::caption(ui, format!("{}  ·  No data", model.name()));
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(model.name()).strong().color(color));
                    fs::caption(ui, format!("Median  {}", value(d.median)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0}%", p * 100.))
                                .size(17.)
                                .strong()
                                .color(crate::workspace_style::NEON_GREEN),
                        );
                    });
                });
                let (bar, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 5.), egui::Sense::hover());
                ui.painter().rect_filled(bar, 3., fs::EDGE);
                if p > 0. {
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(bar.min, vec2(bar.width() * p, bar.height())),
                        3.,
                        crate::workspace_style::NEON_GREEN,
                    );
                }
                fs::caption(
                    ui,
                    format!(
                        "P10–P90   {:.*} – {}   ·   {}/{} members",
                        decimals,
                        d.percentile_10,
                        value(d.percentile_90),
                        d.available,
                        d.expected
                    ),
                );
            }
        });
        if self.quantity == Quantity::Wind {
            if let Some(dir) = snapshot.wind_from(self.model, self.hour) {
                ui.label(format!("{} mean wind from {:.0}°", self.model.name(), dir));
            }
        }
        fs::caption(ui, "Shading spans the middle 80% of forecasts. Percentages use the available members in each model and are uncalibrated.");
        if !self.imported {
            fs::caption(ui, format!("Received  ·  {received}"));
        }
        if self.quantity == Quantity::Temperature {
            ui.collapsing("Check temperature against a station",|ui| {
                ui.weak("Save a case before the event, then open it once the forecast hour has passed. Requires a later METAR within 25 km and ±15 minutes.");
                let elapsed = valid > snapshot.received && valid <= Utc::now();
                if ui.add_enabled(elapsed && self.station.job.is_none(),egui::Button::new("Find matching METAR")).clicked() {
                    let http = app.http.clone();
                    let [lon,lat]=self.point;
                    let received=snapshot.received;
                    self.station.start(spawn(app,ctx,async move {
                        ensemble::verify_temperature(&http,lon,lat,received,valid).await
                    }));
                }
                if let Some(ob) = self.station.show(ui) {
                    ui.strong(format!("{}  ·  {:.1} °F  ·  {:.1} km", ob.station,ob.temperature_f,ob.km));
                    ui.weak(format!("Observed {} · Checked {}", ob.at.format("%b %-d %H:%MZ"),ob.cutoff.format("%b %-d %H:%MZ")));
                    let mut comparisons = Vec::new();
                    for (model, traces) in Model::ALL.into_iter().zip(&self.traces) {
                        let values:Vec<_> = traces.iter().filter_map(|m| m[self.hour]).collect();
                        if let Some((crps,brier))=ensemble::scores(&values,ob.temperature_f,self.threshold) {
                            ui.label(format!("{}   CRPS {crps:.2} °F   Brier {brier:.3}", model.name()));
                            comparisons.push((model,crps,brier));
                        }
                    }
                    ui.weak("Lower is better. CRPS scores the distribution. Brier scores the selected threshold. One case cannot establish skill.");
                    if comparisons.is_empty() {
                        ui.weak("No model has two or more members at this hour.");
                    } else if ui.button("Save result with forecast & observation").clicked() {
                        #[derive(serde::Serialize)]
                        struct Case<'a> {
                            schema: &'static str,
                            forecast: &'a Snapshot,
                            observation: &'a Verification,
                            source: &'static str,
                            valid_time: chrono::DateTime<Utc>,
                            threshold_at_or_above_f: f32,
                            model_scores: Vec<serde_json::Value>,
                        }
                        let report = Case {
                            schema:"hookecho.experimental-temperature-verification.v1",
                            forecast:snapshot,
                            observation:ob,
                            source:"aviationweather.gov METAR within 25 km and 15 minutes",
                            valid_time:valid,
                            threshold_at_or_above_f:self.threshold,
                            model_scores: comparisons.into_iter().map(|(model,crps,brier)| {
                                serde_json::json!({"model":model.name(),"crps_f":crps,"brier":brier})
                            }).collect(),
                        };
                        self.message = save_json("hookecho-ensemble-result.json",&report);
                    }
                }
            });
        }
        ui.collapsing("Model sources & timing", |ui| {
            ui.label("NOAA GEFS, ECMWF IFS and AI-based ECMWF AIFS ensembles. Values share valid times, but the 0.25° feeds may interpolate hours or combine different runs.");
            ui.weak("Latest feed cycles reported at fetch time, not per-hour run times");
            for model in Model::ALL {
                let run = snapshot.update(model).map(|t|t.format("%b %-d %H:%M UTC").to_string()).unwrap_or_else(|| "Unavailable".into());
                ui.label(format!("{}  ·  {run}",model.name()));
            }
            ui.weak("Saved cases include the selected coordinates and forecast. Station observations and NOAA neighborhood guidance are fetched separately. Member fractions are uncalibrated.");
        });
    }

    fn regional(&mut self, app: &HookEchoApp, ctx: &egui::Context, ui: &mut Ui) {
        ui.collapsing("NOAA REFS · Neighborhood precipitation", |ui| {
            ui.weak("Current U.S. guidance for the selected location. The neighborhood radius is unavailable. This is separate from the point forecast.");
            let previous=self.rain_options;
            let (lead, duration, threshold)=&mut self.rain_options;
            ui.horizontal_wrapped(|ui|{
                ui.label("Approximate lead");
                for n in [6,12,18,24,36,48] {ui.selectable_value(lead,n,format!("+{n}h"));}
            });
            ui.horizontal_wrapped(|ui|{
                ui.label("Accumulation");
                for n in [1,3,6] {ui.selectable_value(duration,n,format!("{n}h"));}
            });
            if *duration==1 && *threshold>3. { *threshold=3.; }
            ui.horizontal_wrapped(|ui|{
                ui.label("Over");
                for n in [0.5,1.,2.,3.,5.] {
                    if *duration>1 || n<5. {ui.selectable_value(threshold,n,format!("{n} in"));}
                }
            });
            if self.rain_options!=previous {self.rain=Request::default();}
            if fs::action(ui, icon::CLOUD_RAIN, "Fetch current REFS", self.rain.job.is_none()) {
                let [lon,lat]=self.point;
                let (lead,duration,threshold)=self.rain_options;
                let http=app.http.clone();
                self.rain.start(spawn(app,ctx,async move {
                    refs::fetch_precipitation(&http,lon,lat,lead,duration,threshold).await
                }));
            }
            if let Some(p)=self.rain.show(ui) {
                ui.colored_label(BLUE,format!("{:.0}% over {} in   ·   {} members", p.percent,p.threshold_inches,p.members));
                ui.label(format!("{} – {}", p.start.format("%b %-d %H:%M"),p.end.format("%b %-d %H:%M UTC")));
                ui.weak(format!("NOAA REFS run {}",p.run.format("%b %-d %H:%M UTC")));
            }
        });
    }
}

impl HookEchoApp {
    pub(crate) fn open_forecast_lab(&mut self, ctx: &egui::Context, lon: f64, lat: f64) {
        let mut lab = Lab::at(lon, lat);
        lab.refresh(self, ctx);
        self.forecast_lab = lab;
    }

    pub(super) fn show_forecast_lab(&mut self, ctx: &egui::Context) {
        if !self.forecast_lab.open || self.obs_mode || self.embed {
            return;
        }
        let mut state = std::mem::take(&mut self.forecast_lab);
        if state.guidance.poll() {
            state.rebuild();
        }
        state.station.poll();
        state.rain.poll();
        let mut open = true;
        if let Some(window) = self.drawer.page_sized_fixed(
            ctx,
            "Ensembles & AI",
            &mut open,
            548.,
            egui::Window::new("Ensembles & AI"),
        ) {
            window.show(ctx, |ui| {
                fs::apply(ui);
                state.header(self, ctx, ui);
                state.comparison(self, ctx, ui);
                ui.separator();
                state.regional(self, ctx, ui);
                ui.hyperlink_to(
                    "Point data by Open-Meteo  ↗",
                    "https://open-meteo.com/en/docs/ensemble-api",
                );
            });
        }
        if open {
            self.forecast_lab = state;
        }
    }
}

fn save_json(name: &str, data: &impl serde::Serialize) -> String {
    match serde_json::to_vec(data) {
        Ok(bytes) => match dialog::save_bytes(name, "json", &bytes) {
            Saved::Where(dest) => format!("Saved to {dest}"),
            Saved::Cancelled => String::new(),
            Saved::Failed(e) => e,
        },
        Err(error) => error.to_string(),
    }
}

fn plume(
    ui: &mut Ui,
    traces: &Traces,
    members: bool,
    hour: &mut usize,
    snap: &Snapshot,
    first: usize,
    units: &str,
) {
    let data: Vec<Option<EnsembleDistribution>> = (0..snap.hours())
        .map(|i| wxdata::global::ensemble_distribution(traces.iter().map(|m| m[i]), traces.len()))
        .collect();
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for d in data.iter().flatten() {
        min = min.min(d.minimum);
        max = max.max(d.maximum);
    }
    if !min.is_finite() {
        ui.weak("No data for this model and variable.");
        return;
    }
    let pad = ((max - min) * 0.1).max(if units == "in" { 0.04 } else { 1. });
    min -= pad;
    if units != "°F" {
        min = min.max(0.);
    }
    max += pad;
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if ui.available_width() > 400. {
                215.
            } else {
                182.
            },
        ),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 10., ui.visuals().extreme_bg_color);
    let legend_y = rect.top() + 16.;
    let origin = pos2(rect.left() + 13., legend_y);
    painter.line_segment([origin, origin + vec2(15., 0.)], Stroke::new(2.5, BLUE));
    painter.text(
        origin + vec2(20., 0.),
        egui::Align2::LEFT_CENTER,
        format!("Median  ·  {units}"),
        egui::FontId::proportional(12.),
        fs::INK,
    );
    let band = pos2(rect.right() - 92., legend_y);
    painter.rect_filled(
        egui::Rect::from_center_size(band, vec2(15., 10.)),
        2.,
        Color32::from_rgb(48, 92, 132),
    );
    painter.text(
        band + vec2(13., 0.),
        egui::Align2::LEFT_CENTER,
        "P10–P90",
        egui::FontId::proportional(12.),
        fs::MUTED,
    );
    let graph = egui::Rect::from_min_max(rect.min + vec2(46., 39.), rect.max - vec2(23., 27.));
    let x = |i: usize| graph.left() + graph.width() * i as f32 / (snap.hours() - 1) as f32;
    let y = |v: f32| graph.bottom() - graph.height() * (v - min) / (max - min);
    let grid = Stroke::new(1., fs::EDGE);
    let axis = fs::MUTED;
    let font = egui::FontId::proportional(11.);
    if let Some(p) = response.interact_pointer_pos() {
        *hour = (((p.x - graph.left()) / graph.width()).clamp(0., 1.) * (snap.hours() - 1) as f32)
            .round() as usize;
        *hour = (*hour).max(first);
    }
    for i in 0..=4 {
        let value = min + (max - min) * i as f32 / 4.;
        let row = y(value);
        painter.hline(graph.x_range(), row, grid);
        painter.text(
            pos2(graph.left() - 5., row),
            egui::Align2::RIGHT_CENTER,
            format!("{:.*}", if units == "in" { 2 } else { 1 }, value),
            font.clone(),
            axis,
        );
    }
    // Use the tightest time interval that keeps neighboring labels separate.
    let tick = [1, 3, 6, 12, 24, 48]
        .into_iter()
        .find(|&n| x(n) - x(0) >= 48.)
        .unwrap_or(48);
    for i in (0..snap.hours()).step_by(tick) {
        painter.vline(x(i), graph.y_range(), grid);
        painter.text(
            pos2(x(i), graph.bottom() + 5.),
            egui::Align2::CENTER_TOP,
            snap.valid(i)
                .unwrap()
                .format(if tick < 24 { "%H:%M" } else { "%a %-d" })
                .to_string(),
            font.clone(),
            axis,
        );
    }
    for (i, pair) in data.windows(2).enumerate() {
        if let [Some(a), Some(b)] = pair {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(x(i), y(a.percentile_90)),
                    pos2(x(i + 1), y(b.percentile_90)),
                    pos2(x(i + 1), y(b.percentile_10)),
                    pos2(x(i), y(a.percentile_10)),
                ],
                Color32::from_rgb(48, 92, 132),
                Stroke::NONE,
            ));
        }
    }
    if members {
        for trace in traces {
            for (i, pair) in trace.windows(2).enumerate() {
                if let [Some(a), Some(b)] = pair {
                    painter.line_segment(
                        [pos2(x(i), y(*a)), pos2(x(i + 1), y(*b))],
                        Stroke::new(0.7, Color32::from_rgba_unmultiplied(143, 193, 245, 52)),
                    );
                }
            }
        }
    }
    for (i, pair) in data.windows(2).enumerate() {
        if let [Some(a), Some(b)] = pair {
            painter.line_segment(
                [pos2(x(i), y(a.median)), pos2(x(i + 1), y(b.median))],
                Stroke::new(2., BLUE),
            );
        }
    }
    painter.vline(x(*hour), graph.y_range(), Stroke::new(1., GOLD));
    if let Some(d) = &data[*hour] {
        let point = pos2(x(*hour), y(d.median));
        painter.circle_filled(point, 6., fs::BASE);
        painter.circle_filled(point, 4., GOLD);
        let right = point.x > graph.center().x;
        let anchor = if right {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::LEFT_CENTER
        };
        let label = format!("{:.*} {units}", if units == "in" { 2 } else { 1 }, d.median);
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional(12.), fs::BASE);
        let bounds = anchor.anchor_size(
            point + vec2(if right { -11. } else { 11. }, 0.),
            galley.size(),
        );
        painter.rect_filled(bounds.expand2(vec2(5., 3.)), 4., GOLD);
        painter.galley(bounds.min, galley, fs::BASE);
    }
}
