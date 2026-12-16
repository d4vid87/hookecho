use super::*;
use crate::settings::Marker;
use std::collections::{HashMap, HashSet};
use wxdata::overlay::AlertInfo;

#[derive(Default)]
pub(super) struct LocalWarnings {
    pub(super) markers: u64,
    incidents: HashMap<String, Incident>,
    matches: Vec<(usize, usize)>,
}

#[derive(Default)]
struct Incident {
    seen_places: HashSet<String>,
    impact: u8,
    cue: Option<String>,
}

/// Saved place edits invalidate the directory and warning strip, even before another fetch.
pub(super) fn marker_key(markers: &[Marker]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for marker in markers {
        (&marker.id, &marker.name, marker.home, marker.lon.to_bits(), marker.lat.to_bits())
            .hash(&mut hasher);
        marker.alert_radius_mi.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

pub(super) struct LocalWarning<'a> {
    pub(super) alert: &'a AlertInfo,
    pub(super) place: &'a Marker,
    pub(super) cue: Option<&'a str>,
}

fn impact(info: &AlertInfo) -> u8 {
    match info.damage_threat.as_deref() {
        Some("CATASTROPHIC" | "DESTRUCTIVE") => 2,
        Some("CONSIDERABLE") => 1,
        _ => 0,
    }
}

fn eligible(f: &GeoFeature, now: DateTime<Utc>) -> Option<&AlertInfo> {
    f.alert.as_ref().filter(|alert| {
        alert.nws_inline
            && matches!(alert.event.as_str(), "Tornado Warning" | "Severe Thunderstorm Warning")
            && alert.expires.is_some_and(|expiry| expiry > now)
    })
}

impl LocalWarnings {
    /// Seed existing coverage quietly on startup or after editing places. A later refresh cues
    /// each newly covered place and official impact upgrade once for the incident.
    pub(super) fn update(
        &mut self, features: &[GeoFeature], markers: &[Marker], now: DateTime<Utc>, announce: bool,
    ) {
        let key = marker_key(markers);
        let announce = announce && self.markers == key;
        if self.markers != key {
            for incident in self.incidents.values_mut() {
                incident.cue = None;
            }
        }
        self.markers = key;
        let mut active = HashSet::new();
        let mut changes = HashMap::<String, (u8, Option<String>)>::new();
        self.matches.clear();
        for (feature_index, feature) in features.iter().enumerate() {
            let Some(alert) = eligible(feature, now) else { continue };
            let key = alert.event_key();
            active.insert(key.clone());
            for (place_index, marker) in markers.iter().enumerate().filter(|(_, m)| feature.contains(m.lon, m.lat)) {
                self.matches.push((feature_index, place_index));
                let incident = self.incidents.entry(key.clone()).or_default();
                let newly_covered = incident.seen_places.insert(marker.id.clone());
                let change = changes.entry(key.clone()).or_default();
                change.0 = change.0.max(impact(alert));
                if newly_covered && (change.1.is_none() || marker.home) {
                    change.1 = Some(marker.name.clone());
                }
            }
        }
        self.incidents.retain(|key, _| active.contains(key));
        for (key, (level, new_place)) in changes {
            let incident = self.incidents.get_mut(&key).unwrap();
            let upgraded = level > incident.impact && new_place.is_none();
            incident.impact = incident.impact.max(level);
            if announce {
                if let Some(place) = new_place {
                    incident.cue = Some(format!("Now covers {place}"));
                } else if upgraded {
                    incident.cue = Some("Official warning upgraded".into());
                }
            }
        }
    }

    pub(super) fn cue(&self, info: &AlertInfo) -> Option<&str> {
        self.incidents.get(&info.event_key())?.cue.as_deref()
    }

    pub(super) fn acknowledge(&mut self, event: &str) {
        if let Some(incident) = self.incidents.get_mut(event) {
            incident.cue = None;
        }
    }

    pub(super) fn priority<'a>(
        &'a self, features: &'a [GeoFeature], places: &'a [Marker], now: DateTime<Utc>,
    ) -> Option<LocalWarning<'a>> {
        self.matches.iter().filter_map(|&(feature, place)| {
            let alert = eligible(features.get(feature)?, now)?;
            let place = places.get(place)?;
            Some(LocalWarning { alert, place, cue: self.cue(alert) })
        }).max_by_key(|local| (
            impact(local.alert),
            ui::alert_panel::severity_rank(&local.alert.event),
            local.place.home,
            local.alert.sent_at,
        ))
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn update_browser_cue(cue: Option<&str>, event: Option<&str>) {
    let Some(doc) = web_sys::window().and_then(|window| window.document()) else { return };
    let title = event.map_or_else(|| "HookEcho".into(), |event| format!("{event} · HookEcho"));
    if doc.title() != title {
        doc.set_title(&title);
    }
    if let Some(region) = doc.get_element_by_id("hookecho-local-warning") {
        if region.text_content().as_deref() != cue {
            region.set_text_content(cue);
        }
    } else if let (Ok(region), Some(body)) = (doc.create_element("div"), doc.body()) {
        region.set_id("hookecho-local-warning");
        let _ = region.set_attribute("role", "alert");
        let _ = region.set_attribute("style", "position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%)");
        let _ = body.append_child(&region);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_warning_cues_follow_coverage_escals_and_expiry() {
        let now = "2026-12-04T20:00:00Z".parse().unwrap();
        let mut feature = wxdata::alerts::parse_alerts(r#"{
            "type":"Feature","geometry":{"type":"Polygon","coordinates":[[
                [-98,32],[-97,32],[-97,33],[-98,33],[-98,32]
            ]]},
            "properties":{"id":"message-1","event":"Tornado Warning","status":"Actual",
                "expires":"2026-12-04T20:30:00Z","parameters":{"VTEC":["/O.NEW.KFWD.TO.W.0031.261204T1950Z-261204T2030Z/"]}}
        }"#).unwrap().remove(0);
        let markers = [Marker {
            id: "home".into(), name: "Home".into(), home: true,
            lon: -98.1, lat: 32.5, icon: None, alert_radius_mi: 25.0, video_url: String::new(),
        }];
        let mut local = LocalWarnings::default();
        local.update(std::slice::from_ref(&feature), &markers, now, false);
        assert!(local.priority(std::slice::from_ref(&feature), &markers, now).is_none());

        feature.rings[0][0][0] = -98.2;
        feature.rings[0][3][0] = -98.2;
        feature.rings[0][4][0] = -98.2;
        let update = feature.alert.as_mut().unwrap();
        update.id = "message-2".into();
        local.update(std::slice::from_ref(&feature), &markers, now, true);
        let row = local.priority(std::slice::from_ref(&feature), &markers, now).unwrap();
        assert_eq!(row.cue, Some("Now covers Home"));
        local.acknowledge(&row.alert.event_key());
        local.update(std::slice::from_ref(&feature), &markers, now, true);
        assert!(local.cue(feature.alert.as_ref().unwrap()).is_none());
        feature.alert.as_mut().unwrap().damage_threat = Some("CATASTROPHIC".into());
        local.update(std::slice::from_ref(&feature), &markers, now, true);
        assert_eq!(local.cue(feature.alert.as_ref().unwrap()), Some("Official warning upgraded"));

        assert!(local.priority(std::slice::from_ref(&feature), &markers, now + chrono::Duration::minutes(30)).is_none());
        local.update(&[], &markers, now, true);
        assert!(local.cue(feature.alert.as_ref().unwrap()).is_none());
        feature.alert.as_mut().unwrap().nws_inline = false;
        assert!(local.priority(&[feature], &markers, now).is_none());
    }
}
