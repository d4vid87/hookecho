use super::*;

pub(super) enum DataMsg {
    Head { view: usize, site: String, provider: level2::Level2Provider, observation_time: Option<DateTime<Utc>>, result: Box<DataMsg> },
    BaseFrames { view: usize, site: String, generation: u64, frames: Vec<Identifier>, cached: bool },
    ListingFailed { view: usize, site: String, date: NaiveDate },
    Guarded { view: usize, site: String, generation: u64, head: bool, result: Box<DataMsg> },
    FramePhase { view: usize, site: String, name: String, generation: u64, phase: level2::LoadPhase },
    FrameError { view: usize, site: String, name: String, generation: u64, err: String },
    Volume {
        selected_frame: Option<u64>,
        view: usize,
        site: String,
        name: String,
        time: DateTime<Utc>,
        scan: Arc<Scan>,
        tdwr_revision: Option<String>,
        missing_tdwr_products: u8,
    },
    /// A live radial-block update (merged full volume) from the chunk streamer.
    Live {
        view: usize,
        site: String,
        gen: u64,
        name: String,
        time: DateTime<Utc>,
        /// Already shared with the streaming task's running volume (see `live::Update`).
        scan: Arc<Scan>,
        changed: Vec<f32>,
        status: live::ScanStatus,
    },
    /// The live stream for `view` ended (error or clean exit); polling resumes.
    LiveEnded {
        view: usize,
        site: String,
        /// Stream generation — a stale end must not clear a newer stream's handle.
        gen: u64,
    },
    /// The archive volume listing for a site+date (timeline frames).
    Frames {
        view: usize,
        site: String,
        date: NaiveDate,
        frames: Vec<Identifier>,
        missing_tdwr_hours: Option<u32>,
    },
    UpToDate {
        view: usize,
        site: String,
    },
    /// A loop frame fetched ahead of the playhead. Goes into the scan cache and nowhere else —
    /// showing it would jump the display forward.
    Prefetched {
        view: usize,
        site: String,
        name: String,
        scan: Arc<Scan>,
    },
    Error {
        view: usize,
        site: String,
        err: String,
    },
}

pub(super) fn live_update_is_current(
    stream: Option<&(usize, String, u64)>,
    view: usize,
    site: &str,
    gen: u64,
) -> bool {
    stream.is_some_and(|(active_view, active_site, active_gen)| {
        *active_view == view && active_site == site && *active_gen == gen
    })
}

impl DataMsg {
    pub(super) fn has_consumer(&self, views: &[MapView]) -> bool {
        if matches!(self, Self::Prefetched { .. }) {
            views.iter().any(|view| view.site.as_deref() == Some(self.site()))
        } else {
            views.get(self.view()).is_some_and(|view| view.site.as_deref() == Some(self.site()))
        }
    }

    pub(super) fn view(&self) -> usize {
        match self {
            DataMsg::Head { view, .. }
            | DataMsg::BaseFrames { view, .. }
            | DataMsg::ListingFailed { view, .. }
            | DataMsg::Guarded { view, .. }
            | DataMsg::Volume { view, .. }
            | DataMsg::Live { view, .. }
            | DataMsg::LiveEnded { view, .. }
            | DataMsg::Frames { view, .. }
            | DataMsg::UpToDate { view, .. }
            | DataMsg::Prefetched { view, .. }
            | DataMsg::FramePhase { view, .. }
            | DataMsg::FrameError { view, .. }
            | DataMsg::Error { view, .. } => *view,
        }
    }
    pub(super) fn site(&self) -> &str {
        match self {
            DataMsg::Head { site, .. }
            | DataMsg::BaseFrames { site, .. }
            | DataMsg::ListingFailed { site, .. }
            | DataMsg::Guarded { site, .. }
            | DataMsg::Volume { site, .. }
            | DataMsg::Live { site, .. }
            | DataMsg::LiveEnded { site, .. }
            | DataMsg::Frames { site, .. }
            | DataMsg::UpToDate { site, .. }
            | DataMsg::Prefetched { site, .. }
            | DataMsg::FramePhase { site, .. }
            | DataMsg::FrameError { site, .. }
            | DataMsg::Error { site, .. } => site,
        }
    }
}

