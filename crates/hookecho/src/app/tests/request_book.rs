use super::{
    field_refresh_secs, overlay_result_error, registered_display_field, retry_once,
    HealthState, OverlayMsg, RequestBook, RequestLane, SourceHealth,
};
use crate::render::FieldLayer;

#[test]
fn failed_sensor_payload_counts_as_feed_failure() {
    let result = Ok(OverlayMsg::Obs("KTLX".into(), Err("station unavailable".into())));
    assert_eq!(overlay_result_error(&result), Some("station unavailable"));
    assert_eq!(overlay_result_error(&Err("network down".into())), Some("network down"));
    assert_eq!(overlay_result_error(&Ok(OverlayMsg::Spotters(Vec::new()))), None);

    let mut book = RequestBook::default();
    let lane = RequestLane::Feed("Nearest station observations");
    let generation = book.start(lane.clone(), 1).unwrap();
    assert!(book.finish(&lane, generation, overlay_result_error(&result), None));
    let health = book.health(&lane);
    assert_eq!(health.state(), HealthState::Failed);
    assert_eq!(health.failures, 1);
    assert_eq!(health.successes, 0);
}

#[test]
fn late_frame_completion_and_phase_updates_follow_the_current_selection() {
    let old = wxdata::level2::Identifier::new("KTLX20130520_000000_V06".into());
    let newest = wxdata::level2::Identifier::new("KTLX20130520_001000_V06".into());
    let mut timeline = crate::timeline::Timeline::default();
    timeline.frames = vec![old.clone(), newest.clone()];
    timeline.following = false;
    assert!(super::frame_result_is_current(&timeline, old.name()));
    timeline.playhead = 1;
    assert!(!super::frame_result_is_current(&timeline, old.name()));
    assert!(super::frame_result_is_current(&timeline, newest.name()));
    timeline.playhead = 2; // forecast tail has no radar request to finish
    assert!(!super::frame_result_is_current(&timeline, newest.name()));
    timeline.frames.clear();
    assert!(!super::frame_result_is_current(&timeline, old.name()));
}

#[test]
fn abi_request_generations_are_independent_between_panes() {
    let mut book = RequestBook::default();
    let a = RequestLane::PaneField(0, FieldLayer::GoesC13);
    let b = RequestLane::PaneField(1, FieldLayer::GoesC13);
    let old_a = book.start(a.clone(), 10).unwrap();
    let current_b = book.start(b.clone(), 20).unwrap();
    let current_a = book.start(a.clone(), 30).unwrap();
    assert!(!book.finish(&a, old_a, None, None));
    assert!(book.finish(&b, current_b, None, None));
    assert!(book.is_current(&a, current_a));
}

#[test]
fn snow_and_ice_forecasts_finish_independently() {
    use wxdata::winter_prob::Kind;
    let snow = super::OverlaySource::WinterProb(1, Kind::Snow).lane();
    let ice = super::OverlaySource::WinterProb(1, Kind::Ice).lane();
    assert_ne!(snow, ice);
    let mut book = RequestBook::default();
    let snow_generation = book.start(snow.clone(), 1).unwrap();
    let ice_generation = book.start(ice.clone(), 2).unwrap();
    assert!(book.finish(&ice, ice_generation, None, None));
    assert!(book.finish(&snow, snow_generation, None, None));
}

#[test]
fn level3_site_changes_invalidate_only_that_panes_request_and_field() {
    let mut book = RequestBook::default();
    let first = super::OverlaySource::L3Grid(0, FieldLayer::Daa, "KTLX".into());
    let second = super::OverlaySource::L3Grid(1, FieldLayer::Daa, "KFWS".into());
    let a = first.lane();
    let b = second.lane();
    assert_ne!(a, b);
    let old_a = book.start(a.clone(), first.identity()).unwrap();
    let current_b = book.start(b.clone(), second.identity()).unwrap();
    let changed = super::OverlaySource::L3Grid(0, FieldLayer::Daa, "KOUN".into());
    let new_a = book.start(a.clone(), changed.identity()).unwrap();
    assert!(!book.finish(&a, old_a, None, None));
    assert!(book.is_current(&a, new_a));
    assert!(book.finish(&b, current_b, None, None));

    let mut state = super::FieldState::default();
    state.select_site(Some("KTLX"));
    state.last_fetch = Some(std::time::Instant::now());
    state.select_site(Some("KTLX"));
    assert!(state.last_fetch.is_some());
    state.select_site(Some("KOUN"));
    assert_eq!(state.requested_site.as_deref(), Some("KOUN"));
    assert!(state.last_fetch.is_none());
}

