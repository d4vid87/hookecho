use super::*;

impl HookEchoApp {
    /// DVR instant replay: jump the active timeline to the earliest frame still buffered in the
    /// decode cache and loop-play from there, so the recent session replays instantly from RAM.
    pub(super) fn instant_replay(&mut self) {
        let start = {
            let tl = &self.views[self.active].timeline;
            if tl.frames.is_empty() {
                return;
            }
            tl.frames
                .iter()
                .position(|id| self.scan_cache.contains(&id.name().to_string()))
                .unwrap_or(0)
        };
        let tl = &mut self.views[self.active].timeline;
        tl.following = false;
        tl.playhead = start;
        tl.playing = true;
        tl.loop_enabled = true;
    }

    /// Count of the active timeline's frames currently held in the decode cache (DVR depth).
    pub(super) fn dvr_depth(&self) -> usize {
        self.views[self.active]
            .timeline
            .frames
            .iter()
            .filter(|id| self.scan_cache.contains(&id.name().to_string()))
            .count()
    }

    pub(super) fn align_pane_times(&mut self) {
        for view in &mut self.views { view.timeline.alignment_target = None; }
        if self.link_times {
            let active = self.active;
            let leader = &self.views[active].timeline;
            let source = leader.current().cloned();
            let source_loaded = source.as_ref().is_some_and(|source| self.views[active].displays_frame(source));
            let pending_seek = leader.seek_target.is_some();
            let locked_source = source.as_ref().filter(|_| self.lock_source_frame && source_loaded && !pending_seek);
            if let Some(time) = self.views[active].linked_requested_time() {
                let (following, playing) = (leader.following, leader.playing);
                let restore_shared_scene = leader.holds_shared_source();
                for (i, view) in self.views.iter_mut().enumerate() {
                    if i != active && !(restore_shared_scene && view.timeline.holds_shared_source()) {
                        view.timeline.alignment_target = Some(time);
                        view.timeline.align_linked(time, locked_source, following, playing);
                    }
                }
            }
        }
    }

