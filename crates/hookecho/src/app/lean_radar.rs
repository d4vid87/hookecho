use super::*;
use crate::settings::RadarDataLevel;
use super::lean_chrome::detail;

const LEVEL2_DETAIL_ZOOM: f64 = 8.5;

// A pending full-volume decode can outlive a pinch back to the regional view.
// Keep base products stable on Android phones and Family Hub until Level II is requested.
fn auto_detail_zoom(zoom: f64, keep_base: bool) -> bool {
    !keep_base && zoom >= LEVEL2_DETAIL_ZOOM
}

fn supports_base_product(pane: &MapView, phone: bool) -> bool {
    pane.show_radar && (!phone || (pane.custom_product.is_none() && !pane.srv))
        && pane.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
        && matches!(pane.moment, Moment::Reflectivity | Moment::Velocity)
}

fn base_radar_eligible(pane: &MapView, analysis: bool, phone: bool) -> bool {
    // Scrubbing a phone's recent Level III scans pauses live following. Keep
    // that list until a real archive seek, station or product change.
    let t = &pane.timeline;
    let replay_base = phone && pane.preview_base_product == Some(pane.moment)
        && t.seek_target.is_none() && t.replay.is_none() && !t.cut_playback
        && t.frames_key.as_ref().is_some_and(|(site, date)| Some(site) == pane.site.as_ref() && *date == t.date)
        && t.current().is_some_and(|id| wxdata::level3::is_base_frame_for(id.name(), pane.moment));
    (!analysis || phone) && (t.following || replay_base) && supports_base_product(pane, phone)
}

impl RadarDataLevel {
    fn live_base_product(self, moment: Moment, detail_zoom: bool, detailed_volume: bool) -> Option<Moment> {
        match self {
            Self::LevelIII => Some(moment),
            Self::LevelII => None,
            Self::Auto => (!(detail_zoom && detailed_volume)).then_some(moment),
        }
    }
}

fn resize_lean_loop(view: &mut MapView, minutes: Option<u16>, count: usize, limit: usize) {
    let timeline = &mut view.timeline;
    if !timeline.following || timeline.replay.is_some() || timeline.quick_loop_active() { return; }
    let window = timeline.requested_window(minutes, count).clamp(1, limit);
    timeline.resize_live_window(window);
    if !view.site.as_deref().is_some_and(wxdata::sites::is_nexrad) { return; }

    // A pending Auto upgrade was prepared for the old window.
    view.level2_candidates.clear();
    view.level2_upgrade = None;
    let listed = &timeline.frames[..timeline.live_start_frames().end];
    if listed.len() >= limit { return; }
    let covered = match minutes {
        None => listed.len() >= window,
        Some(minutes) => listed.first().and_then(Identifier::date_time)
            .zip(listed.last().and_then(Identifier::date_time))
            .is_some_and(|(first, last)| last - first >= chrono::Duration::minutes(i64::from(minutes))),
    };
    if covered { return; }
    if view.preview_base_product.is_some() {
        view.last_poll = None;
    } else {
        // Auto promotes only its prepared Level II tail. Reuse the normal day listing
        // to extend it without discarding the current scans or moving to a different day.
        timeline.frames_key = None;
    }
}

impl HookEchoApp {
    pub(in crate::app) fn lean_loop_window_changed(&mut self) {
        for idx in 0..self.views.len() {
            let limit = self.live_loop_limit(idx);
            resize_lean_loop(&mut self.views[idx], self.settings.live_loop_minutes, self.settings.live_loop_frames, limit);
        }
    }

    pub(super) fn phone_base_pair(&self) -> bool {
        cfg!(target_os = "android") && self.phone_active && self.views.len() == 2
            && self.views.iter().all(|v| supports_base_product(v, true))
    }

