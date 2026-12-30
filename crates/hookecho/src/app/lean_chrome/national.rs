//! Observation and model controls for the lightweight national map.
use super::{glacier, HealthState, HookEchoApp, Moment, RequestLane};
use crate::app::jet_stream;
use crate::app::lean_modes::FORECAST_HOURS;
use crate::app::national_timeline::{Step, FIRST_LEAD, LAST_LEAD, NEAR};
use crate::fronts_draw::{front_sample, pressure_symbol};
use crate::render::FieldLayer;
use crate::timefmt::{fmt_clock, fmt_date_clock};
use crate::ui::a11y::Named as _;
use crate::workspace_style::NEON_GREEN;
use chrono::Utc;
use egui::{vec2, Align2, Color32, FontId, Rect, RichText, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use wxdata::fronts::FrontKind;

const INK: Color32 = Color32::from_rgb(239, 246, 255);
const MUTED: Color32 = Color32::from_rgb(176, 197, 219);
const AMBER: Color32 = Color32::from_rgb(255, 199, 121);
const WELL: Color32 = Color32::BLACK;
const EDGE: Color32 = Color32::from_rgb(49, 68, 90);

pub(super) fn surface() -> egui::Frame {
    egui::Frame::new()
        .fill(glacier::panel())
        .stroke(Stroke::new(1., Color32::from_rgb(66, 88, 112)))
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(11, 5))
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(96),
        })
}

fn icon_action(ui: &mut Ui, icon: &str, label: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(icon).color(MUTED).size(18.))
            .frame_when_inactive(false)
            .min_size(vec2(34., 36.)),
    )
    .named(label)
    .clicked()
}

fn source_switch(ui: &mut Ui, forecast: bool, preview: bool) -> Option<bool> {
    let mut selected = None;
    egui::Frame::new()
        .fill(WELL)
        .corner_radius(10)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let width = (ui.available_width() - 2.) / 2.;
                for (model, icon, label) in [
                    (false, ph::BROADCAST, "Live radar"),
                    (true, ph::CLOCK, "HRRR forecast"),
                ] {
                    let active = model == forecast && !preview;
                    let color = if active { glacier::ON_ACCENT } else { MUTED };
                    let text = RichText::new(label)
                        .color(color)
                        .size(if width < 119. { 12.5 } else { 14. })
                        .strong();
                    let button = if width < 119. {
                        egui::Button::new(text)
                    } else {
                        egui::Button::new((RichText::new(icon).size(17.).color(color), text))
                    };
                    let button = if active {
                        button.fill(glacier::accent()).stroke(Stroke::NONE)
                    } else {
                        button.frame_when_inactive(false)
                    };
                    let response = ui
                        .add_sized([width, 38.], button.corner_radius(8))
                        .named_toggle(label, active);
                    let hint = if model {
                        "High-Resolution Rapid Refresh simulated radar"
                    } else {
                        "Observed radar from the MRMS mosaic"
                    };
                    if response.on_hover_text(hint).clicked() && !active {
                        selected = Some(model);
                    }
                }
            });
        });
    selected
}

const LAST_INDEX: usize = NEAR.len() + (LAST_LEAD - FIRST_LEAD) as usize;

fn timeline_step(index: usize) -> Step {
    NEAR.get(index)
        .copied()
        .unwrap_or_else(|| Step::Lead(FIRST_LEAD + (index.min(LAST_INDEX) - NEAR.len()) as u8))
}

// The first part of the scale uses 15-minute steps. The last part shows
// hourly leads from a model cycle with its own time origin.
fn timeline_fraction(index: usize) -> f32 {
    if index < NEAR.len() {
        index as f32 * 0.075
    } else {
        0.55 + 0.45 * (index - NEAR.len()) as f32 / (LAST_INDEX - NEAR.len()) as f32
    }
}

