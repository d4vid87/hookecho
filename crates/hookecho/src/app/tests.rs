use super::*;
use super::annotations::erase_strokes_at;

mod derived_input;
mod mode_session;
mod quiet_summary;
mod humanize;
mod place_name;
mod follow;
mod warning_scope;
mod tropical_click;
mod field_lut;
#[cfg(not(target_arch = "wasm32"))]
mod date_picker;
mod nowcast;
mod request_book;

#[test]
fn volume3d_late_result_cannot_replace_a_new_product_or_volume_revision() {
    use super::{Arc, Moment, Volume3dJob, Volume3dKey, level2, poll_volume3d};
    let fixture = || Arc::new(level2::decode_volume(
        include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec(),
    ).unwrap());
    let scan = fixture();
    let newer_scan = fixture();
    let key = |scan, moment| Volume3dKey {
        scan: Arc::downgrade(scan),
        site: Some("KDMX".into()),
        moment,
    };
    let requested = key(&newer_scan, Moment::Velocity);
    for expired in [key(&scan, Moment::Velocity), key(&newer_scan, Moment::Reflectivity)] {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut job = Some(Volume3dJob { key: expired, rx });
        assert!(poll_volume3d(&mut job, Some(&requested)).is_none());
        assert!(job.is_some(), "keep one worker job until it finishes");
        tx.send(Err(anyhow::anyhow!("old job completed"))).unwrap();
        assert!(poll_volume3d(&mut job, Some(&requested)).is_none());
        assert!(job.is_none(), "the latest request may start now");
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let mut job = Some(Volume3dJob { key: key(&newer_scan, Moment::Velocity), rx });
    tx.send(Ok(wxdata::volume3d::Volume3d {
        data: vec![42], n: 1, nz: 1, half_km: 150.0, top_km: 18.0, value_min: -64.0, value_max: 64.0,
    })).unwrap();
    assert_eq!(poll_volume3d(&mut job, Some(&requested)).unwrap().unwrap().data, [42]);
}

#[test]
fn xsection_new_transect_then_product_change_discards_incomplete_result() {
    use super::{Arc, Moment, Volume, build_xsection_for_points, level2};
    let id = level2::Identifier::new("KDMX20261019_170000".into());
    let scan = Arc::new(level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
    let mut volume = Volume::new(scan, id.name().into(), id.date_time().unwrap());
    let mut points = vec![[-93.8, 41.7], [-93.6, 41.8]];
    let mut result = build_xsection_for_points(Some(&mut volume), &points, Moment::Reflectivity);
    assert!(result.is_some(), "a complete transect still renders");

    points.clear();
    points.push([-93.7, 41.6]);
    for moment in [Moment::Reflectivity, Moment::Velocity, Moment::CorrelationCoefficient] {
        result = build_xsection_for_points(Some(&mut volume), &points, moment);
        assert!(result.is_none(), "an unfinished transect cannot retain the old image");
    }
    points.push([-93.5, 41.9]);
    result = build_xsection_for_points(Some(&mut volume), &points, Moment::Reflectivity);
    assert!(result.is_some(), "finishing the new transect restores the image");
    result = build_xsection_for_points(None, &points, Moment::Velocity);
    assert!(result.is_none(), "a missing volume must not leave another product's image");
    assert!(build_xsection_for_points(Some(&mut volume), &[], Moment::Reflectivity).is_none());
}

#[tokio::test]
async fn stalled_imagery_catalog_finishes_and_next_refresh_can_succeed() {
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    struct Dropped(Arc<AtomicBool>);
    impl Drop for Dropped {
        fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); }
    }
    let dropped = Arc::new(AtomicBool::new(false));
    let request_dropped = dropped.clone();
    let result = super::timed_imagery_catalog(std::time::Duration::from_millis(10), async move {
        let _guard = Dropped(request_dropped);
        std::future::pending().await
    }).await;
    assert!(result.is_empty(), "a stalled request must finish so the catalog receiver can clear");
    assert!(dropped.load(Ordering::Relaxed), "the timed-out request must be cancelled");

    let frames = vec![chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap()];
    assert_eq!(super::timed_imagery_catalog(
        std::time::Duration::from_secs(1), std::future::ready(frames.clone()),
    ).await, frames, "a later successful refresh still supplies its frames");
}

#[test]
fn explicit_navigation_discards_pending_automatic_source_switch() {
    let ctx = egui::Context::default();
    let source = crate::tiles::BasemapStyle::JmaRadar;
    ctx.data_mut(|data| {
        for pane in 0usize..2 {
            data.insert_temp(egui::Id::new(("worldwide_auto_source", pane)), true);
            data.insert_temp(egui::Id::new(("worldwide_source_candidate", pane)), (source, 1.0f64));
        }
    });
    super::clear_worldwide_auto_source(&ctx, 0);
    ctx.data(|data| {
        assert!(data.get_temp::<bool>(egui::Id::new(("worldwide_auto_source", 0usize))).is_none());
        assert!(data.get_temp::<(crate::tiles::BasemapStyle, f64)>(
            egui::Id::new(("worldwide_source_candidate", 0usize))).is_none());
        assert_eq!(data.get_temp::<bool>(egui::Id::new(("worldwide_auto_source", 1usize))), Some(true),
            "another pane keeps its independently selected automatic mode");
    });
}

#[test]
fn worldwide_view_preserves_camera_and_clears_native_controls_and_requests() {
    let camera = crate::render::mercator::Camera::at_lonlat(139.69, 35.68, 8.0);
    let mut view = crate::view::MapView::new(Some("KTLX".into()), camera);
    view.srv = true;
    view.tilt = 3;
    view.custom_product = Some("old product".into());
    view.fields_on.insert(crate::render::FieldLayer::Mrms);
    view.timeline.playing = true;
    view.head_request.start("KTLX".into());
    super::configure_composite_view(&mut view, crate::tiles::BasemapStyle::JmaRadar);
    assert_eq!(view.camera.center, camera.center);
    assert_eq!(view.camera.zoom, camera.zoom);
    assert!(view.site.is_none() && !view.show_radar && !view.srv);
    assert!(view.fields_on.is_empty() && view.custom_product.is_none());
    assert!(view.head_request.pending_name().is_none());
    assert!(!view.timeline.playing && !view.satellite.follow_radar);
    view.satellite.time = Some(chrono::Utc::now());
    let selected = view.satellite.time;
    view.satellite.bind_source(view.basemap.slug());
    assert_eq!(view.satellite.time, selected, "first catalog fetch preserves an explicit source time");
    assert_eq!(view.basemap, crate::tiles::BasemapStyle::JmaRadar);
    let saved = crate::settings::StartView { site: String::new(), x: camera.center.0, y: camera.center.1, zoom: camera.zoom };
    assert!(super::resumable_start_view(&saved));
    assert!(!super::resumable_start_view(&crate::settings::StartView { x: f64::NAN, ..saved }));
}

#[test]
fn coverage_range_uses_observed_full_gate_depth_per_product() {
    use super::RadarUpload;
    assert!(wxdata::sites::is_nexrad("KFWS"));
    let mut upload = RadarUpload {
        upload_token: 0,
        shared_sweep: None,
        cache_loop: false,
        sector_opacity: None,
        az_bins: 720,
        gate_count: 1824,
        data: Vec::new(),
        data16: None,
        uniform: [0.0; 20],
        lut: Vec::new(),
        precip_flag: Vec::new(),
        world_min: [0.0; 2],
        world_max: [0.0; 2],
        lut_only: false,
    };
    upload.uniform[2] = 2.125;
    upload.uniform[3] = 0.25;
    upload.uniform[5] = 1824.0;
    super::apply_coverage_range(&mut upload, false, true);
    assert_eq!(upload.uniform[5], 912.0);
    upload.gate_count = 1184;
    upload.uniform[5] = 1184.0;
    super::apply_coverage_range(&mut upload, false, true);
    assert_eq!(upload.uniform[5], 912.0);
    upload.uniform[5] = 1184.0;
    super::apply_coverage_range(&mut upload, true, true);
    assert_eq!(upload.uniform[5], 1184.0);
    super::apply_coverage_range(&mut upload, false, false);
    assert_eq!(upload.uniform[5], 1184.0);
}

#[test]
fn manual_storm_track_uses_clicked_horizon_and_edited_motion() {
    let mut track = super::ManualStormTrack::default();
    let origin = [-97.0, 35.0];
    let expected_end = crate::geo::destination_point(origin, 90.0, 30.0 * 1.852);
    track.click(origin);
    assert!(!track.endpoint_set);
    track.click(expected_end);
    assert!(track.endpoint_set);
    assert!((track.speed_kt - 30.0).abs() < 0.1);
    assert!((track.bearing_deg - 90.0).abs() < 0.1);
    let halfway = track.point_at(30).unwrap();
    let (km, _) = crate::geo::great_circle(origin, halfway);
    assert!((km - 15.0 * 1.852).abs() < 0.1);
    track.speed_kt = 40.0;
    let (km, _) = crate::geo::great_circle(origin, track.point_at(60).unwrap());
    assert!((km - 40.0 * 1.852).abs() < 0.1);
    track.click([-98.0, 36.0]);
    assert!(!track.endpoint_set);
    assert_eq!(track.origin, Some([-98.0, 36.0]));
}

