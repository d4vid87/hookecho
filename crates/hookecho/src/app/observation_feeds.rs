use super::*;

impl HookEchoApp {
    /// Drive the METAR station-plot fetch (feature U): only when enabled and zoomed in enough,
    /// refetching every 75 s or when the view center drifts out of the fetched bbox's middle half.
    pub(super) fn sync_metar(&mut self, ctx: &egui::Context) {
        // Pilot reports share this function's view-bbox logic but not its zoom gate: they are
        // sparse enough to plot nationwide, and on their own two-minute clock.
        if self.show_pireps
            && self
                .pirep_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 120)
        {
            let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
            self.pirep_last_fetch = Some(Instant::now());
            self.spawn_overlay(
                ctx,
                OverlaySource::Pireps(min_lat, min_lon, max_lat, max_lon),
            );
        }
        if !self.show_metar {
            return;
        }
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        if (max_lon - min_lon) > 12.0 {
            return; // too zoomed out — a nationwide plot would be unreadable and huge
        }
        let (clon, clat) = ((min_lon + max_lon) * 0.5, (min_lat + max_lat) * 0.5);
        let stale = self
            .metar_last_fetch
            .is_none_or(|t| t.elapsed().as_secs() >= 75);
        // Refetch when the center leaves the middle half of the last fetched bbox.
        let drifted = self.metar_bounds.is_none_or(|(la0, lo0, la1, lo1)| {
            let (mlon, mlat) = ((lo0 + lo1) * 0.5, (la0 + la1) * 0.5);
            let (hw, hh) = ((lo1 - lo0) * 0.25, (la1 - la0) * 0.25);
            (clon - mlon).abs() > hw || (clat - mlat).abs() > hh
        });
        if stale || drifted {
            // Pad the fetch bbox 20% past the view, clamped to 15° per side.
            let pad_lon = ((max_lon - min_lon) * 0.2).min(15.0);
            let pad_lat = ((max_lat - min_lat) * 0.2).min(15.0);
            let (lat0, lon0) = (min_lat - pad_lat, min_lon - pad_lon);
            let (lat1, lon1) = (max_lat + pad_lat, max_lon + pad_lon);
            self.metar_last_fetch = Some(Instant::now());
            self.metar_bounds = Some((lat0, lon0, lat1, lon1));
            self.spawn_overlay(ctx, OverlaySource::Metar(lat0, lon0, lat1, lon1));
        }
    }

    /// Keep the FAA camera sites in view loaded. Same shape as [`Self::sync_metar`] but far
    /// lazier: the camera network doesn't move, so this only refetches when the view drifts out
    /// of the last box (or every 10 min, to pick up sites going in and out of maintenance).
    /// Keep the multi-radar composite current: refetch on the L3 cadence, and immediately when the
    /// camera has moved far enough that the sites in view changed.
    ///
    /// Live only. An archive scrub would need per-site historic N0B for the same minute, which is a
    /// different (and much slower) fetch; until that exists the toggle simply has nothing to show,
    /// so it reports that rather than lying with a live composite over a historic scene.
    /// One line describing the live composite for the drawer: which radars are in it and how stale
    /// its oldest scan is.
    pub(super) fn mosaic_status(&self) -> String {
        if !self.views[self.active].timeline.following {
            return "Live only — the composite is hidden while you're scrubbing the archive."
                .to_string();
        }
        if self.mosaic_sites.is_empty() {
            return "building…".to_string();
        }
        let age = self
            .mosaic_oldest
            .map(|t| (chrono::Utc::now() - t).num_minutes().max(0))
            .unwrap_or(0);
        format!(
            "{} — oldest scan {age} min old",
            self.mosaic_sites.join(", ")
        )
    }

    pub(super) fn sync_mosaic(&mut self, ctx: &egui::Context) {
        use crate::render::FieldLayer as FL;
        if !self.field_wanted(FL::Mosaic) {
            return;
        }
        if !self.views[self.active].timeline.following {
            return;
        }
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        let cap = if cfg!(target_os = "android") { 4 } else { 6 };
        // A metered link pays per site; halve the composite rather than drop it.
        let cap = if crate::platform::is_metered() {
            cap / 2
        } else {
            cap
        };
        let sites = wxdata::mosaic::sites_for_view(
            self.views[self.active].site.as_deref(),
            min_lon,
            min_lat,
            max_lon,
            max_lat,
            cap,
        );
        if sites.is_empty() {
            return;
        }
        let stale = self.fields.get(&FL::Mosaic).is_some_and(|s| {
            s.last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(FL::Mosaic))
        });
        let moved = self.mosaic_bounds != Some((min_lon, min_lat, max_lon, max_lat))
            && sites != self.mosaic_sites;
        if stale || moved {
            if let Some(s) = self.fields.get_mut(&FL::Mosaic) {
                s.last_fetch = Some(Instant::now());
            }
            self.mosaic_bounds = Some((min_lon, min_lat, max_lon, max_lat));
            self.spawn_overlay(ctx, OverlaySource::Mosaic(sites));
        }
    }

    /// Pull AirNow AQI for the view. Monitors report hourly, so does this; without a key the
    /// layer stays empty rather than firing requests that can only 401.
    pub(super) fn sync_aqi(&mut self, ctx: &egui::Context) {
        if !self.show_aqi || self.settings.airnow_key.is_empty() {
            return;
        }
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        let stale = self
            .aqi_last_fetch
            .is_none_or(|t| t.elapsed().as_secs() >= 900);
        let (clon, clat) = ((min_lon + max_lon) * 0.5, (min_lat + max_lat) * 0.5);
        let drifted = self.aqi_bounds.is_none_or(|(lo0, la0, lo1, la1)| {
            let (mlon, mlat) = ((lo0 + lo1) * 0.5, (la0 + la1) * 0.5);
            let (hw, hh) = ((lo1 - lo0) * 0.25, (la1 - la0) * 0.25);
            (clon - mlon).abs() > hw || (clat - mlat).abs() > hh
        });
        if stale || drifted {
            let b = (min_lon, min_lat, max_lon, max_lat);
            self.aqi_last_fetch = Some(Instant::now());
            self.aqi_bounds = Some(b);
            self.spawn_overlay(
                ctx,
                OverlaySource::Aqi(b.0, b.1, b.2, b.3, self.settings.airnow_key.clone()),
            );
        }
    }

    /// Pull wildfire perimeters/incidents for the view. Fires move on the scale of hours, so a
    /// 15-minute clock is plenty; the bbox check is what keeps panning cheap.
    pub(super) fn sync_fires(&mut self, ctx: &egui::Context) {
        if !self.show_fires {
            return;
        }
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        let (clon, clat) = ((min_lon + max_lon) * 0.5, (min_lat + max_lat) * 0.5);
        let drifted = self.fire_bounds.is_none_or(|(lo0, la0, lo1, la1)| {
            let (mlon, mlat) = ((lo0 + lo1) * 0.5, (la0 + la1) * 0.5);
            let (hw, hh) = ((lo1 - lo0) * 0.25, (la1 - la0) * 0.25);
            (clon - mlon).abs() > hw || (clat - mlat).abs() > hh
                || max_lon - min_lon > (lo1 - lo0) * 1.25 || max_lat - min_lat > (la1 - la0) * 1.25
        });
        if drifted {
            self.fire_bounds = Some((min_lon, min_lat, max_lon, max_lat));
            self.fire_refresh = Default::default();
            self.fire_incidents.clear();
            if !self.fire_perims.is_empty() {
                self.fire_perims.clear();
                self.rebuild_overlays();
            }
        }
        let (w, s, e, n) = self.fire_bounds.unwrap_or((min_lon, min_lat, max_lon, max_lat));
        let now = Instant::now();
        for part in FireLayer::BOTH {
            let feed = &mut self.fire_refresh[part as usize];
            if feed.next.is_none_or(|deadline| deadline <= now) {
                feed.next = Some(now + Duration::from_secs(900));
                self.spawn_overlay(ctx, OverlaySource::Fires(part, [w, s, e, n]));
            }
        }
        if let Some(next) = self.fire_refresh.iter().filter_map(|f| f.next).min() {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
    }

    pub(super) fn sync_webcams(&mut self, ctx: &egui::Context) {
        if LIGHTWEIGHT_VIEWER && self.gesture_live { return; }
        let focus = self.storm_inspector.camera_catalog_bounds().filter(|_| !self.map_margin_open() && self.detail.is_none());
        if !self.show_webcams && focus.is_none() {
            return;
        }
        let bounds = self.view_bounds();
        let (min_lon, min_lat, max_lon, max_lat) = if !self.show_webcams || bounds.2 - bounds.0 > 20.0 {
            focus.unwrap_or(bounds)
        } else { bounds };
        if (max_lon - min_lon) > 20.0 {
            return; // zoomed out past the point where individual cameras mean anything
        }
        let (clon, clat) = ((min_lon + max_lon) * 0.5, (min_lat + max_lat) * 0.5);
        // Under ten minutes on purpose: Windy's free-tier image URLs carry a token that expires at
        // exactly ten, so a 600 s clock would race it and serve 401s.
        let stale = self
            .webcam_last_fetch
            .is_none_or(|t| t.elapsed().as_secs() >= 480);
        let drifted = self.webcam_bounds.is_none_or(|(lo0, la0, lo1, la1)| {
            let (mlon, mlat) = ((lo0 + lo1) * 0.5, (la0 + la1) * 0.5);
            let (hw, hh) = ((lo1 - lo0) * 0.25, (la1 - la0) * 0.25);
            min_lon < lo0 || min_lat < la0 || max_lon > lo1 || max_lat > la1
                || (clon - mlon).abs() > hw || (clat - mlat).abs() > hh
        });
        if stale || drifted {
            let pad_lon = ((max_lon - min_lon) * 0.25).min(10.0);
            let pad_lat = ((max_lat - min_lat) * 0.25).min(10.0);
            let b = (
                min_lon - pad_lon,
                min_lat - pad_lat,
                max_lon + pad_lon,
                max_lat + pad_lat,
            );
            self.webcam_last_fetch = Some(Instant::now());
            self.webcam_bounds = Some(b);
            self.spawn_overlay(
                ctx,
                OverlaySource::Webcams(b.0, b.1, b.2, b.3, self.settings.windy_key.clone()),
            );
        }
    }

    /// Drive the live-station layer: poll the networks on a clock and refresh the electric field
    /// far more slowly (the model publishes every five minutes).
    ///
    /// The poll is what fills every open card's ring buffer, so it keeps running while any card is
    /// open even if the layer itself has been switched off.
    pub(super) fn sync_stations(&mut self, ctx: &egui::Context) {
        use crate::render::FieldLayer as FL;
        let analysis_needed = self.views[self.active].fields_on.contains(&FL::RtmaTemp2m)
            && self.views[self.active].fields_on.contains(&FL::RtmaDewpoint2m);
        let ground = self.storm_inspector.ground_focus().filter(|_| self.archive_bucket().is_none());
        let station_layer = self.show_stations || !self.stations.cards.is_empty();
        if !station_layer && !analysis_needed && ground.is_none() { return; }

        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        let regional_layer = station_layer && (max_lon - min_lon) <= 20.0;
        if !regional_layer && !analysis_needed && ground.is_none() { return; }
        let (mut lon, mut lat) = crate::render::mercator::world_to_lonlat(
            self.views[self.active].camera.center.0,
            self.views[self.active].camera.center.1,
        );
        if let Some([ground_lon, ground_lat]) = ground.filter(|_| !regional_layer) {
            (lon, lat) = (ground_lon, ground_lat);
        }
        // Analysis needs only observations near its map-center probe, even in national view.
        let bbox = if regional_layer {
            (min_lat, min_lon, max_lat, max_lon)
        } else {
            analysis_station_bbox(lon, lat)
        };
        let cadence = if regional_layer { 60 } else { 300 };
        let moved = self.station_last_center.is_none_or(|(old_lon, old_lat)| {
            (lon - old_lon).abs() > 1.0 || (lat - old_lat).abs() > 1.0
        });
        if moved || self.station_last_regional != Some(regional_layer)
            || self.station_last_poll.is_none_or(|t| t.elapsed().as_secs() >= cadence) {
            self.station_last_poll = Some(Instant::now());
            self.station_last_center = Some((lon, lat));
            self.station_last_regional = Some(regional_layer);
            if regional_layer {
                // Card stills and electric fields belong to the visible station layer.
                let (rt, http) = (self.spawner.clone(), self.http.clone());
                self.stations.refresh_stills(&rt, &http, ctx);
            }
            self.spawn_overlay(ctx, OverlaySource::Stations {
                bbox,
                center: (lat, lon),
                tempest: self.settings.tempest_token.clone(),
                wu: self.settings.wu_key.clone(),
                synoptic: self.settings.synoptic_token.clone(),
            });
            if regional_layer && !self.settings.field_mill_url.is_empty() {
                self.spawn_overlay(ctx, OverlaySource::Mill(self.settings.field_mill_url.clone()));
            }
        }
        if !regional_layer { return; }
        if self.ppef_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= 300) {
            self.ppef_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::Ppef);
        }
    }

    /// Highway cameras are useful even when station observations are unavailable. Keep their
    /// public catalog on the camera layer, while station cards can use the same catalog for a
    /// nearby stream or still.
    pub(super) fn sync_dotcams(&mut self, ctx: &egui::Context) {
        if LIGHTWEIGHT_VIEWER && self.gesture_live { return; }
        let show = if LIGHTWEIGHT_VIEWER { self.wants_highway_cameras() } else { self.show_webcams };
        let focus = self.storm_inspector.camera_catalog_bounds().filter(|_| !self.map_margin_open() && self.detail.is_none());
        if !show && !self.show_stream_dashboard && !self.show_stations && self.stations.cards.is_empty() && focus.is_none() {
            return;
        }
        let bounds = self.view_bounds();
        let (min_lon, min_lat, max_lon, max_lat) = if !show || bounds.2 - bounds.0 > 20.0 {
            focus.unwrap_or(bounds)
        } else { bounds };
        if (max_lon - min_lon) > 20.0 { return; }
        // Refresh large camera catalogs on view changes or expiry, including a stationary view.
        let bbox = (
            (min_lon * 2.0).floor() / 2.0,
            (min_lat * 2.0).floor() / 2.0,
            (max_lon * 2.0).ceil() / 2.0,
            (max_lat * 2.0).ceil() / 2.0,
        );
        if wxdata::dotcams::catalog_refresh_due(
            self.dotcam_bounds != Some(bbox),
            self.dotcam_last_fetch.map(|time| time.elapsed()),
        ) {
            self.dotcam_bounds = Some(bbox);
            self.dotcam_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::DotCams(bbox.0, bbox.1, bbox.2, bbox.3));
        }
    }

    /// Drive the damage-survey overlay. Surveys are immutable history, so the fetch key is just the
    /// (rounded) view box and the day the active pane is looking at — scrub the timeline onto a
    /// storm date and the survey for that day appears over it.
    pub(super) fn sync_dat(&mut self, ctx: &egui::Context) {
        let key = self.damage_survey_key(self.active, self.last_viewport);
        if self.dat_request.select(key) {
            self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                .cancel(&RequestLane::Feed("Damage surveys"));
        }
        match self.dat_request.next(Instant::now()) {
            Ok(Some(key)) => {
                self.dat_request.begin(key);
                self.spawn_overlay(ctx, OverlaySource::Dat(key));
            }
            Ok(None) => {}
            Err(wait) => ctx.request_repaint_after(wait),
        }
    }

    pub(super) fn damage_survey_key(&self, pane: usize, vp: (f32, f32)) -> Option<DamageSurveyKey> {
        if !self.show_dat { return None; }
        let (min_lon, min_lat, max_lon, max_lat) = self.pane_view_bounds(pane, vp);
        if (max_lon - min_lon) > 12.0 {
            return None; // a continental query is tens of thousands of points
        }
        let view = &self.views[pane];
        let time = if view.show_radar { view.presented_time() } else { view.displayed_time() };
        let day = time.or_else(|| view.timeline.following.then(Utc::now))?.date_naive();
        // Snap the box to a half-degree grid so panning around inside a county doesn't refetch.
        let snap = |v: f64, up: bool| {
            let g = v * 2.0;
            (if up { g.ceil() } else { g.floor() }) / 2.0
        };
        let bbox = (
            snap(min_lon, false),
            snap(min_lat, false),
            snap(max_lon, true),
            snap(max_lat, true),
        );
        Some((bbox, day))
    }

    /// Drive the river-gauge fetch (NWPS), mirroring [`Self::sync_metar`] but with a slower cadence
    /// (gauge stages update every ~15 min upstream, so 300 s is plenty).
    pub(super) fn sync_gauges(&mut self, ctx: &egui::Context) {
        if !self.show_gauges {
            return;
        }
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        if (max_lon - min_lon) > 12.0 {
            return; // too zoomed out — too many gauges to be readable
        }
        let (clon, clat) = ((min_lon + max_lon) * 0.5, (min_lat + max_lat) * 0.5);
        let stale = self
            .gauge_last_fetch
            .is_none_or(|t| t.elapsed().as_secs() >= 300);
        let drifted = self.gauge_bounds.is_none_or(|(la0, lo0, la1, lo1)| {
            let (mlon, mlat) = ((lo0 + lo1) * 0.5, (la0 + la1) * 0.5);
            let (hw, hh) = ((lo1 - lo0) * 0.25, (la1 - la0) * 0.25);
            (clon - mlon).abs() > hw || (clat - mlat).abs() > hh
        });
        if stale || drifted {
            let pad_lon = ((max_lon - min_lon) * 0.2).min(15.0);
            let pad_lat = ((max_lat - min_lat) * 0.2).min(15.0);
            let (lat0, lon0) = (min_lat - pad_lat, min_lon - pad_lon);
            let (lat1, lon1) = (max_lat + pad_lat, max_lon + pad_lon);
            self.gauge_last_fetch = Some(Instant::now());
            self.gauge_bounds = Some((lat0, lon0, lat1, lon1));
            self.spawn_overlay(ctx, OverlaySource::Gauges(lat0, lon0, lat1, lon1));
        }
    }

    /// Drive the HRRR contour fetch: refetch on a kind change or every 15 min. The HRRR surface
    /// run updates hourly and contouring is cheap enough to redo on the model cadence.
    pub(super) fn sync_contours(&mut self, ctx: &egui::Context) {
        if self.contour_kind == ContourKind::Off {
            if !self.contours.is_empty() {
                self.contours.clear();
                self.contour_valid = None;
            }
            self.contour_fetched_kind = None;
            return;
        }
        let key = (self.contour_kind, self.env_model, self.analysis_source, self.settings.temp_unit);
        let changed = self.contour_fetched_kind != Some(key);
        let stale = self
            .contour_last_fetch
            .is_none_or(|t| t.elapsed().as_secs() >= 900);
        if changed {
            self.contours.clear();
            self.contour_valid = None;
        }
        if changed || stale {
            self.contour_last_fetch = Some(Instant::now());
            self.contour_fetched_kind = Some(key);
            let source = if self.contour_kind.is_analysis() {
                OverlaySource::AnalysisContours(self.contour_kind, self.analysis_source, self.settings.temp_unit)
            } else {
                OverlaySource::Contours(self.contour_kind, self.env_model, self.settings.temp_unit)
            };
            self.spawn_overlay(ctx, source);
        }
    }
}
