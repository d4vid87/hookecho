//! Retain the latest local warning snapshot across broker reconnects.

use super::CLIENT;
use crate::settings::Marker;
use chrono::{DateTime, Utc};
use rumqttc::{Client, QoS};
use std::sync::{Mutex, OnceLock};
use wxdata::overlay::GeoFeature;

static LOCAL_WARNINGS: OnceLock<Mutex<LocalWarningPublisher>> = OnceLock::new();

struct LocalWarningPublisher {
    topic: String,
    connected: bool,
    latest: Option<(DateTime<Utc>, String)>,
}

impl LocalWarningPublisher {
    /// Feed checks can finish out of order. Only serialize a snapshot that will replace the cache.
    fn replace_if_newer(&mut self, checked_at: DateTime<Utc>, build: impl FnOnce() -> String) -> bool {
        if self.latest.as_ref().is_some_and(|(previous, _)| checked_at <= *previous) {
            return false;
        }
        self.latest = Some((checked_at, build()));
        true
    }

    fn publish_latest(&self, client: &Client) {
        if let Some((_, payload)) = &self.latest {
            if let Err(error) =
                client.try_publish(&self.topic, QoS::AtLeastOnce, true, payload.as_bytes())
            {
                log::debug!("mqtt: publish to {} failed: {error}", self.topic);
            }
        }
    }
}

pub(super) fn init(prefix: &str) {
    let _ = LOCAL_WARNINGS.set(Mutex::new(LocalWarningPublisher {
        topic: format!("{prefix}/local_warnings"),
        connected: false,
        latest: None,
    }));
}

pub(super) fn connected(client: &Client) {
    if let Some(mut warnings) = LOCAL_WARNINGS.get().and_then(|state| state.lock().ok()) {
        warnings.connected = true;
        warnings.publish_latest(client);
    }
}

pub(super) fn disconnected() {
    if let Some(mut warnings) = LOCAL_WARNINGS.get().and_then(|state| state.lock().ok()) {
        warnings.connected = false;
    }
}

fn local_warnings_payload(
    home: Option<&Marker>,
    features: &[GeoFeature],
    checked_at: DateTime<Utc>,
) -> serde_json::Value {
    let mut local = Vec::new();
    if let Some(home) = home {
        for feature in features {
            let Some(alert) = feature.alert.as_ref() else {
                continue;
            };
            let Some(expires) = alert.expires else {
                continue;
            };
            if !alert.nws_inline
                || !matches!(
                    alert.event.as_str(),
                    "Tornado Warning" | "Severe Thunderstorm Warning"
                )
                || expires <= checked_at
                || alert.sent_at.is_some_and(|sent| sent > checked_at)
                || !feature.contains(home.lon, home.lat)
            {
                continue;
            }
            if alert
                .vtec
                .as_deref()
                .and_then(wxdata::vtec::Vtec::parse)
                .is_some_and(|vtec| {
                    matches!(
                        vtec.action,
                        wxdata::vtec::Action::Ended | wxdata::vtec::Action::Upgraded
                    )
                })
            {
                continue;
            }
            local.push((alert, expires));
        }
    }
    local.sort_by_key(|(alert, _)| {
        (
            alert.event != "Tornado Warning",
            std::cmp::Reverse(alert.sent_at),
        )
    });
    let mut seen = std::collections::HashSet::new();
    let warnings: Vec<_> = local
        .into_iter()
        .filter(|(alert, _)| seen.insert(alert.event_key()))
        .map(|(alert, expires)| {
            serde_json::json!({
                "id": alert.id,
                "event": alert.event,
                "area": alert.area,
                "expires_at": expires,
            })
        })
        .collect();
    serde_json::json!({
        "place": home.map(|marker| if marker.name.trim().is_empty() { "Home" } else { &marker.name }),
        "checked_at": checked_at,
        "warnings": warnings,
    })
}

