use super::*;

const LEVEL2_DETAIL_ZOOM: f64 = 8.5;

impl HookEchoApp {
    pub(super) fn lightweight_waiting_for_fresh_radar(&self, idx: usize) -> bool {
        let view = &self.views[idx];
        LIGHTWEIGHT_VIEWER && view.show_radar && view.timeline.following
            && !self.lightweight_fresh_display(idx, view.presented_time())
    }

    pub(super) fn lightweight_fresh_display(&self, idx: usize, time: Option<DateTime<Utc>>) -> bool {
        let now = Utc::now();
        let Some(time) = time else { return false; };
        if wxdata::level3::base_time_is_fresh(now, time) { return true; }
        let pane = &self.views[idx];
        // A running loop can show older observations while a fresh scan remains available.
        pane.timeline.live_looping() && !pane.timeline.starting_live_loop
            && pane.timeline.frames.iter().rev().take_while(|id| id.date_time().is_some_and(|at|
                wxdata::level3::base_time_is_fresh(now, at)))
                .any(|id| self.scan_cache.contains(id.name()) || pane.has_decoded_frame(id.name()))
    }

    pub(super) fn lightweight_loop_minutes(&self) -> Option<u16> {
        if LIGHTWEIGHT_VIEWER { Some(15) } else { self.settings.live_loop_minutes }
    }

    pub(super) fn sync_lightweight_base_source(&mut self, idx: usize, ctx: &egui::Context, site_changed: bool) {
        if !LIGHTWEIGHT_VIEWER { return; }
        let pane = &self.views[idx];
        let eligible = !self.analyst_open && pane.show_radar && pane.timeline.following
            && pane.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
            && matches!(pane.moment, Moment::Reflectivity | Moment::Velocity);
        let detail = eligible && pane.camera.zoom >= LEVEL2_DETAIL_ZOOM;
        let detailed_volume = !site_changed && pane.preview_base_product.is_none() && pane.retained_station.is_none()
            && pane.volume.as_ref().is_some_and(|volume| !wxdata::level3::is_base_frame(&volume.name));
        let base = (eligible && !(detail && detailed_volume)).then_some(pane.moment);
        let pane = &mut self.views[idx];
        if !detail || site_changed {
            pane.level2_upgrade = None;
            pane.level2_candidates.clear();
        }
        if pane.preview_base_product != base {
            pane.preview_base_product = base;
            pane.recovered_provider();
            pane.head_request.cancel();
            pane.loading = false;
            pane.last_poll = None;
            pane.timeline.frames.clear();
            pane.timeline.playhead = 0;
            pane.timeline.buffered_live_end = None;
            pane.timeline.starting_live_loop = pane.timeline.following && pane.timeline.playing;
            if base.is_some() {
                pane.tilt = 0;
                pane.srv = false;
            }
        }
        if detail && base.is_some() && (pane.presented_time().is_some() || pane.fetch_failures > 0) && !site_changed {
            self.prepare_lightweight_detail(idx, ctx);
        }
    }

