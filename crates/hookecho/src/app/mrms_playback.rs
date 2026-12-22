use super::*;

impl HookEchoApp {
    /// The MRMS product the national field loop fetches for `layer`, or `None` for a layer that
    /// has a fetch block of its own (HRRR forecast, the environment suite, the global models,
    /// per-site Level 3 grids).
    ///
    /// Product routing lives beside the MRMS descriptors so the UI does not maintain a second
    /// source-path table. Unmigrated fields have no descriptor and return `None`.
    pub(super) fn mrms_product(&self, layer: crate::render::FieldLayer) -> Option<String> {
        wxdata::mrms::product_for_id(
            layer.descriptor()?.id.0,
            self.settings.lightning_minutes,
            self.hail_minutes,
            self.rotation_minutes,
        )
        .map(str::to_string)
    }

    /// Whether a registry-backed observed field answers the instant this pane is showing.
    /// Unmigrated fields retain their existing behavior until they carry a `DataStamp`.
    pub(super) fn field_aligned(&self, pane: usize, layer: crate::render::FieldLayer) -> bool {
        // The national forecast has its own clock. Never relabel the previous
        // hour's texture while the new grid is being fetched.
        if pane == self.active && self.lean_national_active() {
            if layer == crate::render::FieldLayer::Hrrr {
                return self.national_forecast_ready();
            }
            if layer == crate::render::FieldLayer::Mrms
                && (self.national_timeline.previewing()
                    || self.field_state(pane, layer).is_none_or(|state| state.metadata.is_none()))
            {
                return false;
            }
        }
        if !derived_field_allowed(layer, self.views[pane].timeline.following) {
            return false;
        }
        if layer.is_native_abi() {
            let selection = if self.settings.link_satellite_times { &self.views[self.active] } else { &self.views[pane] };
            if !selection.satellite.follow_radar && selection.satellite.time.is_none() { return false; }
            if self.field_state(pane, layer).is_none_or(|state| state.metadata.is_none()) { return false; }
        }
        if layer.is_l3_grid() && self.pane_fields.get(&(pane, layer)).is_none_or(|state| {
            state.metadata.is_none()
                || state.requested_site.as_deref() != self.views[pane].site.as_deref()
        }) {
            return false;
        }
        self.field_time_status(pane, layer)
            .is_none_or(|(_, _, _, aligned)| aligned)
    }

    pub(super) fn apply_mrms_history_frame(&mut self, layer: crate::render::FieldLayer, at: Option<DateTime<Utc>>,
        generation: u64, frame: MrmsLoopFrame) {
        if !self.views.iter().any(|view| !view.show_radar && view.fields_on.contains(&layer)) {
            return;
        }
        let state = if let Some(index) = self.mrms_loops.iter().position(|state| state.layer == layer) {
            &mut self.mrms_loops[index]
        } else {
            self.mrms_loops.push(MrmsLoop {
                layer, frames: Vec::new(), history_generation: generation, follow_newest_history: true,
                index: 0, playing: false,
                last_step: Instant::now(), paint_token: 0, queued_live: None, queued_live_complete: false,
                requested_at: at, follow_through_archive: false,
                reverse_playback: false, follow_from: None, backward_from: None, error: None,
                loading: false,
            });
            self.mrms_loops.last_mut().unwrap()
        };
        let time = frame.stamp.valid_time;
        if state.requested_at != at || state.follow_from.is_some_and(|from| time <= from)
            || state.backward_from.is_some_and(|from| time >= from)
        {
            return;
        }
        if state.playing && at.is_none() && !state.frames.is_empty() && state.history_generation != generation {
            if state.queued_live.as_ref().is_none_or(|(queued, _)| *queued != generation) {
                state.queued_live = Some((generation, Vec::new()));
                state.queued_live_complete = false;
            }
            let (_, frames) = state.queued_live.as_mut().unwrap();
            if let Err(index) = frames.binary_search_by_key(&time, |item| item.stamp.valid_time) {
                frames.insert(index, frame);
            }
            return;
        }
        if state.history_generation != generation {
            state.queued_live = None;
            state.queued_live_complete = false;
        }
        let selected = state.frames.get(state.index).map(|item| item.stamp.valid_time);
        if state.history_generation != generation {
            state.follow_newest_history = state.index + 1 == state.frames.len() || state.loading;
            state.frames.clear();
            state.history_generation = generation;
        }
        let Err(index) = state.frames.binary_search_by_key(&time, |item| item.stamp.valid_time) else { return; };
        state.frames.insert(index, frame);
        state.index = if state.follow_from.is_some() {
            0
        } else if state.follow_newest_history || selected.is_none() || state.backward_from.is_some() {
            state.frames.len() - 1
        } else {
            selected.and_then(|time| state.frames.binary_search_by_key(&time, |item| item.stamp.valid_time).ok())
                .unwrap_or(index)
        };
        state.error = None;
        if selected != Some(state.frames[state.index].stamp.valid_time) {
            state.last_step = Instant::now();
            self.show_mrms_loop_frame(layer);
        }
    }

