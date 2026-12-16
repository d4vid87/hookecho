//! The forecast for a selected point. The selected place owns the clock, not the radar pane.
use crate::settings::TempUnit;
use crate::theme::glacier;
use crate::ui::a11y::Named;
use chrono::{DateTime, Duration, DurationRound, Utc};
use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, Vec2};
use egui_phosphor::regular as ph;
use wxdata::forecast::{Period, PointForecast};
use wxdata::obs::{Observation, StationObs};
use wxdata::tz::Tz;
mod plan;
pub use plan::Reminder;

pub enum State {
    Loading,
    Ready(Box<PointForecast>),
    Failed(String),
}

pub(crate) struct PlaceView<'a> {
    pub at: (f64, f64),
    pub label: Option<&'a str>,
    pub warning: (u8, String),
    pub minute: Result<Vec<Option<f32>>, &'static str>,
    pub unit: TempUnit,
    pub utc: bool,
    pub station: Option<&'a StationObs>,
    pub history: &'a crate::ui::sensor_window::PointHistory,
    pub reminder: Option<&'a mut Option<Reminder>>,
}

const MUTED: Color32 = Color32::from_rgb(176, 195, 215);
const BLUE: Color32 = glacier::ACCENT;
const GOLD: Color32 = Color32::from_rgb(255, 208, 107);
const MINT: Color32 = Color32::from_rgb(129, 224, 199);
const CORAL: Color32 = Color32::from_rgb(255, 158, 128);
fn hint(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(12.).color(MUTED));
}

pub(crate) struct Response {
    pub open: bool,
    pub history_open: bool,
}

pub(crate) fn show(
    ctx: &egui::Context,
    state: &State,
    mut place: PlaceView<'_>,
    popovers: &mut crate::ui::popover::Popovers,
) -> Response {
    let screen = ctx.content_rect();
    let narrow = screen.width() < 560.;
    let width = (screen.width() - 46.).clamp(235., 450.);
    let window = egui::Window::new("Forecast")
        .title_bar(false)
        .resizable(false)
        .collapsible(false);
    let window = if narrow && !cfg!(target_os = "android") {
        window.anchor(Align2::CENTER_CENTER, Vec2::ZERO)
    } else {
        popovers.card(ctx, "forecast", window)
    };
    let mut history_open = false;
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let (lon, lat) = place.at;
    let f = match state {
        State::Ready(f) => Some(f.as_ref()),
        _ => None,
    };
    let tz = f.and_then(|f| f.timezone).filter(|_| !place.utc);
    let now = Utc::now();
    window
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(16, 27, 40))
                .stroke(Stroke::new(1., glacier::EDGE))
                .corner_radius(16)
                .inner_margin(14),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            glacier::apply(ui);
            ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(width - 50., 42.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.label(
                            RichText::new(format!(
                                "{}   POINT FORECAST     {lat:.3}, {lon:.3}",
                                ph::MAP_PIN
                            ))
                            .size(11.)
                            .color(BLUE),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    place
                                        .label
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("Local forecast"),
                                )
                                .size(21.)
                                .strong()
                                .color(Color32::WHITE),
                            )
                            .truncate(),
                        );
                    },
                );
                close |= ui
                    .add_sized([42., 42.], egui::Button::new(ph::X))
                    .named("Close forecast")
                    .clicked();
            });
            let id = ui
                .id()
                .with(("forecast_tabs", wxdata::forecast::point_key(lat, lon)));
            let mut tab = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.spacing_mut().button_padding.x = 3.;
                let w = (width - 9.) / 4.;
                for (i, label) in ["Today", "Hourly", "Week", "Plan"].iter().enumerate() {
                    if ui
                        .add_sized([w, 39.], glacier::tab(tab == i, *label))
                        .named_toggle(&format!("Forecast {label}"), tab == i)
                        .clicked()
                    {
                        tab = i;
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(id, tab));
            let height = (screen.height() - if narrow { 148. } else { 298. }).clamp(100., 665.);
            egui::ScrollArea::vertical()
                .id_salt((id, tab))
                .auto_shrink([false, true])
                .max_height(height)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.;
                    ui.add_space(3.);
                    if place.warning.0 > 0 {
                        ui.label(
                            RichText::new(format!("{}   {}", ph::WARNING, place.warning.1))
                                .strong()
                                .color(CORAL),
                        );
                    } else {
                        hint(ui, &place.warning.1);
                    }
                    match state {
                        State::Loading => {
                            ui.spinner();
                            ui.label("Loading forecast…");
                        }
                        State::Failed(error) => {
                            ui.colored_label(CORAL, "Forecast unavailable");
                            hint(ui, error);
                        }
                        State::Ready(f) => {
                            let source = f.issued.map_or_else(
                                || format!("retrieved {}", stamp(f.retrieved, tz)),
                                |t| format!("issued {}", stamp(t, tz)),
                            );
                            hint(ui, format!("{} · {source}", f.office));
                            match tab {
                                1 => hourly(ui, f, tz, now, place.unit),
                                2 => week(ui, f, tz, place.unit),
                                3 => plan::planner(ui, f, tz, now, place.unit),
                                _ => history_open = today(ui, f, tz, now, &place),
                            }
                        }
                    }
                    if tab == 3 || f.is_none() {
                        ui.separator();
                        if let Some(rule) = place.reminder.as_deref_mut() {
                            plan::reminder_ui(ui, rule, f);
                        } else {
                            hint(ui, "Save this place to enable personal forecast reminders.");
                        }
                    }
                });
        });
    Response {
        open: !close,
        history_open,
    }
}