    /// Per-frame per-pane: react to site changes, keep the timeline current, and (for the active
    /// pane) manage the live stream. Each pane fetches its own volume via its view index.
    pub(super) fn sync_pane(&mut self, idx: usize, ctx: &egui::Context) {
        if self.radar_blink_holds(idx) { return; }
        let view = &mut self.views[idx];
        // Preserve Slidell for dated replays. Live bookmarks follow the relocated radar.
        if view.timeline.following && view.site.as_deref().is_some_and(|id| id.eq_ignore_ascii_case("KLIX")) {
            view.site = Some("KHDC".into());
        }
        // Site change: retain an explicitly identified prior scan until the replacement is ready.
        let site_changed = self.views[idx].site != self.views[idx].loaded_site;
        if site_changed {
            if self.views[idx].site.is_some() && !self.views[idx].show_radar
                && self.views[idx].basemap.weather_product_kind().is_some() {
                self.views[idx].basemap = self.settings.colorway.basemap();
                self.views[idx].show_radar = true;
                if idx == self.active { self.settings.basemap = self.views[idx].basemap.slug().into(); }
            }
            self.record_interaction("switch_station");
            if idx == self.active {
                if let Some(site) = self.views[idx].site.as_deref() {
                    if self.settings.remember_radar_site(site) { self.request_settings_save(); }
                }
            }
            if idx == self.active && self.analyst_open && self.link_cameras && (self.views.len() == 4 || self.analysis_grid())
                && (LIGHTWEIGHT_VIEWER || !self.views[idx].camera_placed) {
                // Lightweight Analysis compares one radar. Full workspaces may restore separate stations.
                let site = self.views[idx].site.clone();
                for view in &mut self.views { view.site = site.clone(); }
            }
            let v = &mut self.views[idx];
            v.begin_station_switch();
            v.moments_seen = [false; Moment::ALL.len()];
            v.error = None;
            // Clear a stuck in-flight flag: if the previous site's fetch is still running when the
            // site changes, its result is dropped on arrival (site mismatch) without clearing
            // `loading`, which would then block the new site's fetch forever ("no volume").
            v.loading = false;
            v.load_phase = None;
            v.frame_request.cancel();
            // The old site's frame list is not this site's. Left in place it is both what the
            // scrub path displays and what it downloads until the new listing lands — i.e. the
            // wrong radar's volumes at an index that means nothing here. A scrubbed pane keeps
            // the time it was looking at; a live one just goes back to the head.
            // ...unless a deep link, an event or a replay bundle already asked for an instant:
            // that target is the whole point of the jump, and overwriting it with the frame the
            // pane happened to be showing sent every Event Library entry to the wrong day.
            if !v.timeline.following && v.timeline.seek_target.is_none() {
                v.timeline.seek_target = v.timeline.current().and_then(|id| id.date_time());
            }
            v.timeline.frames.clear();
            v.timeline.playhead = 0;
            v.timeline.starting_live_loop = v.timeline.following && v.timeline.playing && !v.timeline.cut_playback;
            match &v.site {
                // ...unless a deep link already aimed the camera at something specific.
                Some(_) if std::mem::take(&mut v.camera_placed) => {}
                Some(_) if v.retained_station.is_some() => v.recenter_on_ready = true,
                Some(s) => ui::site_dialog::center_on_site(&mut v.camera, s),
                None => {
                    self.pane_shown.remove(&idx);
                }
            }
            // Storm cells follow the active pane's site: drop the old ones (and any open old-site
            // storm popup / trend history — the ring-click path in try_pick_site does the same) and
            // refetch.
            if idx == self.active {
                self.storm_cells.clear();
                self.cells_site = None;
                self.cell_trends.clear();
                self.cell_popup = None;
                if let Some(site) = self.views[idx].site.clone().filter(|site| !LIGHTWEIGHT_VIEWER && wxdata::sites::is_nexrad(site)) {
                    self.spawn_overlay(ctx, OverlaySource::Cells(site));
                }
            }
        }

        self.sync_lightweight_base_source(idx, ctx, site_changed);
        // Advance playback (if playing) then reconcile the displayed volume with the timeline.
        let live_limit = self.live_loop_limit(idx);
        let wanted_window = self.views[idx].timeline
            .requested_window(self.settings.live_loop_minutes, self.settings.live_loop_frames)
            .clamp(1, live_limit);
        let station_playback = self.views[idx].site.as_deref().and_then(wxdata::sites::site_by_id).is_some();
        let fill_minutes = self.settings.live_loop_minutes.is_some() || self.views[idx].timeline.quick_loop_active();
        let ready = if !station_playback && (cfg!(target_arch = "wasm32") || fill_minutes) && self.views[idx].timeline.playing {
            cached_loop_tail(&self.views[idx].timeline.frames, wanted_window, |name| {
                self.views[idx].has_decoded_frame(name) || self.scan_cache.contains(name)
            }).max(1)
        } else {
            wanted_window
        };
        self.views[idx].timeline.end_hold = self.settings.playback_end_hold();
        let timeline = &mut self.views[idx].timeline;
        if LIGHTWEIGHT_VIEWER {
            let speed = self.settings.source_animation_speeds.get(crate::settings::AnimationSource::Radar);
            if timeline.speed != speed {
                timeline.speed = speed;
                timeline.clear_station_pacing();
            }
        }
        timeline.starting_live_loop &= timeline.following && timeline.playing && !timeline.cut_playback;
        if !timeline.following || !station_playback {
            timeline.buffered_live_end = None;
        } else if timeline.buffered_live_end.is_some() && timeline.buffered_live_frames().is_none() {
            timeline.buffered_live_end = None;
            timeline.starting_live_loop = timeline.playing;
        }
        timeline.live_window = if station_playback { wanted_window } else { ready };
        timeline.sync_live_lap();

        // Start playback only after the live head has at least one cached neighbor.
        if self.autoplay_pending {
            let tl = &self.views[idx].timeline;
            if tl.following && !tl.playing {
                let station_window = LIGHTWEIGHT_VIEWER && station_playback;
                let ready = if station_window {
                    self.ready_station_scans(idx, tl.live_start_frames())
                } else {
                    cached_loop_tail(&tl.frames, wanted_window, |name| {
                        self.views[idx].has_decoded_frame(name) || self.scan_cache.contains(name)
                    })
                };
                let can_start = if LIGHTWEIGHT_VIEWER {
                    let head_painted = tl.frames.last().is_some_and(|frame|
                        self.views[idx].painted_frame_details().and_then(|painted| painted["object"].as_str()) == Some(frame.name()));
                    if station_window { head_painted && ready >= 2 }
                    else { lightweight_autoplay_ready(ready, wanted_window, tl.frames.len(), head_painted) }
                } else { ready >= 2 };
                if can_start {
                    log::info!("loop: playing {ready}/{wanted_window} frames");
                    if !station_playback { self.views[idx].timeline.live_window = ready; }
                    self.views[idx].timeline.toggle_play();
                    self.autoplay_pending = false;
                } else {
                    self.backfill_loop_frames(idx, ctx);
                }
            }
        }
        let timeline = &mut self.views[idx].timeline;
        if timeline.starting_live_loop && !station_playback {
            let start = timeline.live_start_frames().start;
            if start < timeline.frames.len() { timeline.advance_volume(Some(start)); }
        }
        self.views[idx].sync_cut_playback();
        let station_deadline = if station_playback && self.views[idx].timeline.playing
            && (!self.link_times || idx == self.active) {
            let now = Instant::now();
            self.advance_station_playback(idx, ctx, now).map(|delay| now + delay)
        } else {
            self.views[idx].timeline.clear_station_pacing();
            if idx == self.active || !self.linked_wrap_preparing(ctx) {
                self.views[idx].cancel_next_display();
            }
            let pane = &self.views[idx];
            let tl = &pane.timeline;
            let next_pending = tl.playing && (!tl.cut_playback || tl.cut_index + 1 >= tl.cut_count)
                && tl.next_volume_from(tl.playhead).and_then(|next| tl.frames.get(next))
                    .map(Identifier::name)
                    .is_some_and(|name| !self.scan_cache.contains(name) && !pane.has_decoded_frame(name)
                        && book(&self.prefetching).get(name).is_some_and(|job|
                            job.retry_after.is_none() && job.started.elapsed() < Duration::from_secs(8)));
            let preparing = pane.show_radar && pane.volume.as_ref().is_some_and(Volume::display_pending);
            let linked_pending = idx == self.active && self.linked_playback_pending(ctx);
            let waiting = next_pending || preparing || linked_pending;
            self.views[idx].buffering = waiting;
            if (!self.link_times || idx == self.active) && should_advance_timeline(waiting, self.pause_radar_for_map_input()) {
                self.views[idx].advance_playback();
            }
            None
        };
        if self.views[idx].timeline.following {
            self.views[idx].cut_selection = None;
        }
        self.sync_timeline(idx, ctx, site_changed);
        self.views[idx].sync_cut_playback();
        if (cfg!(target_arch = "wasm32") || fill_minutes) && !station_playback && self.views[idx].timeline.playing
            && self.views[idx].timeline.following && ready < wanted_window {
            self.backfill_loop_frames(idx, ctx);
        }
        // A cached volume can become ready during sync_timeline, so schedule after its cuts
        // are known instead of waiting for the idle heartbeat to resume playback.
        // Staging scans and synchronizing the timeline are part of this frame's budget.
        if let Some(dt) = station_deadline.map(|at| at.saturating_duration_since(Instant::now())).or_else(|| {
            if station_playback || (self.link_times && idx != self.active) { return None; }
            self.views[idx].timeline.time_to_next_frame()
        }) {
            // A due playhead must not busy-loop while background preparation is still pending.
            let dt = if self.views[idx].buffering { dt.max(Duration::from_millis(50)) } else { dt };
            ctx.request_repaint_after(dt);
        }

        // Live streaming is limited to the active pane; others poll their head.
        if idx == self.active {
            self.manage_stream(ctx);
        }
    }

    pub(super) fn pause_radar_for_map_input(&self) -> bool {
        self.settings.pause_while_panning && self.map_input_active
    }