fn timeline_picker(ui: &mut Ui, selected: Step) -> Option<Step> {
    let current = (0..=LAST_INDEX)
        .find(|i| timeline_step(*i) == selected)
        .unwrap_or(4);
    let mut pick = None;
    let mut focus = current;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.;
        ui.spacing_mut().button_padding.x = 5.;
        if ui
            .add_enabled_ui(current > 0, |ui| {
                icon_action(ui, ph::CARET_LEFT, "Earlier frame")
            })
            .inner
        {
            pick = current.checked_sub(1);
        }
        let width = (ui.available_width() - 36.).max(96.);
        let (rect, response) =
            ui.allocate_exact_size(vec2(width, 38.), egui::Sense::click_and_drag());
        let response = response.named("National radar timeline");
        let left = rect.left() + 7.;
        let span = rect.width() - 14.;
        let at = |i| egui::pos2(left + timeline_fraction(i) * span, rect.top() + 12.);
        if response.clicked() || response.dragged() || response.drag_stopped() {
            if let Some(pos) = response
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))
            {
                let distance = |i| (at(i).x - pos.x).abs();
                focus = (0..=LAST_INDEX)
                    .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
                    .unwrap();
                // Commit only on release, avoiding a grid download per crossed tick.
                if response.clicked() || response.drag_stopped() {
                    pick = Some(focus);
                }
            }
        }
        let painter = ui.painter();
        for (first, last, color) in [
            (0, 4, NEON_GREEN),
            (4, 6, AMBER),
            (7, LAST_INDEX, glacier::accent()),
        ] {
            painter.line_segment(
                [at(first), at(last)],
                Stroke::new(3., color.gamma_multiply(0.58)),
            );
        }
        for i in 0..=LAST_INDEX {
            let color = match timeline_step(i) {
                Step::History(_) | Step::Now => NEON_GREEN,
                Step::Projection(_) => AMBER,
                Step::Lead(_) => glacier::accent(),
            };
            painter.circle_filled(at(i), if i == 4 { 4. } else { 1.8 }, color);
        }
        painter.circle(at(focus), 5.5, INK, Stroke::new(1.5, WELL));
        for (i, text, align, color) in [
            (0, "−1h", Align2::LEFT_TOP, MUTED),
            (4, "Now", Align2::CENTER_TOP, NEON_GREEN),
            (LAST_INDEX, "HRRR +18h", Align2::RIGHT_TOP, glacier::accent()),
        ] {
            painter.text(
                at(i) + vec2(0., 9.),
                align,
                text,
                FontId::proportional(11.),
                color,
            );
        }
        if ui
            .add_enabled_ui(current < LAST_INDEX, |ui| {
                icon_action(ui, ph::CARET_RIGHT, "Later frame")
            })
            .inner
        {
            pick = Some(current + 1);
        }
    });
    let step = timeline_step(focus);
    if step != Step::Now || focus != current {
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 18.;
            let (source, color) = match step {
                Step::History(_) => ("Observed", NEON_GREEN),
                Step::Now => ("MRMS", NEON_GREEN),
                Step::Projection(_) => ("Estimate", AMBER),
                Step::Lead(_) => ("Forecast", glacier::accent()),
            };
            let label = if focus != current { "Seek to" } else { source };
            ui.label(RichText::new(step.label()).strong().color(INK).size(14.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(label).size(12.).color(color));
            });
        });
    }
    pick.filter(|i| *i != current).map(timeline_step)
}

fn forecast_hours(ui: &mut Ui, hour: u8) -> Option<u8> {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let width = (ui.available_width() - 16.) / FORECAST_HOURS.len() as f32;
        for h in FORECAST_HOURS {
            let active = hour == h;
            let color = if active { INK } else { MUTED };
            let button = glacier::tab(
                active,
                RichText::new(format!("+{h}h")).size(13.).color(color),
            )
            .corner_radius(7);
            if ui
                .add_sized([width, 38.], button)
                .named_toggle(&format!("Forecast hour {h}"), active)
                .clicked()
            {
                return Some(h);
            }
        }
        None
    })
    .inner
}

// National Overview has one panel, shared by the wide and compact layouts.
fn folded_id() -> egui::Id {
    egui::Id::new("national_folded")
}

fn legend_id() -> egui::Id {
    egui::Id::new("national_weather_legend")
}