impl HookEchoApp {
    /// Spawn a background fetch of the latest volume for `site`, routed back to `view_idx`.
    /// `current_name = None` forces a re-download even if the newest volume is unchanged.
    pub(super) fn spawn_fetch(
        &mut self,
        view_idx: usize,
        site: String,
        current_name: Option<String>,
        ctx: egui::Context,
    ) {
        if let Some(moment) = self.views[view_idx].preview_base_product {
            self.spawn_lightweight_base_head(view_idx, site, moment, current_name, ctx);
            return;
        }
        let generation = self.views[view_idx].head_request.start(site.clone());
        let request_site = site.clone();
        let current_tdwr_revision = self.views[view_idx].tdwr_revision.clone();
        let current_observation_time = self.views[view_idx].volume.as_ref()
            .filter(|volume| current_name.as_deref() == Some(volume.name.as_str()))
            .and_then(|volume| newest_radial_time(&volume.scan));
        let automatic = self.settings.radar_feed == crate::settings::RadarFeed::Automatic
            && self.views[view_idx].timeline.following;
        let provider = if automatic { self.views[view_idx].feed_recovery.requested() }
            else { self.settings.radar_feed.provider() };
        let tx = self.msg_tx.clone();
        let network = wxdata::sites::network(&site);
        if network != wxdata::sites::Network::Nexrad {
            // None of these has a Level 2 feed: each live poll synthesizes the newest TDWR
            // Level 3 products or assembles the newest DWD/OPERA ODIM files. TDWR also has a
            // timestamped Level 3 archive for timeline playback.
            let http = self.http.clone();
            let handle = self.spawner.spawn_abortable(async move {
                use wxdata::sites::Network;
                // Each of these asks its feed what the newest volume is *before* downloading it,
                // and answers `None` when that is what we are already showing. The NEXRAD path
                // below has always worked this way — it lists, then compares, then downloads;
                // these three used to download the whole volume and compare afterwards, which on
                // DWD meant ~50 requests and ~2 MB discarded on nine polls out of ten.
                let cur = current_name.as_deref();
                let fetched = match network {
                    Network::Dwd => wxdata::dwd::fetch_volume(&http, &site, cur).await
                        .map(|result| result.map(|(name, time, scan)| (name, time, scan, None))),
                    Network::Opera => wxdata::opera::fetch_volume(&http, &site, cur).await
                        .map(|result| result.map(|(name, time, scan)| (name, time, scan, None))),
                    Network::Tdwr | Network::Nexrad => {
                        wxdata::tdwr::fetch_volume(&http, &site, cur, current_tdwr_revision.as_deref()).await
                            .map(|result| result.map(|(name, time, scan, revision)| (name, time, scan, Some(revision))))
                    }
                };
                let msg = match fetched {
                    Ok(None) => DataMsg::UpToDate {
                        view: view_idx,
                        site,
                    },
                    // A feed that hands back the name we already hold anyway — a probe that could
                    // not decode, say — is still up to date.
                    Ok(Some((name, _, _, _))) if network != Network::Tdwr && current_name.as_deref() == Some(name.as_str()) => {
                        DataMsg::UpToDate {
                            view: view_idx,
                            site,
                        }
                    }
                    Ok(Some((name, time, scan, tdwr_revision))) => DataMsg::Volume {
                        selected_frame: None,
                        view: view_idx,
                        site,
                        name,
                        time,
                        scan: Arc::new(scan),
                        tdwr_revision,
                        missing_tdwr_products: 0,
                    },
                    Err(e) => DataMsg::Error {
                        view: view_idx,
                        site,
                        err: e.to_string(),
                    },
                };
                let _ = tx.send(DataMsg::Guarded { view: view_idx, site: request_site, generation, head: true, result: Box::new(msg) });
                ctx.request_repaint();
            });
            self.views[view_idx].head_request.attach(generation, handle);
            return;
        }
        let loads = self.scan_loads.clone();
        let handle = self.spawner.spawn_abortable(async move {
            let timeout_site = site.clone();
            // Ask for two so a damaged or unavailable newest archive can fall back one volume.
            let msg = wxdata::task::timeout(VOLUME_TIMEOUT, async {
                match level2::latest_identifiers_from(&site, 2, provider).await.map(|mut v| {
                let first = v.remove(0);
                (first, v.pop())
                }) {
                Ok((id, prev)) => {
                    let name = id.name().to_string();
                    if current_name.as_deref() == Some(name.as_str()) {
                        DataMsg::UpToDate {
                            view: view_idx,
                            site,
                        }
                    } else {
                        let Some(time) = id.date_time() else {
                            return DataMsg::Error { view: view_idx, site, err: format!("Radar frame {name} has no valid timestamp") };
                        };
                        // This fetch owns the response; display logic decides whether it advances
                        // the buffered partial before admitting it as the completed head.
                        let fetched = match crate::volume::shared_scan(&loads, id, true, |_| {}).await {
                            Ok(scan) => Ok((name.clone(), time, scan)),
                            Err(e) => match prev {
                                // Only worth retrying when there IS an older volume and we're not
                                // already showing it.
                                Some(p) if current_name.as_deref() != Some(p.name()) && p.date_time().is_some() => {
                                    let pname = p.name().to_string();
                                    let ptime = p.date_time().expect("checked fallback timestamp");
                                    log::debug!(
                                        "newest volume unusable ({e}); falling back to {pname}"
                                    );
                                    crate::volume::shared_scan(&loads, p, true, |_| {})
                                        .await
                                        .map(|scan| (pname, ptime, scan))
                                        .map_err(|_| e)
                                }
                                _ => Err(e),
                            },
                        };
                        match fetched {
                            Ok((name, time, scan)) => DataMsg::Volume {
                        selected_frame: None,
                                view: view_idx,
                                site,
                                name,
                                time,
                                scan,
                                tdwr_revision: None,
                                missing_tdwr_products: 0,
                            },
                            Err(e) => DataMsg::Error {
                                view: view_idx,
                                site,
                                err: e.to_string(),
                            },
                        }
                    }
                }
                Err(e) => DataMsg::Error {
                    view: view_idx,
                    site,
                    err: e.to_string(),
                },
                }
            }).await.unwrap_or_else(|e| DataMsg::Error {
                view: view_idx,
                site: timeout_site,
                err: e.to_string(),
            });
            let msg = if automatic {
                let observation_time = match &msg {
                    DataMsg::Volume { scan, .. } => newest_radial_time(scan),
                    DataMsg::UpToDate { .. } => current_observation_time,
                    _ => None,
                };
                DataMsg::Head { view: view_idx, site: request_site.clone(), provider, observation_time, result: Box::new(msg) }
            } else { msg };
            let _ = tx.send(DataMsg::Guarded { view: view_idx, site: request_site, generation, head: true, result: Box::new(msg) });
            ctx.request_repaint();
        });
        self.views[view_idx].head_request.attach(generation, handle);
    }

