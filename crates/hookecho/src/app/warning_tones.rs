//! In-app warning audio is scoped to saved places, independent of map and push filters.
use super::{local_alerts, new_warning_sound, program_output, HookEchoApp};
use crate::settings::{AlertSound, Marker, Settings};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use wxdata::overlay::{self, FeatureKind, GeoFeature};

/// Use the same polygon test for the tone, the warning count and the directory.
/// The expanded box only rejects distant polygons. It never establishes a match.
pub(crate) fn warning_in_bounds(
    feature: &GeoFeature,
    bounds: (f64, f64, f64, f64),
    marker: &Marker,
) -> bool {
    feature.kind == FeatureKind::Warning
        && within_radius(
            feature,
            bounds,
            (marker.lon, marker.lat),
            marker.alert_radius_mi,
        )
}

/// Bounding box for provider selection, using the same local projection as distance_km.
pub(super) fn watch_bounds(lon: f64, lat: f64, miles: f64) -> (f64, f64, f64, f64) {
    let dy = miles * crate::geo::KM_PER_MILE / 110.0;
    let dx = dy / lat.to_radians().cos().max(0.01);
    (lon - dx, lat - dy, lon + dx, lat + dy)
}

pub(super) fn within_radius(
    feature: &GeoFeature,
    (west, south, east, north): (f64, f64, f64, f64),
    (lon, lat): (f64, f64),
    miles: f64,
) -> bool {
    if !(-180.0..=180.0).contains(&lon)
        || !(-90.0..=90.0).contains(&lat)
        || !miles.is_finite()
        || miles < 0.0
        || feature.rings.first().is_none_or(|ring| ring.len() < 3)
    {
        return false;
    }
    let (w, s, e, n) = watch_bounds(lon, lat, miles);
    south <= n
        && north >= s
        && overlay::longitude_ranges_overlap(west, east, w, e)
        && feature.distance_km(lon, lat) <= miles * crate::geo::KM_PER_MILE
}

#[derive(Default)]
pub(super) struct WarningTones {
    places: Option<u64>,
    // Keep a warning through missing refreshes, but retire its identity after expiry.
    heard: HashMap<String, (u8, DateTime<Utc>)>,
}

impl WarningTones {
    pub(super) fn quiet_next(&mut self) {
        self.places = None;
    }

    /// Record only matching parts. A distant county with a stronger impact tag
    /// must neither escalate the local sound nor consume a future local warning.
    fn observe(
        &mut self,
        feed: &[GeoFeature],
        markers: &[Marker],
        now: DateTime<Utc>,
        min_tier: u8,
    ) -> Option<(bool, bool)> {
        let mut new = false;
        let mut urgent = false;
        let mut storm = false;
        if markers.is_empty() {
            return None;
        }
        for feature in feed.iter().filter(|f| f.kind == FeatureKind::Warning) {
            let Some(alert) = &feature.alert else {
                continue;
            };
            let Some(expiry) = alert.expires.filter(|t| *t > now) else {
                continue;
            };
            if alert.sent_at.is_some_and(|t| t > now) {
                continue;
            }
            let Some(bounds) = feature.bbox() else {
                continue;
            };
            if !markers
                .iter()
                .any(|m| warning_in_bounds(feature, bounds, m))
            {
                continue;
            }
            let key = if let Some(line) = &alert.vtec {
                use wxdata::vtec::Vtec;
                let Some(vtec) = Vtec::parse(line) else {
                    continue;
                };
                if !vtec.is_active_warning() {
                    continue;
                }
                vtec.event_key()
            } else {
                alert.id.clone()
            };
            if key.is_empty() {
                continue;
            }
            let tier = wxdata::alerts::escalation(alert);
            if let Some((known, until)) = self.heard.get_mut(&key) {
                *until = (*until).max(expiry);
                if tier <= *known {
                    continue;
                }
                *known = tier;
            } else {
                self.heard.insert(key, (tier, expiry));
            }
            if tier < min_tier {
                continue;
            }
            new = true;
            urgent |= tier >= 2;
            storm |= matches!(
                alert.event.as_str(),
                "Tornado Warning" | "Severe Thunderstorm Warning"
            );
        }
        new.then_some((urgent, storm))
    }

