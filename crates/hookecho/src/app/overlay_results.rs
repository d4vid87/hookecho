use super::*;

const ALERT_RETRY: Duration = Duration::from_secs(30);

impl HookEchoApp {
    pub(super) fn poll_overlays(&mut self) {
        crate::prof_scope!("poll_overlays");
        let mut changed = false;
        while let Ok(delivery) = self.overlay_rx.try_recv() {
            let msg = match delivery {
                OverlayDelivery::Immediate(msg) => {
                    if let OverlayMsg::RegisteredField(layer, frame, _) = &msg {
                        let lane = RequestLane::Field(*layer);
                        let mut requests = self
                            .overlay_requests
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if let Some(generation) = requests.start(lane.clone(), 0) {
                            requests.finish(&lane, generation, None, Some(frame.stamp.valid_time));
                        }
                    }
                    msg
                }
                OverlayDelivery::AlertPreview { generation, mut features } => {
                    // No feed completion, notification or snapshot until the final result.
                    let current = self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                        .is_current(&RequestLane::Feed("Weather alerts"), generation);
                    if current {
                        let now = Utc::now();
                        features.retain(|f| alerts::event_enabled(&f.title, &self.settings.optional_alert_events)
                            && f.alert.as_ref().and_then(|a| a.expires).is_none_or(|end| end > now));
                        self.alert_features = features;
                        self.lean_warning_feed_changed();
                        changed = true;
                    }
                    continue;
                }
                OverlayDelivery::MrmsFrame { layer, at, generation, frame } => {
                    if self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                        .is_current(&RequestLane::Field(layer), generation)
                    {
                        self.apply_mrms_history_frame(layer, at, generation, *frame);
                    }
                    continue;
                }
                OverlayDelivery::Fetched {
                    lane,
                    generation,
                    result,
                } => {
                    let data_time = match &result {
                        Ok(OverlayMsg::RegisteredField(_, frame, _)) | Ok(OverlayMsg::PaneField(_, _, frame, _))
                        | Ok(OverlayMsg::MrmsMeasurement(_, frame)) => {
                            Some(frame.stamp.valid_time)
                        }
                        Ok(OverlayMsg::MrmsHistory(_, _, time)) => Some(*time),
                        Ok(OverlayMsg::FreezingLevels(_, levels)) => Some(levels.valid_time),
                        Ok(OverlayMsg::JetStream(jet)) => Some(jet.run),
                        _ => None,
                    };
                    let current = self
                        .overlay_requests
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .finish(
                            &lane,
                            generation,
                            overlay_result_error(&result),
                            data_time,
                        );
                    if !current {
                        log::debug!("discarding stale {} reply", lane.label());
                        continue;
                    }
                    if lane == national_loop::LANE {
                        match result {
                            Ok(OverlayMsg::RegisteredField(_, frame, display)) => self.cache_national_hour(frame, display),
                            Err(error) => log::debug!("HRRR loop: {error}"),
                            _ => unreachable!("HRRR loop expects a registered grid"),
                        }
                        self.national_loop.finish_request();
                        continue;
                    }
                    if let Some(part) = FireLayer::BOTH.into_iter().find(|part| lane == part.lane()) {
                        self.fire_refresh[part as usize].finish(Instant::now(), result.is_ok());
                    }
                    match result {
                        Ok(msg) => msg,
                        Err(err) => {
                            // National layer rows already report failures inline. A second
                            // notice with the upstream URL blocks map gestures on phones.
                            if lane == jet_stream::LANE || (self.lean_national_active()
                                && lane == RequestLane::Feed("Surface analysis")) {
                                log::warn!("{}: {err}", lane.label());
                                continue;
                            }
                            if lane == RequestLane::Feed("Weather alerts") {
                                self.alert_retry_at = Some(Instant::now() + ALERT_RETRY);
                                self.warning_pulse.quiet_next();
                                self.warning_tones.quiet_next();
                            }
                            if let RequestLane::MrmsMeasurement(layer) = lane {
                                if let Some(state) = self.fields.get_mut(&layer) {
                                    if matches!(state.mrms_measurement, Some(MrmsMeasurement::Loading)) {
                                        state.mrms_measurement = Some(MrmsMeasurement::Retry(Instant::now() + Duration::from_secs(15)));
                                    }
                                }
                                log::debug!("Cannot prepare selected MRMS measurement: {err}");
                                continue;
                            }
                            if let RequestLane::ArchiveWarnings(slot) = &lane {
                                self.arch_warning_requests.finish(*slot, Some(Instant::now() + Duration::from_secs(15)));
                            }
                            if lane == RequestLane::Feed("Archived storm reports") {
                                self.arch_lsr_retry = self.arch_lsr_inflight.take()
                                    .map(|bucket| (bucket, Instant::now() + Duration::from_secs(15)));
                            }
                            if lane == RequestLane::Feed("Damage surveys") {
                                self.dat_request.fail(Instant::now());
                            }
                            if let RequestLane::Field(layer) = &lane {
                                if let Some(loop_state) = self.mrms_loops.iter_mut().find(|state| state.layer == *layer) {
                                    loop_state.error = Some(err.clone());
                                    loop_state.loading = false;
                                    let forward = loop_state.follow_from.take().is_some();
                                    let backward = loop_state.backward_from.take().is_some();
                                    if forward || backward {
                                        loop_state.playing = false;
                                    }
                                }
                            }
                            note_feed_error(lane.label(), err);
                            continue;
                        }
                    }
                }
            };
            match msg {
                OverlayMsg::AlertSeed(mut f) => {
                    f.retain(|feature| alerts::event_enabled(&feature.title, &self.settings.optional_alert_events));
                    for (alert, _) in warning_events(&f) {
                        record_warning_tier(&mut self.known_warning_tiers, alert);
                    }
                    if self.alert_features.is_empty() {
                        self.alert_features = f;
                    }
                }
                OverlayMsg::Alerts(mut f, coverage) => {
                    self.alert_retry_at = (!coverage.nws_zones).then(|| Instant::now() + ALERT_RETRY);
                    let recovering = self.alert_coverage.nws_backup;
                    self.alert_coverage = coverage;
                    f.retain(|feature| alerts::event_enabled(&feature.title, &self.settings.optional_alert_events));
                    let now = Utc::now();
                    f.retain(|feature| feature.alert.as_ref()
                        .is_none_or(|alert| alert.expires.is_none_or(|expires| expires > now)));
                    if coverage.nws_backup {
                        // GIS snapshots may lag CAP or lack revision identifiers. Never publish
                        // cancellations, sound alerts or overwrite the last good snapshot from one.
                        self.warning_pulse.quiet_next();
                        self.warning_tones.quiet_next();
                        self.warnings_seeded = false;
                        self.alert_features = f;
                        self.lean_warning_feed_changed();
                        changed = true;
                        continue;
                    }
                    self.update_warning_tones(&f, now);
                    if LIGHTWEIGHT_VIEWER {
                        self.lean_warning_feed_changed();
                    } else {
                        self.warning_pulse.observe(&f, Instant::now(), now,
                            self.settings.reduce_motion || ui::motion::reduced());
                        self.detect_new_warnings(&f);
                    }
                    self.local_warnings.update(&f, &self.settings.markers, now, self.warnings_seeded && !recovering);
                    if !recovering {
                        self.warning_context.remember_revisions(&self.alert_features, &f);
                    }
                    self.refresh_live_bulletin(&f);
                    #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
                    crate::mqtt::publish_local_warnings(self.settings.markers.iter().find(|marker| marker.home), &f, now);
                    crate::alert_snapshot::save(&f);
                    self.alert_features = f;
                }
                OverlayMsg::Mds(f) => self.md_features = f,
                OverlayMsg::Watches(f) => self.watch_features = f,
                OverlayMsg::Mping(r) => self.mping_reports = r,
                OverlayMsg::Pireps(p) => self.pireps = p,
                OverlayMsg::Recon(o) => self.recon = o,
                OverlayMsg::Ero(day, key, f) => {
                    if day == self.filters.ero_day && key == self.filters.ero_archive {
                        self.ero_loaded = Some((day, key));
                        self.ero_features = f;
                    }
                }
                OverlayMsg::EroIssues(issues) => self.ero_issues = issues,
                OverlayMsg::Wssi(day, f) => {
                    // A day change in flight must not overwrite the day now selected.
                    if day == self.filters.wssi_day {
                        self.wssi_features = f;
                    }
                }
                OverlayMsg::WinterProb(day, kind, features) => {
                    match kind {
                        wxdata::winter_prob::Kind::Snow if day == self.filters.winter_snow_day => self.winter_snow_features = features,
                        wxdata::winter_prob::Kind::Ice if day == self.filters.winter_ice_day => self.winter_ice_features = features,
                        _ => {},
                    }
                }
                OverlayMsg::Outlook(day, kind, layer) => {
                    if day == self.filters.outlook_day && kind == self.outlook_kind_for_day() && (1..=8).contains(&day) {
                        self.outlook_layers[(day - 1) as usize] = Some((kind, Arc::new(layer)));
                    }
                }
                OverlayMsg::FireWeather(day, kind, f) => {
                    if day == self.filters.fire_weather_day && kind == self.filters.fire_weather_kind {
                        self.fire_weather_features = f;
                    }
                }
                OverlayMsg::Cpc(period, variable, f) => {
                    if self.filters.cpc_period == Some(period) && self.filters.cpc_variable == variable {
                        self.cpc_features = f;
                    }
                }
                OverlayMsg::Cells(site, cells) => {
                    // Keep only if still the active site.
                    if self.views[self.active].site.as_deref() == Some(site.as_str()) {
                        // Reset trend history on a site change; append this volume's samples.
                        if self.cells_site.as_deref() != Some(site.as_str()) {
                            self.cell_trends.clear();
                        }
                        for c in &cells {
                            if c.id.is_empty() {
                                continue;
                            }
                            let hist = self.cell_trends.entry(c.id.clone()).or_default();
                            let sample = ui::cell_window::CellSample {
                                vil: c.vil,
                                top: c.top_kft,
                                dbz: c.max_dbz,
                            };
                            // Skip a duplicate of the last sample (same volume re-fetched).
                            if hist.last().is_none_or(|s| {
                                (s.vil, s.top, s.dbz) != (sample.vil, sample.top, sample.dbz)
                            }) {
                                hist.push(sample);
                                if hist.len() > 40 {
                                    hist.remove(0);
                                }
                            }
                        }
                        // Cell ids churn every volume, and the map only ever grew — an entry
                        // per cell the radar has ever named, for as long as the site is the same.
                        // Keep the ones this volume still has.
                        self.cell_trends
                            .retain(|id, _| cells.iter().any(|c| &c.id == id));
                        self.storm_cells = cells;
                        self.cells_site = Some(site);
                        self.update_follow();
                    }
                }
                OverlayMsg::Placefile(url, pf) => {
                    if let Some(lp) = self.placefiles.iter_mut().find(|lp| lp.url == url) {
                        lp.pf = pf;
                        lp.loaded = true;
                        lp.error = None;
                        lp.last_fetch = Some(Instant::now());
                        self.invalidate_placefiles();
                    }
                }
                OverlayMsg::PlacefileError(url, err) => {
                    log::warn!("{url}: {err}");
                    if let Some(lp) = self.placefiles.iter_mut().find(|lp| lp.url == url) {
                        lp.error = Some(err);
                        lp.last_fetch = Some(Instant::now());
                    }
                }
                OverlayMsg::Field(layer, field) => {
                    if layer == crate::render::FieldLayer::Lightning {
                        self.check_lightning_proximity(&field);
                    }
                    // The precipitation-type grid is kept, not just uploaded: the radar tint
                    // reads it per fragment, and the layer it belongs to may well be hidden.
                    if layer == crate::render::FieldLayer::PrecipType {
                        self.precip_flag_grid = Some(std::sync::Arc::new(PrecipGrid::new(&field)));
                        self.precip_flag_gen = self.precip_flag_gen.wrapping_add(1);
                    }
                    let upload = self.field_upload(layer, &field);
                    if let Some(s) = self.fields.get_mut(&layer) {
                        s.queue_field_upload(layer, upload, self.palettes.gen);
                    }
                }
                OverlayMsg::RegisteredField(layer, frame, display) => {
                    if layer == crate::render::FieldLayer::Hrrr {
                        self.hrrr_run = frame.stamp.run_time;
                        self.hrrr_valid = Some(frame.stamp.valid_time);
                    }
                    if layer == crate::render::FieldLayer::Mrms
                        && self.field_wanted(crate::render::FieldLayer::MrmsReflectivityTrail)
                    {
                        match self
                            .reflectivity_trail
                            .push(frame.field().decimated_display(2_000)
                                .unwrap_or_else(|| frame.field().clone()))
                        {
                            Ok(result) => {
                                let trail_layer = crate::render::FieldLayer::MrmsReflectivityTrail;
                                let trail_frame = wxdata::field::FieldFrame::new(
                                    &wxdata::trail::REFLECTIVITY_TRAIL_DESCRIPTOR,
                                    result.field.clone(),
                                    wxdata::field::DataStamp {
                                        source_identity: format!(
                                            "derived:mrms-reflectivity-trail:{}m:{:.1}dBZ",
                                            self.reflectivity_trail_minutes,
                                            self.reflectivity_trail_threshold,
                                        ),
                                        issue_time: frame.stamp.issue_time,
                                        run_time: None,
                                        valid_time: result.field.time,
                                        received_time: frame.stamp.received_time,
                                        class: wxdata::field::DataClass::Derived,
                                        quality: frame.stamp.quality,
                                        available_members: None,
                                    },
                                );
                                let upload = self.field_upload(trail_layer, trail_frame.field());
                                if let Some(state) = self.fields.get_mut(&trail_layer) {
                                    state.queue_field_upload(trail_layer, upload, self.palettes.gen);
                                    state.metadata = Some((
                                        trail_frame.grid.clone(),
                                        trail_frame.stamp.clone(),
                                    ));
                                    state.frame = Some(trail_frame);
                                }
                                self.reflectivity_trail_result = Some(result);
                            }
                            Err(error) => log::warn!("reflectivity trail: {error}"),
                        }
                    }
                    let upload = self.field_upload(layer, display.as_ref().unwrap_or(frame.field()));
                    if let Some(s) = self.fields.get_mut(&layer) {
                        s.queue_field_upload(layer, upload, self.palettes.gen);
                        s.metadata = Some((frame.grid.clone(), frame.stamp.clone()));
                        s.frame = Some(frame);
                        s.mrms_measurement = None;
                    }
                }
                OverlayMsg::MrmsMeasurement(layer, frame) => {
                    let region_pane = self.region_pending_field.as_ref()
                        .filter(|(_, pending_layer, key)| *pending_layer == layer && key == &frame.stamp.source_identity)
                        .map(|(pane, _, _)| *pane);
                    let accepted = self.fields.get_mut(&layer)
                        .is_some_and(|state| state.accept_mrms_measurement(frame));
                    if let Some(pane) = region_pane.filter(|_| accepted) {
                        self.measure_region_field(pane);
                    }
                }
                OverlayMsg::MrmsHistory(layer, at, _) => {
                    if let Some(state) = self.mrms_loops.iter_mut()
                        .find(|state| state.layer == layer && state.requested_at == at)
                    {
                        if at.is_none() && state.queued_live.is_some() {
                            state.queued_live_complete = true;
                        }
                        let selected = state.frames.get(state.index).map(|item| item.stamp.valid_time);
                        let backward = state.backward_from.take().is_some_and(|from| selected.is_none_or(|time| time >= from));
                        let forward = state.follow_from.take().is_some_and(|from| selected.is_none_or(|time| time <= from));
                        state.loading = false;
                        if backward || forward {
                            state.playing = false;
                            state.error = Some(if backward {
                                "No earlier mosaic in this window. Choose another time."
                            } else {
                                "No newer mosaic in this window. Choose a later time or return to latest."
                            }.to_owned());
                        }
                    }
                }
                OverlayMsg::PaneField(pane, layer, frame, display) => {
                    if !self.accept_pane_field(pane, layer, frame, display.as_ref()) { continue; }
                }
                OverlayMsg::PaneRgb(pane, layer, image) => {
                    if pane >= self.views.len() || !self.views[pane].fields_on.contains(&layer) { continue; }
                    let state = self.pane_fields.entry((pane, layer)).or_default();
                    state.pending = Some(rgb_upload(&image));
                    state.metadata = Some((wxdata::field::GridSpec {
                        nx: image.width, ny: image.height, projection: "GOES-R fixed grid",
                        lon_west: image.lon_west, lon_east: image.lon_east,
                        lat_north: image.lat_north, lat_south: image.lat_south,
                        native_resolution_m: None, missing: wxdata::field::MissingData::Nan,
                    }, wxdata::field::DataStamp {
                        source_identity: image.source_identity.clone(), issue_time: None, run_time: None,
                        valid_time: image.valid_time, received_time: Utc::now(), class: wxdata::field::DataClass::Observed,
                        quality: wxdata::field::QualitySummary::Unknown, available_members: None,
                    }));
                }
                OverlayMsg::ModelDiff(frame, valid) => {
                    let layer = crate::render::FieldLayer::ModelDiff;
                    let (range, deadband) = self.diff_field.range();
                    let scale = self.diff_field.input_scale();
                    let upload = field_index_upload(
                        frame.field(),
                        |v| crate::fielddiff::diff_index(v * scale, range),
                        crate::fielddiff::diverging_lut(range, deadband),
                    );
                    if let Some(s) = self.fields.get_mut(&layer) {
                        s.pending = Some(upload);
                        s.frame = Some(frame.clone());
                    }
                    self.diff_valid = Some(valid);
                    self.diff_grid = Some(frame.field().clone());
                }
                OverlayMsg::GefsDistribution(result) => {
                    self.gefs_distribution = Some(result);
                }
                OverlayMsg::GefsPostage(result) => {
                    self.gefs_postage = Some(result);
                }
                OverlayMsg::StormReports(bucket, mut reports) => match bucket {
                    None => self.storm_reports = reports,
                    Some(b) => {
                        reports.sort_by_key(|r| std::cmp::Reverse(r.valid_time));
                        self.arch_lsr.put(b, reports);
                        if self.arch_lsr_retry.is_some_and(|(failed, _)| failed == b) {
                            self.arch_lsr_retry = None;
                        }
                        if self.arch_lsr_inflight == Some(b) {
                            self.arch_lsr_inflight = None;
                        }
                    }
                },
                OverlayMsg::Aviation(f) => self.aviation_features = f,
                OverlayMsg::Tfr(new, remaining) => {
                    self.tfr_features.extend(new);
                    self.tfr_pending = remaining;
                }
                OverlayMsg::ChaserVideo { url, requested, result } => {
                    if let Some(check) = self.chaser_video_checks.get_mut(&url).filter(|check| check.requested == requested) {
                        check.result = Some(result);
                    }
                }
                OverlayMsg::Spotters(spotters) => self.spotters = spotters,
                OverlayMsg::RadarSiteStatus(report) => self.radar_site_status = Some(report),
                OverlayMsg::Fronts(a) => self.fronts = Some(a),
                OverlayMsg::JetStream(jet) => self.jet_stream = Some(jet),
                OverlayMsg::FreezingLevels(site, levels) => {
                    if self.freezing.complete(&site, levels) { self.zdr_cache = None; }
                }
                OverlayMsg::ProbSevere(f) => {
                    self.evaluate_probsevere_rules(&f);
                    self.probsevere = f;
                }
                OverlayMsg::Obs(site, res) => {
                    // Keep only if still the active site.
                    if self.views[self.active].site.as_deref() == Some(site.as_str()) {
                        self.sensor_data = Some(res);
                        self.sensor_site = Some(site);
                    }
                }
                OverlayMsg::SensorHrrr(station, points) => {
                    if self.sensor_data.as_ref().and_then(|data| data.as_ref().ok())
                        .is_some_and(|current| current.station_id == station) {
                        self.sensor_history.record_hrrr(&station, &points);
                    }
                }
                OverlayMsg::SensorRtma(station, points) => {
                    if self.sensor_data.as_ref().and_then(|data| data.as_ref().ok())
                        .is_some_and(|current| current.station_id == station) {
                        self.sensor_history.record_rtma(&station, &points);
                    }
                }
                OverlayMsg::SensorGfs(station, points) => {
                    if self.sensor_data.as_ref().and_then(|data| data.as_ref().ok())
                        .is_some_and(|current| current.station_id == station) {
                        self.sensor_history.record_gfs(&station, &points);
                    }
                }
                OverlayMsg::PointHrrr(point, points) => self.forecast_history.record_hrrr(&point, &points),
                OverlayMsg::PointRtma(point, points) => self.forecast_history.record_rtma(&point, &points),
                OverlayMsg::PointGfs(point, points) => self.forecast_history.record_gfs(&point, &points),
                OverlayMsg::Vwp(site, levels) => {
                    if self.views[self.active].site.as_deref() == Some(site.as_str()) {
                        // A site change starts a new time series; mixing radars on one axis would
                        // be nonsense.
                        if self.hodo_site.as_deref() != Some(site.as_str()) {
                            self.hodo_history.clear();
                        }
                        // The product carries no timestamp, so identical profiles mean "same scan
                        // refetched" — dedupe on content rather than stamping duplicates.
                        let dup = self
                            .hodo_history
                            .back()
                            .is_some_and(|(_, prev)| *prev == levels);
                        if !dup && !levels.is_empty() {
                            self.hodo_history.push_back((Utc::now(), levels.clone()));
                            // ~2 hours at the 5-minute refetch cadence.
                            while self.hodo_history.len() > 24 {
                                self.hodo_history.pop_front();
                            }
                        }
                        self.hodo_data = levels;
                        self.hodo_site = Some(site);
                    }
                }
                OverlayMsg::ArchiveWarnings(start, slot, window) => {
                    if self.arch_warning_requests.finish(slot, None) {
                        self.arch_warning_windows.put(start, window);
                        self.warning_timeline.generation = self.warning_timeline.generation.wrapping_add(1);
                    }
                    continue;
                }
                OverlayMsg::Metar(obs, tafs) => {
                    self.metars = obs;
                    self.tafs = tafs;
                }
                OverlayMsg::Webcams(sites) => self.webcams = sites,
                OverlayMsg::Aqi(obs) => self.aqi = obs,
                OverlayMsg::FirePerimeters(perims) => {
                    self.fire_perims = perims;
                    self.rebuild_overlays();
                }
                OverlayMsg::FireIncidents(incidents) => self.fire_incidents = incidents,
                OverlayMsg::Stations(obs) => self.stations.ingest(obs),
                OverlayMsg::Ppef(p) => self.stations.ppef = Some(p),
                OverlayMsg::DotCams(cams) => self.stations.cams = cams,
                OverlayMsg::Mill(kv) => self.stations.mill_kv_per_m = Some(kv),
                OverlayMsg::Dat(key, mut points, tracks) => {
                    if !self.dat_request.finish(key) { continue; }
                    // Weakest first, so the EF4/EF5 points end up painted on top of the EF0 and
                    // straight-line-wind ones that outnumber them ten to one.
                    points.sort_by_key(|p| wxdata::dat::ef_number(&p.efscale).unwrap_or(0));
                    self.dat_points = points;
                    self.dat_tracks = tracks;
                    continue;
                }
                OverlayMsg::Mosaic(mosaic) => {
                    self.mosaic_sites = mosaic.provenance.sites.clone();
                    self.mosaic_oldest = Some(mosaic.oldest);
                    self.mosaic_provenance = Some(mosaic.provenance);
                    let layer = crate::render::FieldLayer::Mosaic;
                    let field = mosaic.field;
                    let valid_time = field.time;
                    let upload = self.field_upload(layer, &field);
                    if let Some(s) = self.fields.get_mut(&layer) {
                        s.queue_field_upload(layer, upload, self.palettes.gen);
                        s.frame = Some(wxdata::field::FieldFrame::new(
                            &wxdata::mosaic::DESCRIPTOR,
                            field,
                            wxdata::field::DataStamp {
                                source_identity: self.mosaic_sites.join(","),
                                issue_time: None,
                                run_time: None,
                                valid_time,
                                received_time: chrono::Utc::now(),
                                class: wxdata::field::DataClass::Derived,
                                quality: wxdata::field::QualitySummary::Unknown,
                                available_members: None,
                            },
                        ));
                    }
                }
                OverlayMsg::Gauges(g) => self.gauges = g,
                OverlayMsg::Contours(kind, lines, valid) => {
                    // Keep only if the selection didn't change while the fetch was in flight.
                    if kind == self.contour_kind {
                        self.contours = lines;
                        self.contour_valid = Some(valid);
                    }
                }
                OverlayMsg::Tropical(data) => self.tropical = Some(data),
                OverlayMsg::Outages(f) => self.outage_features = f,
                OverlayMsg::Wind(w) => {
                    self.wind_inflight = None;
                    // Keep only if the selection didn't change while the fetch was in flight.
                    if self.wind_fetched == Some((w.level, w.fcst_hour)) {
                        self.wind = Some(*w);
                    }
                }
            }
            changed = true;
        }
        if changed {
            // One rebuild covers every message kind (ProbSevere/Tropical included).
            self.rebuild_overlays();
        }
    }
}
