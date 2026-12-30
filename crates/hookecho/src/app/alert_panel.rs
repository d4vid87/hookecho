use super::*;

impl HookEchoApp {
    pub(super) fn directory_covered(&self) -> bool {
        self.alert_coverage.covers(self.view_bounds())
            && self.settings.markers.iter().all(|m| {
                self.alert_coverage.covers_watch(super::warning_tones::watch_bounds(
                    m.lon, m.lat, m.alert_radius_mi,
                ))
            })
    }

    pub(super) fn map_margin_open(&self) -> bool { self.warning_popup.is_some() }

    pub(super) fn close_map_margin(&mut self) {
        self.warning_popup = None;
        self.storm_inspector.clear_bulletin_focus();
    }

    pub(super) fn open_station_alerts(&mut self) {
        self.storm_inspector.clear_bulletin_focus();
        self.detail = None;
        if self.show_alert_panel { self.panel_open = false; }
        self.warning_timeline.show_activity = false;
        self.warning_popup = Some(ui::warning_window::AlertMargin::Directory { just_opened: true });
    }

    pub(super) fn open_alert_popup(&mut self, id: &str) {
        let live = self.archive_warning_frame() == DisplayedOverlayFrame::Live;
        if let Some(card) = ui::warning_window::WarnCard::for_id(self.active_alert_features(), id, live) {
            if live {
                self.acknowledge_local_warning(&card.info.event_key());
            }
            self.open_warning_card(card, live);
        }
    }

    pub(super) fn acknowledge_local_warning(&mut self, event: &str) {
        self.local_warnings.acknowledge(event);
        self.visible_alerts = None;
    }

    pub(super) fn open_warning_card(&mut self, card: ui::warning_window::WarnCard, live: bool) {
        self.warning_context.clear_point();
        self.open_bulletin_panel(ui::warning_window::WarningPopup::new(vec![card], live));
    }

    pub(super) fn open_bulletin_panel(&mut self, panel: ui::warning_window::WarningPopup) {
        self.detail = None;
        self.lean_warnings.selected = None;
        self.cell_popup = None;
        self.weather_layers.open = false;
        self.storm_inspector.clear_selection();
        self.sync_selected_warning(panel.cards[0].info.event_key());
        if self.show_alert_panel {
            self.panel_open = false;
        }
        self.warning_popup = Some(ui::warning_window::AlertMargin::Bulletin(panel));
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn open_linked_bulletin(&mut self, ctx: &egui::Context) {
        if self.embed { return; }
        let Some(window) = web_sys::window() else { return };
        let Ok(href) = window.location().href() else { return };
        if !href.contains("bulletin=") { return; }
        let Ok(mut url) = reqwest::Url::parse(&href) else { return };
        let Some(id) = url.query_pairs().find(|(name, _)| name == "bulletin")
            .map(|(_, id)| id.into_owned()) else { return };
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        if health.last_success.is_none() && health.error.is_none() {
            return;
        }
        // Consume the link only after we know whether the feed answered. Keep the rest of the URL.
        let remaining: Vec<_> = url.query_pairs().filter(|(name, _)| name != "bulletin")
            .map(|(key, value)| (key.into_owned(), value.into_owned())).collect();
        url.set_query(None);
        if !remaining.is_empty() {
            url.query_pairs_mut().extend_pairs(remaining);
        }
        if let Ok(history) = window.history() {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(url.as_str()));
        }
        let now = Utc::now();
        let id = alerts::cap_id(&id);
        let active = !self.alert_coverage.nws_backup && health.error.is_none()
            && health.last_success.is_some_and(|age| age <= health.freshness_window);
        let card = active.then(|| self.alert_features.iter()
            .filter_map(|feature| feature.alert.as_ref().map(|alert| (feature, alert)))
            .filter(|(_, alert)| alert.nws_inline && alert.expires.is_some_and(|at| at > now)
                && (alerts::cap_id(&alert.id) == id || alert.references.iter().any(|prior| prior == id)))
            .max_by_key(|(_, alert)| alert.sent_at)
            .and_then(|(feature, _)| ui::warning_window::WarnCard::from_feature(feature))).flatten();
        if let Some(card) = card {
            self.acknowledge_local_warning(&card.info.event_key());
            self.open_warning_card(card, true);
        } else {
            self.open_station_alerts();
            self.toast(ToastKind::Info, if active {
                "This warning has ended or is no longer available in the live feed."
            } else {
                "Could not verify this warning. The live alert feed is unavailable."
            });
        }
        ctx.request_repaint();
    }

