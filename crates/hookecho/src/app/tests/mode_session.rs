use super::*;

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_linked_live_comparison_shares_a_scan_without_replacing_a_replay() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut creation = eframe::CreationContext::_new_kittest(egui::Context::default());
    creation.wgpu_render_state = Some(runtime.block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(),
        &wgpu::Instance::default(),
        None,
        egui_wgpu::RendererOptions::default(),
    )).unwrap());
    let settings = Settings { setup_done: true, seeded_workspaces: true, ..Settings::default() };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    let camera = Camera::at_lonlat(-93.72, 41.73, 6.0);
    app.views = (0..2).map(|_| {
        let mut view = MapView::new(Some("KDMX".into()), camera);
        view.loaded_site = view.site.clone();
        view
    }).collect();
    app.active = 1;
    app.link_times = true;
    app.live_stream = Some((1, "KDMX".into(), 0));
    let scan = Arc::new(level2::decode_volume(include_bytes!("../../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
    let time = newest_radial_time(&scan).unwrap();
    let update = live::Update {
        name: "fixture-live".into(), time, scan, changed: vec![0.5],
        status: live::ScanStatus {
            provider: "fixture", volume_start_ms: Some(time.timestamp_millis() - 30_000),
            vcp: 212, chunk_key: None, chunk_last_modified_ms: None, cuts_received: 1,
            cuts_expected: 14, radials_received: 1, current_elevation_deg: Some(0.5),
            latency: Duration::ZERO, oldest_radial_age: None, sails_cuts: 0, mrle_cuts: 0,
            retries: 0, stream_active: true,
        },
    };
    assert!(app.views[1].receive_live(update));
    app.views[1].last_radar_receipt = Some(Instant::now());
    app.views[0].timeline.following = false;
    app.sync_linked_live_head(0);
    assert!(app.views[0].live_head.is_none());
    app.views[0].timeline.following = true;
    app.views[0].head_request.start("KDMX".into());
    app.views[0].loading = true;
    app.sync_linked_live_head(0);
    assert!(app.views[0].head_request.pending_name().is_none());
    assert!(!app.views[0].loading);
    assert!(app.views[0].show_live_head_if_selected());
    assert!(Arc::ptr_eq(&app.views[0].volume.as_ref().unwrap().scan,
        &app.views[1].live_head.as_ref().unwrap().scan));
    app.live_stream = None;
    app.sync_linked_live_head(0);
    assert!(app.views[0].last_poll.is_none());
    assert!(!app.views[0].live_head.as_ref().unwrap().status.stream_active);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_station_gate_survives_analysis_and_radar_round_trip() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = egui::Context::default();
    let mut creation = eframe::CreationContext::_new_kittest(ctx.clone());
    creation.wgpu_render_state = Some(runtime.block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(),
        &wgpu::Instance::default(),
        None,
        egui_wgpu::RendererOptions::default(),
    )).unwrap());
    let settings = Settings {
        setup_done: true, seeded_workspaces: true,
        gate_filter_dbz: Some(7.0), national_gate_dbz: Some(12.0),
        ..Settings::default()
    };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    if LIGHTWEIGHT_VIEWER { assert_eq!(app.views[0].active_threshold(), Some(7.0)); }
    let vel = Moment::Velocity.index();
    app.views[0].thresholds[vel] = Some(4.0);
    app.views[0].threshold_enabled[vel] = true;
    for cutoff in [None, Some(-5.0), Some(16.0)] {
        app.open_lean_analysis(&ctx);
        app.active = 1;
        app.set_station_gate(cutoff);
        assert_eq!(app.views[1].active_threshold(), Some(4.0));
        assert_eq!(app.views[0].active_threshold(), cutoff);
        app.open_lean_radar(&ctx);
        assert_eq!(app.views[0].active_threshold(), cutoff);
        assert_eq!(app.settings.gate_filter(false), cutoff);
        assert_eq!(app.settings.gate_filter(true), Some(12.0));
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_theme_switch_preserves_composites_and_returns_to_the_selected_map() {
    use crate::{tiles::BasemapStyle, workspace_style::Colorway};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = egui::Context::default();
    let mut creation = eframe::CreationContext::_new_kittest(ctx.clone());
    creation.wgpu_render_state = Some(runtime.block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(),
        &wgpu::Instance::default(),
        None,
        egui_wgpu::RendererOptions::default(),
    )).unwrap());
    let settings = Settings { setup_done: true, seeded_workspaces: true, ..Settings::default() };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    app.views[0].camera = Camera::at_lonlat(-96.85, 32.85, 9.0);
    for theme in Colorway::ALL {
        let source = BasemapStyle::RainViewerGlobal;
        app.select_worldwide_source(source);
        app.set_workspace_theme(theme);
        assert_eq!(app.views[0].basemap, source);
        assert_eq!(app.settings.basemap, source.slug());
        assert!(!app.views[0].show_radar);
        app.return_to_radar(&ctx);
        assert!(app.views[0].show_radar);
        assert!(app.views[0].site.is_some());
        assert_eq!(app.views[0].basemap, theme.basemap());
        assert_eq!(app.settings.basemap, theme.basemap().slug());
    }
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_mrms_replay_only_exposes_native_measurement() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = egui::Context::default();
    let mut creation = eframe::CreationContext::_new_kittest(ctx);
    creation.wgpu_render_state = Some(runtime.block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(),
        &wgpu::Instance::default(),
        None,
        egui_wgpu::RendererOptions::default(),
    )).unwrap());
    let settings = Settings { setup_done: true, seeded_workspaces: true, ..Settings::default() };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    use wxdata::field::{DataClass, DataStamp, FieldFrame, QualitySummary};
    let layer = crate::render::FieldLayer::Mrms;
    app.views[0].show_radar = false;
    app.set_field(layer, true);
    app.fields.entry(layer).or_default();
    let time = DateTime::parse_from_rfc3339("2026-11-30T12:00:00Z").unwrap().to_utc();
    let mut values = vec![5.0; 16];
    values[1] = 55.0;
    let field = wxdata::mrms::MrmsField {
        values, nx: 4, ny: 4, lon_west: -98.0, lon_east: -95.0,
        lat_north: 35.0, lat_south: 32.0, time,
    };
    let stamp = DataStamp {
        source_identity: "fixture-1".into(), issue_time: None, run_time: None, valid_time: time,
        received_time: time, class: DataClass::Analysis, quality: QualitySummary::Good,
        available_members: None,
    };
    let native = FieldFrame::new(&wxdata::mrms::REFLECTIVITY_DESCRIPTOR, field, stamp);
    let display = registered_display_field(&native, 2).unwrap();
    assert_eq!(display.sample_bilinear(-98.0, 35.0), Some(55.0));
    let upload = mrms_upload(&display, app.palettes.table(Moment::Reflectivity));
    let first = MrmsLoopFrame {
        descriptor: native.descriptor, grid: native.grid.clone(), stamp: native.stamp.clone(),
        upload, palette_gen: app.palettes.gen,
    };
    let mut second = first.clone();
    second.stamp.source_identity = "fixture-2".into();
    second.stamp.valid_time += chrono::Duration::minutes(2);
    app.apply_mrms_history_frame(layer, None, 1, first.clone());
    app.apply_mrms_history_frame(layer, None, 1, second.clone());
    app.step_mrms_loop(layer, -1, Instant::now());
    assert!(app.fields[&layer].frame.is_none(), "the display grid must never enter analysis");
    assert_eq!(app.field_probe_at(0, -98.0, 35.0).as_deref(), Some("Preparing measurement"));
    app.region_points = vec![[-97.8, 34.5], [-97.5, 34.9]];
    app.measure_region_field(0);
    assert_eq!(app.region_measurement_status(), Some("Preparing measurement"));
    let mut stale = native.clone();
    stale.stamp.source_identity = "fixture-2".into();
    let state = app.fields.get_mut(&layer).unwrap();
    assert!(!state.accept_mrms_measurement(stale));
    app.overlay_tx.send(OverlayDelivery::Immediate(OverlayMsg::MrmsMeasurement(layer, native))).unwrap();
    app.poll_overlays();
    assert_eq!(app.region_measurement_status(), None);
    assert_eq!(app.region_analysis.as_ref().unwrap().stats.mean, 5.0);
    let frame = app.fields[&layer].frame.as_ref().unwrap();
    assert_eq!(frame.sample(-98.0, 35.0).value, Some(5.0));
    let mut csv = Vec::new();
    frame.write_csv(&mut csv).unwrap();
    let csv = String::from_utf8(csv).unwrap();
    assert!(csv.lines().nth(2).unwrap().ends_with(",5"));
    assert!(app.field_probe_at(0, -98.0, 35.0).unwrap().contains("5.0 dBZ"));

    app.mrms_loops[0].playing = true;
    let mut updated = second.clone();
    updated.stamp.source_identity = "fixture-3".into();
    updated.stamp.valid_time += chrono::Duration::minutes(2);
    app.apply_mrms_history_frame(layer, None, 2, second);
    app.apply_mrms_history_frame(layer, None, 2, updated);
    assert_eq!(app.mrms_loops[0].frames[0].stamp.valid_time, first.stamp.valid_time);
    assert!(!app.adopt_mrms_live_window(layer, 1, Instant::now()));
    app.mrms_loops[0].queued_live_complete = true;
    assert!(app.adopt_mrms_live_window(layer, 1, Instant::now()));
    assert_eq!(app.mrms_loops[0].frames[0].stamp.valid_time, time + chrono::Duration::minutes(2));
}