#[test]
fn place_lookup_does_not_override_a_later_map_navigation() {
    let camera = crate::render::mercator::Camera::at_lonlat(-97.44, 35.22, 8.0);
    let mut view = crate::view::MapView::new(Some("KTLX".to_owned()), camera);
    let pending = super::GeocodeNavigation {
        request_id: 7,
        view_index: 0,
        camera,
        site: view.site.clone(),
    };
    assert!(pending.still_current(0, &view));
    assert!(!pending.still_current(1, &view), "switching panes supersedes the lookup");
    view.camera.center = crate::render::mercator::lonlat_to_world(-96.0, 36.0);
    assert!(!pending.still_current(0, &view), "panning supersedes the lookup");
    view.camera.center = camera.center;
    view.camera.zoom += 1.0;
    assert!(!pending.still_current(0, &view), "zooming supersedes the lookup");
    view.camera.zoom = camera.zoom;
    view.camera.bearing_deg = 15.0;
    assert!(!pending.still_current(0, &view), "rotating supersedes the lookup");
    view.camera.bearing_deg = camera.bearing_deg;
    view.site = Some("KFWS".to_owned());
    assert!(!pending.still_current(0, &view), "changing radar supersedes the lookup");
}

#[test]
fn hail_swath_size_filters_use_native_mesh_millimetres() {
    let field = wxdata::mrms::MrmsField {
        values: vec![20.0, 25.4, 50.7, 50.8, 76.19, 76.2],
        nx: 6,
        ny: 1,
        lon_west: -100.0,
        lon_east: -99.0,
        lat_north: 40.0,
        lat_south: 39.0,
        time: chrono::Utc::now(),
    };
    use crate::render::FieldLayer::HailSwath;
    let all = super::field_upload_indexed_filtered(HailSwath, &field, 0);
    assert!(all.data.iter().all(|&index| index >= 2));
    let one = super::field_upload_indexed_filtered(HailSwath, &field, 1);
    assert_eq!(one.data[0], 0);
    assert!(one.data[1] >= 2);
    let two = super::field_upload_indexed_filtered(HailSwath, &field, 2);
    assert_eq!(&two.data[..3], &[0, 0, 0]);
    assert!(two.data[3] >= 2);
    let three = super::field_upload_indexed_filtered(HailSwath, &field, 3);
    assert_eq!(&three.data[..5], &[0, 0, 0, 0, 0]);
    assert!(three.data[5] >= 2);
    assert_eq!(field.values[0], 20.0, "display filtering must not rewrite native values");
    let shear = wxdata::mrms::MrmsField { values: vec![-20.0], nx: 1, ..field };
    let unfiltered = super::field_upload_indexed(crate::render::FieldLayer::AzShear, &shear);
    let with_hail_choice = super::field_upload_indexed_filtered(crate::render::FieldLayer::AzShear, &shear, 3);
    assert_eq!(with_hail_choice.data, unfiltered.data, "hail choice cannot hide negative shear");
}

#[test]
fn scan_chime_sounds_once_per_new_volume_and_resets_on_station_change() {
    let mut last = None;
    let time = chrono::Utc::now();
    assert!(!super::notifications::advance_scan_chime(&mut last, "KEAX", time));
    assert!(!super::notifications::advance_scan_chime(&mut last, "KEAX", time));
    assert!(!super::notifications::advance_scan_chime(&mut last, "KEAX", time - chrono::Duration::minutes(1)));
    assert!(super::notifications::advance_scan_chime(&mut last, "KEAX", time + chrono::Duration::minutes(4)));
    assert!(!super::notifications::advance_scan_chime(&mut last, "KFWS", time + chrono::Duration::minutes(6)));
    assert!(!super::notifications::advance_scan_chime(&mut last, "KFWS", time + chrono::Duration::minutes(6)));
    assert!(super::notifications::advance_scan_chime(&mut last, "KFWS", time + chrono::Duration::minutes(10)));
}

#[test]
fn severe_chime_preserves_other_and_emergency_sound_choices() {
    use crate::settings::{AlertSound, Settings};
    let settings = Settings {
        warn_sound: AlertSound::Siren,
        storm_warn_sound: AlertSound::StormChime,
        emergency_sound: AlertSound::Alarm,
        ..Default::default()
    };
    assert_eq!(super::new_warning_sound(&settings, false, true), AlertSound::StormChime);
    assert_eq!(super::new_warning_sound(&settings, false, false), AlertSound::Siren);
    assert_eq!(super::new_warning_sound(&settings, true, true), AlertSound::Alarm);
}

#[test]
fn replaced_chunk_stream_cannot_update_a_pane() {
    let current = (1, "KTLX".to_string(), 8);
    assert!(super::radar_feed::live_update_is_current(Some(&current), 1, "KTLX", 8));
    assert!(!super::radar_feed::live_update_is_current(Some(&current), 1, "KTLX", 7));
    assert!(!super::radar_feed::live_update_is_current(Some(&current), 0, "KTLX", 8));
    assert!(!super::radar_feed::live_update_is_current(Some(&current), 1, "KFWS", 8));
    assert!(!super::radar_feed::live_update_is_current(None, 1, "KTLX", 8));
}

#[test]
fn comparison_gap_uses_observation_times_and_ignores_small_scan_offsets() {
    let at = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    assert_eq!(super::comparison_time_gap(std::iter::empty()), None);
    assert_eq!(super::comparison_time_gap([at].into_iter()), None);
    assert_eq!(super::comparison_time_gap([at, at + chrono::Duration::seconds(120)].into_iter()), None);
    assert_eq!(super::comparison_time_gap([at, at - chrono::Duration::minutes(13)].into_iter()), Some(780));
}

#[test]
fn scan_progress_ring_paints_missing_old_and_new_segments() {
    use wxdata::level2::AzimuthAge;
    let mut ages = [AzimuthAge::Missing; 720];
    ages[0] = AzimuthAge::Older;
    ages[1] = AzimuthAge::Current;
    let ctx = egui::Context::default();
    let output = ctx.run_ui(egui::RawInput::default(), |ui| {
        super::paint_scan_progress(ui.painter(), egui::pos2(40.0, 40.0), &ages);
    });
    assert_eq!(output.shapes.len(), 3);
}

#[test]
fn analyst_presets_use_existing_products_and_reject_unknown_ids() {
    use crate::render::FieldLayer as F;
    let (tornado, fields) = super::analyst_preset(0).unwrap();
    assert_eq!(tornado[1], wxdata::level2::Moment::Velocity);
    assert_eq!(tornado[2], wxdata::level2::Moment::CorrelationCoefficient);
    assert!(fields.iter().all(Option::is_none));
    assert_eq!(super::analyst_preset(1).unwrap().1[0], Some(F::Mesh));
    assert_eq!(super::analyst_preset(2).unwrap().1[0], Some(F::RtmaDewpoint2m));
    assert_eq!(super::analyst_preset(3).unwrap().1[0], Some(F::Hrrr));
    assert!(super::analyst_preset(4).is_none());
}

#[test]
fn selected_radar_pill_clears_bottom_playback_bar() {
    let map = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 870.0));
    let site = egui::pos2(666.0, 771.0);
    let pill = super::radar_site_pill(site, map, true);
    assert!(pill.bottom() < map.bottom() - 110.0);
    assert!(super::radar_site_pill(site, map, false).contains(site + egui::vec2(20.0, 0.0)));
}

#[test]
fn fine_line_site_focus_keeps_the_status_dot_and_omits_the_locator_over_a_scan_edge() {
    let site = egui::pos2(200.0, 200.0);
    let target = super::radar_site_pill(site, egui::Rect::EVERYTHING, true);
    let status = egui::Color32::from_rgb(211, 65, 75);
    for locator in [true, false] {
        let ctx = egui::Context::default();
        let draw = ctx.run_ui(Default::default(), |ui| {
            super::paint_radar_site_focus(ui.painter(), site, "KFWS", target, status, locator);
        });
        let circles: Vec<_> = draw.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Circle(circle) => Some(circle), _ => None,
        }).collect();
        assert_eq!(circles.iter().filter(|c| c.radius == 83.0).count(), if locator { 2 } else { 0 });
        assert!(circles.iter().any(|c| c.radius == 11.0 && c.center == site));
        assert!(circles.iter().any(|c| c.fill == status && c.center == site));
        assert!(draw.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(badge) if target.contains_rect(badge.rect) && badge.rect.width() < target.width())));
    }
}

