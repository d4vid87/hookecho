use super::*;

impl HookEchoApp {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_settings(cc, Settings::load())
    }

    pub(crate) fn with_settings(cc: &eframe::CreationContext<'_>, mut settings: Settings) -> Self {
        // Inter in front, Phosphor's icon glyphs behind it (the mobile chrome draws line icons
        // egui's default face has none of), and on native egui's own faces behind both as the
        // fallback for anything Inter's subset dropped. The browser build starts without those
        // fallbacks and fetches them a moment later — see `crate::fonts`.
        cc.egui_ctx.set_fonts(crate::fonts::base());
        #[cfg(target_arch = "wasm32")]
        crate::fonts::spawn_load(cc.egui_ctx.clone());

        #[cfg(not(target_arch = "wasm32"))]
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        #[cfg(not(target_arch = "wasm32"))]
        let spawner = crate::rt::Spawner::new(rt.handle().clone());
        #[cfg(target_arch = "wasm32")]
        let spawner = crate::rt::Spawner::new();

        let render_state = cc.wgpu_render_state.as_ref().expect("wgpu backend");
        // Which GPU actually got picked. One line, at startup, because every performance report
        // is unreadable without it — "the map is choppy" means one thing on a discrete adapter
        // and another on llvmpipe, and nothing in the app said which one was running.
        let renderer_info = {
            let info = render_state.adapter.get_info();
            log::info!(
                "gpu: {} ({:?}, {:?}) driver {}",
                info.name,
                info.device_type,
                info.backend,
                info.driver
            );
            format!("{} ({:?}, {:?}) driver {}", info.name, info.device_type, info.backend, info.driver)
        };
        // Device loss on wasm is unrecoverable from inside the app: WebGPU (Safari 26+) loses
        // devices silently — black canvas, `webglcontextlost` can never fire — and on the WebGL
        // fallback (WebKitGTK) wgpu marks the device lost for gles errors that never surface as
        // a JS context-loss event either (seen on NVIDIA + WebKitGTK: dies at first paint, the
        // page-level handler never fires). Reload is the only recovery on every backend.
        //
        // The page-level recovery handler owns the URL retry throttle for both device and
        // context loss. On a second failure it presents an actionable reload instead of looping.
        #[cfg(target_arch = "wasm32")]
        render_state.device.set_device_lost_callback(|reason, msg| {
            // `Dropped`/`ReplacedCallback` are clean teardown, not failure.
            if !matches!(reason, wgpu::DeviceLostReason::Unknown) {
                return;
            }
            log::error!("wgpu device lost: {msg}");
            let Some(win) = web_sys::window() else { return };
            if let Ok(event) = web_sys::Event::new("hookecho-device-lost") { let _ = win.dispatch_event(&event); }
        });
        #[cfg(not(target_arch = "wasm32"))]
        render_state.device.set_device_lost_callback(|reason, message| {
            if matches!(reason, wgpu::DeviceLostReason::Unknown) {
                log::error!("graphics device lost: {message}");
                if crate::gpu_metrics::report_device_loss() {
                    std::thread::spawn(|| crate::notify::desktop("HookEcho graphics stopped", "Restart HookEcho to restore the graphics device."));
                }
            }
        });
        // The GPU's 2D texture-size cap: desktop/Adreno do 16384, but many mobile GPUs cap at
        // 4096. Field grids (MRMS rotation/AzShear reach 14000 px) are decimated to fit this.
        let max_texture_dim = render_state.device.limits().max_texture_dimension_2d;
        // The raymarched volume is one `VOL3D_N` cubed 3D texture, and not every backend can hold
        // one. Asked once, from the device's own limit, rather than from the target: WebGPU can do
        // this and the WebGL2 fallback cannot, and which of the two a browser gives you is a
        // runtime fact, not a compile-time one. A desktop GL driver old enough to say no gets the
        // same honest answer instead of an empty window.
        let volume3d_supported =
            render_state.device.limits().max_texture_dimension_3d as usize >= VOL3D_N;
        let format = render_state.target_format;
        let device = render_state.device.clone();
        let build_map = move || {
            #[cfg(not(target_arch = "wasm32"))]
            let start = std::time::Instant::now();
            let resources = RenderResources::new(&device, format);
            #[cfg(not(target_arch = "wasm32"))]
            log::info!("perf: pipelines compiled in {} ms", start.elapsed().as_millis());
            resources
        };
        // On phones let UI, radar requests and decoding run during shader compilation.
        // Never hold the egui renderer lock on the worker.
        #[cfg(target_os = "android")]
        let map_builder = Some(std::thread::spawn(build_map));
        {
            let mut w = render_state.renderer.write();
            #[cfg(not(target_os = "android"))]
            w.callback_resources.insert(build_map());
            w.callback_resources.insert(crate::render3d::Volume3dFormat(format));
        }

        // Registering with the StatusNotifier host is a blocking D-Bus round trip; started here
        // so it overlaps the rest of construction instead of sitting in front of the first frame.
        let (tray_rx_init, tray_present_init) = crate::tray::spawn();

        // Three arrangements worth having before you have built any of your own. Once only: the
        // flag is what makes deleting them stick.
        if settings.workspaces.is_empty() && !settings.seeded_workspaces {
            settings.workspaces = crate::workspace::starters();
            settings.seeded_workspaces = true;
            settings.save();
        }
        // Sample terrain at the resolution this user packs at, so a hi-res pack is actually read.
        crate::elevation::set_hires(settings.pack_hires_dem);
        // Retain the live loop plus room for displayed and in-flight scans.
        let scan_cache_cap = RadarLimits::current(&settings).cache_scans;
        // The alert overlay from the last run, minus anything that has expired since. Also seeds
        // the known-warning ids, so a restart during an event doesn't re-banner and re-speak
        // every warning already on the map.
        let seeded_alerts: Vec<GeoFeature> = Vec::new();
        let known_warning_tiers = std::collections::HashMap::new();
        // Zone geometry (county and forecast-zone shapes) never changes, so it outlives the run.
        if let Some(dir) = crate::paths::cache_dir() {
            wxdata::alerts::set_zone_cache_dir(dir);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(root) = crate::paths::cache_dir().map(|dir| dir.join("objects")) {
                wxdata::object_cache::set_native_root(root.clone());
                for family in ["model", "mrms", "satellite", "radar"] {
                    crate::tiles::sweep_later(
                        root.join(family),
                        "weather object cache",
                        if family == "mrms" { 128 } else { 256 } * 1024 * 1024,
                    );
                }
            }
        }
        // Whatever the last run's quiet hours were still holding when it closed.
        let quiet_pending = settings.quiet_pending.clone();
        // The user's cap overrides, before anything that sweeps or reports against them.
        crate::tiles::set_cache_caps(settings.tile_disk_cache_mb, settings.volume_cache_mb);
        // Archived volumes are kept on disk forever within a cap; same startup sweep the tile
        // caches get, for the same reason (mid-session deletion would race the fetch tasks).
        if let Some(root) = crate::paths::cache_dir().map(|d| d.join("volumes")) {
            crate::tiles::sweep_later(root, "volume cache", crate::tiles::volume_cache_bytes());
        }
        // The small caches had no sweep at all: zone geometry and archived RAOB soundings grew
        // for the life of the install. They are small enough that the cap is a tripwire.
        if let Some(dir) = crate::paths::cache_dir() {
            for (sub, label) in [
                ("zones", "zone cache"),
                ("raob", "RAOB cache"),
                ("snapshots", "snapshot cache"),
                ("pficons", "placefile icon cache"),
            ] {
                crate::tiles::sweep_later(dir.join(sub), label, crate::tiles::SMALL_CACHE_BYTES);
            }
        }
        let mut tiles = TileManager::new(spawner.clone());
        let mut vtiles = crate::vector_tiles::VectorTileManager::new(spawner.clone());
        // Tile workers wake the UI the moment a tile is ready; without this a finished tile waits
        // for the next repaint the app happens to want.
        tiles.set_ctx(cc.egui_ctx.clone());
        vtiles.set_ctx(cc.egui_ctx.clone());
        // One small JSON fetch up front: a chase pack can ask for street tiles while a raster
        // basemap is showing, and without the template `pack_jobs` would return nothing.
        // Not on the web, where there are no chase packs and this is one more request racing the
        // radar on the critical path — `request_missing` calls it anyway if vector tiles are used.
        #[cfg(not(target_arch = "wasm32"))]
        vtiles.ensure_template();
        let (msg_tx, msg_rx) = std::sync::mpsc::channel();
        let (loop_encode_tx, loop_encode_rx) = std::sync::mpsc::channel();
        let (overlay_tx, overlay_rx) = std::sync::mpsc::channel();
        // Loaded off the launch path: the snapshot is a few MB of JSON, and parsing it before
        // the first paint bought nothing — it is applied as `OverlayMsg::AlertSeed`, and dropped
        // if the live fetch has already landed by then.
        {
            let tx = overlay_tx.clone();
            spawner.spawn(async move {
                let feats = wxdata::task::blocking(crate::alert_snapshot::load)
                    .await
                    .unwrap_or_default();
                if !feats.is_empty() {
                    let _ = tx.send(OverlayDelivery::Immediate(OverlayMsg::AlertSeed(feats)));
                }
            });
        }
        let (update_tx, update_rx) = std::sync::mpsc::channel();
        let (geocode_tx, geocode_rx) = std::sync::mpsc::channel();
        let (marker_geocode_tx, marker_geocode_rx) = std::sync::mpsc::channel();
        let (ipgeo_tx, ipgeo_rx) = std::sync::mpsc::channel();
        #[cfg(not(target_arch = "wasm32"))]
        drop(ipgeo_tx); // native never asks; the receiver just stays empty
        let (pf_icon_tx, pf_icon_rx) = std::sync::mpsc::channel();
        let (blockage_tx, blockage_rx) = std::sync::mpsc::channel();
        // Every app-level fetch (alerts, overlays, placefiles, radar index) goes through this one.
        // A hung request with no timeout leaves whatever it was loading stuck loading forever.
        let http = crate::platform::http_timeouts(reqwest::Client::builder())
            .build()
            .unwrap_or_default();

        // Open on the saved startup view if set (and its site still resolves), else where the app
        // was last looking, else the default site.
        let resume = settings.start_view.as_ref().or(settings.last_view.as_ref());
        // Nothing to resume means the default site is a guess, not a choice — the browser build
        // improves on it below with the edge's geo-IP.
        #[cfg(target_arch = "wasm32")]
        let opened_on_default =
            !matches!(resume, Some(sv) if resumable_start_view(sv));
        let (start, camera) = match resume {
            Some(sv) if resumable_start_view(sv) => (
                sv.site.clone(),
                Camera {
                    center: (sv.x, sv.y),
                    zoom: sv.zoom,
                    globe: false,
                    pitch_deg: 0.0,
                    bearing_deg: 0.0,
                    north_america: false,
                },
            ),
            _ => {
                let s = settings.default_site.clone();
                let cam = wxdata::sites::site_by_id(&s)
                    .map(|site| Camera::at_lonlat(site.longitude as f64, site.latitude as f64, 8.0))
                    .unwrap_or_else(|| Camera::at_lonlat(-97.28, 35.33, 8.0));
                (s, cam)
            }
        };
        let mut view = MapView::new((!start.is_empty()).then_some(start.clone()), camera);
        view.smooth = settings.smooth_radar;
        // Honor a manual map override, including an intentionally blank map.
        view.basemap = crate::tiles::BasemapStyle::lookup(&settings.basemap)
            .unwrap_or_else(|| settings.colorway.basemap());
        if view.basemap.weather_product_kind().is_some() {
            let style = view.basemap;
            configure_composite_view(&mut view, style);
        }
        view.camera_placed = resume.is_some_and(resumable_start_view);
        let settings_setup_done = settings.setup_done;

        let mut app = Self {
            compass: Default::default(),
            lean_warnings: Default::default(),
            pane_vtiles: (0..crate::workspace::MAX_PANES).map(|_| {
                let mut manager = crate::vector_tiles::VectorTileManager::new(spawner.clone());
                manager.set_ctx(cc.egui_ctx.clone());
                manager
            }).collect(),
            vtiles,
            labels: crate::labelplace::Placer::default(),
            spawner,
            #[cfg(not(target_arch = "wasm32"))]
            _rt: rt,
            tiles,
            ndfd_legends: Default::default(),
            saved: settings.clone(),
            radar_provider: settings.radar_feed,
            settings,
            views: vec![view],
            active: 0,
            pane_bounds: Vec::new(),
            msg_rx,
            msg_tx,
            about_open: false,
            update_state: ui::about_window::UpdateState::Idle,
            update_chip_hidden: false,
            update_tx,
            update_rx,
            geocode_tx,
            geocode_rx,
            marker_geocode_tx,
            marker_geocode_rx,
            #[cfg(target_arch = "wasm32")]
            ipgeo_tx,
            ipgeo_rx,
            chasepack: None,
            pane_shown: std::collections::HashMap::new(),
            pane_lut: std::collections::HashMap::new(),
            pane_upload_tokens: Default::default(),
            linked_playback_wait: None,
            pane_custom_sweep: std::collections::HashMap::new(),
            radar_memory: Default::default(),
            radar_memory_highwater: 0,
            radar_cache_evictions: 0,
            pane_custom_recipe: std::collections::HashMap::new(),
            pane_custom_input: std::collections::HashMap::new(),
            theme_applied: None,
            settings_checked: None,
            frame_nr: 0,
            palette_cache: None,
            vlabel_cache: vec![None; crate::workspace::MAX_PANES],
            nowcast_cache: None,
            tds_cache: None,
            tbss_cache: None,
            zdr_cache: None,
            couplet_cache: None,
            celltrack_cache: LruCache::new(NonZeroUsize::new(48).unwrap()),
            tracks_cache: None,
            show_local_tracks: false,
            site_dialog: None,
            firstrun: {
                let mut w = ui::firstrun::FirstRun::default();
                // Never in an embed: the host page already chose the site, and its storage is
                // partitioned, so "first run" would be every run — a setup dialog over someone
                // else's dashboard panel, forever.
                if !LIGHTWEIGHT_VIEWER && !settings_setup_done && !is_embed() {
                    w.start();
                }
                w
            },
            tour: Default::default(),
            setup: None,
            layout_draft: None,
            instrument_plan: None,
            quick_start_offer: false,
            tour_anchors: Default::default(),
            settings_window: Default::default(),
            palettes: Palettes::default(),
            live_stream: None,
            live_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            last_stream_attempt: None,
            // DVR: retain a deep buffer of decoded volumes so instant replay serves recent frames
            // from RAM without re-downloading (~30 volumes ≈ 2.5 h at a 5-min cadence).
            // Phones can't hold a 2.5 h DVR buffer of decoded volumes — each is tens of MB and
            // Android kills the process long before the LRU fills.
            // On Android the cap used to be 6 against a 10-frame loop window, so every wrap of the
            // loop missed on every frame and re-downloaded the whole thing, forever. It has to
            // hold the window plus the head and the frame being fetched.
            prefetching: Arc::new(Mutex::new(PrefetchBook::new())),
            voice: Default::default(),
            map_keys: Default::default(),
            autoplay_pending: cfg!(target_arch = "wasm32"),
            boot_at: Instant::now(),
            scan_loads: Default::default(),
            scan_cache: LruCache::new(NonZeroUsize::new(scan_cache_cap).unwrap()),
            http,
            overlay_rx,
            overlay_tx,
            overlay_requests: std::sync::Mutex::new(RequestBook::default()),
            filters: OverlayFilters::default(),
            // Seeded from the last run so a restart mid-outbreak draws the warnings that are
            // already on the ground, and doesn't re-banner them as new (see `alert_snapshot`).
            alert_features: seeded_alerts,
            alert_coverage: AlertCoverage::default(),
            alert_retry_at: None,
            arch_warns: LruCache::new(NonZeroUsize::new(50).unwrap()),
            arch_warning_windows: LruCache::new(NonZeroUsize::new(12).unwrap()),
            arch_warning_requests: ArchiveWarningRequests::default(),
            warning_timeline: warning_timeline::WarningTimeline::default(),
            archive_warning_generation: 0,
            arch_lsr: LruCache::new(NonZeroUsize::new(50).unwrap()),
            arch_lsr_inflight: None,
            arch_lsr_retry: None,
            outlook_layers: Default::default(),
            outlook_context: None,
            fire_weather_features: Vec::new(),
            cpc_features: Vec::new(),
            md_features: Vec::new(),
            watch_features: Vec::new(),
            wssi_features: Vec::new(),
            winter_snow_features: Vec::new(),
            winter_ice_features: Vec::new(),
            ero_features: Vec::new(),
            ero_loaded: None,
            ero_issues: Vec::new(),
            show_mping: false,
            mping_reports: Vec::new(),
            mping_last_fetch: None,
            show_recon: false,
            recon: Vec::new(),
            recon_last_fetch: None,
            tropical_wind_kt: None,
            tropical_surge: false,
            show_pireps: false,
            pireps: Vec::new(),
            pirep_last_fetch: None,
            show_probsevere: false,
            probsevere: Vec::new(),
            probsevere_last_fetch: None,
            overlays: Vec::new(),
            overlay_gen: 0,
            alert_overlay_index: 0,
            pane_overlays: Default::default(),
            pane_warning_meshes: Default::default(),
            pane_overlay_revision: 0,
            field_atlas: Default::default(),
            built_gen: u64::MAX,
            built_zoom_bucket: i32::MIN,
            built_placefile_bucket: [0; 2],
            built_theme: crate::settings::Theme::Dark,
            built_alert_style: (Default::default(), None),
            pending_overlay: None,
            overlay_ready: false,
            overlay_last_fetch: None,
            detail: None,
            next_detail_photo: 0,
            cell_popup: None,
            marker_popup: None,
            global_model: wxdata::global::GlobalModel::default(),
            global_fcst_hour: 0,
            analysis_source: wxdata::rtma::Source::Rtma,
            global_layer_key: std::collections::HashMap::new(),
            gefs_distribution: None,
            gefs_postage: None,
            diff_field: crate::fielddiff::DiffField::default(),
            diff_valid: None,
            diff_grid: None,
            goto_poll: None,
            #[cfg(target_arch = "wasm32")]
            last_goto_hash: None,
            diff_key: None,
            sounding_at: None,
            zone_pts: Vec::new(),
            zone_naming: None,
            zone_popup: None,
            pending_spotter: None,
            video_player: None,
            camera_replay: crate::camera_replay::State::default(),
            cells_window: Default::default(),
            help_hub: Default::default(),
            rules_window: Default::default(),
            drawer: Default::default(),
            popovers: Default::default(),
            verify_window: Default::default(),
            verify_rx: None,
            xsection_moment: Moment::Reflectivity,
            follow_cell: None,
            follow_notice: None,
            warning_popup: None,
            warning_context: warning_context::WarningContext::default(),
            storm_inspector: storm_inspector::StormInspector::load(),
            environment_tools: environment_tools::EnvironmentalTools::default(),
            visible_alerts: None,
            radar_issues: Default::default(),
            hrrr_layer_hour: std::collections::HashMap::new(),
            storm_cells: Vec::new(),
            cell_warnings: CellWarningCache::default(),
            ui_scale_applied: -1.0,
            ime_shown: false,
            pending_paste: None,
            paste_target: None,
            placefiles: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            replay_placefiles: None,
            placefile_gates: None,
            placefile_label_cache: None,
            placefile_window: Default::default(),
            last_viewport: (1000.0, 800.0),
            tool: MapTool::default(),
            measure: Vec::new(),
            manual_storm_track: ManualStormTrack::default(),
            region_points: Vec::new(),
            region_analysis: None,
            region_pending_field: None,
            radar_scatter: None,
            radar_time_series: None,
            detector_history: std::collections::VecDeque::new(),
            detector_history_key: None,
            strokes: Vec::new(),
            draw_eraser: false,
            draw_erase_last: None,
            draw_undo: Vec::new(),
            draw_redo: Vec::new(),
            draw_gesture_active: false,
            route_waypoints: Vec::new(),
            routes: Vec::new(),
            route_rx: None,
            draw_color: DRAW_COLORS[0],
            draw_width: 6.0,
            marker_window: Default::default(),
            event_window: Default::default(),
            chase_replay: Default::default(),
            palette_editor: Default::default(),
            digest_window: Default::default(),
            digest_rx: None,
            sounding_abort: None,
            sounding_window: Default::default(),
            sounding_rx: None,
            objective_sounding_rx: None,
            objective_sounding: None,
            objective_sounding_abort: None,
            raob_rx: None,
            chase_mode: false,
            spoke_pos: None,
            recent_hits: Vec::new(),
            chase_pos: None,
            chase_track: crate::chaselog::Track::default(),
            warmed_site: None,
            climo_tracks: None,
            climo_rx: None,
            climo_hits: Vec::new(),
            climo_center: None,
            climo_open: false,
            climo_loading: false,
            climo_error: None,
            climo_pending_query: None,
            climo_warn: None,
            climo_warn_rx: None,
            chase_applied: None,
            gps_rx: None,
            sync_tokens: crate::cloud::Tokens::load(),
            sync_state: crate::cloud::SyncState::load(),
            sync_login: None,
            sync_status: String::new(),
            sync_session: crate::cloud::SyncSession::default(),
            sync_checked: None,
            share: None,
            peers: std::collections::HashMap::new(),
            share_sent: None,
            goes: Vec::new(),
            glm_fed_prev: None,
            #[cfg(target_os = "android")]
            widget_shot_at: None,
            #[cfg(target_os = "android")]
            widget_writer: Arc::new(tokio::sync::Semaphore::new(1)),
            snapshot_push: None,
            rotation_alerted: std::collections::HashMap::new(),
            last_chime: None,
            quiet_queue: std::sync::Mutex::new(quiet_pending),
            rollup: std::sync::Mutex::default(),
            was_quiet: false,
            screenshot_pending: None,
            share_card: None,
            share_card_capture_frames: 0,
            studio_aspect: 0,
            loop_export: None,
            loop_encoding: None,
            import_pending: None,
            loop_encode_tx,
            loop_encode_rx,
            link_cameras: false,
            link_times: false,
            lock_source_frame: false,
            linked_probe: None,
            analysis_focus: false,
            analysis_pin: None,
            analysis_pick: false,
            velocity_pins: velocity_pins::VelocityPins::default(),
            radar_comparison: radar_compare::RadarComparison::default(),
            storm_history: storm_history::StormHistory::default(),
            radar_inspection: radar_inspection::RadarInspection::default(),
            mini_loop: false,
            #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
            mini_cam: None,
            #[cfg(not(target_arch = "wasm32"))]
            crash_report: crate::crash::take_report(),
            #[cfg(target_arch = "wasm32")]
            crash_report: None,
            cells_site: None,
            cell_trends: std::collections::HashMap::new(),
            pane_fields: Default::default(),
            fields: crate::render::FieldLayer::draw_order()
                .map(|l| (l, FieldState::default()))
                .collect(),
            mrms_loops: Vec::new(),
            rotation_minutes: 30,
            reflectivity_trail: wxdata::trail::ExtremaTrail::new(
                30,
                35.0,
                wxdata::trail::Mode::Maximum,
            )
            .expect("valid reflectivity trail defaults"),
            reflectivity_trail_result: None,
            reflectivity_trail_minutes: 30,
            reflectivity_trail_threshold: 35.0,
            hail_minutes: 1440,
            hail_threshold_inches: 0,
            env_cape_ml: false,
            env_srh_km: 3,
            derived_key: None,
            snow_hours: 24,
            snow_fetched: None,
            freezing: FreezingLevelCache::default(),
            show_metar: false,
            metars: Vec::new(),
            tafs: Default::default(),
            metar_last_fetch: None,
            metar_bounds: None,
            show_gauges: false,
            gauges: Vec::new(),
            gauge_last_fetch: None,
            gauge_bounds: None,
            contour_kind: ContourKind::Off,
            contours: Vec::new(),
            contour_valid: None,
            contour_last_fetch: None,
            contour_fetched_kind: None,
            env_model: wxdata::hrrr::Model::Hrrr,
            show_tropical: true,
            tropical: None,
            tropical_last_fetch: None,
            show_outages: true,
            outage_features: Vec::new(),
            outages_last_fetch: None,
            show_cappi: false,
            cappi_alt_km: 3.0,
            cappi_tex: None,
            cappi_key: None,
            hrrr_fcst_hour: 1,
            refs_fcst_hour: 1,
            refs_dbz_threshold: 40,
            refs_key: None,
            hrrr_fetched_hour: None,
            national_loop: national_loop::ForecastLoop::default(),
            national_timeline: national_timeline::Timeline::default(),
            hrrr_run: None,
            hrrr_valid: None,
            hrrr_last_fetch: None,
            hrrr_by_timeline: false,
            tray_rx: tray_rx_init,
            tray_state: crate::tray::TrayState::default(),
            tray_present: tray_present_init,
            really_quit: false,
            show_storm_reports: false,
            storm_reports: Vec::new(),
            reports_last_fetch: None,
            show_aviation: false,
            aviation_features: Vec::new(),
            aviation_last_fetch: None,
            precip_flag_grid: None,
            precip_flag_gen: 0,
            show_tfr: false,
            tfr_features: std::collections::HashMap::new(),
            tfr_last_fetch: None,
            tfr_pending: 0,
            afd_open: false,
            afd: None,
            afd_error: None,
            afd_busy: false,
            afd_rx: None,
            cpc_discussion: ui::cpc_discussion_window::CpcDiscussionWindow::default(),
            cpc_discussion_rx: None,
            fire_weather_discussion: ui::fire_weather_discussion_window::FireWeatherDiscussionWindow::default(),
            fire_weather_discussion_rx: None,
            ero_discussion: ui::ero_discussion_window::EroDiscussionWindow::default(),
            ero_discussion_rx: None,
            tropical_window: ui::tropical_window::TropicalWindow::default(),
            tropical_text_rx: None,
            show_range_rings: false,
            show_scan_boundary: false,
            show_scan_progress: false,
            show_radar_sites: true,
            show_blockage: false,
            blockage_tex: None,
            blockage_pending: None,
            blockage_rx,
            blockage_tx,
            // Map-first by default on both platforms: the floating chrome covers the common paths,
            // and the full toolbox is one "Advanced" tap away.
            chrome_rect: egui::Rect::EVERYTHING,
            layers_query: String::new(),
            panel_open: false,
            analyst_open: false,
            analyst_inspector_open: true,
            radar_session: None,
            analyst_session: None,
            workspace_return_session: None,
            recovery_json: None,
            #[cfg(not(target_arch = "wasm32"))]
            persistence: crate::persistence::Writer::new(cc.egui_ctx.clone()),
            #[cfg(not(target_arch = "wasm32"))]
            queued_settings: None,
            #[cfg(target_arch = "wasm32")]
            browser_gis_pending: None,
            #[cfg(target_arch = "wasm32")]
            browser_settings_retry: None,
            #[cfg(not(target_arch = "wasm32"))]
            queued_recovery: None,
            #[cfg(not(target_arch = "wasm32"))]
            persistence_focused: true,
            undo_history: Default::default(),
            undo_suspended: false,
            interaction_history: Default::default(),
            active_workspace: None,
            panel_section: PanelSection::Radar,
            basemap_open: false,
            sidebar_focus_search: false,
            show_cheatsheet: false,
            capture_key: false,
            place_query: String::new(),
            place_status: None,
            save_offer: None,
            geocode_nav: None,
            geocode_request_next: 0,
            layer_window_open: false,
            pf_icon_tex: std::collections::HashMap::new(),
            pf_icon_rx,
            pf_icon_tx,
            initial_layout_pending: false,
            phone_active: false,
            mobile_chrome_hidden: false,
            last_tap: None,
            last_site_tap: None,
            station_inspector_due: None,
            tap_zoom: None,
            box_zoom: None,
            mobile_occlusion: Vec::new(),
            last_gesture_end: None,
            show_spotters: false,
            show_webcams: false,
            show_stream_dashboard: false,
            show_chaser_dashboard: false,
            stream_inside_warnings: false,
            webcams: Vec::new(),
            show_fires: false,
            fire_perims: Vec::new(),
            fire_incidents: Vec::new(),
            fire_bounds: None,
            fire_refresh: Default::default(),
            show_aqi: false,
            aqi: Vec::new(),
            aqi_bounds: None,
            aqi_last_fetch: None,
            webcam_bounds: None,
            webcam_last_fetch: None,
            webcam_detail_last_fetch: None,
            show_stations: false,
            stations: Default::default(),
            station_last_poll: None,
            station_last_center: None,
            station_last_regional: None,
            ppef_last_fetch: None,
            dotcam_bounds: None,
            dotcam_last_fetch: None,
            dotcam_detail_last_fetch: None,
            #[cfg(not(target_arch = "wasm32"))]
            nwr: None,
            nwr_pick: String::new(),
            show_dat: false,
            dat_points: Vec::new(),
            dat_tracks: Vec::new(),
            dat_request: DamageSurveyRequest::default(),
            mosaic_sites: Vec::new(),
            mosaic_oldest: None,
            mosaic_provenance: None,
            mosaic_bounds: None,
            spotters: Vec::new(),
            chaser_video_checks: std::collections::HashMap::new(),
            spotters_last_fetch: None,
            radar_site_status: None,
            radar_site_status_last_fetch: None,
            show_sensors: false,
            sensor_data: None,
            sensor_history: Default::default(),
            sensor_site: None,
            sensor_last_fetch: None,
            sensor_hrrr_station: None,
            sensor_hrrr_last_fetch: None,
            sensor_rtma_station: None,
            sensor_rtma_last_fetch: None,
            sensor_gfs_station: None,
            sensor_gfs_last_fetch: None,
            show_hodo: false,
            hodo_data: Vec::new(),
            hodo_history: std::collections::VecDeque::new(),
            hodo_tab: Default::default(),
            forecast_open: false,
            forecast_history: Default::default(),
            forecast_history_fetch: None,
            forecast_at: None,
            forecast_label: None,
            forecast_marker: None,
            forecast_state: ui::forecast_window::State::Loading,
            forecast_rx: None,
            ndfd_probe_rx: None,
            forecast_cache: std::collections::HashMap::new(),
            forecast_obs_rx: None,
            forecast_obs_cache: std::collections::HashMap::new(),
            minute_profile: None,
            minute_key: None,
            rain_detector: Default::default(),
            rain_key: None,
            glm_fed_last: None,
            rules_key: None,
            rules_fired: std::collections::HashMap::new(),
            rain_eta: Vec::new(),
            show_fronts: false,
            fronts: None,
            fronts_last_fetch: None,
            show_jet_stream: true,
            jet_stream: None,
            jet_last_fetch: None,
            show_glm: false,
            show_strikes: false,
            strikes: std::collections::VecDeque::new(),
            glm: std::sync::Arc::new(std::sync::Mutex::new(wxdata::glm::GlmFeed::new(15))),
            glm_last_poll: None,
            glm_polling: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            show_wind: false,
            wind: None,
            wind_level: wxdata::hrrr::WindLevel::Surface,
            wind_particles: std::collections::HashMap::new(),
            wind_on_gpu: std::env::var("HOOKECHO_CPU_WIND").is_err(),
            wind_uploaded: None,
            wind_fetched: None,
            wind_last_fetch: None,
            wind_inflight: None,
            wind_last_frame: None,
            wind_dt: 0.0,
            hodo_site: None,
            hodo_last_fetch: None,
            obs_mode: program_output().is_some(),
            #[cfg(target_arch = "wasm32")]
            program_scene_applied: false,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            broadcast: Default::default(),
            blend_job: None,
            forecast_tools: Default::default(),
            weather_layers: Default::default(),
            map_tools: Default::default(),
            monitor: None,
            forecast_briefing: Default::default(),
            forecast_lab: Default::default(),
            embed: is_embed(),
            embed_live: false,
            last_input: Instant::now(),
            gesture_live: false,
            map_input_active: false,
            map_upload_budget: crate::map_work::UploadBudget::frame(false),
            #[cfg(not(target_arch = "wasm32"))]
            perf: PerfReadout::new(),
            renderer_info,
            #[cfg(target_os = "android")]
            map_builder,
            #[cfg(target_arch = "wasm32")]
            last_posted: None,
            obs_tour: false,
            obs_tour_last: None,
            obs_tour_idx: 0,
            known_warning_tiers,
            local_warnings: Default::default(),
            warning_pulse: Default::default(),
            warning_tones: Default::default(),
            warnings_seeded: false,
            spoken_alerts: crate::spoken_alerts::SpokenAlerts::default(),
            spoken_check: None,
            lightning_alerted: std::collections::HashMap::new(),
            tds_alerted: Vec::new(),
            rot_active: false,
            warning_banners: Vec::new(),
            toasts: Vec::new(),
            settings_save_error: None,
            adaptive: Default::default(),
            feed_errors_told: std::collections::HashMap::new(),
            show_alert_panel: false,
            xsection_pts: Vec::new(),
            xsection: None,
            xsection_tex: None,
            xsection_beams: true,
            marker_icon_tex: Default::default(),
            show_3d: false,
            vol3d: Default::default(),
            vol3d_finished: None,
            vol3d_job: None,
            vol3d_range: (-30.0, 80.0),
            vol3d_pending: None,
            max_texture_dim,
            volume3d_supported,
        };
        app.restore_overlay_settings();
        app.palettes.reload(&app.settings.palette_paths());
        crate::platform::restore_background_alerts(app.settings.background_alerts);
        crate::platform::set_battery_saver(app.settings.battery_saver);
        // The broker is publish-only and reconnects on its own, so it starts here and is never
        // stopped; changing the setting takes a restart, same as the tray.
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        crate::mqtt::spawn(&app.settings, true);
        // Point the speech path at Piper before anything can speak.
        #[cfg(not(target_arch = "wasm32"))]
        crate::speech::set_piper(&app.settings.piper_path, &app.settings.piper_voice);
        // The receiver on the dash does not need a click every morning.
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        if app.settings.gps_autoconnect {
            app.connect_gpsd();
        }
        #[cfg(target_arch = "wasm32")]
        let graphics_relaunch = web_sys::window().and_then(|window| window.location().search().ok())
            .is_some_and(|search| search.trim_start_matches('?').split('&').any(|part| part.split('=').next() == Some("relaunched")));
        #[cfg(not(target_arch = "wasm32"))]
        let graphics_relaunch = false;
        #[cfg(target_arch = "wasm32")]
        let mut recovered_session = false;
        if !app.embed && (app.settings.start_view.is_none() || graphics_relaunch) {
            if let Some(json) = crate::recovery::load() {
                if let Ok(mut snapshot) = serde_json::from_str::<RecoverySnapshot>(&json) {
                    if snapshot.valid() {
                        snapshot.start_live(&app.settings.basemap);
                        app.restore_mode_session(snapshot.session, &cc.egui_ctx);
                        if let Some(scene) = snapshot.scene {
                            app.restore_scene_state(*scene);
                        }
                        #[cfg(target_arch = "wasm32")]
                        { recovered_session = true; }
                        app.analyst_open = snapshot.analyst;
                        for (i, view) in app.views.iter_mut().enumerate() {
                            view.timeline.playing = snapshot.playing.get(i).copied().unwrap_or(false);
                            view.timeline.speed = snapshot.speed.get(i).copied().unwrap_or_else(||
                                app.settings.source_animation_speeds.get(crate::settings::AnimationSource::Radar));
                            view.timeline.loop_enabled = snapshot.loop_enabled.get(i).copied().unwrap_or(true);
                        }
                        app.recovery_json = Some(json);
                    }
                }
            }
        }
        // Set live defaults before resolving a link. Going to the live head afterwards would
        // silently replace a shared archive scan on the first load.
        if LIGHTWEIGHT_VIEWER {
            app.start_lightweight(&cc.egui_ctx);
        }
        // Recovery is only a fallback. A user-directed link or pending notification must win
        // over the saved session; otherwise its camera is restored after the link is applied and
        // the permalink writer promptly replaces the requested URL with that stale view.
        if app.worldwide_view() { app.discover_worldwide_providers(&cc.egui_ctx); }
        app.apply_goto_env(&cc.egui_ctx);
        app.drain_goto_file(&cc.egui_ctx);
        #[cfg(target_arch = "wasm32")]
        app.apply_goto_hash(&cc.egui_ctx, true);
        #[cfg(target_arch = "wasm32")]
        if opened_on_default && !recovered_session && !app.tour.open && app.settings.last_view.is_none() {
            app.locate_by_ip(&cc.egui_ctx.clone());
        }
        // Not on the web: this is a burst of six fetches, and on the one thread a browser gives
        // us they queue ahead of the radar the visitor actually came for. The periodic refresh in
        // `update` picks them up a moment later, once there is radar on screen.
        #[cfg(not(target_arch = "wasm32"))]
        app.fetch_overlays(&cc.egui_ctx.clone());
        app
    }

    /// Check the installed release channel once per session.
    pub(super) fn check_for_update(&mut self, ctx: &egui::Context) {
        if self.update_state != ui::about_window::UpdateState::Idle {
            return;
        }
        self.update_state = ui::about_window::UpdateState::Checking;
        let http = self.http.clone();
        let tx = self.update_tx.clone();
        let ctx2 = ctx.clone();
        self.spawner.spawn(async move {
            let _ = tx.send(ui::about_window::check(&http).await);
            ctx2.request_repaint();
        });
    }
}