    fn refresh(
        &mut self,
        previous: &[GeoFeature],
        feed: &[GeoFeature],
        settings: &Settings,
        now: DateTime<Utc>,
        quiet_hours: bool,
    ) -> Option<(AlertSound, bool)> {
        let markers = &settings.markers;
        let last = self.places.replace(local_alerts::marker_key(markers));
        self.heard.retain(|_, (_, expires)| *expires > now);
        if last.is_some() && last != self.places {
            // A place edit alone must not sound an existing warning, but a new
            // bulletin arriving on that very same refresh should still play.
            self.observe(previous, markers, now, 0);
        }
        let (urgent, storm) = self.observe(feed, markers, now, settings.alert_min_escalation)?;
        // Always remember the baseline and muted updates. Never replay a queue
        // of old warnings when the user unmutes or reconnects.
        if last.is_none()
            || settings.mute_alerts
            || !settings.alert_sound
            || settings.alert_volume <= 0.0
            || (!urgent && quiet_hours)
        {
            return None;
        }
        #[cfg(target_os = "android")]
        if settings.android_vibration_only {
            return None;
        }
        Some((new_warning_sound(settings, urgent, storm), urgent))
    }
}

impl HookEchoApp {
    pub(super) fn update_warning_tones(&mut self, feed: &[GeoFeature], now: DateTime<Utc>) {
        use crate::speech::Priority;
        let quiet = self.in_quiet_hours();
        let Some((sound, urgent)) =
            self.warning_tones
                .refresh(&self.alert_features, feed, &self.settings, now, quiet)
        else {
            return;
        };
        // This is a local live-view cue. Keep it out of archive and program output.
        if self.obs_mode
            || self.embed
            || program_output().is_some()
            || !self.views[self.active].timeline.following
        {
            return;
        }
        crate::platform::haptic(crate::platform::Haptic::Alert);
        crate::speech::announce(
            if urgent {
                Priority::Emergency
            } else {
                Priority::Warning
            },
            Some((sound, self.settings.alert_volume)),
            Vec::new(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;
    use serde_json::json;

    fn place(name: &str, lon: f64, radius: f64) -> Marker {
        serde_json::from_value(json!({
            "id": name, "name": name, "home": name == "Home",
            "lat": 0., "lon": lon, "alert_radius_mi": radius
        }))
        .unwrap()
    }

    fn warning(id: &str, lon: f64, now: DateTime<Utc>) -> GeoFeature {
        GeoFeature {
            rings: vec![vec![
                [lon, -0.1],
                [lon + 0.2, -0.1],
                [lon + 0.2, 0.1],
                [lon, 0.1],
            ]],
            fill: [0; 4],
            stroke: [0; 4],
            kind: FeatureKind::Warning,
            title: "Flood Warning".into(),
            detail: String::new(),
            alert: Some(
                serde_json::from_value(json!({
                    "id":id, "event":"Flood Warning", "headline":"", "area":"",
                    "description":"", "instruction":"", "sent_at": now,
                    "expires": now + TimeDelta::hours(1),
                }))
                .unwrap(),
            ),
        }
    }

    #[test]
    fn each_saved_radius_counts_including_zero_and_overlapping_places() {
        let now = Utc::now();
        let settings = Settings {
            markers: vec![
                place("Home", 0., 0.),
                place("Work", 1., 5.),
                place("Barn", 2., 20.),
                place("Cabin", 2., 10.),
            ],
            ..Settings::default()
        };
        let mut tones = WarningTones::default();
        assert_eq!(tones.refresh(&[], &[], &settings, now, false), None);
        for (id, lon, audible) in [
            ("not home", 0.01, false),
            ("home", -0.1, true),
            ("outside work", 1.08, false),
            ("near work", 1.07, true),
            ("within both", 2.1, true),
            ("barn only", 2.25, true),
            ("outside both", 2.30, false),
            ("remote", -95., false),
        ] {
            let feed = [warning(id, lon, now)];
            assert_eq!(
                tones.refresh(&[], &feed, &settings, now, false),
                audible.then_some((AlertSound::Eas, false)),
                "{id}"
            );
            assert_eq!(tones.refresh(&feed, &feed, &settings, now, false), None);
        }
    }

    #[test]
    fn holes_wrapping_and_invalid_places_use_actual_polygon_distance() {
        let now = Utc::now();
        let mut feature = warning("hole", -0.1, now);
        feature.rings.push(vec![
            [-0.05, -0.05],
            [0.05, -0.05],
            [0.05, 0.05],
            [-0.05, 0.05],
        ]);
        let matches = |f: &GeoFeature, lon, radius| {
            warning_in_bounds(f, f.bbox().unwrap(), &place("Home", lon, radius))
        };
        assert!(!matches(&feature, 0., 2.));
        assert!(matches(&feature, 0., 4.));
        assert!(!matches(&feature, -0.07, -1.));
        assert!(!matches(&feature, 360., 20.));
        assert!(matches(&warning("date line", 179.9, now), -179.95, 0.));
    }

    #[test]
    fn only_active_operational_warnings_at_saved_places_qualify() {
        let now = Utc::now();
        let mut settings = Settings::default();
        let mut tones = WarningTones::default();
        let active = warning("real", 0., now);
        let feed = std::slice::from_ref(&active);
        tones.refresh(&[], &[], &settings, now, false);
        assert_eq!(tones.refresh(&[], feed, &settings, now, false), None);
        settings.markers.push(place("Work", 0., 10.));
        for kind in [
            FeatureKind::Statement,
            FeatureKind::Watch,
            FeatureKind::Advisory,
            FeatureKind::WatchBox,
        ] {
            let mut f = active.clone();
            f.kind = kind;
            assert_eq!(tones.refresh(&[], &[f], &settings, now, false), None);
        }
        for i in 0..7 {
            let mut f = active.clone();
            let a = f.alert.as_mut().unwrap();
            match i {
                0 => a.expires = None,
                1 => a.expires = Some(now),
                2 => a.sent_at = Some(now + TimeDelta::minutes(1)),
                3 => a.vtec = Some("/T.NEW.KOUN.TO.W.0071.261215T2012Z-261215T2045Z/".into()),
                4 => a.vtec = Some("/O.CAN.KOUN.TO.W.0071.261215T2012Z-261215T2045Z/".into()),
                5 => f.rings.clear(),
                _ => f.alert = None,
            }
            assert_eq!(tones.refresh(&[], &[f], &settings, now, false), None);
        }
        assert_eq!(
            tones.refresh(&[], feed, &settings, now, false),
            Some((AlertSound::Eas, false))
        );
    }

    #[test]
    fn multipart_updates_only_escalate_once_and_only_locally() {
        let now = Utc::now();
        let settings = Settings {
            markers: vec![place("Home", 0., 10.)],
            warn_sound: AlertSound::Ding,
            storm_warn_sound: AlertSound::StormChime,
            ..Settings::default()
        };
        let mut tones = WarningTones::default();
        let mut local = warning("one", 0., now);
        let a = local.alert.as_mut().unwrap();
        a.event = "Tornado Warning".into();
        a.vtec = Some("/O.NEW.KOUN.TO.W.0071.261215T2012Z-261215T2045Z/".into());
        let mut remote = local.clone();
        remote.rings = warning("other", 5., now).rings;
        remote.alert.as_mut().unwrap().tornado_detection = Some("OBSERVED".into());
        assert_eq!(
            tones.refresh(&[], &[remote.clone()], &settings, now, false),
            None
        );
        assert_eq!(
            tones.refresh(
                &[],
                &[remote, local.clone(), local.clone()],
                &settings,
                now,
                false
            ),
            Some((AlertSound::StormChime, false))
        );
        let a = local.alert.as_mut().unwrap();
        a.id = "continued".into();
        a.vtec = Some("/O.CON.KOUN.TO.W.0071.000000T0000Z-261215T2045Z/".into());
        assert_eq!(
            tones.refresh(&[], &[local.clone()], &settings, now, false),
            None
        );
        local.alert.as_mut().unwrap().tornado_detection = Some("OBSERVED".into());
        assert_eq!(
            tones.refresh(&[], &[local.clone()], &settings, now, true),
            Some((AlertSound::Eas, true))
        );
        assert_eq!(tones.refresh(&[], &[local], &settings, now, false), None);
    }

    #[test]
    fn startup_reconnect_edits_and_unmuting_do_not_replay_warnings() {
        let now = Utc::now();
        let mut settings = Settings {
            markers: vec![place("Home", 0., 1.)],
            ..Settings::default()
        };
        let mut tones = WarningTones::default();
        let old = [warning("startup", 0., now), warning("near", 0.1, now)];
        assert_eq!(tones.refresh(&[], &old, &settings, now, false), None);
        settings.markers[0].alert_radius_mi = 20.;
        assert_eq!(tones.refresh(&old, &old, &settings, now, false), None);
        tones.quiet_next();
        assert_eq!(
            tones.refresh(&old, &[warning("outage", 0., now)], &settings, now, false),
            None
        );
        for i in 0..5 {
            let feed = [warning(&i.to_string(), 0., now)];
            let mut suppressed = settings.clone();
            match i {
                0 => suppressed.mute_alerts = true,
                1 => suppressed.alert_sound = false,
                2 => suppressed.alert_min_escalation = 1,
                3 => suppressed.alert_volume = 0.,
                _ => (),
            }
            assert_eq!(tones.refresh(&[], &feed, &suppressed, now, i == 4), None);
            assert_eq!(tones.refresh(&feed, &feed, &settings, now, false), None);
        }
        assert_eq!(
            tones.refresh(&[], &[warning("fresh", 0., now)], &settings, now, false),
            Some((AlertSound::Eas, false))
        );
    }
}