    pub(super) fn show_mrms_loop_frame(&mut self, layer: crate::render::FieldLayer) {
        let Some(replay) = self.mrms_loops.iter_mut().find(|state| state.layer == layer) else { return; };
        let Some(item) = replay.frames.get_mut(replay.index) else { return; };
        if item.descriptor.palette_key == "reflectivity" && item.palette_gen != self.palettes.gen {
            item.upload.lut = crate::colormap::bake_lut(
                self.palettes.table(Moment::Reflectivity), Moment::Reflectivity.value_range(), None,
            ).to_vec();
            item.palette_gen = self.palettes.gen;
        }
        if let Some(state) = self.fields.get_mut(&layer) {
            let selection_changed = state.metadata.as_ref().is_none_or(|(_, stamp)| {
                stamp.source_identity != item.stamp.source_identity || stamp.valid_time != item.stamp.valid_time
            });
            state.queue_field_upload(layer, item.upload.clone(), item.palette_gen);
            state.metadata = Some((item.grid.clone(), item.stamp.clone()));
            if selection_changed || replay.paint_token == 0 {
                replay.paint_token = crate::gpu_metrics::next_upload_token();
                wxdata::stats::radar_event("field_upload_requested", "", serde_json::json!({
                    "token":replay.paint_token, "display_time":item.stamp.valid_time
                }));
            }
            if selection_changed || (state.frame.is_none() && state.mrms_measurement.is_none()) {
                state.frame = None;
                state.mrms_measurement = Some(if replay.playing { MrmsMeasurement::Playing } else { MrmsMeasurement::Needed });
                self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                    .cancel(&RequestLane::MrmsMeasurement(layer));
            }
        }
    }