#[test]
fn area_histogram_is_non_color_and_preserves_all_bins() {
    let text = super::histogram_text(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(text.chars().count(), 16);
    assert!(text.contains('█'));
}

#[test]
fn snowfall_alignment_covers_its_six_hour_issue_cadence() {
    assert_eq!(
        super::field_time_tolerance(crate::render::FieldLayer::SnowAnalysis),
        chrono::Duration::hours(7)
    );
}

#[test]
fn mrms_refreshes_before_expiry_and_backs_off_on_missing_data() {
    use crate::render::FieldLayer::{Mrms, Mesh};
    let now = chrono::Utc::now();
    let older = Some(now - chrono::Duration::minutes(3));
    let fresh = Some(now - chrono::Duration::minutes(1));
    assert!(super::feed_schedule::mrms_refresh_due(Mrms, 60, older, now));
    assert!(!super::feed_schedule::mrms_refresh_due(Mrms, 60, fresh, now));
    assert!(super::feed_schedule::mrms_refresh_due(Mrms, 120, fresh, now));
    assert!(!super::feed_schedule::mrms_refresh_due(Mrms, 10, older, now));
    assert!(!super::feed_schedule::mrms_refresh_due(Mrms, 10, None, now));
    assert!(super::feed_schedule::mrms_refresh_due(Mrms, 60, None, now));
    assert!(!super::feed_schedule::mrms_refresh_due(Mesh, 60, older, now));
}

#[test]
fn live_mrms_uses_current_time_when_the_radar_scan_lags() {
    use wxdata::timecoord::{align, TimePolicy, TimedFrame};
    let now = chrono::Utc::now();
    let old_scan = now - chrono::Duration::minutes(10);
    let mosaic = TimedFrame { valid: now - chrono::Duration::minutes(2), value: () };
    let tolerance = super::field_time_tolerance(crate::render::FieldLayer::Mrms);
    let live = super::mrms_reference_time(true, Some(old_scan), now).unwrap();
    assert!(align(&[mosaic], live, TimePolicy::NearestPast, tolerance).is_some());
    let archive = super::mrms_reference_time(false, Some(old_scan), now).unwrap();
    assert!(align(&[mosaic], archive, TimePolicy::NearestPast, tolerance).is_none());
    assert_eq!(super::mrms_reference_time(true, None, now), Some(now));
}

#[test]
fn live_mrms_accepts_only_near_future_posted_times() {
    use wxdata::timecoord::{align, TimePolicy, TimedFrame};
    let now = chrono::Utc::now();
    let tolerance = super::field_time_tolerance(crate::render::FieldLayer::MrmsCatalog(0));
    let near = now + chrono::Duration::minutes(1);
    let far = now + tolerance + chrono::Duration::seconds(1);
    let near_reference = super::accept_near_future_mrms_time(now, near, tolerance);
    let far_reference = super::accept_near_future_mrms_time(now, far, tolerance);
    assert!(align(&[TimedFrame { valid: near, value: () }], near_reference, TimePolicy::NearestPast, tolerance).is_some());
    assert!(align(&[TimedFrame { valid: far, value: () }], far_reference, TimePolicy::NearestPast, tolerance).is_none());
}

#[test]
fn live_hail_swath_allows_short_posting_delay_but_not_stale_data() {
    use wxdata::timecoord::{align, TimePolicy, TimedFrame};
    let now = chrono::Utc::now();
    let tolerance = super::field_time_tolerance(crate::render::FieldLayer::HailSwath);
    assert_eq!(tolerance, chrono::Duration::minutes(30));
    let live = super::mrms_reference_time(true, Some(now - chrono::Duration::hours(2)), now).unwrap();
    let recent = TimedFrame { valid: now - chrono::Duration::minutes(17), value: () };
    let stale = TimedFrame { valid: now - chrono::Duration::minutes(31), value: () };
    assert!(align(&[recent], live, TimePolicy::NearestPast, tolerance).is_some());
    assert!(align(&[stale], live, TimePolicy::NearestPast, tolerance).is_none());
}

#[test]
fn storm_labels_show_only_the_strongest_indicator() {
    let cell = wxdata::level3::Cell {
        id: "A1".into(),
        tvs: Some("TVS".into()),
        meso: Some("MESO".into()),
        hail_in: Some(2.0),
        max_dbz: Some(65.0),
        ..Default::default()
    };
    assert_eq!(super::cell_glance_label(&cell), "A1  TVS");
    assert_eq!(super::cell_label_dbz(&cell), None);
    assert_eq!(super::cell_strength(&cell), 50_000);
    let plain = wxdata::level3::Cell { tvs: None, meso: None, hail_in: None, ..cell };
    assert_eq!(super::cell_label_dbz(&plain), Some(65.0));
    let hail = wxdata::level3::Cell { hail_in: Some(0.5), ..plain };
    assert_eq!(super::cell_label_dbz(&hail), Some(65.0));
    assert_eq!(super::cell_strength_label_size(hail.hail_in).y, 43.0);
}


#[test]
fn menu_wheel_and_pinch_do_not_interrupt_the_map() {
    let menu = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(300.0, 400.0));
    for (pos, blocked) in [(menu.center(), true), (egui::pos2(600.0, 300.0), false)] {
        for event in [
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, phase: egui::TouchPhase::Move,
                delta: egui::vec2(0.0, -100.0), modifiers: egui::Modifiers::default() },
            egui::Event::Zoom(1.2),
        ] {
            let ctx = egui::Context::default();
            let raw = egui::RawInput {
                events: vec![egui::Event::PointerMoved(pos), event],
                ..Default::default()
            };
            let _ = ctx.run_ui(raw, |ui| {
                assert!(ui.input(super::pane_input::map_gesture_live));
                assert_eq!(super::map_input_at(ui.ctx(), pos, &[menu]), !blocked);
                let moving_map = super::map_gesture_on_map(ui.ctx(), &[menu]);
                assert_eq!(moving_map, !blocked);
                assert_eq!(super::should_advance_timeline(false, moving_map), blocked,
                    "menu input must not pause radar playback");
            });
        }
    }
    // Popups/windows are also occluders, without needing a menu rectangle.
    let ctx = egui::Context::default();
    for _ in 0..3 {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::Area::new(egui::Id::new("settings_popup"))
                .fixed_pos(menu.min).show(ui.ctx(), |ui| { ui.allocate_space(menu.size()); });
        });
    }
    assert!(!super::map_input_at(&ctx, menu.center(), &[]));
}

#[test]
fn drag_pause_follows_its_origin_across_floating_controls() {
    let menu = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(300.0, 400.0));
    let map = egui::pos2(600.0, 300.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(egui::RawInput {
        events: vec![button(map, true)],
        ..Default::default()
    }, |ui| assert!(super::map_gesture_on_map(ui.ctx(), &[menu])));
    let _ = ctx.run_ui(egui::RawInput {
        events: vec![egui::Event::PointerMoved(menu.center())],
        ..Default::default()
    }, |ui| assert!(super::map_gesture_on_map(ui.ctx(), &[menu]), "a map drag stays paused across a control"));
    let _ = ctx.run_ui(egui::RawInput {
        events: vec![button(menu.center(), false), button(menu.center(), true)],
        ..Default::default()
    }, |ui| assert!(!super::map_gesture_on_map(ui.ctx(), &[menu])));
    let _ = ctx.run_ui(egui::RawInput {
        events: vec![egui::Event::PointerMoved(map)],
        ..Default::default()
    }, |ui| assert!(!super::map_gesture_on_map(ui.ctx(), &[menu]), "a control drag stays outside the map"));
}

#[test]
fn wheel_and_trackpad_zoom_count_as_live_gestures() {
    let mut input = egui::InputState::default();
    assert!(!super::pane_input::map_gesture_live(&input));
    input.smooth_scroll_delta = egui::vec2(0.0, 0.25);
    assert!(!super::pane_input::map_gesture_live(&input), "a smoothed wheel tail is not direct input");
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        events: vec![egui::Event::Zoom(1.1)],
        ..Default::default()
    };
    let _ = ctx.run_ui(raw, |ui| {
        assert!(ui.input(super::pane_input::map_gesture_live), "trackpad pinch without a button");
    });
}

#[test]
fn map_scroll_applies_units_and_preserves_modifier_behavior() {
    use crate::{render::mercator::Camera, view::MapView};
    use egui::{Event, Modifiers, MouseWheelUnit};
    let mut input = egui::InputState::default();
    let wheel = |unit, delta, modifiers| Event::MouseWheel { unit, delta, modifiers, phase: egui::TouchPhase::Move };
    input.raw.events = vec![
        wheel(MouseWheelUnit::Line, egui::vec2(0.0, 3.0), Modifiers::NONE),
        wheel(MouseWheelUnit::Point, egui::vec2(0.0, 120.0), Modifiers::NONE),
        wheel(MouseWheelUnit::Point, egui::vec2(0.0, 99.0), Modifiers::CTRL),
        wheel(MouseWheelUnit::Line, egui::vec2(1.0, 2.0), Modifiers::SHIFT),
    ];
    let vp = (1000.0, 800.0);
    let cursor = (500.0, 400.0);
    let mut view = MapView::new(None, Camera::at_lonlat(-97.0, 35.0, 7.0));
    let center = view.camera.center;
    assert_eq!(super::pane_input::apply_map_scroll(&input, 40.0, &mut view, cursor, vp, true), (true, true));
    assert!((view.camera.zoom - 7.0 - 2.0 * 0.333991).abs() < 1e-5);
    let pan = (center.0 - view.camera.center.0) / view.camera.world_per_pixel();
    assert!((pan - 120.0).abs() < 1e-6, "shift wheel pans without adding zoom");
    assert_eq!(view.camera.center.1, center.1);
    input.raw.events = vec![
        wheel(MouseWheelUnit::Point, egui::vec2(0.0, 120.0), Modifiers { command: true, ..Modifiers::NONE }),
    ];
    assert_eq!(super::pane_input::apply_map_scroll(&input, 40.0, &mut view, cursor, vp, true), (false, false));
}