impl HookEchoApp {
    pub(in crate::app) fn reset_national_panel(ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.remove::<bool>(egui::Id::new("Focus National"));
            d.remove::<bool>(folded_id());
            d.remove::<bool>(legend_id());
        });
    }

    pub(super) fn lean_national_panel(
        &mut self,
        ui: &mut Ui,
        map: Rect,
        available: f32,
        compact: bool,
    ) {
        let host = self.national_host(ui.ctx(),map);
        ui.set_width(host.map_or_else(||(available - 24.).clamp(198., 304.),|r|r.width()-24.));
        let small = map.width() < 600. || map.height() < 550.;
        ui.spacing_mut().item_spacing = vec2(5., if small { 2. } else { 4. });
        let forecast = self.national_forecast();
        let fold = folded_id();
        let folded = self.layout_draft.is_none() && (compact || ui.data(|d| d.get_temp::<bool>(fold).unwrap_or(false)));
        let custom_height = host.filter(|_| !folded).map(|r|r.height()-12.);
        if let Some(h) = custom_height { ui.set_height(h); }
        let short = ui.available_width() < 231.;
        let key = legend_id();
        if !folded
            && !forecast
            && !self.national_timeline.previewing()
            && ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false))
        {
            weather_legend(ui, map, key, custom_height);
            return;
        }
        // The status Area inherits the shorter station card on first entry.
        // Set the height before drawing the title since set_max_height also
        // resets the cursor to the top of the card.
        let footer = if map.width() < 976. { 148. } else { 92. };
        ui.set_max_height(custom_height.unwrap_or_else(||(map.bottom() - ui.cursor().top() - footer).max(150.)));
        ui.horizontal(|ui| {
            let title = if folded {
                self.national_step().label()
            } else if short {
                "National".into()
            } else {
                "National overview".into()
            };
            if !short && ui.available_width() >= if host.is_some() { 320. } else { 253. } {
                ui.label(
                    RichText::new(ph::GLOBE_HEMISPHERE_WEST)
                        .size(21.)
                        .color(glacier::accent()),
                );
            }
            ui.label(
                RichText::new(title)
                    .size(if ui.available_width() < 240. {
                        14.
                    } else {
                        17.
                    })
                    .strong()
                    .color(
                        if folded
                            && (forecast || matches!(self.national_step(), Step::Projection(_)))
                        {
                            AMBER
                        } else {
                            INK
                        },
                    ),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                if !compact {
                    let (icon, label) = if folded {
                        (ph::CARET_DOWN, "Expand national controls")
                    } else {
                        (ph::CARET_UP, "Collapse national controls")
                    };
                    if icon_action(ui, icon, label) {
                        ui.data_mut(|d| d.remove::<bool>(egui::Id::new("Focus National")));
                        ui.data_mut(|d| d.insert_temp(fold, !folded));
                        ui.ctx().request_repaint();
                    }
                    if host.is_some() && !folded {
                        let focused = super::layout::panels::national_focus(ui.ctx());
                        let icon = if focused { ph::ARROWS_IN } else { ph::ARROWS_OUT };
                        let label = if focused { "Restore National" } else { "Focus National" };
                        let button = egui::Button::new(RichText::new(icon).color(MUTED).size(18.))
                            .frame_when_inactive(false);
                        if ui.add_sized(vec2(38., 36.), button).named(label).clicked() {
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("Focus National"), !focused));
                        }
                    }
                    if icon_action(ui, ph::CORNERS_OUT, "Fit U.S. to map") {
                        self.fit_lean_national(map);
                    }
                }
            });
        });
        if folded {
            self.national_controls(ui, true, short, small, key);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("national_timeline_controls")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    self.national_controls(ui, false, short, small, key)
                });
        }
    }

    fn national_controls(
        &mut self,
        ui: &mut Ui,
        folded: bool,
        short: bool,
        small: bool,
        key: egui::Id,
    ) {
        if !folded {
            if let Some(model) = source_switch(
                ui,
                self.national_forecast(),
                self.national_timeline.previewing(),
            ) {
                self.set_national_source(model);
                ui.ctx().request_repaint();
            }
            if let Some(step) = timeline_picker(ui, self.national_step()) {
                self.select_national_step(step, ui.ctx());
                ui.ctx().request_repaint();
            }
            ui.add_space(2.);
        }

        if let Some((product, time)) = self.model_header(self.active) {
            ui.label(RichText::new(product).color(glacier::accent()));
            ui.small(time);
            return;
        }
        let forecast = self.national_forecast();
        let preview = self.national_timeline.previewing();
        let layer = if forecast {
            FieldLayer::Hrrr
        } else {
            FieldLayer::Mrms
        };
        let health = self.request_health(RequestLane::Field(layer)).state();
        let failed = health == HealthState::Failed;
        let stamp = if preview {
            None
        } else if forecast {
            self.national_forecast_stamp()
        } else {
            self.field_state(self.active, layer)
                .and_then(|state| state.metadata.as_ref())
                .map(|(_, stamp)| stamp)
        };
        let hidden = stamp.is_some() && !self.field_aligned(self.active, layer);
        // Keep the previous station's local clock (including the user's UTC setting).
        let site = self
            .workspace_return_session
            .as_ref()
            .and_then(|s| s.workspace.panes.get(s.workspace.active))
            .and_then(|p| p.site.as_deref());
        let tz = self.settings.tz_for(site);
        let run = stamp
            .and_then(|stamp| stamp.run_time)
            .or(self.national_timeline.pinned_run);
        if let Some(stamp) = stamp {
            let time = stamp.valid_time;
            let age = (Utc::now() - time).num_minutes().max(0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let tint = if forecast || hidden || failed {
                    AMBER
                } else {
                    NEON_GREEN
                };
                let (_, marker) = ui.allocate_space(vec2(12., 18.));
                ui.painter()
                    .circle_filled(marker.center(), 6., tint.gamma_multiply(0.16));
                ui.painter().circle_filled(marker.center(), 3., tint);
                let clock = if forecast {
                    fmt_date_clock(time, tz)
                } else {
                    fmt_clock(time, tz, false)
                };
                ui.label(
                    RichText::new(if forecast { "Valid" } else { "MRMS" })
                        .size(13.)
                        .color(tint),
                );
                ui.label(
                    RichText::new(clock)
                        .size(if short { 13. } else { 15. })
                        .strong()
                        .color(INK),
                );
                if !forecast {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let status = if hidden {
                            "Hidden".into()
                        } else if failed {
                            format!("Delayed · {age}m")
                        } else if self.national_loop.active() {
                            format!("Loop · {age}m ago")
                        } else {
                            format!("{age} min ago")
                        };
                        ui.label(RichText::new(status).size(12.).color(if hidden {
                            AMBER
                        } else {
                            MUTED
                        }));
                    });
                }
            });
        }
        let progress = self.national_loop.progress();
        if let Some((target, base, error)) = self.national_timeline.preview_status() {
            if let Some(error) = error {
                let reason = if matches!(self.national_step(), Step::Projection(_)) {
                    "Motion unavailable"
                } else {
                    "No matching scan"
                };
                let mut retry = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(reason).size(13.).color(AMBER))
                        .on_hover_text(error);
                    retry = !folded && ui.button("Retry").named("Retry national data").clicked();
                });
                if retry {
                    self.select_national_step(self.national_step(), ui.ctx());
                    ui.ctx().request_repaint();
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    if self.national_timeline.loading() {
                        ui.add(egui::Spinner::new().size(14.).color(glacier::accent()));
                    }
                    let label = if self.national_timeline.loading() {
                        "Seeking"
                    } else if base.is_some() {
                        "Valid"
                    } else {
                        "Scan"
                    };
                    ui.label(
                        RichText::new(format!("{label}  {}", fmt_date_clock(target, tz)))
                            .color(INK)
                            .size(14.),
                    );
                });
                if let Some(time) = base.filter(|_| !folded) {
                    ui.label(
                        RichText::new(format!(
                            "Based on MRMS at {} · ≥16 dBZ",
                            fmt_clock(time, tz, false)
                        ))
                        .color(MUTED)
                        .size(12.),
                    );
                    ui.label(
                        RichText::new("Only tracked echoes shown. Storms may grow or fade.")
                            .color(AMBER)
                            .size(12.),
                    );
                }
            }
        } else if let Some(done) = progress.filter(|_| folded || stamp.is_none()) {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.).color(glacier::accent()));
                ui.label(
                    RichText::new(format!(
                        "Preparing loop  ·  {done} of {}",
                        FORECAST_HOURS.len()
                    ))
                    .size(13.)
                    .color(MUTED),
                );
            });
        } else if progress.is_none() && (failed || hidden || stamp.is_none()) {
            let source = if forecast { "HRRR" } else { "MRMS" };
            let retry = health != HealthState::Fetching && (failed || hidden);
            let label = if hidden && forecast {
                "Forecast expired".into()
            } else if hidden {
                "Radar data out of date".into()
            } else if failed && stamp.is_some() {
                format!("{source} update failed")
            } else if failed {
                format!("{source} unavailable")
            } else {
                format!("Loading {source}…")
            };
            ui.horizontal(|ui| {
                if !retry {
                    ui.add(egui::Spinner::new().size(14.).color(glacier::accent()));
                }
                ui.label(
                    RichText::new(label)
                        .size(13.)
                        .color(if retry { AMBER } else { MUTED }),
                );
                if retry && ui.button("Retry").named("Retry national data").clicked() {
                    if forecast {
                        self.clear_national_loop();
                        self.national_timeline.pinned_run = None;
                        self.hrrr_fetched_hour = None;
                    } else {
                        self.fields.entry(layer).or_default().last_fetch = None;
                    }
                    ui.ctx().request_repaint();
                }
            });
        }
        if folded {
            return;
        }
        if forecast {
            let run = run.map(|start| fmt_clock(start, tz, false));
            self.forecast_playback(ui, run.as_deref(), short);
            if let Some(hour) = forecast_hours(ui, self.hrrr_fcst_hour) {
                self.select_national_step(Step::Lead(hour), ui.ctx());
                ui.ctx().request_repaint();
            }
        }
        if self.views[self.active].show_legend {
            self.national_scale(ui);
        }
        ui.add_space(2.);
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.cursor().top(),
            Stroke::new(1., EDGE),
        );
        if forecast || preview {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(ph::CLOCK).size(16.).color(AMBER));
                let label = match self.national_step() {
                    Step::History(_) => "Past radar",
                    Step::Projection(_) => "Projection",
                    _ => "Simulated radar",
                };
                ui.label(RichText::new(label).size(12.5).color(AMBER));
                if self.filters.show_alerts {
                    ui.label(RichText::new("·  Live warnings").size(12.5).color(MUTED));
                }
            });
        } else {
            let surface = self
                .fronts
                .as_ref()
                .and_then(|a| a.valid)
                .map(|t| fmt_clock(t, tz, false));
            let jet = self
                .jet_stream
                .as_ref()
                .filter(|j| j.current())
                .map(|j| fmt_clock(j.run, tz, false));
            let wpc_failed = self
                .request_health(RequestLane::Feed("Surface analysis"))
                .state()
                == HealthState::Failed;
            let jet_failed = self.request_health(jet_stream::LANE).state() == HealthState::Failed
                || self.jet_stream.as_ref().is_some_and(|j| !j.current());
            ui.add_space(3.);
            if layer_row(ui, true, self.show_fronts, surface, wpc_failed, small) {
                self.show_fronts = !self.show_fronts;
                if !self.show_fronts {
                    self.clear_environment_point();
                } else if wpc_failed {
                    self.fronts_last_fetch = None;
                }
            }
            if layer_row(ui, false, self.show_jet_stream, jet, jet_failed, small) {
                self.show_jet_stream = !self.show_jet_stream;
                if self.show_jet_stream && jet_failed {
                    self.jet_last_fetch = None;
                }
            }
            legend_button(ui, key);
        }
        ui.add_space(2.);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            let waiting = self.national_timeline.comparing();
            let label = if waiting { "Cancel" } else { "Compare" };
            if ui
                .add_sized(
                    [width, 36.],
                    egui::Button::new(RichText::new(label).color(glacier::accent())),
                )
                .named("Compare forecast with radar")
                .on_hover_text(
                    "Check a 3-hour HRRR forecast against radar for the latest complete hour",
                )
                .clicked()
            {
                self.compare_national_forecast(ui.ctx());
            }
            if ui
                .add_sized(
                    [width, 36.],
                    egui::Button::new(RichText::new("Briefing").color(glacier::accent())),
                )
                .named("Forecast briefing")
                .on_hover_text("Compare three model runs for cities and check SPC outlook changes")
                .clicked()
            {
                self.open_forecast_briefing();
            }
        });
        if self.national_timeline.comparing() {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Spinner::new().size(14.).color(glacier::accent()));
                ui.small("Loading earlier HRRR forecast…");
            });
        }
        if let Some(error) = &self.national_timeline.comparison_error {
            ui.colored_label(AMBER, error);
        }
    }

    fn forecast_playback(&mut self, ui: &mut Ui, run: Option<&str>, short: bool) {
        let playing = self.national_loop.active();
        let (icon, label, name) = if playing {
            (ph::PAUSE, "Pause", "Pause HRRR loop")
        } else {
            (ph::PLAY, "Play loop", "Play HRRR loop")
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let clock = match (run, self.national_loop.progress()) {
                (Some(_), Some(done)) => {
                    ui.add(egui::Spinner::new().size(14.).color(glacier::accent()));
                    format!("Loading {done} of {}", FORECAST_HOURS.len())
                }
                (Some(t), None) => format!("{t} run"),
                (None, _) => "Model run".to_owned(),
            };
            ui.label(
                RichText::new(clock)
                    .size(if short { 11.5 } else { 13. })
                    .color(MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let fill = crate::workspace_style::playback_action_color(playing);
                let text = Color32::BLACK;
                let button = egui::Button::new((
                    RichText::new(icon).size(16.).color(text),
                    RichText::new(label).strong().size(13.).color(text),
                ))
                .fill(fill)
                .stroke(Stroke::new(1., glacier::EDGE))
                .corner_radius(8);
                if ui
                    .add_sized([if short { 88. } else { 100. }, 36.], button)
                    .named_toggle(name, playing)
                    .clicked()
                {
                    if playing {
                        self.pause_national_loop();
                    } else {
                        self.play_national_loop();
                    }
                    ui.ctx().request_repaint();
                }
            });
        });
        if self.national_loop.unavailable() {
            ui.label(
                RichText::new("Loop unavailable. Try Play loop again.")
                    .color(AMBER)
                    .size(12.),
            );
        } else if playing
            && self.national_loop.progress().is_none()
            && self.national_loop.frame_count() < FORECAST_HOURS.len()
        {
            ui.label(
                RichText::new(format!(
                    "{} forecast hours available",
                    self.national_loop.frame_count()
                ))
                .color(MUTED)
                .size(12.),
            );
        }
    }

    fn national_scale(&self, ui: &mut Ui) {
        // Sample the same reflectivity palette as both gridded layers.
        let cutoff = self.settings.gate_filter(true);
        let key = egui::Id::new(("national_scale", self.palettes.gen, cutoff.map(f32::to_bits)));
        let texture = ui
            .data(|d| d.get_temp::<egui::TextureHandle>(key))
            .unwrap_or_else(|| {
                let table = self.palettes.table(Moment::Reflectivity);
                let colors = (0..256)
                    .map(|i| {
                        let dbz = 10. + 60. * i as f32 / 255.;
                        let [r, g, b, a] = table.sample(dbz).unwrap_or_default();
                        let a = if cutoff.is_some_and(|min| dbz < min) { a.min(45) } else { a };
                        Color32::from_rgba_unmultiplied(r, g, b, a)
                    })
                    .collect();
                let texture = ui.ctx().load_texture(
                    "National reflectivity",
                    egui::ColorImage::new([256, 1], colors),
                    egui::TextureOptions::LINEAR,
                );
                ui.data_mut(|d| d.insert_temp(key, texture.clone()));
                texture
            });
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 34.));
        let bar = Rect::from_min_size(rect.min + vec2(0., 5.), vec2(rect.width(), 8.));
        egui::Image::new(&texture)
            .corner_radius(4)
            .paint_at(ui, bar);
        ui.painter().rect_stroke(
            bar,
            4,
            Stroke::new(1., Color32::from_white_alpha(30)),
            StrokeKind::Inside,
        );
        for (point, align, label) in [
            (rect.left_bottom(), Align2::LEFT_BOTTOM, "Light"),
            (rect.center_bottom(), Align2::CENTER_BOTTOM, "40 dBZ"),
            (rect.right_bottom(), Align2::RIGHT_BOTTOM, "Heavy"),
        ] {
            ui.painter()
                .text(point, align, label, FontId::proportional(12.), MUTED);
        }
    }
}

