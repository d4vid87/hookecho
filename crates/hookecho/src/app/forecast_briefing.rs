//! Forecast cards freeze the original input instead of resolving the latest run again on review.
use super::*;
use chrono::Timelike as _;
use futures_util::{future::AbortHandle, stream, StreamExt as _};
use serde::{Deserialize, Serialize};
use std::sync::mpsc;
use wxdata::{hrrr, mrms};

const THRESHOLD: f32 = 35.;
type Time = DateTime<Utc>;
type ResultOf<T> = Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct City {
    name: String,
    point: [f64; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Run {
    at: Time,
    points: Vec<ModelSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ModelSample {
    at: Time,
    key: Option<String>,
    values: Vec<Option<f32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RadarArrival {
    observed: Time,
    site: String,
    at: Time,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Briefing {
    version: u8,
    named_at: Time,
    headline: String,
    cities: Vec<City>,
    runs: Vec<Run>,
    #[serde(default)]
    radar_estimates: Vec<Option<RadarArrival>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Arrival {
    Between(Time, Time),
    Already(Time),
    None,
    Missing,
}

#[derive(Debug, Clone, Deserialize)]
struct Outlook {
    day: u8,
    category: String,
    issue: Time,
    expire: Time,
    product_issue: Time,
    threshold: Option<String>,
}

struct Job<T>(mpsc::Receiver<ResultOf<T>>, AbortHandle);
impl<T> Job<T> {
    fn take(&self) -> Option<ResultOf<T>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Request interrupted.".into())),
        }
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.1.abort();
    }
}

#[derive(Default)]
pub(super) struct BriefingUi {
    open: bool,
    name: String,
    outlook_day: u8,
    headline: String,
    city: Vec<City>,
    keep: Option<Briefing>,
    active_job: Option<Job<Briefing>>,
    outlook_job: Option<Job<Vec<String>>>,
    verify_job: Option<Job<String>>,
    outlook: Option<ResultOf<Vec<String>>>,
    verify: Option<ResultOf<String>>,
    error: Option<String>,
    import: String,
}

fn arrival(
    points: impl IntoIterator<Item = (Time, Option<f32>)>,
    cadence: chrono::Duration,
) -> Arrival {
    let mut previous = None;
    let mut had_gap = false;
    for (at, value) in points {
        let Some(value) = value.filter(|value| value.is_finite()) else {
            had_gap = true;
            previous = None;
            continue;
        };
        if value >= THRESHOLD {
            return match previous {
                Some(before) if at - before <= cadence => Arrival::Between(before, at),
                None if !had_gap => Arrival::Already(at),
                _ => Arrival::Missing,
            };
        }
        if previous.is_some_and(|before| at - before > cadence) {
            had_gap = true;
        }
        previous = Some(at);
    }
    if had_gap || previous.is_none() {
        Arrival::Missing
    } else {
        Arrival::None
    }
}

fn format_arrival(value: Arrival) -> String {
    match value {
        Arrival::Between(a, b) => format!("{}–{} UTC", a.format("%b %-d %H:%M"), b.format("%H:%M")),
        Arrival::Already(at) => format!("Already ≥35 dBZ at {} UTC", at.format("%b %-d %H:%M")),
        Arrival::None => "Below 35 dBZ through the sampled period".into(),
        Arrival::Missing => "Coverage gap prevents timing".into(),
    }
}

fn outlook_lines(rows: &[Outlook], at: Time, day: u8) -> Vec<String> {
    let mut issues: Vec<_> = rows
        .iter()
        .filter(|row| row.day == day && row.product_issue <= at)
        .map(|row| row.product_issue)
        .collect();
    issues.sort_unstable();
    issues.dedup();
    let Some((&new, previous)) = issues.split_last() else {
        return Vec::new();
    };
    let new_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.day == day && row.product_issue == new)
        .collect();
    let Some(anchor) = new_rows.first() else {
        return Vec::new();
    };
    let Some(&old) = previous.iter().rev().find(|&&time| {
        rows.iter().any(|row| {
            row.day == day
                && row.product_issue == time
                && row.issue < anchor.expire
                && anchor.issue < row.expire
        })
    }) else {
        return Vec::new();
    };
    let mut lines = vec![format!(
        "Day {day} · {} → {} UTC",
        old.format("%b %-d %H:%M"),
        new.format("%b %-d %H:%M")
    )];
    for (key, label) in [
        ("CATEGORICAL", "Category"),
        ("TORNADO", "Tornado"),
        ("WIND", "Wind"),
        ("HAIL", "Hail"),
    ] {
        let value = |when| {
            rows.iter()
                .find(|row| row.day == day && row.category == key && row.product_issue == when)
                .and_then(|row| row.threshold.as_deref())
        };
        let (before, after) = (value(old), value(new));
        if key == "CATEGORICAL" {
            lines.push(format!(
                "{label} · {} → {}",
                before.unwrap_or("Unavailable"),
                after.unwrap_or("Unavailable")
            ));
        } else {
            let probability = |value: Option<&str>| {
                value
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|value| (0. ..=1.).contains(value))
                    .map(|value| value * 100.)
            };
            let display = |value: Option<f64>| {
                value.map_or_else(|| "Unavailable".into(), |value| format!("{value:.0}%"))
            };
            let (a, b) = (probability(before), probability(after));
            let change = a.zip(b).map_or_else(String::new, |(a, b)| {
                format!(" ({:+.0} percentage points)", b - a)
            });
            lines.push(format!("{label} · {} → {}{change}", display(a), display(b)));
        }
    }
    lines
}

fn spawn<F, T>(app: &HookEchoApp, ctx: &egui::Context, future: F) -> Job<T>
where
    F: std::future::Future<Output = anyhow::Result<T>> + wxdata::shared_read::MaybeSend + 'static,
    T: wxdata::shared_read::MaybeSend + 'static,
{
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let abort = app.spawner.spawn_abortable(async move {
        let result = wxdata::task::timeout(std::time::Duration::from_secs(105), future)
            .await
            .map_err(|error| error.to_string())
            .and_then(|inner| inner.map_err(|error| error.to_string()));
        let _ = tx.send(result);
        ctx.request_repaint();
    });
    Job(rx, abort)
}

async fn prepare(
    http: reqwest::Client,
    cities: Vec<City>,
    headline: String,
    now: Time,
    radar_estimates: Vec<Option<RadarArrival>>,
) -> anyhow::Result<Briefing> {
    let floor = now
        .with_minute(0)
        .unwrap()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    let mut runs = Vec::new();
    for back in 1..=6_u8 {
        let run = floor - chrono::Duration::hours(i64::from(back));
        let start = back;
        let samples = stream::iter((start..=start + 5).map(|lead| {
            let http = &http;
            let cities = &cities;
            async move {
                let at = run + chrono::Duration::hours(i64::from(lead));
                match hrrr::exact_reflectivity(http, run, lead).await {
                    Ok((forecast, key)) => {
                        let frame = forecast.into_reflectivity_frame();
                        let values = cities
                            .iter()
                            .map(|city| frame.sample(city.point[0], city.point[1]).value)
                            .collect();
                        ModelSample {
                            at,
                            key: Some(key),
                            values,
                        }
                    }
                    Err(_) => ModelSample {
                        at,
                        key: None,
                        values: vec![None; cities.len()],
                    },
                }
            }
        }))
        .buffered(2)
        .collect::<Vec<_>>()
        .await;
        if samples.iter().any(|sample| sample.key.is_some()) {
            runs.push(Run {
                at: run,
                points: samples,
            });
        }
        if runs.len() == 3 {
            break;
        }
    }
    anyhow::ensure!(
        !runs.is_empty(),
        "HRRR guidance is unavailable for this period."
    );
    Ok(Briefing {
        version: 1,
        named_at: now,
        headline,
        cities,
        runs,
        radar_estimates,
    })
}

impl Briefing {
    fn valid(&self) -> bool {
        self.version == 1
            && self.headline.len() <= 120
            && (1..=5).contains(&self.cities.len())
            && self.cities.iter().all(|city| {
                !city.name.is_empty()
                    && city.name.len() <= 80
                    && (-125. ..=-66.).contains(&city.point[0])
                    && (24. ..=50.).contains(&city.point[1])
            })
            && (1..=3).contains(&self.runs.len())
            && self.runs.iter().all(|run| {
                (1..=6).contains(&run.points.len())
                    && run.points.windows(2).all(|pair| pair[1].at > pair[0].at)
                    && run.points.iter().all(|sample| {
                        sample.values.len() == self.cities.len()
                            && sample.at > run.at
                            && (sample.at - run.at) <= chrono::Duration::hours(18)
                            && sample.key.as_ref().is_none_or(|key| key.len() <= 256)
                    })
            })
    }
}

async fn verify(http: reqwest::Client, city: City, a: Time, b: Time) -> anyhow::Result<String> {
    anyhow::ensure!(
        b <= Utc::now(),
        "The forecast has not reached the end of its valid interval."
    );
    let end = (b + chrono::Duration::minutes(30)).min(Utc::now());
    let first = a - chrono::Duration::minutes(10);
    let midpoint = a + chrono::Duration::minutes(40);
    let mut listed = mrms::observation_keys(&http, mrms::REFLECTIVITY, first, midpoint).await?;
    listed.extend(mrms::observation_keys(&http, mrms::REFLECTIVITY, midpoint, end).await?);
    listed.sort_unstable();
    listed.dedup();
    anyhow::ensure!(
        listed.len() >= 2,
        "Observed radar is unavailable in the forecast window."
    );
    let mut points = Vec::new();
    // Every other frame still samples at about four minutes; retain both endpoints.
    let last = listed.len() - 1;
    for (i, (at, key)) in listed.into_iter().enumerate() {
        if i % 2 != 0 && i != last {
            continue;
        }
        let value = mrms::sample_point_key(
            &http,
            mrms::REFLECTIVITY,
            &key,
            city.point[0],
            city.point[1],
        )
        .await
        .ok()
        .filter(|(decoded, _)| (*decoded - at).num_seconds().abs() <= 60)
        .unwrap_or((at, None));
        points.push(value);
        if value.1.is_some_and(|x| x >= THRESHOLD) {
            break;
        }
    }
    anyhow::ensure!(
        points.first().is_some_and(|point| point.0 <= a),
        "Observed coverage starts after the forecast interval opened."
    );
    let arrival = arrival(points.iter().copied(), chrono::Duration::minutes(6));
    let assessment = match arrival {
        Arrival::Already(_) => "Present by the first observation",
        Arrival::Between(_, observed) if observed < a => "Earlier than forecast",
        Arrival::Between(observed, _) if observed >= b => "Later than forecast",
        Arrival::Between(left, right) if left >= a && right <= b => "Within the forecast interval",
        Arrival::Between(..) => "Overlaps a forecast interval boundary",
        Arrival::None
            if points
                .last()
                .is_some_and(|point| (b - point.0) <= chrono::Duration::minutes(4)) =>
        {
            "No crossing in the forecast interval"
        }
        _ => "Observed timing unavailable",
    };
    Ok(format!(
        "{} · MRMS {} · {assessment}",
        city.name,
        format_arrival(arrival)
    ))
}

fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn card(brief: &Briefing) -> String {
    use std::fmt::Write as _;
    let head = if brief.headline.is_empty() {
        "Composite reflectivity arrival".into()
    } else {
        escaped(&brief.headline)
    };
    let mut html = format!("<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width'><title>{head}</title><style>body{{background:#12202e;color:#f2f6fb;font:18px system-ui;max-width:52rem;margin:2rem auto;padding:1rem}}li{{margin:.5rem 0}}small{{color:#bed0df}}</style><h1>{head}</h1><p>NOAA HRRR · 35 dBZ composite reflectivity · Times in UTC</p><p>Prepared {}</p>",
        brief.named_at.format("%b %-d, %Y %H:%M UTC"));
    let geometry = brief
        .cities
        .iter()
        .map(|city| {
            format!(
                "{} ({:.3}°, {:.3}°)",
                escaped(&city.name),
                city.point[1],
                city.point[0]
            )
        })
        .collect::<Vec<_>>()
        .join(" → ");
    let _ = write!(html, "<p>{geometry}</p>");
    if brief.cities.len() > 1 {
        let mut west = f64::INFINITY;
        let mut north = f64::NEG_INFINITY;
        let mut east = f64::NEG_INFINITY;
        let mut south = f64::INFINITY;
        for city in &brief.cities {
            let [lon, lat] = city.point;
            west = west.min(lon);
            east = east.max(lon);
            south = south.min(lat);
            north = north.max(lat);
        }
        let points: Vec<_> = brief
            .cities
            .iter()
            .map(|city| {
                let x = 35. + (city.point[0] - west) / (east - west).max(0.02) * 530.;
                let y = 35. + (north - city.point[1]) / (north - south).max(0.02) * 170.;
                (x, y)
            })
            .collect();
        let coordinates = points
            .iter()
            .map(|(x, y)| format!("{x:.1},{y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(html, "<svg width='100%' viewBox='0 0 600 240' aria-label='Briefing city sequence' role='img'><defs><marker id='end' viewBox='0 0 10 10' refX='9' refY='5' markerWidth='6' markerHeight='6' orient='auto'><path d='M 0 0 L 10 5 L 0 10 z' fill='#ffcd68'/></marker></defs><rect width='600' height='240' fill='#243749'/><polyline points='{coordinates}' fill='none' stroke='#ffcd68' stroke-width='3' marker-end='url(#end)'/>");
        for ((x, y), city) in points.into_iter().zip(&brief.cities) {
            let (anchor, shift) = if x > 450. {
                ("end", -8.)
            } else {
                ("start", 8.)
            };
            let _ = write!(html, "<circle cx='{x:.1}' cy='{y:.1}' r='4' fill='#f2f6fb'/><text x='{:.1}' y='{:.1}' text-anchor='{anchor}' fill='#f2f6fb'>{}</text>", x+shift, y-8., escaped(&city.name));
        }
        html.push_str("</svg>");
    }
    for run in &brief.runs {
        let _ = write!(
            html,
            "<h2>Run {}</h2><p>Valid {}–{} UTC</p><ul>",
            run.at.format("%b %-d %H:%M UTC"),
            run.points[0].at.format("%b %-d %H:%M"),
            run.points.last().unwrap().at.format("%H:%M")
        );
        for (index, city) in brief.cities.iter().enumerate() {
            let time = arrival(
                run.points
                    .iter()
                    .map(|sample| (sample.at, sample.values[index])),
                chrono::Duration::hours(1),
            );
            let _ = write!(
                html,
                "<li>{} · {}</li>",
                escaped(&city.name),
                format_arrival(time)
            );
        }
        html.push_str("</ul>");
    }
    html
}

impl HookEchoApp {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    pub(super) fn forecast_program_card(&self) -> Option<(String, String)> {
        let brief = self.forecast_briefing.keep.as_ref()?;
        let run = brief.runs.first()?;
        let text = brief
            .cities
            .iter()
            .enumerate()
            .map(|(index, city)| {
                let at = arrival(
                    run.points
                        .iter()
                        .map(|sample| (sample.at, sample.values[index])),
                    chrono::Duration::hours(1),
                );
                format!("{}  {}", city.name, format_arrival(at))
            })
            .collect::<Vec<_>>()
            .join("\n");
        Some((
            brief.headline.clone(),
            format!(
                "NOAA HRRR · Run {} UTC · 35 dBZ\n{text}",
                run.at.format("%b %-d %H:%M")
            ),
        ))
    }

    fn briefing_radar_estimates(&self, cities: &[City]) -> Vec<Option<RadarArrival>> {
        cities
            .iter()
            .map(|city| {
                let view = &self.views[self.active];
                if view.moment != Moment::Reflectivity
                    || !view.presented_as_live()
                    || !self.station_measurement_is_painted(self.active)
                {
                    return None;
                }
                let observed = view.presented_time()?;
                if (Utc::now() - observed).num_minutes().abs() > 8 {
                    return None;
                }
                let site = view.displayed_station()?.to_owned();
                let (direction, speed) = self.scit_mean_motion()?;
                let native = wxdata::level2::native_gate_sampler(
                    &view.volume.as_ref()?.scan,
                    Moment::Reflectivity,
                    view.tilt,
                    view.selected_cut_ms(),
                )?;
                let sampler = |lon, lat| {
                    native(lon, lat).and_then(|gate| gate.value.filter(|v| *v >= THRESHOLD))
                };
                let minutes = crate::rain_arrival::upstream_eta(
                    sampler,
                    city.point,
                    direction.into(),
                    speed.into(),
                    crate::rain_arrival::MAX_MIN,
                )?;
                let at =
                    observed + chrono::Duration::seconds((f64::from(minutes) * 60.).round() as i64);
                (at >= Utc::now()).then_some(RadarArrival { observed, site, at })
            })
            .collect()
    }

    pub(super) fn open_forecast_briefing(&mut self) {
        self.forecast_briefing.open = true;
    }

    pub(super) fn show_forecast_briefing(&mut self, ctx: &egui::Context) {
        if !self.forecast_briefing.open || self.obs_mode || self.embed {
            return;
        }
        let mut state = std::mem::take(&mut self.forecast_briefing);
        if let Some(result) = state.active_job.as_ref().and_then(Job::take) {
            state.active_job = None;
            match result {
                Ok(brief) => {
                    state.keep = Some(brief);
                    state.verify = None;
                }
                Err(error) => state.error = Some(error),
            }
        }
        if let Some(result) = state.outlook_job.as_ref().and_then(Job::take) {
            state.outlook_job = None;
            state.outlook = Some(result);
        }
        if let Some(result) = state.verify_job.as_ref().and_then(Job::take) {
            state.verify_job = None;
            state.verify = Some(result);
        }
        let mut open = state.open;
        let mut verify_selected = None;
        let (x, y) = self.views[self.active].camera.center;
        let center: [f64; 2] = crate::render::mercator::world_to_lonlat(x, y).into();
        let now = self.views[self.active]
            .presented_time()
            .filter(|_| !self.views[self.active].timeline.following)
            .unwrap_or_else(Utc::now);
        egui::Window::new("SPC changes and forecast briefing").open(&mut open).default_width(520.0).vscroll(true).show(ctx, |ui| {
            ui.weak(format!("Map center {:.3}°, {:.3}° · {}", center[1], center[0], now.format("%b %-d %H:%M UTC")));
            state.outlook_day = state.outlook_day.clamp(1, 3);
            ui.horizontal(|ui| {
                ui.label("SPC forecast day");
                for day in 1..=3 { ui.selectable_value(&mut state.outlook_day, day, format!("Day {day}")); }
            });
            if ui.add_enabled(state.outlook_job.is_none(), egui::Button::new("Compare SPC issuances at center")).clicked() {
                state.outlook = None;
                let day = state.outlook_day;
                let date = (now - chrono::Duration::hours(12) + chrono::Duration::days(i64::from(day - 1))).date_naive();
                let endpoint = format!("https://mesonet.agron.iastate.edu/json/outlook_progression.py?lat={}&lon={}&valid={date}&outlook_type=C", center[1], center[0]);
                let http = self.http.clone();
                state.outlook_job = Some(spawn(self, ctx, async move {
                    let body = http.get(&endpoint).timeout(wxdata::net::FEED_TIMEOUT).send().await?.error_for_status()?.bytes().await?;
                    anyhow::ensure!(body.len() <= 512 * 1024, "SPC archive response exceeds its size limit.");
                    let value: serde_json::Value = serde_json::from_slice(&body)?;
                    let rows: Vec<Outlook> = serde_json::from_value(value["outlooks"].clone())?;
                    let lines = outlook_lines(&rows, now, day);
                    anyhow::ensure!(!lines.is_empty(), "Two overlapping Day {day} issuances are unavailable at this location.");
                    Ok(lines)
                }));
            }
            if state.outlook_job.is_some() { ui.weak("Looking up the SPC archive…"); }
            if let Some(result) = &state.outlook {
                match result {
                    Ok(rows) => { for row in rows { ui.label(row); } }
                    Err(error) => { ui.weak(error); }
                }
            }
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut state.name).hint_text("City at map center").char_limit(40));
            if ui.add_enabled(state.city.len() < 5 && !state.name.trim().is_empty()
                && (-125. ..=-66.).contains(&center[0]) && (24. ..=50.).contains(&center[1]),
                egui::Button::new("Add city")).clicked() {
                state.city.push(City { name: std::mem::take(&mut state.name).trim().into(), point: center });
            }
            let mut remove = None;
            for (i, city) in state.city.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(&city.name);
                    if ui.small_button("Remove").clicked() { remove = Some(i); }
                });
            }
            if let Some(i) = remove { state.city.remove(i); }
            ui.add(egui::TextEdit::singleline(&mut state.headline).hint_text("Briefing headline").char_limit(60));
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!state.city.is_empty() && state.active_job.is_none(), egui::Button::new("Compare three HRRR runs")).clicked() {
                    state.error = None;
                    state.active_job = Some(spawn(self, ctx, prepare(self.http.clone(), state.city.clone(), state.headline.clone(), now, self.briefing_radar_estimates(&state.city))));
                }
                if state.active_job.is_some() && ui.button("Cancel request").clicked() { state.active_job = None; }
            });
            if state.active_job.is_some() { ui.weak("Sampling HRRR runs…"); }
            if let Some(error) = &state.error { ui.weak(error); }
            if let Some(brief) = &state.keep {
                ui.strong("35 dBZ modeled arrival");
                for (city, radar) in brief.cities.iter().zip(&brief.radar_estimates) {
                    if let Some(radar) = radar {
                        ui.label(format!("{} · {} estimate {} UTC from {} UTC scan",
                            city.name, radar.site, radar.at.format("%H:%M"), radar.observed.format("%H:%M")));
                    }
                }
                for run in &brief.runs {
                    ui.label(format!("Run {}", run.at.format("%b %-d %H:%M UTC")));
                    for (index, city) in brief.cities.iter().enumerate() {
                        let at = arrival(run.points.iter().map(|sample| (sample.at, sample.values[index])), chrono::Duration::hours(1));
                        let can_verify = matches!(&at, Arrival::Between(_, end) if *end <= Utc::now()) && state.verify_job.is_none();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{} · {}", city.name, format_arrival(at)));
                            if ui.add_enabled(can_verify, egui::Button::new("Verify")).clicked() {
                                if let Arrival::Between(a,b) = at { verify_selected = Some((city.clone(), a, b)); }
                            }
                        });
                    }
                }
                if state.verify_job.is_some() { ui.weak("Sampling observed MRMS radar…"); }
                if let Some(verify) = &state.verify { ui.label(verify.as_ref().unwrap_or_else(|error| error)); }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save briefing card").clicked() {
                        let _ = crate::dialog::save_bytes("hookecho-forecast.html", "html", card(brief).as_bytes());
                    }
                    if ui.button("Copy verification record").clicked() {
                        if let Ok(json) = serde_json::to_string(brief) { ctx.copy_text(json); }
                    }
                });
            }
            ui.collapsing("Reopen a verification record", |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.import).char_limit(32_000).hint_text("Paste a copied record"));
                if ui.button("Open record").clicked() {
                    match serde_json::from_str::<Briefing>(&state.import) {
                        Ok(brief) if brief.valid() => { state.keep = Some(brief); state.verify = None; state.error = None; }
                        _ => state.error = Some("This briefing record is invalid.".into()),
                    }
                }
            });
        });
        if let Some((city, a, b)) = verify_selected {
            state.verify = None;
            state.verify_job = Some(spawn(self, ctx, verify(self.http.clone(), city, a, b)));
        }
        state.open = open;
        self.forecast_briefing = state;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hourly_arrival_is_bracketed_and_missing_samples_are_visible() {
        let start = Time::from_timestamp(0, 0).unwrap();
        let hour = chrono::Duration::hours(1);
        assert_eq!(
            arrival([(start, Some(20.)), (start + hour, Some(45.))], hour),
            Arrival::Between(start, start + hour)
        );
        assert_eq!(
            arrival(
                [
                    (start, Some(20.)),
                    (start + hour, None),
                    (start + hour * 2, Some(45.))
                ],
                hour
            ),
            Arrival::Missing
        );
        assert_eq!(arrival([(start, Some(45.))], hour), Arrival::Already(start));
        assert_eq!(arrival([(start, Some(20.))], hour), Arrival::None);
    }
}