    /// Available live replay frames for the active platform and current radar payload. Browser
    /// scans vary substantially by site/VCP; a fixed four-frame ceiling wastes the existing
    /// memory budget on small volumes, while a fixed larger ceiling can thrash on large ones.
    pub(crate) fn live_loop_limit(&mut self, idx: usize) -> usize {
        let limits = RadarLimits::current(&self.settings);
        let Some(pane) = self.views.get(idx) else { return limits.live_frames; };
        // An earlier Level II download must not shrink the phone's Level III
        // listing after switching products or returning from a full-volume grid.
        if cfg!(target_os = "android") && pane.preview_base_product.is_some() {
            return limits.live_frames;
        }
        let bytes = pane.largest_loop_scan.max(pane.volume.as_ref().filter(|_| pane.retained_station.is_none())
            .map_or(0, |volume| self.radar_memory.scan_bytes(&volume.scan)));
        if bytes == 0 && !cfg!(target_arch = "wasm32") { return limits.live_frames; }
        limits.live_window(bytes)
    }

    pub(super) fn trim_radar_memory(&mut self) {
        let mut bytes = self.radar_memory.bytes(self.scan_cache.iter().map(|(_, scan)| scan)
            .chain(self.views.iter().flat_map(|view| view.retained_scans())));
        self.radar_memory_highwater = self.radar_memory_highwater.max(bytes);
        let limits = RadarLimits::current(&self.settings);
        let cap = limits.payload_bytes;
        for view in &mut self.views { view.trim_binned_memory(limits.binned_bytes_per_pane); }
        if bytes <= cap { return; }
        while bytes > cap {
            let victim = self.scan_cache.iter().rev().find(|(_, scan)| Arc::strong_count(scan) == 1).map(|(key, _)| key.clone());
            if let Some(victim) = victim {
                self.scan_cache.pop(&victim);
                self.radar_cache_evictions += 1;
            } else if self.views.iter().any(MapView::has_recent_scans) {
                // Only discard prepared sweeps if unpinned scans could not recover the budget.
                for view in &mut self.views { view.forget_recent(); }
            } else { break; }
            bytes = self.radar_memory.bytes(self.scan_cache.iter().map(|(_, scan)| scan)
                .chain(self.views.iter().flat_map(|view| view.retained_scans())));
        }
    }

