//! Personal planning. This module never emits, mutes or acknowledges an official warning.
use super::*;
use chrono::{Duration, DurationRound, Timelike};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trigger {
    Freeze,
    Heat,
    Gust,
    Precip,
}

impl Trigger {
    fn label(self) -> &'static str {
        match self {
            Self::Freeze => "Freeze",
            Self::Heat => "Heat",
            Self::Gust => "Gusts",
            Self::Precip => "Precipitation",
        }
    }
    fn matches(self, p: &Period) -> bool {
        match self {
            Self::Freeze => p.temp_f <= 32.,
            Self::Heat => p.temp_f >= 95.,
            Self::Gust => p.gust_mph.is_some_and(|v| v >= 35.),
            Self::Precip => p.precip_pct.is_some_and(|v| v >= 60),
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Freeze => "Temperature at or below 32°F",
            Self::Heat => "Temperature at or above 95°F",
            Self::Gust => "Gusts at or above 35 mph",
            Self::Precip => "Hourly precipitation chance of 60% or higher",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    trigger: Trigger,
    lead_hours: u8,
    quiet_nights: bool,
    /// Persist the last uninterrupted episode across refreshes and app restarts.
    through: Option<i64>,
}

impl Default for Reminder {
    fn default() -> Self {
        Self {
            trigger: Trigger::Freeze,
            lead_hours: 3,
            quiet_nights: true,
            through: None,
        }
    }
}

impl Reminder {
    pub(crate) fn needs_grid(&self) -> bool {
        self.trigger == Trigger::Gust
    }
    pub(crate) fn check(&mut self, f: &PointForecast, now: DateTime<Utc>) -> Option<String> {
        if self.quiet_nights && !(7..22).contains(&now.with_timezone(&f.timezone?).hour()) {
            return None;
        }
        let lead = now + Duration::hours(self.lead_hours.clamp(1, 24) as i64);
        let mut hours = f.hourly.iter().filter(|p| hour_end(p) > now);
        let first = hours.find(|p| p.start <= lead && self.trigger.matches(p))?;
        let mut end = hour_end(first);
        for p in hours {
            if p.start != end || !self.trigger.matches(p) {
                break;
            }
            end = hour_end(p);
        }
        let seen = self
            .through
            .is_some_and(|until| first.start.timestamp() <= until);
        if seen && self.through.is_some_and(|until| end.timestamp() <= until) {
            return None;
        }
        self.through = Some(end.timestamp());
        (!seen).then(|| {
            format!(
                "{} · {} · {}",
                self.trigger.description(),
                stamp(first.start, f.timezone),
                f.office
            )
        })
    }
}

pub(super) fn reminder_ui(
    ui: &mut egui::Ui,
    rule: &mut Option<Reminder>,
    f: Option<&PointForecast>,
) {
    let mut enabled = rule.is_some();
    if ui
        .checkbox(&mut enabled, "Personal forecast reminder")
        .changed()
    {
        *rule = enabled.then(Reminder::default);
    }
    let Some(rule) = rule else { return };
    ui.horizontal_wrapped(|ui| {
        for trigger in [
            Trigger::Freeze,
            Trigger::Gust,
            Trigger::Heat,
            Trigger::Precip,
        ] {
            if ui
                .selectable_value(&mut rule.trigger, trigger, trigger.label())
                .changed()
            {
                rule.through = None;
            }
        }
    });
    ui.label(rule.trigger.description());
    ui.horizontal_wrapped(|ui| {
        ui.label("Remind me");
        for h in [1, 3, 6, 12] {
            ui.selectable_value(&mut rule.lead_hours, h, format!("{h}h"));
        }
        ui.label("ahead");
    });
    ui.checkbox(
        &mut rule.quiet_nights,
        "Quiet from 10 PM to 7 AM at this place",
    );
    if rule.quiet_nights && f.is_none_or(|f| f.timezone.is_none()) {
        ui.colored_label(GOLD, "Paused until the place’s time zone is available.");
    } else if rule.needs_grid() && f.is_none_or(|f| f.hourly.iter().all(|p| p.gust_mph.is_none())) {
        ui.colored_label(GOLD, "Waiting for hourly gust forecasts.");
    }
    hint(
        ui,
        "In-app while HookEcho is open. Uncheck to cancel. Official alerts are independent.",
    );
}

#[derive(Clone, Copy, Debug)]
struct Limits {
    hours: usize,
    max_f: f32,
    max_gust: u8,
    max_chance: u8,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            hours: 2,
            max_f: 90.,
            max_gust: 25,
            max_chance: 30,
        }
    }
}