#[test]
fn only_the_latest_request_in_each_lane_is_current() {
    let mut book = RequestBook::default();
    let cape = RequestLane::Field(FieldLayer::Cape);
    let srh = RequestLane::Field(FieldLayer::Srh);
    let old_cape = book.start(cape.clone(), 1).unwrap();
    let current_srh = book.start(srh.clone(), 1).unwrap();
    let current_cape = book.start(cape.clone(), 2).unwrap();

    // A late success or failure has the same identity check: neither may mutate state.
    assert!(!book.is_current(&cape, old_cape));
    assert!(book.is_current(&cape, current_cape));
    assert!(book.is_current(&srh, current_srh));
    assert!(book.finish(&cape, current_cape, None, None));
    assert!(!book.finish(&cape, old_cape, Some("old failure"), None));
    let health = book.health(&cape);
    assert_eq!(health.state(), HealthState::Fresh);
    assert!(health.error.is_none());
    assert_eq!(book.health(&srh).state(), HealthState::Fetching);
}

#[test]
fn identical_inflight_work_is_joined_but_changed_work_supersedes_it() {
    let mut book = RequestBook::default();
    let lane = RequestLane::Field(FieldLayer::Mrms);
    let first = book.start(lane.clone(), 41).unwrap();
    assert_eq!(book.start(lane.clone(), 41), None);
    let changed = book.start(lane.clone(), 42).unwrap();
    assert_ne!(first, changed);
    assert!(!book.finish(&lane, first, None, None));
    assert!(book.finish(&lane, changed, None, None));
    // Once completed, the same identity may refresh normally.
    assert!(book.start(lane, 42).is_some());
}

#[test]
fn field_health_uses_the_frames_valid_time() {
    let mut book = RequestBook::default();
    let lane = RequestLane::Field(FieldLayer::Mrms);
    let generation = book.start(lane.clone(), 1).unwrap();
    let valid_time = chrono::Utc::now() - chrono::Duration::minutes(10);

    assert!(book.finish(&lane, generation, None, Some(valid_time)));
    let age = book.health(&lane).data_age.unwrap().as_secs();
    assert!((600..=601).contains(&age));
}

#[test]
fn diagnostics_report_counts_without_request_selectors_or_errors() {
    let mut book = RequestBook::default();
    let lane = RequestLane::Feed("test feed");
    let generation = book.start(lane.clone(), 0xdead_beef).unwrap();
    assert!(book.finish(&lane, generation, Some("secret-token"), None));
    let text = serde_json::to_string(&book.diagnostics()).unwrap();
    assert!(text.contains("test feed"));
    assert!(text.contains("failures\":1"));
    assert!(!text.contains("secret-token"));
    assert!(!text.contains("dead"));
}

#[test]
fn abi_discovery_keeps_up_with_mesoscale_frames() {
    assert_eq!(field_refresh_secs(FieldLayer::GoesC13), 60);
    assert_eq!(field_refresh_secs(FieldLayer::GoesCatalog(0)), 60);
}

#[test]
fn regional_mrms_history_publishes_newest_before_a_blocked_older_scan() {
    use futures_util::{FutureExt, StreamExt};
    let keys = vec!["old".to_owned(), "bad".to_owned(), "latest".to_owned()];
    let mut frames = std::pin::pin!(super::mrms_history_frames(keys, None, None, |key| async move {
        match key.as_str() {
            "old" => futures_util::future::pending().await,
            "bad" => Err("unavailable"),
            _ => Ok(key),
        }
    }));
    assert_eq!(frames.next().now_or_never(), Some(Some(Ok("latest".to_owned()))));
    assert_eq!(frames.next().now_or_never(), Some(Some(Err("unavailable"))));
}