    pub(super) fn sync_radar_provider(&mut self) {
        let provider = self.settings.radar_feed;
        if provider == self.radar_provider { return; }
        self.radar_provider = provider;
        self.warmed_site = None;
        self.live_gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.live_stream = None;
        self.last_stream_attempt = None;
        self.linked_playback_wait = None;
        for (idx, view) in self.views.iter_mut().enumerate() {
            if !view.site.as_deref().is_some_and(wxdata::sites::is_nexrad) { continue; }
            view.reset_radar_provider();
            self.pane_shown.remove(&idx);
            self.pane_upload_tokens.insert(idx, 0);
        }
        // Source-tagged cache keys let existing prefetches finish without contaminating this feed.
    }

    pub(super) fn poll_messages(&mut self) {
        self.sync_radar_provider();
        self.drain_feed_errors();
        if !LIGHTWEIGHT_VIEWER { self.speak_visible_warnings(); }
        while let Ok(msg) = self.msg_rx.try_recv() {
            let msg = match msg {
                DataMsg::Guarded { view, site, generation, head, result } => {
                    let Some(pane) = self.views.get_mut(view) else { continue; };
                    let request = if head { &mut pane.head_request } else { &mut pane.list_request };
                    if !request.matches(&site, generation) { continue; }
                    request.cancel();
                    *result
                }
                msg => msg,
            };
            let idx = msg.view();
            // LiveEnded must be handled even after a site change (to drop the stream handle).
            if matches!(msg, DataMsg::LiveEnded { .. }) {
                if let DataMsg::LiveEnded { view, gen, .. } = msg {
                    if self
                        .live_stream
                        .as_ref()
                        .is_some_and(|(v, _, g)| *v == view && *g == gen)
                    {
                        self.live_stream = None;
                        if let Some(pane) = self.views.get_mut(view) {
                            // Do not wait out the normal cadence after a provider dies: fetch the
                            // complete archive object on this update and label retained data as
                            // fallback until a new stream update arrives.
                            pane.live_stream_ended();
                        }
                    }
                }
                continue;
            }
            if !msg.has_consumer(&self.views) {
                continue; // view gone or its site changed since the fetch spawned
            }
            let msg = match msg {
                DataMsg::Head { provider, observation_time, result, .. } => {
                    let pane = &mut self.views[idx];
                    if self.settings.radar_feed != crate::settings::RadarFeed::Automatic || !pane.timeline.following {
                        continue;
                    }
                    let retained = pane.volume.as_ref().filter(|volume|
                        pane.retained_station.is_none() && !wxdata::level3::is_base_frame(&volume.name))
                        .and_then(|volume| newest_radial_time(&volume.scan));
                    let success = matches!(*result, DataMsg::Volume { .. } | DataMsg::UpToDate { .. })
                        || matches!(result.as_ref(), DataMsg::Error { err, .. } if err.contains("missing coverage pattern"));
                    let decision = pane.feed_recovery.observe(provider, success, observation_time, retained, Utc::now(), Instant::now());
                    if decision.retry { pane.last_poll = None; }
                    if decision.switched { pane.recovered_provider(); }
                    if success && decision.accept { pane.error = None; }
                    if !decision.accept {
                        pane.loading = false;
                        pane.load_phase = None;
                        continue;
                    }
                    *result
                }
                msg => msg,
            };
            match msg {
                DataMsg::FramePhase { view, name, generation, phase, .. } => {
                    if self.views[view].frame_request.matches(&name, generation) && frame_result_is_current(&self.views[view].timeline, &name) { self.views[view].load_phase = Some(phase); }
                }
                DataMsg::FrameError { view, name, generation, err, .. } => {
                    if self.views[view].frame_request.matches(&name, generation) && frame_result_is_current(&self.views[view].timeline, &name) {
                        let pane = &mut self.views[view];
                        if pane.volume.as_ref().is_some_and(|volume| volume.name == name) {
                            if let Some((_, retry_at)) = &mut pane.tdwr_archive_retry {
                                // A timed-out retry leaves the already visible sweeps usable.
                                *retry_at = Instant::now() + TDWR_ARCHIVE_RETRY;
                                pane.loading = false;
                                pane.load_phase = None;
                                pane.frame_request.cancel();
                                continue;
                            }
                        }
                        self.views[view].loading = false;
                        self.views[view].load_phase = None;
                        self.views[view].frame_request.cancel();
                        self.views[view].note_frame_status(name.clone(), crate::timeline::FrameStatus::Unavailable);
                        if self.views[view].site.as_deref().is_some_and(|site| wxdata::sites::is_nexrad(site) || wxdata::tdwr::is_tdwr(site)) {
                            self.views[view].frame_retry = Some((name.clone(), Instant::now() + FRAME_RETRY_BACKOFF));
                        }
                        self.views[view].failed_frame = Some(name);
                        self.views[view].error = Some(err);
                    }
                }
                DataMsg::Volume {
                    view,
                    name,
                    time,
                    scan,
                    tdwr_revision,
                    missing_tdwr_products,
                    selected_frame,
                    ..
                } => {
                    let comparing = selected_frame.is_none() && self.radar_blink_holds(view);
                    let bytes = self.radar_memory.scan_bytes(&scan);
                    if missing_tdwr_products == 0 && !wxdata::dwd::is_partial_frame(&name) {
                        self.scan_cache.put(name.clone(), Arc::clone(&scan));
                    }
                    let v = &mut self.views[view];
                    v.largest_loop_scan = v.largest_loop_scan.max(bytes);
                    if selected_frame.is_none() {
                        if let Some(head) = &v.live_head {
                            if head.status.volume_start_ms.is_some_and(|start| time.timestamp_millis() < start)
                                || newest_radial_time(&scan).is_none_or(|at| at < head.time) {
                                v.loading = false;
                                v.load_phase = None;
                                continue; // completed history can be cached, but cannot roll back the live head
                            }
                            if let Some(slot) = v.timeline.frames.iter_mut().find(|frame| frame.name().ends_with("_LIVE")) {
                                *slot = Identifier::new(name.clone());
                            }
                            v.live_head = None;
                        }
                    }
                    if let Some(generation) = selected_frame {
                        if !v.frame_request.matches(&name, generation) || !frame_result_is_current(&v.timeline, &name) { continue; }
                    } else if !v.timeline.following && v.timeline.current().is_some() && !frame_result_is_current(&v.timeline, &name) {
                        continue;
                    }
                    v.last_radar_receipt = Some(Instant::now());
                    if selected_frame.is_none() {
                        self.radar_inspection.observe_velocity(view, v, &scan, false, Utc::now());
                    }
                    if selected_frame.is_none() && tdwr_revision.is_some() {
                        v.tdwr_revision = tdwr_revision;
                        v.forget_recent_frame(&name);
                    }
                    let looping = v.timeline.live_looping();
                    // Append before painting so linked panes can request this scan immediately,
                    // including the first complete scan after UTC midnight.
                    if selected_frame.is_none() && v.timeline.following
                        && v.site.as_deref().is_some_and(|site| wxdata::sites::site_by_id(site).is_some())
                        && v.timeline.frames.last().is_none_or(|last| last.name() != name
                            && last.date_time().is_none_or(|last_time| time > last_time))
                    {
                        v.timeline.append_head(Identifier::new(name.clone()));
                    }
                    // While looping, the playhead frame owns the display. A live head update,
                    // including a same-name TDWR revision, belongs in the cache until playback
                    // reaches that frame.
                    let first_base = wxdata::level3::is_base_frame(&name) && v.volume.as_ref().is_none_or(|volume|
                        !wxdata::level3::is_base_frame(&volume.name)
                            || volume.name.rsplit_once('_').map(|(_, product)| product)
                                != name.rsplit_once('_').map(|(_, product)| product)
                            || v.retained_station.is_some());
                    let first_level2 = !wxdata::level3::is_base_frame(&name)
                        && v.volume.as_ref().is_some_and(|volume| wxdata::level3::is_base_frame(&volume.name));
                    let recovered_fresh = LIGHTWEIGHT_VIEWER && v.timeline.following
                        && v.presented_time().is_none()
                        && v.displayed_time().is_none_or(|at| !wxdata::level3::base_time_is_fresh(Utc::now(), at))
                        && wxdata::level3::base_time_is_fresh(Utc::now(), time);
                    if !(comparing || looping && selected_frame.is_none() && !first_base && !first_level2 && !recovered_fresh) {
                        let same_partial_scan = v.volume.as_ref().is_some_and(|volume| volume.name == name)
                            && v.tdwr_archive_retry.is_some_and(|(missing, _)| missing == missing_tdwr_products);
                        if same_partial_scan {
                            v.frame_request.cancel();
                        } else {
                            if v.retained_station.is_some() { self.pane_shown.remove(&view); }
                            v.show_volume(scan, name, time);
                            if recovered_fresh && selected_frame.is_none() && looping {
                                v.timeline.playhead = v.timeline.frames.len().saturating_sub(1);
                                v.timeline.buffered_live_end = None;
                                v.timeline.starting_live_loop = true;
                            }
                            // Invalidate the upload while the next sweep is prepared.
                            self.pane_upload_tokens.insert(view, 0);
                        }
                        v.tdwr_archive_retry = (missing_tdwr_products != 0)
                            .then(|| (missing_tdwr_products, Instant::now() + TDWR_ARCHIVE_RETRY));
                    }
                    v.loading = false;
                    v.error = None;
                    v.fetch_failures = 0;
                    v.clamp_tilt();
                    v.refresh_moments();
                    self.scan_chime(view, time);
                }
                DataMsg::ListingFailed { view, date, .. } => {
                    let pane = &mut self.views[view];
                    pane.timeline.listing = false;
                    if pane.timeline.date == date { pane.last_list_failure = Some(Instant::now()); }
                }
                DataMsg::BaseFrames { view, site, generation, mut frames, cached } => {
                    let v = &mut self.views[view];
                    if !v.head_request.matches(&site, generation) || !v.timeline.following { continue; }
                    // Never let a slow local read replace a newer listing.
                    if cached && !v.timeline.frames.is_empty() { continue; }
                    if v.timeline.playing {
                        let cutoff = Utc::now() - chrono::Duration::minutes(30);
                        frames.extend(v.timeline.frames.iter()
                            .filter(|id| id.date_time().is_some_and(|time| time >= cutoff)).cloned());
                        frames.sort_unstable();
                        frames.dedup();
                    }
                    v.timeline.set_frames(frames, (site, v.timeline.date));
                }
                DataMsg::Frames {
                    view,
                    site,
                    date,
                    frames,
                    missing_tdwr_hours,
                } => {
                    let v = &mut self.views[view];
                    v.timeline.listing = false;
                    if v.timeline.date == date && v.site.as_deref() == Some(site.as_str()) {
                        v.last_list_failure = missing_tdwr_hours.filter(|hours| *hours != 0).map(|_| Instant::now());
                        if let Some(hours) = missing_tdwr_hours {
                            v.timeline.set_tdwr_frames(frames, (site, date), hours);
                        } else {
                            v.timeline.set_frames(frames, (site, date));
                        }
                        if v.live_head_id().is_some_and(|head| !v.timeline.frames.contains(&head)) {
                            v.live_head = None;
                            v.last_poll = None; // the completed archive replaced the transient slot
                        }
                    }
                }
                DataMsg::Live {
                    view,
                    site,
                    gen,
                    name,
                    time,
                    scan,
                    changed,
                    status,
                    ..
                } => {
                    if self.settings.radar_feed != crate::settings::RadarFeed::Automatic
                        || self.views[view].preview_base_product.is_some()
                        || self.views[view].feed_recovery.requested() != level2::Level2Provider::S3
                        || !live_update_is_current(self.live_stream.as_ref(), view, &site, gen)
                    {
                        continue; // queued results from a replaced stream cannot overwrite the feed
                    }
                    let comparing = self.radar_blink_holds(view);
                    let v = &mut self.views[view];
                    if !v.receive_live(live::Update { name, time, scan, changed, status }) { continue; }
                    if let Some(head) = &v.live_head {
                        self.radar_inspection.observe_velocity(view, v, &head.scan, true, Utc::now());
                        wxdata::stats::radar_event("live_client_received", head.status.chunk_key.as_deref().unwrap_or(&head.name),
                            serde_json::json!({"pane": view, "generation": gen, "newest_radial_ms": time.timestamp_millis()}));
                    }
                    v.feed_recovery.live_received(time);
                    // A healthy stream pushes the poll deadline forward — this line IS the
                    // fallback: if the stream dies, interval polling resumes on schedule.
                    let received = Instant::now();
                    v.last_radar_receipt = Some(received);
                    v.last_poll = Some(received);
                    if !comparing && v.show_live_head_if_selected() {
                        self.pane_upload_tokens.insert(view, 0);
                        self.scan_chime(view, time);
                    }
                }
                DataMsg::UpToDate { view, .. } => {
                    self.views[view].station_ready();
                    self.views[view].loading = false;
                    self.views[view].fetch_failures = 0;
                }
                DataMsg::Prefetched { view, name, scan, site } => {
                    if !self.scan_cache.contains(&name) {
                        let bytes = self.radar_memory.scan_bytes(&scan);
                        for pane in self.views.iter_mut().filter(|pane| pane.loaded_site.as_deref() == Some(site.as_str())) {
                            pane.largest_loop_scan = pane.largest_loop_scan.max(bytes);
                        }
                        self.scan_cache.put(name.clone(), scan);
                    }
                    if let Some(pane) = self.views.get_mut(view).filter(|pane| pane.site.as_deref() == Some(site.as_str())) {
                        let first_matching_base = pane.preview_base_product.is_some_and(|moment|
                            wxdata::level3::is_base_frame_for(&name, moment) && (pane.retained_station.is_some()
                                || pane.volume.as_ref().is_none_or(|volume| !wxdata::level3::is_base_frame_for(&volume.name, moment))));
                        if first_matching_base && pane.timeline.following {
                            if let Some((scan, time)) = self.scan_cache.get(&name).cloned()
                                .zip(Identifier::new(name.clone()).date_time())
                                .filter(|(_, time)| wxdata::level3::base_time_is_fresh(Utc::now(), *time))
                            {
                                pane.show_volume(scan, name, time);
                                pane.clamp_tilt();
                                pane.refresh_moments();
                                self.pane_upload_tokens.insert(view, 0);
                            }
                        }
                    }
                }
                DataMsg::Error { view, err, site } => {
                    let v = &mut self.views[view];
                    if v.frame_request.pending_name().is_some() || (!v.timeline.following && v.timeline.current().is_some()) { continue; }
                    v.loading = false;
                    v.load_phase = None;
                    // The newest archive volume is published while the radar is still writing it,
                    // so the head can briefly lack its VCP message. That is a "not finished yet",
                    // not a failure: the next poll gets a complete file a minute later. Showing a
                    // red chip for it left the map looking broken while nothing was wrong.
                    if err.contains("missing coverage pattern") {
                        log::debug!("head volume not complete yet: {err}");
                    } else {
                        v.error = Some(err);
                        v.fetch_failures = v.fetch_failures.saturating_add(1);
                        let stale = v.volume.as_ref().is_none_or(|volume|
                            (chrono::Utc::now() - volume.time).num_minutes() >= 10);
                        if v.fetch_failures >= 3 && stale && v.timeline.following
                            && self.settings.radar_feed != crate::settings::RadarFeed::Automatic
                            && !(LIGHTWEIGHT_VIEWER && !self.analyst_open
                                && self.settings.radar_data_level != crate::settings::RadarDataLevel::Auto)
                            && !(LIGHTWEIGHT_VIEWER && self.analyst_open && self.link_times && view != self.active)
                            && wxdata::sites::is_nexrad(&site)
                        {
                            if let Some(next) = nearest_alternate_nexrad(&site) {
                                v.site = Some(next.clone());
                                v.failover_from = Some(site.clone());
                                v.fetch_failures = 0;
                                v.error = Some(format!(
                                    "{site} is stale — switched to {next} with the same product. Click to return."
                                ));
                            }
                        }
                    }
                }
                DataMsg::LiveEnded { .. } => unreachable!("handled above"),
                DataMsg::Guarded { .. } | DataMsg::Head { .. } => continue,
            }
        }
        self.trim_radar_memory();
    }

