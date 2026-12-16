use super::{
    feature_in_box, nearest_alternate_nexrad, sampled_height_warning, warning_is_near_home,
    nearest_warning_part, record_warning_tier, take_warning_notification, warning_events,
    warning_zone_part, GeoFeature,
};
use wxdata::overlay::FeatureKind;

fn poly(x0: f64, y0: f64, x1: f64, y1: f64) -> GeoFeature {
    GeoFeature {
        rings: vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]],
        fill: [0; 4],
        stroke: [0; 4],
        kind: FeatureKind::Warning,
        title: String::new(),
        detail: String::new(),
        alert: None,
    }
}

#[test]
fn cell_warning_cache_reuses_checks_and_refreshes_changed_data() {
    let mut cache = super::CellWarningCache::default();
    let mut features = vec![poly(-98.0, 32.0, -97.0, 33.0)];
    assert!(cache.is_warned(1, &features, 0, -97.5, 32.5));
    assert_eq!(cache.distance_checks, 1);
    for _ in 0..240 {
        assert!(cache.is_warned(1, &features, 0, -97.5, 32.5));
    }
    assert_eq!(cache.distance_checks, 1, "frames and panes reuse membership");
    assert!(cache.is_warned(1, &features, 1, -97.4, 32.5));
    assert!(cache.is_warned(1, &features, 0, -97.5, 32.5));
    assert_eq!(cache.distance_checks, 2, "each cell has a stable cache slot");
    assert!(!cache.is_warned(1, &features, 0, -80.0, 26.0));
    assert_eq!(cache.distance_checks, 2, "moving distant cells skip polygon edges");
    features.clear();
    assert!(!cache.is_warned(2, &features, 0, -97.5, 32.5));
    assert_eq!(cache.positions.len(), 1, "data refresh releases old positions");
    features.push(poly(-81.0, 25.0, -79.0, 27.0));
    assert!(cache.is_warned(3, &features, 0, -80.0, 26.0));
}

#[test]
fn cell_warning_bounds_preserve_near_edges_holes_and_high_latitudes() {
    let mut cache = super::CellWarningCache::default();
    let mut holed = poly(-98.0, 32.0, -97.0, 33.0);
    holed.rings.push(poly(-97.8, 32.2, -97.2, 32.8).rings.remove(0));
    let mut advisory = poly(-85.0, 30.0, -84.0, 31.0);
    advisory.kind = FeatureKind::Advisory;
    let features = vec![holed, poly(170.0, 80.0, 171.0, 81.0), advisory];
    for (lon, lat) in [
        (-98.0, 32.5), (-98.004, 32.5), (-98.01, 32.5),
        (-97.5, 32.5), (-97.799, 32.5), (-97.1, 32.5),
        (169.98, 80.5), (169.9, 80.5), (170.5, 81.004), (170.5, 81.01),
        (-84.5, 30.5),
    ] {
        let expected = features.iter().any(|f| {
            f.kind == FeatureKind::Warning && f.distance_km(lon, lat) < 0.5
        });
        assert_eq!(cache.is_warned(1, &features, 0, lon, lat), expected, "{lon}, {lat}");
    }
}

#[test]
fn multipart_warning_checks_home_zone_and_site_in_either_order() {
    let mut remote = poly(-90.0, 35.0, -89.0, 36.0);
    let mut home = poly(-98.0, 32.0, -97.0, 33.0);
    let mut alert = wxdata::spoken::demo_alert();
    alert.vtec = Some("/O.NEW.KFWD.TO.W.0001.261104T0100Z-261104T0200Z/".into());
    remote.alert = Some(alert.clone());
    home.alert = Some(alert);
    let zone = poly(-97.8, 32.2, -97.6, 32.4).rings.remove(0);
    for features in [vec![remote.clone(), home.clone()], vec![home, remote]] {
        let groups = warning_events(&features);
        assert_eq!(groups.len(), 1);
        let (alert, parts) = &groups[0];
        assert_eq!(parts.len(), 2);
        assert_eq!(nearest_warning_part(parts, -97.5, 32.5).unwrap().1, 0.0);
        assert!(warning_zone_part(parts, &zone).is_some());
        assert!(parts.iter().any(|part| feature_in_box(part, (-99.0, 31.0, -96.0, 34.0))));
        let mut known = std::collections::HashMap::new();
        assert!(record_warning_tier(&mut known, alert));
        assert!(!record_warning_tier(&mut known, alert));
        assert_eq!(known.len(), 1);
    }
}

