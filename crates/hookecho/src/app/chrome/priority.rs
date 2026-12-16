//! Priority dock: one relevant bulletin, with full alerts and real SCIT tracks on demand.
use super::*;
use crate::ui::{a11y::Named as _, priority};

#[derive(Clone)]
struct PriorityDockCache {
    key: (u64, u64, u64, i64, crate::settings::PriorityRules),
    count: usize,
    first: Option<(wxdata::overlay::AlertInfo, usize, bool, f64)>,
}

fn priority_dock_snapshot(
    ctx: &egui::Context,
    overlay: &super::super::PaneOverlay,
    features: &[GeoFeature],
    rules: &crate::settings::PriorityRules,
    point: (f64, f64),
    now: chrono::DateTime<Utc>,
) -> PriorityDockCache {
    let key = (
        overlay.revision,
        point.0.to_bits(),
        point.1.to_bits(),
        now.timestamp() / 60,
        rules.clone(),
    );
    let cache_id = egui::Id::new("priority_dock_snapshot");
    let cached = ctx.data_mut(|d| d.get_temp::<PriorityDockCache>(cache_id));
    match cached {
        Some(cached) if cached.key == key => cached,
        _ => {
            let rows = priority::rows(features, rules, point, now);
            let first = rows.first().map(|f| {
                (
                    f.alert.as_ref().unwrap().clone(),
                    priority::category(f),
                    f.contains(point.0, point.1),
                    f.distance_km(point.0, point.1),
                )
            });
            let snapshot = PriorityDockCache { key, count: rows.len(), first };
            ctx.data_mut(|d| d.insert_temp(cache_id, snapshot.clone()));
            snapshot
        }
    }
}

fn national_signal_counts<'a>(features: impl IntoIterator<Item = &'a GeoFeature>) -> [usize; 5] {
    let mut seen: [std::collections::HashSet<String>; 5] = std::array::from_fn(|_| Default::default());
    for feature in features {
        let text = feature.title.to_ascii_uppercase();
        let group = match feature.kind {
            wxdata::overlay::FeatureKind::Warning if text.contains("EMERGENCY")
                || feature.alert.as_ref().is_some_and(|a| {
                    a.headline.to_ascii_uppercase().contains("EMERGENCY")
                        || a.description.to_ascii_uppercase().contains("EMERGENCY")
                }) => 0,
            wxdata::overlay::FeatureKind::Warning if text.contains("FLOOD") => 3,
            wxdata::overlay::FeatureKind::Warning => 1,
            wxdata::overlay::FeatureKind::Watch | wxdata::overlay::FeatureKind::WatchBox => 2,
            wxdata::overlay::FeatureKind::MesoDiscussion => 4,
            _ => continue,
        };
        let key = feature.alert.as_ref().map_or(feature.title.as_str(), |a| a.id.as_str());
        seen[group].insert(key.to_owned());
    }
    seen.map(|group| group.len())
}