#[test]
fn regional_mrms_live_refresh_prioritizes_the_selected_scan() {
    use futures_util::{FutureExt, StreamExt};
    let keys = vec!["old".to_owned(), "selected".to_owned(), "newest".to_owned()];
    let mut frames = std::pin::pin!(super::mrms_history_frames(
        keys, Some("selected"), None, futures_util::future::ready,
    ));
    assert_eq!(frames.next().now_or_never(), Some(Some("selected".to_owned())));
}

#[test]
fn regional_mrms_contiguous_archive_hop_waits_for_the_nearest_scan() {
    use futures_util::{FutureExt, StreamExt};
    let keys = ["20260101-235600", "20260101-235800", "20260102-000000", "20260102-000200", "20260102-000400"]
        .map(|name| format!("MRMS_{name}.grib2.gz"));
    let boundary = wxdata::mrms::key_time(&keys[2]).unwrap();
    for (edge, first, second) in [
        (super::MrmsWindowEdge::After(boundary), &keys[3], &keys[4]),
        (super::MrmsWindowEdge::Before(boundary), &keys[1], &keys[0]),
    ] {
        let (release, slow) = tokio::sync::oneshot::channel();
        let mut slow = Some(slow);
        let mut frames = std::pin::pin!(super::mrms_history_frames(
            keys.to_vec(), None, Some(edge), |key| {
                let wait = (key == *first).then(|| slow.take().unwrap());
                async move {
                    if let Some(wait) = wait { wait.await.unwrap(); }
                    key
                }
            },
        ));
        assert_eq!(frames.next().now_or_never(), None);
        release.send(()).unwrap();
        assert_eq!(frames.next().now_or_never(), Some(Some(first.clone())));
        assert_eq!(frames.next().now_or_never(), Some(Some(second.clone())));
        assert_eq!(frames.next().now_or_never(), Some(None));
    }
}

#[test]
fn regional_mrms_reuses_the_encoded_frame_bytes() {
    let field = wxdata::mrms::MrmsField {
        values: vec![5.0, f32::NAN],
        nx: 2, ny: 1, lon_west: 0.0, lon_east: 2.0, lat_north: 1.0, lat_south: 0.0,
        time: chrono::Utc::now(),
    };
    let upload = super::field_index_upload(&field, |value| value as u8, vec![0; 1024]);
    let repeat = upload.clone();
    assert_eq!(upload.data.as_slice(), [5, 0]);
    assert!(std::sync::Arc::ptr_eq(&upload.data, &repeat.data));
}

#[test]
fn display_pooling_keeps_native_values_and_categorical_classes() {
    let field = wxdata::mrms::MrmsField {
        values: vec![1.0, 100.0, 2.0, 3.0],
        nx: 4,
        ny: 1,
        lon_west: 0.0,
        lon_east: 4.0,
        lat_north: 1.0,
        lat_south: 0.0,
        time: chrono::Utc::now(),
    };
    let frame = |descriptor| {
        wxdata::field::FieldFrame::new(
            descriptor,
            field.clone(),
            wxdata::field::DataStamp {
                source_identity: "fixture".into(),
                issue_time: None,
                run_time: None,
                valid_time: field.time,
                received_time: field.time,
                class: wxdata::field::DataClass::Analysis,
                quality: wxdata::field::QualitySummary::Good,
                available_members: None,
            },
        )
    };

    let continuous = frame(&wxdata::mrms::REFLECTIVITY_DESCRIPTOR);
    assert_eq!(
        registered_display_field(&continuous, 2).unwrap().values,
        [100.0, 3.0]
    );
    assert_eq!(continuous.field().values, [1.0, 100.0, 2.0, 3.0]);
    let categorical = frame(&wxdata::mrms::PRECIP_TYPE_DESCRIPTOR);
    assert_eq!(
        registered_display_field(&categorical, 2).unwrap().values,
        [1.0, 2.0]
    );
    assert!(registered_display_field(&categorical, 4).is_none());
}