    /// Start/stop the live chunk stream for the active view. One stream at a time (the active
    /// view); a healthy stream starves interval polling, a dead one lets polling take over.
    /// Runs on the web too: the chunk objects are on a bucket that allows cross-origin reads, and
    /// the streamer's waits and backfill were already written without tokio.
    pub(super) fn manage_stream(&mut self, ctx: &egui::Context) {
        let idx = self.active;
        let (want, site, base) = {
            let v = &self.views[idx];
            // Following acquires live data even while playback shows history; scrubbing stops it.
            // Only WSR-88Ds have a Level 2 chunk stream to merge — asking for one downloads a
            // WSR-88D-shaped file that isn't there and decodes garbage.
            let want = v.timeline.following
                && v.preview_base_product.is_none()
                && v.volume.as_ref().is_some_and(|volume| !wxdata::level3::is_base_frame(&volume.name))
                && self.settings.radar_feed == crate::settings::RadarFeed::Automatic
                && v.feed_recovery.provider == level2::Level2Provider::S3
                && v.feed_recovery.probe.is_none()
                && v.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
                && v.retained_station.is_none();
            (
                want,
                v.site.clone(),
                // Shared with the pane: the streamer merges into a new Scan rather than mutating
                // this one, so it only needs a refcount, not the tens of MB a deep copy cost on
                // the UI thread at every stream start.
                v.live_head.as_ref().map(|head| Arc::clone(&head.scan))
                    .or_else(|| v.volume.as_ref().map(|vol| Arc::clone(&vol.scan))),
            )
        };

        // Abort an existing stream if it no longer matches the active view/site or isn't wanted.
        if let Some((sv, ss, _)) = &self.live_stream {
            if !want || *sv != idx || Some(ss.as_str()) != site.as_deref() {
                if let Some(owner) = self.views.get_mut(*sv) { owner.live_stream_ended(); }
                // ponytail: the cancelled stream notices within a second (its wait is sliced),
                // so a fast site switch overlaps two streams for about that long and at most
                // one in-flight chunk fetch. An abort channel if even that shows up.
                self.live_gen
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.live_stream = None;
                // A new site shouldn't inherit the old one's 60 s retry gate.
                self.last_stream_attempt = None;
                if self.settings.radar_feed != crate::settings::RadarFeed::Automatic
                    || self.views[idx].feed_recovery.probe.is_some() {
                    self.views[idx].last_poll = None;
                    self.views[idx].live_stream_ended();
                    ctx.request_repaint(); // archive poll on the next frame
                }
            }
        }

        if want && self.live_stream.is_none() {
            let due = self
                .last_stream_attempt
                .is_none_or(|t| t.elapsed().as_secs() >= 60);
            // `want` already implies both, but the two are computed a screen away from here.
            if let (true, Some(site), Some(base)) = (due, site, base) {
                self.last_stream_attempt = Some(Instant::now());
                let gen = self.live_gen.load(std::sync::atomic::Ordering::Relaxed);
                self.spawn_stream(idx, site.clone(), base, ctx.clone(), gen);
                self.live_stream = Some((idx, site, gen));
            }
        }
    }

