//! Keep the last frame visible while the regular station poll retries.
//! Warning freshness is independent of radar availability.
use super::*;
use crate::render::FieldLayer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum CenterHint {
    Outside,
    Clipped,
    Folded,
    Missing,
    Filtered,
}

impl CenterHint {
    fn message(self) -> &'static str {
        match self {
            Self::Outside => "This scan doesn’t reach the map center. Try MRMS for wider coverage.",
            Self::Clipped => "The map center is beyond your display range.",
            Self::Folded => "The radar couldn’t resolve the distance of the signal at the map center.",
            Self::Missing => "No radar return is available at the map center.",
            Self::Filtered => "The signal at the map center is below the cutoff.",
        }
    }
}

fn interruption(waiting: bool, shown: bool, failures: u32, elapsed: Duration) -> bool {
    waiting && (shown || failures > 0 || elapsed >= Duration::from_secs(25))
}

fn radar_for_alert(station: &str, center: (f64, f64), alerts: &[GeoFeature]) -> Option<String> {
    let site = wxdata::sites::site_by_id(station)?;
    let (lon, lat) = crate::render::mercator::world_to_lonlat(center.0, center.1);
    let lon = overlay::longitude_near(lon, 0.0);
    if crate::geo::site_distance_in_range(site, lon, lat).is_some()
        || !alerts
            .iter()
            .any(|f| crate::field_atlas::is_alert_polygon(f.kind) && f.contains(lon, lat))
    {
        return None;
    }
    crate::geo::nearest_nexrad_site_id(lon, lat)
}

impl HookEchoApp {
    pub(super) fn loop_progress(&self) -> Option<(usize,usize)> {
        let v = &self.views[self.active];
        let t = &v.timeline;
        if !t.playing || t.cut_playback { return None; }
        let (start,end) = t.loop_bounds()?;
        let object = v.painted_frame_details()?["object"].as_str()?;
        let index = t.frames.get(start..=end)?.iter().position(|id| id.name() == object)?;
        Some((index+1,end-start+1))
    }

    pub(super) fn scan_state(&self) -> String {
        let v = &self.views[self.active];
        let t = &v.timeline;
        if t.following && (v.fetch_failures > 0 || self.lightweight_waiting_for_fresh_radar(self.active)) {
            return "Delayed".into();
        }
        if t.starting_live_loop { return "Buffering".into(); }
        if !t.following && !t.playing { return "Replay paused".into(); }
        if t.playing {
            let label = if t.following { "Loop" } else { "Replay" };
            if let Some((start,end)) = t.loop_bounds() {
                if start == end && !t.cut_playback { return "One scan".into(); }
                if let Some((index,total)) = self.loop_progress() {
                    return format!("{label} {index}/{total}");
                }
            }
            return if v.loading { "Buffering".into() } else { label.into() };
        }
        if v.presented_as_live() && t.at_head() && v.presented_time() == v.displayed_time()
            && v.presented_time().is_some_and(|time| wxdata::level3::base_time_is_fresh(Utc::now(), time)) {
            "LIVE · Loop off".into()
        } else { "Paused".into() }
    }

    // A point observation avoids claiming an entire viewport is clear from a
    // sparse scan. Never infer warning coverage from radar returns.
    pub(super) fn local_echo_hint(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let v = &self.views[self.active];
        if !v.timeline.following || self.interrupted_station() || self.gesture_live
            || v.custom_product.is_some() || !v.show_radar || !v.fields_on.is_empty()
            || v.moment != Moment::Reflectivity || v.presented_time().is_none()
            || v.presented_time() != v.displayed_time() || v.retained_station.is_some()
            || v.camera.zoom < 7. || v.camera_motion.active() { return; }
        let Some(sweep) = v.volume.as_ref().and_then(|vol| vol.cached_display_sweep(
            (v.moment,v.tilt,false,v.selected_cut_ms(),v.appearance.precision))) else { return; };
        let (lon,lat) = crate::render::mercator::world_to_lonlat(v.camera.center.0,v.camera.center.1);
        let limit = crate::app::uploads::encoded_floor(sweep, v.active_threshold());
        let clipped = !self.settings.full_coverage_radar
            && v.displayed_station().is_some_and(wxdata::sites::is_nexrad);
        let in_range = |gate| !clipped || !crate::app::uploads::outside_display_range(sweep, gate);
        let reason = match sweep.sample_at(lon,lat) {
            None => CenterHint::Outside,
            Some(s) if !in_range(s.gate) => CenterHint::Clipped,
            Some(s) if s.folded => CenterHint::Folded,
            Some(s) if s.value.is_none() => CenterHint::Missing,
            Some(s) if s.value.zip(limit).is_some_and(|(value,min)| value < min) => CenterHint::Filtered,
            _ => return,
        };
        // Keep the map unobstructed when nearby returns are already visible.
        // Sampling is only a veto. The message still describes the center.
        for y in 0..9 {
            for x in 0..13 {
                let pixel = ((x as f32 + 0.5) * size.x / 13., (y as f32 + 0.5) * size.y / 9.);
                let Some((u, w)) = v.camera.pick_world(pixel, (size.x, size.y)) else { continue };
                let (lon, lat) = crate::render::mercator::world_to_lonlat(u, w);
                if sweep.sample_at(lon, lat).is_some_and(|s|
                    in_range(s.gate)
                    && s.value.is_some_and(|value| limit.is_none_or(|min| value >= min))) {
                    return;
                }
            }
        }
        let id = ui.id().with(("center_hint",reason,v.site.as_deref()));
        if ui.data(|d| d.get_temp(id).unwrap_or(false)) {return}
        ui.separator();
        ui.label(egui::RichText::new(reason.message()).size(13.).color(super::station::SOFT));
        if self.lean_warnings_unmatched() {
            if let Some(home) = self.settings.markers.iter().find(|m| m.home) {
                let (_, status) = self.forecast_warning_status((home.lon, home.lat), home.alert_radius_mi);
                ui.small(format!("Home · {status}"));
            }
        }
        self.echo_actions(ui, reason, id);
    }