impl Limits {
    fn reject(self, periods: &[Period], start: DateTime<Utc>) -> Option<&'static str> {
        for i in 0..self.hours {
            let time = start + Duration::hours(i as i64);
            let Some(p) = periods.iter().find(|p| p.start == time) else {
                return Some("Missing hour");
            };
            if hour_end(p) != time + Duration::hours(1) {
                return Some("Incomplete hour");
            }
            if !p.temp_f.is_finite() {
                return Some("Missing temperature");
            }
            if p.temp_f > self.max_f {
                return Some("Too warm");
            }
            let Some(chance) = p.precip_pct else {
                return Some("Missing precipitation chance");
            };
            if chance > self.max_chance {
                return Some("Precipitation above limit");
            }
            let Some(gust) = p.gust_mph else {
                return Some("Missing gust forecast");
            };
            if !gust.is_finite() || gust > self.max_gust as f32 {
                return Some("Gusts above limit");
            }
        }
        None
    }
}

pub(super) fn planner(
    ui: &mut egui::Ui,
    f: &PointForecast,
    tz: Option<Tz>,
    now: DateTime<Utc>,
    unit: TempUnit,
) {
    let key = ui.make_persistent_id("activity_limits");
    let mut limits = ui.data(|d| d.get_temp::<Limits>(key)).unwrap_or_default();
    ui.label(RichText::new("Find a time").strong().size(18.));
    hint(
        ui,
        "Choose your limits for the next 48 hours. Check warnings before making plans.",
    );
    let mut max = unit.from_c((limits.max_f - 32.) / 1.8).round() as i32;
    ui.add(egui::Slider::new(&mut limits.hours, 1..=8).text("Hours"));
    if ui
        .add(
            egui::Slider::new(
                &mut max,
                if unit == TempUnit::Celsius {
                    -30..=50
                } else {
                    -22..=122
                },
            )
            .text(format!("Max {}", unit.label())),
        )
        .changed()
    {
        limits.max_f = if unit == TempUnit::Celsius {
            max as f32 * 1.8 + 32.
        } else {
            max as f32
        };
    }
    ui.add(egui::Slider::new(&mut limits.max_gust, 5..=80).text("Gusts · mph"));
    ui.add(egui::Slider::new(&mut limits.max_chance, 0..=100).text("Precip · %"));
    ui.data_mut(|d| d.insert_temp(key, limits));
    let mut start = now.duration_trunc(Duration::hours(1)).unwrap_or(now) + Duration::hours(1);
    let mut found = 0;
    let mut rejection = None;
    while found < 2 && start + Duration::hours(limits.hours as i64) <= now + Duration::hours(48) {
        if let Some(reason) = limits.reject(&f.hourly, start) {
            rejection.get_or_insert((start, reason));
            start += Duration::hours(1);
            continue;
        }
        let end = start + Duration::hours(limits.hours as i64);
        ui.label(
            RichText::new(format!("{}   –   {}", stamp(start, tz), stamp(end, tz)))
                .color(glacier::ACCENT)
                .strong(),
        );
        found += 1;
        start = end;
    }
    if found == 0 {
        ui.strong("No complete matching window");
    }
    if let Some((time, reason)) = rejection {
        hint(ui, format!("{} · {reason}", stamp(time, tz)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn periods() -> Vec<Period> {
        let start = "2026-05-12T17:00:00Z".parse::<DateTime<Utc>>().unwrap();
        (0..4)
            .map(|i| Period {
                start: start + Duration::hours(i),
                temp_f: 30.,
                gust_mph: Some(22.),
                precip_pct: Some(12),
                ..Default::default()
            })
            .collect()
    }
    #[test]
    fn planner_rejects_missing_hours_and_unknown_gusts() {
        let mut hours = periods();
        let limits = Limits::default();
        let t = hours[0].start;
        assert_eq!(limits.reject(&hours, t), None);
        hours[1].gust_mph = None;
        assert_eq!(limits.reject(&hours, t), Some("Missing gust forecast"));
        hours.remove(1);
        assert_eq!(limits.reject(&hours, t), Some("Missing hour"));
    }
    #[test]
    fn reminder_honors_place_quiet_hours_lead_time_and_episode_dedup() {
        let mut f = PointForecast {
            hourly: periods(),
            timezone: Some(Tz::America__Chicago),
            ..Default::default()
        };
        let t = f.hourly[0].start;
        let mut r = Reminder::default();
        assert!(r.check(&f, t - Duration::hours(4)).is_none());
        f.timezone = Some(Tz::Pacific__Honolulu);
        assert!(r.check(&f, t - Duration::hours(2)).is_none());
        f.timezone = Some(Tz::America__Chicago);
        assert!(r.check(&f, t - Duration::hours(2)).is_some());
        assert!(r.check(&f, t + Duration::hours(1)).is_none());
    }
}