#[test]
fn unused_field_releases_grid_and_becomes_eligible_to_fetch_again() {
    let ctx = egui::Context::default();
    let now = Instant::now();
    let time = Utc::now();
    let field = wxdata::mrms::MrmsField {
        values: vec![5.0; 4], nx: 2, ny: 2, lon_west: -98.0, lon_east: -97.0,
        lat_north: 35.0, lat_south: 34.0, time,
    };
    let stamp = wxdata::field::DataStamp {
        source_identity: "unused-field".into(), issue_time: None, run_time: None,
        valid_time: time, received_time: time, class: wxdata::field::DataClass::Analysis,
        quality: wxdata::field::QualitySummary::Good, available_members: None,
    };
    let frame = wxdata::field::FieldFrame::new(&wxdata::mrms::REFLECTIVITY_DESCRIPTOR, field, stamp);
    let mut state = FieldState { metadata: Some((frame.grid.clone(), frame.stamp.clone())),
        frame: Some(frame), last_fetch: Some(now), ..Default::default() };
    assert!(!state.evict_if_unused(false, now, &ctx));
    assert!(!state.evict_if_unused(true, now + FIELD_EVICT, &ctx));
    assert!(state.frame.is_some(), "another consumer keeps the grid alive");
    assert!(!state.evict_if_unused(false, now + FIELD_EVICT, &ctx));
    assert!(state.evict_if_unused(false, now + FIELD_EVICT * 2, &ctx));
    assert!(state.frame.is_none() && state.metadata.is_none() && state.last_fetch.is_none());
    assert!(!state.evict_if_unused(true, now + FIELD_EVICT * 2, &ctx));
    assert!(state.last_fetch.is_none(), "the next normal enable will fetch again");
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_route_measurement_tracks_its_painted_revisit_and_field_alignment() {
    use crate::render::FieldLayer as FL;
    use nexrad_model::data::{MomentData, PulseWidth, Radial, RadialStatus, Sweep, VolumeCoveragePattern};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = egui::Context::default();
    let mut creation = eframe::CreationContext::_new_kittest(ctx);
    creation.wgpu_render_state = Some(runtime.block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(), &wgpu::Instance::default(), None,
        egui_wgpu::RendererOptions::default(),
    )).unwrap());
    let settings = Settings { setup_done: true, seeded_workspaces: true, ..Settings::default() };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    let time = DateTime::from_timestamp(1_300_000_000, 0).unwrap();
    let first = time.timestamp_millis();
    let vcp = VolumeCoveragePattern::new(212, 0, 0.5, PulseWidth::Short,
        false, 0, false, 0, false, false, 0, false, false, vec![]);
    let sweep = |number, ms, data| Sweep::new(number, vec![Radial::new(
        ms, 1, 0.0, 1.0, RadialStatus::ElevationEnd, number, 0.5,
        Some(MomentData::from_fixed_point(32, 0, 1000, 8, 2.0, 66.0, vec![data; 32])),
        None, None, None, None, None, None,
    )]);
    let scan = Arc::new(Scan::with_site(
        nexrad_model::meta::Site::new(*b"KTLX", 35.0, -97.0, 380, 0), vcp,
        vec![sweep(1, first, 76u8), sweep(2, first + 30_000, 176u8)],
    ));
    let view = &mut app.views[0];
    view.site = Some("KTLX".into());
    view.show_radar = true;
    view.timeline.following = false;
    view.show_volume(scan, "KTLX-fixture".into(), time);
    view.cut_selection = Some((first, Moment::Reflectivity, 0));
    let token = crate::gpu_metrics::next_upload_token();
    view.stage_presentation(token);
    view.acknowledge_presentation(token);
    let mut key: ShownKey = ("KTLX-fixture".into(), Moment::Reflectivity, 0, None, false,
        None, false, None, Some(first), None, false);
    app.pane_shown.insert(0, key.clone());
    app.pane_upload_tokens.insert(0, token);
    crate::gpu_metrics::mark_painted(0, token);
    app.routes.push(wxdata::route::Route {
        points: vec![[-97.0, 35.03], [-97.0, 35.06]], distance_m: 3300.0, duration_s: 120.0,
    });
    let early = app.route_field_exposure().unwrap();
    assert!(early.contains("5.0"), "{early}");
    assert!(!early.contains("40"), "{early}");
    app.views[0].cut_selection = Some((first + 30_000, Moment::Reflectivity, 0));
    assert_eq!(app.radar_probe_at(0, -97.0, 35.03).as_deref(), Some("Preparing measurement"));
    assert_eq!(app.route_field_exposure().as_deref(), Some("Preparing measurement"));
    let next = crate::gpu_metrics::next_upload_token();
    key.8 = Some(first + 30_000);
    app.pane_shown.insert(0, key);
    app.pane_upload_tokens.insert(0, next);
    app.views[0].stage_presentation(next);
    assert_eq!(app.radar_probe_at(0, -97.0, 35.03).as_deref(), Some("Preparing measurement"));
    crate::gpu_metrics::mark_painted(0, next);
    app.views[0].acknowledge_presentation(next);
    let late = app.route_field_exposure().unwrap();
    assert!(late.contains("55.0") && late.contains("≥40 dBZ"), "{late}");
    app.settings.linked_time_limit_seconds = Some(120);
    app.views[0].timeline.alignment_target = Some(time + chrono::Duration::hours(1));
    assert_eq!(app.route_field_exposure().as_deref(), Some("Preparing measurement"));
    app.views[0].timeline.alignment_target = None;
    app.settings.linked_time_limit_seconds = None;
    app.views[0].clear_presentation();
    assert_eq!(app.radar_probe_at(0, -97.0, 35.03).as_deref(), Some("Preparing measurement"),
        "the last GPU token can survive the UI suppressing an incompatible image");

    let [lower, upper] = if FL::draw_order().position(|l| l == FL::Mrms).unwrap()
        < FL::draw_order().position(|l| l == FL::MrmsLowLevel).unwrap() {
        [FL::Mrms, FL::MrmsLowLevel]
    } else { [FL::MrmsLowLevel, FL::Mrms] };
    app.views[0].fields_on.extend([lower, upper]);
    for (layer, valid) in [(lower, time + chrono::Duration::seconds(30)), (upper, time - chrono::Duration::days(1))] {
        let grid = wxdata::mrms::MrmsField {
            values: vec![12.0; 4], nx: 2, ny: 2, lon_west: -98.0, lon_east: -96.0,
            lat_north: 36.0, lat_south: 34.0, time: valid,
        };
        let stamp = wxdata::field::DataStamp {
            source_identity: format!("{layer:?}"), issue_time: None, run_time: None,
            valid_time: valid, received_time: time, class: wxdata::field::DataClass::Analysis,
            quality: wxdata::field::QualitySummary::Good, available_members: None,
        };
        let frame = wxdata::field::FieldFrame::new(&wxdata::mrms::REFLECTIVITY_DESCRIPTOR, grid, stamp);
        app.fields.insert(layer, FieldState { metadata: Some((frame.grid.clone(), frame.stamp.clone())),
            frame: Some(frame), ..Default::default() });
    }
    assert!(!app.field_aligned(0, upper));
    assert_eq!(app.top_measurement_field(0).map(|(layer, _)| layer), Some(lower));
    app.fields.remove(&upper);
    assert_eq!(app.top_measurement_field(0).map(|(layer, _)| layer), Some(lower));
    crate::gpu_metrics::mark_painted(0, 0);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_case_import_undo_restores_the_workspace_and_drawings() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = egui::Context::default();
    let mut creation = eframe::CreationContext::_new_kittest(ctx.clone());
    creation.wgpu_render_state = Some(runtime.block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration::default(),
        &wgpu::Instance::default(),
        None,
        egui_wgpu::RendererOptions::default(),
    )).unwrap());
    let settings = Settings { setup_done: true, seeded_workspaces: true, ..Settings::default() };
    let mut app = HookEchoApp::with_settings(&creation, settings);
    let original = Identifier::new("KTLX20130520_201000_V06".into());
    let archive_day = original.date_time().unwrap().date_naive();
    app.views[0].restore_replay_frames("KTLX".into(), archive_day, vec![original.clone()]);
    let mut analyst = app.capture_mode_session();
    analyst.workspace.name = "Previous analyst arrangement".into();
    app.analyst_session = Some(analyst);
    let stroke = Stroke2d { points: vec![[-97.0, 35.0], [-97.1, 35.1]], color: egui::Color32::RED, width: 2.5 };
    app.strokes = vec![stroke.clone()];
    app.draw_undo = vec![Vec::new()];
    for annotations in [vec![], vec![crate::casefile::CaseStroke {
        points: vec![[-97.0, 35.0], [-98.0, 36.0]], rgba: [255, 255, 255, 255], width: 3.0,
    }]] {
        let mut workspace = app.capture_workspace();
        workspace.name = "Imported case".into();
        workspace.panes[0].site = Some("KFWS".into());
        let mut panes = vec![crate::casefile::CasePane {
            site: "KFWS".into(), selected_time: None, radar_objects: vec![],
        }];
        if !annotations.is_empty() {
            workspace.panes.push(workspace.panes[0].clone());
            panes.push(panes[0].clone());
        }
        let case = crate::casefile::CaseManifest::new(
            workspace.name.clone(), workspace, panes, annotations, vec![],
        ).unwrap();
        app.apply_prepared_import(crate::imports::Prepared::Case(case), &ctx);
        assert_eq!(app.active_workspace.as_deref(), Some("Imported case"));
        assert_ne!(app.strokes, vec![stroke.clone()]);
        app.undo_workspace_action(&ctx);
        assert_eq!(app.views.len(), 1);
        assert_eq!(app.views[0].site.as_deref(), Some("KTLX"));
        assert_eq!(app.views[0].timeline.current().map(Identifier::name), Some(original.name()));
        assert_eq!(
            app.analyst_session.as_ref().map(|session| session.workspace.name.as_str()),
            Some("Previous analyst arrangement")
        );
        assert_eq!(app.strokes, vec![stroke.clone()]);
        assert_eq!(app.draw_undo, vec![Vec::<Stroke2d>::new()]);
    }
}