#[tokio::test]
async fn transient_reads_retry_once() {
    let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let result = retry_once(std::time::Duration::ZERO, || {
        let attempts = attempts.clone();
        async move {
            if attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                Err("temporary")
            } else {
                Ok(42)
            }
        }
    })
    .await;
    assert_eq!(result, Ok(42));
    assert_eq!(attempts.load(std::sync::atomic::Ordering::Relaxed), 2);
}

#[test]
fn a_field_is_cancelled_only_after_its_last_consumer_leaves() {
    let mut book = RequestBook::default();
    let lane = RequestLane::Field(FieldLayer::Mrms);
    let generation = book.start(lane.clone(), 1).unwrap();
    let (handle, _registration) = futures_util::future::AbortHandle::new_pair();
    book.attach_abort(&lane, generation, handle.clone());
    assert!(book.cancel(&lane));
    assert!(handle.is_aborted());
    assert!(!book.is_current(&lane, generation));
    assert!(!book.cancel(&lane));
}

#[test]
fn only_superseded_derived_grids_are_stopped() {
    let mut book = RequestBook::default();
    let lane = RequestLane::Feed("Derived radar fields");
    let first = book.start(lane.clone(), 1).unwrap();
    let (job, _) = futures_util::future::AbortHandle::new_pair();
    book.attach_abort(&lane, first, job.clone());
    assert!(book.start(lane.clone(), 1).is_none());
    assert!(!job.is_aborted());
    let second = book.start(lane.clone(), 2).unwrap();
    assert!(job.is_aborted());
    assert!(!book.finish(&lane, first, None, None));
    assert!(book.finish(&lane, second, None, None));
}

#[test]
fn health_classifies_every_visible_state() {
    let cadence = std::time::Duration::from_secs(60);
    let health = |
        fetching: bool,
        success: Option<u64>,
        failure: Option<u64>,
        error: Option<String>,
    | SourceHealth {
        source: "test".into(),
        fetching,
        last_attempt: Some(std::time::Duration::from_secs(1)),
        last_success: success.map(std::time::Duration::from_secs),
        data_age: None,
        last_failure: failure.map(std::time::Duration::from_secs),
        error,
        freshness_window: cadence,
        cadence,
        successes: u64::from(success.is_some()),
        failures: u64::from(failure.is_some()),
    };
    assert_eq!(health(true, None, None, None).state(), HealthState::Fetching);
    assert_eq!(health(false, Some(5), None, None).state(), HealthState::Fresh);
    assert_eq!(health(false, Some(61), None, None).state(), HealthState::Stale);
    let mut old_data = health(false, Some(1), None, None);
    old_data.data_age = Some(std::time::Duration::from_secs(61));
    assert_eq!(old_data.state(), HealthState::Stale);
    assert_eq!(
        health(false, Some(20), Some(5), Some("offline".into())).state(),
        HealthState::Failed
    );
    assert_eq!(
        health(false, None, None, None).state(),
        HealthState::Waiting
    );
}

#[test]
fn level3_health_allows_volume_scan_latency_without_slower_polling() {
    let lane = RequestLane::PaneField(1, FieldLayer::Daa);
    assert_eq!(lane.cadence().as_secs(), 120);
    assert_eq!(lane.freshness_window().as_secs(), 720);
    let mut health = RequestBook::default().health(&lane);
    health.last_success = Some(std::time::Duration::from_secs(1));
    health.data_age = Some(std::time::Duration::from_secs(5 * 60));
    assert_eq!(health.state(), HealthState::Fresh);
    health.data_age = Some(std::time::Duration::from_secs(13 * 60));
    assert_eq!(health.state(), HealthState::Stale);
}
