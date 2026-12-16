use super::*;

impl HookEchoApp {
    /// Sub-hourly frame scrub bar: shown when the active basemap has a time dimension (GOES
    /// imagery, a WMS radar composite) and its frame times are loaded. Steps through the recent
    /// frames; "Latest" pins to the newest.
    pub(super) fn goes_time_bar(&mut self, ctx: &egui::Context) {
        let idx = self.active;
        if !self.views[idx].basemap.timed() || idx >= self.goes.len() {
            return;
        }
        let times = self.goes[idx].times.clone();
        let style = self.views[idx].basemap;
        let canada = style.is_canada_radar();
        let forecast = style.ndfd_layer().is_some();
        let forecast_now = forecast.then(Utc::now);
        let linked = self.settings.link_satellite_times;
        let composite = self.worldwide_view();
        let catalog = &self.goes[idx];
        let loop_times = catalog.playback_window(style, Utc::now());
        let can_play = loop_times.len() > 1;
        let radar = self.views[idx].displayed_time();
        let selected = self.views[idx].satellite.selected_for_pane(&times, radar, forecast_now, linked);
        let present = canada || catalog.playing;
        let displayed = if present { catalog.displayed } else { selected };
        let tz = self.active_tz();
        let workspace = self.settings.radar_workspace && !chrome::compact(ctx);
        let forecast_only = forecast && !self.views[idx].show_radar && self.views[idx].fields_on.is_empty();
        let bottom_offset = if forecast_only {
            if chrome::compact(ctx) { 78.0 } else { 24.0 }
        } else if workspace {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("corner_scrubber_rect")))
                .map_or(240.0, |rect| (self.chrome_rect.bottom() - rect.top() + 8.0).max(120.0))
        } else {
            120.0
        };
        let area = egui::Area::new(egui::Id::new("goes_time_bar"))
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -bottom_offset))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    if workspace {
                        ui.set_max_width((self.chrome_rect.width() - 32.0).clamp(240.0, 480.0));
                    }
                    let state = if present && displayed.is_some() && self.goes[idx].imagery_ready {
                        if self.goes[idx].skipped_at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
                            "displayed · skipped incomplete frame"
                        } else if self.goes[idx].imagery_incomplete {
                            "displayed · retrying incomplete tiles"
                        } else {
                            "displayed"
                        }
                    } else if selected.is_none() && self.goes[idx].rx.is_none() {
                        "frame unavailable"
                    } else if self.goes[idx].imagery_ready {
                        "displayed"
                    } else if self.goes[idx].imagery_incomplete {
                        "selected (incomplete)"
                    } else {
                        "selected (loading)"
                    };
                    let source_status = format!("{} {state}:", self.views[idx].basemap.label());
                    if composite {
                        ui.add(egui::Label::new(&source_status).wrap());
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !composite { ui.label(&source_status); }
                        let selection = &mut self.views[idx].satellite;
                        if !composite && ui
                            .add(egui::Button::selectable(selection.follow_radar, if forecast { "Auto-follow" } else { "Follow radar" }))
                            .clicked()
                        {
                            self.goes[idx].playing = false;
                            selection.follow_radar = !selection.follow_radar;
                            selection.time = None;
                        }
                        let cur =
                            selected.and_then(|time| times.iter().position(|frame| *frame == time));
                        if ui
                            .add_enabled(can_play, egui::Button::new(if self.goes[idx].playing { "Pause" } else { "Play" }))
                            .clicked()
                        {
                            let catalog = &mut self.goes[idx];
                            catalog.playing = !catalog.playing;
                            catalog.last_advance = Some(Instant::now());
                            if catalog.playing {
                                selection.follow_radar = false;
                                selection.time = selected.or(displayed);
                                ctx.request_repaint();
                            }
                        }
                        if ui
                            .add_enabled(cur.is_some_and(|i| i > 0), egui::Button::new("◀"))
                            .clicked()
                        {
                            self.goes[idx].playing = false;
                            selection.follow_radar = false;
                            selection.time = cur.map(|i| times[i - 1]);
                        }
                        if let Some(time) = displayed {
                            let timestamp = if forecast { time.format("%a %b %-d %HZ").to_string() }
                                else if composite { time.format("%b %-d %H:%M UTC").to_string() }
                                else { crate::timefmt::fmt_clock(time, tz, false) };
                            if composite {
                                ui.add(egui::Label::new(egui::RichText::new(timestamp).monospace()).extend());
                                ui.add(egui::Label::new(format!("{} min old", Utc::now().signed_duration_since(time).num_minutes().max(0))).extend());
                            } else {
                                ui.monospace(timestamp);
                            }
                            if let Some(radar) = radar.filter(|_| !forecast) {
                                ui.label(format!(
                                    "Δ radar {:+.1}s",
                                    (time - radar).num_milliseconds() as f64 / 1000.0
                                ));
                            }
                        } else {
                            ui.label(if selected.is_some() && present {
                                "Loading frame"
                            } else if self.goes[idx].rx.is_some() {
                                "Loading frame catalog"
                            } else {
                                "Frame unavailable"
                            });
                        }
                        if ui
                            .add_enabled(
                                cur.is_some_and(|i| i + 1 < times.len()),
                                egui::Button::new("▶"),
                            )
                            .clicked()
                        {
                            self.goes[idx].playing = false;
                            selection.follow_radar = false;
                            selection.time = cur.map(|i| times[i + 1]);
                        }
                        if ui.button(if forecast { "Jump to next" } else { "Latest" }).clicked() {
                            self.goes[idx].playing = false;
                            selection.follow_radar = forecast;
                            selection.time = None;
                        }
                        if ui
                            .checkbox(
                                &mut self.settings.link_satellite_times,
                                if forecast { "Link forecast panes" } else { "Link imagery panes" },
                            )
                            .changed()
                        {
                            self.request_settings_save();
                        }
                    });
                });
            });
        if workspace {
            // Alerts and their expanded details must reserve the complete transport/imagery
            // stack. The scrubber overwrites this rect with its own geometry next frame.
            ctx.data_mut(|d| {
                let id = egui::Id::new("corner_scrubber_rect");
                let stack = d.get_temp::<egui::Rect>(id)
                    .map_or(area.response.rect, |transport| transport.union(area.response.rect));
                d.insert_temp(id, stack);
                d.insert_temp(egui::Id::new("workspace_imagery_timebar_pane"), idx);
            });
            self.mobile_occlusion.push(area.response.rect);
        }
    }

    pub(super) fn prepare_satellite_pane(
        &mut self,
        idx: usize,
        style: crate::tiles::BasemapStyle,
    ) -> Option<chrono::DateTime<Utc>> {
        if !style.timed() {
            if let Some(catalog) = self.goes.get_mut(idx) {
                catalog.cancel_request();
                catalog.style = None;
                catalog.displayed = None;
                catalog.skipped_at = None;
            }
            return None;
        }
        if self.goes.len() <= idx {
            self.goes.resize_with(idx + 1, Default::default);
        }
        // Manual frame instants belong to the source that supplied them. Persisting the slug
        // makes this work across reloads as well as in-session basemap changes.
        self.views[idx].satellite.bind_source(style.slug());
        let radar = self.views[idx].displayed_time();
        let selection_clock = if self.settings.link_satellite_times { self.views[self.active].displayed_time() } else { radar };
        // An explicit satellite selection must fetch its own archive window.
        let clock = if style == crate::tiles::BasemapStyle::ImergRate && self.goes[idx].playing && self.goes[idx].hour.is_none() {
            None
        } else if self.views[idx].satellite.follow_radar {
            selection_clock
        } else {
            self.views[idx].satellite.time
        };
        let (hour, from, to) = if style.ndfd_layer().is_some() {
            (None, Utc::now() - chrono::Duration::hours(12), Utc::now() + chrono::Duration::days(8))
        } else { crate::tiles::goes_window(Utc::now(), clock) };
        let catalog = &mut self.goes[idx];
        let changed = catalog.style != Some(style) || catalog.hour != hour;
        let refresh = catalog.rx.is_none()
            && catalog
                .requested_at
                .is_none_or(|time| time.elapsed() >= std::time::Duration::from_secs(60));
        if changed || refresh {
            catalog.cancel_request();
            if catalog.style != Some(style) {
                catalog.displayed = None;
                catalog.skipped_at = None;
            }
            catalog.style = Some(style);
            catalog.hour = hour;
            if changed {
                catalog.times.clear();
                catalog.playing = false;
                catalog.last_advance = None;
                catalog.imagery_ready = false;
                catalog.imagery_incomplete = false;
            }
            catalog.requested_at = Some(wxdata::clock::Instant::now());
            let (tx, rx) = std::sync::mpsc::channel();
            catalog.rx = Some(rx);
            let http = self.http.clone();
            catalog.abort = Some(self.spawner.spawn_abortable(async move {
                let times = timed_imagery_catalog(
                    Duration::from_secs(60),
                    crate::tiles::fetch_frame_times(&http, style, from, to, 48),
                ).await;
                let _ = tx.send(times);
            }));
        }
        self.views[idx].satellite.selected_for_pane(
            &catalog.times, selection_clock, style.ndfd_layer().is_some().then(Utc::now),
            self.settings.link_satellite_times,
        )
    }

    pub(super) fn prepare_imagery_playback(
        &mut self, ctx: &egui::Context, idx: usize, style: crate::tiles::BasemapStyle,
        selected: Option<DateTime<Utc>>, visible: &[crate::render::VisibleTile],
    ) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
        let paused = self.pause_radar_for_map_input();
        let linked = self.settings.link_satellite_times;
        let can_advance = !linked || idx == self.active;
        let playing = self.goes.get(if linked { self.active } else { idx }).is_some_and(|catalog| catalog.playing);
        let source = if style.ndfd_layer().is_some() { crate::settings::AnimationSource::Forecasts }
            else if style.worldwide_radar() || (style == crate::tiles::BasemapStyle::ImergRate && !self.views[idx].show_radar) { crate::settings::AnimationSource::Radar }
            else { crate::settings::AnimationSource::Satellite };
        let speed = self.settings.source_animation_speeds.get(source);
        let catalog = &mut self.goes[idx];
        let now = Instant::now();
        let was_displayed = catalog.displayed;
        let ready = |time| self.tiles.visible_ready_at(style, Some(time), visible);
        if let Some(time) = selected.filter(|time| ready(*time)) {
            catalog.displayed = Some(time);
            if Some(time) != was_displayed {
                catalog.last_advance = Some(now);
            }
        }
        let displayed = catalog.displayed;
        let pending = selected.filter(|time| Some(*time) != displayed);
        if linked && selected.is_none() {
            // The linked catalog has no sufficiently close time. Do not retain a stale image.
            catalog.displayed = None;
            return (None, None);
        }
        if !playing {
            return if style.is_canada_radar() { (displayed, pending) } else { (selected, None) };
        }
        if !can_advance { return (displayed, pending); }
        let times = catalog.playback_window(style, Utc::now());
        if times.len() < 2 {
            catalog.playing = false;
            return (displayed, pending);
        }
        let terminal = times.last().copied();
        let end_hold = self.settings.playback_end_hold();
        let interval = crate::timeline::playback_duration(speed, pending.is_none() && displayed.is_some() && displayed == terminal, end_hold);
        let elapsed = if paused { Duration::ZERO } else {
            catalog.last_advance.map_or(Duration::ZERO, |at| now.saturating_duration_since(at))
        };
        let (next, lookahead) = crate::satellite_time::tile_playback(times, displayed, pending,
            crate::satellite_time::TilePacing { elapsed, interval, end_hold }, ready, |time| self.tiles.visible_failed_at(style, Some(time), visible));
        // Tile completions repaint immediately. Wake on each pacing boundary even if the feed stalls.
        let extra = interval.min(Duration::from_millis(500));
        let wake = if let Some(next) = next {
            let next_duration = crate::timeline::playback_duration(speed, Some(next) == terminal, end_hold);
            let start = crate::timeline::cadence_start(catalog.last_advance, now, interval);
            (start + next_duration).saturating_duration_since(now)
        } else if elapsed < interval {
            interval - elapsed
        } else if elapsed < interval + extra {
            (interval + extra).saturating_sub(elapsed)
        } else if elapsed < end_hold {
            extra.min(end_hold - elapsed)
        } else {
            extra
        };
        ctx.request_repaint_after(wake);
        if let Some(time) = next {
            let expected = pending.filter(|time| times.contains(time))
                .or_else(|| crate::satellite_time::next_loop_frame(times, displayed));
            if expected != Some(time) {
                catalog.skipped_at = Some(now);
                ctx.request_repaint_after(Duration::from_secs(5));
            }
            catalog.displayed = Some(time);
            catalog.last_advance = Some(crate::timeline::cadence_start(catalog.last_advance, now, interval));
            self.views[idx].satellite.follow_radar = false;
            self.views[idx].satellite.time = Some(time);
            if linked && self.views.len() > 1 {
                // The active pane can render after a follower. Reapply the linked clock next paint.
                ctx.request_repaint();
            }
        }
        (catalog.displayed, lookahead)
    }

    /// How visible the wind layer should be in this pane: faded out past the zoom where the
    /// 0.04-degree regrid goes visibly piecewise-linear, dimmed over reflectivity so the radar
    /// stays readable, and dimmed again when the pane is scrubbed to a time these grids are not
    /// valid for.
    pub(super) fn wind_alpha(&self, idx: usize, zoom: f64) -> f32 {
        let zoom_fade = (13.0 - zoom).clamp(0.0, 1.0) as f32;
        let v = &self.views[idx];
        let over_radar = v.show_radar
            && matches!(v.moment, wxdata::level2::Moment::Reflectivity)
            && v.volume.is_some();
        let off_live = !v.timeline.following;
        zoom_fade * if over_radar { 0.7 } else { 1.0 } * if off_live { 0.4 } else { 1.0 }
    }

    /// What the GPU wind layer needs this frame: the field to upload if it changed, and the
    /// per-frame camera and timing. `None` when the layer is off, faded out, or on the CPU.
    pub(super) fn wind_gpu_frame(
        &mut self,
        idx: usize,
        cam: &Camera,
        vp: (f32, f32),
    ) -> (
        Option<Box<crate::wind_gpu::WindGrid>>,
        Option<crate::wind_gpu::Frame>,
    ) {
        let alpha = self.wind_alpha(idx, cam.zoom);
        if !self.show_wind || !self.wind_on_gpu || alpha <= 0.01 {
            return (None, None);
        }
        let Some(field) = self.wind.as_ref() else {
            return (None, None);
        };
        // The grid's own bbox in mercator world units — the particles live in it, so it is also
        // the space their positions are stored in.
        let (west, north) =
            crate::render::mercator::lonlat_to_world(field.u.lon_west, field.u.lat_north);
        let (east, south) =
            crate::render::mercator::lonlat_to_world(field.u.lon_east, field.u.lat_south);
        let bbox_min = [west as f32, north as f32];
        let bbox_max = [east as f32, south as f32];

        // Warp the lon/lat grid onto the mercator-uniform texture the shader samples. Once per
        // new field, on the frame it arrives — not per frame, and not on the GPU, where it would
        // cost a dependent texture fetch in the hot path.
        let key = (field.run, field.fcst_hour, field.level);
        let upload = (self.wind_uploaded != Some(key)).then(|| {
            self.wind_uploaded = Some(key);
            Box::new(crate::wind_gpu::WindGrid {
                rgba: crate::wind_gpu::warp_field(field, bbox_min, bbox_max),
                bbox_min,
                bbox_max,
            })
        });

        let (center, scale) = cam.world_to_clip_uniform(vp);
        (
            upload,
            Some(crate::wind_gpu::Frame {
                bbox_min,
                bbox_max,
                center,
                globe: cam.globe_uniform(vp),
            planar: cam.planar_uniform(vp),
                scale,
                dt: self.wind_dt,
                // Pixels per world unit is the camera's own scale factor; the particle step is
                // calibrated in pixels, so the shader needs its inverse.
                world_per_px: (1.0 / (256.0 * 2f64.powf(cam.zoom))) as f32,
                opacity: alpha,
                viewport: (vp.0 as u32, vp.1 as u32),
            }),
        )
    }
}