#[test]
fn velocity_comparison_pins_one_archive_and_preserves_only_a_valid_velocity_cut() {
    use nexrad_model::data::{MomentData, PulseWidth, Radial, RadialStatus, Sweep, VolumeCoveragePattern};
    let vcp = VolumeCoveragePattern::new(212, 0, 0.5, PulseWidth::Short,
        false, 0, false, 0, false, false, 0, false, false, vec![]);
    let scan = Arc::new(Scan::new(vcp, [400_000, 500_000].into_iter().enumerate().map(|(i, at)| {
        let velocity = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 129.0, vec![140u8]);
        Sweep::new((i + 1) as u8, vec![Radial::new(at, 1, 0.0, 0.5,
            RadialStatus::ElevationEnd, (i + 1) as u8, 0.5, None, Some(velocity),
            None, None, None, None, None).with_nyquist_velocity_mps(Some(25.0))])
    }).collect()));
    let camera = crate::render::mercator::Camera::at_lonlat(-97.0, 35.0, 7.0);
    let mut source = MapView::new(Some("KTLX".into()), camera);
    let time = DateTime::from_timestamp(300, 0).unwrap();
    source.show_volume(scan.clone(), "selected".into(), time);
    source.volume.as_mut().unwrap().live_status = Some(wxdata::live::ScanStatus {
        provider: "test", volume_start_ms: Some(time.timestamp_millis()), vcp: 212,
        chunk_key: None, chunk_last_modified_ms: None,
        cuts_received: 2, cuts_expected: 14, radials_received: 2,
        current_elevation_deg: Some(0.5), latency: std::time::Duration::ZERO,
        oldest_radial_age: None, sails_cuts: 0, mrle_cuts: 0, retries: 0, stream_active: true,
    });
    source.moment = Moment::Velocity;
    source.cut_selection = Some((400_000, Moment::Velocity, 0));
    source.timeline.following = true;
    source.timeline.cut_playback = true;
    source.timeline.seek_target = Some(time + chrono::Duration::minutes(5));
    source.timeline.seek_forecast_hour = Some(3);
    let session = PaneSession::velocity_comparison(&source).unwrap();
    assert_eq!(session.time, Some(time), "the loaded volume wins over a pending playhead");
    assert!(!session.following);
    assert!(!session.cut_playback);
    assert_eq!(session.forecast_hour, None);
    for corrected in [false, true] {
        let mut pane = MapView::new(source.site.clone(), camera);
        pane.moment = Moment::Velocity;
        session.restore(&mut pane);
        pane.dealias_override = Some(corrected);
        assert!(pane.volume.is_none(), "live scan allocations are not masqueraded as complete volumes");
        assert!(!pane.timeline.following && !pane.timeline.playing);
        assert_eq!(pane.timeline.seek_target, Some(time));
        pane.show_volume(scan.clone(), "selected".into(), time);
        assert_eq!(pane.selected_cut_ms(), Some(400_000));
    }
    source.cut_selection = Some((450_000, Moment::Velocity, 0));
    assert!(PaneSession::velocity_comparison(&source).unwrap().cut.is_none());
    source.cut_selection = Some((400_000, Moment::Reflectivity, 0));
    assert!(PaneSession::velocity_comparison(&source).unwrap().cut.is_none());
    source.retained_station = Some("KFWS".into());
    assert!(PaneSession::velocity_comparison(&source).is_none());
}