fn hour_end(p: &Period) -> DateTime<Utc> {
    p.end.unwrap_or(p.start + Duration::hours(1))
}
fn stamp(t: DateTime<Utc>, tz: Option<Tz>) -> String {
    tz.map_or_else(
        || t.format("%a %H:%M UTC").to_string(),
        |z| t.with_timezone(&z).format("%a %-I:%M %p %Z").to_string(),
    )
}
fn interval(t: DateTime<Utc>, end: DateTime<Utc>, tz: Option<Tz>) -> String {
    let a = stamp(t, tz);
    let b = stamp(end, tz);
    if a.split_whitespace().next() != b.split_whitespace().next()
        || a.split_whitespace().last() != b.split_whitespace().last()
    {
        format!("{a} – {b}")
    } else {
        format!(
            "{} – {}",
            a.rsplit_once(' ').unwrap().0,
            b.split_once(' ').unwrap().1
        )
    }
}
fn temp(v: f32, unit: TempUnit) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    format!("{:.0}{}", unit.from_c((v - 32.) / 1.8), unit.label())
}
fn chance(v: Option<u8>) -> String {
    v.map_or("—".into(), |v| format!("{v}%"))
}
fn hourly_at(f: &PointForecast, now: DateTime<Utc>) -> Option<&Period> {
    f.hourly
        .iter()
        .find(|p| hour_end(p) > now && p.start < now + Duration::hours(24))
}
pub(crate) fn next_change(f: &PointForecast, now: DateTime<Utc>, tz: Option<Tz>) -> Option<String> {
    let first = hourly_at(f, now)?;
    let change = f.hourly.iter().find(|p| {
        p.start > first.start
            && p.start < now + Duration::hours(24)
            && ((!p.short.is_empty() && p.short != first.short)
                || first
                    .precip_pct
                    .zip(p.precip_pct)
                    .is_some_and(|(a, b)| a.abs_diff(b) >= 20))
    })?;
    let mut text = change.short.clone();
    if let Some(pc) = change.precip_pct {
        if !text.is_empty() {
            text.push_str(" · ");
        }
        text.push_str(&format!("{pc}% precipitation"));
    }
    Some(format!("{}   {text}", stamp(change.start, tz)))
}
fn fresh_station(station: Option<&StationObs>, now: DateTime<Utc>) -> Option<&Observation> {
    station?.obs.first().filter(|o| {
        o.time
            .is_some_and(|t| (0..=5400).contains(&(now - t).num_seconds()))
            && o.temp_c.is_some_and(f32::is_finite)
    })
}
fn pressure_change(obs: &[Observation]) -> Option<String> {
    let latest = obs.first()?;
    let time = latest.time?;
    let prior = obs
        .iter()
        .filter(|o| {
            o.time
                .is_some_and(|t| (150..=210).contains(&(time - t).num_minutes()))
        })
        .min_by_key(|o| ((time - o.time.unwrap()).num_minutes() - 180).abs())?;
    let (a, b) = latest
        .slp_pa
        .zip(prior.slp_pa)
        .or_else(|| latest.pressure_pa.zip(prior.pressure_pa))?;
    Some(format!("Pressure {:+.2} inHg in ~3h", (a - b) / 3386.389))
}
fn today(
    ui: &mut egui::Ui,
    f: &PointForecast,
    tz: Option<Tz>,
    now: DateTime<Utc>,
    view: &PlaceView<'_>,
) -> bool {
    let unit = view.unit;
    let p = hourly_at(f, now);
    let observed = fresh_station(view.station, now);
    let heading = match (observed, p) {
        (Some(o), _) => format!(
            "Observed   ·   {} min ago",
            (now - o.time.unwrap()).num_minutes()
        ),
        (_, Some(h)) => format!("Forecast   ·   {}", stamp(h.start, tz)),
        _ => "No recent station temperature".into(),
    };
    egui::Frame::new()
        .inner_margin(12)
        .corner_radius(10)
        .fill(glacier::TINT)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(heading).strong().size(13.).color(BLUE));
            if let Some(t) = observed
                .and_then(|o| o.temp_c)
                .map(crate::ui::station_card::c_to_f)
                .or_else(|| p.map(|p| p.temp_f))
            {
                ui.label(RichText::new(temp(t, unit)).size(42.).strong().color(GOLD));
            }
            if let (Some(station), Some(o)) = (view.station, observed) {
                let distance = station
                    .location
                    .map_or("distance unknown".into(), |(lon, lat)| {
                        crate::geo::fmt_distance(
                            crate::geo::great_circle([view.at.0, view.at.1], [lon, lat]).0,
                            false,
                            1,
                        )
                    });
                hint(
                    ui,
                    format!(
                        "{} · {distance} · {}",
                        station.station_id,
                        stamp(o.time.unwrap(), tz)
                    ),
                );
                let mut details = o.clone();
                details.temp_c = None;
                let line = conditions_line(&details, "");
                if !line.is_empty() {
                    hint(ui, line);
                }
                if let Some(change) = pressure_change(&station.obs) {
                    hint(ui, change);
                }
            }
            if let Some(h) = p {
                if observed.is_some() {
                    ui.label(
                        RichText::new(format!("Forecast   ·   {}", stamp(h.start, tz)))
                            .color(BLUE)
                            .size(13.),
                    );
                }
                if !h.short.is_empty() {
                    ui.strong(&h.short);
                }
                let mut details = vec![];
                if let Some(v) = h.apparent_f {
                    details.push(format!("Feels like {}", temp(v, unit)));
                }
                if !h.wind.is_empty() {
                    details.push(format!("Wind {}", h.wind));
                }
                if let Some(v) = h.gust_mph {
                    details.push(format!("Gusts {v:.0} mph"));
                }
                if !details.is_empty() {
                    ui.label(details.join("   ·   "));
                }
                if let Some(change) = next_change(f, now, tz) {
                    ui.separator();
                    ui.label(RichText::new(change).color(BLUE));
                }
            }
        });
    for h in f
        .daily
        .iter()
        .take(if f.office == "Open-Meteo" { 1 } else { 2 })
    {
        let low = h
            .low_f
            .map_or(String::new(), |v| format!("   Low {}", temp(v, unit)));
        ui.horizontal_wrapped(|ui| {
            ui.strong(&h.name);
            ui.colored_label(
                if h.is_day { GOLD } else { BLUE },
                format!(
                    "{} {}{low}",
                    if h.is_day { "High" } else { "Low" },
                    temp(h.temp_f, unit)
                ),
            );
            hint(ui, &h.short);
        });
    }
    hint(ui, almanac_line(view.at, tz, now));
    ui.separator();
    ui.strong("Next hour   ·   Radar estimate");
    match &view.minute {
        Ok(minute) => {
            minute_strip(ui, minute);
            hint(
                ui,
                "Based on one scan and average storm motion. Storms may change.",
            );
        }
        Err(msg) => hint(ui, *msg),
    }
    ui.separator();
    peak_chance(ui, f, tz, now);
    let risk = match f.spc_risk.as_deref() {
        Some("HIGH") => "High",
        Some("MDT") => "Moderate",
        Some("ENH") => "Enhanced",
        Some("SLGT") => "Slight",
        Some("MRGL") => "Marginal",
        Some("TSTM") => "General thunderstorms",
        Some("NONE") => "Outside outlook areas",
        _ if f.models.is_empty() => "Loading…",
        _ => "Unavailable",
    };
    ui.label(format!("SPC Day 1 storm outlook   ·   {risk}"));
    ui.separator();
    ui.strong("24-hour precipitation   ·   Model spread");
    let totals: Vec<_> = f.models.iter().filter_map(|m| m.inches).collect();
    if let Some(start) = f.model_start {
        hint(ui, interval(start, start + Duration::hours(24), tz));
    }
    let summary = match totals.len() {
        0 if f.models.is_empty() => "Loading guidance…".into(),
        0 => "No complete model totals".into(),
        1 => format!("{:.2} in   ·   1 model only", totals[0]),
        n => format!(
            "{:.2}–{:.2} in   ·   {n} models",
            totals.iter().copied().reduce(f32::min).unwrap(),
            totals.iter().copied().reduce(f32::max).unwrap()
        ),
    };
    ui.label(RichText::new(summary).color(MINT).size(19.).strong());
    if !f.models.is_empty() {
        hint(
            ui,
            f.models
                .iter()
                .map(|m| {
                    format!(
                        "{} {}",
                        m.name,
                        m.inches.map_or("—".into(), |v| format!("{v:.2} in"))
                    )
                })
                .collect::<Vec<_>>()
                .join("   ·   "),
        );
        hint(
            ui,
            "Open-Meteo model totals. The spread does not give the odds of any amount.",
        );
    }
    crate::ui::blend::button(ui, view.at.0, view.at.1);
    egui::CollapsingHeader::new("Station and model history · °F")
        .show(ui, |ui| {
            crate::ui::sensor_window::temperature_comparison(
                ui,
                view.station.map(|s| s.obs.as_slice()).unwrap_or_default(),
                view.history,
            );
            if !view.history.has_samples() {
                hint(ui, "Waiting for model samples.");
            }
        })
        .body_returned
        .is_some()
}

