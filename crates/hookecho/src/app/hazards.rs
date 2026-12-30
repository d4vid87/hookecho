//! Point guidance from independent outlooks. A failed product never clears another.
use super::{
    forecast_briefing::{spawn, Job},
    hydrograph::Hydrograph,
    HookEchoApp,
};
use crate::ui::{a11y::Named as _, forecast_style as fs};
use chrono::{DateTime, Duration, Utc};
use egui::{vec2, RichText, Ui};
use egui_phosphor::regular as ph;
use wxdata::{ero, fire_weather, forecast, overlay::GeoFeature, tropical, winter_prob, wssi};

type Point = [f64; 2];

/// Keep the refresh action beside the control for the data it updates.
pub(super) fn refresh_row(ui: &mut Ui, label: &str, controls: impl FnOnce(&mut Ui)) -> bool {
    ui.horizontal(|ui| {
        let size = 38.;
        let width = (ui.available_width() - size - ui.spacing().item_spacing.x).max(1.);
        ui.allocate_ui_with_layout(
            vec2(width, size),
            egui::Layout::top_down(egui::Align::Min),
            controls,
        );
        ui.add_sized(
            [size, size],
            egui::Button::new(
                RichText::new(ph::ARROW_CLOCKWISE)
                    .size(18.)
                    .color(fs::ACCENT),
            ),
        )
        .named(label)
        .clicked()
    })
    .inner
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Flood,
    Winter,
    Fire,
    Tropical,
}

#[derive(Default)]
struct Load<T> {
    active: Option<Job<T>>,
    result: Option<Result<T, String>>,
}
impl<T> Load<T> {
    fn start(&mut self, job: Job<T>) {
        self.active = Some(job);
        self.result = None;
    }
    fn show(&mut self, ui: &mut Ui) -> Option<&T> {
        if let Some(result) = self.active.as_ref().and_then(Job::take) {
            self.active = None;
            self.result = Some(result);
        }
        match self.result.as_ref() {
            Some(Ok(result)) => Some(result),
            Some(Err(e)) => {
                ui.colored_label(fs::GOLD, "Product unavailable")
                    .on_hover_text(e);
                None
            }
            None => {
                crate::ui::loading(ui, "Loading guidance…");
                None
            }
        }
    }
}

#[derive(Default)]
struct Card {
    matches: Vec<String>,
    period: String,
    empty: bool,
}
fn summarize(features: Vec<GeoFeature>, [lon, lat]: Point) -> Card {
    let mut matches = Vec::new();
    let mut period = String::new();
    for f in &features {
        if period.is_empty() {
            period = f
                .detail
                .lines()
                .filter_map(|s| {
                    let (key, v) = s.split_once(": ")?;
                    if !matches!(key, "Valid" | "Expires")
                        || v.trim().is_empty()
                        || v == "not reported"
                    {
                        return None;
                    }
                    Some(format!("{key} {v}"))
                })
                .collect::<Vec<_>>()
                .join(" · ");
        }
        if f.contains(lon, lat) {
            let name = f
                .detail
                .lines()
                .find_map(|s| s.strip_prefix("Risk: "))
                .or_else(|| f.title.split_once(": ").map(|(_, name)| name))
                .unwrap_or(&f.title);
            if !matches.iter().any(|v| v == name) {
                matches.push(name.to_string());
            }
        }
    }
    Card {
        matches,
        period,
        empty: features.is_empty(),
    }
}

#[derive(Default)]
pub(super) struct Hazards {
    mode: Mode,
    day_index: u8,
    wind_index: usize,
    loaded: Option<(Mode, u8, usize)>,
    fetched: Option<DateTime<Utc>>,
    products: Vec<(&'static str, &'static str, Load<Card>)>,
    hydro: Hydrograph,
    storm: Load<Vec<StormAtPoint>>,
    hourly: Load<forecast::PointForecast>,
}