    /// Spawn the live chunk streamer for `site`, routing merged volumes back to `view_idx`.
    ///
    /// `gen` is the generation this stream belongs to; it ends itself once the app has moved on.
    fn spawn_stream(
        &self,
        view_idx: usize,
        site: String,
        base: Arc<Scan>,
        ctx: egui::Context,
        gen: u64,
    ) {
        if self.settings.radar_feed != crate::settings::RadarFeed::Automatic { return; }
        let tx = self.msg_tx.clone();
        let live_gen = Arc::clone(&self.live_gen);
        let active = move || {
            live_gen.load(std::sync::atomic::Ordering::Relaxed) == gen
                && crate::platform::activity::is_active()
        };
        self.spawner.spawn(async move {
            let end_site = site.clone();
            let cb_tx = tx.clone();
            let cb_ctx = ctx.clone();
            let cb_site = site.clone();
            let provider = live::PUBLIC_PROVIDER;
            log::info!("{} started for {end_site}", provider.label());
            let res = provider.stream(site, base, active, move |u| {
                let _ = cb_tx.send(DataMsg::Live {
                    view: view_idx,
                    site: cb_site.clone(),
                    gen,
                    name: u.name,
                    time: u.time,
                    scan: u.scan,
                    changed: u.changed,
                    status: u.status,
                });
                cb_ctx.request_repaint();
            })
            .await;
            if let Err(e) = &res {
                log::warn!("live stream for {end_site} ended: {e}");
            }
            let _ = tx.send(DataMsg::LiveEnded {
                view: view_idx,
                site: end_site,
                gen,
            });
            ctx.request_repaint();
        });
    }
}