fn hour_slots(f: &PointForecast, now: DateTime<Utc>) -> Vec<Period> {
    let start = now.duration_trunc(Duration::hours(1)).unwrap_or(now);
    (0..24)
        .map(|i| {
            let t = start + Duration::hours(i);
            f.hourly
                .iter()
                .find(|p| p.start >= t && p.start < t + Duration::hours(1) && hour_end(p) > now)
                .cloned()
                .unwrap_or_else(|| Period {
                    start: t,
                    temp_f: f32::NAN,
                    ..Default::default()
                })
        })
        .collect()
}
fn peak_chance(ui: &mut egui::Ui, f: &PointForecast, tz: Option<Tz>, now: DateTime<Utc>) {
    let hours = hour_slots(f, now);
    let mut values = hours.iter().filter(|p| p.precip_pct.is_some());
    let Some(first) = values.next() else {
        hint(ui, "Hourly precipitation chances unavailable");
        return;
    };
    let count = 1 + values.clone().count();
    let last = values.clone().next_back().unwrap_or(first);
    let peak = values.fold(
        first,
        |a, b| if b.precip_pct > a.precip_pct { b } else { a },
    );
    ui.label(
        RichText::new(format!(
            "{}   Peak hourly precipitation chance",
            chance(peak.precip_pct)
        ))
        .strong()
        .color(BLUE),
    );
    ui.label(interval(peak.start, hour_end(peak), tz));
    hint(
        ui,
        format!(
            "{count}/24 hours available   ·   {}",
            interval(first.start, hour_end(last), tz)
        ),
    );
}
fn hourly(
    ui: &mut egui::Ui,
    f: &PointForecast,
    tz: Option<Tz>,
    now: DateTime<Utc>,
    unit: TempUnit,
) {
    let hours = hour_slots(f, now);
    peak_chance(ui, f, tz, now);
    hint(
        ui,
        format!(
            "Temperature ({}) in gold   ·   Precipitation chance in blue",
            unit.label()
        ),
    );
    hourly_strip(ui, &hours, tz, unit);
    wind_strip(ui, &hours);
    if !f.amounts.is_empty() {
        egui::CollapsingHeader::new("NWS precipitation totals by interval").show(ui, |ui| {
            for (start, end, amt) in f.amounts.iter().filter(|(_, end, _)| *end > now).take(12) {
                ui.label(format!("{}   ·   {amt:.2} in", interval(*start, *end, tz)));
            }
        });
    }
    hint(
        ui,
        "Wind and gusts in mph. Amounts are liquid equivalent. A dash means unavailable.",
    );
    for h in &hours {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(stamp(h.start, tz));
            ui.colored_label(GOLD, temp(h.temp_f, unit));
            ui.colored_label(BLUE, format!("{} precip", chance(h.precip_pct)));
        });
        if h.short.is_empty()
            && !h.temp_f.is_finite()
            && h.precip_pct.is_none()
            && h.wind_mph.is_none()
            && h.gust_mph.is_none()
            && h.precip_in.is_none()
        {
            hint(ui, "Hour unavailable");
            continue;
        }
        if !h.short.is_empty() {
            ui.label(&h.short);
        }
        hint(
            ui,
            format!(
                "Wind {}   ·   Gust {}   ·   Amount {}",
                if h.wind.is_empty() { "—" } else { &h.wind },
                h.gust_mph.map_or("—".into(), |v| format!("{v:.0}")),
                h.precip_in.map_or("—".into(), |v| format!("{v:.2} in"))
            ),
        );
    }
}
fn week(ui: &mut egui::Ui, f: &PointForecast, tz: Option<Tz>, unit: TempUnit) {
    if f.daily.is_empty() {
        hint(ui, "Daily periods unavailable.");
        return;
    }
    hint(
        ui,
        if f.office == "Open-Meteo" {
            "Each day shows the highest hourly precipitation chance."
        } else {
            "Precipitation chances apply to each named forecast period."
        },
    );
    for h in &f.daily {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(&h.name);
            ui.colored_label(if h.is_day { GOLD } else { BLUE }, temp(h.temp_f, unit));
            if let Some(low) = h.low_f {
                ui.colored_label(BLUE, temp(low, unit));
            }
            hint(ui, format!("{} precip", chance(h.precip_pct)));
        });
        let title = if h.short.is_empty() {
            "Details"
        } else {
            &h.short
        };
        egui::CollapsingHeader::new(title)
            .id_salt(h.start.timestamp())
            .show(ui, |ui| {
                if let Some(end) = h.end {
                    hint(ui, interval(h.start, end, tz));
                } else {
                    hint(ui, stamp(h.start, tz));
                }
                if !h.detail.is_empty() {
                    ui.label(&h.detail);
                }
                if !h.wind.is_empty() {
                    hint(ui, format!("Wind {}", h.wind));
                }
            });
    }
}
/// Minute-by-minute rain over the point for the next hour, advected from the current radar scan.
/// This is a nowcast off one volume, not a forecast product — hence the "~" in the caption.
fn minute_strip(ui: &mut egui::Ui, minute: &[Option<f32>]) {
    use crate::rain_arrival::intensity;
    if minute.len() < 2 {
        return;
    }

    let w = ui.available_width().max(220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(90));
    let bw = rect.width() / minute.len() as f32;
    for (i, v) in minute.iter().enumerate() {
        let (color, frac) = match v.map(intensity) {
            None => (MUTED, 0.12),
            Some(0) => continue,
            Some(3) => (Color32::from_rgb(230, 90, 90), 1.0),
            Some(2) => (Color32::from_rgb(80, 170, 230), 0.75),
            Some(_) => (Color32::from_rgb(90, 130, 190), 0.45),
        };
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + i as f32 * bw, rect.bottom() - 22.0 * frac),
            egui::pos2(rect.left() + (i + 1) as f32 * bw, rect.bottom() - 2.0),
        );
        p.rect_filled(bar, 0.0, color);
    }
    ui.small(minute_summary(minute));
}