#[test]
fn recovery_roundtrip_keeps_unsaved_appearance_and_archive_position() {
    let mut view = MapView::new(Some("KFWS".into()), crate::render::mercator::Camera::at_lonlat(-97.3, 32.6, 8.0));
    view.basemap = crate::tiles::BasemapStyle::Dark;
    view.timeline.following = false;
    view.timeline.seek_target = Some(chrono::DateTime::parse_from_rfc3339("2026-09-22T21:00:00Z").unwrap().with_timezone(&chrono::Utc));
    view.thresholds[Moment::Reflectivity.index()] = Some(27.0);
    view.appearance.blend_width = 0.83;
    view.appearance.precision = true;
    view.storm_dir_deg = 90.0;
    view.storm_speed_kt = 50.0;
    view.dealias_override = Some(false);
    let workspace = crate::workspace::Workspace {
        name: "Recovery".into(), panes: vec![crate::workspace::PaneSnap::capture(&view)], active: 0,
        link_cameras: false, link_times: false, overlays_on: vec![], adopt_site: false,
        fields_on: vec![], chrome: None,
    };
    let snapshot = RecoverySnapshot {
        version: 1, session: ModeSession { workspace, panes: vec![PaneSession::capture(&view)], inspector: true },
        analyst: true, playing: vec![true], speed: vec![2.0], loop_enabled: vec![false],
        scene: None,
    };
    let mut back: RecoverySnapshot = serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
    assert!(back.valid());
    assert_eq!(back.session.workspace.panes[0].appearance.blend_width, 0.83);
    assert!(back.session.workspace.panes[0].appearance.precision);
    view.timeline.seek_target = None;
    view.thresholds[Moment::Reflectivity.index()] = None;
    view.storm_dir_deg = 270.0;
    view.storm_speed_kt = 10.0;
    view.dealias_override = Some(true);
    back.session.panes[0].restore(&mut view);
    assert_eq!((view.storm_dir_deg, view.storm_speed_kt), (90.0, 50.0));
    assert_eq!(view.dealias_override, Some(false));
    assert_eq!(view.thresholds[Moment::Reflectivity.index()], Some(27.0));
    assert_eq!(view.timeline.selected_time(), snapshot.session.panes[0].time);
    assert!(back.playing[0]);
    assert_eq!(back.speed[0], 2.0);
    back.start_live("dark");
    assert_eq!(back.session.workspace.panes[0].basemap, "dark");
    back.start_live("");
    assert_eq!(back.session.workspace.panes[0].basemap, "obsidian");
    back.session.workspace.panes[0].basemap = "highway-spine".into();
    back.start_live("highway-spine");
    assert_eq!(back.session.workspace.panes[0].basemap, "highway-spine");
    back.start_live("");
    assert_eq!(back.session.workspace.panes[0].basemap, "obsidian");
    back.session.panes[0].restore(&mut view);
    assert!(view.timeline.following);
    assert_eq!(view.timeline.date, chrono::Utc::now().date_naive());
    assert!(view.timeline.selected_time().is_none());
    assert!(view.recovery_cut.is_none());
    assert!(!back.playing[0]);
    assert_eq!(back.speed[0], 2.0);
    assert_eq!(view.thresholds[Moment::Reflectivity.index()], Some(27.0));
    back.version = 2;
    assert!(!back.valid());
    back.version = 1;
    back.speed.clear();
    assert!(!back.valid());
}

