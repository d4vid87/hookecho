//! Point-based guidance for both the lightweight viewer and the workbench.
use super::{
    forecast_briefing::{spawn, Job},
    hazards::Hazards,
    HookEchoApp,
};
use crate::ui::forecast_style as fs;
use crate::{geo, render::mercator, theme::glacier, ui::a11y::Named as _};
use chrono::Utc;
use egui::{vec2, Color32, Ui};
use egui_phosphor::regular as ph;
use wxdata::probsevere::{self, Snapshot, Storm};

#[derive(Default)]
pub(super) enum Page {
    #[default]
    Menu,
    Storms,
    Hazards,
}

#[derive(Default)]
pub(super) struct Tools {
    pub(super) open: bool,
    point: [f64; 2],
    label: String,
    pub(super) page: Page,
    history_tab: Option<usize>,
    storms: Trends,
    hazards: Hazards,
}

impl HookEchoApp {
    pub(super) fn forecast_target(&self) -> ([f64; 2], &'static str) {
        if let Some(pin) = self.analysis_pin.filter(|_| self.analyst_open || self.interface_pin_enabled()) {
            return (pin, "Analysis pin");
        }
        let (x, y) = self.views[self.active].camera.center;
        let (lon, lat) = mercator::world_to_lonlat(x, y);
        ([(lon + 180.).rem_euclid(360.) - 180., lat], "Map center")
    }

    pub(super) fn toggle_forecast_tools(&mut self) {
        self.weather_layers.open = false;
        if self.forecast_tools.open {
            self.forecast_tools = Tools::default();
            return;
        }
        let (point, label) = self.forecast_target();
        self.forecast_tools = Tools {
            open: true,
            point,
            label: label.into(),
            ..Default::default()
        };
    }

    pub(super) fn open_layer_trends(&mut self, point: [f64; 2]) {
        self.weather_layers.open = false;
        self.forecast_tools = Tools {
            open: true,
            point,
            label: "Selected cell".into(),
            page: Page::Storms,
            history_tab: Some(0),
            ..Default::default()
        };
    }

    pub(super) fn show_forecast_tools(&mut self, ctx: &egui::Context) {
        if !self.forecast_tools.open || self.obs_mode || self.embed {
            return;
        }
        let mut tools = std::mem::take(&mut self.forecast_tools);
        let mut open = true;
        if let Some(window) = self.drawer.page_sized_fixed(
            ctx,
            "Forecast tools",
            &mut open,
            448.,
            egui::Window::new("Forecast tools"),
        ) {
            window.show(ctx, |ui| {
                fs::apply(ui);
                let subpage = match tools.page {
                    Page::Menu => None,
                    Page::Storms => Some((ph::LIGHTNING, "Storm trends")),
                    Page::Hazards => Some((ph::WARNING, "Hazard outlooks")),
                };
                if let Some((icon, title)) = subpage {
                    ui.horizontal(|ui| {
                        if ui
                            .add(glacier::header_button(ph::CARET_LEFT))
                            .named("All forecast tools")
                            .clicked()
                        {
                            tools.page = Page::Menu;
                            tools.history_tab = None;
                            tools.storms.job = None;
                            tools.storms.requested_at = None;
                            tools.hazards = Hazards::default();
                            // Lay out the menu without this page's header before accepting input.
                            ui.ctx().request_discard("leaving forecast subpage");
                        }
                        fs::section(ui, icon, title);
                    });
                }
                if let Some(tab) = tools.history_tab {
                    let selected = fs::tabs(ui, &["Radar history", "NOAA ProbSevere"], tab).unwrap_or(tab);
                    tools.history_tab = Some(selected);
                    if selected == 0 {
                        if !self.layers_storm_history(ui) {
                            fs::caption(ui, "No matching cell history at this scan.");
                        }
                        return;
                    }
                    fs::caption(ui, "ProbSevere tracks storms independently. Check the distance and time before comparing.");
                }
                // On short landscape screens put the caption after the choices
                // so the location and the first full action fit together.
                let caption = "Latest forecast, independent of playback";
                let menu = matches!(tools.page, Page::Menu);
                let short = ui.clip_rect().height() < 180.;
                if menu && !short { fs::caption(ui, caption); }
                tools.location(self, ui);
                match tools.page {
                    Page::Menu => tools.menu(self, ui),
                    Page::Storms => tools.storms.show(self, ui, tools.point),
                    Page::Hazards => tools.hazards.show(self, ui, tools.point),
                }
                if menu && short { fs::caption(ui, caption); }
            });
        }
        if open && tools.open {
            self.forecast_tools = tools;
        }
    }
}