impl HookEchoApp {
    pub(crate) fn national_signal_strip(&mut self, ctx: &egui::Context) {
        let frame = self.archive_warning_frame();
        let at = match frame {
            super::super::DisplayedOverlayFrame::Scan(scan) => chrono::DateTime::from_timestamp(scan, 0).unwrap_or_else(Utc::now),
            _ => Utc::now(),
        };
        let counts = national_signal_counts(self.overlays.iter().chain(self.active_alert_features().iter()
            .filter(|feature| self.filters.show_alerts && self.map_alert_visible(feature, at))));
        let width = (self.chrome_rect.width() - super::clearview::CORNER_WIDTH - 36.0)
            .clamp(440.0, 1100.0);
        let mut open_alerts = false;
        let area = egui::Area::new("national_signal_strip".into())
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -74.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_premultiplied(20, 37, 46, 244))
                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(85, 124, 147)))
                    .corner_radius(9.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(140.0);
                                ui.small("NATIONAL SIGNALS");
                                ui.strong("Weather at a glance");
                            });
                            ui.separator();
                            let item_width = (width - 270.0) / 5.0;
                            for (label, count, color) in [
                                ("Emergency", counts[0], egui::Color32::from_rgb(255, 112, 120)),
                                ("Warnings", counts[1], egui::Color32::from_rgb(238, 202, 100)),
                                ("Watches", counts[2], egui::Color32::from_rgb(233, 191, 106)),
                                ("Flood", counts[3], egui::Color32::from_rgb(0, 188, 118)),
                                ("Discussions", counts[4], egui::Color32::from_rgb(143, 172, 255)),
                            ] {
                                ui.vertical(|ui| {
                                    ui.set_width(item_width);
                                    ui.colored_label(color, egui::RichText::new(count.to_string()).size(19.0).strong());
                                    ui.small(label);
                                });
                                ui.separator();
                            }
                            open_alerts = ui.button("All alerts ↗").clicked();
                        });
                    });
            });
        self.mobile_occlusion.push(area.response.rect);
        if open_alerts {
            self.apply_action(BindableAction::ToggleAlertPanel, ctx);
        }
    }

    pub(crate) fn priority_reference(&self) -> ((f64, f64), String) {
        if let Some(home) = self
            .settings
            .markers
            .iter()
            .find(|m| m.home && m.lon.is_finite() && m.lat.is_finite())
        {
            ((home.lon, home.lat), home.name.clone())
        } else if let Some(site) =
            wxdata::sites::all().find(|s| Some(s.id) == self.views[self.active].site.as_deref())
        {
            (
                (f64::from(site.longitude), f64::from(site.latitude)),
                site.id.to_string(),
            )
        } else {
            let center = self.views[self.active].camera.center;
            (
                crate::render::mercator::world_to_lonlat(center.0, center.1),
                "map center".into(),
            )
        }
    }
    pub(crate) fn priority_time(&self) -> chrono::DateTime<Utc> {
        self.archive_warning_frame().warning_time()
    }
    pub(crate) fn map_alert_visible(&self, feature: &GeoFeature, at: chrono::DateTime<Utc>) -> bool {
        alerts::event_enabled(&feature.title, &self.settings.optional_alert_events)
            && self.filters.shows_alert_area(feature.kind)
            && self.filters.alert_cats[alerts::category(&feature.title).index()]
            && priority::map_visible(feature, at)
    }
    pub(crate) fn refresh_priority_overlays(&mut self, ctx: &egui::Context) {
        // The dock ranks alerts by location and has its own cache. A pan in National
        // Overview changes that reference every frame, but never the warning geometry.
        // Switching between national and local views does change which warnings qualify.
        let signature = (
            self.lean_national_active(),
            self.priority_time().timestamp() / 60,
            self.settings.priority_rules.clone(),
        );
        let id = egui::Id::new("priority_overlay_signature");
        let changed = ctx.data_mut(|d| {
            if d.get_temp::<(bool, i64, crate::settings::PriorityRules)>(id)
                .as_ref()
                == Some(&signature)
            {
                false
            } else {
                d.insert_temp(id, signature);
                true
            }
        });
        if changed {
            self.rebuild_overlays();
        }
    }
    pub(crate) fn priority_dock(&mut self, ctx: &egui::Context) {
        if !self.settings.show_warning_summary {
            return;
        }
        let (point, reference) = self.priority_reference();
        let now = self.priority_time();
        let overlay = self.prepare_pane_overlay(self.active, self.pane_warning_frame(self.active));
        let snapshot = priority_dock_snapshot(
            ctx, &overlay, self.active_alert_features(), &self.settings.priority_rules, point, now,
        );
        let count = snapshot.count;
        let first = snapshot.first;
        let track_count = if self.cells_site.as_deref() == self.views[self.active].site.as_deref() {
            self.active_storm_cells()
                .iter()
                .filter(|c| {
                    !c.track.is_empty()
                        && priority::track_visible(c, &self.settings.priority_rules, Utc::now())
                })
                .count()
        } else {
            0
        };
        let mut bulletin = None;
        let mut alerts = false;
        let mut tracks = false;
        let rules_id = egui::Id::new("priority_rules_open");
        let tracks_id = egui::Id::new("priority_tracks_open");
        let mut rules_open = ctx.data_mut(|d| d.get_temp::<bool>(rules_id).unwrap_or(false));
        let mut tracks_open = ctx.data_mut(|d| d.get_temp::<bool>(tracks_id).unwrap_or(false));
        let beacon_id = egui::Id::new("priority_beacon_open");
        let mut beacon_open = ctx.data_mut(|d| d.get_temp::<bool>(beacon_id).unwrap_or(false));
        let playback_height = ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("corner_scrubber_rect"))).map_or(74.0, |r| r.height());
        let bottom = super::clearview::CORNER_BOTTOM + playback_height + 8.0;
        let color = first.as_ref().map_or(egui::Color32::from_rgb(119, 150, 169), |(_, level, _, _)| priority::COLORS[*level]);
        let area = egui::Area::new("priority_dock".into())
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-super::clearview::CORNER_RIGHT, -bottom))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(19, 35, 47, 245))
                    .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.55)))
                    .corner_radius(22.0)
                    .inner_margin(egui::Margin::symmetric(9, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if let Some((a, level, _, _)) = &first {
                                ui.colored_label(color, egui::RichText::new(priority::LABELS[*level]).size(10.0).strong());
                                ui.add_sized([116.0, 23.0], egui::Label::new(egui::RichText::new(&a.event).size(13.0).strong()).truncate())
                                    .on_hover_text(&a.event);
                            } else {
                                ui.add_sized([167.0, 23.0], egui::Label::new("No matching alerts"));
                            }
                            if ui.small_button(if beacon_open { "Less −" } else { "More +" })
                                .named_toggle("Show warning details and controls", beacon_open).clicked() {
                                beacon_open = !beacon_open;
                            }
                        });
                    });
            });
        self.mobile_occlusion.push(area.response.rect);
        if beacon_open {
            let width = super::clearview::CORNER_WIDTH - 30.0;
            let details = egui::Area::new("priority_beacon_details".into())
                .order(egui::Order::Foreground)
                .constrain_to(self.chrome_rect)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-super::clearview::CORNER_RIGHT, -(bottom + area.response.rect.height() + 8.0)))
                .show(ctx, |ui| {
                    crate::ui::style::glass(ui, 252)
                        .inner_margin(11)
                        .corner_radius(12.0)
                        .show(ui, |ui| {
                            ui.set_width(width);
                            ui.set_max_width(width);
                            if let Some((a, level, inside, km)) = &first {
                                egui::Frame::new()
                                    .fill(color.gamma_multiply(0.09))
                                    .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.6)))
                                    .corner_radius(8.0)
                                    .inner_margin(10)
                                    .show(ui, |ui| {
                                        ui.set_max_width(width - 22.0);
                                        let place = if *inside {
                                            format!("covers {reference}")
                                        } else {
                                            format!("{} from {reference}", crate::geo::fmt_distance(*km, self.metric(), 0))
                                        };
                                        ui.colored_label(color, format!("{} · {place}", priority::LABELS[*level]));
                                        ui.label(egui::RichText::new(&a.event).size(18.0).strong());
                                        let expiry = a.expires.map(|t| crate::timefmt::fmt_clock(t, self.active_tz(), false))
                                            .unwrap_or_else(|| "unavailable".into());
                                        ui.small(format!("{} · expiry {expiry}", a.area.chars().take(72).collect::<String>()));
                                        if ui.button("Read bulletin ↗").named("Read priority alert bulletin").clicked() {
                                            bulletin = Some(a.id.clone());
                                        }
                                        if let Some(tag) = a.damage_threat.as_deref().filter(|s| !s.is_empty()) {
                                            ui.small(format!("Official impact: {tag}"));
                                        }
                                    });
                            } else {
                                ui.strong("No matching alert bulletins");
                                ui.small(format!("Around {reference} · dock thresholds applied"));
                            }
                            ui.add_space(7.0);
                            ui.horizontal_wrapped(|ui| {
                                alerts = ui.button(format!("Alerts · {count}")).named("Open full alerts list").clicked();
                                tracks = ui.button(format!("Tracks · {track_count}")).clicked();
                                if ui.button("Rules").named("Display rules").clicked() { rules_open = true; }
                                if self.archive_bucket().is_some() { ui.weak("Archive"); }
                            });
                        });
                });
            self.mobile_occlusion.push(details.response.rect);
        }
        if let Some(id) = bulletin {
            self.open_alert_popup(&id);
        }
        if alerts {
            self.apply_action(BindableAction::ToggleAlertPanel, ctx);
        }
        if tracks {
            tracks_open = true;
            self.filters.show_cells = true;
            self.filters.show_tracks = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            beacon_open = false;
            rules_open = false;
            tracks_open = false;
        }
        if rules_open {
            egui::Window::new("Priority display rules")
                .open(&mut rules_open)
                .default_width(430.)
                .resizable(false)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.small(format!("Reference: {reference}"));
                    priority::controls(ui, &mut self.settings.priority_rules);
                });
        }
        if tracks_open {
            let station_matches =
                self.cells_site.as_deref() == self.views[self.active].site.as_deref();
            let cells: Vec<_> = self
                .active_storm_cells()
                .iter()
                .filter(|c| {
                    station_matches
                        && !c.track.is_empty()
                        && priority::track_visible(c, &self.settings.priority_rules, Utc::now())
                })
                .cloned()
                .collect();
            let mut selected = None;
            egui::Window::new("Storm tracks").open(&mut tracks_open).default_width(420.).collapsible(false)
                .show(ctx,|ui| {
                    ui.weak("Estimated SCIT paths. These do not issue or upgrade official warnings.");
                    ui.checkbox(&mut self.filters.show_tracks,"Draw qualifying tracks on the map");
                    if cells.is_empty() {ui.label("No tracks meet the current age and error limits."); ui.weak("Data may be unavailable, stale, or still loading. Use Layers → Radar to choose a radar site.");}
                    egui::ScrollArea::vertical().max_height(360.).show(ui,|ui| {
                        for cell in &cells {
                            ui.separator();
                            ui.horizontal(|ui| {
                                if ui.button(format!("Inspect {}",cell.id)).clicked() {selected=Some(cell.clone());}
                                let age=cell.time.map(|t|(Utc::now()-t).num_minutes().max(0)).unwrap_or(0);
                                ui.label(format!("{age} min old · error {:.1} nm",ui::cell_window::error_km(cell).unwrap_or(0.)/1.852));
                            });
                            if let (Some(speed),Some(dir))=(cell.mvt_kt,cell.mvt_deg) {ui.small(format!("Motion {speed:.0} kt toward {dir:.0}° · {} min projection",self.settings.priority_rules.track_horizon_min));}
                        }
                    });
                    if ui.button("Edit track limits").clicked() {rules_open=true;}
                });
            if let Some(cell) = selected {
                self.views[self.active].camera.center =
                    crate::render::mercator::lonlat_to_world(cell.lon, cell.lat);
                self.cell_popup = Some(cell);
                tracks_open = false;
            }
        }
        ctx.data_mut(|d| {
            d.insert_temp(beacon_id, beacon_open);
            d.insert_temp(rules_id, rules_open);
            d.insert_temp(tracks_id, tracks_open);
        });
    }
}