    fn advance_station_playback(&mut self, idx: usize, ctx: &egui::Context, now: Instant) -> Option<Duration> {
        let pane = &self.views[idx];
        let token = self.pane_upload_tokens.get(&idx).copied().unwrap_or(0);
        let drawn = if pane.show_radar && !self.radar_hidden_by_layer(idx) {
            crate::gpu_metrics::paint_recorded_at(idx)
                .filter(|&(painted, _)| radar_frame_painted(pane, self.pane_shown.get(&idx), token, painted))
        } else {
            Some((0, now))
        };
        let starting = pane.timeline.starting_live_loop;
        if starting && pane.timeline.live_start_frames().len() < 2 {
            // A partial streamed head cannot be replayed as a completed frame.
            // Let sync_timeline keep polling and wake us when history arrives.
            self.views[idx].buffering = true;
            return None;
        }
        let next = if starting { pane.timeline.live_start_frames().next() }
            else { pane.timeline.next_volume_from(pane.timeline.playhead) };
        let (due, gap_due) = self.views[idx].timeline.station_playback_deadlines(now, drawn)?;
        let paused = self.pause_radar_for_map_input();
        self.views[idx].buffering = drawn.is_none();
        let pane = &self.views[idx];
        if pane.timeline.cut_playback && pane.timeline.cut_index + 1 < pane.timeline.cut_count {
            if !due.is_zero() { return Some(due); }
            if paused { return None; }
            if !gap_due.is_zero() && !self.linked_frames_painted(ctx) { return Some(gap_due); }
            self.views[idx].timeline.advance_ready_cut();
            return Some(Duration::ZERO);
        }
        let Some(first) = next else {
            if due.is_zero() && !paused && !starting { self.views[idx].timeline.advance_volume(None); }
            return (!due.is_zero()).then_some(due);
        };
        let wrap_wait = pane.timeline.wrap_hold_remaining(now);
        let allow_wrap = starting || first < pane.timeline.playhead || wrap_wait.is_zero();
        let candidate = pane.timeline.live_start_frames();
        let window_ready = pane.timeline.following && (starting || first <= pane.timeline.playhead)
            && self.ready_station_scans(idx, candidate.clone()) > 0;
        let candidate_end = if window_ready {
            candidate.clone().last().and_then(|last| pane.timeline.frames[last].date_time())
        } else { None };
        let new_window = window_ready && candidate_end > pane.timeline.buffered_live_end;
        let (destination, candidate_first, current_unavailable) = {
            let jobs = book(&self.prefetching);
            let unavailable = |id: &Identifier| {
                let name = id.name();
                if pane.displays_frame(id) {
                    return pane.product_unavailable() || (drawn.is_none() && pane.error.is_some());
                }
                if pane.has_decoded_frame(name) || self.scan_cache.contains(name) {
                    return pane.show_radar && pane.custom_product.is_none() && !pane.recent_can_prepare_display(name, now);
                }
                pane.failed_frame.as_deref() == Some(name)
                    || jobs.get(name).is_some_and(|job| job.retry_after.is_some())
            };
            let candidate_first = if starting || new_window {
                candidate.clone().find(|&index| !unavailable(&pane.timeline.frames[index]))
            } else { None };
            let destination = if unavailable(&pane.timeline.frames[first]) && gap_due.is_zero() {
                pane.timeline.next_ready_volume(allow_wrap, |id| !unavailable(id))
            } else { Some(first) };
            (destination, candidate_first, pane.timeline.current().is_some_and(unavailable))
        };
        let adopt = starting || candidate_first.is_some_and(|next|
            self.prepare_station_display(idx, next, ctx) == Some(true));
        let destination = if adopt { candidate_first } else { destination };
        if destination == Some(self.views[idx].timeline.playhead) { return None; }
        let Some(destination) = destination else {
            self.views[idx].buffering = true;
            return Some(Duration::from_millis(500));
        };
        if !self.gesture_live && idx == self.active && self.linked_wrap_preparing(ctx) {
            if let Some(time) = self.views[idx].timeline.frames[destination].date_time() {
                for follower in (0..self.views.len()).filter(|&pane| pane != idx) {
                    let view = &self.views[follower];
                    if !view.show_radar { continue; }
                    if let Some(next) = view.timeline.nearest_frame(time) {
                        let target = &view.timeline.frames[next];
                        let aligned = self.settings.linked_time_limit_seconds.is_none_or(|limit| {
                            target.date_time().is_some_and(|scan| (scan - time).num_seconds().unsigned_abs() <= u64::from(limit))
                        });
                        if aligned {
                            if let Some(site) = view.site.clone() {
                                let target = target.clone();
                                self.prepare_station_display(follower, next, ctx);
                                self.spawn_prefetch(follower, target, &site, ctx);
                            }
                        }
                    }
                }
            }
        }
        let ready = if starting {
            let opening_ready = candidate.clone().take(6).all(|next| {
                let pane = &self.views[idx];
                let id = &pane.timeline.frames[next];
                let name = id.name();
                if pane.displays_frame(id) { return true; }
                if book(&self.prefetching).get(name).is_some_and(|job| job.retry_after.is_some()) {
                    return next != destination;
                }
                self.prepare_station_display(idx, next, ctx) == Some(true)
                    || (next != destination && !self.views[idx].recent_can_prepare_display(
                        self.views[idx].timeline.frames[next].name(), now))
            });
            opening_ready && window_ready
        } else {
            let ready = self.prepare_station_display(idx, destination, ctx) == Some(true);
            if ready {
                if adopt {
                    for next in (destination + 1..candidate.end).take(5) {
                        if self.prepare_station_display(idx, next, ctx) != Some(true) { break; }
                    }
                } else {
                    let timeline = &self.views[idx].timeline;
                    let current = timeline.playhead;
                    let upcoming = timeline.volumes_after(destination)
                        .take_while(|&next| next != current && next != destination)
                        .take(5);
                    for next in upcoming {
                        if self.prepare_station_display(idx, next, ctx) != Some(true) { break; }
                    }
                }
            }
            ready
        };
        if !starting && !due.is_zero() { return Some(due); }
        if paused { return None; }
        if !gap_due.is_zero() && !self.linked_frames_painted(ctx) { return Some(gap_due); }
        if !ready || (drawn.is_none() && !current_unavailable) {
            self.views[idx].buffering = true;
            // Wake when a failed successor can be skipped, even on an idle map.
            // Once that deadline passes, retain the normal background poll.
            let poll = Duration::from_millis(500);
            return Some(if gap_due.is_zero() { poll } else { gap_due.min(poll) });
        }
        let pane = &mut self.views[idx];
        pane.buffering = false;
        if drawn.is_none() {
            if let Some(id) = pane.timeline.current() {
                pane.note_playback_gap(id.name().to_owned());
            }
        }
        let mut skipped = if adopt { Some(candidate.start) } else { next };
        while let Some(index) = skipped.filter(|&index| index != destination) {
            let name = pane.timeline.frames[index].name().to_owned();
            pane.note_playback_gap(name);
            skipped = if adopt { Some(index + 1) } else { pane.timeline.next_volume_from(index) };
        }
        if adopt { pane.timeline.buffered_live_end = candidate_end; }
        pane.timeline.advance_volume(Some(destination));
        Some(Duration::ZERO)
    }