fn menu_item(ui: &mut Ui, icon: &str, title: &str, subtitle: &str) -> bool {
    let height = if ui.available_width() < 380. || ui.clip_rect().height() < 180. {
        50.
    } else {
        62.
    };
    let (rect, r) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
    let r = r
        .named(title)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(rect);
    let active = r.has_focus() || r.hovered();
    p.rect(
        rect,
        10,
        if active {
            glacier::SELECTED
        } else {
            glacier::TINT
        },
        egui::Stroke::new(
            1.,
            if active {
                glacier::ACCENT
            } else {
                glacier::EDGE
            },
        ),
        egui::StrokeKind::Inside,
    );
    let center = rect.left_center();
    p.text(
        center + vec2(23., 0.),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(22.),
        glacier::ACCENT,
    );
    p.text(
        center + vec2(47., -10.),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(16.),
        Color32::WHITE,
    );
    let ink = Color32::from_rgb(186, 207, 229);
    let mut job = egui::text::LayoutJob::simple_singleline(
        subtitle.to_owned(), egui::FontId::proportional(12.5), ink,
    );
    // Leave the same gutters for the leading icon and trailing chevron at all widths.
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 47. - 28.).max(1.));
    let line = p.layout_job(job);
    p.galley(center + vec2(47., 11. - line.size().y / 2.), line, ink);
    p.text(
        rect.right_center() - vec2(17., 0.),
        egui::Align2::CENTER_CENTER,
        ph::CARET_RIGHT,
        egui::FontId::proportional(16.),
        glacier::ACCENT,
    );
    r.clicked()
}

impl Tools {
    fn location(&mut self, app: &HookEchoApp, ui: &mut Ui) {
        let (here, label) = app.forecast_target();
        let [lon, lat] = self.point;
        let mut choice = None;
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 38.;
            egui::ComboBox::from_id_salt("forecast_target")
                .width(ui.available_width())
                .truncate()
                .selected_text(format!(
                    "{}   {}    ·    {lat:.3}°, {lon:.3}°",
                    ph::MAP_PIN,
                    self.label
                ))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(self.point == here, label).clicked() {
                        choice = Some((label.to_owned(), here));
                    }
                    for marker in &app.settings.markers {
                        let target = [marker.lon, marker.lat];
                        if ui
                            .selectable_label(self.point == target, &marker.name)
                            .clicked()
                        {
                            choice = Some((marker.name.clone(), target));
                        }
                    }
                })
                .response
                .named("Select forecast location");
        });
        if let Some((label, point)) = choice {
            self.label = label;
            if point != self.point {
                self.point = point;
                self.hazards = Hazards::default();
                self.storms.selected = None;
            }
        }
    }
    fn menu(&mut self, app: &mut HookEchoApp, ui: &mut Ui) {
        let [lon, lat] = self.point;
        if ui.available_width() < 380. {
            ui.spacing_mut().item_spacing.y = crate::ui::m3::SP_1;
        }
        if menu_item(
            ui,
            ph::CLOUD_RAIN,
            "Local forecast",
            "Next hour, daily outlook and planner",
        ) {
            app.fetch_point_forecast(ui.ctx(), lon, lat);
            self.open = false;
        }
        if menu_item(
            ui,
            ph::WARNING,
            "Hazard outlooks",
            "Flood, winter, fire and tropical",
        ) {
            self.page = Page::Hazards;
        }
        if menu_item(
            ui,
            ph::LIGHTNING,
            "Storm trends",
            "Track hail, wind and tornado odds",
        ) {
            self.page = Page::Storms;
        }
        if menu_item(
            ui,
            ph::WIND,
            "Atmospheric profile",
            "Soundings, parcels and wind shear",
        ) {
            app.fetch_sounding(lon, lat);
            self.open = false;
        }
        if menu_item(
            ui,
            ph::CHART_LINE,
            "Ensembles & AI",
            "Compare models and test predictions",
        ) {
            app.open_forecast_lab(ui.ctx(), lon, lat);
            self.open = false;
        }
        if super::LIGHTWEIGHT_VIEWER && !app.worldwide_view() && !app.comparing_forecast() {
            let environment = app.analysis_grid() && app.views.iter().any(|v| !v.show_radar);
            if menu_item(
                ui,
                ph::SQUARES_FOUR,
                if environment {
                    "Restore radar panes"
                } else {
                    "Storm environment"
                },
                if environment {
                    "Rain, velocity, CC and ZDR"
                } else {
                    "Moisture, CAPE, helicity and clouds"
                },
            ) {
                app.lean_storm_environment(ui.ctx(), self.point, !environment);
                self.open = false;
            }
        }
        if menu_item(
            ui,
            ph::CLOCK,
            "Forecast briefing",
            "Local outlook and storm arrival times",
        ) {
            let use_center = self.label == "Map center" && self.point == app.forecast_target().0;
            app.open_forecast_briefing_at((!use_center).then_some((&self.label, self.point)));
            self.open = false;
        }
    }
}