#[cfg(test)]
mod signal_tests {
    use super::*;

    #[test]
    fn dock_refreshes_archive_warnings_without_a_shared_rebuild() {
        use super::super::super::{DisplayedOverlayFrame, PaneOverlay, PaneOverlayKey};
        let ctx = egui::Context::default();
        let at = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let point = (-97.5, 32.5);
        let rules = crate::settings::PriorityRules::default();
        let mut overlay = PaneOverlay {
            key: PaneOverlayKey {
                shared_generation: 7,
                archive_generation: 0,
                frame: DisplayedOverlayFrame::Scan(at.timestamp()),
                live_minute: 0,
            },
            revision: 1,
            track_indices: Vec::new(),
            alerts: Vec::new(),
        };
        let snapshot = |overlay: &PaneOverlay, features: &[GeoFeature]| {
            priority_dock_snapshot(&ctx, overlay, features, &rules, point, at)
        };
        assert_eq!(snapshot(&overlay, &[]).count, 0);

        // The archive response only advances its own generation; time stays paused.
        let mut alert = wxdata::spoken::demo_alert();
        alert.expires = None;
        let warnings = [GeoFeature {
            rings: vec![vec![[-98., 32.], [-97., 32.], [-97., 33.], [-98., 33.], [-98., 32.]]],
            fill: [0; 4], stroke: [0; 4], kind: wxdata::overlay::FeatureKind::Warning,
            title: alert.event.clone(), detail: String::new(), alert: Some(alert.clone()),
        }];
        overlay.key.archive_generation += 1;
        overlay.revision += 1;
        let loaded = snapshot(&overlay, &warnings);
        assert_eq!(loaded.count, 1, "new archived warnings must replace the empty snapshot");
        assert_eq!(loaded.first.unwrap().0.id, alert.id);

        // A pan can move the dock reference without changing the warning mesh.
        let distant = priority_dock_snapshot(&ctx, &overlay, &warnings, &rules, (-120., 42.), at);
        assert_eq!(distant.count, 0);
        assert_eq!(snapshot(&overlay, &warnings).count, 1);

        // Another pane can show a different scan within this same minute and location.
        overlay.key.frame = DisplayedOverlayFrame::Scan(at.timestamp() + 10);
        overlay.revision += 1;
        assert_eq!(snapshot(&overlay, &[]).count, 0, "pane changes must not reuse another scan's bulletin");
        assert!(snapshot(&overlay, &[]).first.is_none());
    }

    #[test]
    fn counts_unique_signals_by_type() {
        let feature = |kind, title: &str| GeoFeature {
            rings: Vec::new(), fill: [0; 4], stroke: [0; 4], kind,
            title: title.into(), detail: String::new(), alert: None,
        };
        let watch = feature(wxdata::overlay::FeatureKind::WatchBox, "Tornado Watch 123");
        let features = [
            watch.clone(), watch,
            feature(wxdata::overlay::FeatureKind::Warning, "Tornado Emergency"),
            feature(wxdata::overlay::FeatureKind::Warning, "Flood Warning"),
            feature(wxdata::overlay::FeatureKind::MesoDiscussion, "Mesoscale Discussion 234"),
        ];
        assert_eq!(national_signal_counts(&features), [1, 0, 1, 1, 1]);
    }
}