#[test]
fn wheel_bursts_keep_their_full_zoom_across_frame_groupings() {
    use crate::{render::mercator::Camera, view::MapView};
    use egui::{Event, Modifiers, MouseWheelUnit};

    let vp = (1000.0, 800.0);
    let cursor = (675.0, 300.0);
    let settle = |unit, delta, batch: usize, hz: f32, reduced| {
        let mut view = MapView::new(None, Camera::at_lonlat(-97.0, 35.0, 7.0));
        let mut input = egui::InputState::default();
        let mut elapsed = 0.0;
        for count in (0..12).step_by(batch) {
            input.time = elapsed;
            input.raw.events = vec![Event::MouseWheel {
                unit, delta: egui::vec2(0.0, delta), modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            }; batch.min(12 - count)];
            assert_eq!(super::pane_input::apply_map_scroll(&input, 40.0, &mut view, cursor, vp, reduced), (true, false));
            view.camera_motion.advance(&mut view.camera, 1.0 / hz, vp, reduced);
            elapsed += 1.0 / hz as f64;
        }
        for _ in 0..hz as usize {
            view.camera_motion.advance(&mut view.camera, 1.0 / hz, vp, reduced);
        }
        view.camera
    };
    for (unit, delta) in [(MouseWheelUnit::Line, 3.0), (MouseWheelUnit::Point, 12.0)] {
        let separate = settle(unit, delta, 1, 120.0, false);
        for (batch, hz) in [(2, 60.0), (2, 1000.0 / 17.0), (4, 30.0), (12, 30.0)] {
            for reduced in [false, true] {
                let grouped = settle(unit, delta, batch, hz, reduced);
                assert!((grouped.zoom - separate.zoom).abs() < 1e-4,
                    "{unit:?} {batch} events at {hz} Hz: {} vs {}", grouped.zoom, separate.zoom);
                assert!((grouped.center.0 - separate.center.0).abs() < 1e-8);
                assert!((grouped.center.1 - separate.center.1).abs() < 1e-8);
            }
        }
    }
}

/// New geometry appears when it lands; a zoom-bucket crossing waits for the finger to lift,
/// so a pinch across three buckets tessellates once instead of three times.
#[test]
fn a_pinch_defers_the_retessellation_but_new_geometry_never_waits() {
    use super::should_retess;
    assert!(
        should_retess(false, false, true),
        "quiet: rebuild on a bucket change"
    );
    assert!(!should_retess(true, false, true), "mid-gesture: wait");
    assert!(
        should_retess(true, true, true),
        "new geometry mid-gesture is data arriving, not the camera moving"
    );
    assert!(!should_retess(true, false, false));
    assert!(
        !should_retess(false, false, false),
        "nothing changed, nothing to do"
    );
}

#[test]
fn playback_waits_for_downloads_and_live_gestures() {
    use super::should_advance_timeline;
    assert!(should_advance_timeline(false, false));
    assert!(!should_advance_timeline(true, false));
    assert!(!should_advance_timeline(false, true));
}

