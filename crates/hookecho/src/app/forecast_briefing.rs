//! Forecast cards freeze the original input instead of resolving the latest run again on review.
use super::*;
use crate::ui::forecast_style as fs;
use chrono::Timelike as _;
use egui::{RichText, Ui};
use egui_phosphor::regular as ph;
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

pub(super) struct Job<T>(mpsc::Receiver<ResultOf<T>>, AbortHandle);
impl<T> Job<T> {
    pub(super) fn take(&self) -> Option<ResultOf<T>> {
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
    pub(super) open: bool,
    selected: Option<City>,
    query: String,
    search_job: Option<Job<Vec<City>>>,
    matches: Option<ResultOf<Vec<City>>>,
    outlook_day: u8,
    request: Option<OutlookRequest>,
    request_after: f64,
    local_key: Option<((i32, i32), i64)>,
    local: Option<ResultOf<wxdata::forecast::PointForecast>>,
    local_job: Option<Job<wxdata::forecast::PointForecast>>,
    headline: String,
    city: Vec<City>,
    keep: Option<Briefing>,
    active_job: Option<Job<Briefing>>,
    outlook_job: Option<Job<OutlookSummary>>,
    verify_job: Option<Job<String>>,
    outlook: Option<ResultOf<OutlookSummary>>,
    verify: Option<ResultOf<String>>,
    error: Option<String>,
    import: String,
    export_note: Option<String>,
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

// Archive queries are tied to the selected point, day and playback instant.
// Live requests also renew when the panel reopens or a new 15-minute period starts.
#[derive(PartialEq)]
struct OutlookRequest {
    point: Option<[f64; 2]>,
    day: u8,
    period: i64,
    replay: bool,
}

struct OutlookSummary {
    issued: Time,
    valid: Time,
    expires: Time,
    category: String,
    national: bool,
    archived: bool,
    hazards: Vec<(&'static str, Option<u8>, Option<u8>)>,
    previous: Option<(Time, String)>,
}

const RISKS: [(&str, &str); 6] = [
    ("TSTM", "General thunderstorms"),
    ("MRGL", "Marginal risk"),
    ("SLGT", "Slight risk"),
    ("ENH", "Enhanced risk"),
    ("MDT", "Moderate risk"),
    ("HIGH", "High risk"),
];

fn risk_label(code: &str) -> &str {
    RISKS.iter().find(|r| r.0 == code).map_or(code, |r| r.1)
}

fn archived_outlook(rows: &[Outlook], at: Time, day: u8) -> Option<OutlookSummary> {
    let current = rows
        .iter()
        .filter(|r| r.day == day && r.product_issue <= at && r.expire > at)
        .max_by_key(|r| r.product_issue)?;
    let previous = rows
        .iter()
        .filter(|r| {
            r.day == day
                && r.product_issue < current.product_issue
                && r.issue < current.expire
                && current.issue < r.expire
        })
        .map(|r| r.product_issue)
        .max();
    let values = |when, key| {
        rows.iter()
            .filter(move |r| r.day == day && r.category == key && r.product_issue == when)
            .filter_map(|r| r.threshold.as_deref())
    };
    let category = |when| {
        values(when, "CATEGORICAL")
            .next()
            .map(risk_label)
            .unwrap_or("No category reported")
            .to_owned()
    };
    // SIGN and CIG can precede a numeric contour for the same hazard.
    let probability = |when, key| {
        values(when, key)
            .filter_map(|s| s.parse::<f64>().ok())
            .filter(|v| (0. ..=1.).contains(v))
            .map(|v| (100. * v).round() as u8)
            .max()
    };
    let hazards: &[(&str, &str)] = if day == 3 {
        &[("ANY SEVERE", "Any severe")]
    } else {
        &[("TORNADO", "Tornado"), ("WIND", "Wind"), ("HAIL", "Hail")]
    };
    Some(OutlookSummary {
        issued: current.product_issue,
        valid: current.issue,
        expires: current.expire,
        category: category(current.product_issue),
        archived: true,
        national: false,
        previous: previous.map(|old| (old, category(old))),
        hazards: hazards
            .iter()
            .map(|&(key, label)| {
                (
                    label,
                    probability(current.product_issue, key),
                    previous.and_then(|old| probability(old, key)),
                )
            })
            .collect(),
    })
}

async fn point_outlook(
    http: &reqwest::Client,
    center: [f64; 2],
    at: Time,
    day: u8,
) -> anyhow::Result<OutlookSummary> {
    let date = (at - chrono::Duration::hours(12) + chrono::Duration::days(i64::from(day - 1)))
        .date_naive();
    let endpoint = format!("https://mesonet.agron.iastate.edu/json/outlook_progression.py?lat={:.4}&lon={:.4}&valid={date}&outlook_type=C", center[1], center[0]);
    let body = http
        .get(wxdata::net::fetch_url(&endpoint))
        .timeout(wxdata::net::FEED_TIMEOUT)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    anyhow::ensure!(
        body.len() <= 512 * 1024,
        "SPC archive response exceeds its size limit."
    );
    #[derive(Deserialize)]
    struct Response {
        outlooks: Vec<Outlook>,
    }
    let data: Response = serde_json::from_slice(&body)?;
    archived_outlook(&data.outlooks, at, day)
        .ok_or_else(|| anyhow::anyhow!("No issuance available at this time."))
}

async fn fetch_outlook(
    http: reqwest::Client,
    point: Option<[f64; 2]>,
    at: Time,
    day: u8,
    replay: bool,
) -> anyhow::Result<OutlookSummary> {
    use wxdata::spc::{fetch_outlook_layer, OutlookKind};
    if let Some(center) = point {
        if let Ok(summary) = point_outlook(&http, center, at, day).await {
            return Ok(summary);
        }
    }
    // Never substitute a live product for an archived scene.
    anyhow::ensure!(
        !replay,
        "Day {day} outlook unavailable for this replay. Try another time or location."
    );
    let layer = fetch_outlook_layer(&http, day, OutlookKind::Categorical)
        .await
        .map_err(|_| anyhow::anyhow!("The SPC outlook could not be loaded."))?;
    let issuance = layer
        .issuance
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("SPC issue time unavailable."))?;
    let category = if let Some([lon, lat]) = point {
        layer.at(lon, lat).category
    } else {
        RISKS
            .iter()
            .rev()
            .find(|(code, _)| {
                layer
                    .features
                    .iter()
                    .any(|feature| feature.title.ends_with(code))
            })
            .map(|r| r.1)
    };
    Ok(OutlookSummary {
        national: point.is_none(),
        archived: false,
        issued: issuance.issued,
        valid: issuance.valid,
        expires: issuance.expires,
        category: category
            .or(layer.area_status.as_deref())
            .unwrap_or(if point.is_some() && !layer.features.is_empty() {
                "Outside the outlook areas"
            } else {
                "No category shown"
            })
            .to_owned(),
        hazards: Vec::new(),
        previous: None,
    })
}

pub(super) fn spawn<F, T>(app: &HookEchoApp, ctx: &egui::Context, future: F) -> Job<T>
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

fn in_region([lon, lat]: [f64; 2]) -> bool {
    (-125. ..=-66.).contains(&lon) && (24. ..=50.).contains(&lat)
}

impl BriefingUi {
    fn location(
        &mut self,
        app: &HookEchoApp,
        ui: &mut Ui,
        center: [f64; 2],
        now: Time,
        replay: bool,
    ) -> Option<City> {
        if let Some(result) = self.search_job.as_ref().and_then(Job::take) {
            self.search_job = None;
            self.matches = Some(result);
        }
        let mut choice = None;
        ui.horizontal(|ui| {
            let search = ui.add_sized(
                [(ui.available_width() - 93.).max(80.), 35.],
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("U.S. city or ZIP code")
                    .margin(egui::Margin::symmetric(9, 8))
                    .char_limit(90),
            );
            if search.changed() {
                self.matches = None;
                self.search_job = None;
            }
            let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if self.search_job.is_some() {
                ui.spinner();
            } else if enter || ui.button((ph::MAGNIFYING_GLASS, "Find")).clicked() {
                let query = self.query.trim().to_owned();
                if query.is_empty() {
                    search.request_focus();
                    return;
                }
                let http = app.http.clone();
                self.matches = None;
                self.search_job = Some(spawn(app, ui.ctx(), async move {
                    let results = wxdata::geocode::search_results(&http, &query)
                        .await
                        .map_err(|e| anyhow::anyhow!(e))?;
                    let cities: Vec<_> = results
                        .into_iter()
                        .filter_map(|(name, _, lat, lon)| {
                            let point = [lon, lat];
                            in_region(point).then_some(City { name, point })
                        })
                        .collect();
                    anyhow::ensure!(!cities.is_empty(), "Try a place in the contiguous U.S.");
                    Ok(cities)
                }));
            }
        });
        match &self.matches {
            Some(Ok(cities)) => {
                for city in cities {
                    if ui.button((ph::MAP_PIN, city.name.as_str())).clicked() {
                        choice = Some(city.clone());
                    }
                }
            }
            Some(Err(error)) => fs::caption(ui, error),
            None => {}
        }
        if let Some(city) = choice {
            self.selected = Some(city);
            self.query.clear();
            self.matches = None;
        }
        ui.horizontal_wrapped(|ui| {
            let place = self
                .selected
                .as_ref()
                .map_or("Map center", |c| c.name.as_str());
            ui.label(
                RichText::new(format!("{}  {place}", ph::MAP_PIN))
                    .strong()
                    .color(fs::ACCENT),
            );
            if self.selected.is_some() && ui.link("Use map center").clicked() {
                self.selected = None;
            }
        });
        let [lon, lat] = self.selected.as_ref().map_or(center, |c| c.point);
        let clock = if replay { "Replay" } else { "Live" };
        fs::caption(
            ui,
            format!(
                "{lat:.3}°, {lon:.3}°  ·  {clock}  ·  {}",
                now.format("%b %-d %H:%M UTC")
            ),
        );
        if !in_region([lon, lat]) {
            fs::caption(ui, "Map center is outside the forecast area. Find a U.S. city for local risk and arrival times.");
            return None;
        }
        Some(self.selected.clone().unwrap_or_else(|| City {
            name: format!("{lat:.3}°, {lon:.3}°"),
            point: center,
        }))
    }

    fn local_forecast(
        &mut self,
        app: &HookEchoApp,
        ui: &mut Ui,
        point: Option<[f64; 2]>,
        now: Time,
    ) {
        use wxdata::forecast::{fetch_basic, point_key};
        let key = point.map(|[lon, lat]| (point_key(lat, lon), now.timestamp().div_euclid(900)));
        if key != self.local_key {
            self.local_key = key;
            self.local_job = None;
            self.local = None;
        }
        let (Some([lon, lat]), Some((place, _))) = (point, key) else {
            return;
        };
        if let Some(result) = self.local_job.as_ref().and_then(Job::take) {
            self.local_job = None;
            self.local = Some(result);
        }
        if self.local.is_none() && self.local_job.is_none() {
            if let Some((_, f)) = app
                .forecast_cache
                .get(&place)
                .filter(|(when, _)| when.elapsed().as_secs() < 900)
            {
                self.local = Some(Ok(f.clone()));
            } else if ui.input(|i| i.time) >= self.request_after {
                let http = app.http.clone();
                self.local_job = Some(spawn(app, ui.ctx(), async move {
                    fetch_basic(&http, lat, lon).await
                }));
            }
        }
        match &self.local {
            Some(Ok(f)) => {
                let utc = app.settings.time_display == crate::settings::TimeDisplay::Utc;
                crate::ui::forecast_window::brief_summary(ui, f, now, utc, app.settings.temp_unit);
            }
            Some(Err(_)) => {
                ui.horizontal(|ui| {
                    fs::caption(ui, "Local forecast unavailable.");
                    if ui.button("Retry").clicked() {
                        self.local = None;
                    }
                });
            }
            None => crate::ui::loading(ui, "Checking local forecast…"),
        }
    }

    fn setup_comparison(
        &mut self,
        app: &HookEchoApp,
        ui: &mut Ui,
        target: Option<City>,
        now: Time,
    ) {
        let mut remove = None;
        for (i, city) in self.city.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut city.name)
                        .char_limit(40)
                        .desired_width((ui.available_width() - 90.).max(80.))
                        .hint_text("Location label"),
                );
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
            });
            fs::caption(ui, format!("{:.3}°, {:.3}°", city.point[1], city.point[0]));
        }
        if let Some(i) = remove {
            self.city.remove(i);
        }
        let label = match self.city.len() {
            0 if target.is_none() => return,
            0 => "Compare HRRR runs here".into(),
            1 => "Compare HRRR runs for 1 place".into(),
            n => format!("Compare HRRR runs for {n} places"),
        };
        if fs::action(ui, ph::CHART_LINE, &label, true) {
            let mut cities = if self.city.is_empty() {
                target.clone().into_iter().collect()
            } else {
                self.city.clone()
            };
            for city in &mut cities {
                if city.name.trim().is_empty() {
                    city.name = format!("{:.3}°, {:.3}°", city.point[1], city.point[0]);
                }
            }
            let radar = app.briefing_radar_estimates(&cities);
            self.error = None;
            self.active_job = Some(spawn(
                app,
                ui.ctx(),
                prepare(app.http.clone(), cities, self.headline.clone(), now, radar),
            ));
        }
        if let Some(city) =
            target.filter(|t| self.city.len() < 5 && !self.city.iter().any(|c| c.point == t.point))
        {
            if ui.button((ph::MAP_PIN_PLUS, "Add to comparison")).clicked() {
                self.city.push(city);
            }
        }
        if !self.city.is_empty() && self.city.len() < 5 {
            fs::caption(
                ui,
                "Search above or move the map to add up to five locations.",
            );
        }
        ui.collapsing("Briefing title", |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.headline)
                    .desired_width(f32::INFINITY)
                    .hint_text("Optional headline")
                    .char_limit(60),
            );
        });
    }

    fn outlook_panel(
        &mut self,
        app: &HookEchoApp,
        ui: &mut Ui,
        point: Option<[f64; 2]>,
        now: Time,
        replay: bool,
    ) {
        fs::section(
            ui,
            ph::CLOUD_LIGHTNING,
            if point.is_some() {
                "SPC storm outlook"
            } else {
                "National SPC outlook"
            },
        );
        self.outlook_day = self.outlook_day.clamp(1, 3);
        if let Some(i) = fs::tabs(
            ui,
            &["Day 1", "Day 2", "Day 3"],
            self.outlook_day as usize - 1,
        ) {
            self.outlook_day = i as u8 + 1;
        }
        if replay && point.is_none() {
            fs::caption(ui, "Choose a U.S. city to look up the archived outlook.");
            return;
        }
        let day = self.outlook_day;
        let key = OutlookRequest {
            point: point.map(|p| p.map(|x| (x * 1e4).round() / 1e4)),
            period: if replay {
                now.timestamp()
            } else {
                now.timestamp().div_euclid(900)
            },
            replay,
            day,
        };
        let clock = ui.input(|i| i.time);
        if self.request.as_ref() != Some(&key) {
            // A pan or a timeline scrub can move the target on every frame.
            self.request_after = if self.request.as_ref().is_some_and(|k| k.day == day) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(360));
                clock + 0.35
            } else {
                clock
            };
            self.outlook = None;
            self.outlook_job = None;
            self.request = Some(key);
        }
        if self.outlook.is_none() && self.outlook_job.is_none() && clock >= self.request_after {
            self.outlook_job = Some(spawn(
                app,
                ui.ctx(),
                fetch_outlook(app.http.clone(), point, now, day, replay),
            ));
        }
        match &self.outlook {
            Some(Ok(summary)) => summary.show(ui, now),
            Some(Err(error)) => {
                fs::caption(ui, error);
                if ui.button((ph::ARROW_CLOCKWISE, "Retry outlook")).clicked() {
                    self.request = None;
                }
            }
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    fs::caption(ui, "Checking SPC guidance…");
                });
            }
        }
    }
}