fn minute_summary(minute: &[Option<f32>]) -> String {
    use crate::rain_arrival::intensity;
    let wet = |sample: &Option<f32>| sample.is_some_and(|dbz| intensity(dbz) > 0);
    if minute.iter().all(Option::is_none) {
        return "Outside radar coverage".into();
    }
    let partial = minute.iter().any(Option::is_none);
    let mut windows = Vec::new();
    let mut i = 0;
    while i < minute.len() {
        if !wet(&minute[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i + 1 < minute.len() && wet(&minute[i + 1]) {
            i += 1;
        }
        let from = if start == 0 {
            "now".into()
        } else {
            format!("+{start} min")
        };
        windows.push(if i == 60 && start == i {
            "at the one-hour horizon".into()
        } else if i == 60 {
            format!("{from} through the next hour")
        } else if start == i {
            from
        } else {
            format!("{from} to +{i} min")
        });
        i += 1;
    }
    let mut summary = if windows.is_empty() {
        "No precipitation signal in sampled minutes".into()
    } else {
        format!("Possible precipitation · {}", windows.join(", "))
    };
    if partial {
        summary.push_str(" · Partial radar coverage");
    }
    summary
}

#[cfg(test)]
mod minute_tests {
    use super::*;
    #[test]
    fn separates_showers_and_keeps_unknowns_and_the_horizon_explicit() {
        assert_eq!(minute_summary(&[None; 61]), "Outside radar coverage");
        assert!(minute_summary(&[Some(f32::NEG_INFINITY); 61]).contains("No precipitation signal"));
        let mut values = [Some(40.); 61];
        values[2] = Some(f32::NEG_INFINITY);
        values[5] = None;
        let summary = minute_summary(&values);
        assert!(summary.contains("now to +1 min, +3 min to +4 min, +6 min through the next hour"));
        assert!(summary.contains("Partial radar coverage"));
        values.fill(Some(f32::NEG_INFINITY));
        values[60] = Some(40.);
        let end = minute_summary(&values);
        assert!(end.contains("one-hour horizon"));
        assert!(!end.contains("through"));
    }

    #[test]
    fn missing_precip_chance_never_implies_a_dry_change() {
        let start = Utc::now();
        let mut f = PointForecast {
            hourly: (0..3)
                .map(|i| Period {
                    start: start + Duration::hours(i),
                    precip_pct: [Some(80), None, Some(65)][i as usize],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        assert!(next_change(&f, start, None).is_none());
        f.hourly[2].precip_pct = Some(45);
        assert!(next_change(&f, start, None).unwrap().contains("45%"));
    }
    #[test]
    fn missing_forecast_hours_are_gaps_and_repeated_local_hours_have_offsets() {
        let t = "2026-11-01T06:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let tz = Some(Tz::America__Chicago);
        assert_ne!(stamp(t, tz), stamp(t + Duration::hours(1), tz));
        let mut f = PointForecast::default();
        for i in [0, 2, 24] {
            f.hourly.push(Period {
                start: t + Duration::hours(i),
                temp_f: 62.,
                precip_pct: Some(20),
                ..Default::default()
            });
        }
        let slots = hour_slots(&f, t);
        assert_eq!(slots.len(), 24);
        assert_eq!(slots[1].precip_pct, None);
        assert_eq!(slots[2].precip_pct, Some(20));
        assert_eq!(slots.iter().filter(|p| p.precip_pct.is_some()).count(), 2);
    }
}

/// Temperature curve over precipitation-probability bars, 24 hours wide.
/// Live point guidance in the briefing. Use the same hourly slots, units and
/// gaps as Local forecast, independently of the selected SPC outlook day.
pub(crate) fn brief_summary(
    ui: &mut egui::Ui,
    f: &PointForecast,
    now: DateTime<Utc>,
    utc: bool,
    unit: TempUnit,
) {
    use super::forecast_style as fs;
    let tz = f.timezone.filter(|_| !utc);
    let hours = hour_slots(f, now);
    let Some(first) = hourly_at(f, now) else {
        fs::caption(ui, "Hourly forecast unavailable for the next 24 hours.");
        return;
    };
    fs::section(ui, ph::CLOCK, "Next 24 hours");
    fs::card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(temp(first.temp_f, unit))
                    .size(23.)
                    .strong()
                    .color(fs::GOLD),
            );
            ui.strong(&first.short);
            fs::caption(ui, &first.wind);
        });
        fs::caption(
            ui,
            format!("{}  ·  Forecast for {}", f.office, stamp(first.start, tz)),
        );
        if hours
            .iter()
            .any(|p| p.temp_f.is_finite() || p.precip_pct.is_some())
        {
            hourly_strip(ui, &hours, tz, unit);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(fs::GOLD, format!("{}  Temperature", ph::THERMOMETER));
                ui.colored_label(fs::ACCENT, format!("{}  Precipitation chance", ph::DROP));
            });
        }
        if let Some(next) = next_change(f, now, tz) {
            fs::caption(ui, format!("Next change  ·  {next}"));
        }
    });
}