#[derive(Default)]
struct Trends {
    frames: Vec<Snapshot>,
    job: Option<Job<Vec<Snapshot>>>,
    error: Option<String>,
    requested_at: Option<f64>,
    selected: Option<String>,
}

fn storm_name(s: &Storm, point: [f64; 2]) -> String {
    let (distance, bearing) = geo::great_circle(point, s.center);
    format!(
        "{} mi {}   ·   Storm {}",
        (distance / 1.609344).round(),
        geo::compass(bearing as f32),
        s.id
    )
}

impl Trends {
    fn show(&mut self, app: &mut HookEchoApp, ui: &mut Ui, point: [f64; 2]) {
        if let Some(result) = self.job.as_ref().and_then(Job::take) {
            self.job = None;
            match result {
                Ok(frames) => {
                    self.frames = frames;
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }
        let now = ui.ctx().input(|i| i.time);
        let manual = ui
            .horizontal(|ui| {
                let stamp = self.frames.last().map_or_else(String::new, |f| {
                    format!(
                        "  ·  {}",
                        crate::timefmt::fmt_date_clock(f.valid, app.active_tz())
                    )
                });
                fs::caption(ui, format!("NOAA ProbSevere{stamp}"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled(
                        self.job.is_none(),
                        egui::Button::new(
                            egui::RichText::new(ph::ARROW_CLOCKWISE)
                                .size(18.)
                                .color(fs::ACCENT),
                        )
                        .min_size(vec2(34., 34.)),
                    )
                    .named("Refresh storm trends")
                    .clicked()
                })
                .inner
            })
            .inner;
        if self.job.is_none() && (manual || self.requested_at.is_none_or(|t| now - t >= 120.)) {
            let http = app.http.clone();
            let old = self.frames.clone();
            self.job = Some(spawn(app, ui.ctx(), async move {
                probsevere::recent(&http, old).await
            }));
            self.requested_at = Some(now);
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(10));
        if self.job.is_some() {
            crate::ui::loading(ui, "Checking NOAA ProbSevere…");
        }
        if let Some(e) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, format!("Update failed · {e}"));
        }
        let Some(frame) = self.frames.last() else {
            return;
        };
        let age = (Utc::now() - frame.valid).num_seconds();
        let stale = !(-60..=480).contains(&age) || self.error.is_some();
        if stale {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Older data or clock mismatch. Check official alerts.",
            );
        }
        if frame.storms.is_empty() {
            ui.weak("No tracked storms in this update.");
            return;
        }
        let mut storms: Vec<_> = frame.storms.iter().collect();
        storms.sort_by_cached_key(|s| (geo::great_circle(point, s.center).0 * 1000.) as u64);
        if self.selected.is_none() {
            self.selected = Some(storms[0].id.clone());
        }
        let current = storms
            .iter()
            .find(|s| Some(&s.id) == self.selected.as_ref());
        let label = current.map_or_else(
            || "Track ended · Select a storm".into(),
            |s| storm_name(s, point),
        );
        fs::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(fs::ACCENT, ph::CROSSHAIR);
                ui.strong(if current.is_some_and(|s| s.id == storms[0].id) {
                    "Nearest storm"
                } else {
                    "Selected storm"
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    fs::caption(ui, format!("{} tracked", storms.len()));
                });
            });
            ui.spacing_mut().interact_size.y = 36.;
            egui::ComboBox::from_id_salt("storm_target")
                .width(ui.available_width())
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for s in &storms {
                        ui.selectable_value(
                            &mut self.selected,
                            Some(s.id.clone()),
                            storm_name(s, point),
                        );
                    }
                })
                .response
                .named("Choose tracked storm");
            if let Some(storm) = current {
                let [lon, lat] = storm.center;
                ui.horizontal_wrapped(|ui| {
                    fs::caption(ui, format!("{lat:.2}°, {lon:.2}°"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !stale,
                                egui::Button::new((ph::MAP_PIN, "Center map"))
                                    .fill(glacier::SELECTED),
                            )
                            .named("Center map on storm")
                            .clicked()
                        {
                            for (i, v) in app.views.iter_mut().enumerate() {
                                if i == app.active || app.link_cameras {
                                    v.camera_motion.cancel();
                                    v.camera.center = mercator::lonlat_to_world(lon, lat);
                                    v.camera.zoom = v.camera.zoom.max(7.);
                                    v.recenter_on_ready = false;
                                }
                            }
                        }
                    });
                });
            }
        });
        let Some(id) = &self.selected else { return };
        let track = probsevere::track(&self.frames, id);
        let (Some((start, _)), Some((_, storm))) = (track.first(), track.last()) else {
            return;
        };
        let elapsed = (frame.valid - *start).num_seconds();
        fs::section(ui, ph::CLOCK, "Severe weather odds · Next hour");
        fs::caption(ui, "These odds apply to the selected storm along its path. Your location may be outside that path.");
        let series = |prob: bool, index: usize| {
            track
                .iter()
                .map(|(t, s)| {
                    (
                        (*t - *start).num_seconds(),
                        if prob {
                            s.probabilities[index]
                        } else {
                            s.signals[index]
                        },
                    )
                })
                .collect::<Vec<_>>()
        };
        fs::card(ui, |ui| {
            let any = storm.probabilities[0].map_or_else(|| "—".into(), |v| format!("{v:.0}%"));
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(any)
                        .size(28.)
                        .strong()
                        .color(fs::ACCENT),
                );
                ui.strong("Any severe hazard");
            });
            let history = series(true, 0);
            if track.len() > 1 {
                probability_history(ui, &history, elapsed);
                fs::caption(
                    ui,
                    format!(
                        "{}–{} UTC   ·   {} updates",
                        start.format("%H:%M"),
                        frame.valid.format("%H:%M"),
                        track.len()
                    ),
                );
            } else {
                fs::caption(ui, "One update so far. Waiting for a continuous track.");
            }
            ui.separator();
            for (i, (label, color)) in [
                ("Hail", fs::MINT),
                ("Wind", fs::GOLD),
                ("Tornado", Color32::from_rgb(255, 148, 146)),
            ]
            .into_iter()
            .enumerate()
            {
                trend_row(ui, label, &series(true, i + 1), elapsed, true, 0, color);
            }
            if track.len() > 1 {
                fs::caption(ui, "Change since the first update in percentage points.");
            }
        });
        fs::section(ui, ph::CHART_LINE, "Storm development");
        fs::caption(
            ui,
            "Each row has its own scale. Gaps mean a reading is missing.",
        );
        fs::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            for (i, (label, digits)) in [
                ("Peak dBZ", 1),
                ("50 dBZ top · km", 1),
                ("Flashes/min", 1),
                ("Az. shear · /s", 4),
                ("Hail est. · in", 2),
                ("MLCAPE · J/kg", 0),
                ("MLCIN · J/kg", 0),
                ("Bulk shear · kt", 0),
            ]
            .iter()
            .enumerate()
            {
                if i == 5 {
                    ui.separator();
                }
                trend_row(
                    ui,
                    label,
                    &series(false, i),
                    elapsed,
                    false,
                    *digits,
                    if i < 5 { fs::ACCENT } else { fs::MINT },
                );
            }
        });
    }
}