    pub(super) fn sync_mrms_measurements(&mut self, ctx: &egui::Context) {
        for idx in 0..self.mrms_loops.len() {
            let replay = &self.mrms_loops[idx];
            let layer = replay.layer;
            let Some(state) = self.fields.get_mut(&layer) else { continue; };
            let Some(measurement) = state.mrms_measurement else { continue; };
            if !self.views.iter().any(|view| view.fields_on.contains(&layer)) {
                if matches!(measurement, MrmsMeasurement::Loading) {
                    self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                        .cancel(&RequestLane::MrmsMeasurement(layer));
                    state.mrms_measurement = Some(MrmsMeasurement::Needed);
                }
                continue;
            }
            if replay.playing {
                if matches!(measurement, MrmsMeasurement::Loading) {
                    self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                        .cancel(&RequestLane::MrmsMeasurement(layer));
                }
                state.mrms_measurement = Some(MrmsMeasurement::Playing);
                continue;
            }
            if matches!(measurement, MrmsMeasurement::Playing) {
                state.mrms_measurement = Some(MrmsMeasurement::Needed);
            }
            let settle = Duration::from_millis(250).saturating_sub(replay.last_step.elapsed());
            let wait = match measurement {
                MrmsMeasurement::Loading => continue,
                MrmsMeasurement::Retry(at) => at.saturating_duration_since(Instant::now()),
                _ => settle,
            };
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
                continue;
            }
            let Some((_, stamp)) = state.metadata.as_ref() else { continue; };
            let Some(product) = stamp.source_identity.rsplitn(3, '/').nth(2) else { continue; };
            let source = OverlaySource::MrmsMeasurement(layer, product.to_owned(), stamp.source_identity.clone());
            state.mrms_measurement = Some(MrmsMeasurement::Loading);
            self.spawn_overlay(ctx, source);
        }
    }

    pub(super) fn advance_mrms_playback(&mut self, ctx: &egui::Context) {
        let pane = &self.views[self.active];
        if pane.show_radar || self.mrms_loops.is_empty() { return; }
        let active_mrms = crate::render::FieldLayer::draw_order().rev().find(|field| pane.fields_on.contains(field));
        if let Some(state) = self.mrms_loops.iter().find(|state| Some(state.layer) == active_mrms
            && state.playing && state.frames.len() > 1 && !state.loading && state.error.is_none())
        {
            let edge = if state.reverse_playback { state.index == 0 } else { state.index + 1 == state.frames.len() };
            let continue_archive = edge && state.follow_through_archive && state.requested_at.is_some();
            let interval = crate::timeline::playback_duration(pane.timeline.speed, edge && !continue_archive, self.settings.playback_end_hold());
            let now = Instant::now();
            let painted = if self.radar_hidden_by_layer(self.active) { Some(state.last_step) }
                else { crate::gpu_metrics::field_painted_at(self.active, state.paint_token) };
            let regular = crate::timeline::playback_duration(pane.timeline.speed, false, self.settings.playback_end_hold());
            let ready = painted.map_or(state.last_step + regular + regular.min(Duration::from_millis(500)), |at| {
                let at = at.max(state.last_step);
                // Keep the original beat through small callback jitter. A late upload starts a
                // fresh interval rather than making the next scans run faster.
                let base = if at.saturating_duration_since(state.last_step) <= regular / 4 { state.last_step } else { at };
                base + interval
            });
            let wait = ready.saturating_duration_since(now);
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
            } else if !self.pause_radar_for_map_input() {
                let layer = state.layer;
                let direction = if state.reverse_playback { -1 } else { 1 };
                if continue_archive {
                    self.request_mrms_adjacent_window(layer, direction, true);
                } else if edge && self.adopt_mrms_live_window(layer, direction, now) {
                    self.show_mrms_loop_frame(layer);
                } else {
                    self.step_mrms_loop(layer, direction, now);
                }
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn adopt_mrms_live_window(&mut self, layer: crate::render::FieldLayer, direction: isize, now: Instant) -> bool {
        let Some(state) = self.mrms_loops.iter_mut().find(|state| state.layer == layer) else { return false; };
        if state.requested_at.is_some() || !state.queued_live_complete { return false; }
        let Some((generation, frames)) = state.queued_live.take() else { return false; };
        state.queued_live_complete = false;
        // A short or degraded refresh cannot replace the newer, usable window.
        if frames.len() < 2 || frames.last().map(|frame| frame.stamp.valid_time)
            < state.frames.last().map(|frame| frame.stamp.valid_time)
        {
            return false;
        }
        state.history_generation = generation;
        state.frames = frames;
        state.index = if direction < 0 { state.frames.len() - 1 } else { 0 };
        state.last_step = now;
        true
    }

    pub(super) fn step_mrms_loop(&mut self, layer: crate::render::FieldLayer, delta: isize, presented_at: Instant) {
        let Some(loop_state) = self.mrms_loops.iter_mut().find(|loop_state| loop_state.layer == layer) else { return; };
        let len = loop_state.frames.len();
        if len == 0 { return; }
        loop_state.index = (loop_state.index as isize + delta).rem_euclid(len as isize) as usize;
        loop_state.follow_newest_history = false;
        loop_state.last_step = presented_at;
        self.show_mrms_loop_frame(layer);
    }

    /// Request the adjacent six-frame public archive window without clearing the displayed field.
    pub(super) fn request_mrms_adjacent_window(&mut self, layer: crate::render::FieldLayer, direction: isize,
        keep_playing: bool) -> bool {
        let Some(loop_state) = self.mrms_loops.iter_mut().find(|state| state.layer == layer) else { return false; };
        if loop_state.requested_at.is_none() || loop_state.loading || direction == 0 { return false; }
        if direction > 0 {
            let Some(last) = loop_state.frames.last().map(|frame| frame.stamp.valid_time) else { return false; };
            if last >= Utc::now() - chrono::Duration::minutes(3) {
                loop_state.playing = false;
                return false;
            }
            loop_state.requested_at = Some((last + chrono::Duration::minutes(13)).min(Utc::now()));
            loop_state.follow_from = Some(last);
            loop_state.backward_from = None;
        } else {
            let Some(first) = loop_state.frames.first().map(|frame| frame.stamp.valid_time) else { return false; };
            loop_state.requested_at = Some(first - chrono::Duration::seconds(1));
            loop_state.backward_from = Some(first);
            loop_state.follow_from = None;
        }
        loop_state.playing = keep_playing;
        loop_state.loading = true;
        loop_state.error = None;
        loop_state.last_step = Instant::now();
        self.fields.entry(layer).or_default().last_fetch = None;
        true
    }

    /// The field's source time, selected analysis time, tolerance, and alignment result.
    pub(super) fn field_time_status(
        &self,
        pane: usize,
        layer: crate::render::FieldLayer,
    ) -> Option<(
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
        chrono::Duration,
        bool,
    )> {
        let stamp = self
            .field_state(pane, layer)
            .and_then(|state| state.metadata.as_ref())
            .map(|(_, stamp)| stamp)?;
        if !self.views[pane].show_radar
            && self.mrms_loops.iter().any(|loop_state| loop_state.layer == layer) {
            let tolerance = field_time_tolerance(layer);
            return Some((stamp.valid_time, stamp.valid_time, tolerance, true));
        }
        if self.analysis_grid() && !self.link_times {
            if let Some(limit) = lean_modes::live_environment_limit(&self.views[pane], layer) {
                let now = Utc::now();
                let age = now - stamp.valid_time;
                let aligned = (chrono::Duration::zero()..=limit).contains(&age);
                return Some((stamp.valid_time, now, limit, aligned));
            }
        }
        let selected_time = if layer.is_native_abi() {
            let view = if self.settings.link_satellite_times { &self.views[self.active] } else { &self.views[pane] };
            if view.satellite.follow_radar { view.displayed_time().or(view.timeline.selected_time()) } else { view.satellite.time }
        } else {
            self.views[pane].displayed_time().or(self.views[pane].timeline.selected_time())
        };
        // Live MRMS fields are independent of the site's last completed scan. That scan can
        // lag while the national field is fresh; archive scrubs still use their selected instant.
        let tolerance = self
            .settings
            .alignment_tolerance_minutes
            .map_or_else(|| field_time_tolerance(layer), |minutes| {
                chrono::Duration::minutes(i64::from(minutes))
            });
        let live_mrms = matches!(layer, crate::render::FieldLayer::Mrms | crate::render::FieldLayer::MrmsCatalog(_) | crate::render::FieldLayer::HailSwath);
        let analysis_time = if live_mrms {
            let reference = mrms_reference_time(self.views[pane].timeline.following, selected_time, Utc::now())?;
            if self.views[pane].timeline.following {
                accept_near_future_mrms_time(reference, stamp.valid_time, tolerance)
            } else { reference }
        } else { selected_time? };
        let available = [wxdata::timecoord::TimedFrame {
            valid: stamp.valid_time,
            value: (),
        }];
        let aligned = wxdata::timecoord::align(
            &available,
            analysis_time,
            layer
                .descriptor()
                .map_or_else(|| wxdata::timecoord::policy_for(stamp.class), |descriptor| {
                    descriptor.time_policy(stamp.class)
                }),
            tolerance,
        )
        .is_some();
        Some((stamp.valid_time, analysis_time, tolerance, aligned))
    }
}
