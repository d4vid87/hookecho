use super::*;

impl HookEchoApp {
    /// Render one pane into `prect`: input, tiles, radar, paint callback, and painter overlays.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        idx: usize,
        prect: egui::Rect,
        clear_tiles: bool,
        clear_vector: bool,
        first: bool,
        last: bool,
        placefile_labels: &[PlaceLabel],
    ) {
        crate::prof_scope!("render_pane");
        let vp = (prect.width(), prect.height());
        if LIGHTWEIGHT_VIEWER {
            self.views[idx].camera.restrict_north_america(vp);
        }
        let radar_only = self.radar_only_active();
        self.labels.begin_pane();
        let mut pane_overlay = self.prepare_pane_overlay(idx, self.pane_warning_frame(idx));
        let trace_started = crate::map_trace::enabled().then(Instant::now);
        let mut place_label_work = 0;
        let mut place_label_budget = crate::map_work::LabelBudget::default();
        use crate::tiles::BasemapStyle;
        if idx == self.active && self.worldwide_view()
            && ctx.data(|data| data.get_temp::<bool>(egui::Id::new(("worldwide_auto_source", idx))).unwrap_or(false)) {
            let center = self.views[idx].camera.center;
            let (lon, lat) = crate::render::mercator::world_to_lonlat(center.0, center.1);
            let source = BasemapStyle::worldwide_for_location(lon, lat);
            let key = egui::Id::new(("worldwide_source_candidate", idx));
            if self.gesture_live || self.views[idx].camera_motion.active() || source == self.views[idx].basemap {
                ctx.data_mut(|data| data.remove::<(BasemapStyle, f64)>(key));
            } else {
                let now = ctx.input(|input| input.time);
                let candidate = ctx.data_mut(|data| *data.get_temp_mut_or_insert_with(key, || (source, now)));
                if candidate.0 != source {
                    ctx.data_mut(|data| data.insert_temp(key, (source, now)));
                } else if now - candidate.1 >= 1.5 {
                    self.select_worldwide_source(source);
                    ctx.data_mut(|data| data.remove::<(BasemapStyle, f64)>(key));
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(1500));
            }
        }
        // This pane's own basemap: panes are independent, the tile caches are keyed by style.
        // `Auto` resolves here rather than where it is stored, so the stored choice keeps
        // following the theme instead of being frozen the first time it is rendered.
        let selected_style = self.views[idx].basemap.resolve(ui.visuals().dark_mode);
        let hide_imagery = radar_only && selected_style.is_raster()
            && !selected_style.is_canada_radar() && selected_style.weather_product_kind().is_none();
        let pane_style = if hide_imagery {
            BasemapStyle::Auto.resolve(ui.visuals().dark_mode)
        } else { selected_style };
        // Hybrid satellite is both: Esri imagery from the raster path, roads and boundaries from
        // the vector one drawn on top of it.
        let is_vector = pane_style.vector_palette().is_some();
        let palette = pane_style.vector_palette().unwrap_or_default();
        self.pane_vtiles[idx].set_ctx(ctx.clone());
        let mut map_details = self.settings.map_details.resolve(self.show_radar_sites);
        map_details.extrude_buildings = is_vector
            && !self.views[idx].camera.globe
            && self.views[idx].camera.pitch_deg > 1.0
            && self.views[idx].camera.zoom >= 12.0
            && self.settings.map_quality != crate::settings::MapQuality::Performance;
        let clear_vector = clear_vector | self.pane_vtiles[idx].set_style(palette)
            | self.pane_vtiles[idx].set_details(map_details)
            | self.pane_vtiles[idx].set_theme(self.settings.theme)
            | self.pane_vtiles[idx].set_simplified(
                // Keep one mesh style on Family Hub so adaptive quality changes during a
                // pinch don't invalidate the tile cache and queue another round of meshing.
                crate::family_hub()
                || self.settings.map_quality == crate::settings::MapQuality::Performance
                || (self.settings.map_quality == crate::settings::MapQuality::Auto && self.adaptive.reduced));
        let is_raster = pane_style.is_raster();
        let analysis = self.analysis_grid();
        let phone = self.phone_active;
        let phone_compare = phone && analysis;
        if phone_compare {
            self.mobile_occlusion.push(lean_chrome::analysis::phone_header_rect(prect));
        } else if analysis {
            self.mobile_occlusion.push(lean_chrome::analysis::header_rect(prect));
        }
        let Some(pane_input::PaneInput { response, map_input, box_claimed }) =
            self.handle_pane_input(ui, ctx, idx, prect, pane_style, &pane_overlay, analysis, radar_only)
        else { return };

        // Center a storm replay before collecting tile coverage for the exact staged scan.
        let centered_radar = if self.storm_history_centering(idx) {
            let radar = self.pane_radar_with_comparison(idx, ctx);
            self.center_storm_replay(idx, radar.0.is_some(), radar.1 && radar.2.is_none()
                && self.views[idx].timeline.forecast_hour().is_none() && !self.comparing_forecast());
            Some(radar)
        } else { None };
        // --- Tiles (shared caches, per-pane visible list) ---
        if LIGHTWEIGHT_VIEWER {
            self.views[idx].camera.restrict_north_america(vp);
        }
        let cam = self.views[idx].camera;
        // High-DPI screens render a 256-px raster tile across `ppp`× more physical pixels, which
        // looks blurry (bad on the S24's ~3.75× density). Fetch `round(log2(ppp))` levels deeper so
        // tiles land near 1:1. Desktop (ppp 1) → +0.
        //
        // Capped at +1, not +2: each level quadruples the tiles covering the same ground, so +2
        // asked a phone to fetch, decode, and hold 16× the imagery of a desktop for a screen that
        // is a few inches across. +1 is 4×, still sharper than the panel resolves.
        // A metered link drops to +0: the deeper level is a sharpness nicety, and it costs four
        // tile downloads for every one.
        let bias_cap = if crate::family_hub() || crate::platform::is_metered() {
            0.0
        } else {
            1.0
        };
        let raster_bias = if pane_style.tiles_are_512() || self.tiles.is_retina(pane_style) {
            // 512-px and `@2x` providers already carry the extra detail in the tile itself;
            // biasing on top would fetch four of them per screen tile for nothing.
            0.0
        } else {
            ctx.pixels_per_point()
                .max(1.0)
                .log2()
                .round()
                .clamp(0.0, bias_cap) as f64
        };
        let selected_time = if hide_imagery { None } else { self.prepare_satellite_pane(idx, pane_style) };
        let timed = pane_style.timed();
        let visible = if is_raster && (!timed || selected_time.is_some()
            || self.goes[idx].displayed.is_some()) {
            let cover = self.views[idx].tile_detail.cover(&cam, vp, self.tiles.max_z(pane_style), raster_bias);
            let controller = if self.settings.link_satellite_times { self.active } else { idx };
            let canada_transition = pane_style.is_canada_radar() && self.goes[idx].displayed != selected_time;
            if timed && (canada_transition || self.goes.get(controller).is_some_and(|catalog| catalog.playing)) {
                crate::tiles::fit_playback_cover(&cam, vp, cover, self.views.len())
            } else { cover }
        } else {
            Vec::new()
        };
        let (satellite_time, lookahead) = if timed && !visible.is_empty() {
            self.prepare_imagery_playback(ctx, idx, pane_style, selected_time, &visible)
        } else {
            (selected_time, None)
        };
        if self.views[idx].show_legend {
            if let Some(valid) = satellite_time.filter(|_| pane_style.ndfd_layer().is_some()) {
                self.ndfd_legends.update(ctx, &self.spawner, &self.http, pane_style, valid);
            }
        }
        self.tiles.set_goes_time(satellite_time);
        let is_raster = is_raster && (!pane_style.timed() || satellite_time.is_some());
        if is_raster {
            self.tiles.request_missing(pane_style, &visible);
            self.tiles.promote_visible(pane_style, &visible);
        }
        if let Some(time) = lookahead.filter(|_| !self.gesture_live) {
            self.tiles.prefetch_exact_frame(pane_style, time, &visible);
        }
        let satellite_status = if pane_style.timed() {
            let ready = self.tiles.visible_ready(pane_style, &visible);
            self.goes[idx].imagery_ready = ready;
            self.goes[idx].imagery_incomplete = self.tiles.visible_failed(pane_style, &visible)
                || lookahead.is_some_and(|time| self.tiles.visible_failed_at(pane_style, Some(time), &visible));
            let status = if let Some(time) = satellite_time {
                let state = if ready { "Displayed" } else if self.goes[idx].imagery_incomplete { "Incomplete / retrying" } else { "Loading" };
                if pane_style.ndfd_layer().is_some() {
                    format!("{} · {state} · valid {}", pane_style.label(), time.format("%a %b %-d %HZ"))
                } else {
                    let offset = self.views[idx].presented_time().map_or_else(String::new, |radar| format!(" · Δ radar {:+.0}s", (time - radar).num_milliseconds() as f64 / 1000.0));
                    format!("{} · {state} {}{offset}", pane_style.label(), crate::timefmt::fmt_clock(time, self.active_tz(), false))
                }
            } else if lookahead.is_some() {
                let state = if self.goes[idx].imagery_incomplete { "Incomplete / retrying" } else { "Loading frame" };
                format!("{} · {state}", pane_style.label())
            } else { format!("{} · frame unavailable", pane_style.label()) };
            Some(status)
        } else { None };
        // Raster maps use vector tiles only for city and road labels. Blank White skips both.
        let uses_vector_tiles = pane_style != BasemapStyle::BlankWhite
            && (is_vector || map_details.show_city_roads);
        let (visible_vector, vlabels, visible_vector_tiles) = if !uses_vector_tiles {
            self.vlabel_cache[idx] = None;
            (Vec::new(), None, Vec::new())
        } else {
            let vis = self.pane_vtiles[idx].request_view(&cam, vp, self.gesture_live, if self.adaptive.reduced && self.settings.map_quality == crate::settings::MapQuality::Auto { crate::settings::MapQuality::Performance } else { self.settings.map_quality });
            // Deep-copying every visible place name every frame (for every pane) showed up at the
            // 4-10 fps the phone runs at. The set only changes when the visible tiles do, or when
            // a tile's labels finish tessellating — both bump the key below.
            // Compared before it is built: the key holds every visible tile and world copy, and
            // cloning it to ask "did this change" was itself a per-pane, per-frame allocation.
            let gen = self.pane_vtiles[idx].label_generation();
            let stale = self
                .vlabel_cache[idx]
                .as_ref()
                .is_none_or(|((k_tiles, k_gen), _)| *k_gen != gen || *k_tiles != vis);
            if stale && (!self.gesture_live || self.vlabel_cache[idx].is_none()) {
                let labels = crate::labelplace::BasemapLabels::new(
                    self.pane_vtiles[idx].labels_for_view(&vis),
                    (pane_style == BasemapStyle::Obsidian).then_some(cam.center),
                );
                self.vlabel_cache[idx] = Some(((vis.clone(), gen), Arc::new(labels)));
            }
            // An `Arc` handle, not a deep copy of every visible place name — the cache existed to
            // stop the *lookup* running every frame, but the copy it returned survived it.
            let labels = self
                .vlabel_cache[idx]
                .as_ref()
                .map(|(_, l)| l.clone());
            (if is_vector { vis.clone() } else { Vec::new() }, labels, vis)
        };
        // Raster relevance and eviction need the union of this frame's pane covers.
        let new_tiles = if last { self.tiles.drain_ready_for_frame(&mut self.map_upload_budget) } else { Vec::new() };
        let drop_tiles = if last {
            self.tiles.evict_excess()
        } else {
            Vec::new()
        };
        let drop_vector_tiles = {
            if uses_vector_tiles {
                self.pane_vtiles[idx].touch_visible(&visible_vector_tiles);
            }
            self.pane_vtiles[idx].take_evicted()
        };
        let upload_turn = !self.gesture_live || chrome::compact(ctx)
            || idx == self.frame_nr as usize % self.views.len();
        let new_vector_tiles = if !uses_vector_tiles {
            self.pane_vtiles[idx].discard_pending();
            Vec::new()
        } else if upload_turn {
            self.pane_vtiles[idx].drain_ready_for_view(&mut self.map_upload_budget, &visible_vector_tiles)
        } else { Vec::new() };
        if !new_tiles.is_empty() || !new_vector_tiles.is_empty() { ctx.request_repaint(); }

        // --- Radar (this pane's product, its own volume) ---
        let (radar_upload, mut draw_radar, comparison_time) = centered_radar
            .unwrap_or_else(|| self.pane_radar_with_comparison(idx, ctx));
        let native_srm = self.views[idx].fields_on.contains(&crate::render::FieldLayer::StormRelativeVelocity);
        // These comparisons have their own timestamped draws and do not mix in station echoes.
        if self.views[idx].timeline.forecast_hour().is_some() || self.comparing_forecast() {
            draw_radar = false;
        }
        if !draw_radar { self.views[idx].clear_presentation(); }
        let view = &self.views[idx];
        let visible_time = comparison_time.or_else(|| view.displayed_time());
        let radar_changing = radar_upload.is_some() && view.presented_time() != visible_time;
        if draw_radar && radar_upload.is_some() {
            // This upload and its warnings paint together. Hit tests still refer to the last
            // acknowledged sweep until the callback reports that the new sweep drew.
            if radar_changing { ctx.request_repaint(); }
            let upcoming = DisplayedOverlayFrame::warnings_for_upload(view, comparison_time);
            if upcoming != pane_overlay.key.frame {
                if let DisplayedOverlayFrame::Scan(scan) = upcoming {
                    self.cache_archive_warning_scan(scan);
                }
                pane_overlay = self.prepare_pane_overlay(idx, upcoming);
            }
        }

        // Field layers: upload freshly-fetched grids on the first pane; every pane draws the
        // currently-enabled layers.
        // Field textures are evicted the way tiles are: decided here, where the state that knows
        // whether a re-upload will follow lives, and handed to the renderer to free.
        let now = Instant::now();
        let mut drop_fields = Vec::new();
        if first {
            use crate::render::FieldLayer as FL;
            let mut wanted: std::collections::HashSet<_> = self.views.iter()
                .flat_map(|view| view.fields_on.iter().copied()).collect();
            if self.settings.precip_tint { wanted.insert(FL::PrecipType); }
            if wanted.contains(&FL::MrmsReflectivityTrail) { wanted.insert(FL::Mrms); }
            if self.forecast_open || self.show_sensors {
                wanted.extend([FL::RtmaTemp2m, FL::GlobalTemp2m]);
            }
            let mut requests = self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            for (layer, state) in &mut self.fields {
                let used = wanted.contains(layer);
                if !used {
                    requests.cancel(&RequestLane::Field(*layer));
                    requests.cancel(&RequestLane::MrmsMeasurement(*layer));
                }
                if state.evict_if_unused(used, now, ctx) {
                    drop_fields.push(*layer);
                } else if used {
                    if let Some(upload) = &mut state.reflectivity_upload {
                        let cutoff = match layer {
                            FL::Mrms | FL::MrmsLowLevel | FL::MrmsReflectivityTrail | FL::Hrrr =>
                                self.settings.gate_filter(true),
                            _ => None,
                        };
                        state.pending = upload.take_update(&self.palettes, cutoff);
                    }
                }
            }
            self.mrms_loops.retain(|replay| !drop_fields.contains(&replay.layer));
        }
        for ((pane, layer), state) in self.pane_fields.iter_mut().filter(|((pane, _), _)| *pane == idx) {
            let used = self.views[idx].fields_on.contains(layer);
            if !used {
                self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cancel(&RequestLane::PaneField(*pane, *layer));
            }
            if state.evict_if_unused(used, now, ctx) {
                drop_fields.push(*layer);
            }
        }
        let mut field_uploads: Vec<(crate::render::FieldLayer, crate::render::MrmsUpload)> = if first {
            self.fields
                .iter_mut()
                .filter_map(|(k, s)| s.pending.take().map(|u| (*k, u)))
                .collect()
        } else {
            Vec::new()
        };
        field_uploads.extend(self.pane_fields.iter_mut().filter_map(|((pane, layer), state)| {
            (*pane == idx).then(|| state.pending.take().map(|upload| (*layer, upload))).flatten()
        }));
        let mut field_draws: Vec<_> = self.views[idx].fields_on.iter().filter_map(|&layer| {
            self.enabled_field_opacity(idx, layer).map(|opacity| (layer, opacity))
        })
            .collect();
        self.prepare_comparison_fields(idx, first, &mut field_uploads, &mut field_draws, &mut drop_fields);
        if first { self.prepare_national_preview(&mut field_uploads, &mut field_draws); }
        self.prepare_layers_sat(idx, &mut field_uploads, &mut field_draws, &mut drop_fields);
        self.prepare_layers_model(idx, &mut field_uploads, &mut field_draws, &mut drop_fields);
        let radar_hidden = self.radar_hidden_by_layer(idx);
        if radar_hidden {
            use crate::render::FieldLayer as FL;
            field_draws.retain(|(layer, _)| {
                !layer.is_l3_grid()
                    && !matches!(layer, FL::CompareMrms | FL::Mosaic | FL::CompositeLocal | FL::StormRelativeVelocity)
                    && layer
                        .descriptor()
                        .is_none_or(|d| d.family != wxdata::field::FieldFamily::Mrms)
            });
        }
        if radar_only { field_draws.clear(); }
        if field_draws.len() > 1 {
            use crate::render::FieldLayer as F;
            // Resolve the order once for both render passes. Keep comparisons on top.
            field_draws = [F::SatelliteBlend, F::ModelForecast].into_iter()
                .chain(self.settings.ordered_fields())
                .chain([F::CompareHrrr, F::CompareMrms])
                .filter_map(|f| field_draws.iter().find(|(layer, _)| *layer == f).copied())
                .collect();
        }
        let field_paint = (idx == self.active && !draw_radar).then(|| {
            let layer = self.settings.ordered_fields().rev()
                .find(|field| self.views[idx].fields_on.contains(field))?;
            self.mrms_loops.iter().find(|state| state.layer == layer
                && state.paint_token != 0).map(|state| (state.layer, state.paint_token))
        }).flatten();
        let radar_preload = if draw_radar && radar_upload.is_none() && !self.gesture_live
            && ((self.views[idx].timeline.playing && self.views[idx].timeline.at_loop_end())
                || (idx != self.active && self.linked_wrap_preparing(ctx)))
        {
            self.views[idx].take_loop_preload().map(|(sweep, time)| {
                self.cache_archive_warning_scan(time.timestamp());
                let view = &self.views[idx];
                let moment = sweep.moment;
                let table = view.appearance.table(&self.palettes, moment, self.settings.theme);
                let precip = self.settings.precip_tint.then_some(self.precip_flag_grid.as_deref()).flatten();
                let mut upload = to_shared_upload(sweep, &table, view.active_threshold(), view.smooth,
                    (moment == Moment::Velocity).then(|| view.storm_motion_uv()).flatten(), precip, false);
                view.appearance.apply_upload(&mut upload, moment);
                if self.adaptive.reduced { upload.uniform[19] = 0.0; }
                upload
            })
        } else { None };

        let cam = self.views[idx].camera;
        let map_hover = response.hover_pos().filter(|_| !box_claimed && self.tool != MapTool::BoxZoom).filter(|pos| cam.pick_world((pos.x - prect.left(), pos.y - prect.top()), vp).is_some());
        let (center, scale) = cam.world_to_clip_uniform(vp);
        if pane_style == BasemapStyle::BlankWhite {
            ui.painter().rect_filled(prect, 0.0, egui::Color32::WHITE);
        }
        if cam.globe {
            let globe_color = if pane_style == BasemapStyle::BlankWhite {
                egui::Color32::from_rgb(247, 248, 249)
            } else {
                egui::Color32::from_rgb(20, 35, 48)
            };
            ui.painter().with_clip_rect(prect).circle_filled(prect.center(), cam.globe_radius() as f32, globe_color);
        }
        let (wind_upload, wind) = if radar_only { (None, None) } else { self.wind_gpu_frame(idx, &cam, vp) };
        if let Some(started) = trace_started.as_ref() {
            crate::map_trace::record(crate::map_trace::Frame {
                pane: idx, frame: self.frame_nr, camera: cam, viewport: vp,
                scroll: ctx.input(|i| i.smooth_scroll_delta.y),
                pinch: ctx.input(|i| i.zoom_delta()), moving: self.gesture_live,
                tile_zoom: visible_vector.first().map_or(0, |tile| tile.id.0),
                vector_uploads: new_vector_tiles.len(), raster_uploads: new_tiles.len(),
                labels: vlabels.as_ref().map_or(0, |labels| labels.len()), prepare_ms: started.elapsed().as_secs_f32() * 1000.0,
            });
        }
        let warning_overlay = self.pane_warning_mesh(idx, &pane_overlay, cam.zoom);
        let draw_station = draw_radar && !native_srm && !radar_hidden;
        let radar_relief = self.views[idx].appearance.radar_relief;
        // A raised echo is offset from its source on screen. Show the sweep on
        // the ground while sampling so the profile cursor points to that gate.
        let profiling = LIGHTWEIGHT_VIEWER && idx == self.active && lean_chrome::perspective::profile_visible(ctx);
        let cb = MapCallback {
            pane: idx as u32,
            retain_only_pane: self.uses_single_phone_pane(ctx).then_some(idx as u32),
            live_pane_count: Some(self.views.len() as u32),
            camera_center: center,
            camera_scale: scale,
            globe: cam.globe_uniform(vp),
            planar: cam.planar_uniform(vp),
            world_per_pixel: cam.world_per_pixel() as f32,
            new_tiles,
            visible,
            basemap_key: self.tiles.frame_key(pane_style),
            vector_over_raster: pane_style == BasemapStyle::HybridSatellite,
            radar_upload,
            radar_preload,
            draw_radar: draw_station,
            radar_relief,
            radar_surface: draw_station && !profiling && radar_relief > 0.0 && !cam.globe && cam.pitch_deg > 1.0
                && self.views[idx].custom_product.is_none()
                && crate::render::radar_surface_supported(self.views[idx].moment),
            overlay_upload: if first {
                self.pending_overlay.take()
            } else {
                None
            },
            draw_overlay: self.overlay_ready && !radar_only,
            warning_overlay,
            alert_opacity: crate::field_atlas::alert_fill_opacity(
                self.settings.alert_opacity_pct, cam.zoom, self.settings.alert_fade_zoom(),
            ),
            field_uploads,
            field_draws,
            field_paint,
            drop_fields,
            clear_tiles,
            drop_tiles,
            new_vector_tiles,
            visible_vector,
            clear_vector,
            drop_vector_tiles,
            wind_upload,
            wind,
        };
        let map_clip = cam.regional_bounds().filter(|_| cam.pitch_deg == 0.0 && cam.bearing_deg == 0.0)
            .map_or(prect, |(top_left, bottom_right)| {
                let (left, top) = cam.world_to_screen(top_left, vp);
                let (right, bottom) = cam.world_to_screen(bottom_right, vp);
                egui::Rect::from_min_max(prect.min + egui::vec2(left, top), prect.min + egui::vec2(right, bottom))
                    .intersect(prect)
            });
        // The edge tiles include neighboring land at coarse zoom. Keep their draw inside coverage.
        ui.painter().with_clip_rect(map_clip)
            .add(egui_wgpu::Callback::new_paint_callback(prect, cb));
        self.paint_product_lens(ui, idx, prect, cam);
        // Captions must follow the opaque GPU callback in paint order.
        if radar_only && idx == self.active {
            let painter = ui.painter().with_clip_rect(prect);
            let label = painter.layout_no_wrap("Radar only".into(), egui::FontId::proportional(12.0),
                egui::Color32::WHITE);
            let position = egui::pos2(prect.center().x - label.size().x / 2.0, prect.top() + 136.0);
            let rect = egui::Rect::from_min_size(position, label.size()).expand(4.0);
            painter.rect_filled(rect, 4.0, egui::Color32::from_black_alpha(221));
            painter.galley(position, label, egui::Color32::WHITE);
            crate::ui::a11y::record_target(&ui.interact(rect, egui::Id::new("radar_only_indicator"), egui::Sense::hover()), "Radar only active");
        }
        if self.radar_blink_ready(idx) {
            if let Some(at) = visible_time {
                let which = if comparison_time.is_some() { "B · Previous" } else { "A · Selected" };
                let caption = format!("{which} · {}", crate::timefmt::fmt_clock(at, self.active_tz(), true));
                let painter = ui.painter().with_clip_rect(prect);
                let font = egui::FontId::proportional(12.0);
                let text = painter.layout_no_wrap(caption, font, egui::Color32::WHITE);
                let pos = egui::pos2(prect.center().x - text.size().x / 2.0, prect.top() + 112.0);
                painter.rect_filled(egui::Rect::from_min_size(pos, text.size()).expand(5.0),
                    4.0, egui::Color32::from_black_alpha(221));
                painter.galley(pos, text, egui::Color32::WHITE);
            }
        }
        if let Some(previous) = self.views[idx].retained_station.as_deref().filter(|_| self.views[idx].show_radar) {
            let requested = self.views[idx].site.as_deref().unwrap_or("station");
            let time = self.views[idx].presented_time().map_or_else(|| "unknown time".into(), |time| time.format("%H:%M:%SZ").to_string());
            let state = if self.views[idx].error.is_some() { "Unavailable" } else { "Loading" };
            let painter = ui.painter().with_clip_rect(prect);
            let text = painter.layout(format!("{state} {requested} · last {previous} scan {time}"),
                egui::FontId::proportional(12.0), egui::Color32::from_rgb(255, 218, 140), (prect.width() - 64.0).max(100.0));
            let position = egui::pos2((prect.right() - 30.0 - text.size().x).max(prect.left() + 12.0), prect.top() + 68.0);
            painter.rect_filled(egui::Rect::from_min_size(position - egui::vec2(4.0, 3.0), text.size() + egui::vec2(8.0, 6.0)), 3.0, egui::Color32::from_black_alpha(210));
            painter.galley(position, text, egui::Color32::WHITE);
        }
        // The active workspace pane already exposes imagery time/loading state in its bar.
        // Inactive panes retain their own captions, as do mobile/ordinary/hidden-chrome views.
        let imagery_bar_visible = idx == self.active && ctx.data(|d| {
            d.get_temp::<usize>(egui::Id::new("workspace_imagery_timebar_pane")) == Some(idx)
        });
        if let Some(status) = satellite_status.filter(|_| !imagery_bar_visible) {
            let painter = ui.painter().with_clip_rect(prect);
            let text = painter.layout(status, egui::FontId::proportional(12.0), egui::Color32::WHITE, (prect.width() - 50.0).max(100.0));
            let position = egui::pos2((prect.right() - 30.0 - text.size().x).max(prect.left() + 10.0), prect.top() + 52.0);
            painter.rect_filled(egui::Rect::from_min_size(position - egui::vec2(3.0, 2.0), text.size() + egui::vec2(6.0, 4.0)), 2.0, egui::Color32::from_black_alpha(190));
            painter.galley(position, text, egui::Color32::WHITE);
        }
        // The local viewer puts this notice inside its scan card so it cannot end up
        // underneath the location button on narrow screens.
        if self.filters.show_alerts && (!LIGHTWEIGHT_VIEWER || self.analyst_open || self.lean_national_active()) {
            if let Some(notice) = self.archive_warning_notice(pane_overlay.key.frame) {
                let painter = ui.painter().with_clip_rect(prect);
                let text = painter.layout(notice.to_owned(), egui::FontId::proportional(12.0),
                    egui::Color32::WHITE, (prect.width() - 50.0).max(100.0));
                let position = egui::pos2((prect.right() - 30.0 - text.size().x).max(prect.left() + 10.0), prect.top() + 86.0);
                painter.rect_filled(egui::Rect::from_min_size(position, text.size()).expand(3.0),
                    2.0, egui::Color32::from_black_alpha(190));
                painter.galley(position, text, egui::Color32::WHITE);
            }
        }


        // Per-pane product picker (multi-pane only): set THIS pane's moment directly, without
        // clicking to activate it first. Single-pane keeps using the product pill.
        if self.views.len() > 1 && !self.obs_mode && !LIGHTWEIGHT_VIEWER && !chrome::compact(ctx) {
            let cur = self.views[idx].moment;
            // Same union as the sidebar uses, so this picker doesn't blink either.
            let have = self.views[idx].moments();
            egui::Area::new(egui::Id::new(("pane_product", idx)))
                .order(egui::Order::Middle)
                .fixed_pos(prect.left_top() + egui::vec2(6.0, 6.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::symmetric(4, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for m in Moment::ALL.into_iter().filter(|m| have[m.index()]) {
                                    if ui.selectable_label(m == cur, m.short_name()).clicked() {
                                        self.views[idx].moment = m;
                                        self.views[idx].custom_product = None;
                                        self.active = idx;
                                    }
                                }
                            });
                            let view = &self.views[idx];
                            if let Some(label) = view.velocity_processing_label(self.settings.dealias_velocity) {
                                ui.strong(label);
                            }
                            if let Some(time) = view.presented_time().filter(|_| view.show_radar) {
                                ui.horizontal(|ui| {
                                    let withheld = idx != self.active && self.link_times
                                        && !view.alignment_acceptable(self.settings.linked_time_limit_seconds);
                                    ui.weak(format!("{}{} UTC", if withheld { "Last scan " } else { "" }, time.format("%H:%M:%S")));
                                    let active_time = self.views[self.active].presented_time();
                                    if let Some(delta) = active_time.map(|active| (time - active).num_seconds())
                                        .filter(|delta| delta.abs() > 120) {
                                        ui.colored_label(egui::Color32::from_rgb(255, 186, 86),
                                            format!("Time offset {:+} min", delta / 60))
                                            .on_hover_text("This pane has a different observation time from the active pane.");
                                    }
                                });
                                if idx != self.active && self.link_times
                                    && !view.alignment_acceptable(self.settings.linked_time_limit_seconds) {
                                    ui.colored_label(egui::Color32::from_rgb(255, 186, 86),
                                        "Waiting for a scan within the linked time limit");
                                }
                            }
                        });
                });
        }

        if idx == self.active
            && self.show_radar_sites
            && !self.settings.radar_workspace
            && !self.obs_mode
            && !self.forecast_open
            && !self.cells_window.open
            && self.warning_popup.is_none()
            && prect.width() > 700.0
            && !chrome::compact(ctx)
        {
            let focused = map_hover.and_then(|pos| {
                sites_in_world().iter().filter_map(|(s, w)| {
                    if !self.settings.radar_site_marker_visible(wxdata::sites::network(s.id)) { return None; }
                    let (x, y) = cam.world_to_screen(*w, vp);
                    let d = pos.distance_sq(egui::pos2(prect.left() + x, prect.top() + y));
                    (d <= 16.0 * 16.0).then_some((s, d))
                }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| *s)
            }).or_else(|| sites_in_world().iter()
                .find(|(s, _)| self.views[idx].site.as_deref() == Some(s.id))
                .map(|(s, _)| *s));
            egui::Area::new(egui::Id::new("radar_lens"))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(prect.right() - 267.0, prect.top() + 76.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(egui::Color32::from_rgb(16, 41, 62))
                        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(101, 151, 189)))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("RADAR LENS").small().strong().color(egui::Color32::from_rgb(128, 200, 255)));
                            ui.label("Point to a pin to identify the site.");
                            if let Some(site) = focused {
                                ui.separator();
                                ui.label(egui::RichText::new(site.id).strong().size(17.0).color(egui::Color32::WHITE));
                                ui.label(format!("{}, {}", site.city, site.state));
                                let availability = self.radar_site_status.as_ref().map_or(
                                    wxdata::radar_status::Availability::Unknown,
                                    |report| report.availability(site.id, Utc::now()),
                                );
                                let status = match availability {
                                    wxdata::radar_status::Availability::Recent => "NOAA: recent Level II receipt".to_owned(),
                                    wxdata::radar_status::Availability::Delayed => "NOAA: Level II receipt delayed over 10 min".to_owned(),
                                    wxdata::radar_status::Availability::Stale => "NOAA: no Level II receipt for over 25 min".to_owned(),
                                    wxdata::radar_status::Availability::NotOperating => format!(
                                        "NOAA: RDA {}",
                                        self.radar_site_status.as_ref()
                                            .and_then(|report| report.stations.get(site.id))
                                            .and_then(|station| station.rda_state.as_deref())
                                            .unwrap_or("not operating"),
                                    ),
                                    wxdata::radar_status::Availability::Unknown => "NOAA status unavailable".to_owned(),
                                };
                                ui.label(egui::RichText::new(status).small());
                                ui.label(egui::RichText::new("Pin color reflects NOAA network status").small().color(egui::Color32::from_rgb(149, 188, 211)));
                                if self.views[idx].site.as_deref() == Some(site.id) {
                                    let displayed = self.views[idx].presented_time().map_or_else(
                                        || "Displayed scan: not loaded".to_owned(),
                                        |time| {
                                            let age = Utc::now().signed_duration_since(time).num_minutes().max(0);
                                            format!("Displayed scan: {age} min old")
                                        },
                                    );
                                    ui.label(egui::RichText::new(displayed).small());
                                }
                                ui.label(egui::RichText::new("Visual range guide").small().color(egui::Color32::from_rgb(149, 188, 211)));
                            }
                    });
                });
        }

        // Optical-flow nowcast points (needs &mut self to bin the sweep; done before the &view borrow).
        let nowcast_pts = if self.filters.show_nowcast && idx == self.active && !radar_only {
            self.compute_nowcast(idx)
        } else {
            Vec::new()
        };
        // A rule that watches a signature has to drive its detector even with the layer off —
        // otherwise arming "hail spike near home" and then hiding the layer silently disarms it.
        // The hits are computed here either way; only the drawing below checks the layer flag.
        let armed = |t: &crate::settings::RuleTrigger| {
            self.settings
                .alert_rules
                .iter()
                .any(|r| r.enabled && &r.trigger == t)
        };
        let want_tds = self.filters.show_tds || armed(&crate::settings::RuleTrigger::Tds);
        let want_tbss = self.filters.show_tbss || armed(&crate::settings::RuleTrigger::Tbss);
        let want_zdr =
            self.filters.show_zdr_columns || armed(&crate::settings::RuleTrigger::ZdrColumn);
        let want_couplets =
            self.filters.show_couplets || armed(&crate::settings::RuleTrigger::Rotation);
        let tds_hits = if want_tds && idx == self.active {
            self.compute_tds(idx, true)
        } else {
            Vec::new()
        };
        let tbss_hits = if want_tbss && idx == self.active {
            self.compute_tbss(idx)
        } else {
            Vec::new()
        };
        let zdr_hits = if want_zdr && idx == self.active {
            self.compute_zdr_columns(idx, ctx)
        } else {
            Vec::new()
        };
        let couplets = if want_couplets && idx == self.active {
            self.compute_couplets(idx)
        } else {
            Vec::new()
        };
        let local_tracks = if self.show_local_tracks && idx == self.active && !radar_only {
            self.compute_local_tracks()
        } else {
            Vec::new()
        };
        if idx == self.active {
            if want_tds || want_tbss || want_zdr || want_couplets {
                self.record_detector_history(idx, &tds_hits, &tbss_hits, &zdr_hits, &couplets);
            }
            self.check_rain_arrival();
            self.evaluate_scan_rules(idx, &tds_hits, &tbss_hits, &zdr_hits, &couplets);
        }
        // Hidden layers computed only for a rule must not also be drawn.
        let tds_hits = if self.filters.show_tds && !radar_only {
            tds_hits
        } else {
            Vec::new()
        };
        let tbss_hits = if self.filters.show_tbss && !radar_only {
            tbss_hits
        } else {
            Vec::new()
        };
        let zdr_hits = if self.filters.show_zdr_columns && !radar_only {
            zdr_hits
        } else {
            Vec::new()
        };
        let couplets = if self.filters.show_couplets && !radar_only {
            couplets
        } else {
            Vec::new()
        };
        let show_probe_tooltip = !radar_only
            && (!analysis || (map_input && ctx.input(|i| i.modifiers.alt)))
            && ViewMode::for_layout(self.analyst_open, self.views.len()) == ViewMode::Analyst;
        let radar_probe = map_hover.filter(|_| show_probe_tooltip).and_then(|pos| {
            let w = cam.pick_world((pos.x - prect.left(), pos.y - prect.top()), vp)?;
            let (lon, lat) = crate::render::mercator::world_to_lonlat(w.0, w.1);
            self.field_probe_at(idx, lon, lat)
                .or_else(|| self.radar_probe_at(idx, lon, lat))
        });
        let linked_probe_value = self
            .linked_probe
            .filter(|_| self.views.len() > 1 && !radar_only && !analysis)
            .and_then(|ll| {
                self.field_probe_at(idx, ll[0], ll[1])
                    .or_else(|| self.radar_probe_at(idx, ll[0], ll[1]))
            })
            .map(|probe| probe.lines().take(2).collect::<Vec<_>>().join("\n"));

        // --- Painter overlays (clipped to this pane) ---
        let painter = ui.painter_at(prect);
        if !radar_only { self.paint_forecast_comparison(idx, prect, &painter); }
        self.paint_warning_changes(idx, &painter, &cam, prect);
        self.paint_warning_facility(idx, &painter, &cam, prect);
        let view = &self.views[idx];
        let basemap = pane_style;

        // Storm-cell ids reserve their space first — they are the top tier, and the cell markers
        // themselves are drawn much further down with the rest of the cell layer. Reserving here
        // and drawing there is the whole reason the placer separates the two: a warning label
        // must not lose its slot to a town name that merely happened to be painted earlier.
        let cell_labels_shown: std::collections::HashMap<String, (String, Option<f32>, Option<f32>)> = if self.filters.show_cells && !radar_only
            && self.cells_site.as_deref() == view.site.as_deref()
            && self.archive_bucket().is_none()
        {
            let selected = self.cell_popup.as_ref().map(|c| c.id.as_str());
            type CellLabelCandidate = (String, String, Option<f32>, Option<f32>, egui::Pos2, bool, bool, i32);
            let mut ids: Vec<CellLabelCandidate> = self
                .storm_cells
                .iter()
                .enumerate()
                .filter(|(_, c)| ui::priority::cell_marker_visible(c) && c.kind == CellKind::Storm && !c.id.is_empty())
                .filter_map(|(cell_index, c)| {
                    let w = crate::render::mercator::lonlat_to_world(c.lon, c.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    let position = egui::pos2(prect.left() + sx, prect.top() + sy);
                    if !prect.contains(position) {
                        return None;
                    }
                    let warned = self.cell_warnings.is_warned(
                        self.overlay_gen, &self.alert_features, cell_index, c.lon, c.lat,
                    );
                    Some((c.id.clone(), cell_glance_label(c), cell_label_dbz(c), c.hail_in.filter(|v| *v > 0.0),
                        position, selected == Some(c.id.as_str()), warned, cell_strength(c)))
                })
                .collect();
            ids.sort_by_key(|(_, _, _, _, _, selected, warned, strength)| {
                (!*selected, !*warned, std::cmp::Reverse(*strength))
            });
            ids.into_iter()
                .filter(|(id, label, dbz, hail, p, _, _, _)| {
                    let anchor = *p + egui::vec2(8.0, -8.0);
                    let size = if dbz.is_some() {
                        cell_strength_label_size(*hail)
                    } else {
                        egui::vec2(label.len() as f32 * 6.5, 13.0)
                    };
                    let rect =
                        egui::Rect::from_min_size(egui::pos2(anchor.x, anchor.y - size.y), size)
                            .expand(2.0);
                    self.labels.place(
                        crate::labelplace::key(id),
                        rect,
                        crate::labelplace::Priority::Warning,
                    )
                })
                .map(|(id, label, dbz, hail, _, _, _, _)| (id, (label, dbz, hail)))
                .collect()
        } else {
            std::collections::HashMap::new()
        };
        let focused = vlabels.as_ref().and_then(|labels| self.focused_basemap_labels(idx, &pane_overlay, labels));
        let view = &self.views[idx];
        let show_scale = view.volume.is_some() && view.show_radar && view.show_legend
            && !native_srm && !radar_hidden && !self.floating_legend()
            && !(phone && !analysis && !self.lean_national_active());
        let bottom_scale = (phone_compare && show_scale).then(|| {
            prect.with_min_y(prect.bottom() - ui::legend::HORIZONTAL_HEIGHT - 2.)
        });
        let credit_bottom = bottom_scale.map_or(prect.bottom(), |r| r.top());

        // Site badges paint after the alerts. Reserve the selected marker and ID
        // together so route numbers and warning titles stay readable.
        let site_bounds = view.site.as_deref()
            .filter(|id| self.show_radar_sites && self.settings.radar_site_marker_visible(wxdata::sites::network(id)))
            .and_then(wxdata::sites::site_by_id)
            .and_then(|site| {
                let world = crate::render::mercator::lonlat_to_world(site.longitude as f64, site.latitude as f64);
                let (x, y) = cam.world_to_screen(world, vp);
                let pos = prect.min + egui::vec2(x, y);
                if !prect.contains(pos) { return None; }
                let badge = if LIGHTWEIGHT_VIEWER { ivory_site_badge(pos, prect) } else { radar_site_pill(pos, prect, true) };
                Some(badge.union(egui::Rect::from_center_size(pos, egui::vec2(36.0, 36.0))))
            });

        // Winds sit beneath surface symbols. Only the small speed tags compete for label space.
        let jet = idx == self.active && self.national_jet_visible()
            && self.jet_stream.as_ref().is_some_and(|j| j.current());
        if let Some(j) = self.jet_stream.as_mut().filter(|_| jet) {
            let animate = !self.settings.reduce_motion && !ui::motion::reduced()
                && !self.gesture_live && !self.adaptive.reduced;
            j.draw(&painter, cam, prect, animate);
        }
        // Place cities, shields and site dots around pressure and wind readings. Paint fronts
        // beneath the text so the lines don't cross through a place name.
        let mut weather_bounds = self.fronts.as_ref().filter(|_| self.national_fronts_visible())
            .map(|analysis| crate::fronts_draw::draw(&painter, analysis, prect, |lon, lat| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            })).unwrap_or_default();
        if let Some(j) = self.jet_stream.as_ref().filter(|_| jet) {
            let tags = j.speed_labels(&painter, prect, &weather_bounds, &self.mobile_occlusion);
            weather_bounds.extend(tags);
        }
        if idx == self.active && !radar_only && self.layer_obs_on() {
            let plots = self.monitor.is_none() && self.layer_prefs().plots;
            // Playback may have advanced after the network sync earlier this frame.
            if let Some(at) = self.weather_reference_time() {
                weather_bounds.extend(site_bounds);
                self.reserve_storm_labels(&cam, prect, &mut weather_bounds);
                self.weather_layers.obs.match_frame(at.timestamp());
                self.weather_layers.obs.paint(idx, &painter, cam, prect, plots,
                    self.settings.temp_unit, &mut weather_bounds, &self.mobile_occlusion);
            }
        }
        self.labels.reserve_symbols(&weather_bounds);

        // City/town labels, overlaid on every basemap. On raster (satellite) the baked-in labels
        // are faint over imagery + echoes, so we draw crisp white text with a solid black halo;
        // vector basemaps use their palette's label colors.
        if let Some(vlabels) = vlabels.filter(|labels| labels.len() > 0) {
            use crate::vector_tiles::RoadShield;
            let (text_col, halo_col, big) = if is_vector {
                let st = crate::basemap_style::style(basemap.vector_palette().unwrap_or_default());
                (
                    egui::Color32::from_rgb(st.label[0], st.label[1], st.label[2]),
                    egui::Color32::from_rgb(st.label_halo[0], st.label_halo[1], st.label_halo[2]),
                    if vp.0 < 600.0 { 14.5 } else { 13.0 },
                )
            } else {
                (
                    egui::Color32::WHITE,
                    egui::Color32::from_black_alpha(235),
                    if vp.0 < 600.0 { 16.0 } else { 14.5 },
                )
            };
            let z = cam.zoom;
            let highway_spine = basemap == BasemapStyle::HighwaySpine;
            let radar_roads = palette.radar_roads();
            let obsidian = basemap == BasemapStyle::Obsidian;
            let regional_shields = if obsidian {
                ((vp.0 * vp.1 / 46_000.0) as usize).clamp(7, 34)
            } else if vp.0 < 600.0 { 5 } else { 8 };
            // At regional zoom many through routes pass directly under a radar
            // mast. Try another anchor before spending a text layout on a shield.
            let mut mast_positions = Vec::new();
            if obsidian && self.show_radar_sites && z >= 6.0 {
                for (site, world) in sites_in_world() {
                    if !self.settings.radar_site_marker_visible(wxdata::sites::network(site.id)) { continue; }
                    let (x, y) = cam.world_to_screen(*world, vp);
                    let pos = prect.min + egui::vec2(x, y);
                    if map_clip.contains(pos) { mast_positions.push(pos); }
                }
            }
            let mut marker_bounds = Vec::new();
            let mut place_rings = Vec::new();
            if obsidian && !self.settings.markers.is_empty() {
                let project = place_style::place_projection(&cam, prect);
                for m in &self.settings.markers {
                    let p = project(m.lon, m.lat);
                    if !map_clip.contains(p) { continue; }
                    // Allow for the place icon and its caption below the anchor.
                    marker_bounds.push(egui::Rect::from_center_size(
                        self.settings.place_style.center(p) + egui::vec2(0., 10.), egui::vec2(86., 54.),
                    ).expand(16.));
                    // In plan view, reserve just the ring edge. The interior can still show routes.
                    if let Some(km) = place_style::watch_radius_km(m).filter(|_| cam.pitch_deg == 0. && !cam.globe) {
                        let [lon, lat] = crate::geo::destination_point([m.lon, m.lat], 90., km);
                        place_rings.push((p, p.distance(project(lon, lat))));
                    }
                }
            }
            let towns = basemap == BasemapStyle::Nocturne;
            let quiet = matches!(basemap, BasemapStyle::Obsidian | BasemapStyle::Tidal | BasemapStyle::Nocturne);
            let blue_regional = basemap.vector_palette() == Some(crate::basemap_style::Palette::Blue)
                && z < 9.0;
            let moving_auto = self.gesture_live && self.settings.map_quality == crate::settings::MapQuality::Auto;
            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            // Four diagonal passes make a solid outline with half the painter work of the old
            // eight-way halo.
            const HALO: [egui::Vec2; 4] = [
                egui::vec2(1.0, 1.0),
                egui::vec2(1.0, -1.0),
                egui::vec2(-1.0, 1.0),
                egui::vec2(-1.0, -1.0),
            ];
            // Only Obsidian enforces spacing between different route names.
            // Other palettes can skip every unrelated road when trying another anchor.
            type Shield<'a> = (&'a str, RoadShield, egui::Pos2);
            let mut all_shields: Vec<Shield<'_>> = Vec::new();
            let mut route_shields = std::collections::HashMap::<&str, Vec<Shield<'_>>, lru::DefaultHasher>::default();
            let mut shield_count = 0;
            let priority = focused.as_ref().into_iter().flat_map(|labels| labels.draw_order())
                .map(|item| (item, true));
            let normal = vlabels.draw_order()
                .filter(|(key, _, _)| focused.as_ref().is_none_or(|labels| !labels.contains(*key)))
                .map(|item| (item, false));
            for ((key, l, returning), is_focus) in priority.chain(normal) {
                if place_label_budget.exhausted() { break; }
                let is_shield = l.shield != RoadShield::None;
                let major_route = matches!(l.shield, RoadShield::Interstate | RoadShield::Us);
                let obsidian_route = obsidian && z >= 6.0 && major_route;
                // Reject ineligible anchors before parsing route numbers, looking up
                // previous-frame visibility or projecting them through the camera.
                if !is_focus && ((quiet && !l.city && !obsidian_route && z < if towns { 11.5 } else { 10.5 })
                    || (blue_regional && is_shield)
                    || (moving_auto && !returning && !l.city && l.priority() > 1)
                    || (vp.0 < 600.0 && !obsidian_route && l.priority() > 2 && z < 12.0))
                {
                    continue;
                }
                if is_shield && radar_roads && z < 10.0
                    && (shield_count >= regional_shields || z < 9.0 && !major_route)
                {
                    continue;
                }
                let visible = if obsidian_route && l.min_zoom == 6.0 && z < 7.0 {
                    // The first interstate shields appear with the road network at z6.
                    l.visible_at(z)
                } else {
                    l.visible_stable(if is_focus && z >= 6.0 { z + 1.0 } else { z }, returning)
                };
                if !visible || self.labels.was_shown(key) != returning {
                    continue;
                }
                let (sx, sy) = cam.world_to_screen((l.world[0], l.world[1]), vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !map_clip.contains(p) || (!is_shield && !seen.insert(l.name.as_str())) {
                    continue;
                }
                if is_shield {
                    let nearby = if obsidian {
                        all_shields.as_slice()
                    } else {
                        route_shields.get(l.name.as_str()).map_or(&[][..], Vec::as_slice)
                    };
                    if nearby.iter().any(|&(name, shield, position)| {
                        let gap = crate::labelplace::shield_spacing(palette, z, (name, shield), (&l.name, l.shield));
                        position.distance_sq(p) < gap * gap
                    }) { continue; }
                    if obsidian && (!map_clip.shrink(18.0).contains(p)
                        || mast_positions.iter().any(|m| m.distance_sq(p) < 26.0 * 26.0)
                        || place_rings.iter().any(|&(center, radius)| (center.distance(p) - radius).abs() < 22.)
                        || marker_bounds.iter().any(|bounds| bounds.contains(p)))
                    {
                        continue;
                    }
                }
                if !place_label_budget.take(is_shield) { continue; }
                place_label_work += 1;
                if is_shield {
                    let (height, pad, text_color) = match l.shield {
                        RoadShield::Interstate if obsidian => (25.0, 11.0, egui::Color32::WHITE),
                        RoadShield::Interstate => (21.0, 8.0, egui::Color32::WHITE),
                        RoadShield::Us => (19.0, 9.0, egui::Color32::BLACK),
                        RoadShield::State => (17.0, 7.0, egui::Color32::BLACK),
                        RoadShield::Other => (16.0, 6.0, egui::Color32::BLACK),
                        RoadShield::None => unreachable!(),
                    };
                    let font_size = if obsidian && l.shield == RoadShield::Interstate { 13.0 } else { big - 2.5 };
                    let galley = painter.layout_no_wrap(
                        l.name.clone(),
                        egui::FontId::proportional(font_size),
                        text_color,
                    );
                    let r = egui::Rect::from_center_size(
                        p,
                        egui::vec2((galley.size().x + pad).max(height), height),
                    );
                    if site_bounds.is_some_and(|bounds| bounds.intersects(r)) || !self.labels.place(
                        key,
                        r.expand(3.0),
                        crate::labelplace::Priority::Place,
                    ) {
                        continue;
                    }
                    shield_count += 1;
                    let group = if obsidian {
                        &mut all_shields
                    } else {
                        route_shields.entry(l.name.as_str()).or_default()
                    };
                    group.push((&l.name, l.shield, p));
                    match l.shield {
                        RoadShield::Interstate => {
                            let (red, blue) = if obsidian {
                                (egui::Color32::from_rgb(190, 51, 69), egui::Color32::from_rgb(29, 77, 145))
                            } else if highway_spine {
                                (egui::Color32::from_rgb(183, 48, 67), egui::Color32::from_rgb(26, 90, 152))
                            } else {
                                (egui::Color32::from_rgb(126, 66, 72), egui::Color32::from_rgb(55, 73, 105))
                            };
                            let shield = |rect: egui::Rect| {
                                vec![
                                    egui::pos2(rect.left() + 3.0, rect.top() + 2.0),
                                    egui::pos2(rect.center().x, rect.top()),
                                    egui::pos2(rect.right() - 3.0, rect.top() + 2.0),
                                    egui::pos2(rect.right(), rect.top() + 7.0),
                                    egui::pos2(rect.right() - 1.0, rect.bottom() - 7.0),
                                    egui::pos2(rect.right() - 4.0, rect.bottom() - 3.0),
                                    egui::pos2(rect.center().x, rect.bottom()),
                                    egui::pos2(rect.left() + 4.0, rect.bottom() - 3.0),
                                    egui::pos2(rect.left() + 1.0, rect.bottom() - 7.0),
                                    egui::pos2(rect.left(), rect.top() + 7.0),
                                ]
                            };
                            if obsidian {
                                painter.add(egui::Shape::convex_polygon(
                                    shield(r.expand(1.5)),
                                    egui::Color32::from_black_alpha(220),
                                    egui::Stroke::NONE,
                                ));
                            }
                            painter.add(egui::Shape::convex_polygon(
                                shield(r),
                                egui::Color32::WHITE,
                                egui::Stroke::NONE,
                            ));
                            let inner = r.shrink(1.2);
                            painter.add(egui::Shape::convex_polygon(
                                shield(inner),
                                blue,
                                egui::Stroke::NONE,
                            ));
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    egui::pos2(inner.left() + 1.0, inner.top() + 6.5),
                                    egui::pos2(inner.left() + 3.0, inner.top() + 2.0),
                                    egui::pos2(inner.center().x, inner.top()),
                                    egui::pos2(inner.right() - 3.0, inner.top() + 2.0),
                                    egui::pos2(inner.right() - 1.0, inner.top() + 6.5),
                                ],
                                red,
                                egui::Stroke::NONE,
                            ));
                            painter.line_segment(
                                [
                                    egui::pos2(inner.left() + 1.0, inner.top() + 7.0),
                                    egui::pos2(inner.right() - 1.0, inner.top() + 7.0),
                                ],
                                egui::Stroke::new(1.2, egui::Color32::WHITE),
                            );
                        }
                        RoadShield::Us => {
                            let badge = |rect: egui::Rect| {
                                vec![
                                    egui::pos2(rect.left() + 4.0, rect.top()),
                                    egui::pos2(rect.right() - 4.0, rect.top()),
                                    egui::pos2(rect.right(), rect.top() + 5.0),
                                    egui::pos2(rect.right() - 2.0, rect.bottom() - 4.0),
                                    egui::pos2(rect.center().x, rect.bottom()),
                                    egui::pos2(rect.left() + 2.0, rect.bottom() - 4.0),
                                    egui::pos2(rect.left(), rect.top() + 5.0),
                                ]
                            };
                            painter.add(egui::Shape::convex_polygon(
                                badge(r),
                                egui::Color32::BLACK,
                                egui::Stroke::NONE,
                            ));
                            painter.add(egui::Shape::convex_polygon(
                                badge(r.shrink(1.3)),
                                egui::Color32::WHITE,
                                egui::Stroke::NONE,
                            ));
                        }
                        RoadShield::State => {
                            painter.rect_filled(r, height * 0.5, egui::Color32::BLACK);
                            painter.rect_filled(
                                r.shrink(1.2),
                                height * 0.5,
                                egui::Color32::WHITE,
                            );
                        }
                        RoadShield::Other => {
                            painter.rect_filled(r, 2.0, egui::Color32::BLACK);
                            painter.rect_filled(r.shrink(1.0), 1.5, egui::Color32::WHITE);
                        }
                        RoadShield::None => unreachable!(),
                    }
                    painter.galley_with_override_text_color(
                        egui::pos2(
                            r.center().x - galley.size().x * 0.5,
                            r.center().y - galley.size().y * 0.5
                                + if l.shield == RoadShield::Interstate {
                                    2.8
                                } else {
                                    0.0
                                },
                        ),
                        galley,
                        text_color,
                    );
                    continue;
                }
                let town_marker = towns && l.city && z < 12.0;
                let font = egui::FontId::proportional(if town_marker {
                    big + if l.priority() == 0 { 3.0 } else { 1.0 }
                } else if l.city { big } else { big - 2.5 });
                let galley = painter.layout_no_wrap(l.name.clone(), font, text_col);
                let anchor = p;
                let p = if town_marker { p + egui::vec2(7.0, -galley.size().y * 0.5) } else { p };
                let r = egui::Rect::from_min_size(p, galley.size())
                    .expand(if town_marker { 15.0 } else if radar_roads && z < 10.0 { 12.0 } else { 4.0 });
                if !self.labels.place(
                    key,
                    r,
                    crate::labelplace::Priority::Place,
                ) {
                    continue;
                }
                if town_marker {
                    painter.circle_filled(anchor, 4.0, halo_col);
                    painter.circle_filled(anchor, 2.5, egui::Color32::from_rgb(173, 198, 255));
                }
                // One layout per label, reused for all nine draws. `painter.text` would lay the
                // string out again every time, which at eight halo offsets meant ten text
                // layouts per visible place name, every frame.
                let halo = if self.gesture_live { &HALO[..2] } else { &HALO[..] };
                for off in halo {
                    painter.galley_with_override_text_color(p + *off, galley.clone(), halo_col);
                }
                painter.galley_with_override_text_color(p, galley, text_col);
            }
            // OpenMapTiles/OpenStreetMap credit for the label data (raster imagery is credited below).
            painter.text(
                egui::pos2(prect.left() + 6.0, credit_bottom - 18.0),
                egui::Align2::LEFT_BOTTOM,
                "© OpenMapTiles © OpenStreetMap",
                egui::FontId::proportional(10.0),
                egui::Color32::from_gray(200).gamma_multiply(0.55),
            );
        }

        // Raster basemap attribution (provider styles + USGS satellite).
        if pane_style.is_raster() {
            let col = egui::Color32::from_gray(200).gamma_multiply(0.6);
            if pane_style == BasemapStyle::RainViewerGlobal {
                let credit = ui.put(
                    egui::Rect::from_min_size(
                        egui::pos2(prect.left() + 6.0, credit_bottom - 18.0),
                        egui::vec2(185.0, 14.0),
                    ),
                    egui::Label::new(egui::RichText::new(pane_style.attribution()).size(10.0).color(col))
                        .sense(egui::Sense::click()),
                ).on_hover_text("Open RainViewer source attribution");
                if credit.clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab("https://www.rainviewer.com/"));
                }
            } else {
                painter.text(
                    egui::pos2(prect.left() + 6.0, credit_bottom - 4.0),
                    egui::Align2::LEFT_BOTTOM,
                    if pane_style == BasemapStyle::CustomXyz
                        && !self.settings.custom_tile_attribution.is_empty()
                    {
                        self.settings.custom_tile_attribution.as_str()
                    } else {
                        pane_style.attribution()
                    },
                    egui::FontId::proportional(10.0),
                    col,
                );
            }
        }

        // Radar-data attribution, opposite the basemap credit so neither has to know the other's
        // width. Only sources whose licence asks for a credit line get an arm.
        if let Some(credit) = view.site.as_deref().and_then(data_attribution) {
            painter.text(
                egui::pos2(prect.right() - 6.0, credit_bottom - 4.0),
                egui::Align2::RIGHT_BOTTOM,
                credit,
                egui::FontId::proportional(10.0),
                egui::Color32::from_gray(200).gamma_multiply(0.6),
            );
        }

        // GOES lightning: one dot per flash, fading as it ages.
        if self.show_glm && !radar_only {
            if let Ok(feed) = self.glm.lock() {
                let now = chrono::Utc::now();
                // Reject off-screen flashes in lon/lat before projecting each one: a GLM feed can
                // carry tens of thousands of flashes while the pane shows a corner of one state.
                let (w0, w1) = cam.visible_bounds(vp);
                let (c0, c1) = (crate::render::mercator::world_to_lonlat(w0.0, w0.1), crate::render::mercator::world_to_lonlat(w1.0, w1.1));
                let (lon_lo, lon_hi) = (c0.0.min(c1.0), c0.0.max(c1.0));
                let (lat_lo, lat_hi) = (c0.1.min(c1.1), c0.1.max(c1.1));
                for f in feed.flashes() {
                    if f.lon < lon_lo || f.lon > lon_hi || f.lat < lat_lo || f.lat > lat_hi {
                        continue;
                    }
                    let w = crate::render::mercator::lonlat_to_world(f.lon, f.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                    if !prect.contains(p) {
                        continue;
                    }
                    let age = (now - f.time).num_seconds().max(0) as f32;
                    let (col, r) = glm_style(age);
                    painter.circle_filled(p, r, col);
                }
            }
        }

        // Ground strikes off the broker. Same shape as the GLM block above, including the
        // lon/lat prefilter, because the deque is just as long and the pane just as small.
        if self.show_strikes && !radar_only && !self.strikes.is_empty() {
            let now = chrono::Utc::now();
            let (w0, w1) = cam.visible_bounds(vp);
            let (c0, c1) = (crate::render::mercator::world_to_lonlat(w0.0, w0.1), crate::render::mercator::world_to_lonlat(w1.0, w1.1));
            let (lon_lo, lon_hi) = (c0.0.min(c1.0), c0.0.max(c1.0));
            let (lat_lo, lat_hi) = (c0.1.min(c1.1), c0.1.max(c1.1));
            for &(lon, lat, time) in &self.strikes {
                if lon < lon_lo || lon > lon_hi || lat < lat_lo || lat > lat_hi {
                    continue;
                }
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let age = (now - time).num_seconds().max(0) as f32;
                let (col, r) = strike_style(age);
                painter.circle_filled(p, r, col);
            }
        }

        // Animated wind particles, when they are being drawn on the CPU. The GPU path draws
        // inside the map callback instead (see `wind_gpu_frame`), which is also what puts it
        // under the warning polygons rather than over them.
        if self.show_wind && !radar_only && !self.wind_on_gpu {
            let alpha = self.wind_alpha(idx, cam.zoom);
            // Split borrow: the grids and the per-pane particle sets are disjoint fields, and the
            // advection needs both at once.
            let Self {
                wind,
                wind_particles,
                wind_dt,
                ..
            } = self;
            if let (Some(field), true) = (wind.as_ref(), alpha > 0.01) {
                let ps = wind_particles.entry(idx).or_default();
                ps.update(field, &cam, vp, *wind_dt);
                let mesh = ps.build_mesh(&cam, vp, prect.left_top(), alpha);
                if !mesh.is_empty() {
                    painter.add(egui::Shape::mesh(mesh));
                }
            }
        }

        // HRRR model contours (MSLP / 2 m temp / dewpoint / CAPE / SRH): labeled isolines + banner.
        if self.contour_kind != ContourKind::Off && !self.contours.is_empty() {
            let to_screen = |lon: f64, lat: f64| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            let col = self.contour_kind.color();
            // This pane's lon/lat bounds, for culling lines by their precomputed bbox BEFORE
            // projecting any points — CAPE/SRH carry thousands of small rings.
            let (vmin_lon, vmin_lat, vmax_lon, vmax_lat) = {
                use crate::render::mercator::world_to_lonlat;
                let ((wx0, wy0), (wx1, wy1)) = cam.visible_bounds(vp);
                let (lon0, lat0) = world_to_lonlat(wx0, wy0);
                let (lon1, lat1) = world_to_lonlat(wx1, wy1);
                (
                    lon0.min(lon1),
                    lat0.min(lat1),
                    lon0.max(lon1),
                    lat0.max(lat1),
                )
            };
            for line in &self.contours {
                let (bx0, by0, bx1, by1) = line.bbox;
                if bx1 < vmin_lon || bx0 > vmax_lon || by1 < vmin_lat || by0 > vmax_lat {
                    continue; // fully off-view
                }
                let pts: Vec<egui::Pos2> = line
                    .pts
                    .iter()
                    .map(|&(lon, lat)| to_screen(lon, lat))
                    .collect();
                // Label the longest segment's midpoint when the line spans enough pixels.
                let seg = longest_segment(&pts);
                painter.add(egui::Shape::line(pts, egui::Stroke::new(1.2, col)));
                if let Some((a, b)) = seg {
                    if a.distance(b) > 60.0 {
                        let mid = a + (b - a) * 0.5;
                        let txt = match self.contour_kind.unit(self.settings.temp_unit) {
                            Some(unit) => format!("{:.0}{unit}", line.level),
                            None => format!("{:.0}", line.level),
                        };
                        let font = egui::FontId::proportional(11.0);
                        for dx in [-1.0, 1.0] {
                            for dy in [-1.0, 1.0] {
                                painter.text(
                                    mid + egui::vec2(dx, dy),
                                    egui::Align2::CENTER_CENTER,
                                    &txt,
                                    font.clone(),
                                    egui::Color32::from_black_alpha(200),
                                );
                            }
                        }
                        painter.text(mid, egui::Align2::CENTER_CENTER, &txt, font, col);
                    }
                }
            }
            if idx == self.active {
                let vt = self
                    .contour_valid
                    .map(|t| crate::timefmt::fmt_clock(t, self.active_tz(), false))
                    .unwrap_or_default();
                let text = format!(
                    "{} {} contours — valid {vt}",
                    if self.contour_kind.is_analysis() {
                        match self.analysis_source { wxdata::rtma::Source::Rtma => "RTMA", wxdata::rtma::Source::Urma => "URMA" }
                    } else { self.env_model.label() },
                    self.contour_kind.display_label(self.settings.temp_unit)
                );
                let font = egui::FontId::proportional(12.0);
                let anchor = egui::pos2(prect.left() + 8.0, prect.top() + 40.0);
                let galley =
                    painter.layout_no_wrap(text.clone(), font.clone(), egui::Color32::WHITE);
                let bg = egui::Rect::from_min_size(anchor, galley.size() + egui::vec2(10.0, 4.0));
                painter.rect_filled(
                    bg,
                    3.0,
                    egui::Color32::from_rgba_unmultiplied(60, 90, 60, 200),
                );
                painter.text(
                    anchor + egui::vec2(5.0, 2.0),
                    egui::Align2::LEFT_TOP,
                    &text,
                    font,
                    egui::Color32::WHITE,
                );
            }
        }

        let (before, after) = self.overlays.split_at(self.alert_overlay_index);
        let features = crate::field_atlas::Features([before, &pane_overlay.alerts, after]);
        let now = Instant::now();
        let utc = Utc::now();
        let pulse = &self.warning_pulse;
        let animating = pane_overlay.key.frame == DisplayedOverlayFrame::Live
            && self.filters.show_alerts && !self.settings.reduce_motion && !ui::motion::reduced()
            && pulse.animating(now);
        if animating {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        let selected_warning = match self.warning_popup.as_ref().filter(|_| idx == self.active && !radar_only) {
            Some(ui::warning_window::AlertMargin::Bulletin(popup)) if !popup.ended => popup.selected
                .and_then(|i| popup.cards.get(i)).filter(|card| !card.archive_ended())
                .map(|card| (card.info.id.as_str(), card.info.sent_at)),
            _ => None,
        };
        if LIGHTWEIGHT_VIEWER && !radar_only {
            self.paint_storm_layer(&painter, idx, prect, &cam);
        }
        // The warning boundary and its title take precedence over projected motion.
        let tracks = if LIGHTWEIGHT_VIEWER && !radar_only && self.filters.show_alerts && !pane_overlay.track_indices.is_empty() {
            storm_inspector::time_marks::paint(&painter, prect, &cam, &pane_overlay, &self.settings, utc)
        } else { Default::default() };
        // Keep alert nameplates clear of the active site, weather keys and controls.
        weather_bounds.extend(site_bounds);
        weather_bounds.extend(self.mobile_occlusion.iter().copied());
        weather_bounds.extend(bottom_scale);
        let mut header_height = if analysis && !phone { lean_chrome::analysis::HEADER_HEIGHT } else { 0.0 };
        if LIGHTWEIGHT_VIEWER && !phone_compare && show_scale {
            header_height += ui::legend::HORIZONTAL_HEIGHT;
        }
        if header_height > 0.0 {
            weather_bounds.push(egui::Rect::from_min_size(prect.min, egui::vec2(prect.width(), header_height)));
        }
        let mut weather_bounds = self.field_atlas[idx].draw(ui, idx, pane_overlay.revision, features, prect, cam,
            crate::theme::overlay_stroke_scale(self.settings.theme), self.settings.alert_style,
            selected_warning, &weather_bounds,
            (self.settings.tz_for(view.site.as_deref()), pane_overlay.key.frame.warning_time()),
            |alert| if animating { pulse.accent(alert, now, utc) } else { 0.0 });
        if !pane_overlay.track_indices.is_empty() {
            tracks.paint_labels(&painter, prect, weather_bounds.clone());
        }
        if LIGHTWEIGHT_VIEWER && !self.lean_national_active() && idx == self.active && !radar_only {
            self.paint_lean_location(&painter, &cam, prect);
        }

        // Storm-cell dots + SCIT forecast tracks.
        if self.filters.show_cells && !radar_only && self.cells_site.as_deref() == view.site.as_deref() {
            let to_screen = |lon: f64, lat: f64| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            // Arrival-time cones: project each moving cell forward, shade the swept path, and
            // list ETAs to any watched marker the cone covers.
            if self.filters.show_arrival_cones {
                let lead_min = f64::from(self.settings.priority_rules.track_horizon_min.clamp(15,60));
                // Indices, not strings: every marker inside every cone used to be formatted and
                // then thrown away by the `take(6)` below.
                let mut etas: Vec<(f64, usize, usize)> = Vec::new();
                let cells = self.active_storm_cells();
                for (ci, c) in cells.iter().enumerate() {
                    if !self.filters.show_tracks || !ui::priority::cell_marker_visible(c)
                        || !ui::priority::track_visible(c, &self.settings.priority_rules, chrono::Utc::now()) { continue; }
                    let Some(error_km) = ui::cell_window::error_km(c) else { continue };
                    let (Some(dir), Some(kt)) = (c.mvt_deg, c.mvt_kt) else {
                        continue;
                    };
                    if kt <= 1.0 {
                        continue;
                    }
                    let lead_km = kt as f64 * 1.852 * (lead_min / 60.0);
                    let half_angle = error_km.atan2(lead_km).to_degrees();
                    let left = crate::geo::destination_point(
                        [c.lon, c.lat],
                        dir as f64 - half_angle,
                        lead_km,
                    );
                    let right = crate::geo::destination_point(
                        [c.lon, c.lat],
                        dir as f64 + half_angle,
                        lead_km,
                    );
                    let apex = to_screen(c.lon, c.lat);
                    let lp = to_screen(left[0], left[1]);
                    let rp = to_screen(right[0], right[1]);
                    let col = cell_color(c.kind);
                    let fill = egui::Color32::from_rgba_unmultiplied(col[0], col[1], col[2], 40);
                    painter.add(egui::Shape::convex_polygon(
                        vec![apex, lp, rp],
                        fill,
                        egui::Stroke::NONE,
                    ));
                    // Center line toward the projected 60-min position.
                    let tip = crate::geo::destination_point([c.lon, c.lat], dir as f64, lead_km);
                    painter.line_segment(
                        [apex, to_screen(tip[0], tip[1])],
                        egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_unmultiplied(col[0], col[1], col[2], 160),
                        ),
                    );
                    // ETA to each watched marker inside this cone.
                    for (mi, m) in self.settings.markers.iter().enumerate() {
                        if let Some(min) = crate::geo::arrival_eta_min(
                            [c.lon, c.lat],
                            dir,
                            kt,
                            [m.lon, m.lat],
                            half_angle,
                            lead_min,
                        ) {
                            etas.push((min, mi, ci));
                        }
                    }
                }
                if idx == self.active && !etas.is_empty() {
                    etas.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    let font = egui::FontId::proportional(12.0);
                    let mut y = prect.top() + 40.0;
                    for (min, mi, ci) in etas.iter().take(6) {
                        let (m, c) = (&self.settings.markers[*mi], &cells[*ci]);
                        let error_min = ui::cell_window::error_km(c).unwrap_or(0.0)
                            / (c.mvt_kt.unwrap_or(1.0) as f64 * 1.852 / 60.0);
                        let text = format!("⏱ {} — {} ≈ {:.0}–{:.0} min (source-error range)",
                            m.name, c.id, (min - error_min).max(0.0), min + error_min);
                        let galley =
                            painter.layout_no_wrap(text, font.clone(), egui::Color32::WHITE);
                        let anchor = egui::pos2(prect.left() + 8.0, y);
                        let size = galley.size();
                        let bg = egui::Rect::from_min_size(anchor, size + egui::vec2(10.0, 4.0));
                        painter.rect_filled(
                            bg,
                            3.0,
                            egui::Color32::from_rgba_unmultiplied(150, 30, 30, 210),
                        );
                        // The galley just measured, drawn — one layout, not two.
                        painter.galley(anchor + egui::vec2(5.0, 2.0), galley, egui::Color32::WHITE);
                        y += size.y + 6.0;
                    }
                }
            }

            // Optical-flow nowcast: advected echo ghost + a lead-time banner.
            if !nowcast_pts.is_empty() {
                // The dots also grow with lead: a longer extrapolation is a blurrier claim
                // about where the echo will be, and a bigger, softer dot reads that way.
                let lead = self.filters.nowcast_lead_min;
                let radius = 2.5 + (1.0 - nowcast_confidence(lead)) * 3.0;
                for (lon, lat, col) in &nowcast_pts {
                    let p = to_screen(*lon, *lat);
                    if prect.contains(p) {
                        painter.circle_filled(p, radius, *col);
                    }
                }
                if idx == self.active {
                    let text = if lead > 45 {
                        format!(
                            "\u{25c8} NOWCAST +{lead} min \u{2014} extrapolation only; try HRRR \
                             future radar for an hour or more"
                        )
                    } else {
                        format!(
                            "\u{25c8} NOWCAST +{lead} min \u{2014} echo extrapolated from storm motion"
                        )
                    };
                    let font = egui::FontId::proportional(12.0);
                    let anchor = egui::pos2(prect.left() + 8.0, prect.top() + 20.0);
                    let galley =
                        painter.layout_no_wrap(text.clone(), font.clone(), egui::Color32::WHITE);
                    let bg =
                        egui::Rect::from_min_size(anchor, galley.size() + egui::vec2(10.0, 4.0));
                    painter.rect_filled(
                        bg,
                        3.0,
                        egui::Color32::from_rgba_unmultiplied(60, 60, 150, 200),
                    );
                    painter.text(
                        anchor + egui::vec2(5.0, 2.0),
                        egui::Align2::LEFT_TOP,
                        &text,
                        font,
                        egui::Color32::WHITE,
                    );
                }
            }

            // TDS markers: a magenta inverted triangle + label at each debris-signature cluster.
            for h in &tds_hits {
                let p = to_screen(h.lon, h.lat);
                if !prect.contains(p) {
                    continue;
                }
                let m = egui::Color32::from_rgb(240, 40, 210);
                let s = 8.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        p + egui::vec2(-s, -s),
                        p + egui::vec2(s, -s),
                        p + egui::vec2(0.0, s),
                    ],
                    egui::Color32::from_rgba_unmultiplied(240, 40, 210, 60),
                    egui::Stroke::new(2.0, m),
                ));
                painter.text(
                    p + egui::vec2(0.0, -s - 2.0),
                    egui::Align2::CENTER_BOTTOM,
                    format!("TDS ρ{:.2}", h.min_cc),
                    egui::FontId::proportional(11.0),
                    m,
                );
            }

            // Hail spikes: a hollow triangle at the core the spike points away from. Yellow, not
            // magenta — this is a hail flag, and nothing here should read like a debris signature.
            for h in &tbss_hits {
                let p = to_screen(h.lon, h.lat);
                if !prect.contains(p) {
                    continue;
                }
                let col = egui::Color32::from_rgb(250, 210, 60);
                let s = 7.0;
                painter.add(egui::Shape::closed_line(
                    vec![
                        p + egui::vec2(0.0, -s),
                        p + egui::vec2(s, s),
                        p + egui::vec2(-s, s),
                    ],
                    egui::Stroke::new(2.0, col),
                ));
                painter.text(
                    p + egui::vec2(0.0, -s - 2.0),
                    egui::Align2::CENTER_BOTTOM,
                    format!("TBSS {:.0} dBZ", h.core_dbz),
                    egui::FontId::proportional(11.0),
                    col,
                );
            }

            // ZDR columns: an upward arrow with the depth above the freezing level.
            for h in &zdr_hits {
                let p = to_screen(h.lon, h.lat);
                if !prect.contains(p) {
                    continue;
                }
                let col = egui::Color32::from_rgb(120, 230, 160);
                let s = 8.0;
                painter.line_segment(
                    [p + egui::vec2(0.0, s), p + egui::vec2(0.0, -s)],
                    egui::Stroke::new(2.0, col),
                );
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        p + egui::vec2(0.0, -s - 4.0),
                        p + egui::vec2(-4.0, -s + 1.0),
                        p + egui::vec2(4.0, -s + 1.0),
                    ],
                    col,
                    egui::Stroke::NONE,
                ));
                painter.text(
                    p + egui::vec2(6.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    format!("ZDR +{:.1} km", h.depth_km),
                    egui::FontId::proportional(11.0),
                    col,
                );
            }

            // Where the melting layer is, read off the same volume's CC. One line, because the
            // number is the whole product: it tells you which "heavy rain" is a bright band.
            if self.filters.show_zdr_columns && idx == self.active {
                if let Some((_, _, Some(bb))) = &self.zdr_cache {
                    let text = format!("melting layer ~{:.1} km (bright band)", bb.height_km);
                    let font = egui::FontId::proportional(12.0);
                    painter.text(
                        egui::pos2(prect.left() + 8.0, prect.bottom() - 8.0),
                        egui::Align2::LEFT_BOTTOM,
                        text,
                        font,
                        egui::Color32::from_rgb(160, 200, 230),
                    );
                }
            }

            // Rotation couplets: a ring at each cluster — solid red at strong-TVS strength
            // (≥36 m/s rotational velocity), hollow orange below it.
            for h in &couplets {
                let p = to_screen(h.lon, h.lat);
                if !prect.contains(p) {
                    continue;
                }
                let strong = h.vrot_ms >= 36.0;
                let col = if strong {
                    egui::Color32::from_rgb(240, 60, 60)
                } else {
                    egui::Color32::from_rgb(245, 160, 50)
                };
                painter.circle_stroke(p, 11.0, egui::Stroke::new(2.0, col));
                if strong {
                    painter.circle_filled(p, 3.5, col);
                }
                painter.text(
                    p + egui::vec2(0.0, 13.0),
                    egui::Align2::CENTER_TOP,
                    format!("ROT {:.0} kt", h.vrot_ms * 1.943_844),
                    egui::FontId::proportional(11.0),
                    col,
                );
            }

            // Locally-computed cell tracks, in cyan so they never read as the Level 3 storm-cell
            // table drawn below in white and red. Same grammar: past polyline, dots, `T+NNm` labels.
            if !local_tracks.is_empty() {
                let cyan = egui::Color32::from_rgb(80, 220, 255);
                for tr in &local_tracks {
                    let pts: Vec<egui::Pos2> = tr
                        .points
                        .iter()
                        .map(|&(lon, lat, _)| to_screen(lon, lat))
                        .collect();
                    painter.add(egui::Shape::line(
                        pts.clone(),
                        egui::Stroke::new(1.5, cyan.gamma_multiply(0.6)),
                    ));
                    let Some(&head) = pts.last() else { continue };
                    if !prect.contains(head) {
                        continue;
                    }
                    painter.circle_stroke(head, 6.0, egui::Stroke::new(2.0, cyan));
                    for minutes in [15.0, 30.0] {
                        let Some((lon, lat)) = tr.extrapolate(minutes) else {
                            continue;
                        };
                        let p = to_screen(lon, lat);
                        painter.line_segment(
                            [head, p],
                            egui::Stroke::new(1.0, cyan.gamma_multiply(0.5)),
                        );
                        painter.circle_filled(p, 3.0, cyan);
                        if cam.zoom >= 7.0 {
                            painter.text(
                                p + egui::vec2(5.0, -2.0),
                                egui::Align2::LEFT_CENTER,
                                format!("T+{minutes:.0}m"),
                                egui::FontId::proportional(10.0),
                                cyan,
                            );
                        }
                    }
                    // With a GPS fix, the number a chaser actually wants: how close this cell comes
                    // to where they are standing, and in how many minutes.
                    if let Some((lon, lat)) = self.chase_pos {
                        let last = tr.points[tr.points.len() - 1];
                        let (km, min) = crate::geo::closest_approach(
                            [last.0, last.1],
                            tr.dir_deg,
                            tr.speed_kt,
                            [lon, lat],
                            60.0,
                        );
                        if min >= 1.0 {
                            painter.text(
                                head + egui::vec2(0.0, 9.0),
                                egui::Align2::CENTER_TOP,
                                format!("\u{2248}{min:.0} min / {km:.0} km"),
                                egui::FontId::proportional(10.0),
                                cyan,
                            );
                        }
                    }
                }
            }

            for c in self.active_storm_cells() {
                if !ui::priority::cell_marker_visible(c) {
                    continue;
                }
                let p = to_screen(c.lon, c.lat);
                // Past track (packet 23): faint gray polyline leading up to the current position.
                if self.filters.show_tracks
                    && ui::priority::track_strength_visible(c, &self.settings.priority_rules)
                    && c.past_track.len() >= 2 {
                    let gray = egui::Color32::from_gray(150).gamma_multiply(0.7);
                    let pts: Vec<egui::Pos2> = c
                        .past_track
                        .iter()
                        .map(|&(lon, lat)| to_screen(lon, lat))
                        .collect();
                    painter.add(egui::Shape::line(pts, egui::Stroke::new(1.5, gray)));
                }
                // Cobalt spine: dark keyline keeps the projected route distinct on bright radar,
                // while outlined stops remain visible even when time labels are suppressed.
                if self.filters.show_tracks && !c.track.is_empty()
                    && ui::priority::track_visible(c, &self.settings.priority_rules, chrono::Utc::now()) {
                    let dark = egui::Color32::from_rgb(6, 20, 33);
                    let blue = egui::Color32::from_rgb(98, 185, 255);
                    let rules = &self.settings.priority_rules;
                    let points: Vec<_> = c.track.iter().filter(|point| point.minutes <= rules.track_horizon_min.clamp(15,60)
                        && point.lon.is_finite() && point.lat.is_finite()
                        && point.lon.abs() <= 180.0 && point.lat.abs() <= 90.0)
                        .map(|tp| (to_screen(tp.lon, tp.lat), tp.minutes, [tp.lon, tp.lat])).collect();
                    if rules.track_cone && self.cell_popup.as_ref().is_some_and(|selected| selected.id == c.id) {
                        if let Some((_, _, end)) = points.last() {
                            let (distance_km, bearing) = crate::geo::great_circle([c.lon, c.lat], *end);
                            let width_km = 3.3 + distance_km * 0.15;
                            let left = crate::geo::destination_point(*end, bearing - 90.0, width_km);
                            let right = crate::geo::destination_point(*end, bearing + 90.0, width_km);
                            painter.add(egui::Shape::convex_polygon(
                                vec![p, to_screen(left[0], left[1]), to_screen(right[0], right[1])],
                                blue.gamma_multiply(0.10), egui::Stroke::new(1.0, blue.gamma_multiply(0.65))));
                        }
                    }
                    if rules.track_line {
                        let mut prev = p;
                        for &(tpp, _, _) in &points {
                            for (width, color) in [(9.0, dark), (4.5, blue)] {
                                painter.line_segment([prev, tpp], egui::Stroke::new(width, color));
                            }
                            prev = tpp;
                        }
                    }
                    if rules.track_initial_point {
                        painter.circle_stroke(p, 11.0, egui::Stroke::new(2.0, blue));
                    }
                    if rules.track_time_points {
                      for (tpp, minutes, _) in points {
                        painter.circle_filled(tpp, 8.0, dark);
                        painter.circle_stroke(tpp, 6.0, egui::Stroke::new(2.0, blue));
                        painter.circle_filled(tpp, 2.0, blue);
                        if cam.zoom >= 6.0 && matches!(minutes, 15 | 30 | 45) {
                            let txt = format!("+{minutes}m");
                            let tag = egui::Rect::from_min_size(tpp + egui::vec2(10.0, -19.0), egui::vec2(40.0, 17.0));
                            painter.rect_filled(tag, 4.0, dark);
                            painter.rect_stroke(tag, 4.0, egui::Stroke::new(1.0, blue), egui::StrokeKind::Inside);
                            painter.text(
                                tag.center(),
                                egui::Align2::CENTER_CENTER,
                                &txt,
                                egui::FontId::proportional(11.0),
                                egui::Color32::WHITE,
                            );
                        }
                      }
                    }
                    if self.cell_popup.as_ref().is_some_and(|selected| selected.id == c.id) {
                        if let Some(speed) = c.mvt_kt {
                            painter.text(p + egui::vec2(14.0, 13.0), egui::Align2::LEFT_TOP,
                                rules.format_track_speed(speed), egui::FontId::proportional(11.0), blue);
                        }
                    }
                }
                if !prect.contains(p) {
                    continue;
                }
                let col = cell_color(c.kind);
                let color = egui::Color32::from_rgba_unmultiplied(col[0], col[1], col[2], 255);
                let marker_color = if c.kind == CellKind::Storm {
                    egui::Color32::WHITE
                } else {
                    color
                };
                if c.kind == CellKind::Meso || c.meso.as_deref().is_some_and(|v| !v.trim().is_empty()) {
                    crate::field_atlas::rotation_marker(&painter, p);
                } else {
                    painter.circle_filled(p, 7.0, egui::Color32::BLACK);
                    painter.circle_stroke(p, 6.0, egui::Stroke::new(2.0, marker_color));
                    painter.circle_filled(p, 2.0, marker_color);
                }
                if let Some((label, dbz, hail)) = cell_labels_shown.get(&c.id) {
                    if let Some(dbz) = dbz {
                        draw_cell_strength_label(&painter, p, &c.id, *dbz, *hail);
                    } else {
                        painter.text(
                            p + egui::vec2(8.0, -8.0),
                            egui::Align2::LEFT_BOTTOM,
                            label,
                            egui::FontId::proportional(11.0),
                            color,
                        );
                    }
                }
            }
        }

        // Storm-report dots (live LSRs, or the archived window while scrubbed).
        if self.show_storm_reports {
            for r in self.active_storm_reports() {
                let w = crate::render::mercator::lonlat_to_world(r.lon, r.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let col = report_color(r.kind);
                let color = egui::Color32::from_rgba_unmultiplied(col[0], col[1], col[2], 255);
                // Small filled diamond so reports read distinctly from round storm-cell dots.
                let d = 4.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        p + egui::vec2(0.0, -d),
                        p + egui::vec2(d, 0.0),
                        p + egui::vec2(0.0, d),
                        p + egui::vec2(-d, 0.0),
                    ],
                    color,
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160)),
                ));
            }
        }

        // AirNow monitors: a dot in the EPA category color with the AQI beside it.
        if self.show_aqi {
            for o in &self.aqi {
                let w = crate::render::mercator::lonlat_to_world(o.lon, o.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let c = o.color();
                painter.circle(
                    p,
                    4.0,
                    egui::Color32::from_rgb(c[0], c[1], c[2]),
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160)),
                );
                painter.text(
                    p + egui::vec2(6.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    o.aqi.to_string(),
                    egui::FontId::proportional(11.0),
                    egui::Color32::from_rgb(c[0], c[1], c[2]),
                );
            }
        }

        // Wildfire incident points (the perimeters ride the tessellated overlay layer).
        if self.show_fires {
            for f in &self.fire_incidents {
                let w = crate::render::mercator::lonlat_to_world(f.lon, f.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                painter.circle(
                    p,
                    4.0,
                    egui::Color32::from_rgb(235, 110, 40),
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160)),
                );
            }
        }

        // Hurricane-hunter flight track: one dot per 30-second observation, colored by the
        // surface wind the SFMR measured (or flight-level wind when it reported nothing).
        if self.show_recon {
            for o in &self.recon {
                let w = crate::render::mercator::lonlat_to_world(o.lon, o.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let kt = o.sfmr_kt.or(o.wspd_kt).unwrap_or(0.0);
                let (_, c) = wxdata::tropical::saffir_simpson(kt);
                painter.circle_filled(p, 2.5, egui::Color32::from_rgb(c[0], c[1], c[2]));
                let hit = egui::Rect::from_center_size(p, egui::vec2(10.0, 10.0));
                if map_hover.is_some_and(|hp| hit.contains(hp)) {
                    let fl = o
                        .wspd_kt
                        .map_or_else(|| "\u{2014}".into(), |v| format!("{v:.0} kt"));
                    let sfc = o
                        .sfmr_kt
                        .map_or_else(|| "\u{2014}".into(), |v| format!("{v:.0} kt"));
                    let mb = o
                        .press_mb
                        .map_or_else(|| "\u{2014}".into(), |v| format!("{v:.1} mb"));
                    response.clone().show_tooltip_text(format!(
                        "{} \u{2014} flight level {fl}, surface {sfc}\n{mb}",
                        o.mission
                    ));
                }
            }
        }

        // Pilot reports: a small triangle per report, filled when it carries a hazard so a
        // turbulence report stands out from a routine sky observation.
        if self.show_pireps {
            for r in &self.pireps {
                let w = crate::render::mercator::lonlat_to_world(r.lon, r.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let col = if r.urgent {
                    egui::Color32::from_rgb(235, 70, 70)
                } else if r.hazard.is_empty() {
                    egui::Color32::from_rgb(150, 165, 185)
                } else {
                    egui::Color32::from_rgb(240, 190, 50)
                };
                let d = 5.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        p + egui::vec2(0.0, -d),
                        p + egui::vec2(d, d * 0.8),
                        p + egui::vec2(-d, d * 0.8),
                    ],
                    col,
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160)),
                ));
                // Hover → altitude, aircraft and the raw report, which is what pilots read.
                let hit = egui::Rect::from_center_size(p, egui::vec2(16.0, 16.0));
                if map_hover.is_some_and(|hp| hit.contains(hp)) {
                    let alt = r
                        .alt_ft
                        .map_or_else(|| "—".to_string(), |a| format!("{a} ft"));
                    response.clone().show_tooltip_text(format!(
                        "{alt}  {}\n{}\n{}",
                        r.ac_type, r.hazard, r.raw
                    ));
                }
            }
        }

        // Crowd precipitation-type reports: a lettered dot per report, so the rain/snow line
        // reads straight off the map.
        if self.show_mping {
            for r in &self.mping_reports {
                let w = crate::render::mercator::lonlat_to_world(r.lon, r.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let c = r.precip.color();
                let color = egui::Color32::from_rgb(c[0], c[1], c[2]);
                painter.circle_filled(p, 5.0, color);
                painter.circle_stroke(p, 5.0, egui::Stroke::new(1.0, egui::Color32::BLACK));
                painter.text(
                    p,
                    egui::Align2::CENTER_CENTER,
                    r.precip.glyph(),
                    egui::FontId::proportional(8.0),
                    egui::Color32::BLACK,
                );
                let hit = egui::Rect::from_center_size(p, egui::vec2(14.0, 14.0));
                if map_hover.is_some_and(|hp| hit.contains(hp)) {
                    let tz = self.settings.tz_for(self.views[idx].site.as_deref());
                    response.clone().show_tooltip_text(format!(
                        "{}\n{}",
                        r.description,
                        crate::timefmt::fmt_clock(r.time, tz, false)
                    ));
                }
            }
        }

        // Spotter Network positions, filtered to within Level-II range of this pane's site.
        // FAA camera sites: a small camera-blue dot per airport, named once you're close enough
        // to tell them apart. Clicking one opens its newest frame (see `open_webcam`).
        if LIGHTWEIGHT_VIEWER && idx == self.active && !radar_only && self.layer_cameras_on() {
            self.paint_camera_pins(&painter, cam, prect);
        }
        if !LIGHTWEIGHT_VIEWER && self.show_webcams && !radar_only {
            let show_labels = cam.zoom >= 8.0;
            let col = egui::Color32::from_rgb(110, 180, 240);
            // A camera under a tornado or severe-thunderstorm warning is the one worth opening,
            // and it looks exactly like the other forty until you click them all. Ring it.
            // Polygons the alert layer already holds; no extra fetch and no extra geometry.
            let threat: Vec<&GeoFeature> = self
                .alert_features
                .iter()
                .filter(|f| {
                    f.kind == overlay::FeatureKind::Warning
                        && f.alert.as_ref().is_some_and(|a| {
                            let e = a.event.to_ascii_lowercase();
                            e.contains("tornado") || e.contains("severe thunderstorm")
                        })
                })
                .collect();
            for site in &self.webcams {
                let w = crate::render::mercator::lonlat_to_world(site.lon, site.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                painter.circle_filled(p, 4.0, col);
                painter.circle_stroke(
                    p,
                    4.0,
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(170)),
                );
                // `distance_km` is 0 inside the polygon, which is the test we want here.
                if threat
                    .iter()
                    .any(|f| f.distance_km(site.lon, site.lat) == 0.0)
                {
                    painter.circle_stroke(
                        p,
                        7.0,
                        egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 120, 60)),
                    );
                }
                if show_labels {
                    painter.text(
                        p + egui::vec2(6.0, -5.0),
                        egui::Align2::LEFT_BOTTOM,
                        &site.name,
                        egui::FontId::proportional(10.0),
                        col,
                    );
                }
            }
            // Highway cameras are separate from airport observations. Their square pins stay
            // usable even when the METAR station lookup fails or the station layer is off.
            let highway_col = egui::Color32::from_rgb(91, 220, 206);
            for site in &self.stations.cams {
                let w = crate::render::mercator::lonlat_to_world(site.lon, site.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) { continue; }
                let pin = egui::Rect::from_center_size(p, egui::vec2(8.0, 8.0));
                painter.rect_filled(pin, 2.0, highway_col);
                painter.rect_stroke(pin, 2.0,
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(190)),
                    egui::StrokeKind::Inside);
                if cam.zoom >= 10.0 {
                    painter.text(p + egui::vec2(6.0, -5.0), egui::Align2::LEFT_BOTTOM,
                        &site.name, egui::FontId::proportional(10.0), highway_col);
                }
                if map_hover.is_some_and(|hover| pin.expand(4.0).contains(hover)) {
                    response.clone().show_tooltip_text(format!("{} · {}", site.agency, site.name));
                }
            }
        }

        if let Some(camera) = self.detail.as_ref().and_then(|detail| detail.camera.as_ref())
            .filter(|_| !self.radar_only_active()) {
            camera.paint_pin(&painter, cam, prect);
        }
        if idx == self.active && !radar_only && !self.obs_mode {
            self.camera_replay.paint(&painter, cam, prect);
        }

        // Live stations: a dot per station, warm where it is hot and cool where it is not, so a
        // boundary reads off the map before any card is open. Clicking one opens its card.
        if self.show_stations {
            let show_labels = cam.zoom >= 8.0;
            let temp_unit = self.settings.temp_unit;
            for ob in &self.stations.obs {
                let w = crate::render::mercator::lonlat_to_world(ob.lon, ob.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let col = match ob.temp_c {
                    // Blue at freezing through red at 38 C, the span US surface weather lives in.
                    Some(t) => {
                        let f = ((t / 38.0).clamp(0.0, 1.0) * 255.0) as u8;
                        egui::Color32::from_rgb(f, 90, 255 - f)
                    }
                    None => egui::Color32::from_gray(150),
                };
                // A personal station usually sits within a mile of the airport METAR that already
                // has a dot here, so the networks get different shapes and opposite label sides —
                // otherwise the PWS is drawn, invisible, underneath the METAR.
                let stroke = egui::Stroke::new(1.0, egui::Color32::from_black_alpha(180));
                let metar = ob.network == wxdata::stations::Network::Metar;
                if metar {
                    painter.circle_filled(p, 5.0, col);
                    painter.circle_stroke(p, 5.0, stroke);
                } else {
                    let r = egui::Rect::from_center_size(p, egui::vec2(9.0, 9.0));
                    painter.rect_filled(r, 1.0, col);
                    painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Middle);
                }
                if show_labels {
                    let label = match ob.temp_c {
                        Some(t) => format!("{:.0}{}", temp_unit.from_c(t), temp_unit.label()),
                        None => ob.id.clone(),
                    };
                    let (off, align) = if metar {
                        (7.0, egui::Align2::LEFT_CENTER)
                    } else {
                        (-7.0, egui::Align2::RIGHT_CENTER)
                    };
                    painter.text(
                        p + egui::vec2(off, 0.0),
                        align,
                        label,
                        egui::FontId::proportional(10.0),
                        egui::Color32::from_gray(230),
                    );
                }
            }
        }

        // Damage surveys: the fitted path first, then a dot per surveyed indicator coloured by its
        // EF rating, so the rating gradient along the track reads at a glance.
        if !radar_only && !radar_changing && self.dat_request.shows(self.damage_survey_key(idx, vp)) {
            let to_screen = |lon: f64, lat: f64| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            for t in &self.dat_tracks {
                let pts: Vec<egui::Pos2> = t.path.iter().map(|p| to_screen(p[0], p[1])).collect();
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(
                        pts,
                        egui::Stroke::new(2.5, ef_color(&t.efscale).gamma_multiply(0.9)),
                    ));
                }
            }
            for p in &self.dat_points {
                let s = to_screen(p.lon, p.lat);
                if !prect.contains(s) {
                    continue;
                }
                painter.circle_filled(s, 3.5, ef_color(&p.efscale));
                painter.circle_stroke(
                    s,
                    3.5,
                    egui::Stroke::new(1.0, egui::Color32::from_black_alpha(180)),
                );
            }
        }

        // Verification reports, while the lab is open: green where a warning was already out,
        // red where nothing was. The red dots are the point of the whole feature.
        if self.verify_window.open && !radar_only {
            if let Some(v) = &self.verify_window.data {
                for r in &v.reports {
                    let w = crate::render::mercator::lonlat_to_world(r.lon, r.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                    if !prect.contains(p) {
                        continue;
                    }
                    let color = if r.warned {
                        egui::Color32::from_rgb(120, 220, 140)
                    } else {
                        egui::Color32::from_rgb(230, 70, 70)
                    };
                    painter.circle_filled(p, 4.0, color);
                    painter.circle_stroke(
                        p,
                        4.0,
                        egui::Stroke::new(1.0, egui::Color32::from_black_alpha(180)),
                    );
                }
            }
        }

        // Radiosonde sites, only while the sounding tool is armed — a click anywhere takes the
        // nearest of these, so showing them is how you know what "nearest" will pick.
        if self.tool == MapTool::Sounding {
            for st in &wxdata::raob::STATIONS {
                let w = crate::render::mercator::lonlat_to_world(st.lon, st.lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) {
                    continue;
                }
                let color = egui::Color32::from_rgb(150, 200, 255);
                painter.circle_stroke(p, 4.0, egui::Stroke::new(1.5, color));
                if cam.zoom >= 6.0 {
                    painter.text(
                        p + egui::vec2(6.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        // The station's place name, not its WMO number: "72249" on a map tells
                        // nobody anything.
                        st.name.split(',').next().unwrap_or(st.name),
                        egui::FontId::proportional(10.0),
                        color,
                    );
                }
            }
        }

        if !LIGHTWEIGHT_VIEWER && self.show_spotters && !radar_only {
            if let Some(site_pos) = self.views[idx]
                .site
                .as_deref()
                .and_then(wxdata::sites::site_by_id)
                .map(|s| [s.longitude as f64, s.latitude as f64])
            {
                let now = Utc::now();
                let show_labels = cam.zoom >= 9.0;
                // The range limit is at most `range/110` degrees of latitude and, at CONUS
                // latitudes, ~1.4x that in longitude — a cheap box rejects almost every spotter
                // before the haversine runs. 0 means the user asked for the whole feed.
                let range_km = self.settings.spotter_range_km.max(0.0);
                let (max_dlat, max_dlon) = if range_km <= 0.0 {
                    (f64::INFINITY, f64::INFINITY)
                } else {
                    let dlat = range_km / 110.0;
                    (dlat, dlat * 1.45)
                };
                let mut spotter_click: Option<wxdata::spotters::Spotter> = None;
                for sp in &self.spotters {
                    if !sp.within_active_timeframe(now, self.settings.spotter_max_age_minutes) {
                        continue;
                    }
                    if (sp.lon - site_pos[0]).abs() > max_dlon
                        || (sp.lat - site_pos[1]).abs() > max_dlat
                    {
                        continue;
                    }
                    if range_km > 0.0
                        && crate::geo::great_circle(site_pos, [sp.lon, sp.lat]).0 > range_km
                    {
                        continue;
                    }
                    let w = crate::render::mercator::lonlat_to_world(sp.lon, sp.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                    if !prect.contains(p) {
                        continue;
                    }
                    // A dark casing and white ring keep the beacon legible over every radar
                    // reflectivity color. A stale report keeps its shape but loses the cyan fill.
                    let stale = (now - sp.time).num_minutes() > 30;
                    let selected = self.detail.as_ref().is_some_and(|d| d.title == sp.name);
                    let accent = if selected {
                        egui::Color32::from_rgb(255, 199, 100)
                    } else if stale {
                        egui::Color32::from_rgb(125, 151, 168)
                    } else {
                        egui::Color32::from_rgb(91, 201, 255)
                    };
                    painter.circle_filled(p, 8.0, egui::Color32::from_rgb(7, 19, 32));
                    painter.circle_stroke(p, 6.5, egui::Stroke::new(2.0, egui::Color32::WHITE));
                    painter.circle_filled(p, 3.5, accent);
                    // Movement arrow tick, heading clockwise from north.
                    if let Some(h) = sp.heading {
                        let heading = cam.heading_on_screen(w, h as f64, vp);
                        let dir = egui::vec2(heading.0, heading.1);
                        painter.line_segment(
                            [p + dir * 8.0, p + dir * 14.0],
                            egui::Stroke::new(2.0, egui::Color32::WHITE),
                        );
                    }
                    let hit = egui::Rect::from_center_size(p, egui::vec2(24.0, 24.0));
                    let hovered = map_hover.is_some_and(|hp| hit.contains(hp));
                    if show_labels || hovered || selected {
                        let label = &sp.name;
                        let galley = painter.layout_no_wrap(
                            label.clone(),
                            egui::FontId::proportional(11.0),
                            egui::Color32::WHITE,
                        );
                        let label_pos = p + egui::vec2(12.0, -galley.size().y / 2.0);
                        painter.rect_filled(
                            egui::Rect::from_min_size(label_pos, galley.size()).expand2(egui::vec2(5.0, 3.0)),
                            4.0,
                            egui::Color32::from_black_alpha(225),
                        );
                        painter.galley(label_pos, galley, egui::Color32::WHITE);
                    }
                    if hovered {
                        response.clone().show_tooltip_text(format!(
                            "{}\n{}\n{}",
                            sp.name,
                            crate::timefmt::fmt_date_clock(sp.time, self.active_tz()),
                            sp.status
                        ));
                    }
                    if response.clicked()
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|hp| hit.contains(hp))
                    {
                        spotter_click = Some(sp.clone());
                    }
                }
                // Deferred: the surrounding pane borrow is still live here.
                self.pending_spotter = spotter_click;
            }
        }

        // ProbSevere per-storm probability badges (polygons draw via the overlay pipeline).
        if self.show_probsevere && !radar_only {
            for f in &self.probsevere {
                let Some(ring) = f.rings.first() else {
                    continue;
                };
                if ring.is_empty() {
                    continue;
                }
                let (mut clon, mut clat) = (0.0, 0.0);
                for p in ring {
                    clon += p[0];
                    clat += p[1];
                }
                let cw = crate::render::mercator::lonlat_to_world(
                    clon / ring.len() as f64,
                    clat / ring.len() as f64,
                );
                let (sx, sy) = cam.world_to_screen(cw, vp);
                let c = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(c) {
                    continue;
                }
                let color = egui::Color32::from_rgb(f.stroke[0], f.stroke[1], f.stroke[2]);
                let font = egui::FontId::proportional(11.0);
                let galley =
                    painter.layout_no_wrap(f.title.clone(), font.clone(), egui::Color32::BLACK);
                let rect = egui::Rect::from_center_size(c, galley.size() + egui::vec2(8.0, 4.0));
                painter.rect_filled(rect, 3.0, color);
                painter.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    &f.title,
                    font,
                    egui::Color32::BLACK,
                );
            }
        }

        // Classic warning motion. Lightweight already painted the time marks below Field Atlas.
        let mut etas = tracks.etas;
        let features = &pane_overlay.alerts;
        if self.filters.show_alerts && !LIGHTWEIGHT_VIEWER {
            let to_screen = |lon: f64, lat: f64| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            // Indices, not strings: the `take(6)` below drew six of them however many marker ×
            // warning pairs were formatted.
            for (fi, f) in features.iter().enumerate() {
                let Some(a) = &f.alert else { continue };
                // Motion vector + projected path (heading = FROM + 180).
                let Some(m) = &a.motion else { continue };
                let Some(&origin) = m.points.first() else {
                    continue;
                };
                if m.kt < 1.0 {
                    continue;
                }
                let heading = ((m.deg + 180.0) % 360.0) as f64;
                let apex = to_screen(origin[0], origin[1]);
                let col = egui::Color32::from_rgb(255, 235, 90);
                painter.circle_filled(apex, 4.0, col);
                let mut prev = apex;
                for min in [15.0_f64, 30.0, 45.0, 60.0] {
                    let km = m.kt as f64 * 1.852 * (min / 60.0);
                    let tp = crate::geo::destination_point(origin, heading, km);
                    let p = to_screen(tp[0], tp[1]);
                    painter.line_segment([prev, p], egui::Stroke::new(1.5, col));
                    painter.circle_filled(p, 2.5, col);
                    if cam.zoom >= 7.0 {
                        painter.text(
                            p + egui::vec2(5.0, -2.0),
                            egui::Align2::LEFT_CENTER,
                            format!("+{min:.0}m"),
                            egui::FontId::proportional(10.0),
                            col,
                        );
                    }
                    prev = p;
                }
                // ETA to any watched marker along the storm's heading.
                for (mi, mk) in self.settings.markers.iter().enumerate() {
                    if let Some(t) = crate::geo::arrival_eta_min(
                        origin,
                        heading as f32,
                        m.kt,
                        [mk.lon, mk.lat],
                        22.5,
                        90.0,
                    ) {
                        etas.push((t, mi, fi));
                    }
                }
            }
        }
        if idx == self.active && !etas.is_empty() {
            etas.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let font = egui::FontId::proportional(12.0);
            let mut y = prect.top() + 64.0;
            for (t, mi, fi) in etas.iter().take(6) {
                let mk = &self.settings.markers[*mi];
                let event = features[*fi]
                    .alert
                    .as_ref()
                    .map(|a| a.event.as_str())
                    .unwrap_or_default();
                let line = if LIGHTWEIGHT_VIEWER {
                    format!("{} · {} · Est. {:.0} min", mk.name, event, t)
                } else {
                    format!("⚠ {} — {} in {:.0} min", mk.name, event, t)
                };
                let galley = painter.layout_no_wrap(line, font.clone(), egui::Color32::WHITE);
                let anchor = egui::pos2(prect.left() + 8.0, y);
                let bg =
                    egui::Rect::from_min_size(anchor, galley.size() + egui::vec2(10.0, 4.0));
                painter.rect_filled(
                    bg,
                    3.0,
                    egui::Color32::from_rgba_unmultiplied(150, 30, 30, 210),
                );
                // The galley just measured, drawn — `painter.text` would lay the same string
                // out a second time.
                let size = galley.size();
                painter.galley(anchor + egui::vec2(5.0, 2.0), galley, egui::Color32::WHITE);
                y += size.y + 6.0;
            }
        }

        // Surface obs (METAR station plots): fltCat-colored circle, wind barb, T/Td in °F.
        if self.show_metar && cam.zoom >= 6.0 {
            crate::prof_scope!("metar_plots");
            let show_labels = cam.zoom >= 7.0;
            let flt_color = |c: &str| match c {
                "VFR" => egui::Color32::from_rgb(60, 200, 90),
                "MVFR" => egui::Color32::from_rgb(80, 150, 240),
                "IFR" => egui::Color32::from_rgb(230, 60, 60),
                "LIFR" => egui::Color32::from_rgb(220, 60, 200),
                _ => egui::Color32::from_gray(180),
            };
            // Projected and clipped before either sort: everything off screen is skipped by the
            // loop below anyway, and the whole national set was being sorted twice to get there.
            let mut obs: Vec<(egui::Pos2, &wxdata::metar::SurfaceOb)> = self
                .metars
                .iter()
                .filter_map(|ob| {
                    let w = crate::render::mercator::lonlat_to_world(ob.lon, ob.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                    prect.contains(p).then_some((p, ob))
                })
                .collect();
            // Windiest-first so the strongest stations survive decluttering.
            obs.sort_by(|(_, a), (_, b)| {
                b.wspd_kt
                    .partial_cmp(&a.wspd_kt)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let temp_unit = self.settings.temp_unit;
            // Same stickiness rule as the place names: a station already plotted keeps its cell
            // ahead of a windier one that has only just come into view.
            obs.sort_by_key(|(_, ob)| !self.labels.was_shown(crate::labelplace::key(&ob.icao)));
            for (p, ob) in obs {
                // Shared declutter: this also sees the place names drawn above it.
                let cell = egui::Rect::from_center_size(p, egui::vec2(44.0, 34.0));
                if !self.labels.place(
                    crate::labelplace::key(&ob.icao),
                    cell,
                    crate::labelplace::Priority::Station,
                ) {
                    continue;
                }
                let col = flt_color(&ob.flt_cat);
                painter.circle_stroke(p, 3.0, egui::Stroke::new(1.5, col));
                // Wind barb, rotated so the shaft points toward the wind source (FROM bearing).
                if let (Some(dir), Some(speed)) = (ob.wdir_deg, ob.wspd_kt) {
                    let heading = cam.heading_on_screen(crate::render::mercator::lonlat_to_world(ob.lon, ob.lat), dir as f64, vp);
                    let (up, right) = ([heading.0, heading.1], [-heading.1, heading.0]);
                    let map = |u: [f32; 2]| {
                        p + egui::vec2(
                            (u[0] * right[0] + u[1] * up[0]) * 22.0,
                            (u[0] * right[1] + u[1] * up[1]) * 22.0,
                        )
                    };
                    for (a, b) in wxdata::metar::barb_segments(speed) {
                        painter.line_segment([map(a), map(b)], egui::Stroke::new(1.3, col));
                    }
                }
                // Temperature (red, upper-left) and dewpoint (green, lower-left) in °F.
                if show_labels {
                    let f = egui::FontId::proportional(11.0);
                    if let Some(t) = ob.temp_c {
                        painter.text(
                            p + egui::vec2(-6.0, -6.0),
                            egui::Align2::RIGHT_BOTTOM,
                            format!("{:.0}", temp_unit.from_c(t)),
                            f.clone(),
                            egui::Color32::from_rgb(240, 90, 90),
                        );
                    }
                    if let Some(d) = ob.dewp_c {
                        painter.text(
                            p + egui::vec2(-6.0, 6.0),
                            egui::Align2::RIGHT_TOP,
                            format!("{:.0}", temp_unit.from_c(d)),
                            f,
                            egui::Color32::from_rgb(90, 220, 120),
                        );
                    }
                    // Sea state, under the plot — buoys only, by construction.
                    if let Some(h) = ob.wvht_ft {
                        let period = ob
                            .dpd_s
                            .map(|s| format!(" {s:.0}s"))
                            .unwrap_or_else(String::new);
                        painter.text(
                            p + egui::vec2(0.0, 9.0),
                            egui::Align2::CENTER_TOP,
                            format!("{h:.1}ft{period}"),
                            egui::FontId::proportional(10.0),
                            egui::Color32::from_rgb(120, 200, 230),
                        );
                    }
                }
                // Hover → the raw METAR text.
                let hit = egui::Rect::from_center_size(p, egui::vec2(16.0, 16.0));
                if map_hover.is_some_and(|hp| hit.contains(hp)) && !ob.raw.is_empty() {
                    // Observation first, then the terminal forecast where the station files one:
                    // what it is doing, then what it is expected to do.
                    let text = match self.tafs.get(&ob.icao) {
                        Some(taf) => format!("{}\n\n{taf}", ob.raw),
                        None => ob.raw.clone(),
                    };
                    response.clone().show_tooltip_text(text);
                }
            }
        }

        // River flood gauges (NWPS): category-colored inverted-triangle droplet + stage tooltip.
        // ponytail: hover tooltip carries name/stage/forecast; skipped a click→Detail popup — the
        // hover already answers "how high is this river", add the popup if users want to pin it.
        if self.show_gauges && cam.zoom >= 6.0 {
            use wxdata::river::FloodCat;
            let gcolor = |c: FloodCat| match c {
                FloodCat::Major => egui::Color32::from_rgb(170, 60, 220),
                FloodCat::Moderate => egui::Color32::from_rgb(230, 40, 40),
                FloodCat::Minor => egui::Color32::from_rgb(255, 140, 0),
                FloodCat::Action => egui::Color32::from_rgb(240, 200, 40),
                FloodCat::NoFlooding => egui::Color32::from_rgb(80, 200, 220),
                FloodCat::Unknown => egui::Color32::from_gray(150),
            };
            let glabel = |c: FloodCat| match c {
                FloodCat::Major => "major flooding",
                FloodCat::Moderate => "moderate flooding",
                FloodCat::Minor => "minor flooding",
                FloodCat::Action => "action stage",
                FloodCat::NoFlooding => "no flooding",
                FloodCat::Unknown => "no current reading",
            };
            // Already-drawn gauges get their slot back before a newcomer takes it, the same way
            // the METAR and place-name layers already do. Without it a gauge at the edge of a
            // collision wins and loses on alternate frames, which reads as flicker while panning.
            //
            // Two passes — returning labels, then the rest — rather than sorting into a vector
            // that would be allocated and thrown away on every frame.
            for returning in [true, false] {
                crate::prof_scope!("river_gauges");
                for g in &self.gauges {
                    if self.labels.was_shown(crate::labelplace::key(&g.lid)) != returning {
                        continue;
                    }
                    let w = crate::render::mercator::lonlat_to_world(g.lon, g.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                    if !prect.contains(p) {
                        continue;
                    }
                    // Shared declutter: gauges are the lowest tier, so they fill what is left.
                    let cell = egui::Rect::from_center_size(p, egui::vec2(15.0, 15.0));
                    if !self.labels.place(
                        crate::labelplace::key(&g.lid),
                        cell,
                        crate::labelplace::Priority::Minor,
                    ) {
                        continue;
                    }
                    let s = 6.0;
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            p + egui::vec2(-s * 0.85, -s * 0.6),
                            p + egui::vec2(s * 0.85, -s * 0.6),
                            p + egui::vec2(0.0, s),
                        ],
                        gcolor(g.cat).gamma_multiply(0.85),
                        egui::Stroke::new(1.2, egui::Color32::from_gray(20)),
                    ));
                    let hit = egui::Rect::from_center_size(p, egui::vec2(16.0, 16.0));
                    if map_hover.is_some_and(|hp| hit.contains(hp)) {
                        let stage = g
                            .stage_ft
                            .map_or_else(|| "n/a".to_string(), |v| format!("{v:.1} ft"));
                        let mut tip =
                            format!("{} ({})\n{stage} — {}", g.name, g.lid, glabel(g.cat));
                        if let Some(f) = g.forecast_ft {
                            tip.push_str(&format!(
                                "\nFcst: {f:.1} ft ({})",
                                glabel(g.forecast_cat)
                            ));
                        }
                        response.clone().show_tooltip_text(tip);
                    }
                }
            }
        }

        // County power outages: hatching, not a fill — see `outage_draw`.
        if self.show_outages && !self.outage_features.is_empty() {
            crate::outage_draw::draw(&painter, &self.outage_features, prect, |lon, lat| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            });
        }
        // NHC tropical suite: dashed cone edge, forecast track, and per-point callouts.
        if self.show_tropical {
            if let Some(t) = &self.tropical {
                crate::tropical_draw::draw(&painter, t, prect, cam, &self.settings.priority_rules,
                    &mut weather_bounds, map_hover);
            }
        }

        // HRRR "future radar" banner — unmistakable that this is model forecast, not observation.
        if idx == self.active && view.fields_on.contains(&crate::render::FieldLayer::Hrrr) && !self.national_forecast() {
            let valid = self
                .hrrr_valid
                .map(|v| crate::timefmt::fmt_date_clock(v, self.active_tz()))
                .unwrap_or_else(|| "loading…".to_string());
            let text = format!(
                "⚠ FORECAST +{}h — HRRR MODEL, NOT OBSERVED — valid {}",
                self.hrrr_fcst_hour, valid
            );
            let font = egui::FontId::proportional(13.0);
            let galley = painter.layout_no_wrap(text.clone(), font.clone(), egui::Color32::BLACK);
            let pad = egui::vec2(10.0, 4.0);
            let center = egui::pos2(prect.center().x, prect.top() + 16.0);
            let rect = egui::Rect::from_center_size(center, galley.size() + pad * 2.0);
            painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(255, 170, 60));
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                &text,
                font,
                egui::Color32::BLACK,
            );
        }

        // Placefile labels/icons.
        for label in placefile_labels {
            // An anchored label is placed by projecting its object's anchor and then stepping the
            // stated pixels from it (y up), so it holds its offset as the map zooms.
            let (base, off) = match label.anchor {
                Some(a) => (a, egui::vec2(label.pos[0] as f32, -label.pos[1] as f32)),
                None => (label.pos, egui::Vec2::ZERO),
            };
            let w = crate::render::mercator::lonlat_to_world(base[0], base[1]);
            let (sx, sy) = cam.world_to_screen(w, vp);
            let p = egui::pos2(prect.left() + sx, prect.top() + sy) + off;
            if !prect.contains(p) {
                continue;
            }
            let mut hit_size = egui::vec2(16.0, 16.0);
            match &label.kind {
                PlaceLabelKind::Text(text) => {
                    painter.text(
                        p,
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(12.0),
                        label.color,
                    );
                }
                PlaceLabelKind::Marker => {
                    painter.circle_stroke(p, 5.0, egui::Stroke::new(1.5, label.color));
                    painter.circle_filled(p, 1.5, label.color);
                }
                PlaceLabelKind::Sprite {
                    tex,
                    uv,
                    size,
                    hot,
                    angle,
                } => {
                    draw_sprite(&painter, *tex, *uv, p, *size, *hot, *angle, label.color);
                    hit_size = *size;
                }
            }
            if !label.hover.is_empty() {
                let hit = egui::Rect::from_center_size(p, hit_size);
                if map_hover.is_some_and(|hp| hit.contains(hp)) {
                    response.clone().show_tooltip_text(&label.hover);
                }
            }
        }

        // The difference layer reads as "they disagree here" and nothing more without a number,
        // so the cursor samples the grid it was drawn from.
        if show_probe_tooltip && view
            .fields_on
            .contains(&crate::render::FieldLayer::ModelDiff)
        {
            if let (Some(grid), Some(hp)) = (self.diff_grid.as_ref(), map_hover) {
                let w = cam.screen_to_world((hp.x - prect.left(), hp.y - prect.top()), vp);
                let (lon, lat) = crate::render::mercator::world_to_lonlat(w.0, w.1);
                if let Some(v) = grid.sample_bilinear(lon, lat) {
                    let f = self.diff_field;
                    let v = v * f.input_scale();
                    let (a, b) = f.pair();
                    response.clone().show_tooltip_text(format!(
                        "{}: {v:+.1} {} ({a} \u{2212} {b})",
                        f.label(),
                        f.units()
                    ));
                }
            }
        } else if let Some(hp) = map_hover.filter(|_| show_probe_tooltip) {
            // Sample the same native values the inspector exposes. The GPU texture may be
            // decimated or palette-indexed for display, so reading it back would be scientifically
            // wrong even when it looks identical.
            let field = self.top_measurement_field(idx).map(|(_, state)| state);
            if let Some(status) = field.and_then(FieldState::measurement_status) {
                response.clone().show_tooltip_text(status);
            } else if let Some(frame) = field.and_then(|state| state.frame.as_ref()) {
                let w = cam.screen_to_world((hp.x - prect.left(), hp.y - prect.top()), vp);
                let (lon, lat) = crate::render::mercator::world_to_lonlat(w.0, w.1);
                let sample = frame.sample(lon, lat);
                if let Some(value) = sample.value {
                    let display = self.settings.field_display_value(frame.descriptor, value);
                    response.clone().show_tooltip_text(format!(
                        "{}: {:.1} {}\nValid {} · {:?}",
                        frame.descriptor.short_name,
                        display.value,
                        display.units,
                        sample.valid_time.format("%Y-%m-%d %H:%M UTC"),
                        sample.method
                    ));
                }
            } else if let Some(probe) = &radar_probe {
                response.clone().show_tooltip_text(probe);
            }
        }

        // Beam-vs-terrain blockage shading, under the reference annotations. The raster covers a
        // world-space rect, which maps linearly to screen, so it is one stretched image — and while
        // a rebuild is in flight the previous rect keeps it registered to the ground.
        if self.show_blockage {
            if let Some((_, tex, world)) = &self.blockage_tex {
                if cam.globe || cam.pitch_deg != 0.0 || cam.bearing_deg != 0.0 {
                    crate::geo::paint_image(&painter, &cam, prect, tex.id(), *world);
                } else {
                let a = cam.world_to_screen((world[0], world[1]), vp);
                let b = cam.world_to_screen((world[2], world[3]), vp);
                let rect = egui::Rect::from_two_pos(
                    egui::pos2(prect.left() + a.0, prect.top() + a.1),
                    egui::pos2(prect.left() + b.0, prect.top() + b.1),
                );
                painter.image(
                    tex.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                }
            }
        }

        // Fixed distance reference and the actual loaded-scan edge have separate switches.
        let mut scan_boundary_site = None;
        if view.show_radar && (self.show_range_rings || self.show_scan_boundary) {
            if let Some(site) = view.displayed_station().or(view.site.as_deref()).and_then(wxdata::sites::site_by_id) {
                let origin = [site.longitude as f64, site.latitude as f64];
                let col = egui::Color32::from_gray(150).gamma_multiply(0.55);
                let to_screen = |lon: f64, lat: f64| {
                    let w = crate::render::mercator::lonlat_to_world(lon, lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    egui::pos2(prect.left() + sx, prect.top() + sy)
                };
                if self.show_range_rings {
                    for km in [50.0, 100.0, 150.0, 200.0] {
                        let pts: Vec<_> = (0..=72).map(|i| crate::geo::destination_point(origin, i as f64 * 5.0, km)).collect();
                        crate::geo::paint_path(&painter, &cam, prect, &pts, egui::Stroke::new(1.0, col));
                        if cam.zoom >= 6.0 {
                            let top = crate::geo::destination_point(origin, 0.0, km);
                            painter.text(
                                to_screen(top[0], top[1]),
                                egui::Align2::CENTER_BOTTOM,
                                format!("{km:.0} km"),
                                egui::FontId::proportional(10.0),
                                col,
                            );
                        }
                    }
                    for az in (0..360).step_by(45) {
                        let far = crate::geo::destination_point(origin, az as f64, 200.0);
                        crate::geo::paint_path(&painter, &cam, prect, &[origin, far], egui::Stroke::new(0.6, col.gamma_multiply(0.7)));
                    }
                }
                if self.show_scan_boundary {
                    if let Some(source_extent) = view.volume.as_ref().and_then(|volume| {
                        wxdata::level2::display_extent_km(
                            &volume.scan,
                            view.moment,
                            view.tilt,
                            view.selected_cut_ms(),
                        )
                    }) {
                        let clipped = !self.settings.full_coverage_radar
                            && wxdata::sites::is_nexrad(site.id);
                        let extent = if clipped { source_extent.min(230.0) } else { source_extent };
                        let boundary: Vec<_> = (0..=120)
                            .map(|i| crate::geo::destination_point(origin, i as f64 * 3.0, extent))
                            .collect();
                        for stroke in radar_ring_strokes() {
                            crate::geo::paint_path(&painter, &cam, prect, &boundary, stroke);
                        }
                        scan_boundary_site = Some(site.id);
                        if cam.zoom >= 5.0 {
                            let top = crate::geo::destination_point(origin, 0.0, extent);
                            painter.text(
                                to_screen(top[0], top[1]),
                                egui::Align2::CENTER_BOTTOM,
                                format!("Display extent {:.0} km", extent),
                                egui::FontId::proportional(11.0),
                                egui::Color32::from_rgb(163, 210, 236),
                            );
                        }
                    }
                }
            }
        }

        if view.timeline.alignment_target.is_some() && !analysis {
            let acceptable = view.alignment_acceptable(self.settings.linked_time_limit_seconds);
            let frame = view.presented_time();
            let expected = view.timeline.alignment_target;
            let synced = acceptable && self.station_measurement_is_painted(idx);
            let offset = frame.zip(expected).map_or_else(|| "Awaiting matching scan".into(), |(time, target)| {
                let ms = (time - target).num_milliseconds();
                if synced { format!("Linked scan offset {:+.3}s", ms as f64 / 1000.0) } else {
                    format!("Out of sync · scan {}", crate::timefmt::fmt_clock(time, self.active_tz(), false))
                }
            });
            painter.text(prect.left_top() + egui::vec2(12.0, 54.0), egui::Align2::LEFT_TOP, offset,
                egui::FontId::proportional(12.0), if synced { egui::Color32::WHITE } else { egui::Color32::from_rgb(255, 186, 86) });
        }
        if self.show_scan_progress && view.show_radar {
            if let Some((volume, start)) = view.volume.as_ref().and_then(|volume| {
                volume.live_status.as_ref()
                    .filter(|status| status.stream_active)
                    .and_then(|status| Some((volume, status.volume_start_ms?)))
            }) {
                if let (Some(site), Some(ages)) = (
                    volume.scan.site(),
                    level2::azimuth_age(&volume.scan, view.moment, view.tilt, start),
                ) {
                    let world = crate::render::mercator::lonlat_to_world(
                        site.longitude() as f64,
                        site.latitude() as f64,
                    );
                    let (x, y) = cam.world_to_screen(world, vp);
                    paint_scan_progress(&painter, egui::pos2(prect.left() + x, prect.top() + y), &ages);
                }
            }
        }

        let source = view.painted_frame_details().and_then(|frame| frame["site"].as_str())
            .or_else(|| view.displayed_station());
        if LIGHTWEIGHT_VIEWER && view.show_radar && view.custom_product.is_none() && view.presented_time().is_some() {
            if let Some(site) = source.filter(|_| view.moment == Moment::Velocity).and_then(wxdata::sites::site_by_id) {
                use crate::render::mercator::{lonlat_to_world, world_to_lonlat};
                let dest = [site.longitude as f64, site.latitude as f64];
                let (x,y) = cam.world_to_screen(lonlat_to_world(dest[0],dest[1]),vp);
                let position = prect.min + egui::vec2(x,y);
                let accent = egui::Color32::from_rgb(111,243,224);
                let mut safe = prect.shrink2(egui::vec2(48.,40.));
                safe.min.y += if analysis { 42. } else { 74. };
                safe.max.y -= if analysis { 4. } else { 42. };
                if prect.shrink(16.).contains(position) {
                    painter.circle_stroke(position,18.,egui::Stroke::new(4.,egui::Color32::BLACK));
                    painter.circle_stroke(position,18.,egui::Stroke::new(2.,accent));
                }
                if (!safe.contains(position) || !self.show_radar_sites) && safe.is_positive() {
                    let (lon,lat) = world_to_lonlat(cam.center.0,cam.center.1);
                    let from = self.analysis_pin.filter(|_| analysis).unwrap_or([lon,lat]);
                    let (_,bearing) = crate::geo::great_circle(from,dest);
                    let (dx,dy) = cam.heading_on_screen(lonlat_to_world(from[0],from[1]),bearing,vp);
                    let dir = egui::vec2(dx,dy);
                    let reach = (safe.width()/dx.abs().max(0.001)).min(safe.height()/dy.abs().max(0.001))*0.5;
                    let center = safe.center() + dir*reach;
                    if center.is_finite() {
                        let rect = egui::Rect::from_center_size(center,egui::vec2(80.,28.));
                        painter.rect_filled(rect,8,egui::Color32::from_rgb(10,28,39));
                        painter.rect_stroke(rect,8,egui::Stroke::new(1.,accent),egui::StrokeKind::Inside);
                        painter.arrow(center-egui::vec2(23.,0.)-dir*8.,dir*16.,egui::Stroke::new(2.,accent));
                        painter.text(center+egui::vec2(11.,0.),egui::Align2::CENTER_CENTER,site.id,egui::FontId::proportional(13.),egui::Color32::WHITE);
                    }
                }
            }
        }

        // Radar lens: spaced bright pins keep visible networks legible and clickable.
        if self.show_radar_sites {
            let status_now = Utc::now();
            let current = source.or(view.site.as_deref());
            let hovered = map_hover.and_then(|pos| {
                sites_in_world().iter().filter_map(|(s, w)| {
                    if !self.settings.radar_site_marker_visible(wxdata::sites::network(s.id)) { return None; }
                    let (x, y) = cam.world_to_screen(*w, vp);
                    let d = pos.distance_sq(egui::pos2(prect.left() + x, prect.top() + y));
                    (d <= 16.0 * 16.0).then_some((s.id, d))
                }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id)
            });
            let focus = hovered.or(current);
            // At continental scale a full set of masts can hide whole cities.
            // Keep the same hit areas, and omit the cell ranking pass for uniform dots.
            let distant = LIGHTWEIGHT_VIEWER && cam.zoom < 6.0;
            let spacing = 110.0;
            let mut cells = std::collections::HashMap::new();
            let ranked_sites = if distant { &[][..] } else { sites_in_world() };
            for (s, w) in ranked_sites {
                if !self.settings.radar_site_marker_visible(wxdata::sites::network(s.id)) { continue; }
                if !s.id.starts_with('K') || !(-126.0..-66.0).contains(&s.longitude)
                    || !(24.0..50.0).contains(&s.latitude) { continue; }
                let (sx, sy) = cam.world_to_screen(*w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) { continue; }
                let cell = ((sx / spacing).floor() as i32, (sy / spacing).floor() as i32);
                let center = egui::pos2((cell.0 as f32 + 0.5) * spacing, (cell.1 as f32 + 0.5) * spacing);
                let score = center.distance_sq(egui::pos2(sx, sy));
                let entry = cells.entry(cell).or_insert((s.id, score));
                if score < entry.1 { *entry = (s.id, score); }
            }
            let strong: std::collections::HashSet<&str> = cells.values().map(|(id, _)| *id).collect();
            for (s, w) in sites_in_world() {
                if !self.settings.radar_site_marker_visible(wxdata::sites::network(s.id)) { continue; }
                let (sx, sy) = cam.world_to_screen(*w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                if !prect.contains(p) { continue; }
                let selected = current == Some(s.id);
                let focused = focus == Some(s.id);
                let bright = selected || focused || strong.contains(s.id);
                // TDWR sites are omitted from the wide-area NEXRAD spacing pass above. At a
                // city-scale zoom, do not leave their opt-in map layer as almost invisible dots.
                let tdwr = wxdata::sites::network(s.id) == wxdata::sites::Network::Tdwr;
                let prominent = bright || (tdwr && cam.zoom >= 8.0);
                let availability = self.radar_site_status.as_ref().map_or(
                    wxdata::radar_status::Availability::Unknown,
                    |report| report.availability(s.id, status_now),
                );
                let color = match availability {
                    wxdata::radar_status::Availability::Delayed => egui::Color32::from_rgb(226, 170, 42),
                    wxdata::radar_status::Availability::Stale => egui::Color32::from_rgb(218, 99, 49),
                    wxdata::radar_status::Availability::NotOperating => egui::Color32::from_rgb(211, 65, 75),
                    _ if tdwr && !selected => egui::Color32::from_rgb(20, 149, 178),
                    _ if focused => egui::Color32::from_rgb(121, 198, 252),
                    _ => egui::Color32::from_rgb(31, 108, 212),
                };
                if LIGHTWEIGHT_VIEWER {
                    if !selected && !focused && weather_bounds.iter().any(|rect| rect.expand(if distant { 3. } else { 9. }).contains(p)) { continue; }
                    if distant && !selected && !focused {
                        let degraded = site_marker::degraded(availability);
                        let dot = if degraded { color } else { egui::Color32::from_rgb(170, 186, 192) };
                        painter.circle(p, if degraded { 3.0 } else { 2.3 }, dot,
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(11, 16, 23)));
                        continue;
                    }
                    if selected {
                        self.settings.site_marker.paint(&painter, p, prect, s.id,
                            site_marker::degraded(availability).then_some(color), scan_boundary_site != Some(s.id));
                    } else {
                        site_marker::paint_mast(&painter, p, prominent, availability, color);
                        if focused {
                            crate::settings::SiteMarker::Diamond.badge(&painter, p, prect, s.id);
                        }
                    }
                    continue;
                }
                if focused {
                    let target = radar_site_pill(p, prect, selected);
                    paint_radar_site_focus(&painter, p, s.id, target, color, scan_boundary_site != Some(s.id));
                    continue;
                }
                painter.circle_filled(p, if prominent { 5.4 } else { 2.4 },
                    if prominent { color }
                    else { color.gamma_multiply(0.55) });
                if prominent {
                    painter.circle_stroke(p, 5.4, egui::Stroke::new(1.4, color.gamma_multiply(0.85)));
                    painter.circle_filled(p, 1.5, egui::Color32::WHITE);
                }
            }
        }

        self.paint_saved_places(&painter, &cam, prect, idx, &weather_bounds);

        // You, and anyone sharing their position with you. Drawn after the saved markers so a
        // moving dot is never hidden under a static one.
        let me = self.chase_pos.filter(|&(lon, lat)| {
            !LIGHTWEIGHT_VIEWER || !self.settings.markers.iter().any(|m| (m.lon, m.lat) == (lon, lat))
        }).map(|(lon, lat)| crate::share::Peer {
            id: String::new(),
            name: "You".to_string(),
            lon,
            lat,
            ts: crate::share::now(),
            video_url: self.settings.share_video_url.clone(),
        });
        for (p, is_me) in me
            .iter()
            .map(|p| (p, true))
            .chain(self.peers.values().map(|p| (p, false)))
        {
            let w = crate::render::mercator::lonlat_to_world(p.lon, p.lat);
            let (sx, sy) = cam.world_to_screen(w, vp);
            let pt = egui::pos2(prect.left() + sx, prect.top() + sy);
            if !prect.contains(pt) {
                continue;
            }
            // You are blue (the convention every map app trained people on); peers are amber, and
            // fade as their fix ages so a frozen dot looks frozen.
            let col = if is_me {
                egui::Color32::from_rgb(60, 140, 255)
            } else {
                let age = (crate::share::now() - p.ts).clamp(0, crate::share::STALE_SECS) as f32;
                let a = 255.0 - 155.0 * (age / crate::share::STALE_SECS as f32);
                egui::Color32::from_rgba_unmultiplied(255, 180, 60, a as u8)
            };
            painter.circle_filled(
                pt,
                9.0,
                egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 45),
            );
            painter.circle_filled(pt, 5.0, col);
            painter.circle_stroke(pt, 5.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            let label = if is_me {
                p.name.clone()
            } else {
                let mins = (crate::share::now() - p.ts) / 60;
                if mins > 0 {
                    format!("{} ({mins}m)", p.name)
                } else {
                    p.name.clone()
                }
            };
            painter.text(
                pt + egui::vec2(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(12.0),
                col,
            );
        }

        if idx == self.active && self.compass.active && !radar_only {
            self.paint_compass(&painter, &cam, prect);
        }
        // Road alternatives, with the provider's preferred route emphasized. This is a route
        // display only; weather exposure is drawn independently and never labels a route safe.
        for (index, route) in self.routes.iter().enumerate().rev() {
            let color = if index == 0 {
                crate::theme::accent(self.settings.theme)
            } else {
                egui::Color32::from_rgba_unmultiplied(180, 190, 205, 155)
            };
            crate::geo::paint_path(&painter, &cam, prect, &route.points, egui::Stroke::new(if index == 0 { 4.0 } else { 2.0 }, color));
        }
        for (index, [lon, lat]) in self.route_waypoints.iter().enumerate() {
            let world = crate::render::mercator::lonlat_to_world(*lon, *lat);
            let (x, y) = cam.world_to_screen(world, vp);
            let point = egui::pos2(prect.left() + x, prect.top() + y);
            painter.circle_filled(point, 6.0, crate::theme::accent(self.settings.theme));
            painter.text(
                point,
                egui::Align2::CENTER_CENTER,
                (index + 1).to_string(),
                egui::FontId::proportional(9.0),
                egui::Color32::WHITE,
            );
        }
        if let Some((_, analysis)) = self.route_storm_analysis() {
            if let Some(crossing) = analysis.intersection {
                let world = crate::render::mercator::lonlat_to_world(
                    crossing.point[0],
                    crossing.point[1],
                );
                let (x, y) = cam.world_to_screen(world, vp);
                let point = egui::pos2(prect.left() + x, prect.top() + y);
                let color = egui::Color32::from_rgb(255, 185, 70);
                painter.circle_filled(point, 8.0, egui::Color32::from_black_alpha(190));
                painter.line_segment(
                    [point + egui::vec2(-6.0, -6.0), point + egui::vec2(6.0, 6.0)],
                    egui::Stroke::new(2.0, color),
                );
                painter.line_segment(
                    [point + egui::vec2(-6.0, 6.0), point + egui::vec2(6.0, -6.0)],
                    egui::Stroke::new(2.0, color),
                );
            }
        }

        // Freehand annotation strokes. Painted with the rest of the tool graphics so they sit
        // above every overlay, and drawn in OBS mode too — circling a storm on a stream is the
        // whole point of the tool.
        self.paint_identified_point(idx, &painter, &cam, prect);
        if LIGHTWEIGHT_VIEWER && !radar_only {
            self.paint_rotation_tracks(idx, &painter, &cam, prect);
        }
        for (i, st) in self.strokes.iter().enumerate() {
            if st.points.len() < 2 {
                continue;
            }
            let color = self.map_tools.ink(i, st.color);
            let stroke = egui::Stroke::new(st.width, color);
            // Join the two wings at the arrow tip without a 180° miter on the shaft.
            if st.points.len() == 5 && st.points[1] == st.points[3] {
                crate::geo::paint_path(&painter, &cam, prect, &st.points[..2], stroke);
                crate::geo::paint_path(&painter, &cam, prect, &st.points[2..], stroke);
            } else {
                crate::geo::paint_path(&painter, &cam, prect, &st.points, stroke);
            }
        }

        // Saved watch zones, plus the one being clicked out right now.
        {
            let screen = |ll: [f64; 2]| {
                let lon = overlay::longitude_near(ll[0], cam.center.0 * 360.0 - 180.0);
                let w = crate::render::mercator::lonlat_to_world(lon, ll[1]);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            let zone_col = egui::Color32::from_rgb(120, 200, 255);
            for z in &self.settings.alert_polygons {
                if z.ring.len() < 3 {
                    continue;
                }
                for pts in crate::geo::project_ring(&cam, prect, &z.ring) {
                    let first = pts[0];
                    painter.add(egui::Shape::convex_polygon(
                        pts,
                        egui::Color32::from_rgba_unmultiplied(120, 200, 255, 26),
                        egui::Stroke::new(1.5, zone_col),
                    ));
                    painter.text(
                        first + egui::vec2(4.0, -4.0),
                        egui::Align2::LEFT_BOTTOM,
                        &z.name,
                        egui::FontId::proportional(11.0),
                        zone_col,
                    );
                }
            }
            if !self.zone_pts.is_empty() {
                let pts: Vec<egui::Pos2> = self.zone_pts.iter().map(|&p| screen(p)).collect();
                for p in &pts {
                    painter.circle_filled(*p, 3.0, zone_col);
                }
                if pts.len() >= 2 {
                    // Closing edge dashed in, so the shape being made is obvious before it is.
                    let mut ring = self.zone_pts.clone();
                    ring.push(ring[0]);
                    crate::geo::paint_path(&painter, &cam, prect, &ring, egui::Stroke::new(1.5, zone_col));
                }
            }
        }

        // Chase breadcrumbs: where this session has been, under everything else on the map.
        if self.settings.chase_log && self.chase_track.points.len() > 1 {
            let col = egui::Color32::from_rgb(255, 170, 60);
            let pts: Vec<egui::Pos2> = self
                .chase_track
                .points
                .iter()
                .map(|f| {
                    let w = crate::render::mercator::lonlat_to_world(f.lon, f.lat);
                    let (sx, sy) = cam.world_to_screen(w, vp);
                    egui::pos2(prect.left() + sx, prect.top() + sy)
                })
                .collect();
            let locations: Vec<_> = self.chase_track.points.iter().map(|f| [f.lon, f.lat]).collect();
            crate::geo::paint_path(&painter, &cam, prect, &locations, egui::Stroke::new(2.0, col));
            for (idx, label) in &self.chase_track.waypoints {
                if let Some(p) = pts.get(*idx) {
                    painter.circle_filled(*p, 4.0, col);
                    painter.text(
                        *p + egui::vec2(6.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(11.0),
                        col,
                    );
                }
            }
        }

        self.paint_velocity_pins(idx, cam, prect, &painter);
        let inspect = self.interface_pin_enabled() && !radar_only;
        if profiling || (!phone && inspect && self.analysis_pin.is_none() && self.settings.layout != crate::workspace_style::Layout::Sweep) {
            lean_chrome::analysis::reticle(&painter, prect.center(), false);
        }

        // A linked geographic probe is projected independently in every pane. This remains at
        // the same lon/lat even when the panes use different cameras or radar sites.
        if let Some(ll) = self.linked_probe.filter(|_| self.views.len() > 1 || inspect) {
            let w = crate::render::mercator::lonlat_to_world(ll[0], ll[1]);
            let (sx, sy) = cam.world_to_screen(w, vp);
            let p = egui::pos2(prect.left() + sx, prect.top() + sy);
            if (analysis || inspect) && prect.contains(p) {
                lean_chrome::analysis::reticle(&painter, p, self.analysis_pin.is_some());
            } else if prect.contains(p) {
                let col = crate::theme::accent(self.settings.theme);
                painter.line_segment(
                    [p - egui::vec2(7.0, 0.0), p + egui::vec2(7.0, 0.0)],
                    egui::Stroke::new(1.5, col),
                );
                painter.line_segment(
                    [p - egui::vec2(0.0, 7.0), p + egui::vec2(0.0, 7.0)],
                    egui::Stroke::new(1.5, col),
                );
                if let Some(label) = &linked_probe_value {
                    let at = p + egui::vec2(9.0, 9.0);
                    painter.text(
                        at + egui::vec2(1.0, 1.0),
                        egui::Align2::LEFT_TOP,
                        label,
                        egui::FontId::proportional(11.0),
                        egui::Color32::BLACK,
                    );
                    painter.text(
                        at,
                        egui::Align2::LEFT_TOP,
                        label,
                        egui::FontId::proportional(11.0),
                        egui::Color32::WHITE,
                    );
                }
            }
        }

        if LIGHTWEIGHT_VIEWER && self.map_tools.is_open() && map_input && !self.gesture_live {
            if let Some(pos) = map_hover.filter(|_| !ctx.input(|i| i.any_touches())) {
                self.preview_map_tool(&painter, &cam, prect, pos);
            }
        }

        // User-defined storm motion. This is a geometric estimate, not an official forecast.
        if let Some(origin) = self.manual_storm_track.origin {
            let track = &self.manual_storm_track;
            let col = egui::Color32::from_rgb(78, 198, 245);
            let screen = |ll: [f64; 2]| {
                let world = crate::render::mercator::lonlat_to_world(ll[0], ll[1]);
                let (x, y) = cam.world_to_screen(world, vp);
                egui::pos2(prect.left() + x, prect.top() + y)
            };
            painter.circle_filled(screen(origin), 5.0, col);
            if track.endpoint_set {
                let horizon = track.horizon_min;
                let end = track.point_at(horizon).unwrap();
                let distance_km = track.speed_kt * 1.852 * horizon as f64 / 60.0;
                let left = crate::geo::destination_point(origin, track.bearing_deg - track.cone_half_angle_deg, distance_km);
                let right = crate::geo::destination_point(origin, track.bearing_deg + track.cone_half_angle_deg, distance_km);
                painter.add(egui::Shape::convex_polygon(
                    vec![screen(origin), screen(left), screen(right)],
                    col.gamma_multiply(0.12),
                    egui::Stroke::new(1.25, col.gamma_multiply(0.75)),
                ));
                crate::geo::paint_path(&painter, &cam, prect, &[origin, end], egui::Stroke::new(2.0, col));
                for minute in (15..=horizon).step_by(15) {
                    if let Some(point) = track.point_at(minute) {
                        let p = screen(point);
                        painter.circle_filled(p, 3.5, col);
                        let (offset, align) = if minute / 15 % 2 == 0 {
                            (egui::vec2(5.0, 5.0), egui::Align2::LEFT_TOP)
                        } else {
                            (egui::vec2(5.0, -4.0), egui::Align2::LEFT_BOTTOM)
                        };
                        painter.text(p + offset, align,
                            format!("+{minute}m"), egui::FontId::proportional(11.0), col);
                    }
                }
            }
        }

        // Measure tool.
        if !self.measure.is_empty() {
            let col = egui::Color32::from_rgb(255, 210, 80);
            let screen = |ll: [f64; 2]| {
                let w = crate::render::mercator::lonlat_to_world(ll[0], ll[1]);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            for &pt in &self.measure {
                painter.circle_filled(screen(pt), 3.5, col);
            }
            if self.measure.len() == 2 {
                let (a, b) = (screen(self.measure[0]), screen(self.measure[1]));
                crate::geo::paint_path(&painter, &cam, prect, &self.measure, egui::Stroke::new(2.0, col));
                let (km, brg) = crate::geo::great_circle(self.measure[0], self.measure[1]);
                let mut txt = format!(
                    "{}  @ {brg:.0}°",
                    crate::geo::fmt_distance(km, self.metric_in(idx), 1)
                );
                // How high the beam is over the far end of the line. The number that decides
                // whether "there's nothing on radar there" means the storm is weak or means the
                // scan is looking over its head, and until now it lived only in the cross-section.
                if let Some(beam) = self.beam_coverage(idx, self.measure[1]) {
                    let feet = |km: f64| km * 3280.84;
                    txt.push_str(&format!(
                        "  ·  beam {:.0} ft ({:.0}–{:.0})",
                        feet(beam.center_km_agl),
                        feet(beam.bottom_km_agl),
                        feet(beam.top_km_agl),
                    ));
                    if let Some((site, neighbor)) = self
                        .best_neighbor_coverage(idx, self.measure[1])
                        .filter(|(_, neighbor)| neighbor.center_km_agl < beam.center_km_agl)
                    {
                        txt.push_str(&format!(
                            "  ·  {site} 0.5° {:.0} ft",
                            feet(neighbor.center_km_agl)
                        ));
                    }
                }
                let mid = a + (b - a) * 0.5;
                painter.text(
                    mid + egui::vec2(0.0, -10.0),
                    egui::Align2::CENTER_BOTTOM,
                    txt,
                    egui::FontId::proportional(12.0),
                    col,
                );
            }
        }

        if !self.region_points.is_empty() {
            let col = egui::Color32::from_rgb(80, 220, 190);
            let screen = |ll: [f64; 2]| {
                let world = crate::render::mercator::lonlat_to_world(ll[0], ll[1]);
                let (x, y) = cam.world_to_screen(world, vp);
                egui::pos2(prect.left() + x, prect.top() + y)
            };
            for &point in &self.region_points {
                painter.circle_filled(screen(point), 3.5, col);
            }
            if self.region_points.len() == 2 {
                let rect = egui::Rect::from_two_pos(
                    screen(self.region_points[0]),
                    screen(self.region_points[1]),
                );
                painter.rect_filled(rect, 0.0, col.gamma_multiply(0.08));
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.5, col),
                    egui::StrokeKind::Middle,
                );
                let mut text = if let Some(status) = self.region_measurement_status() {
                    status.to_owned()
                } else { self.region_analysis.as_ref().map_or_else(
                    || self.radar_scatter.as_ref().map_or_else(
                        || "No native values in box".to_string(),
                        |pairs| format!(
                            "{} vs {} · {} native gates · r {:.3} · y={:.3}x{:+.3}",
                            pairs.x.short_name(),
                            pairs.y.short_name(),
                            pairs.points.len(),
                            pairs.pearson_r,
                            pairs.slope,
                            pairs.intercept,
                        ),
                    ),
                    |analysis| {
                        let stats = &analysis.stats;
                        let mut text = format!(
                            "{} · {} cells · mean {:.2} {} · min {:.2} · max {:.2} · σ {:.2}\n{}",
                            analysis.product,
                            stats.count,
                            stats.mean,
                            analysis.units,
                            stats.min,
                            stats.max,
                            stats.std_dev,
                            histogram_text(&stats.histogram),
                        );
                        if let Some(pair) = &analysis.correlation {
                            use std::fmt::Write;
                            let _ = write!(
                                text,
                                "\n{} vs {} · n {} · r {:.3} · y={:.3}x{:+.3} {}",
                                analysis.product,
                                pair.product,
                                pair.stats.count,
                                pair.stats.pearson_r,
                                pair.stats.slope,
                                pair.stats.intercept,
                                pair.units,
                            );
                        }
                        text
                    },
                ) };
                if let Some(series) = &self.radar_time_series {
                    use std::fmt::Write;
                    let _ = write!(
                        text,
                        "\n{} time series · {} cached native frames · {:.4}, {:.4}",
                        series.moment.short_name(),
                        series.samples.len(),
                        series.lat,
                        series.lon,
                    );
                }
                painter.text(
                    rect.center_top() + egui::vec2(0.0, -8.0),
                    egui::Align2::CENTER_BOTTOM,
                    text,
                    egui::FontId::proportional(11.0),
                    col,
                );
                if let Some(pairs) = &self.radar_scatter {
                    draw_scatterplot(&painter, rect.center_bottom() + egui::vec2(0.0, 8.0), pairs);
                }
                if let Some(series) = &self.radar_time_series {
                    draw_time_series(&painter, rect.right_top() + egui::vec2(8.0, 0.0), series);
                }
            }
        }

        // Cross-section endpoints + line (cyan, distinct from the yellow measure tool).
        if !radar_only && !self.xsection_pts.is_empty() {
            let col = egui::Color32::from_rgb(90, 220, 255);
            let screen = |ll: [f64; 2]| {
                let w = crate::render::mercator::lonlat_to_world(ll[0], ll[1]);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            for &pt in &self.xsection_pts {
                painter.circle_filled(screen(pt), 3.5, col);
            }
            if self.xsection_pts.len() == 2 {
                let (a, b) = (screen(self.xsection_pts[0]), screen(self.xsection_pts[1]));
                painter.line_segment([a, b], egui::Stroke::new(2.0, col));
                painter.text(
                    a,
                    egui::Align2::RIGHT_BOTTOM,
                    "A",
                    egui::FontId::proportional(12.0),
                    col,
                );
                painter.text(
                    b,
                    egui::Align2::LEFT_BOTTOM,
                    "B",
                    egui::FontId::proportional(12.0),
                    col,
                );
            }
        }

        // Historical tornado tracks from the last climatology query (magnitude-colored segments).
        if self.climo_open && !self.climo_hits.is_empty() {
            let screen = |lon: f64, lat: f64| {
                let w = crate::render::mercator::lonlat_to_world(lon, lat);
                let (sx, sy) = cam.world_to_screen(w, vp);
                egui::pos2(prect.left() + sx, prect.top() + sy)
            };
            for t in &self.climo_hits {
                let col = tornado_mag_color(t.mag);
                let a = screen(t.slon, t.slat);
                let b = screen(t.elon, t.elat);
                if !prect.contains(a) && !prect.contains(b) {
                    continue;
                }
                painter.line_segment([a, b], egui::Stroke::new(2.0, col));
                painter.circle_filled(a, 2.5, col);
            }
            if let Some((lon, lat)) = self.climo_center {
                let c = screen(lon, lat);
                painter.circle_stroke(c, 5.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
        }

        // Android draws radar and field scales in its mobile chrome, but the NOAA forecast scale
        // is a separate source image and still needs its own readable card on every platform.
        let workspace_chrome = self.settings.radar_workspace && !chrome::compact(ctx);
        let mut field_status_y = if workspace_chrome { 84.0 } else { 12.0 };
        // The phone header's station and source rows occupy the first ~150 px of the map.
        let mut y = if native_srm { 36.0 } else if chrome::compact(ctx) { 160.0 } else if workspace_chrome { 84.0 } else { 48.0 };
        if phone_compare {
            y = lean_chrome::analysis::phone_header_rect(prect).bottom() - prect.top() + 4.;
            field_status_y = y + if view.show_legend { 65. } else { 10. };
        } else if analysis {
            y = lean_chrome::analysis::HEADER_HEIGHT + if native_srm || !view.show_radar { 0.0 } else { ui::legend::HORIZONTAL_HEIGHT };
            field_status_y = y + if view.show_legend { 65.0 } else { 10.0 };
        }
        if view.show_legend && (LIGHTWEIGHT_VIEWER || !cfg!(target_os = "android")) {
            // The moment's scale floats over this pane's right edge (no panel, no card) so the map
            // keeps the pixels; the field/wind ramps still need their cards.
            if show_scale {
                let (df, dl) = display_units(view.moment, &self.settings);
                let draw_scale = if LIGHTWEIGHT_VIEWER || (self.settings.radar_workspace && !chrome::compact(ctx)) { ui::legend::draw_horizontal } else { ui::legend::draw_vertical };
                let scale_rect = if let Some(strip) = bottom_scale {
                    // Keep the top panel's legend clear of the floating swap control,
                    // including after a user has reversed the two panes.
                    if self.pane_bounds.len() == 2 && self.pane_bounds[1 - idx].top() > prect.bottom() {
                        painter.rect_filled(strip, 0., egui::Color32::from_rgb(16, 23, 30));
                        strip.with_max_x(strip.right() - 62.)
                    } else {
                        strip
                    }
                } else if analysis {
                    prect.intersect(ui.clip_rect()).translate(egui::vec2(0., lean_chrome::analysis::HEADER_HEIGHT))
                } else {
                    prect
                };
                draw_scale(
                    &painter,
                    scale_rect,
                    view.moment,
                    &view.appearance.table(&self.palettes, view.moment, self.settings.theme),
                    (view.active_threshold(), view.appearance.upper_bounds[view.moment.index()].filter(|_| view.custom_product.is_none())),
                    (df, dl),
                );
            }
            // The field cards stack down the pane's top-left corner, which in the full-overlay
            // chrome is where the search pill floats — the first card was drawn half under it.
            // Every pane ducks by the same amount rather than only the top row: in a 2x2 grid the
            // lower cards then sit a little further from their pane's edge, which nobody notices,
            // and the alternative is a rect comparison that has to know about window insets.
            // Whichever gridded layer the user actually sees on top — the last enabled one in
            // paint order — gets its scale keyed underneath. Without this, MESH/QPE/VIL and the
            // categorical classifications were unlabeled color.
            if let Some(top) = self.settings.ordered_fields()
                .rev()
                .find(|l| !radar_only && !radar_hidden && view.fields_on.contains(l) && self.field_aligned(idx, *l))
            {
                y += if top == crate::render::FieldLayer::ModelDiff {
                    ui::legend::draw_diff(&painter, prect, self.diff_field, y)
                } else {
                    ui::legend::draw_field(&painter, prect, top, y, &self.settings)
                };
            }
            // Wind particles carry their own scale — it isn't a FieldLayer, so it needs its own
            // call rather than a slot in DRAW_ORDER.
            if self.show_wind && !radar_only && self.wind.is_some() {
                y += ui::legend::draw_ramp_units(&painter, prect, &crate::render::field_ramps::WIND, y, Some(&self.settings));
            }
        }
        if view.show_legend && view.basemap.ndfd_layer().is_some() && satellite_time.is_some() {
            y += self.ndfd_legends.draw(&painter, prect, view.basemap, y);
        }
        if workspace_chrome && !analysis { field_status_y = y + 20.0; }

        if let Some((layer, valid, selected, tolerance, aligned)) =
            self.settings.ordered_fields().rev().find_map(|layer| {
                // The local radar header already shows this layer's clock and retry state.
                if LIGHTWEIGHT_VIEWER && !self.analyst_open && idx == self.active
                    && layer == crate::render::FieldLayer::Mrms {
                    return None;
                }
                (!radar_only && view.fields_on.contains(&layer) && !self.lean_national_active()).then(|| {
                    self.field_time_status(idx, layer).and_then(
                        |(valid, selected, tolerance, aligned)| {
                            (valid != selected || !aligned)
                                .then_some((layer, valid, selected, tolerance, aligned))
                        },
                    )
                })?
            })
        {
            let delta = valid - selected;
            let minutes = delta.num_minutes().unsigned_abs();
            let direction = if delta < chrono::Duration::zero() {
                "older"
            } else {
                "newer"
            };
            let name = layer
                .descriptor()
                .map_or_else(|| layer.slug(), |descriptor| descriptor.short_name);
            let text = if aligned && analysis && !self.link_times
                && lean_modes::live_environment_limit(view, layer).is_some() {
                let source = match layer {
                    crate::render::FieldLayer::Cape | crate::render::FieldLayer::Srh => self.env_model.label(),
                    _ => name,
                };
                format!("{source} · {minutes}m ago")
            } else if aligned {
                format!("{name} · data {minutes}m {direction}")
            } else {
                format!(
                    "{name} hidden · {minutes}m {direction} (limit {}m)",
                    tolerance.num_minutes()
                )
            };
            let color = if aligned {
                egui::Color32::from_rgb(145, 205, 225)
            } else {
                egui::Color32::from_rgb(255, 205, 100)
            };
            let font = egui::FontId::proportional(12.0);
            let galley = painter.layout_no_wrap(text.clone(), font.clone(), color);
            let rect = egui::Rect::from_min_size(
                prect.left_top() + egui::vec2(12.0, field_status_y),
                galley.size() + egui::vec2(16.0, 10.0),
            );
            painter.rect_filled(rect, 6.0, egui::Color32::from_black_alpha(220));
            painter.text(
                rect.left_center() + egui::vec2(8.0, 0.0),
                egui::Align2::LEFT_CENTER,
                text,
                font,
                color,
            );
        }

        // Point forecast: keep the sampled pixel visible against every radar palette. The
        // black edge separates the white reticle from bright echoes; the cobalt core matches
        // the map's selected-state color. Before selection the same halo follows the pointer.
        if idx == self.active {
            let target = if self.forecast_open {
                self.forecast_at.map(|(lon, lat)| {
                    let w = crate::render::mercator::lonlat_to_world(lon, lat);
                    let (x, y) = cam.world_to_screen(w, vp);
                    egui::pos2(prect.left() + x, prect.top() + y)
                })
            } else if self.tool == MapTool::Forecast {
                map_hover
            } else {
                None
            };
            if let Some(p) = target.filter(|p| prect.contains(*p)) {
                let dark = egui::Color32::from_rgb(3, 21, 35);
                let white = egui::Color32::WHITE;
                let blue = egui::Color32::from_rgb(85, 180, 255);
                painter.circle_stroke(p, 33.0, egui::Stroke::new(8.0, dark));
                painter.circle_stroke(p, 33.0, egui::Stroke::new(3.0, white));
                for segment in 0..6 {
                    let start = segment as f32 * std::f32::consts::TAU / 6.0;
                    let arc = (0..=6)
                        .map(|step| {
                            let a = start + step as f32 * std::f32::consts::TAU / 66.0;
                            p + egui::vec2(a.cos(), a.sin()) * 45.0
                        })
                        .collect();
                    painter.add(egui::Shape::line(arc, egui::Stroke::new(2.5, blue)));
                }
                for axis in [egui::vec2(0.0, -1.0), egui::vec2(1.0, 0.0),
                    egui::vec2(0.0, 1.0), egui::vec2(-1.0, 0.0)] {
                    let ends = [p + axis * 39.0, p + axis * 62.0];
                    painter.line_segment(ends, egui::Stroke::new(8.0, dark));
                    painter.line_segment(ends, egui::Stroke::new(3.0, white));
                }
                painter.circle_filled(p, 10.0, dark);
                painter.circle_filled(p, 7.0, egui::Color32::from_rgb(38, 118, 214));
                painter.circle_stroke(p, 7.0, egui::Stroke::new(2.5, white));
                painter.circle_filled(p, 2.0, white);
            }
        }
        self.paint_box_zoom(idx, &painter);
        self.show_storm_inspector(idx, cam, prect, &pane_overlay, &painter);
        if let Some(started) = trace_started.as_ref() {
            crate::map_trace::finish(idx, self.frame_nr, place_label_work, started.elapsed().as_secs_f32() * 1000.0);
        }
    }
}