// Schematic for the layer toggle and the key. The map uses the same arrow and wind ramp.
fn wind_sample(p: &egui::Painter, r: Rect) {
    for (y, speed) in [(-6., 70.), (0., 135.), (6., 95.)] {
        let tint = jet_stream::color(speed);
        let pts = (0..=16)
            .map(|i| {
                let t = i as f32 / 16.;
                egui::pos2(
                    r.left() + r.width() * t,
                    r.center().y + y + 3.5 * (t * std::f32::consts::TAU).cos(),
                )
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.6, tint)));
    }
    jet_stream::arrow(
        p,
        r.center() + vec2(9., -3.),
        vec2(1., 0.),
        jet_stream::color(145.),
        1.,
    );
}

fn layer_row(
    ui: &mut Ui,
    surface: bool,
    on: bool,
    valid: Option<String>,
    failed: bool,
    small: bool,
) -> bool {
    let (name, title, source) = if surface {
        ("Fronts and pressure", "Fronts & pressure", "WPC")
    } else {
        ("Jet stream", "Jet stream", "GFS")
    };
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if small { 39. } else { 46. }),
        egui::Sense::click(),
    );
    let response = response
        .named_toggle(name, on)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if response.hovered() || response.has_focus() {
        p.rect(
            r.expand(2.),
            8,
            glacier::TINT,
            Stroke::new(1., glacier::EDGE),
            StrokeKind::Inside,
        );
    }
    let narrow = r.width() < 232.;
    let icon = Rect::from_center_size(
        r.left_center() + vec2(if narrow { 18. } else { 23. }, 0.),
        vec2(if narrow { 34. } else { 44. }, 36.),
    );
    p.rect_filled(icon, 9, WELL);
    if surface {
        front_sample(p, icon.shrink(4.), FrontKind::Stationary);
    } else {
        wind_sample(p, icon.shrink(5.));
    }
    let origin = icon.right_center() + vec2(if narrow { 6. } else { 10. }, 0.);
    p.text(
        origin - vec2(0., 9.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(if narrow { 12.5 } else { 14.5 }),
        INK,
    );
    let status = if !on {
        if surface {
            "Surface analysis".into()
        } else {
            "Upper-level winds".into()
        }
    } else if let Some(time) = valid {
        if !surface && r.width() >= 280. {
            format!("GFS 250 hPa  ·  {time}")
        } else {
            format!("{source}  ·  {time}")
        }
    } else if failed {
        format!("{source} unavailable")
    } else {
        format!("Loading {source}…")
    };
    p.text(
        origin + vec2(0., 10.),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(if narrow { 11. } else { 12. }),
        if on && failed { AMBER } else { MUTED },
    );
    let toggle = Rect::from_center_size(r.right_center() - vec2(19., 0.), vec2(35., 20.));
    p.rect_filled(toggle, 10, if on { glacier::accent() } else { EDGE });
    p.circle_filled(
        toggle.center() + vec2(if on { 7.5 } else { -7.5 }, 0.),
        7.5,
        if on { glacier::ON_ACCENT } else { MUTED },
    );
    response.clicked()
}

