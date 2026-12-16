use super::*;

impl HookEchoApp {
    pub(super) fn show_configuration_windows(&mut self, ctx: &egui::Context) {
        // Floating windows.
        if let Some(dialog) = &mut self.site_dialog {
            let favorites = self.settings.presets.len();
            let keep = ui::site_dialog::show(
                ctx,
                dialog,
                &mut self.views[self.active],
                &mut self.settings,
                &mut self.drawer,
            );
            if !keep {
                self.site_dialog = None;
            }
            if favorites != self.settings.presets.len() { self.request_settings_save(); }
        }
        let entries = self.settings_window.open.then(|| self.palette_entries());
        let sync_view = ui::settings_window::SyncView {
            signed_in: self.sync_tokens.is_some(),
            status: &self.sync_status,
            login_url: self.sync_login.as_ref().map(|p| p.url.as_str()),
            last_sync: self.sync_state.last_sync,
            busy: self.sync_session.busy(),
            conflict: self.sync_session.conflict.is_some(),
        };
        let previous_optional_alerts = self.settings_window.open.then(|| self.settings.optional_alert_events.clone());
        let sync_action = self.settings_window.show(
            ctx,
            &mut self.settings,
            &mut self.filters,
            &self.palettes,
            sync_view,
            entries.as_deref().unwrap_or_default(),
            &mut self.drawer,
        );
        self.sync_radar_provider();
        if previous_optional_alerts.is_some_and(|previous| previous != self.settings.optional_alert_events) {
            self.alert_features.retain(|feature| alerts::event_enabled(&feature.title, &self.settings.optional_alert_events));
            self.local_warnings.update(&self.alert_features, &self.settings.markers, Utc::now(), false);
            self.arch_warns.clear();
            self.visible_alerts = None;
            self.rebuild_overlays();
            self.fetch_alerts(ctx);
        }
        if std::mem::take(&mut self.settings_window.map_changed) {
            self.rebuild_overlays();
        }
        self.capture_key = self.settings_window.capturing;
        if std::mem::take(&mut self.settings_window.run_setup) {
            self.firstrun.start();
        }
        if std::mem::take(&mut self.settings_window.run_tour) {
            self.tour.start();
        }
        match sync_action {
            Some(ui::settings_window::SyncAction::SignIn) => self.sync_sign_in(),
            Some(ui::settings_window::SyncAction::SignOut) => self.sync_sign_out(),
            Some(ui::settings_window::SyncAction::SyncNow) => self.sync_now(),
            Some(ui::settings_window::SyncAction::KeepDevice) => self.sync_start(true),
            Some(ui::settings_window::SyncAction::UseDrive) => self.sync_use_drive(),
            None => {}
        }
        if self.placefile_window.open {
            let pf_status: Vec<ui::placefile_window::PlacefileStatus> = self
                .placefiles
                .iter()
                .map(|lp| ui::placefile_window::PlacefileStatus {
                    url: lp.url.clone(),
                    loaded: lp.loaded,
                    items: lp.pf.items.len(),
                    title: lp.pf.title.clone(),
                    error: lp.error.clone(),
                    attributes: lp.attributes.clone(),
                })
                .collect();
            self.placefile_window
                .show(ctx, &mut self.settings, &pf_status, &mut self.drawer);
        }
        if let Some(url) = self.placefile_window.restyle_gis.take() {
            self.placefiles.retain(|loaded| loaded.url != url);
            self.invalidate_placefiles();
        }
        if std::mem::take(&mut self.placefile_window.import_gis) {
            crate::dialog::request_open(crate::dialog::ImportKind::Gis, "");
        }
        if let Some(url) = self.placefile_window.export_gis.take() {
            if let Some(file) = self.placefiles.iter().find(|file| file.url == url && file.loaded) {
                match wxdata::gis::export_geojson(&file.pf) {
                    Ok(json) => match crate::dialog::save_bytes("hookecho-overlay.geojson", "geojson", json.as_bytes()) {
                        crate::dialog::Saved::Where(where_) => self.toast(ToastKind::Success, format!("Exported GeoJSON to {where_}")),
                        crate::dialog::Saved::Failed(error) => self.toast(ToastKind::Error, error),
                        crate::dialog::Saved::Cancelled => {},
                    },
                    Err(error) => self.toast(ToastKind::Error, error.to_string()),
                }
            }
        }
        if self.layer_window_open {
            let entries = self.palette_entries();
            let names: std::collections::HashMap<_, _> = entries
                .iter()
                .filter_map(|e| match e.action {
                    PaletteAction::ToggleField(l) => Some((l, &e.label)),
                    _ => None,
                })
                .collect();
            let active_fields: Vec<_> = crate::render::FieldLayer::draw_order()
                .filter(|l| self.field_wanted(*l))
                .map(|l| {
                    let name = names.get(&l).map_or_else(|| format!("{l:?}"), |s| s.to_string());
                    (l, name)
                })
                .collect();
            if ui::layer_window::show(
                ctx,
                &mut self.layer_window_open,
                &mut self.settings,
                &active_fields,
                &mut self.drawer,
            ) {
                self.invalidate_placefiles();
            }
        }
    }