/// Replace the retained desktop state after a successful live alert check. Remember only the
/// latest check while disconnected and preserve its original timestamp when reconnecting.
pub fn publish_local_warnings(
    home: Option<&Marker>,
    features: &[GeoFeature],
    checked_at: DateTime<Utc>,
) {
    let (Some(client), Some(mut publisher)) = (
        CLIENT.get(),
        LOCAL_WARNINGS.get().and_then(|state| state.lock().ok()),
    ) else {
        return;
    };
    let updated = publisher.replace_if_newer(checked_at, || {
        local_warnings_payload(home, features, checked_at).to_string()
    });
    if updated && publisher.connected {
        publisher.publish_latest(client);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_and_duplicate_checks_cannot_replace_the_snapshot_held_for_reconnect() {
        let mut publisher = LocalWarningPublisher {
            topic: "test/local_warnings".into(),
            connected: false,
            latest: None,
        };
        let first: DateTime<Utc> = "2026-12-04T20:00:00Z".parse().unwrap();
        let latest = first + chrono::Duration::minutes(1);
        assert!(publisher.replace_if_newer(first, || "warning".into()));
        assert!(publisher.replace_if_newer(latest, || "all clear".into()));
        for stale in [first, latest] {
            assert!(!publisher.replace_if_newer(stale, || panic!("rebuilt stale snapshot")));
        }
        assert_eq!(publisher.latest, Some((latest, "all clear".into())));
    }

    #[test]
    fn local_warnings_require_an_active_actual_polygon_covering_home() {
        let home: crate::settings::Marker = serde_json::from_value(serde_json::json!({
            "id": "home", "name": "Home", "lon": -97.5, "lat": 35.5, "home": true
        }))
        .unwrap();
        let polygon = serde_json::json!({
            "type": "Polygon", "coordinates": [[[-98, 35], [-97, 35], [-97, 36], [-98, 36], [-98, 35]]]
        });
        let nearby = serde_json::json!({
            "type": "Polygon", "coordinates": [[[-97, 35], [-96, 35], [-96, 36], [-97, 36], [-97, 35]]]
        });
        let feature = |id: &str,
                       event: &str,
                       status: &str,
                       expires: &str,
                       geometry: &serde_json::Value| {
            serde_json::json!({
                "type": "Feature", "geometry": geometry, "properties": {
                    "id": id, "event": event, "status": status, "expires": expires, "areaDesc": "Cleveland County"
                }
            })
        };
        let until = "2026-12-04T21:00:00Z";
        let tornado = feature("live", "Tornado Warning", "Actual", until, &polygon);
        let body = serde_json::json!({ "type": "FeatureCollection", "features": [
            feature("nearby", "Tornado Warning", "Actual", until, &nearby),
            feature("exercise", "Tornado Warning", "Exercise", until, &polygon),
            feature("county", "Tornado Warning", "Actual", until, &serde_json::Value::Null),
            feature("expired", "Tornado Warning", "Actual", "2026-12-04T20:00:00Z", &polygon),
            feature("other", "Tornado Watch", "Actual", until, &polygon),
            feature("severe", "Severe Thunderstorm Warning", "Actual", until, &polygon),
            tornado.clone(), tornado
        ]});
        let features = wxdata::alerts::parse_alerts(&body.to_string()).unwrap();
        let checked_at = "2026-12-04T20:00:00Z".parse().unwrap();
        let payload = local_warnings_payload(Some(&home), &features, checked_at);
        assert_eq!(payload["checked_at"], "2026-12-04T20:00:00Z");
        assert_eq!(payload["place"], "Home");
        assert_eq!(
            payload["warnings"],
            serde_json::json!([
                {"id": "live", "event": "Tornado Warning", "area": "Cleveland County", "expires_at": until},
                {"id": "severe", "event": "Severe Thunderstorm Warning", "area": "Cleveland County", "expires_at": until}
            ])
        );

        let payload = local_warnings_payload(None, &features, checked_at);
        assert_eq!(payload["place"], serde_json::Value::Null);
        assert_eq!(payload["warnings"], serde_json::json!([]));
    }
}