impl Hazards {
    pub(super) fn show(&mut self, app: &HookEchoApp, ui: &mut Ui, point: Point) {
        let modes = [Mode::Flood, Mode::Winter, Mode::Fire, Mode::Tropical];
        if let Some(i) = fs::tabs(
            ui,
            &["Flood", "Winter", "Fire", "Tropical"],
            self.mode as usize,
        ) {
            self.mode = modes[i];
        }
        let winds = [34, 50, 64];
        if refresh_row(ui, "Refresh outlook", |ui| {
            if self.mode == Mode::Tropical {
                if let Some(i) = fs::tabs(ui, &["34 kt", "50 kt", "64 kt"], self.wind_index) {
                    self.wind_index = i;
                }
            } else if let Some(i) =
                fs::tabs(ui, &["Day 1", "Day 2", "Day 3"], self.day_index as usize)
            {
                self.day_index = i as u8;
            }
        }) {
            self.loaded = None;
            self.hourly = Load::default();
        }
        let key = (self.mode, self.day_index, self.wind_index);
        let day = self.day_index + 1;
        let kt = winds[self.wind_index];
        let now = Utc::now();
        let stale = self
            .fetched
            .is_some_and(|t| now - t > Duration::minutes(15));
        if self.loaded != Some(key) || stale {
            self.loaded = Some(key);
            self.fetched = Some(now);
            self.products.clear();
            self.storm = Load::default();
            let ctx = ui.ctx().clone();
            #[derive(Clone, Copy)]
            enum Source {
                Rain,
                Ice,
                Snow,
                Impact,
                Fire,
                Dry,
            }
            use Source::*;
            let mut add = |icon: &'static str, label: &'static str, source| {
                let http = app.http.clone();
                let mut load = Load::default();
                load.start(spawn(app, &ctx, async move {
                    let polygons = match source {
                        Rain => ero::fetch(&http, day).await,
                        Ice => winter_prob::fetch(&http, day, winter_prob::Kind::Ice).await,
                        Snow => winter_prob::fetch(&http, day, winter_prob::Kind::Snow).await,
                        Impact => wssi::fetch(&http, day).await,
                        Fire => {
                            fire_weather::fetch(&http, day, fire_weather::Kind::Conditions).await
                        }
                        Dry => {
                            fire_weather::fetch(&http, day, fire_weather::Kind::DryThunderstorms)
                                .await
                        }
                    }?;
                    Ok(summarize(polygons, point))
                }));
                self.products.push((icon, label, load));
            };
            match self.mode {
                Mode::Flood => add(ph::CLOUD_RAIN, "Excessive rainfall · WPC", Rain),
                Mode::Winter => {
                    add(ph::CLOUD_SNOW, "Winter Storm Severity Index", Impact);
                    add(ph::SNOWFLAKE, "Snow ≥ 4 inches · WPC", Snow);
                    add(ph::THERMOMETER_COLD, "Ice ≥ 0.25 inch · WPC", Ice);
                }
                Mode::Fire => {
                    add(ph::FLAME, "Fire weather · SPC", Fire);
                    add(ph::CLOUD_LIGHTNING, "Dry thunderstorms · SPC", Dry);
                }
                Mode::Tropical => {
                    let http = app.http.clone();
                    self.storm.start(spawn(app, &ctx, async move {
                        let data = tropical::fetch_active_opts(&http, Some(kt), false).await?;
                        Ok(storms_at_point(data, point))
                    }));
                }
            }
            if matches!(self.mode, Mode::Fire | Mode::Winter)
                && (self.hourly.result.is_none() && self.hourly.active.is_none()
                    || stale
                    || self
                        .hourly
                        .result
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .is_some_and(|f| now - f.retrieved > Duration::minutes(15)))
            {
                let http = app.http.clone();
                self.hourly.start(spawn(app, &ctx, async move {
                    let mut f = forecast::fetch_basic(&http, point[1], point[0]).await?;
                    forecast::fetch_grid(&http, &mut f).await;
                    Ok(f)
                }));
            }
        }
        ui.add_space(3.);
        if self.mode == Mode::Tropical {
            fs::section(ui, ph::WIND, &format!("Wind radii · {kt} kt"));
            if let Some(data) = self.storm.show(ui) {
                tropical_ui(ui, data, point, kt);
            }
            return;
        }
        for (icon, name, load) in &mut self.products {
            fs::card(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.;
                ui.spacing_mut().interact_size.y = 23.;
                fs::section(ui, icon, name);
                if let Some(card) = load.show(ui) {
                    let (status, color) = if card.empty {
                        ("No outlook areas returned".to_owned(), fs::MUTED)
                    } else if card.matches.is_empty() {
                        ("Outside the published areas".to_owned(), crate::workspace_style::NEON_GREEN)
                    } else {
                        (card.matches.join(" · "), fs::GOLD)
                    };
                    ui.label(RichText::new(status).size(17.).color(color).strong());
                    fs::caption(
                        ui,
                        if card.period.is_empty() {
                            "Validity unavailable"
                        } else {
                            &card.period
                        },
                    );
                }
            });
        }
        fs::caption(ui, "Hazards can also occur outside the published areas.");
        if self.mode == Mode::Flood {
            crate::ui::blend::button(ui, point[0], point[1]);
            ui.add_space(3.);
            fs::card(ui, |ui| self.hydro.show(app, ui, point));
        } else {
            fs::card(ui, |ui| {
                fs::section(ui, ph::CLOCK, "Next 24 hours");
                if let Some(f) = self.hourly.show(ui) {
                    let utc = app.settings.time_display == crate::settings::TimeDisplay::Utc;
                    hourly(ui, self.mode, f, utc, now);
                }
            });
        }
    }
}