#[test]
fn con_impact_escalations_notify_once_without_rearming_on_downgrades() {
    let mut known = std::collections::HashMap::new();
    let mut alert = wxdata::spoken::demo_alert();
    alert.headline.clear();
    alert.description.clear();
    alert.damage_threat = None;
    alert.tornado_detection = None;
    alert.vtec = Some("/O.NEW.KFWD.TO.W.0001.261104T0100Z-261104T0200Z/".into());
    // The initial snapshot seeds the highest tier without sending a notification.
    record_warning_tier(&mut known, &alert);
    alert.id.push_str("-continued");
    alert.vtec = Some("/O.CON.KFWD.TO.W.0001.000000T0000Z-261104T0200Z/".into());
    assert!(!record_warning_tier(&mut known, &alert));
    alert.tornado_detection = Some("OBSERVED".into());
    assert!(record_warning_tier(&mut known, &alert));
    assert!(!record_warning_tier(&mut known, &alert));
    alert.headline = "TORNADO EMERGENCY".into();
    alert.damage_threat = Some("CATASTROPHIC".into());
    assert!(record_warning_tier(&mut known, &alert));
    assert!(!record_warning_tier(&mut known, &alert));
    alert.headline.clear();
    alert.damage_threat = None;
    assert!(!record_warning_tier(&mut known, &alert));
    alert.headline = "TORNADO EMERGENCY".into();
    assert!(!record_warning_tier(&mut known, &alert));
    assert_eq!(known.len(), 1);
}

#[test]
fn warning_pulse_survives_cap_updates_without_restarting_and_repeats_on_escalation() {
    use super::{warning_pulse::WarningPulse, Duration, Instant, Utc};
    let at = Utc::now();
    let start = Instant::now();
    let mut tracker = WarningPulse::default();
    let mut feature = poly(-98.0, 32.0, -97.0, 33.0);
    let mut alert = wxdata::spoken::demo_alert();
    alert.event = "Tornado Warning".into();
    alert.headline.clear();
    alert.description.clear();
    alert.damage_threat = None;
    alert.tornado_detection = None;
    alert.expires = Some(at + chrono::Duration::minutes(10));
    alert.sent_at = Some(at + chrono::Duration::seconds(1));
    alert.vtec = Some("/O.NEW.KFWD.TO.W.0001.261104T0100Z-261104T0200Z/".into());
    feature.alert = Some(alert.clone());
    tracker.observe(&[], start, at, false);
    let issued = start + Duration::from_secs(1);
    tracker.observe(&[feature.clone()], issued, at + chrono::Duration::seconds(1), false);
    assert_eq!(tracker.accent(&alert, issued, at), 1.0);
    assert!(tracker.accent(&alert, issued + Duration::from_millis(500), at) < 0.01);
    let continued = issued + Duration::from_secs(1);
    alert.id.push_str("-continued");
    alert.vtec = Some("/O.CON.KFWD.TO.W.0001.000000T0000Z-261104T0200Z/".into());
    feature.alert = Some(alert.clone());
    tracker.observe(&[feature.clone()], continued, at + chrono::Duration::seconds(2), false);
    let crest = tracker.accent(&alert, continued, at);
    assert!((0.6..0.8).contains(&crest), "continuation retains the existing phase");
    let ended = issued + Duration::from_secs(3);
    assert_eq!(tracker.accent(&alert, ended, at), 0.0);
    alert.tornado_detection = Some("OBSERVED".into());
    feature.alert = Some(alert.clone());
    tracker.observe(&[feature], ended, at + chrono::Duration::seconds(4), false);
    assert_eq!(tracker.accent(&alert, ended, at), 1.0);
    assert_eq!(tracker.accent(&alert, ended, alert.expires.unwrap()), 0.0);
    tracker.observe(&[], ended, at + chrono::Duration::seconds(4), false);
    assert_eq!(tracker.accent(&alert, ended, at), 0.0);
}