    fn echo_actions(&mut self, ui: &mut egui::Ui, reason: CenterHint, id: egui::Id) {
        use super::station::{CYAN, SOFT};
        use egui::{vec2, Button, Color32, RichText, Stroke};
        use egui_phosphor::regular as ph;
        let width = ui.available_width();
        let wide = width >= 265.;
        let height = if wide { 36. } else { 44. };
        let action = match reason {
            CenterHint::Filtered => Some((ph::SLIDERS_HORIZONTAL, "Adjust filter")),
            CenterHint::Clipped => Some((ph::BROADCAST, "Show full range")),
            _ => None,
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.spacing_mut().button_padding.x = 4.;
            if let Some((icon, name)) = action {
                let label = if wide { format!("{icon}  {name}") }
                    else if width < 150. { icon.to_owned() }
                    else if width < 218. && reason == CenterHint::Filtered { "Filter".to_owned() }
                    else if width < 218. { "Range".to_owned() }
                    else { name.to_owned() };
                let button = Button::new(RichText::new(label).size(if width < 150. {17.} else {12.5}).color(CYAN))
                    .fill(Color32::from_rgb(22, 47, 62))
                    .stroke(Stroke::new(1., Color32::from_rgb(48, 96, 118))).corner_radius(8)
                    .min_size(vec2(if wide {112.} else {44.}, height));
                if ui.add(button).named(name).clicked() {
                    if reason == CenterHint::Filtered {
                        super::open_colors(ui.ctx(), Moment::Reflectivity);
                    } else {
                        self.settings.full_coverage_radar = true;
                        self.request_settings_save();
                    }
                }
            }
            let places = if ui.available_width() >= 168. {
                Button::new((ph::MAP_PIN, RichText::new("Check a place").size(12.5)))
                    .min_size(vec2(115., height))
            } else {
                Button::new(RichText::new(ph::MAP_PIN).size(17.)).min_size(vec2(44., height))
            };
            if ui.add(places.corner_radius(8)).named("Check a place").clicked() {
                self.open_lean_location(None);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = Button::new(RichText::new(ph::X).size(16.).color(SOFT))
                    .min_size(vec2(height, height)).frame_when_inactive(false);
                if ui.add(close).named("Dismiss radar hint").clicked() {
                    ui.data_mut(|d| d.insert_temp(id, true));
                }
            });
        });
    }

    pub(super) fn warnings_health_label(&self) -> &'static str {
        if !self.filters.show_alerts {
            return "Alerts hidden";
        }
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        if health.last_update_failed() {
            "Alert update failed"
        } else if let Some(age) = health.last_success {
            if age <= health.freshness_window {
                "Alerts current"
            } else {
                "Alerts delayed"
            }
        } else {
            "Checking alerts"
        }
    }

    pub(super) fn interrupted_station(&self) -> bool {
        let v = &self.views[self.active];
        if !v.show_radar
            || v.site.is_none()
            || self.satellite_only(self.active)
            || !v.timeline.following
        {
            return false;
        }
        let switching = v.retained_station.is_some() || v.loaded_site != v.site;
        let age = v.last_poll.map_or(self.boot_at.elapsed(), |t| t.elapsed());
        let failures = u32::from(v.fetch_failures);
        if switching {
            return failures > 0 || age >= Duration::from_secs(25);
        }
        interruption(
            self.lightweight_waiting_for_fresh_radar(self.active),
            v.presented_time().is_some(),
            failures,
            age,
        )
    }

    fn local_alert_radar(&self, ui: &egui::Ui, station: &str) -> Option<String> {
        const LOCAL_RADAR_ZOOM: f64 = 7.35;
        let view = &self.views[self.active];
        if self.analyst_open
            || !view.show_radar
            || !view.timeline.following
            || view.camera.zoom < LOCAL_RADAR_ZOOM
            || view.fields_on.contains(&FieldLayer::Mrms)
            || self.satellite_only(self.active)
            || self.radar_only_active()
            || self.gesture_live
            || view.camera_motion.active()
        {
            return None;
        }
        let overlay = self.pane_overlays[self.active].as_ref()?;
        if overlay.alerts.is_empty() || overlay.key.frame != DisplayedOverlayFrame::Live {
            return None;
        }
        // Avoid scanning the alert polygons and station registry on each playback frame.
        let id = ui.id().with("local_alert_radar");
        ui.data_mut(|data| {
            let (site, center, revision, next) =
                data.get_temp_mut_or_default::<(String, (f64, f64), u64, Option<String>)>(id);
            if site != station || *center != view.camera.center || *revision != overlay.revision {
                station.clone_into(site);
                *center = view.camera.center;
                *revision = overlay.revision;
                *next = radar_for_alert(station, *center, &overlay.alerts);
            }
            next.clone()
        })
    }

    pub(super) fn radar_recovery(&mut self, ui: &mut egui::Ui) {
        let v = &self.views[self.active];
        let Some(station) = v.site.as_deref() else {
            return;
        };
        let delayed = self.interrupted_station();
        let local = self.local_alert_radar(ui, station);
        if let Some(next) = &local {
            ui.separator();
            ui.label(
                egui::RichText::new(format!("Map center outside {station} range"))
                    .size(12.)
                    .color(egui::Color32::from_rgb(255, 211, 129)),
            );
            if !delayed {
                self.nearby_radar_button(ui, next);
                return;
            }
        } else if !delayed {
            return;
        }
        let next = local.or_else(|| nearest_alternate_nexrad(station));
        let note = match v.presented_time() {
            Some(at) if at <= Utc::now() => {
                format!("Last image {} min ago", (Utc::now() - at).num_minutes())
            }
            Some(_) => "Check device time".into(),
            None => "No current scan".into(),
        };
        let retry = !v.loading
            || v.last_poll
                .is_none_or(|t| t.elapsed() > Duration::from_secs(25));
        let mosaic = !self.analyst_open
            && !self.radar_only_active()
            && !v.fields_on.contains(&FieldLayer::Mrms);
        ui.separator();
        ui.label(
            egui::RichText::new(format!("{station} delayed · Retrying"))
                .strong()
                .color(egui::Color32::from_rgb(255, 202, 117)),
        );
        ui.small(format!("{note} · {}", self.warnings_health_label()));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().interact_size.y = 36.;
            if ui
                .add_enabled(retry, egui::Button::new("Retry"))
                .named("Retry radar")
                .clicked()
            {
                self.retry_radar(ui.ctx());
            }
            if let Some(next) = next {
                self.nearby_radar_button(ui, &next);
            }
            if mosaic
                && ui
                    .button("+ MRMS")
                    .named("Add MRMS while waiting")
                    .clicked()
            {
                self.apply_palette(PaletteAction::ToggleField(FieldLayer::Mrms), ui.ctx());
            }
        });
    }

    fn nearby_radar_button(&mut self, ui: &mut egui::Ui, next: &str) {
        let button = egui::Button::new(format!("Try {next}")).min_size(egui::vec2(0., 36.));
        if ui
            .add(button)
            .named_hint(
                "Use nearby radar",
                "Switch to a nearby station and keep this map area",
            )
            .clicked()
        {
            for (i, view) in self.views.iter_mut().enumerate() {
                if i == self.active || (self.analyst_open && self.link_cameras) {
                    view.camera_placed = true;
                    view.recenter_on_ready = false;
                    view.site = Some(next.to_owned());
                    view.fetch_failures = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_station_suggests_radar_near_the_warned_point_only() {
        use crate::render::mercator::lonlat_to_world;
        let center = lonlat_to_world(-101.26914, 36.27544);
        let mut alerts = [GeoFeature {
            rings: vec![vec![[-102., 36.], [-101., 36.], [-101., 37.], [-102., 37.]]],
            kind: overlay::FeatureKind::Warning,
            title: "High Wind Warning".into(),
            detail: String::new(),
            alert: None,
            fill: [0; 4],
            stroke: [0; 4],
        }];
        assert_eq!(
            radar_for_alert("KFWS", center, &alerts).as_deref(),
            Some("KAMA")
        );
        assert_eq!(radar_for_alert("KAMA", center, &alerts), None);
        assert_eq!(
            radar_for_alert("KFWS", lonlat_to_world(-102.1, 36.2), &alerts),
            None
        );
        alerts[0].kind = overlay::FeatureKind::Outlook;
        assert_eq!(radar_for_alert("KFWS", center, &alerts), None);
    }

    #[test]
    fn stale_or_failed_live_scans_get_actions_but_startup_and_recovered_scans_do_not() {
        let late = Duration::from_secs(26);
        assert!(!interruption(true, false, 0, Duration::from_secs(4)));
        assert!(interruption(true, false, 1, Duration::ZERO));
        assert!(interruption(true, false, 0, late));
        assert!(interruption(true, true, 0, Duration::ZERO));
        assert!(!interruption(false, true, 2, late));
    }
}