fn hourly_strip(ui: &mut egui::Ui, hours: &[Period], tz: Option<Tz>, unit: TempUnit) {
    let hours: Vec<_> = hours.iter().take(24).collect();
    if hours.len() < 2 {
        return;
    }
    let w = ui.available_width().max(220.0);
    let h = 96.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(90));

    let plot = rect.shrink2(Vec2::new(6.0, 4.0));
    let axis_h = 12.0;
    let body = egui::Rect::from_min_max(
        plot.left_top(),
        egui::pos2(plot.right(), plot.bottom() - axis_h),
    );

    let temps: Vec<f32> = hours.iter().map(|x| x.temp_f).collect();
    let (lo, hi) = temps
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &t| (a.min(t), b.max(t)));
    // Always give the curve some vertical room, even on a flat day.
    let (lo, hi) = if (hi - lo).abs() < 5.0 {
        (lo - 3.0, hi + 3.0)
    } else {
        (lo, hi)
    };
    let x_of = |i: usize| body.left() + (i as f32 + 0.5) / hours.len() as f32 * body.width();
    let y_of = |t: f32| body.bottom() - ((t - lo) / (hi - lo).max(1.0)) * body.height() * 0.78;

    // Precip bars first — they're the backdrop the temperature reads against.
    let bw = (body.width() / hours.len() as f32) * 0.7;
    for (i, x) in hours.iter().enumerate() {
        let Some(pc) = x.precip_pct.filter(|v| *v > 0) else {
            continue;
        };
        let frac = pc as f32 / 100.0;
        let bar = egui::Rect::from_min_max(
            egui::pos2(x_of(i) - bw / 2.0, body.bottom() - frac * body.height()),
            egui::pos2(x_of(i) + bw / 2.0, body.bottom()),
        );
        p.rect_filled(bar, 1.0, Color32::from_rgba_unmultiplied(70, 140, 230, 120));
    }

    for (i, pair) in temps.windows(2).enumerate() {
        if pair[0].is_finite() && pair[1].is_finite() {
            p.line_segment(
                [
                    egui::pos2(x_of(i), y_of(pair[0])),
                    egui::pos2(x_of(i + 1), y_of(pair[1])),
                ],
                Stroke::new(1.6, Color32::from_rgb(245, 190, 90)),
            );
        }
    }

    // Label the ends and the extremes only — 24 numbers is noise.
    let font = FontId::proportional(11.0);
    let hottest = temps
        .iter()
        .enumerate()
        .filter(|(_, temp)| temp.is_finite())
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i);
    let last = hours.len() - 1;
    let peak = hottest.filter(|&i| (x_of(i) - x_of(0)).min(x_of(last) - x_of(i)) > 46.);
    for i in [Some(0), peak, Some(last)]
        .into_iter()
        .flatten()
        .filter(|&i| temps[i].is_finite())
    {
        p.text(
            egui::pos2(x_of(i), y_of(temps[i]) - 4.0),
            if i == 0 {
                Align2::LEFT_BOTTOM
            } else if i == last {
                Align2::RIGHT_BOTTOM
            } else {
                Align2::CENTER_BOTTOM
            },
            temp(temps[i], unit),
            font.clone(),
            Color32::from_gray(235),
        );
    }
    // Time axis every 6 hours.
    for (i, x) in hours.iter().enumerate() {
        if i % 6 != 0 {
            continue;
        }
        p.text(
            egui::pos2(x_of(i), plot.bottom() - axis_h + 1.0),
            if i == 0 {
                Align2::LEFT_TOP
            } else {
                Align2::CENTER_TOP
            },
            short_hour(x.start, tz),
            font.clone(),
            Color32::from_gray(170),
        );
    }
}

