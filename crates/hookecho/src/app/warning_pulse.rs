use super::{record_warning_tier, warning_events};
use chrono::{DateTime, Utc};
use std::{collections::HashMap, time::Duration};
use wxdata::{
    clock::Instant,
    overlay::{AlertInfo, GeoFeature},
    vtec::{Action, Vtec},
};

const LENGTH: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct WarningPulse {
    last_snapshot: Option<DateTime<Utc>>,
    tiers: HashMap<String, u8>,
    active: HashMap<String, Instant>,
}

impl WarningPulse {
    pub(super) fn stop(&mut self) {
        self.active.clear();
    }

    pub(super) fn quiet_next(&mut self) {
        self.last_snapshot = None;
        self.stop();
    }

    pub(super) fn pulse_event(&mut self, key: String, now: Instant) {
        self.active.retain(|_, since| now.duration_since(*since) < LENGTH);
        self.active.insert(key, now);
    }

    pub(super) fn observe(
        &mut self,
        features: &[GeoFeature],
        now: Instant,
        utc: DateTime<Utc>,
        reduced: bool,
    ) {
        let previous = self.last_snapshot.replace(utc);
        let warnings = warning_events(features);
        self.active.retain(|key, since| {
            !reduced
                && now.duration_since(*since) < LENGTH
                && warnings.iter().any(|(alert, _)| alert.event_key() == *key)
        });

        for (alert, _) in warnings {
            if !matches!(
                alert.event.as_str(),
                "Tornado Warning"
                    | "Tornado Emergency"
                    | "Severe Thunderstorm Warning"
                    | "Flash Flood Warning"
                    | "Flash Flood Emergency"
            ) {
                continue;
            }
            let key = alert.event_key();
            let known = self.tiers.contains_key(&key);
            if !record_warning_tier(&mut self.tiers, alert) || reduced {
                continue;
            }
            // A first observation of an old event can follow a coverage or settings change.
            if previous.is_some_and(|previous| known || is_new_issuance(alert, previous, utc)) {
                self.active.insert(key, now);
            }
        }
    }

    pub(super) fn animating(&self, now: Instant) -> bool {
        self.active
            .values()
            .any(|since| now.duration_since(*since) < LENGTH)
    }

    pub(super) fn accent(&self, alert: &AlertInfo, now: Instant, utc: DateTime<Utc>) -> f32 {
        if self.active.is_empty() || alert.expires.is_some_and(|end| utc >= end) {
            return 0.0;
        }
        let Some(since) = self.active.get(&alert.event_key()) else {
            return 0.0;
        };
        let age = now.duration_since(*since);
        if age >= LENGTH {
            return 0.0;
        }
        let seconds = age.as_secs_f32();
        (0.5 + 0.5 * (std::f32::consts::TAU * seconds).cos())
            * (1.0 - seconds / LENGTH.as_secs_f32())
    }
}

fn is_new_issuance(alert: &AlertInfo, since: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    // CAP publication and cached responses can lag the issuance clock across a poll boundary.
    let earliest = since - chrono::TimeDelta::minutes(1);
    alert
        .sent_at
        .is_some_and(|sent| earliest <= sent && sent <= now)
        && match alert.vtec.as_deref().and_then(Vtec::parse) {
            Some(vtec) => vtec.action == Action::New,
            None => alert.references.is_empty(),
        }
}
