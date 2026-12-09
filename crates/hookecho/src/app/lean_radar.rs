use super::*;
use crate::settings::RadarDataLevel;
use crate::ui::a11y::Named as _;

const LEVEL2_DETAIL_ZOOM: f64 = 8.5;

impl RadarDataLevel {
    fn live_base_product(self, moment: Moment, detail_zoom: bool, detailed_volume: bool) -> Option<Moment> {
        match self {
            Self::LevelIII => Some(moment),
            Self::LevelII => None,
            Self::Auto => (!(detail_zoom && detailed_volume)).then_some(moment),
        }
    }
}

impl HookEchoApp {
    pub(super) fn lean_radar_source_control(&mut self, ui: &mut egui::Ui) {
        ui.strong("Radar source");
        let pane = &self.views[self.active];
        if !pane.site.as_deref().is_some_and(wxdata::sites::is_nexrad) {
            ui.small("Level selection is available at NEXRAD sites.");
            return;
        }
        if !pane.timeline.following {
            ui.small("Archive uses recorded Level II scans. Go live to choose a source.");
            return;
        }
        let previous = self.settings.radar_data_level;
        ui.horizontal_wrapped(|ui| {
            for (level, name) in [
                (RadarDataLevel::Auto, "Automatic radar source"),
                (RadarDataLevel::LevelII, "Use Level II radar"),
                (RadarDataLevel::LevelIII, "Use Level III radar"),
            ] {
                let selected = self.settings.radar_data_level == level;
                let choice = ui.selectable_value(&mut self.settings.radar_data_level, level, level.label())
                    .named_toggle(name, selected);
                if level == RadarDataLevel::Auto {
                    choice.on_hover_text("Start with Level III. Load Level II when you zoom in.");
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
        if !status.is_empty() { ui.small(status); }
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
        // A running loop can show older observations while a fresh scan remains available.
        pane.timeline.live_looping() && !pane.timeline.starting_live_loop
            && pane.timeline.frames.iter().rev().take_while(|id| id.date_time().is_some_and(|at|
                wxdata::level3::base_time_is_fresh(now, at)))
                .any(|id| self.scan_cache.contains(id.name()) || pane.has_decoded_frame(id.name()))
    }

    pub(super) fn sync_lightweight_base_source(&mut self, idx: usize, ctx: &egui::Context, site_changed: bool) {
        if !LIGHTWEIGHT_VIEWER { return; }
        let pane = &self.views[idx];
        let eligible = !self.analyst_open && pane.show_radar && pane.timeline.following
            && pane.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
            && matches!(pane.moment, Moment::Reflectivity | Moment::Velocity);
        let level = self.settings.radar_data_level;
        let detail_zoom = pane.camera.zoom >= LEVEL2_DETAIL_ZOOM;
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
                    let frames = wxdata::level3::list_base_frames(&http, &site, moment, now, minutes, max_frames).await?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