fn legend_button(ui: &mut Ui, key: egui::Id) {
    ui.add_space(2.);
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 38.), egui::Sense::click());
    let response = response
        .named("Weather legend")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let highlight = response.hovered() || response.has_focus();
    p.rect(
        r,
        9,
        if highlight {
            glacier::SELECTED
        } else {
            glacier::TINT
        },
        Stroke::new(
            1.,
            if highlight {
                glacier::accent()
            } else {
                glacier::EDGE
            },
        ),
        StrokeKind::Inside,
    );
    let origin = r.left_center();
    p.text(
        origin + vec2(19., 0.),
        Align2::CENTER_CENTER,
        ph::BOOK_OPEN,
        FontId::proportional(18.),
        glacier::accent(),
    );
    p.text(
        origin + vec2(35., 0.),
        Align2::LEFT_CENTER,
        "Weather legend",
        FontId::proportional(13.5),
        INK,
    );
    let end = r.right_center();
    if r.width() >= 225. {
        pressure_symbol(p, end - vec2(71., 0.), 9., true);
        pressure_symbol(p, end - vec2(45., 0.), 9., false);
    }
    p.text(
        end - vec2(16., 0.),
        Align2::CENTER_CENTER,
        ph::CARET_RIGHT,
        FontId::proportional(15.),
        glacier::accent(),
    );
    ui.add_space(3.);
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(key, true));
        ui.ctx().request_repaint();
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(11.)
                .strong()
                .color(glacier::accent()),
        );
        ui.painter().hline(
            ui.available_rect_before_wrap().x_range(),
            ui.cursor().center().y,
            Stroke::new(1., EDGE),
        );
    });
}