#[test]
fn linked_playback_requires_the_requested_sweep_to_be_painted() {
    use super::{Arc, level2, Moment};
    let camera = crate::render::mercator::Camera::at_lonlat(-93.72, 41.73, 6.0);
    let mut view = crate::view::MapView::new(Some("KDMX".into()), camera);
    let id = level2::Identifier::new("KDMX20261019_170000".into());
    let time = id.date_time().unwrap();
    view.timeline.frames = vec![id.clone()];
    let scan = Arc::new(level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
    view.volume = Some(crate::view::Volume::new(scan, id.name().into(), time));
    let shown = (id.name().into(), Moment::Reflectivity, 0, None, false, None, false, None, None, None, false);
    assert!(!super::linked_pane_presented(&view, None, 1, 1, Some(120)));
    assert!(!super::linked_pane_presented(&view, Some(&shown), 2, 1, Some(120)), "upload is not presentation");
    assert!(!super::linked_pane_presented(&view, Some(&shown), 0, 0, Some(120)));
    assert!(super::linked_pane_presented(&view, Some(&shown), 2, 2, Some(120)));
    view.timeline.alignment_target = Some(time + chrono::Duration::seconds(121));
    assert!(!super::linked_pane_presented(&view, Some(&shown), 2, 2, Some(120)));
    view.timeline.alignment_target = None;
    view.tilt = 1;
    assert!(!super::linked_pane_presented(&view, Some(&shown), 2, 2, Some(120)));
    view.tilt = 0;
    view.moment = Moment::Velocity;
    assert!(!super::radar_frame_painted(&view, Some(&shown), 2, 2), "export waits for the requested moment");
    view.moment = Moment::Reflectivity;
    view.timeline.frames[0] = level2::Identifier::new("KDMX20261019_170600".into());
    assert!(!super::linked_pane_presented(&view, Some(&shown), 2, 2, Some(120)), "retained old frame cannot release the barrier");

    view.timeline.frames.clear();
    let status = wxdata::live::ScanStatus {
        provider: "test", volume_start_ms: Some(time.timestamp_millis()), vcp: 212,
        chunk_key: None, chunk_last_modified_ms: None, cuts_received: 1, cuts_expected: 14,
        radials_received: 1, current_elevation_deg: Some(0.5), latency: std::time::Duration::ZERO,
        oldest_radial_age: None, sails_cuts: 0, mrle_cuts: 0, retries: 0, stream_active: true,
    };
    let scan = view.volume.as_ref().unwrap().scan.clone();
    assert!(view.receive_live(wxdata::live::Update { name: "20261019-170000-003-I".into(),
        time: super::newest_radial_time(&scan).unwrap(), scan, changed: vec![0.5], status }));
    // The live snapshot has the same scan here; install its chunk identity explicitly.
    let head = view.live_head.as_ref().unwrap();
    view.volume.as_mut().unwrap().name = head.name.clone();
    let mut live_shown = shown.clone();
    live_shown.0 = head.name.clone();
    view.timeline.playing = true;
    assert!(super::linked_pane_presented(&view, Some(&live_shown), 3, 3, Some(120)));
    assert_eq!(view.linked_requested_time(), view.displayed_time(), "live slot uses the selected sweep clock");
    let head = view.live_head.as_ref().unwrap();
    let pending = wxdata::live::Update { name: head.name.clone(), time: head.time,
        scan: Arc::new(head.scan.as_ref().clone()), changed: vec![0.5], status: head.status.clone() };
    assert!(view.receive_live(pending));
    assert!(!super::linked_pane_presented(&view, Some(&live_shown), 3, 3, Some(120)), "a newly buffered revision has not been painted");
    view.show_radar = false;
    assert!(super::linked_pane_presented(&view, None, 0, 0, Some(120)), "hidden radar does not block playback");
}

#[test]
fn completed_archive_advances_same_volume_after_live_stream_stops() {
    let scan = level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap();
    let completed = super::newest_radial_time(&scan).unwrap();
    let volume_start = completed - chrono::Duration::minutes(5);
    let partial = completed - chrono::Duration::minutes(2);
    let mut recovery = crate::view::FeedRecovery::default();
    recovery.live_received(partial);
    assert!(volume_start < partial, "an archive key alone would be rejected after the partial");
    let decision = recovery.observe(level2::Level2Provider::S3, true,
        super::newest_radial_time(&scan), Some(partial), completed, Instant::now());
    assert!(decision.accept && !decision.retry && !decision.switched);
    assert!(!recovery.observe(level2::Level2Provider::S3, true, Some(partial),
        Some(completed), completed, Instant::now()).accept, "older acquisition still cannot rewind the completed scan");
}

#[test]
fn linked_playback_waits_for_presentation_but_times_out_per_frame() {
    let now = Instant::now();
    let mut waiting = None;
    assert!(super::wait_for_linked_presentation(&mut waiting, "frame1".into(), false, now));
    assert!(super::wait_for_linked_presentation(&mut waiting, "frame1".into(), false, now + std::time::Duration::from_secs(7)));
    assert!(!super::wait_for_linked_presentation(&mut waiting, "frame1".into(), false, now + std::time::Duration::from_secs(8)));
    assert!(super::wait_for_linked_presentation(&mut waiting, "frame2".into(), false, now + std::time::Duration::from_secs(9)));
    assert!(!super::wait_for_linked_presentation(&mut waiting, "frame2".into(), true, now + std::time::Duration::from_secs(10)));
    assert!(waiting.is_none());
}

#[test]
fn web_autoplay_uses_only_a_consecutive_cached_tail() {
    let frames: Vec<_> = (0..4)
        .map(|i| wxdata::level2::Identifier::new(format!("KTLX20261001_170{i}00")))
        .collect();
    assert_eq!(super::cached_loop_tail(&frames, 4, |name| name.ends_with("170000") || name.ends_with("170300")), 1);
    assert_eq!(super::cached_loop_tail(&frames, 4, |name| name.ends_with("170200") || name.ends_with("170300")), 2);
    assert_eq!(super::cached_loop_tail(&frames, 4, |_| true), 4);
}

#[test]
fn lightweight_autoplay_waits_only_for_the_listed_tail_and_first_paint() {
    use super::lightweight_autoplay_ready as ready;
    assert!(ready(4, 14, 4, true));
    assert!(ready(4, 4, 14, true));
    assert!(!ready(3, 14, 4, true));
    assert!(!ready(4, 14, 4, false));
    assert!(!ready(1, 14, 1, true));
    assert!(!ready(1, 1, 14, true));
}

#[test]
fn android_can_replay_large_volumes_and_hold_both_base_products() {
    let phone = super::RadarLimits::android(11_000);
    // KFWS Level II, measured on the S24 Ultra. Leave space for the head and in-flight volume.
    let scan = 48_319_200;
    let window = phone.live_window(scan);
    assert!(window >= 2, "a one-frame loop cannot move");
    assert!((window + 2) * scan <= phone.payload_bytes);
    assert!(phone.cache_scans >= 2 * phone.live_window(1_324_800) + 2);
    assert!(super::RadarLimits::android(2_048).payload_bytes <= 96 * 1024 * 1024);
    assert!(super::RadarLimits::android(0).payload_bytes <= 96 * 1024 * 1024);
}

#[test]
fn web_loop_limit_tracks_scan_payload_without_exceeding_budget() {
    let mib = 1024 * 1024;
    let budget = 192 * mib;
    assert_eq!(super::web_loop_window_for_bytes(0, budget), 6);
    assert_eq!(super::web_loop_window_for_bytes(8 * mib, budget), 22);
    assert_eq!(super::web_loop_window_for_bytes(mib / 2, budget), 250);
    assert_eq!(super::web_loop_window_for_bytes(30 * mib, budget), 4);
    assert_eq!(super::web_loop_window_for_bytes(64 * mib, budget), 1);
}

#[test]
fn family_hub_bounds_the_live_window_even_with_a_large_saved_browser_budget() {
    let mib = 1024 * 1024;
    let hub = super::RadarLimits::web(768, true);
    assert_eq!(hub.live_window(0), 4, "bound the first listing before measuring a scan");
    assert_eq!(hub.live_window(mib / 2), 4, "small Level III frames still have a count limit");
    assert_eq!(hub.live_window(30 * mib), 2, "leave room for the live head and a scan in flight");
    assert_eq!(hub.live_window(64 * mib), 1, "a large volume can still be displayed");
    assert!(hub.cache_scans >= hub.live_window(0) + 2);
    assert_eq!(hub.prefetch, 1);

    let browser = super::RadarLimits::web(768, false);
    assert_eq!(browser.live_window(30 * mib), 23);
    assert_eq!(browser.live_window(mib / 2), 250);
    assert_eq!(browser.prefetch, 2);
}

#[test]
fn larger_browser_budgets_allow_longer_loops() {
    let mib = 1024 * 1024;
    assert_eq!(super::web_loop_window_for_bytes(30 * mib, 384 * mib), 10);
    assert_eq!(super::web_loop_window_for_bytes(30 * mib, 768 * mib), 23);
    assert_eq!(super::web_loop_window_for_bytes(64 * mib, 768 * mib), 10);
}

#[test]
fn shared_heads_require_a_fresh_complete_scan_from_the_same_live_station() {
    use super::{Arc, level2, Utc, Instant};
    use crate::view::{MapView, Volume};
    let camera = crate::render::mercator::Camera::at_lonlat(-93.72, 41.73, 6.0);
    let mut views = vec![MapView::new(Some("KDMX".into()), camera), MapView::new(Some("KDMX".into()), camera)];
    let scan = Arc::new(level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
    views[0].volume = Some(Volume::new(scan, "KDMX20261019_170000".into(), Utc::now()));
    views[0].last_poll = Some(Instant::now());
    views[0].loaded_site = views[0].site.clone();
    assert_eq!(super::shared_head_source(&views, 1, 60), Some(0));
    views[0].volume.as_mut().unwrap().name.push_str("_N0B");
    assert_eq!(super::shared_head_source(&views, 1, 60), None, "a retained Level III preview cannot populate Quad");
    views[0].preview_base_product = Some(Moment::Reflectivity);
    views[1].preview_base_product = Some(Moment::Reflectivity);
    assert_eq!(super::shared_head_source(&views, 1, 60), Some(0));
    views[1].preview_base_product = Some(Moment::Velocity);
    assert_eq!(super::shared_head_source(&views, 1, 60), None);
    views[0].preview_base_product = None;
    views[1].preview_base_product = None;
    views[0].volume.as_mut().unwrap().name = "KDMX20261019_170000".into();
    assert_eq!(super::shared_head_source(&views, 1, 0), None, "expired heads must poll again");
    views[1].site = Some("KTLX".into());
    assert_eq!(super::shared_head_source(&views, 1, 60), None);
    // All pane selectors change before the per-pane sync pass runs.
    views[0].site = Some("KTLX".into());
    assert_eq!(super::shared_head_source(&views, 1, 60), None, "an unsynced pane still carries its previous station");
    views[0].site = Some("KDMX".into());
    views[1].site = Some("KDMX".into());
    views[1].timeline.following = false;
    assert_eq!(super::shared_head_source(&views, 1, 60), None, "archive selections own their data");
    views[1].timeline.following = true;
    views[0].loading = true;
    assert_eq!(super::shared_head_source(&views, 1, 60), None);
    views[0].loading = false;
    views[0].head_request.start("KDMX".into());
    assert_eq!(super::shared_head_source(&views, 1, 60), None);
    views[0].head_request.cancel();
    views[0].error = Some("unavailable".into());
    assert_eq!(super::shared_head_source(&views, 1, 60), None);
    views[0].error = None;
    views[0].timeline.following = false;
    assert_eq!(super::shared_head_source(&views, 1, 60), None, "historical scans cannot become a live head");
}

/// A palette change must not re-send the sweep. Everything the GPU keeps (the gate bytes,
/// the precipitation-flag grid) is left out of a LUT-only upload; the color table and the
/// uniform, which are what a re-bake changes, are still there in full.
#[test]
fn a_palette_change_uploads_the_table_and_nothing_else() {
    let sweep = wxdata::level2::BinnedSweep {
        data16: None,
        moment: wxdata::level2::Moment::Reflectivity,
        az_bins: 360,
        gate_count: 200,
        data: vec![7u8; 360 * 200],
        first_gate_km: 2.125,
        gate_interval_km: 0.25,
        radar_lat: 35.0,
        radar_lon: -97.0,
        elevation_deg: 0.5,
        value_min: -32.0,
        value_max: 95.0,
    };
    let table = crate::colormap::default_table(wxdata::level2::Moment::Reflectivity);
    let full = super::to_upload(&sweep, table, None, false, None, None, false);
    let lut = super::to_upload(&sweep, table, None, false, None, None, true);
    assert_eq!(full.data.len(), 360 * 200);
    assert!(lut.data.is_empty(), "the gate texture is already uploaded");
    assert_eq!(lut.lut, full.lut, "the color table is what changed");
    assert_eq!(lut.uniform, full.uniform);
    assert_eq!((lut.az_bins, lut.gate_count), (360, 200));
    assert!(lut.lut_only);
    for precision in [false, true] {
        let mut sweep = sweep.clone();
        sweep.data16 = precision.then(|| vec![2_048; sweep.data.len()]);
        let shared = Arc::new(sweep);
        let upload = super::to_shared_upload(shared.clone(), table, None, false, None, None, false);
        assert!(Arc::ptr_eq(upload.shared_sweep.as_ref().unwrap(), &shared));
        assert!(upload.data.is_empty(), "warm playback does not clone 8-bit gates");
        assert!(upload.data16.as_ref().is_none_or(Vec::is_empty), "precision playback does not clone 16-bit gates");
        let owned = super::to_upload(&shared, table, None, false, None, None, false);
        assert_eq!(upload.lut, owned.lut);
        assert_eq!(upload.uniform, owned.uniform);
        let palette = super::to_shared_upload(shared, table, None, false, None, None, true);
        assert!(palette.shared_sweep.is_none(), "a LUT update need not retain the sweep");
        assert!(palette.lut_only);
    }
}

/// The DWD arm exists because DL-DE/BY-2.0 requires the credit; the NOAA sites must stay
/// uncredited so the corner is empty on the maps most users open.
#[test]
fn only_licences_that_ask_for_a_credit_get_one() {
    assert_eq!(
        super::data_attribution("DEBO"),
        Some("Radar data © Deutscher Wetterdienst (DL-DE/BY-2.0)")
    );
    assert_eq!(super::data_attribution("KTLX"), None);
}

/// Scrubbing reverses constantly, so the paused set has to reach backwards as well; playback
/// only ever goes forward. Nearest frames come first either way, because the in-flight budget
/// usually runs out before the list does.
#[test]
fn prefetched_result_survives_origin_pane_change_only_for_remaining_consumers() {
    let camera = super::Camera::at_lonlat(-97.0, 35.0, 8.0);
    let mut views = vec![super::MapView::new(Some("KFWS".into()), camera), super::MapView::new(Some("KTLX".into()), camera)];
    let scan = super::level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap();
    let msg = super::DataMsg::Prefetched { view: 5, site: "KTLX".into(), name: "frame".into(), scan: Arc::new(scan) };
    assert!(msg.has_consumer(&views), "a closed origin pane must not discard a peer's cache fill");
    views[1].site = Some("KFWS".into());
    assert!(!msg.has_consumer(&views), "obsolete results are not retained");
    let error = super::DataMsg::Error { view: 0, site: "KTLX".into(), err: "old request".into() };
    views[1].site = Some("KTLX".into());
    assert!(!error.has_consumer(&views), "foreground errors still belong only to their origin pane");
}

#[test]
fn prefetch_cancel_keeps_shared_stations_and_releases_obsolete_slots() {
    let mut jobs = super::PrefetchBook::new();
    let mut handles = Vec::new();
    for site in ["KTLX", "KFWS"] {
        let mut request = crate::frame_request::Request::default();
        let generation = request.start(site.into());
        let (handle, _) = futures_util::future::AbortHandle::new_pair();
        request.attach(generation, handle.clone());
        handles.push(handle);
        jobs.insert(site.into(), super::Prefetch { started: super::Instant::now(), site: site.into(), request, retry_after: None });
    }
    super::retain_prefetch_sites(&mut jobs, ["KFWS", "KFWS"].into_iter());
    assert!(handles[0].is_aborted(), "leaving a station cancels its download/decode future");
    assert!(!handles[1].is_aborted(), "another pane still needs this station");
    assert_eq!(jobs.len(), 1, "obsolete downloads release their slots immediately");
    super::retain_prefetch_sites(&mut jobs, std::iter::empty());
    assert!(handles[1].is_aborted());
    assert!(jobs.is_empty());
}

#[test]
fn scrub_prefetch_reaches_both_directions_nearest_first() {
    let paused = super::SCRUB_PREFETCH_OFFSETS;
    assert!(paused.contains(&-1), "scrubbing back a frame must be warm");
    assert_eq!(paused[0], 1, "nearest frame first");
    let mut sorted = paused.to_vec();
    sorted.sort_by_key(|d| d.abs());
    assert_eq!(paused, sorted.as_slice(), "nearest-first order");
}

#[test]
fn station_playback_prefetch_backoff_releases_the_slot_until_retry() {
    let now = super::Instant::now();
    let retry_at = now + super::FRAME_RETRY_BACKOFF;
    let name = "KTLX20261019_170000";
    let mut book = super::PrefetchBook::from([(name.to_owned(), super::Prefetch {
        started: now,
        site: "KTLX".into(),
        request: Default::default(),
        retry_after: Some(retry_at),
    })]);
    assert_eq!(super::prefetch_slots(&mut book, now), 0);
    assert!(book.contains_key(name), "a failed name remains booked while cooling down");
    assert_eq!(super::prefetch_slots(&mut book, retry_at), 0);
    assert!(!book.contains_key(name), "the object can be requested at the retry deadline");
}

#[test]
fn goto_extras_carry_basemap_and_srv() {
    // New extras, in either order, alongside the old ones.
    let g = super::parse_goto("KTLX,-97.3,35.3,6.5,bm:dark,srv,VEL,2").unwrap();
    assert_eq!(g.site, "KTLX");
    assert_eq!(g.basemap.as_deref(), Some("dark"));
    assert!(g.srv);
    assert_eq!(g.tilt, Some(2));
    let round = super::parse_goto(&super::goto_link(&g)).unwrap();
    assert_eq!(round.basemap, g.basemap);
    assert_eq!(round.srv, g.srv);
    assert_eq!(round.moment, g.moment);
    assert_eq!(round.tilt, g.tilt);
    // Old links are unchanged: no basemap, not storm-relative.
    let g = super::parse_goto(",-97.3,35.3,6.5").unwrap();
    assert_eq!(g.site, "");
    assert_eq!(g.basemap, None);
    assert!(!g.srv);
    assert_eq!(g.zoom, 6.5);
}

#[test]
fn goes_frame_follows_the_radar_clock() {
    use chrono::{TimeZone, Utc};
    let t = |m: u32| Utc.with_ymd_and_hms(2026, 5, 1, 20, m, 0).unwrap();
    let times = [t(0), t(10), t(20), t(30)];
    // Nearest wins, ties included.
    assert_eq!(super::nearest_goes(&times, t(21)), Some(t(20)));
    assert_eq!(super::nearest_goes(&times, t(26)), Some(t(30)));
    // Past the tolerance, stay on the latest instead of showing the wrong hour.
    let far = Utc.with_ymd_and_hms(2026, 5, 1, 22, 0, 0).unwrap();
    assert_eq!(super::nearest_goes(&times, far), None);
    assert_eq!(super::nearest_goes(&[], t(0)), None);
}

#[test]
fn analysis_station_query_covers_blend_radius_without_national_download() {
    let (south, west, north, east) = super::analysis_station_bbox(-97.3, 35.3);
    assert!(south < 35.3 - 1.35 && north > 35.3 + 1.35);
    assert!(west < -97.3 - 1.65 && east > -97.3 + 1.65);
    assert!(east - west < 5.0);
}

#[test]
fn temperature_contours_follow_the_selected_unit() {
    use crate::settings::TempUnit;

    for kind in [ContourKind::T2m, ContourKind::Td2m, ContourKind::AnalysisT2m, ContourKind::AnalysisTd2m] {
        assert_eq!(kind.interval(TempUnit::Fahrenheit), 5.0);
        assert_eq!(kind.interval(TempUnit::Celsius), 2.0);
        assert!((kind.to_display(273.15, TempUnit::Fahrenheit) - 32.0).abs() < 1e-4);
        assert!(kind.to_display(273.15, TempUnit::Celsius).abs() < 1e-4);
        assert!(kind.display_label(TempUnit::Fahrenheit).ends_with("°F"));
        assert!(kind.display_label(TempUnit::Celsius).ends_with("°C"));
    }

    let model = wxdata::hrrr::Model::Hrrr;
    assert_ne!(
        (ContourKind::T2m, model, TempUnit::Fahrenheit),
        (ContourKind::T2m, model, TempUnit::Celsius),
        "the fetch key must change with units"
    );
    assert_eq!(ContourKind::Mslp.interval(TempUnit::Celsius), 2.0);
    assert_eq!(ContourKind::AnalysisT2m.analysis_field(), Some(wxdata::rtma::SurfaceField::Temperature2m));
    assert_eq!(ContourKind::AnalysisTd2m.analysis_field(), Some(wxdata::rtma::SurfaceField::Dewpoint2m));
    assert_eq!(ContourKind::AnalysisPressure.analysis_field(), Some(wxdata::rtma::SurfaceField::Pressure));
    assert_eq!(ContourKind::AnalysisPressure.interval(TempUnit::Fahrenheit), 2.0);
    assert_eq!(ContourKind::AnalysisPressure.to_display(100_000.0, TempUnit::Fahrenheit), 1000.0);
    assert!(ContourKind::AnalysisPressure.display_label(TempUnit::Fahrenheit).ends_with("hPa"));
    assert!(ContourKind::AnalysisThetaE.is_analysis());
    assert_eq!(ContourKind::AnalysisThetaE.interval(TempUnit::Celsius), 5.0);
    assert_eq!(ContourKind::AnalysisThetaE.to_display(330.0, TempUnit::Celsius), 330.0);
    assert!(ContourKind::AnalysisThetaE.display_label(TempUnit::Celsius).ends_with('K'));
    assert_eq!(ContourKind::AnalysisT2m.params(), None);
    assert_ne!(
        (ContourKind::AnalysisT2m, wxdata::rtma::Source::Rtma),
        (ContourKind::AnalysisT2m, wxdata::rtma::Source::Urma),
        "a source switch must re-fetch contours"
    );

}

#[test]
fn icon_sheet_cache_paths_are_per_url_and_filename_safe() {
    let a = super::placefiles::icon_sheet_cache_name("https://example.com/a/icons.png");
    let b = super::placefiles::icon_sheet_cache_name("https://example.com/b/icons.png");
    assert_ne!(a, b, "two sheets must not share a file");
    let name = a.as_str();
    assert_eq!(name.len(), 16);
    assert!(
        name.chars().all(|c| c.is_ascii_hexdigit()),
        "a URL is not a filename: got {name}"
    );
}

#[test]
fn every_overlay_toggle_survives_a_slug_round_trip() {
    for t in OverlayToggle::ALL {
        assert_eq!(OverlayToggle::from_slug(&t.slug()), Some(t), "{t:?}");
    }
    // ALL has to actually be all of them — a variant left out would silently stop persisting.
    let mut slugs: Vec<String> = OverlayToggle::ALL.iter().map(|t| t.slug()).collect();
    slugs.sort();
    slugs.dedup();
    assert_eq!(slugs.len(), OverlayToggle::ALL.len());
    assert_eq!(OverlayToggle::from_slug("Teleportation"), None);
}

#[test]
fn goto_parses_every_form_it_arrives_in() {
    let g = parse_goto("KTLX,-97.3,35.3,9").unwrap();
    assert_eq!(
        (g.site.as_str(), g.lon, g.lat, g.zoom),
        ("KTLX", -97.3, 35.3, 9.0)
    );
    assert!(g.time.is_none() && g.moment.is_none() && g.tilt.is_none());
    // The URL form is the same string behind a scheme.
    assert_eq!(
        parse_goto("hookecho://goto/KTLX,-97.3,35.3,9")
            .unwrap()
            .site,
        "KTLX"
    );
    // AlertService writes a site-less notification link; that must keep working.
    assert_eq!(parse_goto(",-97.3,35.3,9").unwrap().site, "");
    // Coordinates can come from a weather alert or shared place whose ID is an airport,
    // not a radar. Keep the camera but select an actual station before fetching volumes.
    let alaska = parse_goto("PANC,-149.9,61.2,6").unwrap();
    assert_eq!(alaska.site, "PAHG");
    assert_eq!((alaska.lon, alaska.lat, alaska.zoom), (-149.9, 61.2, 6.0));
    // Archive links carry a time.
    let g = parse_goto("KTLX,-97.3,35.3,9,2013-05-20T20:00:00Z").unwrap();
    assert_eq!(g.time.unwrap().to_rfc3339(), "2013-05-20T20:00:00+00:00");
    // A bare site resolves from the registry.
    let g = parse_goto("ktlx").unwrap();
    assert_eq!(g.site, "KTLX");
    assert!(g.lon < -97.0 && g.lat > 35.0 && g.zoom == 8.0);
    assert_eq!(parse_goto("tpbi").unwrap().site, "TDJT");
    assert_eq!(parse_goto("TPBI,-80.273,26.688,8").unwrap().site, "TDJT");
    // Product and tilt are sniffed by shape, in either order.
    for v in ["KTLX,-97.3,35.3,9,VEL,2", "KTLX,-97.3,35.3,9,2,VEL"] {
        let g = parse_goto(v).unwrap();
        assert_eq!((g.moment, g.tilt), (Some(Moment::Velocity), Some(2)), "{v}");
    }
    assert!(parse_goto("").is_none());
    assert!(parse_goto("garbage").is_none());
}

#[test]
fn goto_survives_a_percent_encoded_round_trip() {
    // What a chat client hands back after eating the link.
    let g = parse_goto("KTLX%2C-97.3%2C35.3%2C9%2C2013-05-20T20%3A00%3A00Z").unwrap();
    assert_eq!(g.site, "KTLX");
    assert_eq!(g.zoom, 9.0);
    assert_eq!(g.time.unwrap().to_rfc3339(), "2013-05-20T20:00:00+00:00");
    // Encoded spaces around the fields, and a stray `%` that is not an escape at all.
    assert_eq!(parse_goto("%20ktlx%20").unwrap().site, "KTLX");
    assert!(parse_goto("%GG").is_none());
}

#[test]
fn goto_link_round_trips() {
    let base = |moment, tilt, threshold| Goto {
        site: "KFWS".to_string(),
        lon: -97.3031,
        lat: 32.5731,
        zoom: 8.5,
        time: None,
        moment: Some(moment),
        tilt: Some(tilt),
        basemap: None,
        globe: None,
        pitch_deg: None,
        bearing_deg: None,
        threshold,
        srv: false,
    };
    let link = goto_link(&base(Moment::Reflectivity, 0, None));
    assert!(link.starts_with("hookecho://goto/KFWS,"), "{link}");
    let g = parse_goto(&link).unwrap();
    assert_eq!(g.site, "KFWS");
    assert!((g.lon - -97.3031).abs() < 1e-4 && (g.lat - 32.5731).abs() < 1e-4);
    assert_eq!(g.zoom, 8.5);
    // Reflectivity at the base tilt is the default, so it stays out of the link.
    assert!(!link.contains("dBZ"), "{link}");

    let link = goto_link(&base(Moment::Velocity, 3, None));
    let g = parse_goto(&link).unwrap();
    assert_eq!((g.moment, g.tilt), (Some(Moment::Velocity), Some(3)));
    // No threshold set means the link says nothing, leaving the recipient's own alone.
    assert!(!link.contains("thr:"), "{link}");

    // Issue #71: an embedded dashboard needs to deep-link a threshold, and the link the Copy
    // button produces has to come back as the threshold it was copied from.
    let link = goto_link(&base(Moment::Reflectivity, 0, Some(Some(25.0))));
    assert!(link.contains(",thr:25"), "{link}");
    assert_eq!(parse_goto(&link).unwrap().threshold, Some(Some(25.0)));
    // A view with the threshold switched off shares as "nothing to say", not as `thr:off` —
    // overriding the recipient's own setting with a default nobody chose.
    assert!(!goto_link(&base(Moment::Reflectivity, 0, Some(None))).contains("thr:"));

    let mut oriented = base(Moment::Reflectivity, 0, None);
    oriented.globe = Some(false);
    oriented.pitch_deg = Some(42.5);
    oriented.bearing_deg = Some(273.0);
    let link = goto_link(&oriented);
    let round = parse_goto(&link).unwrap();
    assert_eq!((round.globe, round.pitch_deg, round.bearing_deg),
        (Some(false), Some(42.5), Some(273.0)));
    assert_eq!(parse_goto("KFWS,-97.3,32.5,8").unwrap().pitch_deg, None);
}

#[test]
fn goto_parses_a_threshold_by_shape() {
    // Order does not matter, and the field is sniffed by shape like every other extra.
    assert_eq!(
        parse_goto("KTLX,-97.3,35.3,8,thr:25,VEL")
            .unwrap()
            .threshold,
        Some(Some(25.0))
    );
    // Off is a deliberate instruction, distinct from saying nothing at all.
    assert_eq!(
        parse_goto("KTLX,-97.3,35.3,8,thr:off").unwrap().threshold,
        Some(None)
    );
    assert_eq!(parse_goto("KTLX,-97.3,35.3,8").unwrap().threshold, None);
    // Garbage is ignored, not applied as zero.
    assert_eq!(
        parse_goto("KTLX,-97.3,35.3,8,thr:loud").unwrap().threshold,
        None
    );
}

/// The draw tool must append into the stroke in flight and start a new one per drag, and Undo
/// must drop exactly one stroke — the whole contract of a scribble layer.
#[test]
fn draw_strokes_append_and_undo() {
    let red = DRAW_COLORS[0];
    let cyan = DRAW_COLORS[2];
    let mut strokes = Vec::new();
    draw_append(&mut strokes, [-97.0, 35.0], red, 4.0, true);
    draw_append(&mut strokes, [-97.1, 35.1], red, 4.0, false);
    // A repeated point (a still finger during a drag) adds nothing.
    draw_append(&mut strokes, [-97.1, 35.1], red, 4.0, false);
    assert_eq!(strokes.len(), 1);
    assert_eq!(strokes[0].points.len(), 2);
    assert_eq!(strokes[0].width, 4.0);

    draw_append(&mut strokes, [-98.0, 36.0], cyan, 7.0, true);
    assert_eq!(strokes.len(), 2);
    assert_eq!(strokes[1].color, cyan);
    assert_eq!(strokes[1].width, 7.0);

    strokes.pop(); // Undo
    assert_eq!(strokes.len(), 1);
    assert_eq!(strokes[0].color, red);
}

#[test]
fn eraser_hits_screen_segments_and_leaves_other_strokes() {
    let cam = crate::render::mercator::Camera::at_lonlat(-97.0, 35.0, 8.0);
    let vp = (800.0, 600.0);
    let middle = cam.world_to_screen(crate::render::mercator::lonlat_to_world(-97.0, 35.0), vp);
    let mut strokes = vec![
        Stroke2d { points: vec![[-97.1, 35.0], [-96.9, 35.0]], color: DRAW_COLORS[0], width: 4.0 },
        Stroke2d { points: vec![[-98.0, 36.0], [-97.9, 36.0]], color: DRAW_COLORS[2], width: 2.5 },
    ];
    let before = strokes.clone();
    assert!(erase_strokes_at(&mut strokes, &cam, vp, middle));
    assert_eq!(strokes.len(), 3, "the touched line is split on both sides of the eraser");
    assert_eq!(strokes[0].color, before[0].color);
    assert_eq!(strokes[1].color, before[0].color);
    assert_eq!(strokes[0].width, before[0].width);
    assert_eq!(strokes[1].width, before[0].width);
    assert_eq!(strokes[2], before[1]);
    assert_eq!(strokes[0].points.first(), before[0].points.first());
    assert_eq!(strokes[1].points.last(), before[0].points.last());
    let radius = |point: [f64; 2]| {
        let p = cam.world_to_screen(crate::render::mercator::lonlat_to_world(point[0], point[1]), vp);
        ((p.0 - middle.0).powi(2) + (p.1 - middle.1).powi(2)).sqrt()
    };
    assert!((radius(*strokes[0].points.last().unwrap()) - 11.0).abs() < 0.2);
    assert!((radius(strokes[1].points[0]) - 11.0).abs() < 0.2);
    assert!(!erase_strokes_at(&mut strokes, &cam, vp, middle));
}

#[test]
fn eraser_fast_drag_covers_the_path_between_samples() {
    let cam = crate::render::mercator::Camera::at_lonlat(-97.0, 35.0, 8.0);
    let vp = (800.0, 600.0);
    let center = cam.world_to_screen(crate::render::mercator::lonlat_to_world(-97.0, 35.0), vp);
    let mut strokes = vec![Stroke2d {
        points: vec![[-97.1, 35.0], [-96.9, 35.0]],
        color: DRAW_COLORS[0],
        width: 2.5,
    }];
    assert!(erase_strokes_along(
        &mut strokes,
        &cam,
        vp,
        Some((center.0, center.1 - 40.0)),
        (center.0, center.1 + 40.0),
    ));
    assert_eq!(strokes.len(), 2);
}

#[test]
fn drawn_annotations_export_coordinates_and_style_as_geojson() {
    let strokes = vec![Stroke2d {
        points: vec![[-97.5, 35.2], [-97.4, 35.3]],
        color: egui::Color32::from_rgba_unmultiplied(255, 80, 80, 128),
        width: 6.0,
    }];
    let json: serde_json::Value =
        serde_json::from_str(&annotations_geojson(&strokes).unwrap()).unwrap();
    assert_eq!(json["features"][0]["geometry"]["type"], "LineString");
    assert_eq!(json["features"][0]["geometry"]["coordinates"][1][0], -97.4);
    assert_eq!(json["features"][0]["properties"]["stroke"], "#ff5050");
    assert_eq!(json["features"][0]["properties"]["stroke-opacity"], 128.0 / 255.0);
    assert_eq!(json["features"][0]["properties"]["stroke-width"], 6.0);
    assert!(annotations_geojson(&[Stroke2d {
        points: vec![[f64::NAN, 35.0], [-97.0, 35.0]],
        color: egui::Color32::WHITE,
        width: 2.5,
    }])
    .unwrap_err()
    .to_string()
    .contains("invalid coordinates"));
}

#[test]
fn calculated_routes_export_geometry_eta_and_alternatives() {
    let routes = vec![
        wxdata::route::Route {
            points: vec![[-97.5, 35.2], [-96.8, 32.8]],
            distance_m: 331_000.0,
            duration_s: 12_000.0,
        },
        wxdata::route::Route {
            points: vec![[-97.5, 35.2], [-97.0, 33.0]],
            distance_m: 340_000.0,
            duration_s: 12_600.0,
        },
    ];
    let json: serde_json::Value =
        serde_json::from_str(&routes_geojson(&routes).unwrap()).unwrap();
    assert_eq!(json["features"].as_array().unwrap().len(), 2);
    assert_eq!(json["features"][0]["properties"]["primary"], true);
    assert_eq!(json["features"][0]["properties"]["distance_m"], 331_000.0);
    assert_eq!(json["features"][1]["properties"]["duration_s"], 12_600.0);
    assert_eq!(json["features"][1]["geometry"]["coordinates"][1][1], 33.0);
}

#[test]
fn alerts_in_view_export_polygon_holes_and_nws_metadata() {
    let alert = wxdata::overlay::AlertInfo {
        id: "urn:alert:1".into(),
        event: "Tornado Warning".into(),
        headline: "Tornado Warning issued".into(),
        area: "Cleveland County".into(),
        description: "Move to shelter.".into(),
        instruction: "Take cover now.".into(),
        provenance: Some(wxdata::overlay::AlertProvenance {
            distribution: "NWS alert".into(), issuer: Some("NWS Norman OK".into()),
        }),
        sent_at: None,
        timing: None,
        expires: chrono::DateTime::parse_from_rfc3339("2026-09-22T18:00:00Z")
            .ok().map(|time| time.with_timezone(&chrono::Utc)),
        max_hail_in: None,
        max_wind: Some("70 MPH".into()),
        tornado_detection: Some("RADAR INDICATED".into()),
        damage_threat: None,
        source: Some("Radar indicated".into()),
        motion: None,
        references: Vec::new(),
        statement_headline: None,
        county_codes: Vec::new(), nws_inline: false,
        vtec: Some("/O.NEW.KOUN.TO.W.0001.260922T1700Z-260922T1800Z/".into()),
    };
    let feature = wxdata::overlay::GeoFeature {
        rings: vec![
            vec![[-98.0, 35.0], [-97.0, 35.0], [-97.0, 36.0], [-98.0, 35.0]],
            vec![[-97.8, 35.2], [-97.6, 35.2], [-97.7, 35.4], [-97.8, 35.2]],
        ],
        fill: [255, 0, 0, 50],
        stroke: [255, 0, 0, 255],
        kind: wxdata::overlay::FeatureKind::Warning,
        title: "Tornado Warning".into(),
        detail: "bulletin".into(),
        alert: Some(alert),
    };
    let mut international = feature.clone();
    international.alert.as_mut().unwrap().provenance = Some(wxdata::overlay::AlertProvenance {
        distribution: "MeteoAlarm".into(), issuer: Some("MeteoSwiss".into()),
    });
    let json: serde_json::Value = serde_json::from_str(
        &alerts_geojson(&[feature, international], (-99.0, 34.0, -96.0, 37.0)).unwrap(),
    ).unwrap();
    assert_eq!(json["features"][0]["geometry"]["coordinates"].as_array().unwrap().len(), 2);
    assert_eq!(json["features"][0]["properties"]["event"], "Tornado Warning");
    assert_eq!(json["features"][0]["properties"]["id"], "urn:alert:1");
    assert_eq!(json["features"][0]["properties"]["issuing_authority"], "NWS Norman OK");
    assert_eq!(json["features"][1]["properties"]["source"], "MeteoAlarm");
    assert_eq!(json["features"][1]["properties"]["issuing_authority"], "MeteoSwiss");
    assert!(alerts_geojson(&[], (-180.0, -90.0, 180.0, 90.0)).is_err());
}

#[test]
fn contours_export_level_source_units_and_valid_time() {
    let valid = chrono::DateTime::parse_from_rfc3339("2026-09-22T18:00:00Z")
        .unwrap().with_timezone(&chrono::Utc);
    let mut line = wxdata::contour::ContourLine {
        level: 1000.0,
        pts: vec![(-98.0, 35.0), (-97.0, 36.0)],
        bbox: (-98.0, 35.0, -97.0, 36.0),
    };
    let json: serde_json::Value = serde_json::from_str(
        &contours_geojson(
            std::slice::from_ref(&line),
            "HRRR",
            "MSLP",
            Some("hPa"),
            valid,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(json["features"][0]["geometry"]["type"], "LineString");
    assert_eq!(json["features"][0]["properties"]["source"], "HRRR");
    assert_eq!(json["features"][0]["properties"]["level"], 1000.0);
    assert_eq!(json["features"][0]["properties"]["units"], "hPa");
    assert_eq!(
        json["features"][0]["properties"]["valid_time"],
        "2026-09-22T18:00:00Z"
    );
    line.pts[0].0 = f64::NAN;
    assert!(contours_geojson(&[line], "HRRR", "MSLP", Some("hPa"), valid).is_err());
}

#[test]
fn tds_alert_dedupes_partial_scans_but_allows_new_locations() {
    let now = Instant::now();
    let hit = wxdata::tds::TdsHit {
        lon: -97.5, lat: 35.0, gates: 8, min_cc: 0.55,
    };
    let mut alerted = Vec::new();
    assert_eq!(new_tds_locations(&[hit], &mut alerted, now), 1);
    assert_eq!(new_tds_locations(&[hit], &mut alerted, now), 0);
    let nearby = wxdata::tds::TdsHit { lon: -97.48, ..hit };
    assert_eq!(new_tds_locations(&[nearby], &mut alerted, now), 0);
    let separate = wxdata::tds::TdsHit { lon: -97.2, ..hit };
    assert_eq!(new_tds_locations(&[separate], &mut alerted, now), 1);
    assert_eq!(new_tds_locations(&[hit], &mut alerted,
        now + std::time::Duration::from_secs(601)), 1);
}