    pub(super) fn lean_radar_source_control(&mut self, ui: &mut egui::Ui) {
        detail::heading(ui, egui_phosphor::regular::BROADCAST, "Radar source");
        let pane = &self.views[self.active];
        if !pane.site.as_deref().is_some_and(wxdata::sites::is_nexrad) {
            detail::hint(ui, "Source selection is available at NEXRAD sites.");
            return;
        }
        if !pane.timeline.following {
            detail::hint(ui, "Archive uses recorded Level II scans. Go live to choose a source.");
            return;
        }
        let previous = self.settings.radar_data_level;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
            for (level, name) in [
                (RadarDataLevel::Auto, "Automatic radar source"),
                (RadarDataLevel::LevelII, "Use Level II radar"),
                (RadarDataLevel::LevelIII, "Use Level III radar"),
            ] {
                if detail::option(ui, width, previous == level, name, level.label()) {
                    self.settings.radar_data_level = level;
                }
            }
        });
        let level = self.settings.radar_data_level;
        let displayed = pane.painted_nexrad_level();
        let mut status = if pane.fetch_failures > 0 && previous == level {
            let feed = if pane.preview_base_product.is_some() { "Level III" } else { "Level II" };
            format!("{feed} unavailable · retrying")
        } else if level != RadarDataLevel::Auto && displayed != Some(level) {
            format!("Loading {}", level.label())
        } else { String::new() };
        if let Some(displayed) = displayed {
            if !status.is_empty() { status.push_str(" · "); }
            status.push_str("Showing ");
            status.push_str(displayed.label());
        }
        detail::hint(ui, match level {
            RadarDataLevel::Auto if cfg!(target_os = "android") && self.phone_active =>
                "Auto keeps rain and velocity loops at the lowest tilt. Choose Level II for full scans.",
            RadarDataLevel::Auto if crate::family_hub() => "Auto uses Level III on Family Hub. Select Level II for full scans.",
            RadarDataLevel::Auto => "Starts with Level III and loads Level II as you zoom in.",
            RadarDataLevel::LevelII => "Full scans with multiple elevations.",
            RadarDataLevel::LevelIII => "Quick updates at the lowest elevation.",
        });
        if !status.is_empty() { detail::status(ui, &status); }
        if previous != level {
            self.settings_checked = None;
            self.request_settings_save();
        }
    }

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
        // A paused lap needs the same history as a playing one. Keep the
        // fresh-head requirement and never label an older held scan as live.
        pane.timeline.showing_loop_history()
            && pane.timeline.frames.iter().rev().take_while(|id| id.date_time().is_some_and(|at|
                wxdata::level3::base_time_is_fresh(now, at)))
                .any(|id| self.scan_cache.contains(id.name()) || pane.has_decoded_frame(id.name()))
    }

    pub(super) fn sync_lightweight_base_source(&mut self, idx: usize, ctx: &egui::Context, site_changed: bool) {
        if !LIGHTWEIGHT_VIEWER { return; }
        let pane = &self.views[idx];
        // Other analysis grids need a shared, full volume. The two base
        // products can use independent small scans aligned by acquisition time.
        let phone = cfg!(target_os = "android") && self.phone_active;
        let eligible = base_radar_eligible(pane, self.analyst_open, phone && (!self.analyst_open || self.phone_base_pair()));
        // A cross section needs a volume. Leave explicit source choices intact.
        let level = match (self.settings.layout, self.settings.radar_data_level) {
            (crate::workspace_style::Layout::Ascent, RadarDataLevel::Auto) if !self.phone_active => RadarDataLevel::LevelII,
            (_, level) => level,
        };
        let detail_zoom = auto_detail_zoom(pane.camera.zoom, crate::family_hub() || phone);
        let detail = eligible && level == RadarDataLevel::Auto && detail_zoom;
        let detailed_volume = !site_changed && pane.preview_base_product.is_none() && pane.retained_station.is_none()
            && pane.volume.as_ref().is_some_and(|volume| !wxdata::level3::is_base_frame(&volume.name));
        let base = if eligible { level.live_base_product(pane.moment, detail_zoom, detailed_volume) } else { None };
        let pane = &mut self.views[idx];
        if !detail || site_changed {
            pane.level2_upgrade = None;
            pane.level2_candidates.clear();
        }
        if pane.preview_base_product != base {
            if !pane.timeline.following && pane.timeline.seek_target.is_none() {
                pane.timeline.seek_target = pane.timeline.current().and_then(Identifier::date_time)
                    .filter(|time| time.date_naive() == pane.timeline.date);
            }
            pane.preview_base_product = base;
            pane.recovered_provider();
            pane.head_request.cancel();
            pane.loading = false;
            pane.last_poll = None;
            pane.timeline.frames.clear();
            pane.timeline.frames_key = None;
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
        let limit = self.live_loop_limit(idx).max(1);
        let minutes = self.settings.live_loop_minutes;
        let count = minutes.map_or(self.settings.live_loop_frames, usize::from).clamp(1, limit);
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
                let mut frames = level2::latest_identifiers_from(&request_site, count, provider).await.unwrap_or_default();
                frames.sort_unstable();
                if let Some((minutes, newest)) = minutes.zip(frames.last().and_then(Identifier::date_time)) {
                    let start = newest - chrono::Duration::minutes(i64::from(minutes));
                    frames.retain(|id| id.date_time().is_some_and(|time| time >= start));
                }
                let _ = send.send(frames);
                ctx.request_repaint();
            });
        }
        if pane.level2_candidates.is_empty() { return; }
        let start = pane.level2_candidates.len().saturating_sub(limit);
        let frames = pane.level2_candidates[start..].to_vec();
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
        let current = current.filter(|name| wxdata::level3::is_base_frame_for(name, moment));
        let minutes = self.settings.live_loop_minutes;
        let platform_limit = self.live_loop_limit(view);
        let max_frames = if minutes.is_some() { platform_limit } else {
            self.settings.live_loop_frames.clamp(1, platform_limit)
        };
        #[cfg(target_os = "android")]
        let resume_loop = self.autoplay_pending && self.views[view].timeline.frames.is_empty();
        let generation = self.views[view].head_request.start(site.clone());
        let http = self.http.clone();
        let tx = self.msg_tx.clone();
        let handle = self.spawner.spawn_abortable(async move {
            let now = Utc::now();
            let cached = async {
                if current.is_none() {
                    #[cfg(target_os = "android")]
                    if resume_loop {
                        let scans = wxdata::level3::cached_base_loop(&site, moment, now, minutes, max_frames).await;
                        if scans.is_empty() { return; }
                        // Send the newest scan first for the initial paint, then
                        // publish a chronological list once all scans are queued.
                        let mut frames = Vec::with_capacity(scans.len());
                        for (id, scan) in scans {
                            let _ = tx.send(DataMsg::Prefetched { view, site: site.clone(), name: id.name().into(), scan: Arc::new(scan) });
                            frames.push(id);
                        }
                        frames.reverse();
                        let _ = tx.send(DataMsg::BaseFrames { view, site: site.clone(), generation, frames, cached: true });
                        ctx.request_repaint();
                        return;
                    }
                    if let Some((id, scan)) = wxdata::level3::cached_base_frame(&site, moment, now).await {
                        let _ = tx.send(DataMsg::Prefetched { view, site: site.clone(), name: id.name().into(), scan: Arc::new(scan) });
                        ctx.request_repaint();
                    }
                }
            };
            let online = async {
                let result = async {
                    let frames = wxdata::level3::list_base_frames(&http, &site, moment, now, minutes, max_frames).await?;
                    let newest = frames.last().cloned().ok_or_else(|| anyhow::anyhow!("Waiting for fresh radar"))?;
                    let _ = tx.send(DataMsg::BaseFrames { view, site: site.clone(), generation, frames, cached: false });
                    if current.as_deref() == Some(newest.name()) {
                        return Ok::<_, anyhow::Error>(DataMsg::UpToDate { view, site: site.clone() });
                    }
                    let time = newest.date_time().ok_or_else(|| anyhow::anyhow!("Invalid Level III timestamp"))?;
                    let scan = wxdata::level3::fetch_base_frame(&http, &newest).await?;
                    Ok(DataMsg::Volume {
                        selected_frame: None, view, site: site.clone(), name: newest.name().into(), time, scan: Arc::new(scan),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn live_view() -> MapView {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.3, 35.3, 9.0));
        let frames = ["120000", "120500", "121000", "121500"].map(|time|
            Identifier::new(format!("KTLX20261001_{time}_V06")));
        let date = frames[0].date_time().unwrap().date_naive();
        view.timeline.date = date;
        view.timeline.live_window = frames.len();
        view.timeline.set_frames(frames.into(), ("KTLX".into(), date));
        view.last_poll = Some(Instant::now());
        view
    }

    #[test]
    fn extending_a_promoted_level2_loop_relists_only_if_the_tail_is_short() {
        let mut view = live_view();
        resize_lean_loop(&mut view, Some(15), 14, 20);
        assert!(view.timeline.frames_key.is_some());
        resize_lean_loop(&mut view, None, 14, 4);
        assert!(view.timeline.frames_key.is_some(), "device limit already met");
        resize_lean_loop(&mut view, None, 14, 20);
        assert!(view.timeline.frames_key.is_none());
        assert_eq!(view.timeline.frames.len(), 4);
        assert_eq!(view.timeline.live_window, 14);
        assert!(view.last_poll.is_some());
        assert!(!view.timeline.playing);

        let mut view = live_view();
        resize_lean_loop(&mut view, Some(30), 14, 20);
        assert!(view.timeline.frames_key.is_none(), "minute windows need older scans too");
    }

    #[test]
    fn expanding_a_preview_repolls_only_live_level3_and_discards_the_old_upgrade() {
        let mut view = live_view();
        view.preview_base_product = Some(Moment::Reflectivity);
        resize_lean_loop(&mut view, None, 2, 20);
        assert!(view.last_poll.is_some());
        view.level2_candidates = view.timeline.frames.clone();
        resize_lean_loop(&mut view, None, 8, 20);
        assert!(view.last_poll.is_none());
        assert!(view.level2_candidates.is_empty());
        assert!(view.timeline.frames_key.is_some());
    }

    #[test]
    fn resizing_a_live_loop_rebounds_playback_without_repinning_an_archive() {
        let mut view = live_view();
        view.timeline.playing = true;
        view.timeline.playhead = 0;
        view.timeline.sync_live_lap();
        resize_lean_loop(&mut view, None, 2, 20);
        assert_eq!(view.timeline.loop_bounds(), Some((2, 3)));
        assert_eq!(view.timeline.playhead, 2);
        assert!(view.timeline.playing);
        view.timeline.step(-1);
        resize_lean_loop(&mut view, None, 8, 20);
        assert_eq!(view.timeline.playhead, 1);
        assert!(view.timeline.frames_key.is_some());
        assert!(!view.timeline.following);
        assert!(!view.timeline.playing);
    }

    #[test]
    fn phone_can_compare_base_products_without_upgrading_the_loop() {
        let mut view = live_view();
        for moment in [Moment::Velocity, Moment::Reflectivity] {
            view.moment = moment;
            assert!(base_radar_eligible(&view, true, true));
            assert!(!base_radar_eligible(&view, true, false));
        }
        view.moment = Moment::SpectrumWidth;
        assert!(!base_radar_eligible(&view, true, true));
    }

    #[test]
    fn phone_scrub_keeps_the_loaded_base_scans_unless_an_archive_is_requested() {
        let mut view = live_view();
        view.preview_base_product = Some(Moment::Reflectivity);
        view.timeline.frames = ["120000", "120500", "121000"].map(|time|
            Identifier::new(format!("KTLX20261001_{time}_N0B"))).to_vec();
        view.timeline.scrub_to(1, 0.);
        assert!(!view.timeline.following);
        assert!(base_radar_eligible(&view, false, true));
        view.timeline.seek_target = view.timeline.frames[0].date_time();
        assert!(!base_radar_eligible(&view, false, true));
        view.timeline.seek_target = None;
        view.timeline.date = view.timeline.date.pred_opt().unwrap();
        assert!(!base_radar_eligible(&view, false, true));
    }

    #[test]
    fn family_hub_keeps_auto_stable_across_pinches_and_allows_explicit_full_scans() {
        for zoom in [8.0, 9.5, 4.0, 10.0] {
            let detail = auto_detail_zoom(zoom, true);
            assert!(!detail);
            assert_eq!(auto_detail_zoom(zoom, false), zoom >= LEVEL2_DETAIL_ZOOM);
            for moment in [Moment::Reflectivity, Moment::Velocity] {
                assert_eq!(RadarDataLevel::Auto.live_base_product(moment, detail, true), Some(moment));
                assert_eq!(RadarDataLevel::LevelII.live_base_product(moment, detail, true), None);
            }
        }
    }

    #[test]
    fn live_data_level_respects_manual_selection_and_auto_upgrade_readiness() {
        for moment in [Moment::Reflectivity, Moment::Velocity] {
            for zoomed in [false, true] {
                for ready in [false, true] {
                    assert_eq!(RadarDataLevel::LevelIII.live_base_product(moment, zoomed, ready), Some(moment));
                    assert_eq!(RadarDataLevel::LevelII.live_base_product(moment, zoomed, ready), None);
                    assert_eq!(RadarDataLevel::Auto.live_base_product(moment, zoomed, ready),
                        (!(zoomed && ready)).then_some(moment));
                }
            }
        }
    }
}
