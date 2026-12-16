use super::*;

impl HookEchoApp {
    /// Per-minute rain over `at` for the next hour, advected off the current volume. Live only —
    /// an advection off an archived scan describes a time that already happened. Cached per
    /// (volume, point, storm motion); recomputing the 61-point walk every frame is wasted work.
    pub(super) fn minute_profile(&mut self, at: (f64, f64)) -> Result<Vec<Option<f32>>, &'static str> {
        let view = &self.views[self.active];
        if !view.timeline.following || view.retained_station.is_some() || view.site.is_none() {
            return Err("Open a nearby live radar for a next-hour estimate.");
        }
        let volume = view.volume.as_ref().ok_or("Waiting for a radar scan.")?;
        let tilt = view.tilt;
        let cut = view.selected_cut_ms();
        let observed = volume.observation_time(Moment::Reflectivity, tilt, cut)
            .ok_or("No reflectivity scan available.")?;
        let now = Utc::now();
        let age_ms = now.timestamp_millis() - observed.newest_radial_ms;
        if !(0..=600_000).contains(&age_ms) {
            return Err("Radar time is stale or ahead of the clock.");
        }
        if self.cells_site != view.site || !self.storm_cells.iter()
            .any(|cell| cell.mvt_deg.is_some() && cell.mvt_kt.is_some()) {
            return Err("No tracked storm motion for this radar.");
        }
        if self.storm_cells.iter().filter(|c| c.mvt_deg.is_some() && c.mvt_kt.is_some())
            .any(|c| c.time.is_none_or(|t| !(0..=900).contains(&(now - t).num_seconds()))) {
            return Err("Storm motion is stale or undated.");
        }
        let (dir, kt) = self.scit_mean_motion().filter(|(d,k)| d.is_finite() && k.is_finite())
            .ok_or("Storm motion unavailable.")?;
        let elapsed = (age_ms / 60_000) as u32;
        let key = format!("{}|{}|{tilt}|{:.4},{:.4}|{dir:.0},{kt:.0}|{elapsed}",
            volume.name, observed.newest_radial_ms, at.0, at.1);
        if self.minute_key.as_deref() != Some(key.as_str()) {
            self.minute_key = Some(key);
            self.minute_profile = self.compute_minute_profile(at, dir, kt, elapsed);
        }
        self.minute_profile.clone().ok_or("Insufficient radar coverage or motion.")
    }

    fn compute_minute_profile(
        &mut self,
        at: (f64, f64),
        dir: f32,
        kt: f32,
        elapsed: u32,
    ) -> Option<Vec<Option<f32>>> {
        let idx = self.active;
        let tilt = self.views[idx].tilt;
        let scan = &self.views[idx].volume.as_ref()?.scan;
        let cut = self.views[idx].selected_cut_ms();
        let native = level2::native_gate_sampler(scan, Moment::Reflectivity, tilt, cut)?;
        let sample = |lon, lat| {
            let gate = native(lon, lat)?;
            gate.value.or_else(|| gate.below_threshold.then_some(f32::NEG_INFINITY))
        };
        crate::rain_arrival::upstream_profile(sample, [at.0, at.1], dir as f64, kt as f64, 60 + elapsed)
            .map(|v| v.into_iter().skip(elapsed as usize).collect())
    }

    /// Check whether echo is heading for any watched point (saved markers + your chase position)
    /// and alert once per approach. Live data only — an ETA off an archived scan is meaningless.
    pub(super) fn check_rain_arrival(&mut self) {
        use crate::rain_arrival::{upstream_eta, upstream_eta_range, Verdict};
        if !self.settings.rain_alerts {
            self.rain_eta.clear();
            if self.rain_key.take().is_some() {
                self.rain_detector.reset_confirmation();
            }
            return;
        }
        let Some((dir, kt)) = self.scit_mean_motion() else {
            return;
        };
        let idx = self.active;
        let view = &self.views[idx];
        if !view.timeline.following || view.retained_station.is_some() {
            return;
        }
        let (Some(site), Some(volume)) = (view.site.as_deref(), view.volume.as_ref()) else {
            return;
        };
        let scan = Arc::downgrade(&volume.scan);
        if self.rain_key.as_ref().is_some_and(|(pane, prev)| *pane == idx && prev.ptr_eq(&scan)) {
            return;
        }
        let Some(observed_at) = volume.completed_low_reflectivity_cut() else {
            self.rain_key = Some((idx, scan));
            return;
        };
        let site = site.to_owned();
        // Watched points: every saved marker, plus where you are if chase mode knows. Tracked by
        // id — the detector's per-place persistence must not follow a rename or a reused name.
        let mut points: Vec<(String, String, [f64; 2])> = self
            .settings
            .markers
            .iter()
            .map(|m| (m.id.clone(), m.name.clone(), [m.lon, m.lat]))
            .collect();
        if let Some((lon, lat)) = self.chase_pos {
            points.push((
                GPS_POINT_ID.to_string(),
                "your location".to_string(),
                [lon, lat],
            ));
        }
        if points.is_empty() {
            return;
        }
        let ids: Vec<String> = points.iter().map(|(id, ..)| id.clone()).collect();
        self.rain_detector.retain(&ids);

        let Some(sweep) = self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.shared_binned_display_at(Moment::Reflectivity, 0, Some(observed_at), false).ok())
        else {
            return;
        };
        // Only now — a failed decode should retry next frame, not skip the volume.
        self.rain_key = Some((idx, scan));
        let new_observation = self.rain_detector.advance_scan(&site, observed_at);
        let sample = refl_sampler(&sweep);

        let mut fired = false;
        self.rain_eta.clear();
        for (id, name, at) in &points {
            let eta = upstream_eta(
                &sample,
                *at,
                dir as f64,
                kt as f64,
                crate::rain_arrival::MAX_MIN,
            );
            if let Some(min) = eta {
                self.rain_eta.push((name.clone(), min));
            }
            if !new_observation {
                continue;
            }
            if let Verdict::Fire(min) = self.rain_detector.update(id, eta) {
                let range = upstream_eta_range(
                    &sample,
                    *at,
                    dir as f64,
                    kt as f64,
                    crate::rain_arrival::MAX_MIN,
                );
                let estimate = range.map_or_else(
                    || format!("About {min:.0} minutes out"),
                    |(start, end)| format!("Approximately {start:.0}–{end:.0} minutes out"),
                );
                self.notify_alert(
                    &format!("\u{1f327} Rain reaching {name}"),
                    &estimate,
                    false,
                );
                self.banner(
                    format!("\u{1f327} Rain reaching {name}"),
                    range.map_or_else(
                        || format!("~{min:.0} min"),
                        |(start, end)| format!("≈{start:.0}–{end:.0} min"),
                    ),
                );
                fired = true;
            }
        }
        if fired && self.settings.alert_sound {
            self.play_alert(&self.settings.rain_sound.clone());
        }
    }

    /// Drive the HRRR "future radar" layer from the active pane's timeline: scrubbing into the
    /// forecast tail enables HRRR at that forecast hour (and suppresses the observed radar for the
    /// scrubbed pane, done at draw time); scrubbing back to observed frames turns it off again.
    pub(super) fn sync_forecast_scrub(&mut self) {
        use crate::render::FieldLayer as FL;
        match self.views[self.active].timeline.forecast_hour() {
            Some(h) => {
                self.hrrr_fcst_hour = h;
                self.views[self.active].fields_on.insert(FL::Hrrr);
                self.hrrr_by_timeline = true;
            }
            None => {
                if self.hrrr_by_timeline {
                    self.views[self.active].fields_on.remove(&FL::Hrrr);
                    self.hrrr_by_timeline = false;
                }
            }
        }
    }

    /// Fetch the NWS point forecast for a tapped spot. Results are cached per point for
    /// 15 minutes — the grid only updates hourly, and re-tapping the same neighborhood shouldn't
    /// re-hit the API.
    pub(super) fn fetch_point_forecast(&mut self, ctx: &egui::Context, lon: f64, lat: f64) {
        let key = wxdata::forecast::point_key(lat, lon);
        // Drop the previous receiver even when this location is already cached.
        self.forecast_rx = None;
        self.forecast_at = Some((lon, lat));
        let marker = self.settings.markers.iter().find(|m| m.lon == lon && m.lat == lat);
        self.forecast_label = marker.map(|m| m.name.clone());
        self.forecast_marker = marker.map(|m| m.id.clone());
        self.forecast_open = true;
        self.fetch_point_obs(key, lon, lat);
        let point = format!("{lon:.6},{lat:.6}");
        if self.forecast_history.site != point {
            self.forecast_history.record(&point, lon, lat, None, None);
            self.forecast_history_fetch = None;
        }

        let cached = self.forecast_cache.get(&key)
            .filter(|(when, _)| when.elapsed().as_secs() < 900).map(|(_, forecast)| forecast.clone());
        self.forecast_state = cached.as_ref().map_or(ui::forecast_window::State::Loading,
            |forecast| ui::forecast_window::State::Ready(Box::new(forecast.clone())));
        // An enriched forecast always has the three model entries, even when unavailable.
        if cached.as_ref().is_some_and(|forecast| !forecast.models.is_empty()) { return; }
        let (tx, rx) = std::sync::mpsc::channel();
        self.forecast_rx = Some((key, rx));
        let http = self.http.clone();
        let repaint = ctx.clone();
        self.spawner.spawn(async move {
            let forecast = match cached {
                Some(forecast) => forecast,
                None => match wxdata::forecast::fetch_basic(&http, lat, lon).await {
                    Ok(forecast) => {
                        if tx.send(Ok(forecast.clone())).is_err() { return; }
                        repaint.request_repaint();
                        forecast
                    }
                    Err(error) => {
                        let _ = tx.send(Err(error.to_string()));
                        repaint.request_repaint();
                        return;
                    }
                },
            };
            let forecast = wxdata::forecast::enrich(&http, lat, lon, forecast).await;
            let _ = tx.send(Ok(forecast));
            repaint.request_repaint();
        });
    }

    /// The history chart can request several grids from each provider. Only pay
    /// that cost while it is expanded, and reuse samples on reopen for 15 minutes.
    pub(super) fn refresh_point_history(&mut self, ctx: &egui::Context, lon: f64, lat: f64) {
        use crate::render::FieldLayer;
        let frame = |layer| self.fields.get(&layer).and_then(|state| state.frame.as_ref());
        self.forecast_history.sample_frames(
            lon, lat, frame(FieldLayer::RtmaTemp2m), frame(FieldLayer::GlobalTemp2m),
        );
        if self.forecast_history_fetch.is_some_and(|time| time.elapsed().as_secs() < 900) {
            return;
        }
        let point = self.forecast_history.site.clone();
        self.forecast_history_fetch = Some(Instant::now());
        self.spawn_overlay(ctx, OverlaySource::PointHrrr { point: point.clone(), lon, lat });
        self.spawn_overlay(ctx, OverlaySource::PointRtma { point: point.clone(), lon, lat });
        self.spawn_overlay(ctx, OverlaySource::PointGfs { point, lon, lat });
    }

    /// Query the same raster point service NOAA's graphical forecast viewer uses. Its WMS
    /// advertises these layers as non-queryable, so GetFeatureInfo cannot supply this value.
    pub(super) fn fetch_ndfd_point(&mut self, ctx: &egui::Context, idx: usize, style: crate::tiles::BasemapStyle, lon: f64, lat: f64) {
        let Some((element, label, unit)) = style.ndfd_point() else { return; };
        let Some(region) = style.ndfd_region() else { return; };
        let Some(valid) = self.goes.get(idx).and_then(|catalog| {
            self.views[idx].satellite.selected_for_pane(
                &catalog.times, None, Some(Utc::now()), self.settings.link_satellite_times,
            )
        }) else {
            self.toast(ToastKind::Info, "Forecast time is still loading".to_string());
            return;
        };
        self.detail = Some(Detail {
            outlook: None,
            camera: None,
            title: "NDFD point forecast".to_string(),
            body: format!("{label} · valid {}\n{lat:.4}°, {lon:.4}°\nLoading NOAA point value…", valid.format("%a %b %-d %HZ")),
            color: [91, 164, 236, 255],
            image: None,
            link: Some(("NOAA graphical forecast".to_string(), "https://digital.weather.gov/".to_string())),
            stream: None,
        });
        let (tx, rx) = std::sync::mpsc::channel();
        self.ndfd_probe_rx = Some(rx);
        let http = self.http.clone();
        let ctx2 = ctx.clone();
        self.spawner.spawn(async move {
            let result = wxdata::ndfd::fetch_point(&http, lon, lat, valid, region, element)
                .await
                .map_err(|error| error.to_string());
            let result = result.map(|value| (value, label, unit, valid, lon, lat));
            let _ = tx.send(result);
            ctx2.request_repaint();
        });
    }

    pub(super) fn fetch_route(&mut self, ctx: &egui::Context) {
        if self.settings.route_endpoint.trim().is_empty() {
            self.toast(ToastKind::Error, "Set an OSRM endpoint first".to_string());
            return;
        }
        if self.route_waypoints.len() < 2 {
            self.toast(
                ToastKind::Error,
                "Click a route start and destination first".to_string(),
            );
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.route_rx = Some(rx);
        let http = self.http.clone();
        let endpoint = self.settings.route_endpoint.clone();
        let waypoints = self.route_waypoints.clone();
        let ctx = ctx.clone();
        self.spawner.spawn(async move {
            let result = wxdata::route::fetch_osrm(&http, &endpoint, &waypoints)
                .await
                .map_err(|error| error.to_string());
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    /// Current conditions for the forecast point, on the same cache cell and TTL as the forecast.
    /// A failure (offshore, no station, API down) simply sends nothing — the window drops the
    /// "Now" line rather than showing an error for a decoration.
    fn fetch_point_obs(&mut self, key: (i32, i32), lon: f64, lat: f64) {
        if let Some((when, ..)) = self.forecast_obs_cache.get(&key) {
            if when.elapsed().as_secs() < 900 {
                return;
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.forecast_obs_rx = Some((key, rx));
        let http = self.http.clone();
        self.spawner.spawn(async move {
            match wxdata::obs::fetch_nearest(&http, lat, lon).await {
                Ok(s) => {
                    if !s.obs.is_empty() {
                        let _ = tx.send(s);
                    }
                }
                Err(e) => log::debug!("point obs unavailable: {e}"),
            }
        });
    }

    /// Open the verification lab, prefilled from what's on screen: the office whose warnings are
    /// in view, and the archive day the timeline is parked on. Typing either again is a fallback,
    /// not the normal path.
    pub(super) fn open_verify(&mut self) {
        if self.verify_window.wfo.is_empty() {
            // Archived warnings carry their issuing office in `area`; a live pane has none, and
            // the field stays blank rather than guessing.
            // The office whose warning actually covers the camera, not merely the first one in
            // the national archive fetch — otherwise a KTLX view opens scored against St. Louis.
            let (clon, clat) = {
                let c = self.views[self.active].camera.center;
                crate::render::mercator::world_to_lonlat(c.0, c.1)
            };
            self.verify_window.wfo = self
                .arch_warns
                .iter()
                .flat_map(|(_, feats)| feats.iter())
                .filter(|f| {
                    f.bbox().is_some_and(|(w, s, e, n)| {
                        overlay::longitude_ranges_overlap(w, e, clon, clon) && clat >= s && clat <= n
                    })
                })
                .find_map(|f| f.alert.as_ref().map(|a| a.area.clone()))
                .unwrap_or_default();
        }
        if self.verify_window.day.is_empty() {
            self.verify_window.day = self.views[self.active]
                .timeline
                .date
                .format("%Y-%m-%d")
                .to_string();
        }
        self.verify_window.open = true;
        if self.verify_window.data.is_none() && !self.verify_window.wfo.is_empty() {
            self.fetch_verify();
        }
    }

    pub(super) fn fetch_verify(&mut self) {
        let wfo = self.verify_window.wfo.trim().to_ascii_uppercase();
        let Ok(day) = chrono::NaiveDate::parse_from_str(self.verify_window.day.trim(), "%Y-%m-%d")
        else {
            self.verify_window.error = Some("Day must look like 2013-05-20".into());
            return;
        };
        if wfo.is_empty() {
            self.verify_window.error = Some("Enter a WFO, e.g. OUN".into());
            return;
        }
        let start = day.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc();
        let end = start + chrono::Duration::days(1);
        self.verify_window.busy = true;
        self.verify_window.error = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.verify_rx = Some(rx);
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let res = wxdata::verify::fetch(&http, &wfo, start, end)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    pub(super) fn fetch_sounding(&mut self, lon: f64, lat: f64) {
        self.sounding_window.fh = 0;
        self.sounding_at = Some((lon, lat));
        self.refetch_sounding();
        self.fetch_raob(lon, lat);
    }

    /// Re-pull the sounding at the remembered point for the window's current forecast hour. The
    /// observed ascent is left alone — a radiosonde has no forecast hours.
    pub(super) fn refetch_sounding(&mut self) {
        let Some((lon, lat)) = self.sounding_at else {
            return;
        };
        let fh = self.sounding_window.fh;
        let source = self.sounding_window.source;
        self.sounding_window.error = None;
        if let Some(handle) = self.sounding_abort.take() { handle.abort(); }
        let (tx, rx) = std::sync::mpsc::channel();
        self.sounding_rx = Some(rx);
        self.sounding_window.open = true;
        self.sounding_window.show_objective = false;
        self.sounding_window.busy = true;
        self.sounding_window.sounding = None;
        if let Some(handle) = self.objective_sounding_abort.take() { handle.abort(); }
        self.objective_sounding_rx = None;
        self.objective_sounding = None;
        let http = self.http.clone();
        self.sounding_abort = Some(self.spawner.spawn_abortable(async move {
            let res = wxdata::sounding::fetch_profile(&http, lon, lat, fh, source)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        }));
    }

    pub(super) fn fetch_objective_sounding(&mut self, model: wxdata::sounding::Sounding) {
        if model.fh != 0 { return; }
        let (tx, rx) = std::sync::mpsc::channel();
        self.objective_sounding_rx = Some(rx);
        let http = self.http.clone();
        let source = self.analysis_source;
        let tempest = self.settings.tempest_token.clone();
        let wu = self.settings.wu_key.clone();
        let synoptic = self.settings.synoptic_token.clone();
        self.objective_sounding_abort = Some(self.spawner.spawn_abortable(async move {
            let result = async {
                use wxdata::rtma::SurfaceField as SF;
                let (south, west, north, east) = analysis_station_bbox(model.lon, model.lat);
                let metars = wxdata::metar::fetch_bbox(&http, south, west, north, east).await.unwrap_or_default();
                let stations = wxdata::stations::fetch_all(
                    &http, &metars, &tempest, &wu, &synoptic, model.lat, model.lon,
                ).await;
                let chosen = crate::fielddiff::nearest_surface_observation(
                    model.run, &metars, &stations, model.lon, model.lat, true,
                )?;
                let pair = |field| {
                    let (http, model, chosen) = (&http, &model, &chosen);
                    async move {
                        wxdata::rtma::fetch_native_pair(
                            http, source, field, model.run,
                            (model.lon, model.lat), (chosen.lon, chosen.lat),
                        ).await.ok()
                    }
                };
                let t = pair(SF::Temperature2m).await?;
                let td = pair(SF::Dewpoint2m).await?;
                if t.valid_time != model.run || !crate::fielddiff::same_native_analysis(&t, &td) {
                    return None;
                }
                let point = crate::fielddiff::objective_surface_native(&t, &td, &chosen, source)?;
                let pressure = pair(SF::Pressure).await?;
                let u = pair(SF::WindU10m).await?;
                let v = pair(SF::WindV10m).await?;
                if [&pressure, &u, &v].into_iter().any(|sample| !crate::fielddiff::same_native_analysis(&t, sample)) {
                    return None;
                }
                crate::fielddiff::objective_sounding_surface(&model, point, pressure.point, u.point, v.point)
            }.await;
            let _ = tx.send(result);
        }));
    }

    /// The observed ascent to draw beside the model profile: the nearest radiosonde station, at
    /// the synoptic time before whatever instant the active pane is showing (so an archive scrub
    /// gets that day's sounding, not today's).
    fn fetch_raob(&mut self, lon: f64, lat: f64) {
        self.sounding_window.observed = None;
        self.sounding_window.observed_error = None;
        self.sounding_window.observed_station.clear();
        self.raob_rx = None;
        let Some(station) = wxdata::raob::nearest_station(lon, lat) else {
            self.sounding_window.observed_error = Some("No station in range".into());
            return;
        };
        let when = self.views[self.active]
            .timeline
            .current()
            .and_then(|id| id.date_time())
            .unwrap_or_else(chrono::Utc::now);
        self.sounding_window.observed_station = format!(
            "{} ({}) {}",
            station.name,
            station.id,
            wxdata::raob::synoptic_before(when).format("%d %b %HZ")
        );
        let (tx, rx) = std::sync::mpsc::channel();
        self.raob_rx = Some(rx);
        let http = self.http.clone();
        let cache = crate::paths::cache_dir();
        self.spawner.spawn(async move {
            let res = wxdata::raob::fetch(&http, station, when, cache)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    /// Tornado-climatology query at `(lon, lat)`: if the SPC track database is loaded, list nearby
    /// historical tornadoes; otherwise start the (cached) async load and queue the query.
    pub(super) fn query_climatology(&mut self, lon: f64, lat: f64) {
        const RADIUS_KM: f64 = 40.0; // ~25 mi
        self.climo_open = true;
        self.climo_error = None;
        self.query_warning_history(lon, lat);
        if let Some(tracks) = self.climo_tracks.clone() {
            self.climo_hits = wxdata::torclimo::near(&tracks, lon, lat, RADIUS_KM);
            self.climo_center = Some((lon, lat));
            return;
        }
        self.climo_center = Some((lon, lat));
        self.climo_pending_query = Some((lon, lat));
        self.load_climatology();
    }

    /// Fetch the archived NWS warning history for `(lon, lat)`. Cheap (one JSON request), so it runs
    /// per click rather than being cached; the IEM archive starts in 1986.
    fn query_warning_history(&mut self, lon: f64, lat: f64) {
        self.climo_warn = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.climo_warn_rx = Some(rx);
        let http = self.http.clone();
        let edate = chrono::Utc::now().format("%Y-%m-%d").to_string();
        self.spawner.spawn(async move {
            let res =
                wxdata::archive_warnings::fetch_point_events(&http, lon, lat, "1986-01-01", &edate)
                    .await
                    .map(|e| wxdata::archive_warnings::summarize(&e))
                    .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    /// Kick off the one-time tornado-database load: read the on-disk cache if present, else download
    /// the SPC CSV and cache it. Idempotent while a load is already in flight.
    pub(super) fn load_climatology(&mut self) {
        if self.climo_loading || self.climo_tracks.is_some() {
            return;
        }
        self.climo_loading = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.climo_rx = Some(rx);
        let http = self.http.clone();
        let cache = crate::paths::cache_dir().map(|d| d.join("torclimo_1950-2022.csv"));
        self.spawner.spawn(async move {
            let res = load_or_fetch_climo(&http, cache)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    /// Build a plain-language briefing of the in-view weather. The templated summary shows
    /// instantly; if an Anthropic key is set, Claude rewrites it in the background.
    pub(super) fn generate_digest(&mut self) {
        let bounds = self.view_bounds();
        let alerts: Vec<crate::digest::AlertLine> = self
            .alert_features
            .iter()
            .filter(|f| feature_in_box(f, bounds))
            .filter_map(|f| f.alert.as_ref())
            .map(|a| crate::digest::AlertLine {
                event: a.event.clone(),
                area: a.area.clone(),
            })
            .collect();
        let mut reports = [0usize; 3]; // tornado, wind, hail
        for r in self.active_storm_reports() {
            use wxdata::spc::ReportKind::*;
            match r.kind {
                Tornado => reports[0] += 1,
                Wind => reports[1] += 1,
                Hail => reports[2] += 1,
                Flood | Other => {}
            }
        }
        let templated = crate::digest::templated(&alerts, reports);
        self.digest_window.text = templated.clone();
        self.digest_window.enhanced = false;

        // Optional Claude enhancement.
        let key = self.settings.anthropic_key.trim().to_string();
        if key.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.digest_rx = Some(rx);
        self.digest_window.busy = true;
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let res = crate::digest::claude(&http, &key, &templated)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    /// Fetch the Area Forecast Discussion for the active site's WFO (feature DD).
    pub(super) fn fetch_afd(&mut self) {
        let Some((lat, lon)) = self.views[self.active]
            .site
            .as_deref()
            .and_then(wxdata::sites::site_by_id)
            .map(|s| (s.latitude as f64, s.longitude as f64))
        else {
            self.afd_error = Some("no site selected".into());
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.afd_rx = Some(rx);
        self.afd_busy = true;
        self.afd_error = None;
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let res = wxdata::afd::fetch(&http, lat, lon)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    pub(super) fn fetch_fire_weather_discussion(&mut self) {
        let day = self.filters.fire_weather_day;
        self.fire_weather_discussion.day = day;
        self.fire_weather_discussion.discussion = None;
        self.fire_weather_discussion.error = None;
        self.fire_weather_discussion.busy = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.fire_weather_discussion_rx = Some(rx);
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let result = wxdata::fire_weather::fetch_discussion(&http, day).await.map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    pub(super) fn fetch_ero_discussion(&mut self) {
        let day = self.filters.ero_day;
        self.ero_discussion.day = day;
        self.ero_discussion.discussion = None;
        self.ero_discussion.error = None;
        if !(1..=5).contains(&day) {
            self.ero_discussion.busy = false;
            self.ero_discussion.error = Some("Select a rainfall outlook day first.".to_owned());
            return;
        }
        self.ero_discussion.busy = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.ero_discussion_rx = Some(rx);
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let result = wxdata::ero::fetch_discussion(&http, day).await.map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    pub(super) fn fetch_cpc_discussion(&mut self) {
        let Some(period) = self.filters.cpc_period else {
            self.cpc_discussion.discussion = None;
            self.cpc_discussion.error = Some("Select a CPC outlook period first.".to_owned());
            self.cpc_discussion.busy = false;
            return;
        };
        self.cpc_discussion.period = Some(period);
        self.cpc_discussion.discussion = None;
        self.cpc_discussion.error = None;
        self.cpc_discussion.busy = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.cpc_discussion_rx = Some(rx);
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let result = wxdata::cpc::fetch_discussion(&http, period).await.map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    /// Fetch one NHC text product for `storm_id`.
    ///
    /// The URL comes out of the storm feed rather than being built from the id: NHC's product
    /// filenames key off the basin bin (`EP4`), not the storm id, and the feed already carries
    /// the exact page for the current advisory number.
    pub(super) fn fetch_tropical_text(&mut self, storm_id: &str, product: ui::tropical_window::Product) {
        let Some(storm) = self
            .tropical
            .as_ref()
            .and_then(|t| t.storms.iter().find(|s| s.id == storm_id))
        else {
            self.tropical_window.error = Some("that storm is no longer being advised on".into());
            return;
        };
        let Some(url) = product.url(storm).map(str::to_string) else {
            self.tropical_window.error = Some(format!(
                "no {} published for {}",
                product.label(),
                storm.name
            ));
            self.tropical_window.text = None;
            return;
        };
        let title = format!(
            "{} {} — {}",
            storm.classification,
            storm.name,
            product.label()
        );
        let (tx, rx) = std::sync::mpsc::channel();
        self.tropical_text_rx = Some(rx);
        self.tropical_window.busy = true;
        self.tropical_window.error = None;
        // Never display the previous storm/product under a newly selected heading.
        self.tropical_window.text = None;
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let res = wxdata::tropical::fetch_advisory(&http, &title, &url)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }
}