fn trend_row(
    ui: &mut Ui,
    label: &str,
    values: &[(i64, Option<f64>)],
    elapsed: i64,
    prob: bool,
    digits: usize,
    color: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), egui::Sense::hover());
    let p = ui.painter_at(rect);

    let text = |x, align, s: &str, c| {
        p.text(
            egui::pos2(x, rect.center().y),
            align,
            s,
            egui::FontId::proportional(13.),
            c,
        )
    };
    text(
        rect.left(),
        egui::Align2::LEFT_CENTER,
        label,
        ui.visuals().text_color(),
    );
    let last = values.last().and_then(|v| v.1);
    let value = last.map_or_else(
        || "—".into(),
        |v| {
            if prob {
                format!("{v:.0}%")
            } else {
                format!("{v:.digits$}")
            }
        },
    );
    text(
        rect.right() - if prob { 49. } else { 0. },
        egui::Align2::RIGHT_CENTER,
        &value,
        color,
    );
    if elapsed <= 0 {
        return;
    }
    if prob {
        if let Some((first, end)) = values[0]
            .1
            .zip(last)
            .filter(|_| values.iter().all(|v| v.1.is_some()))
        {
            text(
                rect.right(),
                egui::Align2::RIGHT_CENTER,
                &change(first, end),
                color,
            );
        }
    }
    let chart = egui::Rect::from_min_max(
        rect.min + vec2(115., 6.),
        rect.max - vec2(if prob { 102. } else { 78. }, 6.),
    );
    if chart.width() < 25. {
        return;
    }
    let (min, max) = if prob {
        (0., 100.)
    } else {
        values
            .iter()
            .filter_map(|v| v.1)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    };
    p.hline(
        chart.x_range(),
        chart.bottom(),
        egui::Stroke::new(1., fs::EDGE),
    );
    let mut previous = None;
    for (sec, val) in values {
        let at = val.map(|v| {
            egui::pos2(
                chart.left() + chart.width() * (*sec as f32 / elapsed as f32),
                if max > min {
                    chart.bottom() - chart.height() * ((v - min) / (max - min)) as f32
                } else {
                    chart.center().y
                },
            )
        });
        if let Some(pt) = at {
            if let Some(prev) = previous {
                p.line_segment([prev, pt], egui::Stroke::new(1.6, color));
            }
            p.circle_filled(pt, if *sec == elapsed { 3. } else { 1.6 }, color);
        }
        previous = at;
    }
}

