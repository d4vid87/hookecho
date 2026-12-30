pub(super) mod splits;
use super::*;

pub(super) const STORM_ANALYSIS_MOMENTS: [Moment; 4] = [
    Moment::Reflectivity, Moment::Velocity, Moment::CorrelationCoefficient, Moment::DifferentialReflectivity,
];

/// Existing products arranged by analyst task. The preset changes panes only when selected.
pub(super) fn analyst_preset(preset: u8) -> Option<([Moment; 4], [Option<crate::render::FieldLayer>; 4])> {
    use crate::render::FieldLayer as F;
    Some(match preset {
        0 => (STORM_ANALYSIS_MOMENTS, [None; 4]),
        1 => ([Moment::Reflectivity, Moment::DifferentialReflectivity,
            Moment::CorrelationCoefficient, Moment::SpecificDifferentialPhase],
            [Some(F::Mesh), None, None, None]),
        2 => ([Moment::Reflectivity; 4], [Some(F::RtmaDewpoint2m),
            Some(F::Cape), Some(F::Srh), Some(F::GoesC13)]),
        3 => ([Moment::Reflectivity; 4], [Some(F::Hrrr),
            Some(F::Mrms), Some(F::GlobalPrecip), Some(F::GoesC13)]),
        _ => return None,
    })
}

pub(super) const COMPARE_ORIENTATION: &str = "two_pane_stacked";

/// Two panes follow the viewport aspect ratio unless an orientation is selected.
pub(super) fn pane_rects(r: egui::Rect, n: usize, stacked: Option<bool>) -> Vec<egui::Rect> {
    let gap = 2.0;
    match n {
        0 | 1 => vec![r],
        2 => {
            // Stack top/bottom when the viewport is taller than wide (portrait phone), else split
            // left/right (wide desktop). Gives the horizontal split the user wants on mobile.
            if stacked.unwrap_or(r.height() >= r.width()) {
                let h = (r.height() - gap) / 2.0;
                vec![
                    egui::Rect::from_min_size(r.min, egui::vec2(r.width(), h)),
                    egui::Rect::from_min_size(
                        egui::pos2(r.min.x, r.min.y + h + gap),
                        egui::vec2(r.width(), h),
                    ),
                ]
            } else {
                let w = (r.width() - gap) / 2.0;
                vec![
                    egui::Rect::from_min_size(r.min, egui::vec2(w, r.height())),
                    egui::Rect::from_min_size(
                        egui::pos2(r.min.x + w + gap, r.min.y),
                        egui::vec2(w, r.height()),
                    ),
                ]
            }
        }
        _ => {
            let w = (r.width() - gap) / 2.0;
            let h = (r.height() - gap) / 2.0;
            let mut v = Vec::new();
            for row in 0..2 {
                for col in 0..2 {
                    let x = r.min.x + (w + gap) * col as f32;
                    let y = r.min.y + (h + gap) * row as f32;
                    v.push(egui::Rect::from_min_size(
                        egui::pos2(x, y),
                        egui::vec2(w, h),
                    ));
                }
            }
            v.truncate(n.clamp(1, 4));
            v
        }
    }
}

pub(super) fn comparison_time_gap(times: impl Iterator<Item = chrono::DateTime<Utc>>) -> Option<i64> {
    let (first, last) = times.fold(None, |range, time| match range {
        None => Some((time, time)),
        Some((first, last)) => Some((first.min(time), last.max(time))),
    })?;
    let seconds = (last - first).num_seconds();
    (seconds > 120).then_some(seconds)
}

impl HookEchoApp {
    /// Resize the pane grid to `n` (1/2/4). New panes copy the active pane's site/camera but
    /// default to a distinct product, so a 4-panel shows REF/VEL/ZDR/RHO out of the box.
    /// Four panes of the SAME product at four different tilts — the layout you build by hand
    /// every time you want to see how a couplet leans with height.
    ///
    pub(super) fn apply_analyst_preset(&mut self, preset: u8, ctx: &egui::Context) {
        let Some((moments, fields)) = analyst_preset(preset) else { return };
        self.switch_mode(ViewMode::Analyst, ctx);
        self.set_pane_count(4);
        for (i, view) in self.views.iter_mut().enumerate() {
            view.moment = moments[i];
            view.srv = preset == 0 && i == 1;
            view.fields_on.clear();
            if let Some(field) = fields[i] {
                view.fields_on.insert(field);
            }
            view.show_radar = fields[i].is_none();
        }
        self.link_cameras = true;
        self.link_times = true;
        self.analyst_open = true;
        self.analyst_inspector_open = true;
        self.panel_open = true;
        self.active = 0;
        self.pane_shown.clear();
    }

    /// SAILS/MRLE re-scan the lowest cut mid-volume, so the elevation list repeats angles; taking
    /// four *distinct* ones is what makes the quad show four heights instead of three plus a
    /// duplicate.
    pub(super) fn apply_all_tilts(&mut self, ctx: &egui::Context) {
        let src = &self.views[self.active];
        let moment = src.moment;
        let srv = src.srv;
        let elevations = src
            .volume
            .as_ref()
            .map(|v| v.elevations.clone())
            .unwrap_or_default();
        let picks = distinct_tilts(&elevations, 4);
        let (site, camera) = (src.site.clone(), src.camera);
        self.switch_mode(ViewMode::Analyst, ctx);
        self.set_pane_count(4);
        for (i, v) in self.views.iter_mut().enumerate() {
            v.site = site.clone();
            v.camera = camera;
            v.moment = moment;
            v.srv = srv;
            if let Some(&t) = picks.get(i) {
                v.tilt = t;
                v.follow_low_cut = false;
            }
        }
        // Four heights of one storm only reads if all four look at the same place.
        self.link_cameras = true;
        self.pane_shown.clear();
    }

