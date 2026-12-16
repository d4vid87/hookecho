use super::*;

#[test]
fn only_hail_products_need_model_levels_and_are_excluded_from_archives() {
    use crate::render::FieldLayer as FL;
    for (index, layer) in DERIVED_LAYERS.iter().enumerate() {
        let mask = 1 << index;
        let hail = matches!(layer, FL::HailMehs | FL::HailPosh);
        assert_eq!(mask & DERIVED_HAIL_BITS != 0, hail, "{layer:?}");
        assert_eq!(mask & !DERIVED_HAIL_BITS != 0, !hail, "{layer:?}");
        assert_eq!(ready_derived_mask(mask, false), if hail { 0 } else { mask });
        assert_eq!(ready_derived_mask(mask, true), mask);
        assert_eq!(derived_field_allowed(*layer, false), !hail);
        assert!(derived_field_allowed(*layer, true));
    }
    assert_eq!(ready_derived_mask(DERIVED_HAIL_BITS, false), 0);
    assert_eq!(ready_derived_mask(DERIVED_HAIL_BITS | (1 << 3), false), 1 << 3);
}

#[test]
fn derived_request_can_restart_after_disable_without_accepting_old_results() {
    let mut requests = RequestBook::default();
    let lane = RequestLane::Feed("Derived radar fields");
    let first = requests.start(lane.clone(), 42).unwrap();
    assert!(requests.start(lane.clone(), 42).is_none());
    assert!(requests.cancel(&lane));
    let second = requests.start(lane.clone(), 42).unwrap();
    assert_ne!(first, second);
    assert!(!requests.finish(&lane, first, None, None));
    assert!(requests.finish(&lane, second, None, None));
}

#[test]
fn missing_levels_and_station_changes_drop_cached_zdr_and_bright_band() {
    let old_key: TunedKey = ((0, "KTLX-volume".into(), 12), 0);
    let new_key: TunedKey = ((0, "KFWS-volume".into(), 12), 0);
    let cached = (
        old_key.clone(),
        vec![wxdata::dualpol::ZdrColumnHit {
            lon: -97.0, lat: 35.0, depth_km: 2.0, top_km: 6.0, max_zdr: 3.0,
        }],
        Some(wxdata::dualpol::BrightBand { height_km: 3.0, samples: 20, mean_cc: 0.9 }),
    );
    let mut cache = Some(cached.clone());
    retain_zdr_cache(&mut cache, &old_key, true);
    assert_eq!(cache.as_ref(), Some(&cached));
    retain_zdr_cache(&mut cache, &old_key, false);
    assert!(cache.is_none());
    cache = Some(cached);
    retain_zdr_cache(&mut cache, &new_key, true);
    assert!(cache.is_none());
}

#[test]
fn freezing_replies_keep_their_station_and_refresh_cached_levels() {
    let now = Instant::now();
    let levels = FreezingLevels {
        valid_time: "2026-11-11T12:00:00Z".parse().unwrap(), h0: 3000.0, hm20: 6000.0,
    };
    let mut cache = FreezingLevelCache::default();
    assert_eq!(cache.request("KTLX", now), (None, true));
    assert_eq!(cache.request("KFWS", now), (None, true), "a site switch must bypass the other station's throttle");
    assert!(cache.complete("KTLX", levels));
    assert_eq!(cache.request("KFWS", now), (None, false), "an old station reply cannot populate the active station");
    assert_eq!(cache.request("KTLX", now + Duration::from_secs(899)), (Some(levels), false));
    assert_eq!(cache.request("KTLX", now + Duration::from_secs(900)), (Some(levels), true));
    assert_ne!(OverlaySource::FreezingLevels("KTLX".into(), -97.0, 35.0).lane(),
        OverlaySource::FreezingLevels("KFWS".into(), -97.0, 32.0).lane());
    cache.0.remove("KTLX");
    assert!(!cache.complete("KTLX", levels), "a removed pane's late result stays removed");
}