    pub(super) fn refresh_live_bulletin(&mut self, features: &[GeoFeature]) {
        let Some(ui::warning_window::AlertMargin::Bulletin(popup)) = &mut self.warning_popup else { return };
        if !popup.live { return; }
        let Some(card) = popup.selected.and_then(|i| popup.cards.get_mut(i)) else { return };
        let features = if card.info.id.starts_with("spc-watch-") { &self.watch_features[..] } else { features };
        let id = alerts::cap_id(&card.info.id);
        let current = features.iter().filter_map(|f| f.alert.as_ref().map(|alert| (f, alert)))
            .filter(|(_, alert)| alerts::cap_id(&alert.id) == id || alert.references.iter().any(|prior| prior == id)
                || (card.info.vtec.is_some() && alert.event_key() == card.info.event_key()))
            .max_by_key(|(_, alert)| alert.sent_at);
        // Missing boundaries in a partial response cannot establish that a bulletin ended.
        popup.ended = current.is_none() && (self.alert_coverage.nws_zones || card.info.id.starts_with("spc-watch-"));
        if let Some((feature, alert)) = current {
            if alert.id != card.info.id || alerts::is_map_backup(&card.info) {
                if let Some(updated) = ui::warning_window::WarnCard::from_feature(feature) {
                    crate::speech::stop_bulletin();
                    *card = updated;
                }
            }
        }
    }