    pub(super) fn show_location_windows(&mut self, ctx: &egui::Context) {
        // The edge's geo-IP fix, if it beat the user to it: move the default view to the radar
        // that covers them. Skipped once they have panned or picked a site themselves.
        while let Ok(((lon, lat), initial_center, initial_zoom, initial_site)) = self.ipgeo_rx.try_recv() {
            let view = &self.views[self.active];
            if self.geocode_nav.is_some() || self.views.len() > 1
                || view.site != initial_site
                || view.camera.center != initial_center
                || view.camera.zoom != initial_zoom
            {
                continue;
            }
            if let Some(site) = crate::geo::nearest_site_id(lon, lat) {
                self.goto_view(&site, lon, lat, 8.0, None);
            } else {
                self.views[self.active].camera = crate::render::mercator::Camera::at_lonlat(lon, lat, 6.0);
                self.select_worldwide_source(crate::tiles::BasemapStyle::worldwide_for_location(lon, lat));
                self.active_workspace = Some("Worldwide radar".into());
            }
        }
        // Drain search-pill geocoding results.
        while let Ok((request_id, res)) = self.geocode_rx.try_recv() {
            if self.geocode_nav.as_ref().is_none_or(|nav| nav.request_id != request_id) {
                continue;
            }
            let nav = self.geocode_nav.take().unwrap();
            if !nav.still_current(self.active, &self.views[self.active]) {
                self.place_status = None;
                continue;
            }
            match res {
                Ok((name, lat, lon)) => {
                    let cam = &mut self.views[self.active].camera;
                    cam.center = crate::render::mercator::lonlat_to_world(lon, lat);
                    cam.zoom = cam.zoom.max(9.0);
                    if self.worldwide_view() || crate::geo::nearest_site_id(lon, lat).is_none() {
                        self.select_worldwide_source(crate::tiles::BasemapStyle::worldwide_for_location(lon, lat));
                    } else {
                        self.views[self.active].site = crate::geo::nearest_site_id(lon, lat);
                        self.views[self.active].camera_placed = true;
                    }
                    self.save_offer = Some((
                        short_place_name(&name).to_string(),
                        lat,
                        lon,
                        Instant::now(),
                    ));
                    self.place_status = Some((name, Instant::now()));
                    self.place_query.clear();
                }
                Err(e) => self.place_status = Some((e, Instant::now())),
            }
        }
        while let Ok(res) = self.marker_geocode_rx.try_recv() {
            self.marker_window.searching = false;
            match res {
                Ok(results) => {
                    self.marker_window.results = results;
                    self.marker_window.status = None;
                }
                Err(e) => {
                    self.marker_window.pending_name = None;
                    self.marker_window.pending_icon = None;
                    self.marker_window.status = Some(e);
                }
            }
        }
        let metric = self.metric();
        self.refresh_place_briefings(ctx);
        let query = if LIGHTWEIGHT_VIEWER {
            None
        } else {
            self.marker_window.show(ctx, &mut self.settings, &self.marker_icon_tex, &mut self.drawer, metric)
        };
        if let Some(index) = self.marker_window.view_place.take() {
            if let Some(marker) = self.settings.markers.get(index) {
                let (lon, lat) = (marker.lon, marker.lat);
                if let Some(site) = crate::geo::nearest_site_id(lon, lat) {
                    if self.worldwide_view() { self.set_basemap(crate::tiles::BasemapStyle::default()); }
                    self.goto_view(&site, lon, lat, 9.0, None);
                    self.views[self.active].show_radar = true;
                } else {
                    self.select_worldwide_source(crate::tiles::BasemapStyle::worldwide_for_location(lon, lat));
                    self.views[self.active].camera = crate::render::mercator::Camera::at_lonlat(lon, lat, 8.0);
                }
                self.marker_window.open = false;
            }
        }
        if let Some(index) = self.marker_window.forecast_place.take() {
            if let Some(marker) = self.settings.markers.get(index) {
                self.fetch_point_forecast(ctx, marker.lon, marker.lat);
            }
        }
        if let Some((index, marker)) = self.marker_window.deleted.take() {
            self.push_undo(UndoEntry::Marker { marker, index });
            self.record_interaction("delete_marker");
        }
        if let Some((name, lat, lon)) = self.marker_window.chosen.take() {
            self.settings.markers.push(crate::settings::Marker {
                id: crate::settings::new_marker_id(),
                name: self.marker_window.pending_name.take().unwrap_or_else(|| name.clone()),
                lat,
                lon,
                icon: self.marker_window.pending_icon.take(),
                alert_radius_mi: crate::settings::default_alert_radius_mi(),
                video_url: String::new(),
                home: false,
            });
            self.request_settings_save();
            let cam = &mut self.views[self.active].camera;
            cam.center = crate::render::mercator::lonlat_to_world(lon, lat);
            cam.zoom = cam.zoom.max(9.0);
            #[cfg(target_arch = "wasm32")]
            self.marker_window.open_marker(&self.settings.markers.last().unwrap().id);
            self.marker_window.status = Some(format!("Added \"{}\"", self.settings.markers.last().unwrap().name));
            self.marker_window.query.clear();
        }
        if let Some(i) = self.marker_window.focus {
            if let Some(marker) = self.settings.markers.get(i) {
                let cam = &mut self.views[self.active].camera;
                cam.center = crate::render::mercator::lonlat_to_world(marker.lon, marker.lat);
                cam.zoom = cam.zoom.max(9.0);
            }
        }
        if let Some(query) = query {
            self.marker_window.searching = true;
            self.marker_window.status = Some("Searching…".into());
            let http = self.http.clone();
            let tx = self.marker_geocode_tx.clone();
            let ctx2 = ctx.clone();
            self.spawner.spawn(async move {
                let _ = tx.send(wxdata::geocode::search_results(&http, &query).await);
                ctx2.request_repaint();
            });
        }
        // Disconnection also completes cancelled and failed packs; neither can look ready.
        if let Some(pack) = &mut self.chasepack {
            let mut finished = false;
            loop {
                match pack.rx.try_recv() {
                    Ok(result) => {
                        pack.done += 1;
                        match result {
                            Ok(bytes) => pack.bytes += bytes,
                            Err(error) => { pack.errors += 1; pack.manifest.error.get_or_insert(error); }
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => { finished = true; break; }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                }
            }
            if finished {
                pack.manifest.completed = pack.done.saturating_sub(pack.errors);
                pack.manifest.bytes = pack.bytes;
                pack.manifest.finished = true;
                pack.manifest.verified = true;
                let result = if let Some(error) = &pack.manifest.error {
                    Err(anyhow::anyhow!("{error}"))
                } else if pack.cancel.load(std::sync::atomic::Ordering::Relaxed) || !pack.manifest.ready() {
                    Err(anyhow::anyhow!("Download cancelled; the saved map was kept"))
                } else {
                    crate::offline::save(pack.manifest.clone())
                };
                #[cfg(target_arch = "wasm32")]
                if result.is_err() {
                    if let Some(name) = pack.manifest.cache_name.take() {
                        self.spawner.spawn(crate::offline::discard(name));
                    }
                }
                self.chasepack = None;
                if let Err(error) = result {
                    self.toast(ToastKind::Error, format!("Could not save offline area: {error}"));
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        self.palette_editor
            .show(ctx, &mut self.settings, &self.palettes, &mut self.drawer);
        if let Some(rx) = &self.route_rx {
            if let Ok(result) = rx.try_recv() {
                self.route_rx = None;
                match result {
                    Ok(routes) => {
                        let count = routes.len();
                        self.routes = routes;
                        self.toast(ToastKind::Success, format!("Loaded {count} road route(s)"));
                    }
                    Err(error) => {
                        self.toast(ToastKind::Error, format!("Route failed: {error}"));
                    }
                }
            }
        }
        // Storm digest: poll a pending Claude result, then render + handle Generate.
        if let Some(rx) = &self.digest_rx {
            if let Ok(res) = rx.try_recv() {
                self.digest_window.busy = false;
                self.digest_rx = None;
                match res {
                    Ok(text) => {
                        self.digest_window.text = text;
                        self.digest_window.enhanced = true;
                    }
                    Err(e) => log::warn!("digest enhancement failed: {e}"),
                }
            }
        }
        if let Some(ui::digest_window::DigestAction::Generate) =
            self.digest_window.show(ctx, &mut self.drawer)
        {
            self.generate_digest();
        }
        // Live station cards. Video keeps arriving between input events, so a playing card asks
        // for the next frame itself rather than waiting for the idle heartbeat.
        {
            // A card opened before the camera catalog landed gets its camera as soon as it does.
            let (rt, http) = (self.spawner.clone(), self.http.clone());
            self.stations.pair_cameras(&rt, &http, ctx);
            let tz = self.active_tz();
            if self.stations.show_cards(ctx, tz) {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
    }

    pub(super) fn show_forecast_windows(&mut self, ctx: &egui::Context) {
        // Area Forecast Discussion: poll the async fetch, then render the text window.
        if let Some(rx) = &self.afd_rx {
            if let Ok(res) = rx.try_recv() {
                self.afd_busy = false;
                self.afd_rx = None;
                match res {
                    Ok(afd) => self.afd = Some(afd),
                    Err(e) => self.afd_error = Some(e),
                }
            }
        }
        if self.afd_open {
            let refresh = ui::afd_window::show(
                ctx,
                &mut self.afd_open,
                self.afd.as_ref(),
                self.afd_busy,
                self.afd_error.as_deref(),
                &mut self.drawer,
            );
            if refresh {
                self.fetch_afd();
            }
        }
        if let Some(rx) = &self.fire_weather_discussion_rx {
            if let Ok(result) = rx.try_recv() {
                self.fire_weather_discussion_rx = None;
                self.fire_weather_discussion.busy = false;
                match result {
                    Ok(discussion) => self.fire_weather_discussion.discussion = Some(discussion),
                    Err(error) => self.fire_weather_discussion.error = Some(error),
                }
            }
        }
        if self.fire_weather_discussion.open && self.fire_weather_discussion.show(ctx, &mut self.drawer) {
            self.fetch_fire_weather_discussion();
        }
        if let Some(rx) = &self.ero_discussion_rx {
            if let Ok(result) = rx.try_recv() {
                self.ero_discussion_rx = None;
                self.ero_discussion.busy = false;
                match result {
                    Ok(discussion) => self.ero_discussion.discussion = Some(discussion),
                    Err(error) => self.ero_discussion.error = Some(error),
                }
            }
        }
        if self.ero_discussion.open && self.ero_discussion.show(ctx, &mut self.drawer) {
            self.fetch_ero_discussion();
        }
        if let Some(rx) = &self.cpc_discussion_rx {
            if let Ok(result) = rx.try_recv() {
                self.cpc_discussion_rx = None;
                self.cpc_discussion.busy = false;
                match result {
                    Ok(discussion) => self.cpc_discussion.discussion = Some(discussion),
                    Err(error) => self.cpc_discussion.error = Some(error),
                }
            }
        }
        if self.cpc_discussion.open && self.cpc_discussion.show(ctx, &mut self.drawer) {
            self.fetch_cpc_discussion();
        }
        // NHC text products: poll the fetch, then draw the reader.
        if let Some(rx) = &self.tropical_text_rx {
            if let Ok(res) = rx.try_recv() {
                self.tropical_window.busy = false;
                self.tropical_text_rx = None;
                match res {
                    Ok(a) => {
                        self.tropical_window.text = Some(a);
                        self.tropical_window.error = None;
                    }
                    Err(e) => {
                        self.tropical_window.text = None;
                        self.tropical_window.error = Some(e);
                    }
                }
            }
        }
        if self.tropical_window.open {
            let storms = self
                .tropical
                .as_ref()
                .map(|t| t.storms.as_slice())
                .unwrap_or_default();
            if let Some((id, product)) =
                ui::tropical_window::show(&mut self.tropical_window, ctx, storms, &mut self.drawer)
            {
                self.fetch_tropical_text(&id, product);
            }
        }
        // Point sounding: poll the async fetch, then render the Skew-T / hodograph.
        if let Some(rx) = &self.sounding_rx {
            if let Ok(res) = rx.try_recv() {
                self.sounding_window.busy = false;
                self.sounding_rx = None;
                match res {
                    Ok(s) => {
                        if self.sounding_window.source == wxdata::sounding::ProfileModel::Hrrr {
                            self.fetch_objective_sounding(s.clone());
                        }
                        self.sounding_window.sounding = Some(s);
                    },
                    Err(e) => {
                        self.sounding_window.error = Some(e);
                    }
                }
            }
        }
        if let Some(rx) = &self.objective_sounding_rx {
            if let Ok(result) = rx.try_recv() {
                self.objective_sounding_rx = None;
                self.objective_sounding_abort = None;
                self.objective_sounding = result;
            }
        }
        if let Some(rx) = &self.raob_rx {
            if let Ok(res) = rx.try_recv() {
                self.raob_rx = None;
                match res {
                    Ok(s) => self.sounding_window.observed = Some(s),
                    Err(e) => self.sounding_window.observed_error = Some(e),
                }
            }
        }
        let tz = self.active_tz();
        self.sounding_window.show(
            ctx,
            tz,
            self.objective_sounding.as_ref().map(|(s, p)| (s, p)),
            self.objective_sounding_rx.is_some(),
            &mut self.drawer,
        );
        if !self.sounding_window.open {
            if let Some(handle) = self.sounding_abort.take() { handle.abort(); }
            self.sounding_rx = None;
            if let Some(handle) = self.objective_sounding_abort.take() { handle.abort(); }
            self.objective_sounding_rx = None;
        }
        if std::mem::take(&mut self.sounding_window.refetch) {
            self.refetch_sounding();
        }
        // Warning verification lab: drain the query, then draw and act on its clicks.
        if let Some(rx) = &self.verify_rx {
            if let Ok(res) = rx.try_recv() {
                self.verify_window.busy = false;
                self.verify_rx = None;
                match res {
                    Ok(v) => self.verify_window.data = Some(v),
                    Err(e) => {
                        self.verify_window.error = Some(format!("verification unavailable: {e}"));
                    }
                }
            }
        }
        let tz = self.active_tz();
        let vact = self.verify_window.show(ctx, tz, &mut self.drawer);
        if vact.refresh {
            self.verify_window.data = None;
            self.fetch_verify();
        }
        if let Some((lon, lat, time)) = vact.goto {
            let site = self.views[self.active].site.clone().unwrap_or_default();
            self.goto_view(&site, lon, lat, 8.5, time);
        }
        // Point forecast: drain the fetch, cache the win, then draw.
        if let Some(rx) = &self.ndfd_probe_rx {
            if let Ok(result) = rx.try_recv() {
                self.ndfd_probe_rx = None;
                if let Some(detail) = self.detail.as_mut().filter(|detail| detail.title == "NDFD point forecast") {
                    detail.body = match result {
                        Ok((Some(value), label, unit, valid, lon, lat)) => format!(
                            "{label} · valid {}\n{lat:.4}°, {lon:.4}°\n{value:.0}{unit}\nNOAA/NWS raster point value",
                            valid.format("%a %b %-d %HZ")
                        ),
                        Ok((None, label, _, valid, lon, lat)) => format!(
                            "{label} · valid {}\n{lat:.4}°, {lon:.4}°\nNo forecast value at this point",
                            valid.format("%a %b %-d %HZ")
                        ),
                        Err(error) => {
                            log::warn!("NDFD point lookup: {error}");
                            "NOAA point value is temporarily unavailable. The map still shows the selected forecast; try again later or use Point forecast for a separate NWS forecast.".to_string()
                        }
                    };
                }
            }
        }
        let mut forecast_finished = false;
        if let Some((key, rx)) = &self.forecast_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => {
                        // The basic result and optional comparisons arrive separately.
                        let current = self.forecast_at.map(|(lon, lat)| wxdata::forecast::point_key(lat, lon));
                        if current != Some(*key) { continue; }
                        self.forecast_state = match result {
                            Ok(forecast) => {
                                self.forecast_cache.insert(*key, (Instant::now(), forecast.clone()));
                                ui::forecast_window::State::Ready(Box::new(forecast))
                            }
                            Err(error) => ui::forecast_window::State::Failed(error),
                        };
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => { forecast_finished = true; break; }
                }
            }
        }
        if forecast_finished { self.forecast_rx = None; }
        if let Some((key, rx)) = &self.forecast_obs_rx {
            if let Ok(station) = rx.try_recv() {
                let key = *key;
                self.forecast_obs_rx = None;
                self.forecast_obs_cache
                    .insert(key, (Instant::now(), station));
            }
        }
        if self.forecast_open {
            let at = self.forecast_at.unwrap_or((0.0, 0.0));
            let minute = self.minute_profile(at);
            let radius = self.forecast_marker.as_ref().and_then(|id| self.settings.markers.iter()
                .find(|m| &m.id == id && m.lat == at.1 && m.lon == at.0)).map(|m| m.alert_radius_mi);
            let warning = self.forecast_warning_status(at, radius.unwrap_or_default());
            let mut reminder = self.forecast_marker.as_ref().and_then(|id| self.settings.forecast_reminders.get(id)).cloned();
            let before = reminder.clone();
            let key = wxdata::forecast::point_key(at.1, at.0);
            let now = self.forecast_obs_cache.get(&key).map(|(_, station)| station);
            let response = ui::forecast_window::show(
                ctx,
                &self.forecast_state,
                ui::forecast_window::PlaceView {
                    at, label: self.forecast_label.as_deref(), warning, minute,
                    unit: self.settings.temp_unit,
                    utc: self.settings.time_display == crate::settings::TimeDisplay::Utc,
                    station: now, history: &self.forecast_history,
                    reminder: radius.map(|_| &mut reminder),
                },
                &mut self.popovers,
            );
            if !response.open {
                self.forecast_open = false;
                if cfg!(target_os = "android") && self.tool == MapTool::Forecast {
                    self.tool = MapTool::Interrogate;
                }
            } else if response.history_open {
                self.refresh_point_history(ctx, at.0, at.1);
            }
            if reminder != before {
                if let Some(id) = &self.forecast_marker {
                    if let Some(rule) = reminder {
                        self.settings.forecast_reminders.insert(id.clone(), rule);
                    } else {
                        self.settings.forecast_reminders.remove(id);
                    }
                    self.request_settings_save();
                }
            }
        }
        // Tornado climatology: receive the loaded database, then run any queued query.
        if let Some(rx) = &self.climo_rx {
            if let Ok(res) = rx.try_recv() {
                self.climo_loading = false;
                self.climo_rx = None;
                match res {
                    Ok(tracks) => {
                        let tracks = std::sync::Arc::new(tracks);
                        self.climo_tracks = Some(tracks.clone());
                        if let Some((lon, lat)) = self.climo_pending_query.take() {
                            self.climo_hits = wxdata::torclimo::near(&tracks, lon, lat, 40.0);
                            self.climo_center = Some((lon, lat));
                        }
                    }
                    Err(e) => self.climo_error = Some(e),
                }
            }
        }
        // Warning history for the same point (independent request; a failure just leaves the
        // section blank rather than sinking the whole card).
        if let Some(rx) = &self.climo_warn_rx {
            if let Ok(res) = rx.try_recv() {
                self.climo_warn_rx = None;
                match res {
                    Ok(s) => self.climo_warn = Some(s),
                    Err(e) => log::warn!("warning history: {e}"),
                }
            }
        }
        self.show_climatology_window(ctx);
    }

    pub(super) fn show_replay_windows(&mut self, ctx: &egui::Context, workspace_imagery_bar_handled: bool) {
        self.goes.resize_with(self.views.len(), Default::default);
        self.pane_custom_sweep.retain(|idx, _| *idx < self.views.len());
        self.pane_custom_input.retain(|idx, _| *idx < self.views.len());
        self.pane_custom_recipe.retain(|idx, _| *idx < self.views.len());
        for catalog in &mut self.goes {
            if let Some(rx) = &catalog.rx {
                if let Ok(times) = rx.try_recv() {
                    if !times.is_empty() || catalog.times.is_empty() { catalog.times = times; }
                    catalog.rx = None;
                }
            }
        }
        if !workspace_imagery_bar_handled {
            self.goes_time_bar(ctx);
        }
        if let Some(act) = self
            .event_window
            .show(ctx, &mut self.settings, &mut self.drawer)
        {
            use ui::event_window::EventAction;
            match act {
                EventAction::Goto {
                    site,
                    lon,
                    lat,
                    zoom,
                    time,
                    span_min,
                } => {
                    self.goto_view(&site, lon, lat, zoom, time);
                    if span_min > 0 && time.is_some() {
                        self.views[self.active].timeline.replay_span_min = span_min;
                        // A replay without its warnings and its damage reports is just a loop;
                        // both already follow the playhead once they are on.
                        self.filters.show_alerts = true;
                        self.show_storm_reports = true;
                        self.rebuild_overlays();
                    }
                }
                EventAction::AddBookmark(span_min) => {
                    let n = self.settings.bookmarks.len() + 1;
                    self.add_bookmark(format!("Bookmark {n}"), span_min);
                }
            }
        }

        let metric = self.metric();
        if let Some(act) = self
            .chase_replay
            .show(ctx, &self.chase_track, &mut self.drawer, metric)
        {
            use ui::chase_replay::ReplayAction;
            match act {
                ReplayAction::Seek { lon, lat, time } => {
                    // Empty site: the replay flies the camera and moves the clock, and leaves the
                    // radar choice alone — the same handoff rule the deep links use.
                    let zoom = self.views[self.active].camera.zoom.max(8.0);
                    self.goto_view("", lon, lat, zoom, Some(time));
                }
                ReplayAction::OpenFile => {
                    crate::dialog::request_open(crate::dialog::ImportKind::ChaseGpx, "");
                }
            }
        }

        if let Some((i, day, wfo)) = self.rules_window.backtest_request.take() {
            self.start_backtest(i, day, wfo);
        }
    }

    pub(super) fn show_detail_windows(&mut self, ctx: &egui::Context) {
        self.show_report_detail(ctx);
        self.sync_radar_inspection(ctx);
        self.refresh_chaser_detail();
        if let Some((point, cache)) = self.detail.as_mut().and_then(|d| d.outlook.as_mut()).zip(self.outlook_context.as_mut()) {
            if !cache.show(ctx, &mut self.popovers, point) {
                self.detail = None;
            }
        } else if let Some(detail) = self.detail.as_ref().filter(|detail|
            !self.radar_only_active() || (detail.camera.is_none() && detail.image.is_none() && detail.stream.is_none())) {
            let mut play_stream = None;
            let mut open_ero_discussion = false;
            let open = ui::detail_window::show(ctx, detail, &mut self.popovers, &mut play_stream, &mut open_ero_discussion);
            if let Some(url) = play_stream {
                let title = detail.camera.as_ref().map_or(&detail.title, |c| &c.site);
                self.watch_stream(title.clone(), url);
            }
            if open_ero_discussion {
                self.ero_discussion.open = true;
                self.fetch_ero_discussion();
            }
            if !open {
                self.detail = None;
            }
        }
        if self.help_hub.open {
            let entries = self.palette_entries();
            let bindings = hotkeys::active(&self.settings);
            if self.help_hub.show(ctx, &mut self.drawer, &bindings, &entries) {
                self.tour.start();
            }
        }
        let metric = self.metric();
        if ui::rules_window::show(
            &mut self.rules_window,
            ctx,
            &mut self.settings,
            &mut self.drawer,
            metric,
        ) {
            self.request_settings_save();
        }
        let cells: &[Cell] = if self.archive_bucket().is_some() {
            &[]
        } else {
            &self.storm_cells
        };
        // A cell within 15 km of a ZDR column owns it — the column marks the updraft, and the
        // updraft belongs to the storm the table is already listing.
        let zdr_cells: std::collections::HashSet<String> = match &self.zdr_cache {
            Some((_, hits, _)) if self.cells_window.open && self.filters.show_zdr_columns => cells
                .iter()
                .filter(|c| {
                    hits.iter().any(|h| {
                        // Small distances: a flat-earth step is plenty and needs no helper.
                        let dy = (h.lat - c.lat) * 111.0;
                        let dx = (h.lon - c.lon) * 111.0 * c.lat.to_radians().cos();
                        (dx * dx + dy * dy).sqrt() <= 15.0
                    })
                })
                .map(|c| c.id.clone())
                .collect(),
            _ => std::collections::HashSet::new(),
        };
        // One score per cell so the table can rank them; the join lives in wxdata.
        let couplets: &[wxdata::rotation::CoupletHit] = match &self.couplet_cache {
            Some((_, hits)) => hits,
            None => &[],
        };
        let cell_scores = if self.cells_window.open {
            wxdata::cellscore::score_all(cells, &self.probsevere, couplets)
        } else {
            Vec::new()
        };
        if let Some(id) = ui::cells_window::show(
            &mut self.cells_window,
            ctx,
            cells,
            &cell_scores,
            &zdr_cells,
            &self.cell_trends,
            &self.settings.priority_rules,
            crate::theme::accent(self.settings.theme),
            &mut self.drawer,
        ) {
            if let Some(c) = self
                .active_storm_cells()
                .iter()
                .find(|c| c.id == id)
                .cloned()
            {
                let cam = &mut self.views[self.active].camera;
                cam.center = crate::render::mercator::lonlat_to_world(c.lon, c.lat);
                cam.zoom = cam.zoom.max(8.0);
                self.cell_popup = Some(c);
            }
        }
        let mut open_3d: Option<[f32; 6]> = None;
        if let Some(cell) = &self.cell_popup {
            let trend = self
                .cell_trends
                .get(&cell.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let following = self
                .follow_cell
                .as_ref()
                .is_some_and(|(_, c, _)| c.id == cell.id);
            let tz = self.active_tz();
            let (open, toggled, to_3d) =
                ui::cell_window::show(ctx, cell, trend, following, tz, &self.settings.priority_rules, &mut self.popovers);
            // Crop the volume to this storm before opening it: the full 300 km box is a wall of
            // echo you would then have to hunt through by hand. The clip is computed here, where
            // the cell is still borrowed, and applied below.
            if to_3d {
                open_3d = Some(
                    self.views[self.active]
                        .site
                        .as_deref()
                        .and_then(wxdata::sites::site_by_id)
                        .map(|site| {
                            let (slat, slon) = (site.latitude as f64, site.longitude as f64);
                            let dy = ((cell.lat - slat) * 111.0) as f32;
                            let dx = ((cell.lon - slon) * 111.0 * slat.to_radians().cos()) as f32;
                            wxdata::volume3d::clip_around(150.0, dx, dy, 30.0)
                        })
                        .unwrap_or([0.0, 1.0, 0.0, 1.0, 0.0, 1.0]),
                );
            }
            if toggled {
                if following {
                    self.follow_cell = None;
                } else if let Some(site) = self.cells_site.clone() {
                    self.follow_cell = Some((site, cell.clone(), Instant::now()));
                    self.follow_notice = None;
                }
            }
            if !open {
                self.cell_popup = None;
            }
        }
        if let Some(clip) = open_3d {
            self.vol3d.clip = clip;
            self.build_volume3d();
        }
        if let Some(id) = self.marker_popup.as_deref() {
            let index = crate::settings::marker_index(&self.settings.markers, id);
            match index.and_then(|i| self.settings.markers.get_mut(i)) {
                // The list shrank under us (the manager window deleted a row this frame).
                None => self.marker_popup = None,
                Some(m) => {
                    let r = ui::marker_popup::show(ctx, m, &mut self.popovers);
                    let watch = r
                        .watch
                        .then(|| (m.name.clone(), m.video_url.trim().to_string()));
                    if r.manage {
                        self.marker_window.open = true;
                    }
                    if let Some((name, url)) = watch {
                        self.watch_stream(name, url);
                    }
                    if r.remove {
                        let index = index.expect("resolved marker");
                        let marker = self.settings.markers.remove(index);
                        self.push_undo(UndoEntry::Marker { marker, index });
                        self.record_interaction("delete_marker");
                        self.marker_popup = None;
                    } else if !r.open {
                        self.marker_popup = None;
                    }
                }
            }
        }
        self.zone_popup_card(ctx);
        self.zone_naming_dialog(ctx);
        if let Some(sp) = self.pending_spotter.take() {
            self.open_spotter(&sp, ctx);
        }
        if let Some(p) = &mut self.video_player {
            if !p.show(ctx, &mut self.drawer) {
                self.video_player = None; // dropping the player stops the download
            }
        }
        if !self.obs_mode {
            let scan = self.views[self.active].presented_time();
            if let Some(seek) = self.camera_replay.show(ctx, scan) {
                self.views[self.active].show_radar = true;
                self.goto_view(&seek.site, seek.point[0], seek.point[1], 8.0, Some(seek.time));
            }
        }
        self.follow_badge(ctx);
        if !self.obs_mode {
            self.chase_hud(ctx);
        }
        let tz = self.active_tz();
        if let Some((station_id, (lon, lat))) = self.views[self.active].site.as_deref()
            .filter(|site| self.sensor_site.as_deref() == Some(*site))
            .and_then(|_| self.sensor_data.as_ref()?.as_ref().ok())
            .and_then(|station| station.location.map(|point| (station.station_id.as_str(), point))) {
            let frame = |layer| self.fields.get(&layer).and_then(|state| state.frame.as_ref());
            self.sensor_history.record(
                station_id, lon, lat,
                frame(crate::render::FieldLayer::RtmaTemp2m),
                frame(crate::render::FieldLayer::GlobalTemp2m),
            );
        }
        if self.show_sensors {
            let (open, refresh) = ui::sensor_window::show(
                ctx, self.sensor_data.as_ref(),
                Some(&self.sensor_history), tz, &mut self.drawer,
            );
            self.show_sensors = open;
            if refresh {
                self.sensor_last_fetch = None;
                self.sensor_data = None;
                ctx.request_repaint();
            }
        }
        if self.show_stream_dashboard {
            self.show_public_streams(ctx);
        }
        if self.show_chaser_dashboard {
            self.show_chaser_dashboard(ctx);
        }
        if self.show_hodo
            && !ui::hodograph_window::show(
                ctx,
                self.hodo_site.as_deref(),
                &self.hodo_data,
                self.hodo_history.make_contiguous(),
                &mut self.hodo_tab,
                self.settings.tz_for(self.hodo_site.as_deref()),
                &mut self.drawer,
            )
        {
            self.show_hodo = false;
        }
        if let (Some(xs), Some(tex)) = (&self.xsection, &self.xsection_tex) {
            let mut moment = self.xsection_moment;
            let open = ui::xsection_window::show(
                ctx,
                xs,
                tex,
                &mut moment,
                &mut self.xsection_beams,
                &mut self.drawer,
            );
            if !open {
                self.xsection = None;
                self.xsection_tex = None;
                self.xsection_pts.clear();
            } else if moment != self.xsection_moment {
                self.xsection_moment = moment;
                let idx = self.active;
                self.build_xsection(idx, ctx);
            }
        }
        if self.show_3d {
            let ready = self.sync_volume3d(ctx);
            let mut open = true;
            let before = self.vol3d.moment;
            let available = self.views[self.active].moments();
            let beam_tilts = self.views[self.active]
                .volume
                .as_ref()
                .map(|volume| volume.elevations.as_slice())
                .unwrap_or(&[]);
            ui::volume3d_window::show(
                ctx,
                &mut open,
                &mut self.vol3d,
                &mut self.vol3d_pending,
                ready,
                VOL3D_N as u32,
                VOL3D_NZ as u32,
                self.vol3d_range,
                beam_tilts,
                available,
                &mut self.drawer,
                ui::motion::degraded(),
            );
            self.show_3d = open;
            if self.vol3d.moment != before {
                self.vol3d.threshold_dbz = f32::NEG_INFINITY;
                ctx.request_repaint();
            }
        }
        if self.show_cappi {
            self.update_cappi(ctx);
            let open = match self.cappi_tex.clone() {
                Some(tex) => ui::cappi_window::show(
                    ctx,
                    &tex,
                    &mut self.cappi_alt_km,
                    300.0,
                    &mut self.drawer,
                ),
                None => ui::cappi_window::show_empty(ctx, &mut self.drawer),
            };
            self.show_cappi = open;
        }
        if !LIGHTWEIGHT_VIEWER {
            self.show_warning_banners(ctx);
            self.show_local_warning(ctx);
        }
        self.show_environment_tools(ctx);
        self.show_forecast_tools(ctx);
        self.show_forecast_briefing(ctx);
        self.show_forecast_lab(ctx);
        if let Some(point) = ui::blend::requested(ctx) {
            let http = self.http.clone();
            ui::blend::set(ctx, point, None);
            self.blend_job = Some((point, forecast_briefing::spawn(self, ctx, async move {
                wxdata::blend::fetch(&http, point).await
            })));
        }
        if let Some((point, job)) = &self.blend_job {
            if let Some(result) = job.take() {
                ui::blend::set(ctx, *point, Some(result));
                self.blend_job = None;
                ctx.request_repaint();
            }
        }
        self.show_broadcast_overlay(ctx);
        self.show_toasts(ctx);
    }
}