fn symbol_row(ui: &mut Ui, title: &str, detail: &str, paint: impl FnOnce(&egui::Painter, Rect)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        let width = if ui.available_width() >= 255. {
            56.
        } else {
            41.
        };
        let (_, r) = ui.allocate_space(vec2(width, 36.));
        ui.painter().rect_filled(r, 8, WELL);
        paint(ui.painter(), r.shrink(5.));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            ui.label(RichText::new(title).size(14.).strong().color(INK));
            ui.add(egui::Label::new(RichText::new(detail).size(12.5).color(MUTED)).wrap());
        });
    });
}

fn weather_legend(ui: &mut Ui, map: Rect, key: egui::Id, custom_height: Option<f32>) {
    // The floating area inherits the last frame's size. Give the key the space
    // above the toolbar even when it replaces a much smaller radar card.
    let footer = if map.width() < 890. { 138. } else { 90. };
    let height = (map.bottom() - ui.cursor().top() - footer).max(135.);
    ui.set_max_height(custom_height.unwrap_or(height));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(ph::BOOK_OPEN)
                .size(20.)
                .color(glacier::accent()),
        );
        ui.label(
            RichText::new("Weather legend")
                .size(17.)
                .strong()
                .color(INK),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_action(ui, ph::X, "Close weather legend")
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                ui.data_mut(|d| d.remove::<bool>(key));
                ui.ctx().request_repaint();
            }
        });
    });
    egui::ScrollArea::vertical()
        .id_salt(key)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            section(ui, "SURFACE BOUNDARIES");
            for (kind, explanation) in [
                (FrontKind::Cold, "Cold air pushes under warmer air."),
                (FrontKind::Warm, "Warm air advances over cooler air."),
                (
                    FrontKind::Stationary,
                    "Warm and cold air meet along a boundary that barely moves.",
                ),
                (
                    FrontKind::Occluded,
                    "A cold front catches a warm front and lifts the warm air.",
                ),
                (
                    FrontKind::Trough,
                    "A stretch of lower pressure that can bring clouds or showers.",
                ),
            ] {
                symbol_row(ui, kind.label(), explanation, |p, r| {
                    front_sample(p, r, kind)
                });
            }
            section(ui, "SURFACE PRESSURE  ·  hPa");
            for (high, title, explanation) in [
                (
                    true,
                    "High pressure",
                    "Sinking air often brings clearer skies.",
                ),
                (
                    false,
                    "Low pressure",
                    "Rising air can form clouds and rain.",
                ),
            ] {
                symbol_row(ui, title, explanation, |p, r| {
                    pressure_symbol(p, r.center(), 11., high);
                });
            }
            section(ui, "UPPER WINDS  ·  250 hPa");
            symbol_row(
                ui,
                "Jet stream",
                "Arrows follow winds high above the ground. Brighter lines show faster winds, starting at 70 knots.",
                wind_sample,
            );
            let (_, r) = ui.allocate_space(vec2(ui.available_width(), 28.));
            for (i, speed) in [70., 110., 150.].into_iter().enumerate() {
                let start = r.left() + i as f32 * r.width() / 3.;
                let end = start + r.width() / 3.;
                let tint = jet_stream::color(speed);
                ui.painter()
                    .hline(start + 1. ..=end - 1., r.top() + 2., Stroke::new(3., tint));
                let label = if i == 2 {
                    "150+ kt".into()
                } else {
                    format!("{speed} kt")
                };
                ui.painter().text(
                    egui::pos2((start + end) * 0.5, r.bottom()),
                    Align2::CENTER_BOTTOM,
                    label,
                    FontId::proportional(12.),
                    tint,
                );
            }
            ui.add_space(3.);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_stops_keep_motion_separate_from_hr_forecasts() {
        assert_eq!(timeline_step(0), Step::History(60));
        assert_eq!(timeline_step(4), Step::Now);
        assert_eq!(timeline_step(6), Step::Projection(30));
        assert_eq!(timeline_step(7), Step::Lead(3));
        assert_eq!(timeline_step(LAST_INDEX), Step::Lead(18));
        for i in 1..=LAST_INDEX {
            assert!(timeline_fraction(i) > timeline_fraction(i - 1));
        }
        assert_eq!(timeline_fraction(LAST_INDEX), 1.);
    }

    #[test]
    fn timeline_stays_inside_the_compact_card() {
        for width in [198., 235., 304.] {
            for selected in [
                Step::History(60),
                Step::Now,
                Step::Projection(30),
                Step::Lead(18),
            ] {
                let _ = egui::Context::default().run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    assert_eq!(timeline_picker(ui, selected), None);
                    assert!(
                        ui.min_rect().width() <= width + 1.,
                        "{selected:?}: {:?}",
                        ui.min_rect()
                    );
                });
            }
        }
    }

    #[test]
    fn desktop_legend_expands_beyond_previous_card_and_phone_leaves_toolbar_clear() {
        for (width, height, card) in [(1392., 1150., 304.), (393., 690., 235.), (320., 568., 272.)]
        {
            let map = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height));
            let input = egui::RawInput {
                screen_rect: Some(map),
                ..Default::default()
            };
            let output = egui::Context::default().run_ui(input, |ui| {
                ui.set_width(card);
                ui.set_max_height(285.);
                weather_legend(ui, map, ui.id().with("key"), None);
                assert!(ui.min_rect().width() <= card + 1.);
                assert!(ui.min_rect().bottom() <= height - 90.);
            });
            if width > 1000. {
                let text: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => {
                            Some(t.galley.job.text.as_str())
                        }
                        _ => None,
                    })
                    .collect();
                for label in [
                    "Cold front",
                    "Warm front",
                    "Stationary front",
                    "Occluded front",
                    "Trough",
                    "High pressure",
                    "Low pressure",
                    "Jet stream",
                    "150+ kt",
                ] {
                    assert!(text.contains(&label), "missing {label}");
                }
            }
        }
    }
}