    pub(super) fn alert_margin(&mut self, root: &mut egui::Ui) {
        use ui::warning_window::MarginAction as Action;

        let tz = self.active_tz();
        let context = self.warning_bulletin_context(root.ctx());
        let (action, sheet) = match self.warning_popup.as_mut() {
            None => return,
            Some(ui::warning_window::AlertMargin::Bulletin(popup)) => ui::warning_window::show(root, popup, tz, &context),
            Some(ui::warning_window::AlertMargin::Directory { just_opened }) => {
                let just_opened = std::mem::take(just_opened);
                let activity = self.warning_activity(root.ctx());
                let frame = self.archive_warning_frame();
                let archive = frame != DisplayedOverlayFrame::Live;
                let (notice, updated) = if archive {
                    (self.archive_warning_notice(frame).map(str::to_owned), None)
                } else {
                    let health = self.request_health(RequestLane::Feed("Weather alerts"));
                    let covered = self.directory_covered();
                    if self.alert_coverage.nws_backup && !health.last_update_failed()
                        && health.last_success.is_some_and(|age| age <= health.freshness_window) {
                        (Some("NOAA map backup · Coverage may be incomplete. Retrying NWS. Warning tones paused.".into()), None)
                    } else {
                        (ui::alert_panel::feed_notice(health.last_success, health.freshness_window,
                            health.last_update_failed(), covered), health.last_success)
                    }
                };
                let directory = ui::warning_window::DirectoryContext {
                    archive, notice, updated, just_opened, saved: self.settings.markers.len(),
                };
                ui::warning_window::directory(root, &self.alerts_in_view().entries, directory, tz, activity.as_deref())
            }
        };
        self.mobile_occlusion.extend(sheet);
        if let Some(ui::warning_window::AlertMargin::Bulletin(popup)) = &self.warning_popup {
            if let Some(card) = popup.selected.and_then(|index| popup.cards.get(index)) {
                let event = card.info.event_key();
                self.sync_selected_warning(event);
            }
        }
        match action {
            Action::None => return,
            Action::OpenPlaces => {
                self.close_map_margin();
                self.open_lean_location(None);
            }
            Action::Close => self.close_map_margin(),
            Action::InspectCell | Action::InspectStation => {
                if let Some(ui::warning_window::AlertMargin::Bulletin(panel)) = &mut self.warning_popup {
                    let cell = panel.cell.take();
                    let station = panel.station.take();
                    self.close_map_margin();
                    if matches!(action, Action::InspectCell) {
                        if let Some(cell) = cell { self.select_layer_cell(*cell); }
                    } else if let Some(station) = station {
                        self.weather_layers.obs.select_station(station);
                        self.inspect_weather_layer(weather_layers::Layer::Obs);
                    }
                }
            }
            Action::AllAlerts => self.open_station_alerts(),
            Action::OpenBulletin(ref id) => self.open_alert_popup(id),
            Action::WarningChanges => self.toggle_warning_changes(root.ctx()),
            Action::StormHistory => self.toggle_history(),
            Action::ReplayEvent(at) => self.replay_warning_event(root.ctx(), at),
            Action::WarningActivity => self.warning_timeline.show_activity = !self.warning_timeline.show_activity,
            Action::OpenArchiveBulletin(card) => self.open_warning_card(*card, false),
            Action::WarningImpact => self.request_warning_impact(root.ctx()),
            Action::ShowWarningFacility(point) => self.focus_warning_facility(point),
            Action::UseMotion(direction, speed, at, expires, live) => {
                if self.views[self.active].timeline.following != live {
                    self.toast(ToastKind::Info, "Select a warning from the same radar timeline.");
                } else if self.use_storm_vector("Warning", direction, speed, at, expires, None) {
                    self.close_map_margin();
                }
            }
            Action::EstimateArrival(event) => {
                self.warning_popup = None;
                self.cancel_velocity_pin_pick();
                self.tool = MapTool::Interrogate;
                self.storm_inspector.pick_warning_arrival(self.active, event);
            }
            Action::AlertControls => {
                self.close_map_margin();
                self.close_station_inspector(root.ctx(), false);
                self.panel_open = true;
                self.show_alert_panel = true;
                self.panel_section = PanelSection::Alerts;
            }
            Action::LocateAlert(id) => {
                // Resolve every polygon on demand without acknowledging a warning.
                let live = self.archive_warning_frame() == DisplayedOverlayFrame::Live;
                if let Some(bounds) = ui::warning_window::WarnCard::for_id(self.active_alert_features(), &id, live)
                    .and_then(|card| card.bounds()) {
                    self.fit_alert_area(root.ctx(), root.available_rect_before_wrap(), bounds, sheet.is_some());
                }
            }
            Action::ShowArea(bounds) => self.fit_alert_area(root.ctx(), root.available_rect_before_wrap(), bounds, sheet.is_some()),
        }
        root.ctx().request_repaint();
    }

    pub(super) fn fit_alert_area(&mut self, ctx: &egui::Context, full: egui::Rect, (west, south, east, north): (f64, f64, f64, f64), mobile: bool) {
        use crate::render::mercator::lonlat_to_world;
        let lo = lonlat_to_world(west, north);
        let hi = lonlat_to_world(east, south);
        let panes = if self.analysis_focused() { vec![full; self.views.len()] }
            else { self.desktop_rects(ctx, full) };
        let viewport = panes.get(self.active).map_or(self.chrome_rect, |rect| *rect);
        let fit = (f64::from(viewport.width()) / (hi.0 - lo.0).max(1e-8))
            .min(f64::from(viewport.height()) / (hi.1 - lo.1).max(1e-8));
        let view = &mut self.views[self.active];
        view.camera.center = (((lo.0 + hi.0) / 2.0).rem_euclid(1.0), (lo.1 + hi.1) / 2.0);
        view.camera.zoom = (fit * 0.75 / 256.0).log2().clamp(1.0, 12.0);
        view.camera_motion.cancel();
        view.recenter_on_ready = false;
        if mobile {
            self.close_map_margin();
        }
    }
}