impl OutlookSummary {
    fn show(&self, ui: &mut Ui, now: Time) {
        fs::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            if self.expires <= now || self.issued > now {
                ui.colored_label(fs::GOLD, "Outside the selected time · Check dates");
            }
            if self.national {
                fs::caption(ui, "Highest U.S. category");
            }
            let rank = RISKS.iter().position(|r| r.1 == self.category);
            let colors = [
                fs::MINT,
                egui::Color32::from_rgb(127, 219, 104),
                egui::Color32::from_rgb(255, 223, 108),
                fs::GOLD,
                egui::Color32::from_rgb(255, 135, 131),
                egui::Color32::from_rgb(255, 155, 220),
            ];
            let color = rank.map_or(fs::INK, |i| colors[i]);
            ui.label(
                RichText::new(&self.category)
                    .size(20.)
                    .strong()
                    .color(color),
            );
            if let Some(level) = rank {
                ui.columns(RISKS.len(), |cols| {
                    for (i, col) in cols.iter_mut().enumerate() {
                        let (rect, _) = col.allocate_exact_size(
                            egui::vec2(col.available_width(), 4.),
                            egui::Sense::hover(),
                        );
                        col.painter().rect_filled(
                            rect,
                            2,
                            if i == level { colors[i] } else { fs::EDGE },
                        );
                        col.label(RichText::new(RISKS[i].0).size(11.).color(if i == level {
                            color
                        } else {
                            fs::MUTED
                        }));
                    }
                });
            }
            fs::caption(
                ui,
                format!(
                    "Valid {} – {} UTC",
                    self.valid.format("%b %-d %H:%M"),
                    self.expires.format("%b %-d %H:%M")
                ),
            );
            let source = if self.archived {
                "SPC via IEM"
            } else {
                "NOAA SPC"
            };
            fs::caption(
                ui,
                format!(
                    "{source}  ·  Issued {}",
                    self.issued.format("%b %-d %H:%M UTC")
                ),
            );
            if let Some((issued, category)) = &self.previous {
                ui.separator();
                fs::caption(
                    ui,
                    format!(
                        "Previous {}  ·  {category}",
                        issued.format("%b %-d %H:%M UTC")
                    ),
                );
            } else if !self.national && self.archived {
                fs::caption(ui, "No earlier outlook covers this period.");
            }
        });
        if !self.hazards.is_empty() {
            let values: Vec<_> = self
                .hazards
                .iter()
                .map(|(_, value, old)| {
                    let mut text = value.map_or_else(|| "—".into(), |v| format!("{v}%"));
                    if let (Some(new), Some(before)) = (value, old) {
                        let change = i16::from(*new) - i16::from(*before);
                        if change != 0 {
                            text.push_str(&format!(" {change:+}"));
                        }
                    }
                    text
                })
                .collect();
            let metrics: Vec<_> = self
                .hazards
                .iter()
                .zip(&values)
                .map(|((label, _, _), value)| (*label, value.as_str(), fs::INK))
                .collect();
            fs::metrics(ui, &metrics);
            fs::caption(ui, "Percentages show SPC contours. Changes are in percentage points. A dash means no value reported.");
        }
    }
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
        self.open_forecast_briefing_at(None);
    }

    pub(super) fn open_forecast_briefing_at(&mut self, target: Option<(&str, [f64; 2])>) {
        self.forecast_briefing.selected = target.map(|(name, point)| City {
            name: name.to_owned(),
            point,
        });
        self.forecast_briefing.search_job = None;
        self.forecast_briefing.query.clear();
        self.forecast_briefing.matches = None;
        self.forecast_briefing.open = true;
        self.forecast_briefing.request = None;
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
                    state.verify_job = None;
                    state.export_note = None;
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
        let (lon, lat) = crate::render::mercator::world_to_lonlat(x, y);
        let center = [(lon + 180.).rem_euclid(360.) - 180., lat];
        let view = &self.views[self.active];
        // National history has its own mosaic clock. A hidden station layer
        // or a pending seek can also have a playhead without a painted sweep.
        let archive_at = if self.lean_national_active() {
            self.national_timeline
                .preview_status()
                .filter(|_| matches!(self.national_step(), national_timeline::Step::History(_)))
                .map(|(at, _, _)| at)
        } else if !view.timeline.following {
            view.timeline
                .seek_target
                .or_else(|| view.presented_time())
                .or_else(|| view.timeline.selected_time())
        } else {
            None
        };
        let replay = archive_at.is_some();
        let now = archive_at.unwrap_or_else(Utc::now);
        let Some(window) = self.drawer.page_sized_fixed(
            ctx,
            "Forecast briefing",
            &mut open,
            548.,
            egui::Window::new("Forecast briefing"),
        ) else {
            state.open = open;
            self.forecast_briefing = state;
            return;
        };
        window.show(ctx, |ui| {
            fs::apply(ui);
            let target = fs::card(ui, |ui| state.location(self, ui, center, now, replay));
            let point = target.as_ref().map(|c| c.point);
            state.outlook_panel(self, ui, point, now, replay);
            state.local_forecast(self, ui, point.filter(|_| !replay), now);
            fs::section(ui, ph::CHART_LINE, "HRRR arrival timing");
            fs::caption(ui, "Compare up to three model runs to see when simulated radar first reaches 35 dBZ over six hourly samples.");
            if state.active_job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Sampling HRRR…");
                    if ui.button("Cancel").clicked() { state.active_job = None; }
                });
            } else if target.is_some() || !state.city.is_empty() {
                state.setup_comparison(self, ui, target, now);
            } else {
                fs::caption(ui, "Find a city above or move the map center into the contiguous U.S.");
            }
            if let Some(error) = &state.error {
                ui.colored_label(fs::GOLD, error);
            }
            if let Some(brief) = &state.keep {
                fs::section(ui, ph::CLOCK, "Arrival windows");
                ui.strong(if brief.headline.is_empty() {"Composite reflectivity"} else {&brief.headline});
                fs::caption(ui, format!("Prepared {}  ·  {} runs", brief.named_at.format("%b %-d %H:%M UTC"), brief.runs.len()));
                fs::caption(ui, "Radar echoes above ground can arrive at a different time from surface rain.");
                for (city, radar) in brief.cities.iter().zip(&brief.radar_estimates) {
                    if let Some(radar) = radar {
                        ui.label(format!("{} · {} estimate {} UTC from {} UTC scan",
                            city.name, radar.site, radar.at.format("%H:%M"), radar.observed.format("%H:%M")));
                    }
                }
                for run in &brief.runs {
                    fs::card(ui, |ui| {
                        ui.label(RichText::new(format!("HRRR  ·  {}", run.at.format("%b %-d %H:%M UTC"))).color(fs::ACCENT).strong());
                        fs::caption(ui, format!("Valid {} – {} UTC",run.points[0].at.format("%b %-d %H:%M"),run.points.last().unwrap().at.format("%b %-d %H:%M")));
                        for (index, city) in brief.cities.iter().enumerate() {
                            let at = arrival(run.points.iter().map(|sample| (sample.at, sample.values[index])), chrono::Duration::hours(1));
                            ui.strong(&city.name);
                            ui.label(format_arrival(at));
                            if let Arrival::Between(a,b) = at {
                                if b > Utc::now() {
                                    fs::caption(ui, format!("Verify after {}", b.format("%b %-d %H:%M UTC")));
                                } else if state.verify_job.is_none() && ui.button((ph::CHECK_CIRCLE, "Verify with MRMS radar")).clicked() {
                                    verify_selected = Some((city.clone(), a, b));
                                }
                            }
                        }
                    });
                }
                if state.verify_job.is_some() { fs::caption(ui, "Sampling observed MRMS radar…"); }
                if let Some(verify) = &state.verify { ui.label(verify.as_ref().unwrap_or_else(|error| error)); }
                if fs::action(ui, ph::DOWNLOAD, "Save briefing card", true) {
                    use crate::dialog::Saved;
                    state.export_note = match crate::dialog::save_bytes("hookecho-forecast.html", "html", card(brief).as_bytes()) {
                        Saved::Where(path) => Some(format!("Saved to {path}")),
                        Saved::Cancelled => None,
                        Saved::Failed(error) => Some(error),
                    };
                }
                if ui.button((ph::COPY, "Copy verification record")).clicked() {
                    if let Ok(json) = serde_json::to_string(brief) {
                        ctx.copy_text(json);
                        state.export_note = Some("Verification record copied.".into());
                    }
                }
                if let Some(note) = &state.export_note { fs::caption(ui, note); }
            }
            ui.collapsing("Reopen a verification record", |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.import).desired_width(f32::INFINITY).char_limit(32_000).hint_text("Paste a copied record"));
                if ui.button((ph::FOLDER_OPEN, "Open record")).clicked() {
                    match serde_json::from_str::<Briefing>(&state.import) {
                        Ok(brief) if brief.valid() => {
                            state.keep = Some(brief);
                            state.active_job = None;
                            state.verify_job = None;
                            state.verify = None;
                            verify_selected = None;
                            state.error = None;
                            state.export_note = None;
                        }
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
    fn outlook_keeps_one_issuance_and_uses_numeric_hazard_contours() {
        let at = Time::from_timestamp(0, 0).unwrap();
        let hour = chrono::Duration::hours(1);
        let row = |day, category: &str, threshold: &str| Outlook {
            day,
            category: category.into(),
            threshold: Some(threshold.into()),
            issue: at,
            expire: at + hour,
            product_issue: at,
        };
        let mut rows = vec![
            row(1, "CATEGORICAL", "SLGT"),
            row(1, "HAIL", "SIGN"),
            row(1, "HAIL", "0.15"),
            row(3, "ANY SEVERE", "0.30"),
        ];
        let first = archived_outlook(&rows, at, 1).unwrap();
        assert_eq!(first.category, "Slight risk");
        assert!(first.previous.is_none());
        assert_eq!(first.hazards[2], ("Hail", Some(15), None));
        assert_eq!(first.hazards[0], ("Tornado", None, None));
        assert_eq!(
            archived_outlook(&rows, at, 3).unwrap().hazards,
            [("Any severe", Some(30), None)]
        );
        assert!(archived_outlook(&rows, at + hour, 1).is_none());

        let later = at + chrono::Duration::minutes(30);
        rows.push(Outlook {
            product_issue: later,
            ..row(1, "HAIL", "0.45")
        });
        assert!(archived_outlook(&rows, at, 1).unwrap().previous.is_none());
        let updated = archived_outlook(&rows, later, 1).unwrap();
        assert_eq!(updated.hazards[2], ("Hail", Some(45), Some(15)));
        assert_eq!(updated.previous, Some((at, "Slight risk".to_owned())));
    }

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