#[test]
fn warning_pulse_seeds_on_start_and_recovery_and_consumes_reduced_motion_updates() {
    use super::{warning_pulse::WarningPulse, Instant, Utc};
    let at = Utc::now();
    let start = Instant::now();
    let mut tracker = WarningPulse::default();
    let mut feature = poly(-98.0, 32.0, -97.0, 33.0);
    let mut alert = wxdata::spoken::demo_alert();
    alert.event = "Tornado Warning".into();
    alert.headline.clear();
    alert.description.clear();
    alert.damage_threat = None;
    alert.tornado_detection = None;
    alert.expires = None;
    alert.sent_at = Some(at);
    feature.alert = Some(alert.clone());
    tracker.observe(&[feature.clone()], start, at, false);
    assert_eq!(tracker.accent(&alert, start, at), 0.0);
    tracker.quiet_next();
    alert.tornado_detection = Some("OBSERVED".into());
    feature.alert = Some(alert.clone());
    tracker.observe(&[feature.clone()], start, at, false);
    assert_eq!(tracker.accent(&alert, start, at), 0.0);
    alert.headline = "TORNADO EMERGENCY".into();
    feature.alert = Some(alert.clone());
    tracker.observe(&[feature.clone()], start, at, true);
    tracker.observe(&[feature], start, at, false);
    assert_eq!(tracker.accent(&alert, start, at), 0.0);
}

#[test]
fn warning_pulse_ignores_existing_warnings_new_to_the_view() {
    use super::{warning_pulse::WarningPulse, Instant, Utc};
    let at = Utc::now();
    let start = Instant::now();
    let mut tracker = WarningPulse::default();
    let mut feature = poly(-98.0, 32.0, -97.0, 33.0);
    let mut alert = wxdata::spoken::demo_alert();
    alert.event = "Tornado Warning".into();
    alert.expires = None;
    alert.sent_at = Some(at - chrono::Duration::minutes(5));
    alert.vtec = Some("/O.NEW.KFWD.TO.W.0001.261104T0100Z-261104T0200Z/".into());
    feature.alert = Some(alert.clone());
    tracker.observe(&[], start, at, false);
    tracker.observe(&[feature], start, at, false);
    assert_eq!(tracker.accent(&alert, start, at), 0.0);
}

#[test]
fn missing_geometry_does_not_consume_a_recovering_warning() {
    let mut feature = poly(-98.0, 32.0, -97.0, 33.0);
    feature.alert = Some(wxdata::spoken::demo_alert());
    let mut empty = feature.clone();
    empty.rings.clear();
    let mut known = std::collections::HashMap::new();
    for (alert, _) in warning_events(&[empty]) {
        record_warning_tier(&mut known, alert);
    }
    assert!(known.is_empty());
    for (alert, parts) in warning_events(&[feature]) {
        assert_eq!(nearest_warning_part(&parts, -97.5, 32.5).unwrap().1, 0.0);
        assert!(record_warning_tier(&mut known, alert));
    }
    assert_eq!(known.len(), 1);
}

#[test]
fn partial_geometry_recovery_notifies_once_at_the_same_tier() {
    let mut remote = poly(-90.0, 35.0, -89.0, 36.0);
    let mut home = poly(-98.0, 32.0, -97.0, 33.0);
    let mut alert = wxdata::spoken::demo_alert();
    alert.headline.clear();
    alert.description.clear();
    alert.damage_threat = None;
    alert.tornado_detection = None;
    alert.vtec = Some("/O.NEW.KFWD.TO.W.0001.261104T0100Z-261104T0200Z/".into());
    remote.alert = Some(alert.clone());
    home.alert = Some(alert.clone());
    for recovered in [vec![remote.clone(), home.clone()], vec![home.clone(), remote.clone()]] {
        let mut known = std::collections::HashMap::new();
        for (alert, parts) in warning_events(&[remote.clone()]) {
            let relevant = nearest_warning_part(&parts, -97.5, 32.5).unwrap().1 <= 10.0;
            assert!(!take_warning_notification(&mut known, alert, true, relevant));
        }
        assert!(known.is_empty(), "the missing home county must not consume a new event");
        for repeat in [false, true] {
            for (alert, parts) in warning_events(&recovered) {
                let relevant = nearest_warning_part(&parts, -97.5, 32.5).unwrap().1 <= 10.0;
                assert_eq!(take_warning_notification(&mut known, alert, true, relevant), !repeat);
            }
        }
        // The same recovery rule applies when a CON raises an already-known tier.
        let mut escalation = alert.clone();
        escalation.tornado_detection = Some("OBSERVED".into());
        escalation.vtec = Some("/O.CON.KFWD.TO.W.0001.000000T0000Z-261104T0200Z/".into());
        assert!(!take_warning_notification(&mut known, &escalation, true, false));
        assert_eq!(known[&alert.event_key()], 0);
        assert!(take_warning_notification(&mut known, &escalation, true, true));
        assert!(!take_warning_notification(&mut known, &escalation, true, true));
    }
}