    // Wait for pending downloads, but never let a failed object block
    // an entire lap. Only real cached scans count toward autoplay.
    fn ready_station_scans(&self, idx: usize, window: std::ops::Range<usize>) -> usize {
        let pane = &self.views[idx];
        let jobs = book(&self.prefetching);
        let mut ready = 0;
        for id in &pane.timeline.frames[window] {
            let name = id.name();
            if pane.has_decoded_frame(name) || self.scan_cache.contains(name) {
                ready += 1;
            } else if !jobs.get(name).is_some_and(|job| job.retry_after.is_some()) {
                return 0;
            }
        }
        ready
    }

    fn prepare_station_display(&mut self, idx: usize, next: usize, ctx: &egui::Context) -> Option<bool> {
        let pane = &self.views[idx];
        let id = &pane.timeline.frames[next];
        let name = id.name();
        if name.ends_with("_LIVE") {
            let ready = pane.has_decoded_frame(name);
            self.views[idx].cancel_next_display();
            return ready.then_some(true);
        }
        let scan = self.scan_cache.peek(name).cloned().or_else(|| pane.recent_scan(name));
        let Some(scan) = scan else {
            self.views[idx].cancel_next_display();
            return None;
        };
        if !pane.show_radar || pane.custom_product.is_some() {
            self.views[idx].cancel_next_display();
            return Some(true);
        }
        let dealias = pane.effective_dealias(self.settings.dealias_velocity) && pane.moment == Moment::Velocity
            && !pane.site.as_deref().is_some_and(wxdata::tdwr::is_tdwr);
        let pin_low_cut = pane.follow_low_cut && (pane.timeline.following
            || (pane.timeline.replay.is_none() && pane.timeline.date >= Utc::now().date_naive()
                && next + 1 == pane.timeline.frames.len()));
        let id = id.clone();
        self.views[idx].prepare_next_display(&id, scan, dealias, pin_low_cut, &self.spawner, ctx)
    }

    fn linked_playback_pending(&mut self, ctx: &egui::Context) -> bool {
        if !self.link_times || self.views.len() < 2 || self.uses_single_phone_pane(ctx) || self.analysis_focused()
            || !self.views[self.active].timeline.playing {
            self.linked_playback_wait = None;
            return false;
        }
        let leader = &self.views[self.active];
        let key = format!("{}:{:?}:{:?}", self.active,
            leader.timeline.current().map(|id| id.name()), leader.linked_requested_time());
        let ready = self.linked_frames_painted(ctx);
        wait_for_linked_presentation(&mut self.linked_playback_wait, key, ready, Instant::now())
    }

    fn linked_frames_painted(&self, ctx: &egui::Context) -> bool {
        if !self.link_times || self.views.len() < 2 || self.uses_single_phone_pane(ctx) || self.analysis_focused() { return true; }
        let painted = crate::gpu_metrics::painted_tokens();
        self.views.iter().enumerate().filter(|(idx, _)| *idx != self.active).all(|(idx, view)| {
            linked_pane_presented(view, self.pane_shown.get(&idx),
                self.pane_upload_tokens.get(&idx).copied().unwrap_or(0),
                painted.get(idx).copied().unwrap_or(0), self.settings.linked_time_limit_seconds)
        })
    }

    pub(super) fn linked_wrap_preparing(&self, ctx: &egui::Context) -> bool {
        let leader = &self.views[self.active].timeline;
        self.link_times && self.views.len() > 1 && !self.uses_single_phone_pane(ctx) && !self.analysis_focused() && leader.playing && leader.at_loop_end()
    }

    /// Reopening a linked grid should not wait for a second network round trip.
    /// Only seed an empty/preview pane. The normal head poll still validates
    /// the newest object, and each product retains its own freshness check.
    fn seed_linked_scan(&mut self, idx: usize, site: &str) {
        let pane = &self.views[idx];
        if !self.link_times || !self.lock_source_frame || self.views.len() < 2
            || !pane.timeline.following || pane.preview_base_product.is_some()
            || pane.timeline.seek_target.is_some() || pane.live_head.is_some()
            || pane.feed_recovery.probe.is_some() || !pane.show_radar
            || (pane.retained_station.is_none() && pane.volume.as_ref()
                .is_some_and(|v| !wxdata::level3::is_base_frame(&v.name)))
            || !wxdata::sites::is_nexrad(site) { return; }
        let provider = if self.settings.radar_feed == crate::settings::RadarFeed::Automatic {
            pane.feed_recovery.provider
        } else { self.settings.radar_feed.provider() };
        let now = Utc::now();
        let target = pane.timeline.current().map(Identifier::name);
        let Some((name, scan, time)) = self.scan_cache.iter().filter_map(|(name, scan)| {
            if !name.starts_with(site) || wxdata::level3::is_base_frame(name) || name.ends_with("_LIVE")
                || name.ends_with("_IEM.bz2") != (provider == level2::Level2Provider::Iem)
                || target.is_some_and(|target| target != name) { return None; }
            let time = Identifier::new(name.clone()).date_time()?;
            wxdata::level3::base_time_is_fresh(now, time).then_some((name, scan, time))
        }).max_by_key(|(_, _, time)| *time) else { return; };
        let pane = &mut self.views[idx];
        if pane.retained_station.is_some() { self.pane_shown.remove(&idx); }
        pane.show_volume(scan.clone(), name.clone(), time);
        pane.clamp_tilt();
        pane.refresh_moments();
        self.pane_upload_tokens.insert(idx, 0);
    }

