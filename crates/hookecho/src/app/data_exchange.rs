use super::*;

impl HookEchoApp {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn export_active_field(&mut self, ext: &str) {
        let state = self.top_measurement_field(self.active).map(|(_, state)| state);
        if let Some(status) = state.and_then(FieldState::measurement_status) {
            self.toast(ToastKind::Info, status);
            return;
        }
        let frame = state.and_then(|state| state.frame.clone());
        let Some(frame) = frame else {
            self.toast(ToastKind::Info, "No scalar field is active");
            return;
        };
        let name = format!("hookecho-{}.{}", frame.descriptor.id.0, ext);
        let Some(path) = crate::dialog::save_path(&name, ext) else {
            return;
        };
        let result = if ext == "nc" {
            frame.write_netcdf(&path).map(|()| None)
        } else {
            std::fs::File::create(&path).map_err(anyhow::Error::from).and_then(|file| {
                let output = std::io::BufWriter::new(file);
                if ext == "tif" {
                    frame.write_geotiff(output).map(|()| None)
                } else {
                    frame.write_csv(output).map(Some).map_err(anyhow::Error::from)
                }
            })
        };
        let result = result.and_then(|rows| {
            crate::dialog::finish_save(&path).map_err(anyhow::Error::msg)?;
            Ok(rows)
        });
        match result {
            Ok(Some(rows)) => self.toast(ToastKind::Success, format!("Exported {rows} native values")),
            Ok(None) => self.toast(ToastKind::Success, "Exported native-value field"),
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                self.toast(ToastKind::Error, format!("Field export failed: {error}"));
            }
        }
    }

    pub(super) fn measure_region_field(&mut self, pane: usize) {
        let [a, b] = self.region_points.as_slice() else { return; };
        if pane >= self.views.len() {
            self.region_pending_field = None;
            return;
        }
        let mut choices = self.settings.ordered_fields().rev().filter_map(|layer| {
            self.enabled_field_opacity(pane, layer)?;
            let state = self.field_state(pane, layer)?;
            let descriptor = state.frame.as_ref().map(|frame| frame.descriptor)
                .or_else(|| state.measurement_status().and_then(|_| layer.descriptor()))?;
            (!matches!(descriptor.value_kind, wxdata::field::ValueKind::Categorical
                | wxdata::field::ValueKind::Mask | wxdata::field::ValueKind::Vector))
                .then_some((layer, state))
        });
        let Some((layer, state)) = choices.next() else {
            self.region_pending_field = None;
            return;
        };
        let Some(frame) = state.frame.as_ref() else {
            self.region_pending_field = state.metadata.as_ref()
                .map(|(_, stamp)| (pane, layer, stamp.source_identity.clone()));
            return;
        };
        self.region_analysis = frame.statistics_in_box(*a, *b).map(|stats| RegionAnalysis {
            product: frame.descriptor.short_name,
            units: frame.descriptor.units,
            valid: frame.stamp.valid_time,
            stats,
            correlation: choices.next().and_then(|(_, other)| {
                let other = other.frame.as_ref()?;
                frame.correlation_in_box(other, *a, *b).map(|stats| RegionCorrelation {
                    product: other.descriptor.short_name,
                    units: other.descriptor.units,
                    stats,
                })
            }),
        });
        self.region_pending_field = None;
    }

    pub(super) fn region_measurement_status(&self) -> Option<&'static str> {
        let (pane, layer, key) = self.region_pending_field.as_ref()?;
        let state = self.field_state(*pane, *layer);
        if state.and_then(|state| state.metadata.as_ref()).is_none_or(|(_, stamp)| stamp.source_identity != *key) {
            return Some("Scan changed · select the area again");
        }
        state.and_then(FieldState::measurement_status)
    }

    pub(super) fn export_region_stats(&mut self) {
        if let Some(status) = self.region_measurement_status() {
            self.toast(ToastKind::Info, status);
            return;
        }
        if self.region_analysis.is_none()
            && self.radar_scatter.is_none()
            && self.radar_time_series.is_none()
        {
            self.toast(ToastKind::Info, "Select a field area first");
            return;
        }
        let [a, b] = self.region_points.as_slice() else {
            self.toast(ToastKind::Info, "Select a field area first");
            return;
        };
        let mut csv = self.region_analysis.as_ref().map_or_else(String::new, |analysis| {
            let stats = &analysis.stats;
            format!(
            "product,valid_time,units,west,south,east,north,count,min,max,mean,std_dev\n{},{},{},{},{},{},{},{},{},{},{},{}\n\nbin,count\n",
            analysis.product,
            analysis.valid.to_rfc3339(),
            analysis.units,
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
            stats.count,
            stats.min,
            stats.max,
            stats.mean,
            stats.std_dev,
            )
        });
        if let Some(analysis) = &self.region_analysis {
            for (bin, count) in analysis.stats.histogram.iter().enumerate() {
                use std::fmt::Write;
                let _ = writeln!(csv, "{bin},{count}");
            }
            if let Some(pair) = &analysis.correlation {
                use std::fmt::Write;
                let _ = write!(
                    csv,
                    "\npaired_product,paired_units,count,pearson_r,slope,intercept\n{},{},{},{},{},{}\n",
                    pair.product, pair.units, pair.stats.count, pair.stats.pearson_r,
                    pair.stats.slope, pair.stats.intercept,
                );
            }
        }
        if let Some(pairs) = &self.radar_scatter {
            use std::fmt::Write;
            let _ = write!(
                csv,
                "\nradar_x,radar_y,x_units,y_units,count,pearson_r,slope,intercept,west,south,east,north\n{},{},{},{},{},{},{},{},{},{},{},{}\n\nx,y\n",
                pairs.x.short_name(), pairs.y.short_name(), pairs.x.units(), pairs.y.units(),
                pairs.points.len(), pairs.pearson_r, pairs.slope, pairs.intercept,
                a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1]),
            );
            for &[x, y] in &pairs.points {
                let _ = writeln!(csv, "{x},{y}");
            }
        }
        if let Some(series) = &self.radar_time_series {
            use std::fmt::Write;
            let _ = write!(
                csv,
                "\ntime_series_product,units,longitude,latitude,count\n{},{},{},{},{}\n\ntime,value\n",
                series.moment.short_name(),
                series.moment.units(),
                series.lon,
                series.lat,
                series.samples.len(),
            );
            for sample in &series.samples {
                let _ = writeln!(csv, "{},{}", sample.time.to_rfc3339(), sample.value);
            }
        }
        match crate::dialog::save_bytes("hookecho-region-statistics.csv", "csv", csv.as_bytes()) {
            crate::dialog::Saved::Where(where_) => {
                self.toast(ToastKind::Success, format!("Statistics saved to {where_}"))
            }
            crate::dialog::Saved::Failed(error) => {
                self.toast(ToastKind::Error, format!("Statistics export failed: {error}"))
            }
            crate::dialog::Saved::Cancelled => {}
        }
    }

    pub(super) fn export_detector_history(&mut self) {
        if self.detector_history.is_empty() {
            self.toast(ToastKind::Info, "No detector history yet");
            return;
        }
        match crate::detector_history::to_json(&self.detector_history) {
            Ok(json) => match crate::dialog::save_bytes(
                "hookecho-detector-history.json",
                "json",
                json.as_bytes(),
            ) {
                crate::dialog::Saved::Where(where_) => self.toast(
                    ToastKind::Success,
                    format!("Detector history saved to {where_}"),
                ),
                crate::dialog::Saved::Failed(error) => self.toast(
                    ToastKind::Error,
                    format!("Detector history export failed: {error}"),
                ),
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(
                ToastKind::Error,
                format!("Detector history export failed: {error}"),
            ),
        }
    }

    pub(super) fn export_forecast_verification(&mut self) {
        use wxdata::field::DataClass;
        let active = &self.views[self.active].fields_on;
        let frames: Vec<_> = crate::render::FieldLayer::draw_order()
            .filter(|layer| active.contains(layer))
            .filter_map(|layer| self.field_state(self.active, layer)?.frame.as_ref())
            .collect();
        let result = crate::fielddiff::verification_pair(&frames).and_then(|(field, reference)| {
            let cutoff = Utc::now();
            let record = |f: &wxdata::field::FieldFrame| serde_json::json!({
                "product": f.descriptor.id.0,
                "source": &f.stamp.source_identity,
                "issue_time": f.stamp.issue_time,
                "run_time": f.stamp.run_time,
                "valid_time": f.stamp.valid_time,
                "received_at": f.stamp.received_time,
                "interval": "instant",
                "bounds_wsen": [f.grid.lon_west, f.grid.lat_south, f.grid.lon_east, f.grid.lat_north],
            });
            let (metrics, reference_json) = match reference {
                Some(reference) => {
                    let mut grid = record(reference);
                    grid["kind"] = "grid".into();
                    (crate::fielddiff::verify_forecast(field, reference)?, grid)
                }
                None => (
                    crate::fielddiff::verify_stations(field, &self.metars, chrono::Duration::minutes(30))?,
                    serde_json::json!({
                        "kind": "METAR stations",
                        "source": "aviationweather.gov",
                        "time_tolerance_minutes": 30,
                        "stations_loaded": self.metars.len(),
                    }),
                ),
            };
            let (schema, key) = if field.stamp.class == DataClass::Forecast {
                ("hookecho.forecast-verification.v1", "forecast")
            } else {
                ("hookecho.surface-analysis-residuals.v1", "analysis")
            };
            Ok(serde_json::to_vec_pretty(&serde_json::json!({
                "schema": schema,
                (key): record(field),
                "observation_cutoff": cutoff,
                "reference": reference_json,
                "units": field.descriptor.units,
                "metrics": metrics,
            }))?)
        });
        match result {
            Ok(bytes) => match crate::dialog::save_bytes(
                "hookecho-field-verification.json",
                "json",
                &bytes,
            ) {
                crate::dialog::Saved::Where(where_) => self.toast(
                    ToastKind::Success,
                    format!("Verification saved to {where_}"),
                ),
                crate::dialog::Saved::Failed(error) => self.toast(
                    ToastKind::Error,
                    format!("Verification export failed: {error}"),
                ),
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(ToastKind::Error, format!("Cannot verify: {error}")),
        }
    }

    pub(super) fn export_diagnostics(&mut self) {
        let sources = self
            .overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .diagnostics();
        let (cache, cache_stats_ready, storage_error) = wxdata::object_cache::known_stats();
        let cache: Vec<_> = cache
            .into_iter()
            .map(|row| serde_json::json!({
                "family": row.family,
                "objects": row.objects,
                "bytes": row.bytes,
                "cap": row.cap,
            }))
            .collect();
        let counters: serde_json::Map<String, serde_json::Value> = wxdata::stats::snapshot()
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.into()))
            .collect();
        let encoded_scan_bytes = self.radar_memory.bytes(self.scan_cache.iter().map(|(_, scan)| scan).chain(self.views.iter().flat_map(|view| view.retained_scans())));
        let radar_budget = RadarLimits::current(&self.settings).payload_bytes;
        let (gpu_bytes, shadow_bytes) = crate::gpu_metrics::memory();
        let pane_metrics: Vec<_> = self.views.iter().enumerate().map(|(idx, view)| serde_json::json!({
            "pane":idx, "binned_bytes":view.binned_cache_bytes(),
            "radar_upload_requested":self.pane_upload_tokens.get(&idx).copied().unwrap_or(0),
            "radar_upload_prepared":crate::gpu_metrics::uploads()[idx], "map_gpu_p50_p95_ms":crate::gpu_metrics::percentiles(idx as u32), "skipped_unavailable_frames":view.skipped_frames,
            "derived_bytes":self.pane_custom_sweep.get(&idx).map_or(0, |sweep| sweep.data.len() + sweep.data16.as_ref().map_or(0, |data| data.len() * 2)),
        })).collect();
        let (scan_starts, scan_joins, scan_active) = self.scan_loads.stats();
        let (shared_starts, shared_joins, shared_active) = wxdata::shared_read::byte_stats();
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schema": "hookecho.diagnostics/v2",
            "captured_at": Utc::now(),
            "version": env!("CARGO_PKG_VERSION"),
            "platform": {
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            },
            "renderer": &self.renderer_info,
            "timeline_availability": self.timeline_frame_statuses(),
            "recent_interactions": self.interaction_history,
            "shared_level2_scans": { "started":scan_starts, "joined":scan_joins, "active_keys":scan_active },
            "shared_downloads": { "started":shared_starts, "joined":shared_joins, "active_keys":shared_active },
            "undo_history": { "entries":self.undo_history.len(), "serialized_bytes":self.undo_history.iter().map(|(_, bytes)| bytes).sum::<usize>() },
            "reproduction": {
                "active_pane": self.active,
                "link_cameras": self.link_cameras,
                "link_times": self.link_times,
                "panes": self.views.iter().map(MapView::diagnostic_state).collect::<Vec<_>>(),
                "privacy": "Camera coordinates, markers, user product names, local paths, credentials and raw errors are excluded.",
            },
            "sources": sources,
            "cache": {
                "families": cache,
                "stats_ready": cache_stats_ready,
                "degraded": storage_error.is_some(),
                "storage_error": storage_error.map(|_| "storage unavailable"),
            },
            "performance_counters": counters,
            "radar_pipeline_events": wxdata::stats::radar_events(),
            "radar_pipeline_scope": "UTC compares systems; monotonic_ms compares local stages. Join upload/paint by token and pane. Paint records draw commands; actual compositor presentation, first byte and upstream publication are unavailable unless explicitly recorded. Overlapping durations must not be summed.",
            "render_metrics": {
                "map_gpu_timestamps_supported":crate::gpu_metrics::supported(), "nominal_gpu_bytes":gpu_bytes, "cpu_upload_shadow_bytes":shadow_bytes, "encoded_scan_payload_bytes":encoded_scan_bytes, "panes":pane_metrics,
                "radar_payload_budget_bytes":radar_budget,
                "radar_payload_highwater_bytes":self.radar_memory_highwater,
                "radar_cache_evictions":self.radar_cache_evictions,
                "radar_payload_over_budget":encoded_scan_bytes > radar_budget,
                "visual_quality_degraded":crate::ui::motion::degraded(),
                "adaptive_quality_reduced":self.adaptive.reduced,
                "ui_cpu_p95_ms":self.adaptive.p95_ms(),
                "ui_setup_cpu_p95_ms":self.adaptive.setup_p95_ms(),
                "chrome_cpu_p95_ms":self.adaptive.chrome_p95_ms(),
                "primary_chrome_cpu_p95_ms":self.adaptive.primary_chrome_p95_ms(),
                "window_chrome_cpu_p95_ms":self.adaptive.window_chrome_p95_ms(),
                "secondary_chrome_cpu_p95_ms":self.adaptive.secondary_chrome_p95_ms(),
                "pane_sync_cpu_p95_ms":self.adaptive.sync_p95_ms(),
                "map_build_cpu_p95_ms":self.adaptive.map_p95_ms(),
                "ui_tail_cpu_p95_ms":self.adaptive.tail_p95_ms(),
                "gesture_cadence_p95_ms":self.adaptive.cadence_p95_ms(),
                "scope":"Map draw timing excludes uploads and wind advection. Memory excludes metadata, allocator and driver overhead and framework resources.",
            },
        }))
        .expect("diagnostics values are serializable");
        match crate::dialog::save_bytes("hookecho-diagnostics.json", "json", &bytes) {
            crate::dialog::Saved::Where(where_) => self.toast(
                ToastKind::Success,
                format!("Diagnostics saved to {where_}"),
            ),
            crate::dialog::Saved::Failed(error) => self.toast(
                ToastKind::Error,
                format!("Diagnostics export failed: {error}"),
            ),
            crate::dialog::Saved::Cancelled => {}
        }
    }

    /// Export settings + referenced color tables to a portable JSON bundle (a save dialog on
    /// desktop, a download in a browser).
    pub(super) fn export_settings_bundle(&mut self) {
        let json = match self.settings.export_bundle() {
            Ok(json) => json,
            Err(e) => {
                log::warn!("settings export failed: {e}");
                self.toast(ToastKind::Error, format!("Settings export failed: {e}"));
                return;
            }
        };
        match crate::dialog::save_bytes("hookecho-settings.json", "json", json.as_bytes()) {
            crate::dialog::Saved::Where(w) => {
                self.toast(ToastKind::Success, format!("Settings saved to {w}"))
            }
            crate::dialog::Saved::Failed(e) => {
                log::warn!("settings export failed: {e}");
                self.toast(ToastKind::Error, format!("Settings export failed: {e}"));
            }
            crate::dialog::Saved::Cancelled => {}
        }
    }

    /// Import a settings bundle (rfd open dialog). The next-frame dirty-diff reloads palettes
    /// and persists, and the UI (theme, layers, markers…) updates live from the new settings.
    pub(super) fn import_settings_bundle(&mut self) {
        crate::dialog::request_open(crate::dialog::ImportKind::SettingsBundle, "");
    }

    /// Start bounded preparation without reading or parsing the selected document on the UI.
    pub(super) fn apply_import(&mut self, import: crate::dialog::Import, ctx: &egui::Context) {
        if self.import_pending.is_some() {
            self.toast(ToastKind::Error, "An import is already running");
            return;
        }
        if import.kind == crate::dialog::ImportKind::MarkerIcon
            && crate::settings::marker_index(&self.settings.markers, &import.tag).is_none()
        {
            crate::dialog::finish_import();
            self.toast(ToastKind::Error, "The marker for that icon no longer exists");
            return;
        }
        self.toast(ToastKind::Info, format!("Importing {}…", import.name()));
        let gis_config = self.settings.placefiles.iter()
            .find(|cfg| cfg.url == format!("gis:{}", import.name())).cloned();
        self.import_pending = Some(crate::imports::start(import, gis_config, &self.spawner, ctx.clone()));
    }

    pub(super) fn apply_prepared_import(&mut self, prepared: crate::imports::Prepared, ctx: &egui::Context) {
        use crate::imports::Prepared;
        match prepared {
            Prepared::Settings { settings, gis } => self.apply_settings_bundle(*settings, gis, ctx),
            Prepared::Palette { import, text } => {
                if import.tag == crate::ui::palette_editor::EDITOR_TAG {
                    self.palette_editor.pending_import = Some(text);
                } else {
                    let value = if import.bytes.is_some() {
                        let name = import.name();
                        self.settings.web_files.insert(name.clone(), text);
                        name
                    } else { import.path.to_string_lossy().into_owned() };
                    self.settings.palettes.insert(import.tag, value);
                }
            }
            Prepared::Gpx { name, track } => {
                let n = track.points.len();
                self.chase_replay.load(track, name);
                self.toast(ToastKind::Info, format!("Loaded {n} track points"));
            }
            Prepared::Gis {
                content, layer,
                #[cfg(target_arch = "wasm32")]
                stored_reference,
            } => {
                if !layer.matches_config(self.settings.placefiles.iter().find(|cfg| cfg.url == layer.key)) {
                    self.toast(ToastKind::Error, "The GIS layer changed during import. Import it again to use its current style.");
                    return;
                }
                let items = layer.file.items.len();
                #[cfg(not(target_arch = "wasm32"))]
                self.settings.web_files.insert(layer.key.clone(), content);
                #[cfg(target_arch = "wasm32")]
                {
                    let Some(reference) = stored_reference else {
                        self.toast(ToastKind::Error, "The GIS source was not saved");
                        return;
                    };
                    self.settings.insert_browser_gis(layer.key.clone(), reference, content);
                }
                if !self.settings.placefiles.iter().any(|cfg| cfg.url == layer.key) {
                    self.settings.placefiles.push(crate::settings::PlacefileConfig {
                        url: layer.key.clone(), enabled: true, opacity: 1.0,
                        gis_label_field: None, gis_color_field: None,
                        gis_valid_start_field: None, gis_valid_end_field: None,
                    });
                }
                self.install_imported_gis(layer);
                self.toast(ToastKind::Success, format!("Imported {items} GIS features"));
            }
            Prepared::CameraReplay(sequence) => self.camera_replay.install(sequence),
            Prepared::Ensemble(snapshot) => self.forecast_lab.install(*snapshot),
            Prepared::Case(case) => {
                let mut added_bookmarks = Vec::new();
                for bookmark in case.bookmarks {
                    if !self.settings.bookmarks.contains(&bookmark) && !added_bookmarks.contains(&bookmark) {
                        added_bookmarks.push(bookmark);
                    }
                }
                let undo = UndoEntry::Layout {
                    snapshot: self.capture_recovery_snapshot(),
                    active_workspace: self.active_workspace.clone(),
                    case: Some(Box::new(CaseUndo {
                        strokes: self.strokes.clone(),
                        draw_undo: self.draw_undo.clone(),
                        draw_redo: self.draw_redo.clone(),
                        added_bookmarks: added_bookmarks.clone(),
                        radar_session: self.radar_session.clone(),
                        analyst_session: self.analyst_session.clone(),
                        return_workspace: self.workspace_return_session.clone(),
                        archives: self.views.iter().map(CaseArchive::capture).collect(),
                    })),
                };
                if !self.push_undo(undo) {
                    self.toast(ToastKind::Error, "Save or clear your drawings first. This case would exceed the Undo limit.");
                    return;
                }
                self.undo_suspended = true;
                self.apply_workspace(&case.workspace, ctx);
                self.undo_suspended = false;
                self.strokes = case.annotations
                    .into_iter()
                    .map(|stroke| {
                        let [r, g, b, a] = stroke.rgba;
                        Stroke2d {
                            points: stroke.points,
                            color: egui::Color32::from_rgba_unmultiplied(r, g, b, a),
                            width: stroke.width,
                        }
                    })
                    .collect();
                self.draw_undo.clear();
                self.draw_redo.clear();
                self.draw_gesture_active = false;
                self.settings.bookmarks.extend(added_bookmarks);
                for (view, pane) in self.views.iter_mut().zip(case.panes) {
                    let pinned_objects = !pane.radar_objects.is_empty();
                    if pinned_objects {
                        let date = pane.selected_time.map(|time| time.date_naive()).unwrap_or(view.timeline.date);
                        view.restore_replay_frames(pane.site, date,
                            pane.radar_objects.into_iter().map(Identifier::new).collect());
                    }
                    if let Some(time) = pane.selected_time {
                        view.timeline.date = time.date_naive();
                        view.timeline.playhead = view.timeline.frames.iter().enumerate()
                            .filter_map(|(index, frame)| frame.date_time().map(|at| (index, (at - time).abs())))
                            .min_by_key(|(_, distance)| *distance)
                            .map(|(index, _)| index)
                            .unwrap_or(0);
                        // Live snapshots reopen by time once a completed archive is listed.
                        view.timeline.seek_target = (!pinned_objects).then_some(time);
                        view.timeline.following = false;
                    }
                }
                self.toast(ToastKind::Success, format!("Opened case: {}", case.name));
            }
            Prepared::Icon { marker_id, name } => {
                if let Some(marker) = self.settings.markers.iter_mut().find(|m| m.id == marker_id) {
                    marker.icon = Some(name);
                } else { self.toast(ToastKind::Error, "The marker for that icon no longer exists"); }
            }
            Prepared::Asset(import) => self.apply_imported_asset(import),
        }
    }

    fn apply_imported_asset(&mut self, import: crate::dialog::Import) {
        use crate::dialog::ImportKind as K;
        match import.kind {
            K::AlertSound => {
                let file = import.path.to_string_lossy().into_owned();
                let sound = crate::settings::AlertSound::Custom(file);
                match import.tag.as_str() {
                    "New scan" => self.settings.scan_sound = sound,
                    "Warning" => self.settings.warn_sound = sound,
                    "Tornado / severe" => self.settings.storm_warn_sound = sound,
                    "Emergency" => self.settings.emergency_sound = sound,
                    "TDS" => self.settings.tds_sound = sound,
                    "Rotation" => self.settings.rotation_sound = sound,
                    "Lightning" => self.settings.lightning_sound = sound,
                    other => log::warn!("no alert sound row named '{other}'"),
                }
            }
            _ => unreachable!("prepared assets have an asset kind"),
        }
    }

    /// Install the already normalized geometry; sync_placefiles must not parse it again.
    fn install_imported_gis(&mut self, layer: crate::imports::Gis) {
        let enabled = self.settings.placefiles.iter().find(|cfg| cfg.url == layer.key)
            .is_some_and(|cfg| cfg.enabled);
        self.placefiles.retain(|loaded| loaded.url != layer.key);
        self.placefiles.push(LoadedPlacefile { url: layer.key, enabled, pf: layer.file,
            last_fetch: Some(Instant::now()), loaded: true, error: None, attributes: layer.attributes });
        self.invalidate_placefiles();
    }

    fn apply_settings_bundle(&mut self, mut settings: crate::settings::Settings,
        gis: Vec<crate::imports::Gis>, ctx: &egui::Context)
    {
        // Another device's backup cannot complete or reopen this device's tour.
        settings.setup_done = self.settings.setup_done;
        settings.radar_lesson.clone_from(&self.settings.radar_lesson);
        self.settings = settings;
        self.placefiles.retain(|loaded| !loaded.url.starts_with("gis:"));
        self.invalidate_placefiles();
        for layer in gis { self.install_imported_gis(layer); }
        self.restore_overlay_settings();
        self.palettes.reload(&self.settings.palette_paths());
        self.sync_placefiles(ctx);
        crate::platform::restore_background_alerts(self.settings.background_alerts);
        crate::platform::set_battery_saver(self.settings.battery_saver);
        self.settings_checked = None;
        self.toast(ToastKind::Success, "Settings imported. Review and enable imported plugins in Layers.");
    }
}