#[test]
fn startup_seeds_unmatched_events_without_realerting_after_geometry_recovery() {
    let alert = wxdata::spoken::demo_alert();
    let mut known = std::collections::HashMap::new();
    assert!(!take_warning_notification(&mut known, &alert, false, false));
    assert_eq!(known.len(), 1);
    assert!(!take_warning_notification(&mut known, &alert, true, true));
    let mut new_event = alert.clone();
    new_event.id = "new-rule-only-event".into();
    new_event.vtec = None;
    assert!(take_warning_notification(&mut known, &new_event, true, true),
        "a matching user rule can qualify an otherwise remote event");
    assert!(!take_warning_notification(&mut known, &new_event, true, true));
}

#[test]
fn feature_in_box_overlap() {
    // Box roughly around KFWS (Dallas): lon -97.3, lat 32.6, ±2.25°.
    let bx = (-99.55, 30.35, -95.05, 34.85);
    // A warning polygon overlapping the box.
    assert!(feature_in_box(&poly(-98.0, 32.0, -97.0, 33.0), bx));
    // A warning far away (Mississippi) — no overlap.
    assert!(!feature_in_box(&poly(-90.0, 32.0, -89.0, 33.0), bx));
    // Touching the edge counts as overlap.
    assert!(feature_in_box(&poly(-95.05, 32.0, -94.0, 33.0), bx));
    // Empty geometry never overlaps.
    let mut empty = poly(0.0, 0.0, 0.0, 0.0);
    empty.rings.clear();
    assert!(!feature_in_box(&empty, bx));
}

#[test]
fn spoken_warnings_stop_thirty_miles_from_home() {
    let warning = poly(-97.0, 35.0, -96.9, 35.1);
    assert!(warning_is_near_home(&warning, -97.0, 35.0));
    assert!(!warning_is_near_home(&warning, -97.0, 36.0));
}

#[test]
fn radar_recovery_picks_another_nexrad() {
    let alternate = nearest_alternate_nexrad("KTLX").expect("nearby NEXRAD");
    assert_ne!(alternate, "KTLX");
    assert!(wxdata::sites::is_nexrad(&alternate));
}

#[test]
fn height_fields_warn_outside_the_sampled_beam() {
    let coverage = crate::elevation::BeamCoverage {
        ground_km: 80.0,
        center_km_agl: 2.0,
        bottom_km_agl: 1.5,
        top_km_agl: 2.5,
        blockage: 0.0,
        tilt_deg: 0.5,
    };
    assert!(sampled_height_warning("km AGL", 5.0, coverage, 0.3)
        .unwrap()
        .contains("above"));
    assert!(sampled_height_warning("m MSL", 1_000.0, coverage, 0.3)
        .unwrap()
        .contains("below"));
    assert_eq!(sampled_height_warning("dBZ", 50.0, coverage, 0.3), None);
}

#[test]
fn pane_warnings_follow_their_own_clock_and_share_requests() {
    use super::{ArchiveWarningRequests, DisplayedOverlayFrame};
    use std::num::NonZeroUsize;
    use wxdata::clock::Instant;
    let mut live = poly(-98.0, 32.0, -97.0, 33.0);
    live.title = "live".into();
    let mut historical = poly(-96.0, 32.0, -95.0, 33.0);
    historical.title = "historical".into();
    let live = [live];
    let mut cache = lru::LruCache::new(NonZeroUsize::new(4).unwrap());
    let now = Instant::now();
    let scan = DisplayedOverlayFrame::Scan(42);
    let panes = [DisplayedOverlayFrame::Live, scan, scan];
    let mut requests = ArchiveWarningRequests::default();
    requests.set_wanted(&panes, now);
    assert_eq!(requests.wanted.len(), 1, "linked scans share one request");
    assert_eq!(panes[0].features(&live, &cache)[0].title, "live");
    assert!(panes[1].features(&live, &cache).is_empty());
    cache.put(42, vec![historical]);
    for pane in [2, 0, 1] {
        let expected = if pane == 0 { "live" } else { "historical" };
        assert_eq!(panes[pane].features(&live, &cache)[0].title, expected);
    }
    requests.wanted.get_mut(&0).unwrap().slot = Some(0);
    assert!(requests.set_wanted(&[scan], now).is_empty());
    assert!(requests.set_wanted(&[DisplayedOverlayFrame::Scan(43)], now).is_empty(),
        "playing the next scan within the window keeps the request running");
    let next_window = DisplayedOverlayFrame::Scan(1_843);
    assert!(requests.set_wanted(&[next_window], now + std::time::Duration::from_millis(125)).is_empty(),
        "a quick crossing keeps the preceding window available for rewind");
    assert_eq!(requests.set_wanted(&[next_window], now + std::time::Duration::from_millis(400)), vec![0]);
    assert!(requests.wanted.contains_key(&1_800));
}

