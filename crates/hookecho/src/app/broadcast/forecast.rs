//! On-air graphics follow the public scene's center, never a private GPS fix.
use super::*;
use crate::app::forecast_briefing::{spawn, Job};
use wxdata::forecast::{fetch_basic, point_key, PointForecast};

type Key = (i32, i32);
type Card = (String, String);

#[derive(Default)]
pub(super) struct ForecastOverlay {
    pub enabled: bool,
    revision: Option<u64>,
    point: Option<[f64; 2]>,
    job: Option<(Key, Job<PointForecast>)>,
    cache: std::collections::HashMap<Key, (Instant, Option<PointForecast>)>,
}

fn card(f: &PointForecast, now: DateTime<Utc>) -> Option<Card> {
    let period = f
        .hourly
        .iter()
        .find(|p| p.start <= now && now < p.end.unwrap_or(p.start + chrono::Duration::hours(1)))?;
    if !period.temp_f.is_finite() || period.short.is_empty() {
        return None;
    }
    let precip = period
        .precip_pct
        .map(|p| format!(" · {p}% precip."))
        .unwrap_or_default();
    Some((
        format!("Map center · NWS {} forecast", f.office),
        format!(
            "{:.0}°F · {}{}\nValid {} UTC · fetched {} UTC",
            period.temp_f,
            period.short,
            precip,
            period.start.format("%b %-d %H:%M"),
            f.retrieved.format("%H:%M")
        ),
    ))
}

impl ForecastOverlay {
    pub(super) fn tick(
        &mut self,
        app: &HookEchoApp,
        ctx: &egui::Context,
        current: Option<&Scene>,
    ) -> Option<Card> {
        if !self.enabled {
            *self = Self::default();
            return None;
        }
        let current = current?;
        if self.revision != Some(current.revision) {
            self.revision = Some(current.revision);
            self.point = crate::workspace::SharedScene::decode(&current.scene)
                .ok()
                .filter(|s| s.time_mode == crate::workspace::SceneTimeMode::Live)
                .and_then(|s| {
                    s.workspace
                        .panes
                        .get(s.workspace.active)
                        .map(|p| [p.lon, p.lat])
                });
            self.job = None;
        }
        let [lon, lat] = self.point?;
        let key = point_key(lat, lon);
        ctx.request_repaint_after(Duration::from_secs(10));
        if let Some((k, result)) = self
            .job
            .as_ref()
            .and_then(|(k, job)| job.take().map(|r| (*k, r)))
        {
            self.job = None;
            self.cache.insert(k, (Instant::now(), result.ok()));
        }
        // One request in flight. Back off after a failure and limit the cache to the rundown.
        self.cache
            .retain(|_, (at, f)| at.elapsed().as_secs() < if f.is_some() { 900 } else { 300 });
        if let Some((_, forecast)) = self.cache.get(&key) {
            return card(forecast.as_ref()?, Utc::now());
        }
        if self.job.is_none() {
            if self.cache.len() >= 32 {
                self.cache.clear();
            }
            let http = app.http.clone();
            self.job = Some((
                key,
                spawn(app, ctx, async move { fetch_basic(&http, lat, lon).await }),
            ));
        }
        None
    }
}

#[test]
fn only_valid_hourly_guidance_can_go_on_air() {
    let now = Utc::now();
    let mut forecast = PointForecast {
        office: "TEST".into(),
        retrieved: now,
        hourly: vec![wxdata::forecast::Period {
            start: now,
            temp_f: 57.0,
            short: "Showers".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(card(&forecast, now - chrono::Duration::seconds(1)).is_none());
    assert!(card(&forecast, now + chrono::Duration::hours(1)).is_none());
    let text = card(&forecast, now).unwrap().1;
    assert!(text.contains("57°F · Showers") && !text.contains("0%"));
    forecast.hourly[0].temp_f = f32::NAN;
    assert!(card(&forecast, now).is_none());
}