/// Wind speed over the same 24 hours the temperature curve covers, with an arrow every third
/// hour showing where the wind is coming from.
///
/// The window showed wind only as prose on the current-conditions line, which answers "what is
/// it doing now" but not "when does it get windy" — the question that decides whether you tie
/// something down. The separate gust forecast appears in the hourly rows.
fn wind_strip(ui: &mut egui::Ui, hours: &[wxdata::forecast::Period]) {
    let hours: Vec<_> = hours.iter().take(24).collect();
    // Nothing to say if the feed gave no numbers — the NWS publishes wind as prose, and a
    // string it cannot parse must not become a flat line at zero.
    if hours.len() < 2 || hours.iter().all(|h| h.wind_mph.is_none()) {
        return;
    }
    let w = ui.available_width().max(220.0);
    let h = 46.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(90));
    let body = rect.shrink2(Vec2::new(6.0, 5.0));

    let peak = hours
        .iter()
        .filter_map(|x| x.wind_mph)
        .fold(0.0f32, f32::max);
    let scale = peak.max(10.0); // a calm day still gets a sensible scale rather than a magnified wobble
    let x_of = |i: usize| body.left() + (i as f32 + 0.5) / hours.len() as f32 * body.width();
    let y_of = |v: f32| body.bottom() - (v / scale) * body.height() * 0.62;

    for (i, pair) in hours.windows(2).enumerate() {
        if let (Some(left), Some(right)) = (pair[0].wind_mph, pair[1].wind_mph) {
            p.line_segment(
                [
                    egui::pos2(x_of(i), y_of(left)),
                    egui::pos2(x_of(i + 1), y_of(right)),
                ],
                Stroke::new(1.6, Color32::from_rgb(120, 210, 190)),
            );
        }
    }

    // Direction arrows: every third hour, pointing the way the wind is going (the compass
    // reading is where it comes *from*, so the arrow is the reverse).
    for (i, x) in hours.iter().enumerate() {
        if i % 3 != 0 {
            continue;
        }
        let (Some(v), Some(from_deg)) = (x.wind_mph, x.wind_deg) else {
            continue;
        };
        let to = (from_deg + 180.0).to_radians();
        // Screen y grows downward, so north is -y.
        let dir = Vec2::new(to.sin(), -to.cos());
        let c = egui::pos2(x_of(i), y_of(v) - 9.0);
        let tip = c + dir * 4.5;
        let tail = c - dir * 4.5;
        let wing = Vec2::new(-dir.y, dir.x) * 2.4;
        let grey = Color32::from_gray(180);
        p.line_segment([tail, tip], Stroke::new(1.0, grey));
        p.line_segment([tip, tip - dir * 3.0 + wing], Stroke::new(1.0, grey));
        p.line_segment([tip, tip - dir * 3.0 - wing], Stroke::new(1.0, grey));
    }

    p.text(
        rect.left_top() + Vec2::new(6.0, 2.0),
        Align2::LEFT_TOP,
        format!("wind · peak {peak:.0} mph"),
        FontId::proportional(9.0),
        Color32::from_gray(170),
    );
    resp.on_hover_text("Sustained wind over the next 24 hours; arrows show which way it blows");
}