    /// Reconcile the frame listing and the displayed volume with the timeline: keep the
    /// listing current, poll the live head while following, or load the scrubbed frame.
    fn sync_timeline(&mut self, idx: usize, ctx: &egui::Context, site_changed: bool) {
        if !crate::platform::activity::is_active() {
            return; // backgrounded: no listings, no head polls, no downloads
        }
        self.sync_linked_live_head(idx);
        self.views[idx].timeline.seed_shared_source();
        self.views[idx].cancel_obsolete_frame();
        if self.views[idx].show_live_head_if_selected() {
            self.pane_upload_tokens.insert(idx, 0);
        }
        // Cancel a listing whose day changed while it was in flight.
        let listing_identity = self.views[idx].site.as_ref().map(|site| format!("{site}:{}", self.views[idx].timeline.date));
        if self.views[idx].timeline.listing && self.views[idx].list_request.pending_name() != listing_identity.as_deref() {
            self.views[idx].list_request.cancel();
            self.views[idx].timeline.listing = false;
            self.views[idx].last_list_failure = None;
        }
        // (Re)list volumes when the site or selected date changed.
        let (site, date, following, need_list, listing) = {
            let v = &self.views[idx];
            let key = v.site.clone().map(|s| (s, v.timeline.date));
            // European listings expose the provider's rolling cache, not a long-term archive.
            let need = v.preview_base_product.is_none()
                && v.site.as_deref().is_some_and(|site| wxdata::sites::site_by_id(site).is_some())
                && (v.timeline.frames_key != key || v.timeline.missing_tdwr_hours != 0);
            (
                v.site.clone(),
                v.timeline.date,
                v.timeline.following,
                need,
                v.timeline.listing,
            )
        };
        if let Some(s) = &site {
            if !listing && need_list { self.seed_linked_scan(idx, s); }
            if need_list && !listing {
                let pane = &mut self.views[idx];
                let retry_in = pane.last_list_failure.map_or(Duration::ZERO,
                    |at| TDWR_ARCHIVE_RETRY.saturating_sub(at.elapsed()));
                if retry_in.is_zero() {
                    pane.timeline.listing = true;
                    self.spawn_list_frames(idx, s.clone(), date, ctx.clone());
                } else {
                    ctx.request_repaint_after(retry_in);
                }
            }
        }

        let looping = self.views[idx].timeline.live_looping();
        if following {
            // Live head: poll for the newest volume. While looping, the displayed volume is a
            // middle loop frame, so compare against the newest *frame* (not the shown volume) to
            // decide whether the head advanced — otherwise every poll re-downloads the head.
            let (site, current_name, due) = {
                let v = &self.views[idx];
                // A cached playhead can clear `loading` during a live download. Do not
                // restart that same request when the next poll falls due.
                let due = v.head_request.pending_name().is_none() && v
                    .last_poll
                    .is_none_or(|t| t.elapsed().as_secs() >= if v.preview_base_product.is_some() { 25 } else { self.poll_interval_secs() });
                let current_name = if v.retained_station.is_some() {
                    None
                } else if looping {
                    v.timeline.frames.last().map(|id| id.name().to_string())
                } else if self.settings.radar_feed != crate::settings::RadarFeed::Automatic
                    && v.volume.as_ref().is_some_and(|vol| vol.live_status.is_some())
                {
                    // Replace a partial streamed scan with the complete archive object even
                    // when both have the same volume name.
                    None
                } else {
                    v.volume.as_ref().map(|vol| vol.name.clone())
                };
                (v.site.clone(), current_name, due)
            };
            if !self.views[idx].loading && (site_changed || due
                || self.views[idx].volume.is_none() || self.views[idx].retained_station.is_some()) {
                if let Some(source) = shared_head_source(&self.views, idx, self.poll_interval_secs()) {
                    let source = &self.views[source];
                    let volume = source.volume.as_ref().expect("shared head has a volume");
                    let (scan, name, time, polled, revision) = (Arc::clone(&volume.scan), volume.name.clone(), volume.time, source.last_poll, source.tdwr_revision.clone());
                    let recovery = source.feed_recovery.clone();
                    let last_receipt = source.last_radar_receipt;
                    let view = &mut self.views[idx];
                    if view.retained_station.is_some() || view.volume.as_ref().is_none_or(|volume| volume.name != name) {
                        if view.retained_station.is_some() { self.pane_shown.remove(&idx); }
                        view.show_volume(scan, name, time);
                        view.clamp_tilt();
                        view.refresh_moments();
                        self.pane_upload_tokens.insert(idx, 0);
                    }
                    let head = view.volume.as_ref().expect("shared head displayed");
                    if view.timeline.frames.last().is_none_or(|last| last.name() != head.name
                        && last.date_time().is_none_or(|last_time| time > last_time)) {
                        view.timeline.append_head(Identifier::new(head.name.clone()));
                    }
                    view.last_poll = polled;
                    view.last_radar_receipt = last_receipt;
                    view.feed_recovery = recovery;
                    view.tdwr_revision = revision;
                    view.error = None;
                    view.fetch_failures = 0;
                    return;
                }
            }
            // Same-station panes share the completed head instead of queueing duplicate decodes.
            let head_pending = self.views.iter().enumerate().any(|(i, view)| {
                i != idx && site.as_deref().is_some_and(wxdata::sites::is_nexrad) && view.site == site
                    && view.head_request.pending_name() == site.as_deref()
                    && view.preview_base_product == self.views[idx].preview_base_product
                    && view.feed_recovery.requested() == self.views[idx].feed_recovery.requested()
            });
            if site.is_some() && !self.views[idx].loading && !head_pending && (site_changed || due) {
                if let Some(s) = site {
                    self.views[idx].loading = true;
                    self.views[idx].last_poll = Some(Instant::now());
                    self.spawn_fetch(idx, s, current_name, ctx.clone());
                }
            }
        }
        let paused_base = self.phone_active && self.views[idx].preview_base_product.is_some()
            && self.views[idx].head_request.pending_name().is_none()
            && self.views[idx].timeline.current().is_some_and(|id|
                self.scan_cache.contains(id.name()) && !self.views[idx].displays_frame(id));
        if !following || self.views[idx].timeline.playing || paused_base {
            // Setup can start playback before the first download. Let the head
            // request supply that scan once, ahead of the history downloads.
            let pane = &self.views[idx];
            if pane.timeline.starting_live_loop && pane.timeline.at_head()
                && pane.head_request.pending_name().is_some()
                && pane.timeline.current().is_some_and(|id| !pane.displays_frame(id)) {
                return;
            }
            // Archive / loop: display the volume at the playhead (cache hit is synchronous).
            let target = self.views[idx].timeline.current().and_then(|id| {
                Some((id.name().to_string(), id.date_time()?, id.clone()))
            });
            if let Some((name, time, id)) = target {
                if name.ends_with("_LIVE") {
                    self.prefetch_frames(idx, ctx);
                    return; // mutable data resolves only through the bounded live-head buffer
                }
                let shown = self.views[idx].volume.as_ref().map(|v| v.name.clone());
                if shown.as_deref() != Some(name.as_str()) {
                    if let Some(scan) = self.scan_cache.get(&name).cloned().or_else(|| self.views[idx].recent_scan(&name)) {
                        wxdata::stats::bump(wxdata::stats::Counter::ScanCacheHits);
                        let v = &mut self.views[idx];
                        if v.retained_station.is_some() { self.pane_shown.remove(&idx); }
                        v.show_volume(scan, name, time);
                        v.loading = false;
                        v.error = None;
                        v.clamp_tilt();
                        v.refresh_moments();
                        self.pane_upload_tokens.insert(idx, 0);
                    } else if !self.views[idx].loading || self.views[idx].frame_request.pending_name() != Some(name.as_str()) {
                        let now = Instant::now();
                        if let Some((_, retry_at)) = self.views[idx].frame_retry.as_ref()
                            .filter(|(failed, at)| failed == &name && now < *at) {
                            ctx.request_repaint_after(retry_at.saturating_duration_since(now));
                        } else {
                            wxdata::stats::bump(wxdata::stats::Counter::ScanCacheMisses);
                            let s = self.views[idx].site.clone().unwrap_or_default();
                            self.views[idx].loading = true;
                            self.spawn_frame_fetch(idx, s, id, ctx.clone());
                        }
                    }
                } else if let Some((_, retry_at)) = self.views[idx].tdwr_archive_retry {
                    if self.views[idx].frame_request.pending_name() != Some(name.as_str()) {
                        let now = Instant::now();
                        if now >= retry_at {
                            let s = self.views[idx].site.clone().unwrap_or_default();
                            self.spawn_frame_fetch(idx, s, id, ctx.clone());
                        } else {
                            ctx.request_repaint_after(retry_at.duration_since(now));
                        }
                    }
                }
                // Pull neighbouring frames in behind the playhead, on their own in-flight book so
                // they never compete with the frame being shown or with the head poll. Without
                // this, playback is a serial download per frame with the loop stalled between —
                // and scrubbing, which runs this same path paused, was a cold download per step.
                self.prefetch_frames(idx, ctx);
            }
        }
    }