struct StormAtPoint {
    storm: tropical::TropicalStorm,
    in_cone: Option<bool>,
    have_radii: bool,
    wind_hours: Vec<u16>,
    unknown_hour: bool,
}

// Resolve polygons once per request, including multipart storms and missing lead times.
fn storms_at_point(data: tropical::TropicalData, [lon, lat]: Point) -> Vec<StormAtPoint> {
    data.storms
        .into_iter()
        .zip(data.geometry)
        .map(|(storm, index)| {
            let in_cone = (!index.cones.is_empty())
                .then(|| data.cones[index.cones].iter().any(|f| f.contains(lon, lat)));
            let winds = &data.wind_radii[index.winds];
            let mut wind_hours = Vec::new();
            let mut unknown_hour = false;
            for (f, hour) in winds.iter().zip(index.hours) {
                if f.contains(lon, lat) {
                    if let Some(h) = hour {
                        wind_hours.push(h)
                    } else {
                        unknown_hour = true;
                    }
                }
            }
            wind_hours.sort_unstable();
            wind_hours.dedup();
            StormAtPoint {
                storm,
                in_cone,
                have_radii: !winds.is_empty(),
                wind_hours,
                unknown_hour,
            }
        })
        .collect()
}

fn tropical_ui(ui: &mut Ui, data: &[StormAtPoint], point: Point, kt: u8) {
    if data.is_empty() {
        fs::card(ui, |ui| {
            fs::section(ui, ph::CLOUD, "National Hurricane Center");
            ui.colored_label(fs::INK, "No active storms reported by NHC.");
        });
    } else {
        fs::caption(ui, "The NHC cone shows uncertainty in the center track. Wind and flooding can extend beyond it. Hours are relative to the advisory.");
    }
    for event in data {
        fs::card(ui, |ui| {
            let s = &event.storm;
            let distance = |lon, lat| crate::geo::great_circle(point, [lon, lat]).0;
            fs::section(ui, ph::WIND, &format!("{} · {}", s.name, s.classification));
            fs::metrics(
                ui,
                &[
                    (
                        "Center distance",
                        &crate::geo::fmt_distance(distance(s.lon, s.lat), false, 0),
                        fs::ACCENT,
                    ),
                    ("Intensity", &format!("{:.0} kt", s.intensity_kt), fs::INK),
                ],
            );
            match event.in_cone {
                None => fs::caption(ui, "Cone unavailable"),
                Some(true) => {
                    ui.colored_label(fs::GOLD, "Inside the forecast cone");
                }
                Some(false) => {
                    ui.colored_label(fs::INK, "Outside the published cone");
                }
            }
            if !event.have_radii {
                fs::caption(ui, format!("No {kt} kt radii returned. Coverage unknown."));
            } else {
                let hours = &event.wind_hours;
                let unknown = event.unknown_hour;
                if !hours.is_empty() {
                    let hours = hours
                        .iter()
                        .map(|h| format!("+{h}h"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.colored_label(fs::GOLD, format!("Inside {kt} kt radius at {hours}"));
                } else if !unknown {
                    ui.label(format!("Outside returned {kt} kt radii"));
                }
                if unknown {
                    ui.colored_label(fs::GOLD, "Inside a wind radius with unknown timing.");
                }
            }
            let mut track: Vec<_> = s
                .points
                .iter()
                .filter(|p| p.tau.is_some_and(|h| h >= 0.))
                .collect();
            track.sort_by(|a, b| a.tau.unwrap().total_cmp(&b.tau.unwrap()));
            if let Some(p) = track
                .iter()
                .min_by(|a, b| distance(a.lon, a.lat).total_cmp(&distance(b.lon, b.lat)))
            {
                ui.label(format!(
                    "Nearest forecast center · {} away at +{:.0}h  {}",
                    crate::geo::fmt_distance(distance(p.lon, p.lat), false, 0),
                    p.tau.unwrap(),
                    p.label
                ));
                ui.collapsing(format!("Forecast track · {}", s.name), |ui| {
                    for p in track {
                        ui.label(format!(
                            "+{:.0}h   {}  ·  {:.0} kt  ·  {} away",
                            p.tau.unwrap(),
                            p.label,
                            p.kt,
                            crate::geo::fmt_distance(distance(p.lon, p.lat), false, 0)
                        ));
                    }
                });
            } else {
                fs::caption(ui, "Forecast track timing unavailable");
            }
        });
    }
    ui.hyperlink_to(
        format!("NHC advisories {}", ph::ARROW_SQUARE_OUT),
        "https://www.nhc.noaa.gov/",
    );
}

fn hourly(ui: &mut Ui, mode: Mode, f: &forecast::PointForecast, utc: bool, now: DateTime<Utc>) {
    let stamp = |t: DateTime<Utc>| {
        f.timezone.filter(|_| !utc).map_or_else(
            || t.format("%a %H:%M UTC").to_string(),
            |tz| t.with_timezone(&tz).format("%a %-I %p %Z").to_string(),
        )
    };
    fs::caption(
        ui,
        format!("{} · Starts now, regardless of the outlook day.", f.office),
    );
    let hours: Vec<_> = f
        .hourly
        .iter()
        .filter(|p| p.start + Duration::hours(1) > now && p.start < now + Duration::hours(24))
        .collect();
    if hours.is_empty() {
        fs::caption(ui, "Hourly guidance unavailable.");
        return;
    }
    if mode == Mode::Fire {
        let pct = |v: Option<f32>| v.map_or("—".into(), |v| format!("{v:.0}%"));
        let mph = |v: Option<f32>| v.map_or("—".into(), |v| format!("{v:.0}"));
        if let Some((p, dry)) = hours
            .iter()
            .filter_map(|p| Some((p, p.humidity_pct?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            ui.label(RichText::new(format!("Lowest humidity · {}", stamp(p.start))).strong());
            fs::metrics(
                ui,
                &[
                    ("Humidity", &format!("{dry:.0}%"), fs::GOLD),
                    ("Wind (mph)", &mph(p.wind_mph), fs::ACCENT),
                    ("Gust (mph)", &mph(p.gust_mph), fs::INK),
                ],
            );
        }
        ui.collapsing("Hourly humidity, wind and gusts", |ui| {
            for p in hours {
                ui.label(format!(
                    "{}  ·  {}  ·  {} / {} mph",
                    stamp(p.start),
                    pct(p.humidity_pct),
                    mph(p.wind_mph),
                    mph(p.gust_mph)
                ));
            }
        });
    } else {
        ui.strong("Changes in conditions");
        let mut prev = None;
        for p in hours {
            if prev == Some(p.short.as_str()) {
                continue;
            }
            let text = if p.short.is_empty() {
                "Conditions unavailable"
            } else {
                &p.short
            };
            let temp = if p.temp_f.is_finite() {
                format!("{:.0}°F", p.temp_f)
            } else {
                "—".into()
            };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(fs::ACCENT, stamp(p.start));
                ui.strong(temp);
                ui.label(text);
            });
            prev = Some(p.short.as_str());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outlook_checks_point_and_preserves_validity() {
        let body = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"outlook":"Slight","valid_time":"10–16 UTC"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[2,0],[2,2],[0,2],[0,0]],[[1,1],[1,1.5],[1.5,1.5],[1.5,1],[1,1]]]}}]}"#;
        let card = summarize(ero::parse(body, 1).unwrap(), [0.5, 0.5]);
        assert_eq!(card.matches, ["Slight"]);
        assert_eq!(card.period, "Valid 10–16 UTC");
        let hole = summarize(ero::parse(body, 1).unwrap(), [1.2, 1.2]);
        assert!(!hole.empty && hole.matches.is_empty());
    }
}