#[test]
fn recovery_preserves_cut_playback_cursor_until_decode() {
    let mut view = MapView::new(None, crate::render::mercator::Camera::at_lonlat(0.0, 0.0, 6.0));
    view.timeline.cut_playback = true;
    view.timeline.cut_index = 3;
    let session: PaneSession = serde_json::from_str(&serde_json::to_string(&PaneSession::capture(&view)).unwrap()).unwrap();
    view.timeline.cut_playback = false;
    view.timeline.cut_index = 0;
    session.restore(&mut view);
    assert!(view.timeline.cut_playback);
    view.timeline.set_cut_count(0);
    assert_eq!(view.timeline.cut_index, 3);
    view.timeline.set_cut_count(5);
    assert_eq!(view.timeline.cut_index, 3);
}

#[test]
fn split_layout_cannot_be_mistaken_for_regular_radar() {
    assert!(ViewMode::for_layout(false, 1) == ViewMode::Radar);
    for panes in [2, 4] {
        assert!(ViewMode::for_layout(false, panes) == ViewMode::Analyst);
        assert!(ViewMode::for_layout(true, panes) == ViewMode::Analyst);
    }
    assert!(ViewMode::for_layout(true, 1) == ViewMode::Analyst);
}

#[test]
fn restores_disabled_threshold_and_archive_time_without_retaining_frames() {
    let mut view = MapView::new(
        Some("KFWS".to_string()),
        crate::render::mercator::Camera::at_lonlat(-97.3, 32.6, 8.0),
    );
    let i = Moment::Reflectivity.index();
    view.thresholds[i] = Some(27.0);
    view.threshold_enabled[i] = false;
    view.timeline.following = false;
    view.timeline.date = chrono::NaiveDate::from_ymd_opt(2026, 9, 22).unwrap();
    let time = chrono::DateTime::parse_from_rfc3339("2026-09-22T21:00:00Z")
        .unwrap().with_timezone(&chrono::Utc);
    view.timeline.seek_target = Some(time);
    view.show_radar = false;
    let saved = PaneSession::capture(&view);
    view.thresholds[i] = Some(16.0);
    view.threshold_enabled[i] = true;
    view.timeline.following = true;
    view.timeline.seek_target = None;
    view.show_radar = true;
    saved.restore(&mut view);
    assert_eq!(view.thresholds[i], Some(27.0));
    assert!(!view.threshold_enabled[i]);
    assert_eq!(view.timeline.selected_time(), Some(time));
    assert!(!view.timeline.following);
    assert!(!view.show_radar);
}