/// One-line current conditions, skipping whatever the station didn't report:
/// `74°F · dew 62°F · 62% rh · SW 12 kt G18 · 29.92 inHg · KOKC`.
fn conditions_line(o: &wxdata::obs::Observation, station: &str) -> String {
    use crate::ui::station_card::c_to_f;
    let mut parts: Vec<String> = Vec::new();
    if let Some(t) = o.temp_c {
        parts.push(format!("{:.0}°F", c_to_f(t)));
    }
    if let Some(d) = o.dewpoint_c {
        parts.push(format!("dew {:.0}°F", c_to_f(d)));
    }
    if let Some(rh) = o.rh {
        parts.push(format!("{rh:.0}% rh"));
    }
    if let Some(kmh) = o.wind_kmh {
        let kt = kmh / 1.852;
        let dir = o
            .wind_dir_deg
            .map(|d| format!("{} ", crate::ui::sensor_window::compass(d)))
            .unwrap_or_default();
        let gust = match o.gust_kmh {
            Some(g) => format!(" G{:.0}", g / 1.852),
            None => String::new(),
        };
        parts.push(if kt < 1.0 {
            "calm".to_string()
        } else {
            format!("{dir}{kt:.0} kt{gust}")
        });
    }
    // Sea-level pressure is what people read off a barometer; fall back to the station value.
    if let Some(pa) = o.slp_pa.or(o.pressure_pa) {
        parts.push(format!("{:.2} inHg", pa / 3386.389));
    }
    if !station.is_empty() {
        parts.push(station.to_string());
    }
    parts.join(" · ")
}