fn change(from: f64, to: f64) -> String {
    if (to - from).round() == 0. {
        "0".into()
    } else {
        format!("{:+.0}", to - from)
    }
}

// Use the entire observed interval, including missing endpoints. Label the
// upper bound so a small change can be read without implying a large risk.
fn probability_history(ui: &mut Ui, values: &[(i64, Option<f64>)], elapsed: i64) {
    if elapsed <= 0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 65.), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let top = (values.iter().filter_map(|v| v.1).fold(1f64, f64::max) / 10.).ceil() * 10.;
    let plot = egui::Rect::from_min_max(rect.min + vec2(38., 8.), rect.max - vec2(6., 8.));
    for (y, value) in [
        (plot.top(), top),
        (plot.center().y, top * 0.5),
        (plot.bottom(), 0.),
    ] {
        p.hline(plot.x_range(), y, egui::Stroke::new(1., fs::EDGE));
        p.text(
            egui::pos2(rect.left(), y),
            egui::Align2::LEFT_CENTER,
            format!("{value:.0}%"),
            egui::FontId::proportional(11.),
            fs::MUTED,
        );
    }
    let mut prev = None;
    for &(sec, value) in values {
        let at = value.map(|v| {
            egui::pos2(
                plot.left() + plot.width() * sec as f32 / elapsed as f32,
                plot.bottom() - plot.height() * (v / top) as f32,
            )
        });
        if let Some(pt) = at {
            if let Some(last) = prev {
                p.line_segment([last, pt], egui::Stroke::new(2., fs::ACCENT));
            }
            p.circle_filled(pt, if sec == elapsed { 4. } else { 2.5 }, fs::ACCENT);
        }
        prev = at;
    }
}