    pub(super) fn sync_linked_live_head(&mut self, idx: usize) {
        if idx == self.active { return; }
        let pane = &self.views[idx];
        let leader = &self.views[self.active];
        // Same-station comparisons can use the one decoded stream. Other stations still poll.
        let source = leader.live_head.as_ref().filter(|head| {
            self.link_times && pane.show_radar && pane.timeline.following && leader.timeline.following
                && pane.site == leader.site && pane.loaded_site == pane.site
                && head.status.stream_active
                && pane.feed_recovery.requested() == level2::Level2Provider::S3
                && self.live_stream.as_ref().is_some_and(|(owner, site, _)|
                    *owner == self.active && pane.site.as_deref() == Some(site.as_str()))
        });
        let Some(head) = source else {
            let pane = &mut self.views[idx];
            if pane.live_head.as_ref().is_some_and(|head| head.status.stream_active) {
                pane.live_stream_ended();
            }
            return;
        };
        if pane.live_head.as_ref().is_some_and(|previous| Arc::ptr_eq(&previous.scan, &head.scan)) {
            return;
        }
        let update = head.clone();
        let received = leader.last_radar_receipt;
        let time = update.time;
        let pane = &mut self.views[idx];
        if pane.receive_live(update) {
            if pane.head_request.pending_name().is_some() {
                pane.head_request.cancel();
                if pane.frame_request.pending_name().is_none() {
                    pane.loading = false;
                    pane.load_phase = None;
                }
            }
            pane.last_poll = received;
            pane.last_radar_receipt = received;
            pane.feed_recovery.live_received(time);
        }
    }