/// `Sunrise 6:14 AM · Sunset 8:42 PM · Waxing gibbous`, or just the moon during polar day/night.
// ponytail: words, not ↑/↓ arrows — those render as tofu boxes in the Android font stack.
fn almanac_line(at: (f64, f64), tz: Option<wxdata::tz::Tz>, now: DateTime<Utc>) -> String {
    let date = match tz {
        Some(tz) => now.with_timezone(&tz).date_naive(),
        None => now.date_naive(),
    };
    let (moon, _) = crate::astro::moon_label(crate::astro::moon_phase(now));
    match crate::astro::sun_times(at.1, at.0, date) {
        Some((rise, set)) => {
            format!(
                "Sunrise {} · Sunset {} · {moon}",
                clock(rise, tz),
                clock(set, tz)
            )
        }
        None => moon.to_string(),
    }
}

fn clock(t: DateTime<Utc>, tz: Option<wxdata::tz::Tz>) -> String {
    match tz {
        Some(tz) => t.with_timezone(&tz).format("%-I:%M %p").to_string(),
        None => t.format("%H:%MZ").to_string(),
    }
}

fn short_hour(t: DateTime<Utc>, tz: Option<wxdata::tz::Tz>) -> String {
    match tz {
        Some(tz) => t.with_timezone(&tz).format("%-I%p").to_string(),
        None => t.format("%HZ").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Observation {
        Observation {
            time: None,
            temp_c: None,
            dewpoint_c: None,
            rh: None,
            wind_kmh: None,
            gust_kmh: None,
            wind_dir_deg: None,
            pressure_pa: None,
            slp_pa: None,
        }
    }

    #[test]
    fn stale_and_missing_temperatures_do_not_qualify_as_observed() {
        let t = Utc::now();
        let mut station = StationObs {
            station_id: "KXYZ".into(),
            location: None,
            name: "Test".into(),
            obs: vec![Observation {
                time: Some(t),
                ..blank()
            }],
        };
        assert!(fresh_station(Some(&station), t).is_none());
        station.obs[0].temp_c = Some(20.);
        assert!(fresh_station(Some(&station), t).is_some());
        assert!(fresh_station(Some(&station), t + Duration::hours(3)).is_none());
    }

    #[test]
    fn full_observation_reads_like_a_metar() {
        let o = Observation {
            temp_c: Some(23.3),
            dewpoint_c: Some(16.7),
            rh: Some(66.0),
            wind_kmh: Some(22.2),
            gust_kmh: Some(33.3),
            wind_dir_deg: Some(225.0),
            slp_pa: Some(101_320.0),
            ..blank()
        };
        assert_eq!(
            conditions_line(&o, "KOKC"),
            "74°F · dew 62°F · 66% rh · SW 12 kt G18 · 29.92 inHg · KOKC"
        );
    }

    #[test]
    fn missing_fields_are_dropped_not_blanked() {
        let o = Observation {
            temp_c: Some(10.0),
            ..blank()
        };
        assert_eq!(conditions_line(&o, "KXYZ"), "50°F · KXYZ");
        assert_eq!(conditions_line(&blank(), ""), "");
    }

    #[test]
    fn wind_without_gust_or_direction() {
        let o = Observation {
            wind_kmh: Some(18.5),
            ..blank()
        };
        assert_eq!(conditions_line(&o, ""), "10 kt");
        let calm = Observation {
            wind_kmh: Some(0.0),
            wind_dir_deg: Some(0.0),
            ..blank()
        };
        assert_eq!(conditions_line(&calm, ""), "calm");
    }

    #[test]
    fn station_pressure_backfills_sea_level() {
        let o = Observation {
            pressure_pa: Some(96_000.0),
            ..blank()
        };
        assert_eq!(conditions_line(&o, ""), "28.35 inHg");
    }

    #[test]
    fn almanac_line_has_both_events_in_the_tropics() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-06-21T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let s = almanac_line((-97.5, 35.5), None, now);
        assert!(s.contains("Sunrise") && s.contains("Sunset"), "got {s}");
        // Polar latitudes lose the sun but keep the moon.
        let polar = almanac_line((15.0, 89.0), None, now);
        assert!(!polar.contains("Sunrise"), "got {polar}");
    }
}