#[test]
fn returning_live_holds_the_historical_warning_clock_until_the_new_scan_paints() {
    use super::{Arc, DisplayedOverlayFrame, MapView, Utc, level2};
    use crate::render::mercator::Camera;
    let scan = Arc::new(level2::decode_volume(include_bytes!("../../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
    let mut view = MapView::new(Some("KDMX".into()), Camera::at_lonlat(-93.7, 41.7, 6.0));
    let archive = chrono::DateTime::from_timestamp(1_000, 0).unwrap();
    let live = Utc::now();
    let id = level2::Identifier::new(format!("KDMX{}", live.format("%Y%m%d_%H%M%S")));
    view.custom_product = Some("fixture".into());
    view.timeline.following = false;
    view.show_volume(scan.clone(), "historical".into(), archive);
    assert!(matches!(DisplayedOverlayFrame::warnings(&view), DisplayedOverlayFrame::WaitingForScan));
    view.stage_presentation(1);
    view.acknowledge_presentation(1);
    view.timeline.go_head();
    assert!(matches!(DisplayedOverlayFrame::warnings(&view), DisplayedOverlayFrame::Scan(1_000)));
    view.timeline.append_head(id.clone());
    view.show_volume(scan, id.name().into(), live);
    view.stage_presentation(2);
    view.acknowledge_presentation(1);
    assert!(matches!(DisplayedOverlayFrame::warnings(&view), DisplayedOverlayFrame::Scan(1_000)));
    view.acknowledge_presentation(2);
    assert!(matches!(DisplayedOverlayFrame::warnings(&view), DisplayedOverlayFrame::Live));
    view.timeline.playing = true;
    assert!(matches!(DisplayedOverlayFrame::warnings(&view), DisplayedOverlayFrame::Scan(time)
        if time == live.timestamp()), "a rolling loop follows the painted scan even with the live feed connected");
    view.timeline.playing = false;

    view.timeline.following = false;
    view.acknowledge_presentation(2);
    assert!(!view.presented_as_live(), "pausing without a new paint retires the live marker");
}

#[cfg(feature = "lightweight-viewer")]
#[test]
fn live_loop_warning_clock_survives_new_radar_uploads() {
    use super::{Arc, DisplayedOverlayFrame, MapView, level2};
    use crate::render::mercator::Camera;
    let scan = Arc::new(level2::decode_volume(include_bytes!("../../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
    let mut view = MapView::new(Some("KDMX".into()), Camera::at_lonlat(-93.7, 41.7, 6.0));
    view.custom_product = Some("fixture".into());
    view.timeline.playing = true;
    for seconds in [1_000, 1_300] {
        let time = chrono::DateTime::from_timestamp(seconds, 0).unwrap();
        view.show_volume(scan.clone(), format!("fixture-{seconds}"), time);
        view.timeline.following = true;
        assert!(matches!(DisplayedOverlayFrame::warnings_for_upload(&view, None), DisplayedOverlayFrame::Live));
        view.timeline.following = false;
        assert!(matches!(DisplayedOverlayFrame::warnings_for_upload(&view, None), DisplayedOverlayFrame::Scan(t) if t == seconds));
    }
}

#[test]
fn damage_surveys_hide_previous_data_and_retry_the_current_key() {
    use super::DamageSurveyRequest;
    use std::time::Duration;
    use wxdata::clock::Instant;
    let day = chrono::NaiveDate::from_ymd_opt(2024, 4, 26).unwrap();
    let first = ((-98.0, 32.0, -97.0, 33.0), day);
    let second = (first.0, day.succ_opt().unwrap());
    let now = Instant::now();
    let mut request = DamageSurveyRequest::default();
    request.select(Some(first));
    assert_eq!(request.next(now), Ok(Some(first)));
    request.begin(first);
    request.finish(first);
    assert!(request.shows(Some(first)));
    request.select(Some(second));
    assert!(!request.shows(Some(second)));
    request.begin(second);
    assert_eq!(request.next(now), Ok(None));
    request.fail(now);
    assert_eq!(request.next(now), Err(Duration::from_secs(15)));
    assert_eq!(request.next(now + Duration::from_secs(15)), Ok(Some(second)));
}