    /// Debug builds only: frame time and tile-queue depth in the top-left corner. `dumpsys
    /// gfxinfo` and logcat cover most of what this shows, but neither says which frames were slow
    /// while a gesture was in progress.
    ///
    /// ponytail: an unsmoothed millisecond readout, no history graph. Add one if a single number
    /// stops being enough to tell a stutter from a stall.
    #[cfg(debug_assertions)]
    pub(super) fn frame_time_overlay(&mut self, ctx: &egui::Context) {
        let (dt, pinching) = ctx.input(|i| (i.unstable_dt * 1000.0, i.multi_touch().is_some()));
        let text = format!(
            "{dt:.1} ms ({:.0} fps)  z{:.2}{}",
            1000.0 / dt.max(0.001),
            self.views[self.active].camera.zoom,
            if pinching { "  pinch" } else { "" }
        );
        egui::Area::new(egui::Id::new("frame_time_overlay"))
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(6.0, 6.0))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(text)
                        .monospace()
                        .size(11.0)
                        .color(egui::Color32::from_rgb(120, 255, 120))
                        .background_color(egui::Color32::from_black_alpha(160)),
                );
            });
    }

    /// Download the opening loop or the next scans into the cache under the shared in-flight cap.
    fn prefetch_frames(&mut self, idx: usize, ctx: &egui::Context) {
        let Some(site) = self.views[idx].site.clone() else {
            return;
        };
        let tl = &self.views[idx].timeline;
        // In a linked comparison, let the visible scan reach the decoder before
        // historic volumes can occupy the worker. Missing products must not block a loop.
        if self.link_times && self.views.len() > 1 && self.views[idx].frame_request.pending_name().is_some()
            && (self.views[idx].retained_station.is_some() || self.views[idx].volume.as_ref()
                .is_none_or(|v| wxdata::level3::is_base_frame(&v.name))) { return; }
        // Defer speculative scrub history while the initial scan is being drawn.
        if !tl.playing && tl.following && self.views[idx].presented_time().is_none()
            && self.boot_at.elapsed() < Duration::from_secs(8) { return; }
        // Prioritize the active playing station over speculative work during camera motion.
        if self.gesture_live && !(idx == self.active && tl.playing
            && (wxdata::sites::is_nexrad(&site) || wxdata::tdwr::is_tdwr(&site))) {
            return;
        }
        if prefetch_slots(&mut book(&self.prefetching), Instant::now()) >= RadarLimits::current(&self.settings).prefetch {
            return;
        }
        // Keep the cache's LRU touches, but avoid cloning every identifier and
        // re-locking the prefetch book per scan when this loop is already warm.
        let pane = &self.views[idx];
        let mut wanted = Vec::new();
        let consider = |index: usize| {
            let Some(id) = tl.frames.get(index) else { return; };
            let name = id.name();
            if !name.ends_with("_LIVE") && self.scan_cache.get(name).is_none() && !pane.has_decoded_frame(name) {
                wanted.push(id.clone());
            }
        };
        if tl.starting_live_loop {
            tl.live_start_frames().for_each(consider);
        } else if tl.playing {
            let latest = tl.live_start_frames();
            let new = tl.buffered_live_frames().map_or(latest.end..latest.end, |lap| latest.start.max(lap.end)..latest.end);
            tl.playback_successors(true)
                .take((tl.speed.ceil() as usize * 2).clamp(6, 24))
                .chain(new)
                .for_each(consider)
        } else {
            SCRUB_PREFETCH_OFFSETS.iter()
                .filter_map(|d| tl.playhead.checked_add_signed(*d))
                .for_each(consider)
        };
        for id in wanted {
            if !self.spawn_prefetch(idx, id, &site, ctx) { break; }
        }
    }

    /// Start one frame download into the scan cache, unless it is already cached or in flight.
    pub(super) fn spawn_prefetch(&mut self, idx: usize, id: Identifier, site: &str, ctx: &egui::Context) -> bool {
        let name = id.name().to_string();
        let mut jobs = book(&self.prefetching);
        let now = Instant::now();
        if prefetch_slots(&mut jobs, now) >= RadarLimits::current(&self.settings).prefetch { return false; }
        if name.ends_with("_LIVE") || self.scan_cache.get(&name).is_some() || self.views[idx].has_decoded_frame(&name)
            || jobs.contains_key(&name) || self.views.iter().any(|pane| {
                pane.frame_request.pending_name() == Some(name.as_str()) || pane.frame_retry.as_ref()
                    .is_some_and(|(failed, at)| failed == &name && now < *at)
            }) {
            return true;
        }
        let mut request = crate::frame_request::Request::default();
        let generation = request.start(name.clone());
        jobs.insert(name.clone(), Prefetch { started: now, site: site.to_string(), request, retry_after: None });
        drop(jobs);
        let tx = self.msg_tx.clone();
        let backoff = wxdata::sites::is_nexrad(site) || wxdata::tdwr::is_tdwr(site);
        let (site, ctx) = (site.to_string(), ctx.clone());
        let http = self.http.clone();
        let view = idx;
        let loads = self.scan_loads.clone();
        let slot = self.prefetching.clone();
        let handle = self.spawner.spawn_abortable(async move {
            let name = id.name().to_string();
            let fetched = wxdata::task::timeout(
                VOLUME_TIMEOUT,
                async {
                    if wxdata::level3::is_base_frame(id.name()) {
                        return wxdata::level3::fetch_base_frame(&http, &id).await.map(Arc::new);
                    }
                    match wxdata::sites::network(&site) {
                        wxdata::sites::Network::Tdwr => crate::volume::prefetch_tdwr_archive(&http, &id).await.map(Arc::new),
                        wxdata::sites::Network::Dwd => wxdata::dwd::fetch_volume_at(&http, &id).await.map(|(_, _, scan)| Arc::new(scan)),
                        wxdata::sites::Network::Opera => wxdata::opera::fetch_volume_at(&http, &id).await.map(|(_, _, scan)| Arc::new(scan)),
                        wxdata::sites::Network::Nexrad => crate::volume::shared_scan(&loads, id, false, |_| {}).await,
                    }
                },
            )
            .await
            .unwrap_or_else(Err);
            let failed = fetched.is_err();
            match fetched {
                Ok(scan) => {
                    let _ = tx.send(DataMsg::Prefetched {
                        view,
                        site,
                        name: name.clone(),
                        scan,
                    });
                }
                Err(e) => log::debug!("prefetch failed: {e}"),
            }
            // Failures release the slot immediately and leave a timestamp to bound retries.
            let mut jobs = book(&slot);
            if let Some(job) = jobs.get_mut(&name).filter(|job| job.request.matches(&name, generation)) {
                if failed && backoff {
                    job.retry_after = Some(Instant::now() + FRAME_RETRY_BACKOFF);
                } else {
                    jobs.remove(&name);
                }
            }
            drop(jobs);
            ctx.request_repaint();
        });
        let mut jobs = book(&self.prefetching);
        if let Some(job) = jobs.get_mut(&name).filter(|job| job.retry_after.is_none() && job.request.matches(&name, generation)) {
            job.request.attach(generation, handle);
        } else { handle.abort(); }
        true
    }

    /// Fill the loop window *backwards* from the head, for browser auto-play and its growing tail.
    ///
    /// Ordinary prefetch only looks ahead of the playhead, which is the right thing once a loop is
    /// running and useless before one starts: at the live head there is nothing ahead. This walks
    /// back from the newest frame instead, under the same in-flight budget, so the visitor's first
    /// volume is the current one and the recent past fills in behind it.
    fn backfill_loop_frames(&mut self, idx: usize, ctx: &egui::Context) {
        // Let the head arrive before history competes for its download and decode slots.
        if self.gesture_live || self.views[idx].volume.is_none() || self.views[idx].retained_station.is_some()
            || (self.views[idx].presented_time().is_none() && self.boot_at.elapsed() < Duration::from_secs(8)) {
            return;
        }
        if prefetch_slots(&mut book(&self.prefetching), Instant::now()) >= RadarLimits::current(&self.settings).prefetch {
            return;
        }
        let Some(site) = self.views[idx].site.clone() else {
            return;
        };
        let live_limit = self.live_loop_limit(idx);
        let tl = &self.views[idx].timeline;
        let window = tl.requested_window(self.settings.live_loop_minutes, self.settings.live_loop_frames)
            .clamp(1, live_limit);
        let start = tl.frames.len().saturating_sub(window);
        let tail: Vec<Identifier> = tl.frames[start..].iter().rev().cloned().collect();
        for id in tail {
            if !self.spawn_prefetch(idx, id, &site, ctx) { break; }
        }
    }

    /// Download a specific archive volume (a scrubbed timeline frame), routed to `view_idx`.
    fn spawn_frame_fetch(&mut self, view_idx: usize, site: String, id: Identifier, ctx: egui::Context) {
        let pane = &self.views[view_idx];
        let loads = self.scan_loads.clone();
        let retry_dwd = wxdata::dwd::is_dwd(&site) && pane.failed_frame.as_deref() == Some(id.name());
        let tdwr_retry = pane.volume.as_ref().filter(|volume| volume.name == id.name())
            .zip(pane.tdwr_archive_retry)
            .map(|(volume, (missing, _))| (Arc::clone(&volume.scan), missing));
        let generation = self.views[view_idx].frame_request.start(id.name().to_string());
        self.views[view_idx].load_phase = None;
        let tx = self.msg_tx.clone();
        let http = self.http.clone();
        let handle = self.spawner.spawn_abortable(async move {
            if retry_dwd { wxdata::task::sleep(Duration::from_secs(10)).await; }
            let name = id.name().to_string();
            // The `Err` arm is what matters here: it clears the pane's `loading` flag. Without a
            // deadline a swallowed request never took either arm, and a pane stuck on `loading`
            // stops polling for the rest of the session.
            let fetched = wxdata::task::timeout(VOLUME_TIMEOUT, async {
                let time = id.date_time().ok_or_else(|| anyhow::anyhow!("Radar frame {name} has no valid timestamp"))?;
                if wxdata::level3::is_base_frame(id.name()) {
                    return wxdata::level3::fetch_base_frame(&http, &id).await.map(|scan| (time, Arc::new(scan), 0));
                }
                let (scan, missing) = match wxdata::sites::network(&site) {
                    wxdata::sites::Network::Tdwr => {
                        let retry = tdwr_retry.as_ref().map(|(scan, missing)| (scan.as_ref(), *missing));
                        crate::volume::fetch_tdwr_archive(&http, &id, retry).await
                            .map(|(_, _, scan, missing)| (Arc::new(scan), missing))
                    }
                    wxdata::sites::Network::Dwd => wxdata::dwd::fetch_volume_at(&http, &id).await.map(|(_, _, scan)| (Arc::new(scan), 0)),
                    wxdata::sites::Network::Opera => wxdata::opera::fetch_volume_at(&http, &id).await.map(|(_, _, scan)| (Arc::new(scan), 0)),
                    wxdata::sites::Network::Nexrad => {
                        let (tx, ctx, site, name) = (tx.clone(), ctx.clone(), site.clone(), name.clone());
                        crate::volume::shared_scan(&loads, id, false, move |phase| {
                            let _ = tx.send(DataMsg::FramePhase { view: view_idx, site: site.clone(), name: name.clone(), generation, phase });
                            ctx.request_repaint();
                        }).await.map(|scan| (scan, 0))
                    }
                }?;
                Ok((time, scan, missing))
            })
            .await
            .unwrap_or_else(Err);
            let msg = match fetched {
                Ok((time, scan, missing_tdwr_products)) => DataMsg::Volume {
                        selected_frame: Some(generation),
                    view: view_idx,
                    site,
                    name,
                    time,
                    scan,
                    tdwr_revision: None,
                    missing_tdwr_products,
                },
                Err(e) => DataMsg::FrameError {
                    name,
                    generation,
                    view: view_idx,
                    site,
                    err: e.to_string(),
                },
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
        self.views[view_idx].frame_request.attach(generation, handle);
    }

    /// List the archive volumes for `site` on `date` (timeline frames).
    fn spawn_list_frames(&mut self, view_idx: usize, site: String, date: NaiveDate, ctx: egui::Context) {
        let identity = format!("{site}:{date}");
        let provider = if date < Utc::now().date_naive() - chrono::Duration::days(1) {
            level2::Level2Provider::S3
        } else if self.settings.radar_feed == crate::settings::RadarFeed::Automatic
            && self.views[view_idx].timeline.following {
            self.views[view_idx].feed_recovery.provider
        } else {
            self.settings.radar_feed.provider()
        };
        let pane = &mut self.views[view_idx];
        let hours = if pane.timeline.missing_tdwr_hours != 0
            && pane.timeline.frames_key.as_ref().is_some_and(|(station, day)| station == &site && *day == date) {
            pane.timeline.missing_tdwr_hours
        } else {
            wxdata::tdwr::ALL_ARCHIVE_HOURS
        };
        let generation = pane.list_request.start(identity.clone());
        let tx = self.msg_tx.clone();
        let http = self.http.clone();
        let handle = self.spawner.spawn_abortable(async move {
            let fetched = wxdata::task::timeout(VOLUME_TIMEOUT, async {
                match wxdata::sites::network(&site) {
                    wxdata::sites::Network::Tdwr => wxdata::tdwr::list_archive_hours(&http, &site, date, hours).await
                        .map(|listing| (listing.frames, Some(listing.missing_hours))),
                    wxdata::sites::Network::Dwd => wxdata::dwd::list_volumes(&http, &site, date).await.map(|frames| (frames, None)),
                    wxdata::sites::Network::Opera => wxdata::opera::list_volumes(&http, &site, date).await.map(|frames| (frames, None)),
                    wxdata::sites::Network::Nexrad => level2::list_volumes_from(&site, date, provider).await.map(|frames| (frames, None)),
                }
            }).await.unwrap_or_else(Err);
            let result = match fetched {
                Ok((frames, missing_tdwr_hours)) => DataMsg::Frames { view: view_idx, site, date, frames, missing_tdwr_hours },
                Err(error) => {
                    note_feed_error("Archive frame list", format!("{site} {date}: {error}"));
                    DataMsg::ListingFailed { view: view_idx, site, date }
                }
            };
            let _ = tx.send(DataMsg::Guarded { view: view_idx, site: identity, generation, head: false, result: Box::new(result) });
            ctx.request_repaint();
        });
        self.views[view_idx].list_request.attach(generation, handle);
    }
}
