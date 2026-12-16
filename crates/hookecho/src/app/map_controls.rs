use super::*;

impl HookEchoApp {
    /// Act on the signals the chrome raised this frame (drawer sections, mobile sheets, pills).
    pub(super) fn apply_ui_actions(&mut self, actions: ui::layer_options::UiActions, ctx: &egui::Context) {
        if let Some(a) = actions.palette {
            self.apply_palette(a, ctx);
        }
        if actions.open_site_dialog && self.site_dialog.is_none() {
            self.site_dialog = Some(Default::default());
        }
        if actions.reload {
            self.trigger_reload(ctx);
        }
        if actions.load_gefs_distribution {
            use crate::render::FieldLayer as FL;
            let field = [
                (FL::GlobalMslp, wxdata::global::GlobalField::Mslp),
                (FL::GlobalHeight500, wxdata::global::GlobalField::Height500),
                (FL::GlobalTemp2m, wxdata::global::GlobalField::Temp2m),
                (FL::GlobalDewpoint2m, wxdata::global::GlobalField::Dewpoint2m),
                (FL::GlobalWind10m, wxdata::global::GlobalField::Wind10m),
                (FL::GlobalPrecip, wxdata::global::GlobalField::Precip),
            ]
            .into_iter()
            .find_map(|(layer, field)| self.field_wanted(layer).then_some(field));
            if let Some(field) = field {
                let center = self.views[self.active].camera.center;
                let (lon, lat) = crate::render::mercator::world_to_lonlat(center.0, center.1);
                self.gefs_distribution = None;
                self.spawn_overlay(
                    ctx,
                    OverlaySource::GefsDistribution(field, self.global_fcst_hour, lon, lat),
                );
            }
        }
        if actions.load_gefs_postage {
            use crate::render::FieldLayer as FL;
            let field = [
                (FL::GlobalMslp, wxdata::global::GlobalField::Mslp),
                (FL::GlobalHeight500, wxdata::global::GlobalField::Height500),
                (FL::GlobalTemp2m, wxdata::global::GlobalField::Temp2m),
                (FL::GlobalDewpoint2m, wxdata::global::GlobalField::Dewpoint2m),
                (FL::GlobalWind10m, wxdata::global::GlobalField::Wind10m),
                (FL::GlobalPrecip, wxdata::global::GlobalField::Precip),
            ]
            .into_iter()
            .find_map(|(layer, field)| self.field_wanted(layer).then_some(field));
            if let Some(field) = field {
                self.gefs_postage = None;
                self.spawn_overlay(
                    ctx,
                    OverlaySource::GefsPostage(field, self.global_fcst_hour),
                );
            }
        }
        if actions.trail_changed {
            self.reflectivity_trail = wxdata::trail::ExtremaTrail::new(
                self.reflectivity_trail_minutes,
                self.reflectivity_trail_threshold,
                wxdata::trail::Mode::Maximum,
            )
            .expect("trail controls are bounded");
            self.reflectivity_trail_result = None;
            if let Some(state) = self.fields.get_mut(&crate::render::FieldLayer::Mrms) {
                state.last_fetch = None;
            }
        }
        if actions.export_trail {
            match self.reflectivity_trail_result.as_ref() {
                Some(result) => match crate::dialog::save_bytes(
                    "hookecho-reflectivity-trail.csv",
                    "csv",
                    result.to_csv().as_bytes(),
                ) {
                    crate::dialog::Saved::Where(where_) => self.toast(
                        ToastKind::Success,
                        format!("Trail values saved to {where_}"),
                    ),
                    crate::dialog::Saved::Failed(error) => {
                        self.toast(ToastKind::Error, format!("Trail export failed: {error}"))
                    }
                    crate::dialog::Saved::Cancelled => {}
                },
                None => self.toast(ToastKind::Info, "Trail has no frames yet"),
            }
        }
        if actions.export_contours {
            let source = if self.contour_kind.is_analysis() {
                match self.analysis_source {
                    wxdata::rtma::Source::Rtma => "RTMA",
                    wxdata::rtma::Source::Urma => "URMA",
                }
            } else {
                self.env_model.label()
            };
            let product = self.contour_kind.display_label(self.settings.temp_unit);
            let unit = self.contour_kind.unit(self.settings.temp_unit);
            match self.contour_valid {
                Some(valid) => match contours_geojson(&self.contours, source, &product, unit, valid) {
                    Ok(json) => match crate::dialog::save_bytes(
                        &format!("hookecho-contours-{}.geojson", valid.format("%Y%m%d-%H%MZ")),
                        "geojson",
                        json.as_bytes(),
                    ) {
                        crate::dialog::Saved::Where(where_) => self.toast(
                            ToastKind::Success,
                            format!("Contours exported to {where_}"),
                        ),
                        crate::dialog::Saved::Failed(error) => {
                            self.toast(ToastKind::Error, error)
                        }
                        crate::dialog::Saved::Cancelled => {}
                    },
                    Err(error) => self.toast(ToastKind::Error, error.to_string()),
                },
                None => self.toast(ToastKind::Info, "Contours are still loading"),
            }
        }
        if actions.export_local_tracks_csv || actions.export_local_tracks_json || actions.export_local_tracks_geojson {
            let tracks = self.compute_local_tracks();
            if tracks.is_empty() {
                self.toast(ToastKind::Info, "Storm history needs at least two decoded radar volumes");
            } else {
                let (name, kind, bytes) = if actions.export_local_tracks_csv {
                    (
                        "hookecho-storm-history.csv",
                        "csv",
                        Ok(wxdata::celltrack::tracks_csv(&tracks)),
                    )
                } else if actions.export_local_tracks_geojson {
                    (
                        "hookecho-storm-history.geojson",
                        "geojson",
                        wxdata::celltrack::tracks_geojson(&tracks),
                    )
                } else {
                    (
                        "hookecho-storm-history.json",
                        "json",
                        wxdata::celltrack::tracks_json(&tracks),
                    )
                };
                match bytes {
                    Ok(bytes) => match crate::dialog::save_bytes(name, kind, bytes.as_bytes()) {
                        crate::dialog::Saved::Where(where_) => self.toast(
                            ToastKind::Success,
                            format!("Storm history saved to {where_}"),
                        ),
                        crate::dialog::Saved::Failed(error) => self.toast(
                            ToastKind::Error,
                            format!("Storm history export failed: {error}"),
                        ),
                        crate::dialog::Saved::Cancelled => {}
                    },
                    Err(error) => self.toast(
                        ToastKind::Error,
                        format!("Storm history export failed: {error}"),
                    ),
                }
            }
        }
        if actions.instant_replay {
            self.instant_replay();
        }
        if actions.download_chasepack {
            self.start_chasepack();
        }
        if actions.cancel_chasepack {
            if let Some(p) = &self.chasepack {
                p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if actions.fire_weather_changed {
            self.fire_weather_features.clear();
            if (1..=8).contains(&self.filters.fire_weather_day) {
                self.spawn_overlay(ctx, OverlaySource::FireWeather(self.filters.fire_weather_day, self.filters.fire_weather_kind));
            }
            if self.fire_weather_discussion.open { self.fetch_fire_weather_discussion(); }
        }
        if actions.fire_weather_discussion {
            self.fire_weather_discussion.open = true;
            self.fetch_fire_weather_discussion();
        }
        if actions.cpc_changed {
            self.cpc_features.clear();
            if let Some(period) = self.filters.cpc_period {
                self.spawn_overlay(ctx, OverlaySource::Cpc(period, self.filters.cpc_variable));
            }
            if self.cpc_discussion.open { self.fetch_cpc_discussion(); }
        }
        if actions.cpc_discussion {
            self.cpc_discussion.open = true;
            self.fetch_cpc_discussion();
        }
        if actions.ero_day_changed {
            self.ero_features.clear();
            self.ero_loaded = None;
            if (1..=5).contains(&self.filters.ero_day) {
                self.spawn_overlay(ctx, OverlaySource::Ero(self.filters.ero_day, self.filters.ero_archive.clone()));
                if self.ero_issues.is_empty() {
                    self.spawn_overlay(ctx, OverlaySource::EroIssues);
                }
            }
            if self.filters.ero_archive.is_some() {
                self.ero_discussion.open = false;
            } else if self.ero_discussion.open {
                self.fetch_ero_discussion();
            }
        }
        if actions.ero_discussion {
            self.ero_discussion.open = true;
            self.fetch_ero_discussion();
        }
        if actions.wssi_day_changed {
            // Day switched: the shown polygons belong to the old day until the new ones land.
            self.wssi_features.clear();
            if (1..=4).contains(&self.filters.wssi_day) {
                self.spawn_overlay(ctx, OverlaySource::Wssi(self.filters.wssi_day));
            }
        }
        if actions.winter_prob_changed {
            self.winter_snow_features.clear();
            self.winter_ice_features.clear();
            for (day, kind) in [
                (self.filters.winter_snow_day, wxdata::winter_prob::Kind::Snow),
                (self.filters.winter_ice_day, wxdata::winter_prob::Kind::Ice),
            ] {
                if (1..=3).contains(&day) { self.spawn_overlay(ctx, OverlaySource::WinterProb(day, kind)); }
            }
        }
        if actions.overlays_changed {
            // Selecting an outlook day/kind that hasn't been fetched yet pulls it on demand.
            let day = self.filters.outlook_day;
            if (1..=8).contains(&day) && self.displayed_outlook().is_none() {
                self.spawn_overlay(
                    ctx,
                    OverlaySource::Outlook(day, self.outlook_kind_for_day()),
                );
            }
            self.rebuild_overlays();
        }
        if actions.srv_from_cells {
            if let Some((dir, spd)) = self.scit_mean_motion() {
                let v = &mut self.views[self.active];
                v.storm_dir_deg = dir;
                v.storm_speed_kt = spd;
                v.srv = true;
            }
        }
    }

    /// Basemap style, smoothing, the startup view and the offline chase pack — the map knobs you
    /// set once and forget. They used to be the toolbox's "Map" section; they now sit under the
    /// drawer's App group (and the mobile drawer's Advanced group), which is the only other place
    /// per-map state is edited.
    pub(super) fn map_rows(&mut self, ui: &mut egui::Ui, actions: &mut ui::layer_options::UiActions) {
        use crate::settings::StartView;
        let chasepack = self.chasepack_ui();
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.spacing_mut().interact_size.y = 32.0;
        let current = self.views[self.active].basemap;
        ui.label(egui::RichText::new("Background").strong());
        let mut picked = None;
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
            ui.menu_button(format!("{}    Change…", current.label()), |ui| {
                let width = (ui.ctx().content_rect().width() - 48.0).clamp(220.0, 460.0);
                ui.set_min_width(width);
                egui::ScrollArea::vertical()
                    .max_height(460.0)
                    .show(ui, |ui| {
                        picked =
                            ui::basemap_picker::grid(ui, &mut self.tiles, current, &self.settings);
                    });
                if picked.is_some() {
                    ui.close();
                }
            })
            .response
            .on_hover_text("Choose a map style. Shortcut: Z cycles backgrounds.");
        });
        if let Some(style) = picked {
            self.set_basemap(style);
        }
        ui.add_space(4.0);
        ui.separator();
        let mut globe = self.views[self.active].camera.globe;
        if ui.checkbox(&mut globe, "Globe projection").on_hover_text("Orthographic globe with geographic radar and overlays. Mercator tile coverage stops at 85° latitude.").changed() { self.views[self.active].camera.set_globe(globe); }
        self.radar_appearance_controls(ui);
        let pane = &mut self.views[self.active];
        let preset = crate::radar_appearance::AppearancePreset::capture(pane);
        let gate_bytes: usize = self.views.iter().map(|view| view.binned_cache_bytes()).sum();
        let derived_bytes: usize = self.pane_custom_sweep.values().map(|sweep| {
            sweep.data.len() + sweep.data16.as_ref().map_or(0, |data| data.len() * 2)
        }).sum();
        ui.collapsing("Performance counters", |ui| {
            let encoded_bytes = self.radar_memory.bytes(self.scan_cache.iter().map(|(_, scan)| scan).chain(self.views.iter().flat_map(|view| view.retained_scans())));
            let (gpu_bytes, shadow_bytes) = crate::gpu_metrics::memory();
            ui.label(format!("Encoded scan gates (shared once): {:.1} MiB", encoded_bytes as f64 / 1_048_576.0));
            ui.label(format!("GPU resource estimate: {:.1} MiB · CPU upload shadows: {:.1} MiB", gpu_bytes as f64 / 1_048_576.0, shadow_bytes as f64 / 1_048_576.0));
            ui.label(self.adaptive.p95_ms().map_or_else(|| "UI CPU p95: collecting".to_owned(), |ms| format!("UI CPU p95: {ms:.1} ms")));
            ui.label(self.adaptive.cadence_p95_ms().map_or_else(|| "Gesture cadence p95: collecting".to_owned(), |ms| format!("Gesture cadence p95: {ms:.1} ms")));
            ui.label(if self.adaptive.reduced { "Reduced cost" } else { "Requested quality" });
            if crate::gpu_metrics::supported() {
                if let Some((p50, p95)) = crate::gpu_metrics::percentiles(self.active as u32) {
                    ui.label(format!("Map GPU draw p50/p95: {p50:.2}/{p95:.2} ms"));
                } else { ui.label("Map GPU draw: collecting"); }
            } else { ui.label("Map GPU timing: unsupported by this device/backend"); }
            ui.label("GPU draw excludes uploads and wind advection; memory counts are retained buffers, not process memory.");
            ui.label(format!("Binned radar buffers: {:.1} MiB", gate_bytes as f64 / 1_048_576.0));
            ui.label(format!("Unavailable playback frames skipped: {}", self.views[self.active].skipped_frames));
            ui.label(format!("Derived radar buffers: {:.1} MiB", derived_bytes as f64 / 1_048_576.0));
            for (name, value) in wxdata::stats::snapshot() { ui.label(format!("{name}: {value}")); }
        });
        let mut limited = self.settings.linked_time_limit_seconds.is_some();
        if ui.checkbox(&mut limited, "Limit linked radar time difference").changed() {
            self.settings.linked_time_limit_seconds = limited.then_some(120);
            self.request_settings_save();
        }
        if let Some(seconds) = &mut self.settings.linked_time_limit_seconds {
            if ui.add(egui::Slider::new(seconds, 0..=1800).text("Maximum difference (seconds)")).changed() { self.request_settings_save(); }
        }
        let mut name = ui.ctx().data_mut(|d| d.get_temp::<String>(egui::Id::new("appearance_preset_name")).unwrap_or_default());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut name).hint_text("Preset name").desired_width(150.0));
            if ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Save preset")).clicked() {
                self.settings.appearance_presets.insert(name.trim().to_string(), preset.clone());
                self.request_settings_save();
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("appearance_preset_name"), name));
        let mut load = None;
        let mut remove = None;
        ui.menu_button("Saved appearance presets", |ui| {
            for (name, saved) in &self.settings.appearance_presets {
                ui.horizontal(|ui| {
                    if ui.button(name).clicked() { load = Some(saved.clone()); ui.close(); }
                    if ui.small_button("Delete").clicked() { remove = Some(name.clone()); }
                });
            }
            if self.settings.appearance_presets.is_empty() { ui.label("Save an appearance above to reuse it."); }
        });
        if let Some(saved) = load { saved.apply(&mut self.views[self.active]); }
        if let Some(name) = remove { self.settings.appearance_presets.remove(&name); self.request_settings_save(); }
        ui.menu_button("Copy appearance to pane", |ui| {
            for (i, view) in self.views.iter_mut().enumerate() {
                if i != self.active && ui.button(format!("Pane {}", i + 1)).clicked() {
                    preset.apply(view); ui.close();
                }
            }
        });
        self.offline_readiness_rows(ui);
        let (view, settings) = (&mut self.views[self.active], &mut self.settings);

        // A download in flight stays above the disclosure — progress you can't find reads as a hang.
        if let Some((done, total, errors, mb)) = chasepack.progress {
            ui.separator();
            let frac = if total > 0 {
                done as f32 / total as f32
            } else {
                1.0
            };
            ui.add(egui::ProgressBar::new(frac).text(format!("{done}/{total} tiles · {mb:.0} MB")));
            if errors > 0 {
                ui.colored_label(
                    egui::Color32::from_rgb(230, 120, 60),
                    format!("{errors} failed"),
                );
            }
            if ui.button("Cancel download").clicked() {
                actions.cancel_chasepack = true;
            }
            return;
        }

        ui.separator();
        ui.label(egui::RichText::new("On launch").strong());
        {
            // Startup view: remember this site + camera as the launch position.
            if ui
                .add_enabled(
                    view.site.is_some(),
                    egui::Button::new("Start here next time"),
                )
                .on_hover_text("Open here (site + map position) on next launch")
                .clicked()
            {
                if let Some(site) = &view.site {
                    settings.start_view = Some(StartView {
                        site: site.clone(),
                        x: view.camera.center.0,
                        y: view.camera.center.1,
                        zoom: view.camera.zoom,
                    });
                }
            }
            if let Some(site) = settings.start_view.as_ref().map(|sv| sv.site.clone()) {
                let mut clear = false;
                ui.horizontal(|ui| {
                    ui.weak(format!("Starts at {site}"));
                    clear = ui.small_button("Reset").clicked();
                });
                if clear {
                    settings.start_view = None;
                }
            }
        }
        ui.collapsing("Download offline map area", |ui| {
            // Offline chase pack: pre-cache this view's basemap tiles so it renders with no signal.
            ui.separator();
            if !chasepack.packable {
                ui.weak("Choose Dark, Light, or a USGS basemap for offline downloads.");
            } else {
                ui.weak(format!(
                    "Offline pack: {} tiles ≈ {:.0} MB (z{}–{}, current view)",
                    chasepack.tiles, chasepack.mb, chasepack.z_lo, chasepack.z_hi
                ));
                ui.checkbox(&mut settings.pack_include_vector, "Include streets")
                    .on_hover_text(
                        "Pack vector street tiles beside raster imagery, so road names still \
                         render offline",
                    );
                ui.checkbox(&mut settings.pack_include_satellite, "Include USGS satellite imagery")
                    .on_hover_text(
                        "Pack satellite imagery beside the vector streets, so terrain still \
                         renders offline",
                    );
                ui.checkbox(&mut settings.pack_hires_dem, "High-detail terrain")
                    .on_hover_text(
                        "z12 terrain (~40 m/px) instead of z10 — sixteen times the tiles",
                    );
                let too_big = !crate::offline::within_budget(chasepack.tiles, (chasepack.mb * 1e6) as u64);
                let replacing = crate::offline::snapshot().is_some();
                if replacing { ui.weak("Replaces the saved map area. An interrupted replacement stays incomplete."); }
                if ui
                    .add_enabled(!too_big, egui::Button::new(if replacing { "Replace saved offline map area" } else { "⬇ Download offline pack" }))
                    .on_hover_text(
                        "Save this map area and terrain on this device. Browser storage can be cleared by the browser.",
                    )
                    .clicked()
                {
                    actions.download_chasepack = true;
                }
                if too_big {
                    ui.colored_label(
                        egui::Color32::from_rgb(230, 90, 90),
                        "Limit: 3,000 tiles / 50 MB per area. Zoom in or turn off extra imagery.",
                    );
                }
            }
        });
    }

    fn offline_readiness_rows(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.label(egui::RichText::new("Offline readiness").strong());
        ui.weak("Maps are saved geography. Saved weather is a dated replay; live radar and new warnings need a connection.");
        if let Some(pack) = crate::offline::snapshot() {
            ui.label(format!("{} · {:.1} MB", pack.label, pack.bytes as f64 / 1e6));
            ui.small(pack.coverage());
            ui.label(if pack.ready() { "Map + terrain: ready" } else if !pack.verified && pack.finished {
                "Map + terrain: saved — check availability"
            } else { "Map + terrain: incomplete" });
            ui.small(format!("{} / {} tiles saved", pack.completed, pack.files.len()));
            if let Some(error) = &pack.error { ui.colored_label(egui::Color32::from_rgb(230, 120, 60), error); }
            if self.chasepack.is_none() && pack.finished && ui.button("Check saved area").clicked() {
                crate::offline::verify(&self.spawner, ui.ctx().clone());
            }
        } else {
            ui.label("Map + terrain: not downloaded");
        }
        #[cfg(target_arch = "wasm32")]
        {
            let packs = crate::webcache::known_packs(ui.ctx());
            ui.label(format!("Saved weather: {} replay pack(s)", packs.len()));
            if let Some(status) = crate::webcache::status() { ui.small(status); }
            if crate::webcache::is_saving() {
                if ui.button("Cancel weather download").clicked() { crate::webcache::cancel_save(); }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            } else if ui.button("Save displayed weather for offline replay").clicked() {
                self.save_offline_pack(ui.ctx());
            }
            for pack in packs.iter() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{} · {}", pack.label(), if pack.available { "Ready (saved weather)" } else { "Missing files" }));
                    if ui.add_enabled(pack.available, egui::Button::new("Open replay").small()).clicked() { self.load_offline_pack(pack.clone()); }
                    if ui.add_enabled(!crate::webcache::is_saving(), egui::Button::new("Delete").small()).clicked() { crate::webcache::spawn_remove(pack.key(), ui.ctx()); }
                });
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        ui.weak("Weather: recently viewed scans may be cached; use saved radar files for a guaranteed replay.");
    }

    /// Sidebar header: the site, what you're looking at, its tilt, and the per-product knobs.
    ///
    /// The product list itself is the tree's Radar category (with a plain-English blurb per row);
    /// this section owns everything about the *current* product — the tilt picker and the expert
    /// options that used to hide in the toolbox. All of it writes the same fields the hotkeys do.
    pub(super) fn product_section(&mut self, ui: &mut egui::Ui, actions: &mut ui::layer_options::UiActions) {
        use crate::ui::style;
        let (moment, srv, tilt, custom_product) = {
            let v = &self.views[self.active];
            (v.moment, v.srv, v.tilt, v.custom_product.clone())
        };
        let elevations = self.views[self.active]
            .volume
            .as_ref()
            .map(|v| v.elevations.clone())
            .unwrap_or_default();
        let available_tilts = self.views[self.active].volume.as_ref()
            .map(|v| v.available_tilts(moment))
            .unwrap_or_default();
        let site = self.views[self.active]
            .site
            .clone()
            .unwrap_or_else(|| "Pick a site".to_string());

        let mut pick: Option<(wxdata::level2::Moment, bool)> = None;
        let mut pick_custom: Option<String> = None;
        let mut pick_tilt: Option<usize> = None;
        // Expert knobs for the product you're on, edited through locals so the popup closure
        // doesn't need `self`. They used to live in the toolbox's Product ▸ Options disclosure.
        let mut srv_from_cells = false;
        let mut dealias = self.views[self.active].effective_dealias(self.settings.dealias_velocity);
        let mut full_coverage = self.settings.full_coverage_radar;
        let mut precip_tint = self.settings.precip_tint;
        let mut srv_on = srv;
        let mi = moment.index();
        let (mut dir_deg, mut speed_kt) = {
            let v = &self.views[self.active];
            (v.storm_dir_deg, v.storm_speed_kt)
        };
        let mut thr_on = self.views[self.active].threshold_enabled[mi];
        let mut thr = self.views[self.active].thresholds[mi];
        let mut upper = self.views[self.active].appearance.upper_bounds[mi];
        let mut upper_on = upper.is_some();
        let (vmin, vmax) = moment.value_range();
        let (unit_factor, unit_label) = display_units(moment, &self.settings);
        let health = self.radar_health();
        let (status, status_color) = ui::layers_panel::health_look(health.state());
        let mobile = chrome::compact(ui.ctx());
        let product_rect = (if mobile { egui::Frame::NONE } else { style::glass(ui, 250) })
            .show(ui, |ui| {
                if mobile { ui.spacing_mut().interact_size.y = 48.0; }
                if !mobile {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Radar products").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(egui_phosphor::regular::X).on_hover_text("Close radar controls").clicked() {
                                self.panel_open = false;
                            }
                        });
                    });
                }
                ui.horizontal(|ui| {
                    for (label, m) in [("Reflectivity", Moment::Reflectivity), ("Velocity", Moment::Velocity)] {
                        if ui.selectable_label(custom_product.is_none() && moment == m && !srv, label).clicked() {
                            pick = Some((m, false));
                        }
                    }
                    ui.menu_button("More", |ui| {
                    for (label, m, relative) in [
                        ("Storm relative", Moment::Velocity, true),
                        ("Correlation", Moment::CorrelationCoefficient, false),
                    ] {
                        if ui.selectable_label(custom_product.is_none() && moment == m && (m != Moment::Velocity || srv == relative), label).clicked() {
                            pick = Some((m, relative));
                            ui.close();
                        }
                    }
                    for product in crate::products::PRODUCTS {
                        if ui.button(product.name).clicked() {
                            pick = Some((product.moment, false));
                            ui.close();
                        }
                    }
                    if !self.settings.radar_products.is_empty() {
                        ui.separator();
                        for product in &self.settings.radar_products {
                            if ui
                                .selectable_label(
                                    custom_product.as_deref() == Some(&product.name),
                                    &product.name,
                                )
                                .clicked()
                            {
                                pick_custom = Some(product.name.clone());
                                ui.close();
                            }
                        }
                    }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(
                        egui::RichText::new(egui_phosphor::regular::BROADCAST)
                            .size(24.0).color(crate::theme::accent(self.settings.theme)))
                        .min_size(egui::vec2(42.0, 42.0)).corner_radius(21.0))
                        .on_hover_text("Choose the radar site").clicked() {
                        actions.open_site_dialog = true;
                    }
                    ui.vertical(|ui| {
                        if ui.add(egui::Button::new(egui::RichText::new(&site).strong())
                            .frame(false)).on_hover_text("Choose the radar site").clicked() {
                            actions.open_site_dialog = true;
                        }
                        if let Some(site) = wxdata::sites::site_by_id(&site) {
                            ui.label(egui::RichText::new(format!("{}, {}", site.city, site.state)).size(12.0)
                                .color(ui.visuals().weak_text_color()));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("● {status}"))
                            .size(11.0).color(status_color))
                            .on_hover_text("Radar source freshness");
                    });
                });
                ui.add_space(6.0);
                if !mobile {
                    ui.label(egui::RichText::new(custom_product.as_deref().unwrap_or_else(|| crate::products::name(moment, srv)))
                        .size(style::FONT_BASE).strong());
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Tilt")
                            .size(style::FONT_SM)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .on_hover_text("How high above the ground the beam is looking");
                    let selected = elevations
                        .get(tilt)
                        .map_or_else(|| "Loading…".to_string(), |a| format!("{a:.1}\u{b0}"));
                    egui::ComboBox::from_id_salt("tilt_picker")
                        .selected_text(selected)
                        .width(78.0)
                        .show_ui(ui, |ui| {
                            for (i, angle) in elevations.iter().enumerate() {
                                if !available_tilts.contains(&i) { continue; }
                                if ui
                                    .selectable_label(i == tilt, format!("{angle:.1}\u{b0}"))
                                    .clicked()
                                {
                                    pick_tilt = Some(i);
                                }
                            }
                        });
                    if moment == Moment::Reflectivity {
                        ui.checkbox(&mut thr_on, "Threshold");
                        if thr_on {
                            let t = thr.get_or_insert(16.0);
                            ui.add(egui::DragValue::new(t).range(vmin..=vmax).suffix(" dBZ"));
                        }
                    }
                });
                egui::CollapsingHeader::new("Product settings")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(wxdata::sites::is_nexrad(&site), |ui| {
                            ui.checkbox(&mut full_coverage, "Full coverage radar")
                                .on_hover_text("Show every available NEXRAD gate. Off displays the standard 230 km radius; source data stays loaded.");
                        });
                        if moment == wxdata::level2::Moment::Reflectivity {
                            ui.checkbox(&mut precip_tint, "Tint by precipitation type")
                                .on_hover_text(
                                    "Colour the echo blue where it is falling as snow and pink \
                                     where it is freezing rain or sleet, from the MRMS surface \
                                     type. Reflectivity alone cannot tell them apart.",
                                );
                        }
                        if moment == wxdata::level2::Moment::Velocity {
                            ui.checkbox(&mut dealias, "Dealias").on_hover_text(
                                "Unfold aliased velocity (region-based dealiasing)",
                            );
                            ui.checkbox(&mut srv_on, "Storm-relative");
                            if srv_on {
                                ui.horizontal(|ui| {
                                    ui.label("Motion:");
                                    ui.add(
                                        egui::DragValue::new(&mut dir_deg)
                                            .range(0.0..=359.0)
                                            .suffix("\u{b0}"),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut speed_kt)
                                            .range(0.0..=150.0)
                                            .suffix(" kt"),
                                    );
                                });
                                if ui
                                    .button("From storm cells")
                                    .on_hover_text(
                                        "Set motion to the SCIT storm-cell mean (needs L3 storm cells)",
                                    )
                                    .clicked()
                                {
                                    srv_from_cells = true;
                                }
                            }
                        }
                        // Threshold for the active moment. The slider value stays internal (m/s
                        // for velocity); display honors the Units setting.
                        ui.add_enabled_ui(custom_product.is_none(), |ui| { ui.horizontal(|ui| {
                            ui.checkbox(&mut upper_on, "Maximum value");
                            if upper_on {
                                let ceiling = upper.get_or_insert(vmax);
                                let floor = if thr_on { thr.unwrap_or(vmin) } else { vmin };
                                *ceiling = ceiling.clamp(floor, vmax);
                                let f = unit_factor as f64;
                                ui.add(egui::Slider::new(ceiling, floor..=vmax)
                                    .custom_formatter(move |v, _| format!("{:.2}", v * f))
                                    .custom_parser(move |s| s.parse::<f64>().ok().map(|x| x / f))
                                    .suffix(unit_label));
                            }
                        }); });
                        if moment != Moment::Reflectivity {
                            let f = unit_factor as f64;
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut thr_on, "Threshold");
                                if thr_on {
                                    let t = thr.get_or_insert((vmin + vmax) * 0.5);
                                    ui.add(egui::Slider::new(t, vmin..=vmax)
                                        .custom_formatter(move |v, _| format!("{:.0}", v * f))
                                        .custom_parser(move |s| s.parse::<f64>().ok().map(|x| x / f))
                                        .suffix(unit_label));
                                }
                            });
                        }
                    });
                ui.add_space(8.0);
                if !mobile && ui.add_sized([ui.available_width(), 40.0], egui::Button::new(format!("{}  Custom locations", egui_phosphor::regular::MAP_PIN))).clicked() {
                    self.marker_window.open = true;
                }
            })
            .response
            .rect;
        self.tour_anchors.product = Some(product_rect);

        if let Some(i) = pick_tilt {
            self.views[self.active].tilt = i;
            self.views[self.active].follow_low_cut = false;
            self.views[self.active].error = None;
        }
        if self.settings.precip_tint != precip_tint {
            self.settings.precip_tint = precip_tint;
            self.request_settings_save();
        }
        if self.settings.full_coverage_radar != full_coverage {
            self.settings.full_coverage_radar = full_coverage;
            self.request_settings_save();
        }
        if dealias != self.views[self.active].effective_dealias(self.settings.dealias_velocity) {
            self.views[self.active].dealias_override = Some(dealias);
        }
        // A product row was clicked this frame: it already set the moment and SRV flag, so the
        // knob write-back must not put the pre-click values back.
        if pick.is_none() {
            let v = &mut self.views[self.active];
            v.srv = srv_on;
            v.storm_dir_deg = dir_deg;
            v.storm_speed_kt = speed_kt;
            v.threshold_enabled[mi] = thr_on;
            v.thresholds[mi] = thr;
            v.appearance.upper_bounds[mi] = upper.filter(|_| upper_on).map(|u| u.max(if thr_on { thr.unwrap_or(vmin) } else { vmin }));
        }
        if let Some((moment, relative)) = pick {
            self.apply_palette(PaletteAction::SetMoment(moment, relative), ui.ctx());
        }
        if let Some(product) = pick_custom {
            self.views[self.active].custom_product = Some(product);
        }
        if srv_from_cells {
            if let Some((dir, spd)) = self.scit_mean_motion() {
                let v = &mut self.views[self.active];
                v.storm_dir_deg = dir;
                v.storm_speed_kt = spd;
                v.srv = true;
            }
        }
    }

    /// Chase HUD: the storm-relative numbers a chaser in motion actually needs — where the storm
    /// is, how close it will come and when, and which way to drive to get off its path. Display
    /// only; the arrival cones and NWS warnings already own the alarms.
    pub(super) fn chase_hud(&mut self, ctx: &egui::Context) {
        let metric = self.metric();
        if !self.chase_mode {
            return;
        }
        let Some((lon, lat)) = self.chase_pos else {
            return;
        };
        let me = [lon, lat];
        // Prefer the cell the camera is following, else the nearest tracked cell within 300 km.
        let cell = match &self.follow_cell {
            Some((_, c, _)) => Some(c.clone()),
            None => nearest_cell(self.active_storm_cells(), lon, lat, 300.0).cloned(),
        };
        let Some(c) = cell else { return };
        let (km, bearing) = crate::geo::great_circle(me, [c.lon, c.lat]);
        let dir = c.mvt_deg.unwrap_or(0.0) as f64;
        let kt = c.mvt_kt.unwrap_or(0.0) as f64;
        let (close_km, close_min) =
            crate::geo::closest_approach([c.lon, c.lat], dir, kt, me, 120.0);
        let escape = crate::geo::escape_bearing([c.lon, c.lat], dir, me);
        // Spoken position updates: only while chasing, only when the picture has actually
        // changed, and never more than once a minute — a voice that repeats itself is a voice the
        // user turns off. Reported in whole miles, so a storm parked in place says nothing.
        if self.settings.speak_position && !self.settings.mute_alerts {
            let whole = if metric {
                km.round() as i32
            } else {
                (km / crate::geo::KM_PER_MILE).round() as i32
            };
            let fresh = self.spoke_pos.is_none_or(|(t, m)| {
                m != whole && t.elapsed() >= std::time::Duration::from_secs(60)
            });
            if fresh {
                self.spoke_pos = Some((Instant::now(), whole));
                crate::speech::speak(&wxdata::spoken::position_script(
                    // "Cell O7", not the bare id — a synthesizer reading "O7" alone is a noise.
                    &if c.id.is_empty() {
                        c.title.clone()
                    } else {
                        format!("Cell {}", c.id)
                    },
                    bearing as f32,
                    km,
                    c.mvt_deg,
                    metric,
                ));
            }
        }
        // Urgent when the storm will be on top of you soon. The threshold stays in kilometres
        // whatever the card reads in: five miles of warning is five miles of warning in Bavaria.
        let urgent = close_km < 8.05 && close_min < 20.0;
        let accent = crate::theme::accent(self.settings.theme);
        let red = egui::Color32::from_rgb(230, 70, 70);
        let inset_bottom = (ctx.viewport_rect().bottom() - ctx.content_rect().bottom()).max(0.0);
        // Android floats the bottom card at the same edge; sit above it.
        let dy = if cfg!(target_os = "android") {
            -(inset_bottom + 190.0)
        } else {
            // Above the product pill, which owns the bottom-left corner.
            crate::ui::style::LANE_BOTTOM_CHASE
        };
        egui::Area::new(egui::Id::new("chase_hud"))
            .constrain_to(self.chrome_rect)
            // Pure readout — never take input, or it kills pinch over its corner of the map.
            .interactable(false)
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(14.0, dy))
            .show(ctx, |ui| {
                let frame = mobile::glass(ui, 244).stroke(egui::Stroke::new(
                    if urgent { 2.0 } else { 1.0 },
                    if urgent {
                        red
                    } else {
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                    },
                ));
                frame.show(ui, |ui| {
                    ui.set_width(226.0);
                    let head = if c.id.is_empty() {
                        "Storm".to_string()
                    } else {
                        format!("Storm {}", c.id)
                    };
                    ui.label(
                        egui::RichText::new(head)
                            .size(14.0)
                            .strong()
                            .color(if urgent { red } else { accent }),
                    );
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(k)
                                    .size(12.0)
                                    .color(egui::Color32::from_gray(160)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(v)
                                            .size(13.0)
                                            .strong()
                                            .color(egui::Color32::from_gray(235)),
                                    );
                                },
                            );
                        });
                    };
                    row(
                        ui,
                        "Now",
                        format!(
                            "{} {} ({:.0}°)",
                            crate::geo::fmt_distance(km, metric, 1),
                            cardinal(bearing),
                            bearing
                        ),
                    );
                    if kt > 1.0 {
                        row(
                            ui,
                            "Closest",
                            format!(
                                "{} in {close_min:.0} min",
                                crate::geo::fmt_distance(close_km, metric, 1)
                            ),
                        );
                        row(
                            ui,
                            "Escape",
                            format!("{} ({:.0}°)", cardinal(escape), escape),
                        );
                        row(ui, "Motion", format!("{} at {kt:.0} kt", cardinal(dir)));
                    } else {
                        row(ui, "Motion", "stationary".into());
                    }
                    if let Some(site) = crate::geo::nearest_site_id(lon, lat) {
                        row(ui, "Radar", site);
                    }
                });
            });
        if urgent {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}