    pub(super) fn compare_velocity(&mut self, ctx: &egui::Context) {
        let source = &self.views[self.active];
        if !source.site.as_deref().is_some_and(wxdata::sites::is_nexrad) {
            self.toast(ToastKind::Info, "Choose a Level II radar for raw/corrected velocity comparison");
            return;
        }
        let Some(session) = PaneSession::velocity_comparison(source) else {
            self.toast(ToastKind::Info, "Wait for the selected radar scan before comparing velocity");
            return;
        };
        let mut pane = crate::workspace::PaneSnap::capture(source);
        pane.moment = Moment::Velocity;
        pane.custom_product = None;
        pane.srv = false;
        pane.show_radar = true;
        let mut workspace = self.capture_workspace();
        workspace.name = "Raw / corrected velocity".into();
        workspace.panes = vec![pane.clone(), pane];
        workspace.active = 0;
        workspace.link_cameras = true;
        workspace.link_times = true;
        self.apply_workspace(&workspace, ctx);
        // Invalidate queued live replies before the next drain can replace the pinned source.
        self.live_gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.live_stream = None;
        self.last_stream_attempt = None;
        for (index, view) in self.views.iter_mut().enumerate() {
            // A retained streamed scan is not a completed archive revision. Both panes load
            // the selected archive object through the shared cache, with old requests cancelled.
            view.reset_radar_provider();
            view.clear_presentation();
            session.restore(view);
            view.show_radar = true;
            view.dealias_override = Some(index == 1);
        }
        self.lock_source_frame = true;
        self.panel_open = false;
        self.pane_shown.clear();
        self.record_interaction("compare_velocity");
    }

    pub(super) fn set_pane_count(&mut self, n: usize) {
        let n = crate::workspace::bounded_pane_count(n);
        if n < self.views.len() { self.remember_layout(); }
        if n != self.views.len() {
            self.box_zoom = None;
            self.record_interaction("change_pane_count");
        }
        while self.views.len() < n {
            let src = &self.views[self.active];
            let (site, camera, basemap, tilt, date, abi_scene, satellite, show_radar, fields_on) = (
                src.site.clone(),
                src.camera,
                src.basemap,
                src.tilt,
                src.timeline.date,
                src.abi_scene,
                src.satellite.clone(),
                src.show_radar,
                src.fields_on.clone(),
            );
            // Split a scrubbed view and the new panes have to land on the same instant, not on
            // live. Without this, splitting an archive view gave one populated pane and three
            // empty ones, each quietly polling today's head for a site that has no storm on it.
            let seek = (!src.timeline.following)
                .then(|| src.timeline.current().and_then(|id| id.date_time()))
                .flatten();
            let mut v = MapView::new(site, camera);
            v.smooth = self.settings.smooth_radar;
            v.basemap = basemap;
            v.abi_scene = abi_scene;
            v.satellite = satellite;
            v.show_radar = show_radar;
            v.fields_on = fields_on;
            v.tilt = tilt;
            v.timeline.date = date;
            v.timeline.following = seek.is_none();
            v.timeline.seek_target = seek;
            v.moment = Moment::ALL[self.views.len() % Moment::ALL.len()];
            self.views.push(v);
        }
        let old_count = self.views.len();
        self.views.truncate(n);
        for idx in n..old_count {
            // Replace the receiver as well as its caches: late results from closed panes are
            // discarded rather than retaining tessellated geometry until the pane reopens.
            self.pane_vtiles[idx] = crate::vector_tiles::VectorTileManager::new(self.spawner.clone());
            self.vlabel_cache[idx] = None;
            self.pane_overlays[idx] = None;
            self.pane_warning_meshes[idx] = None;
            self.field_atlas[idx] = Default::default();
        }
        self.pane_custom_sweep.retain(|idx, _| *idx < n);
        self.pane_custom_input.retain(|idx, _| *idx < n);
        self.pane_custom_recipe.retain(|idx, _| *idx < n);
        self.pane_lut.retain(|idx, _| *idx < n);
        self.pane_upload_tokens.retain(|idx, _| *idx < n);
        self.goes.truncate(n);
        self.trim_radar_memory();
        self.pane_fields.retain(|(pane, layer), _| {
            if *pane >= n {
                self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cancel(&RequestLane::PaneField(*pane, *layer));
                false
            } else { true }
        });
        if self.active >= n {
            self.active = n - 1;
        }
        self.pane_shown.clear();
    }

    pub(super) fn compare_radar_products(&mut self, count: usize, ctx: &egui::Context) {
        let entering = !self.analyst_open;
        self.switch_mode(ViewMode::Analyst, ctx);
        self.set_pane_count(count);
        // Retain deliberate unlinking inside a comparison; new comparisons start together.
        if entering {
            self.link_cameras = true;
            self.link_times = true;
        }
        self.active_workspace = None;
    }
}