    fn prepare_lightweight_detail(&mut self, idx: usize, ctx: &egui::Context) {
        let pane = &mut self.views[idx];
        let Some(site) = pane.site.clone() else { return; };
        if let Some((_, _, receiver)) = &pane.level2_upgrade {
            if let Ok(frames) = receiver.try_recv() {
                pane.level2_candidates = frames;
            }
        }
        if pane.level2_candidates.is_empty()
            && pane.level2_upgrade.as_ref().is_none_or(|(_, at, _)| at.elapsed() >= Duration::from_secs(45))
        {
            let (send, receive) = std::sync::mpsc::channel();
            pane.level2_upgrade = Some((site.clone(), Instant::now(), receive));
            let provider = self.settings.radar_feed.provider();
            let ctx = ctx.clone();
            let request_site = site.clone();
            self.spawner.spawn(async move {
                let frames = level2::latest_identifiers_from(&request_site, 8, provider).await.unwrap_or_default();
                let mut frames: Vec<_> = frames.into_iter().filter(|id|
                    id.date_time().is_some_and(|time| wxdata::level3::base_time_is_fresh(Utc::now(), time))).collect();
                frames.sort_unstable();
                let _ = send.send(frames);
                ctx.request_repaint();
            });
        }
        if pane.level2_candidates.is_empty() { return; }
        let frames = pane.level2_candidates.clone();
        if frames.last().and_then(Identifier::date_time).is_none_or(|time|
            !wxdata::level3::base_time_is_fresh(Utc::now(), time))
        {
            pane.level2_candidates.clear();
            return;
        }
        for id in frames.iter().rev().cloned() {
            if !self.spawn_prefetch(idx, id, &site, ctx) { break; }
        }
        let pane = &self.views[idx];
        if pane.timeline.playing && pane.timeline.frames.len() > 1 && pane.presented_time().is_some()
            && !pane.timeline.at_loop_end() { return; }
        if !frames.iter().all(|frame| self.scan_cache.contains(frame.name())) { return; }
        let Some(newest) = frames.last().cloned() else { return; };
        let Some(time) = newest.date_time() else { return; };
        let Some(scan) = self.scan_cache.get(newest.name()).cloned() else { return; };
        let pane = &mut self.views[idx];
        pane.preview_base_product = None;
        pane.level2_upgrade = None;
        pane.level2_candidates.clear();
        pane.head_request.cancel();
        pane.recovered_provider();
        pane.timeline.date = time.date_naive();
        pane.timeline.set_frames(frames, (site, time.date_naive()));
        pane.timeline.playhead = pane.timeline.frames.len() - 1;
        pane.timeline.buffered_live_end = None;
        pane.last_poll = Some(Instant::now());
        pane.loading = false;
        pane.show_volume(scan, newest.name().into(), time);
        pane.refresh_moments();
        self.pane_upload_tokens.insert(idx, 0);
    }

    pub(super) fn spawn_lightweight_base_head(
        &mut self, view: usize, site: String, moment: Moment, current: Option<String>, ctx: egui::Context,
    ) {
        let generation = self.views[view].head_request.start(site.clone());
        let http = self.http.clone();
        let tx = self.msg_tx.clone();
        let handle = self.spawner.spawn_abortable(async move {
            let now = Utc::now();
            let cached = async {
                if current.is_none() {
                    if let Some((id, scan)) = wxdata::level3::cached_base_frame(&site, moment, now).await {
                        let _ = tx.send(DataMsg::Prefetched { view, site: site.clone(), name: id.name().into(), scan });
                        ctx.request_repaint();
                    }
                }
            };
            let online = async {
                let result = async {
                    let frames = wxdata::level3::list_base_frames(&http, &site, moment, now).await?;
                    let newest = frames.last().cloned().ok_or_else(|| anyhow::anyhow!("Waiting for fresh radar"))?;
                    let _ = tx.send(DataMsg::BaseFrames { view, site: site.clone(), generation, frames });
                    if current.as_deref() == Some(newest.name()) {
                        return Ok::<_, anyhow::Error>(DataMsg::UpToDate { view, site: site.clone() });
                    }
                    let time = newest.date_time().ok_or_else(|| anyhow::anyhow!("Invalid Level III timestamp"))?;
                    let scan = wxdata::level3::fetch_base_frame(&http, &newest).await?;
                    Ok(DataMsg::Volume {
                        selected_frame: None, view, site: site.clone(), name: newest.name().into(), time, scan,
                        tdwr_revision: None, missing_tdwr_products: 0,
                    })
                }.await.unwrap_or_else(|err| DataMsg::Error { view, site: site.clone(), err: err.to_string() });
                let _ = tx.send(DataMsg::Guarded { view, site: site.clone(), generation, head: true, result: Box::new(result) });
                ctx.request_repaint();
            };
            futures_util::future::join(cached, online).await;
        });
        self.views[view].head_request.attach(generation, handle);
    }
}
