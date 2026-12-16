use super::*;

impl HookEchoApp {
    /// Reassemble the displayed overlay set from the fetched sources and current filters.
    pub(super) fn rebuild_overlays(&mut self) {
        if self.detail.as_ref().is_some_and(|d| d.outlook.is_some())
            && !self.outlook_context.as_ref().zip(self.displayed_outlook()).is_some_and(|(cache, layer)|
                cache.still_displayed(self.filters.outlook_day, self.outlook_kind_for_day(), layer))
        {
            self.detail = None;
        }
        let mut v = Vec::new();
        if let Some(layer) = self.displayed_outlook() {
            v.extend(layer.features.iter().cloned());
        }
        if (1..=8).contains(&self.filters.fire_weather_day) {
            v.extend(self.fire_weather_features.iter().cloned());
        }
        if self.filters.cpc_period.is_some() && self.filters.cpc_opacity_pct > 0 {
            for mut feature in self.cpc_features.iter().cloned() {
                for alpha in [&mut feature.fill[3], &mut feature.stroke[3]] {
                    *alpha = ((*alpha as u16 * self.filters.cpc_opacity_pct as u16) / 100) as u8;
                }
                v.push(feature);
            }
        }
        if self.filters.show_mds {
            v.extend(self.md_features.iter().cloned());
        }
        if self.filters.show_watches && self.filters.shows_alert_area(wxdata::overlay::FeatureKind::WatchBox) {
            v.extend(self.watch_features.iter().cloned());
        }
        if (1..=4).contains(&self.filters.wssi_day) {
            v.extend(self.wssi_features.iter().cloned());
        }
        if (1..=3).contains(&self.filters.winter_snow_day) {
            v.extend(self.winter_snow_features.iter().cloned());
        }
        if (1..=3).contains(&self.filters.winter_ice_day) {
            v.extend(self.winter_ice_features.iter().cloned());
        }
        if (1..=5).contains(&self.filters.ero_day) {
            for mut feature in self.ero_features.iter().cloned() {
                feature.fill[3] = ((feature.fill[3] as u16 * self.filters.ero_opacity_pct as u16) / 100) as u8;
                v.push(feature);
            }
        }
        if self.show_outages {
            v.extend(self.outage_features.iter().cloned());
        }
        self.alert_overlay_index = v.len();
        if self.show_probsevere {
            v.extend(self.probsevere.iter().cloned());
        }
        if self.show_tropical {
            if let Some(t) = &self.tropical {
                // Surge and wind field go under the cones: the cone is the headline, these are
                // the context it sits on.
                v.extend(t.surge.iter().cloned());
                v.extend(t.wind_radii.iter().cloned());
                v.extend(t.cones.iter().cloned());
            }
        }
        if self.show_aviation {
            v.extend(self.aviation_features.iter().cloned());
        }
        if self.show_tfr {
            // Shapes that failed to parse are kept as empty placeholders so they are not
            // refetched forever; they have nothing to draw.
            v.extend(
                self.tfr_features
                    .values()
                    .filter(|f| !f.rings.is_empty())
                    .cloned(),
            );
        }
        if self.show_fires {
            v.extend(self.fire_perims.iter().cloned());
        }
        self.overlays = v;
        self.overlay_gen = self.overlay_gen.wrapping_add(1);
    }

    pub(super) fn prepare_pane_overlay(&mut self, pane: usize, frame: DisplayedOverlayFrame) -> Arc<PaneOverlay> {
        let warning_time = frame.warning_time();
        let live_minute = if frame == DisplayedOverlayFrame::Live { warning_time.timestamp() / 60 } else { 0 };
        let warning_generation = if matches!(frame, DisplayedOverlayFrame::Scan(_)) { self.archive_warning_generation } else { 0 };
        let key = PaneOverlayKey { shared_generation: self.overlay_gen, archive_generation: warning_generation, frame, live_minute };
        if let Some(prepared) = self.pane_overlays.iter().flatten().find(|prepared| prepared.key == key) {
            let prepared = prepared.clone();
            self.pane_overlays[pane] = Some(prepared.clone());
            return prepared;
        }

        let national = self.lean_national_active();
        let alerts: Vec<_> = frame.features(&self.alert_features, &self.arch_warns).iter()
            .filter(|feature| {
                if national { lean_modes::national_warning_priority(feature, warning_time).is_some() }
                else { self.filters.show_alerts && self.map_alert_visible(feature, warning_time) }
            }).cloned().collect();
        self.pane_overlay_revision = self.pane_overlay_revision.wrapping_add(1);
        let track_indices = if LIGHTWEIGHT_VIEWER && frame == DisplayedOverlayFrame::Live {
            storm_inspector::time_marks::latest_warnings(&alerts)
        } else { Vec::new() };
        let prepared = Arc::new(PaneOverlay { key, revision: self.pane_overlay_revision, alerts, track_indices });
        self.pane_overlays[pane] = Some(prepared.clone());
        prepared
    }

