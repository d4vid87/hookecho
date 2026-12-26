use super::*;

impl HookEchoApp {
    pub(super) fn archive_warning_notice(&self, frame: DisplayedOverlayFrame) -> Option<&'static str> {
        let retrying = frame.warning_window().and_then(|window| self.arch_warning_requests.wanted.get(&window))
            .is_some_and(|request| request.retry_at.is_some());
        let failed_scan = match frame {
            DisplayedOverlayFrame::Scan(scan) if retrying => Some(scan),
            _ => None,
        };
        frame.notice(&self.arch_warns, failed_scan)
    }

    pub(super) fn active_alert_features(&self) -> &[GeoFeature] {
        self.pane_alert_features(self.active)
    }

    fn pane_alert_features(&self, pane: usize) -> &[GeoFeature] {
        self.pane_warning_frame(pane).features(&self.alert_features, &self.arch_warns)
    }

    pub(super) fn route_warning_exposure(&self) -> Option<(String, f64)> {
        let route = self.routes.first()?;
        self.active_alert_features()
            .iter()
            .filter(|feature| feature.kind == overlay::FeatureKind::Warning)
            .filter(|feature| ui::priority::map_visible(feature, self.archive_warning_frame().warning_time()))
            .filter_map(|feature| {
                wxdata::route::first_intersection_m(&route.points, &feature.rings)
                    .map(|distance| (feature.title.clone(), distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub(super) fn route_field_exposure(&self) -> Option<String> {
        let route = self.routes.first()?;
        let view = self.views.get(self.active)?;
        let field = self.top_measurement_field(self.active).map(|(_, state)| state);
        if let Some(status) = field.and_then(FieldState::measurement_status) {
            return Some(status.to_owned());
        }
        let frame = field.and_then(|state| state.frame.as_ref());
        let (label, units, product_id, valid, class, profile) = if let Some(frame) = frame {
            (
                frame.descriptor.short_name.to_string(),
                frame.descriptor.units,
                frame.descriptor.id.0,
                frame.stamp.valid_time,
                frame.stamp.class,
                wxdata::route::sample_profile(&route.points, 1_000.0, |lon, lat| {
                    frame.sample(lon, lat).value
                }),
            )
        } else {
            if view.custom_product.is_some() || !view.show_radar || view.timeline.forecast_hour().is_some() {
                return None;
            }
            if !self.station_measurement_is_painted(self.active) {
                return Some("Preparing measurement".into());
            }
            let moment = view.moment;
            let sample = level2::native_gate_sampler(
                &view.volume.as_ref()?.scan, moment, view.tilt, view.selected_cut_ms(),
            )?;
            (
                moment.short_name().to_string(),
                moment.units(),
                moment.short_name(),
                view.presented_time()?,
                wxdata::field::DataClass::Observed,
                wxdata::route::sample_profile(&route.points, 1_000.0, |lon, lat| {
                    sample(lon, lat).and_then(|gate| gate.value)
                }),
            )
        };
        let maximum = profile
            .iter()
            .map(|(_, value)| *value)
            .max_by(f32::total_cmp)?;
        let threshold = match units {
            "dBZ" => Some(40.0),
            "mm" if product_id.contains("mesh") => Some(25.0),
            "mm/hr" => Some(10.0),
            "strikes/km²/min" => Some(0.0),
            _ => None,
        };
        let span = threshold.and_then(|threshold| {
            let mut exposed = profile
                .iter()
                .filter(|(_, value)| *value >= threshold)
                .map(|(distance, _)| *distance);
            Some((threshold, exposed.next()?, exposed.next_back().unwrap_or_else(|| {
                profile
                    .iter()
                    .rev()
                    .find(|(_, value)| *value >= threshold)
                    .map(|(distance, _)| *distance)
                    .unwrap_or(0.0)
            })))
        });
        let exposure = span.map_or_else(String::new, |(threshold, start, end)| {
            if class == wxdata::field::DataClass::Forecast {
                let departure = chrono::Utc::now();
                if let Some((from, to)) =
                    wxdata::route::arrival_window(route, start, end, departure)
                {
                    return format!(
                        " · forecast path ≥{threshold:.0} {units} between {}–{}",
                        from.format("%H:%MZ"),
                        to.format("%H:%MZ")
                    );
                }
            }
            format!(
                " · ≥{threshold:.0} {} from {} to {}",
                units,
                crate::geo::fmt_distance(start / 1000.0, self.metric(), 0),
                crate::geo::fmt_distance(end / 1000.0, self.metric(), 0)
            )
        });
        Some(format!(
            "{} peaks at {maximum:.1} {}{exposure} · valid {}",
            label,
            units,
            valid.format("%H:%MZ")
        ))
    }

    pub(super) fn route_storm_analysis(&self) -> Option<(String, wxdata::route::StormRouteAnalysis)> {
        if !self.views.get(self.active)?.timeline.following {
            return None;
        }
        let cell = self
            .cell_popup
            .as_ref()
            .or_else(|| self.follow_cell.as_ref().map(|(_, cell, _)| cell))?;
        let (bearing, speed) = (cell.mvt_deg? as f64, cell.mvt_kt? as f64);
        let age = (Utc::now() - cell.time?).num_seconds();
        if !(0..=900).contains(&age) || !bearing.is_finite() || !speed.is_finite() || speed <= 1.0 {
            return None;
        }
        let age_s = age as f64;
        let origin = crate::geo::destination_point(
            [cell.lon, cell.lat],
            bearing,
            speed * 0.514_444 * age_s / 1_000.0,
        );
        wxdata::route::analyze_storm_route(
            self.routes.first()?,
            origin,
            bearing,
            speed,
            3.0 * 60.0 * 60.0,
        )
        .map(|analysis| (cell.title.clone(), analysis))
    }

    /// The 5-min UTC bucket (Unix secs / 300) of the active pane's displayed frame, or `None` when
    /// following live (archive warnings only apply to scrubbed archive views).
    pub(super) fn archive_bucket(&self) -> Option<i64> {
        let v = &self.views[self.active];
        if v.timeline.following {
            return None;
        }
        Some(v.volume.as_ref()?.time.timestamp() / 300)
    }

    pub(super) fn archive_warning_frame(&self) -> DisplayedOverlayFrame {
        self.pane_warning_frame(self.active)
    }

    pub(super) fn pane_warning_frame(&self, pane: usize) -> DisplayedOverlayFrame {
        let view = &self.views[pane];
        if DisplayedOverlayFrame::lightweight_live_warnings(view) {
            return DisplayedOverlayFrame::Live;
        }
        if let Some(valid) = self.comparison_time(pane) {
            return DisplayedOverlayFrame::at(false, valid);
        }
        DisplayedOverlayFrame::warnings(view)
    }

    pub(super) fn storm_report_frame(&self) -> DisplayedOverlayFrame {
        let v = &self.views[self.active];
        DisplayedOverlayFrame::at(v.timeline.following, v.presented_time())
    }

    pub(super) fn cache_archive_warning_scan(&mut self, scan: i64) -> bool {
        if self.arch_warns.get(&scan).is_some() { return true; }
        let start = wxdata::archive_warnings::window_start(scan);
        let Some(mut features) = self.arch_warning_windows.get(&start).and_then(|window| {
            window.features_at(DateTime::from_timestamp(scan, 0)?)
        }) else { return false };
        features.retain(|feature| alerts::event_enabled(&feature.title, &self.settings.optional_alert_events));
        self.arch_warns.put(scan, features);
        self.archive_warning_generation = self.archive_warning_generation.wrapping_add(1);
        true
    }

    /// Select warnings at each pane's painted time. Fill nearby timeline windows after those.
    pub(super) fn sync_archive_warnings(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let solo = chrome::compact(ctx);
        let frames: [_; crate::workspace::MAX_PANES] = std::array::from_fn(|pane| {
            if pane < self.views.len() && (!solo || pane == self.active) { self.pane_warning_frame(pane) }
            else { DisplayedOverlayFrame::WaitingForScan }
        });
        let mut missing = Vec::new();
        for frame in frames {
            let DisplayedOverlayFrame::Scan(scan) = frame else { continue };
            if !self.cache_archive_warning_scan(scan) {
                missing.push(wxdata::archive_warnings::window_start(scan));
            }
        }
        let visible_window_count = missing.len();
        let mut requested_frames = frames.to_vec();
        let activity_windows = self.missing_warning_activity_windows();
        let prefetch_limit = if activity_windows.is_empty() { 1 } else { 2 };
        for window in activity_windows.into_iter().chain(self.missing_warning_timeline_windows()) {
            if !missing.contains(&window) {
                missing.push(window);
                requested_frames.push(DisplayedOverlayFrame::Scan(window));
            }
        }
        let cancelled = self.arch_warning_requests.set_wanted(&requested_frames, now);
        if !cancelled.is_empty() {
            let mut book = self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            for slot in cancelled { book.cancel(&RequestLane::ArchiveWarnings(slot)); }
        }
        let mut slots = [false; crate::workspace::MAX_PANES];
        for request in self.arch_warning_requests.wanted.values() {
            if let Some(slot) = request.slot { slots[slot] = true; }
        }
        let mut fetch = Vec::new();
        let mut prefetching = self.arch_warning_requests.wanted.iter().filter(|(window, request)|
            request.slot.is_some() && !missing[..visible_window_count].contains(window)).count();
        for (index, window) in missing.into_iter().enumerate() {
            let prefetch = index >= visible_window_count;
            if prefetch && prefetching >= prefetch_limit { continue; }
            let Some(request) = self.arch_warning_requests.wanted.get_mut(&window) else { continue; };
            if request.slot.is_some() { continue; }
            let ready_at = request.retry_at.unwrap_or(request.since + Duration::from_millis(200));
            let wait = ready_at.saturating_duration_since(now);
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
                continue;
            }
            let Some(slot) = slots.iter().position(|used| !used) else { break; };
            slots[slot] = true;
            request.slot = Some(slot);
            prefetching += usize::from(prefetch);
            fetch.push((window, slot));
        }
        for (window, slot) in fetch {
            self.spawn_overlay(ctx, OverlaySource::ArchiveWarnings(window, slot));
        }
    }

    /// The storm reports to display right now: the live trailing window, or the archived set
    /// while the active pane is scrubbed off-live (feature CC).
    /// The storm cells to show, which is none of them once the playhead is in the archive.
    ///
    /// Warnings and LSRs have archived equivalents that get swapped in ([`Self::sync_archive_warnings`],
    /// [`Self::sync_archive_lsr`]); Level 3 SCIT does not — the products are only published for the
    /// last couple of days. Leaving the live set on screen drew this afternoon's cells, tracks and
    /// arrival cones over a storm from 2011.
    pub(super) fn active_storm_cells(&self) -> &[Cell] {
        if self.archive_bucket().is_some() {
            return &[];
        }
        &self.storm_cells
    }

    pub(super) fn active_storm_reports(&self) -> &[wxdata::spc::StormReport] {
        self.storm_report_frame().reports(&self.storm_reports, &self.arch_lsr)
    }

    /// Archived local storm reports share a half-hour download but follow the exact painted scan.
    pub(super) fn sync_archive_lsr(&mut self, ctx: &egui::Context) {
        let target = self.storm_report_frame().report_bucket()
            .filter(|_| self.show_storm_reports || self.storm_inspector.ground_focus().is_some());
        let target = if self.warning_evidence_open() {
            self.archive_warning_frame().report_bucket().or(target)
        } else { target };
        let needed = target.filter(|b| self.arch_lsr.get(b).is_none());
        if self.arch_lsr_inflight.is_some() && self.arch_lsr_inflight != needed {
            self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                .cancel(&RequestLane::Feed("Archived storm reports"));
            self.arch_lsr_inflight = None;
        }
        let Some(b) = needed else { return };
        if self.arch_lsr_inflight == Some(b) { return; }
        if let Some((failed, deadline)) = self.arch_lsr_retry {
            let wait = deadline.saturating_duration_since(Instant::now());
            if failed == b && !wait.is_zero() {
                ctx.request_repaint_after(wait);
                return;
            }
        }
        self.arch_lsr_inflight = Some(b);
        self.spawn_overlay(ctx, OverlaySource::StormReports(Some(b)));
    }
}