    pub(super) fn pane_warning_mesh(&mut self, pane: usize, overlay: &PaneOverlay, zoom: f64) -> Option<Arc<OverlayUpload>> {
        if overlay.alerts.is_empty() {
            self.pane_warning_meshes[pane] = None;
            return None;
        }
        let bucket = (zoom * 2.0).round() as i32;
        let key = (overlay.revision, bucket, self.settings.theme, self.settings.alert_style);
        let retained = self.pane_warning_meshes[pane].as_ref().filter(|((revision, previous_bucket, theme, style), _)| {
            let changed = (*revision, *theme, *style) != (overlay.revision, self.settings.theme, self.settings.alert_style);
            !should_retess(self.gesture_live, changed, *previous_bucket != bucket)
        });
        if let Some((_, mesh)) = retained {
            return Some(Arc::clone(mesh));
        }
        let mesh = self.pane_warning_meshes.iter().flatten().find(|(cached, _)| *cached == key)
            .map(|(_, mesh)| mesh.clone()).unwrap_or_else(|| {
                let geom = overlay_build::build_map_with_alerts(&overlay.alerts, f64::from(bucket) / 2.0,
                    self.settings.theme, self.filters.ero_border_px, self.settings.alert_style, overlay.key.frame.warning_time());
                Arc::new(OverlayUpload { vertices: geom.vertices, indices: geom.indices })
            });
        self.pane_warning_meshes[pane] = Some((key, mesh.clone()));
        Some(mesh)
    }

    /// Re-tessellate the overlay when its set or the zoom bucket changed.
    pub(super) fn sync_overlay(&mut self, view: PlacefileView) {
        crate::prof_scope!("sync_overlay");
        let zoom = self.views[self.active].camera.zoom;
        let bucket = (zoom * 2.0).round() as i32;
        // A pinch crosses several half-zoom buckets, and each crossing used to re-run lyon over
        // every overlay ring on the UI thread, mid-gesture. Deferred while a finger is down: the
        // frame after the release rebuilds to whatever bucket the gesture landed on, so the
        // resting state is the same one and the intermediate tessellations were never seen for
        // more than a frame anyway.
        //
        // A geometry change (`overlay_gen`) is not deferred — that is new data arriving, not the
        // camera moving, and it should appear when it lands.
        // SPC watch boxes share their GPU upload with outlooks. Only Clock has timed fills.
        let now = Utc::now();
        let timed = self.filters.show_watches && self.settings.alert_style == crate::settings::AlertStyle::Clock;
        let alert_style = (self.settings.alert_style, timed.then_some(now.timestamp() / 60));
        let theme_changed = self.settings.theme != self.built_theme || alert_style != self.built_alert_style;
        if should_retess(
            self.gesture_live,
            self.overlay_gen != self.built_gen || view.bucket != self.built_placefile_bucket || theme_changed,
            bucket != self.built_zoom_bucket || theme_changed,
        ) {
            let mut geom = overlay_build::build_map_with_alerts(
                &self.overlays, zoom, self.settings.theme, self.filters.ero_border_px, self.settings.alert_style, now,
            );
            let pf: Vec<(&wxdata::placefile::PlaceItem, f32)> = self
                .visible_placefile_iter(view)
                .map(|(it, op, _)| (it, op))
                .collect();
            overlay_build::append_placefiles_with_theme(&mut geom, &pf, zoom, self.settings.theme);
            self.overlay_ready = !geom.indices.is_empty();
            self.pending_overlay = Some(OverlayUpload {
                vertices: geom.vertices,
                indices: geom.indices,
            });
            self.built_gen = self.overlay_gen;
            self.built_placefile_bucket = view.bucket;
            self.built_zoom_bucket = bucket;
            self.built_theme = self.settings.theme;
            self.built_alert_style = alert_style;
        }
    }
}
