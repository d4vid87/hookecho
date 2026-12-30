//! Lightweight viewer modes, backed by the same panes, timelines, and feeds as the workbench.
use super::*;
use crate::render::FieldLayer;
use crate::render::mercator::lonlat_to_world;
use crate::ui::a11y::Named as _;

const NATIONAL: &str = "National overview";
pub(super) const FORECAST_HOURS: [u8; 5] = [3, 6, 9, 12, 18];
const LOCAL_ANALYSIS: &str = "Analysis";

pub(super) fn national_warning_priority(feature: &GeoFeature, now: DateTime<Utc>) -> Option<u8> {
    if feature.kind != overlay::FeatureKind::Warning || !ui::priority::map_visible(feature, now) {
        return None;
    }
    match feature.alert.as_ref()?.event.as_str() {
        "Tornado Warning" => Some(2),
        "Severe Thunderstorm Warning" => Some(1),
        _ => None,
    }
}

pub(super) fn elevation_volume(view: &MapView) -> Option<&Volume> {
    view.volume.as_ref().filter(|volume| {
        let base = wxdata::level3::is_base_frame(&volume.name);
        view.retained_station.is_none() && match view.preview_base_product {
            Some(moment) => base && volume.moments[moment.index()],
            None => !base,
        }
    })
}

// The Analysis picker can place a gridded product above the base sweep. Its
// timestamp and source must describe that product, not the sweep underneath.
pub(super) fn analysis_field(view: &MapView) -> Option<(FieldLayer, &'static str, &'static str)> {
    if view.fields_on.is_empty() { return None; }
    if !view.show_radar {
        for (layer, name, source) in [
            (FieldLayer::RtmaDewpoint2m, "Dew point", "Surface analysis"),
            (FieldLayer::Cape, "Storm energy", "CAPE"),
            (FieldLayer::Srh, "Helicity", "SRH"),
            (FieldLayer::GoesC13, "Cloud tops", "GOES IR"),
            (FieldLayer::GoesVisible, "Visible", "GOES VIS"),
            (FieldLayer::GoesMidWaterVapor, "Water vapor", "GOES WV"),
            (FieldLayer::Mrms, "National", "MRMS"),
        ] {
            if view.fields_on.contains(&layer) { return Some((layer, name, source)); }
        }
    }
    let layer = FieldLayer::BASE_DRAW_ORDER.into_iter().rev().find(|&layer| {
        (layer.is_l3_grid() || matches!(layer, FieldLayer::Mesh | FieldLayer::Rotation))
            && view.fields_on.contains(&layer)
    })?;
    let name = if layer == FieldLayer::StormRelativeVelocity { "N0S" } else { layer.descriptor()?.short_name };
    let source = if layer.is_l3_grid() { "Level III" } else { "MRMS" };
    Some((layer, name, source))
}

// A live, standalone analysis grid has no underlying radar clock. Limit the
// age of the latest analysis by publication cadence, not the 1–15 minute
// refresh timer. Historical, manually selected and linked scans still use
// the normal alignment policy.
pub(super) fn live_environment_limit(view: &MapView, layer: FieldLayer) -> Option<chrono::Duration> {
    if view.show_radar || !view.timeline.following || !view.fields_on.contains(&layer) {
        return None;
    }
    match layer {
        FieldLayer::RtmaDewpoint2m | FieldLayer::Cape | FieldLayer::Srh =>
            Some(chrono::Duration::hours(2)),
        FieldLayer::GoesC13 | FieldLayer::GoesVisible | FieldLayer::GoesMidWaterVapor if view.satellite.follow_radar => Some(chrono::Duration::minutes(15)),
        _ => None,
    }
}

pub(super) fn national_camera(rect: egui::Rect) -> Camera {
    let (west, north) = lonlat_to_world(-125.0, 50.0);
    let (east, south) = lonlat_to_world(-66.0, 24.0);
    let fit = (f64::from(rect.width()) / (east - west))
        .min(f64::from(rect.height()) / (south - north));
    // The regional camera stops at 5°N. Use the phone's full width to keep
    // the Gulf Coast clear of the two-row toolbar when that limit is reached.
    let fill = if rect.width() < 600.0 && rect.height() > rect.width() { 0.96 } else { 0.82 };
    Camera {
        center: ((east + west) * 0.5, (north + south) * 0.5),
        zoom: (fit * fill / 256.0).log2().clamp(0.0, 7.0),
        ..Camera::at_lonlat(-97.0, 38.0, 4.0)
    }
}

// A public scene has a generic workspace name. Recognize the two single-source
// national layouts without re-centering a shared map or adopting a local site.
fn national_source(view: &MapView) -> Option<FieldLayer> {
    if view.site.is_some() || view.show_radar || view.fields_on.len() != 1 { return None; }
    view.fields_on.iter().copied().next()
        .filter(|layer| matches!(layer, FieldLayer::Mrms | FieldLayer::Hrrr))
}

fn matches_forecast_hour(run: Option<DateTime<Utc>>, valid: DateTime<Utc>, hour: u8) -> bool {
    run.is_some_and(|start| valid - start == chrono::Duration::hours(i64::from(hour)))
}

impl HookEchoApp {
    pub(in crate::app) fn lean_national_active(&self) -> bool {
        LIGHTWEIGHT_VIEWER && self.active_workspace.as_deref() == Some(NATIONAL)
            && self.views.get(self.active).and_then(national_source).is_some()
    }

    pub(in crate::app) fn restore_lean_national(&mut self, workspace: &crate::workspace::Workspace) {
        if !LIGHTWEIGHT_VIEWER || self.analyst_open || self.views.len() != 1 { return; }
        let Some(layer) = national_source(&self.views[0]) else { return };
        self.active_workspace = Some(NATIONAL.into());
        self.show_fronts = workspace.overlays_on.contains(&OverlayToggle::Fronts.slug());
        if !(national_timeline::FIRST_LEAD..=national_timeline::LAST_LEAD).contains(&self.hrrr_fcst_hour) {
            self.hrrr_fcst_hour = FORECAST_HOURS[0];
        }
        self.set_national_source(layer == FieldLayer::Hrrr);
    }

    pub(in crate::app) fn national_forecast(&self) -> bool {
        self.lean_national_active() && self.views[self.active].fields_on.contains(&FieldLayer::Hrrr)
    }

    pub(in crate::app) fn national_fronts_visible(&self) -> bool {
        self.show_fronts && self.active_workspace.as_deref() == Some(NATIONAL) && !self.layer_model_on()
            && !self.national_forecast() && !self.national_timeline.previewing()
    }

    pub(in crate::app) fn national_jet_visible(&self) -> bool {
        self.show_jet_stream && self.lean_national_active() && !self.national_forecast() && !self.layer_model_on()
            && !self.national_timeline.previewing()
    }

    pub(in crate::app) fn national_forecast_stamp(&self) -> Option<&wxdata::field::DataStamp> {
        self.field_state(self.active, FieldLayer::Hrrr)
            .and_then(|state| state.metadata.as_ref())
            .map(|(_, stamp)| stamp)
            .filter(|stamp| matches_forecast_hour(stamp.run_time, stamp.valid_time, self.hrrr_fcst_hour))
            .filter(|stamp| self.national_timeline.pinned_run.is_none_or(|run| stamp.run_time == Some(run)))
    }

    pub(in crate::app) fn national_forecast_ready(&self) -> bool {
        self.national_forecast_stamp().is_some_and(|stamp| stamp.valid_time > Utc::now())
    }

    pub(in crate::app) fn fit_lean_national(&mut self, map: egui::Rect) {
        let view = &mut self.views[self.active];
        view.camera = national_camera(map);
        view.camera_placed = true;
        view.camera_motion.cancel();
        view.recenter_on_ready = false;
    }

    pub(in crate::app) fn set_national_source(&mut self, forecast: bool) {
        use FieldLayer::{Hrrr, Mrms};
        self.clear_national_loop();
        self.national_timeline = Default::default();
        // Only swap the reflectivity grid. Retain the user's camera, overlays
        // and last chosen lead when comparing a forecast with observations.
        let (on, off) = if forecast { (Hrrr, Mrms) } else { (Mrms, Hrrr) };
        self.hrrr_by_timeline = false;
        self.clear_environment_point();
        self.set_field(off, false);
        self.set_field(on, true);
        self.fields.entry(on).or_default();
        // A canceled request can leave the refresh timer ahead of the data.
        if forecast && !self.national_forecast_ready() {
            self.hrrr_fetched_hour = None;
        }
    }

    pub(in crate::app) fn open_lean_radar(&mut self, ctx: &egui::Context) {
        if self.comparing_forecast() { self.close_forecast_comparison(ctx, true); }
        self.national_timeline = Default::default();
        self.clear_national_loop();
        self.analysis_focus = false;
        self.analysis_pin = None;
        self.analysis_pick = false;
        self.storm_inspector.clear_selection();
        if self.lean_national_active() {
            if let Some(session) = self.workspace_return_session.take() {
                self.restore_mode_session(session, ctx);
            }
        }
        let retain = (self.radar_session.is_none() && self.active != 0).then(|| {
            let selected = &self.views[self.active];
            (crate::workspace::PaneSnap::capture(selected), PaneSession::capture(selected))
        });
        self.switch_mode(ViewMode::Radar, ctx);
        self.set_pane_count(1);
        self.active = 0;
        let view = &mut self.views[0];
        if let Some((pane, session)) = retain {
            pane.apply(view);
            session.restore(view);
        }
        view.show_radar = true;
        view.custom_product = None;
        if view.moment != Moment::Velocity { view.moment = Moment::Reflectivity; }
        view.srv = false;
        view.fields_on.clear();
        if view.basemap.weather_product_kind().is_some() {
            view.basemap = self.settings.colorway.basemap();
        }
        if view.site.is_none() {
            let (lon, lat) = crate::render::mercator::world_to_lonlat(view.camera.center.0, view.camera.center.1);
            view.site = crate::geo::nearest_site_id(lon, lat);
        }
        self.active_workspace = None;
        self.link_cameras = false;
        self.link_times = false;
        self.lock_source_frame = false;
        self.tool = MapTool::Interrogate;
    }

    pub(in crate::app) fn open_lean_analysis(&mut self, ctx: &egui::Context) {
        if self.analyst_open && self.views.len() == STORM_ANALYSIS_MOMENTS.len() { return; }
        self.open_lean_radar(ctx);
        let source = &self.views[0];
        // The Compare template can open just after setup. PaneSession restores
        // paused, so carry the running live loop onto the linked leader.
        let playing_live = source.timeline.following && source.timeline.playing;
        let pane = crate::workspace::PaneSnap::capture(source);
        let mut session = PaneSession::capture(source);
        session.cut = None;
        session.cut_playback = false;
        session.follow_low_cut = false;
        self.switch_mode(ViewMode::Analyst, ctx);
        self.set_pane_count(STORM_ANALYSIS_MOMENTS.len());
        self.active = 0;
        for (view, moment) in self.views.iter_mut().zip(STORM_ANALYSIS_MOMENTS) {
            pane.apply(view);
            session.restore(view);
            view.camera_motion.cancel();
            view.recenter_on_ready = false;
            view.show_radar = true;
            view.custom_product = None;
            view.fields_on.clear();
            view.moment = moment;
            view.srv = false;
        }
        self.active_workspace = Some(LOCAL_ANALYSIS.into());
        self.link_cameras = true;
        self.link_times = true;
        self.lock_source_frame = true;
        self.analyst_inspector_open = false;
        self.warning_popup = None;
        self.autoplay_pending = false;
        if playing_live {
            self.views[self.active].timeline.start_live_loop();
        }
        self.pane_shown.clear();
    }

    // Keep the user's local radar session and the four-product default intact.
    // The gridded layers have their own update clocks, so only link the cameras.
    pub(super) fn lean_storm_environment(&mut self, ctx: &egui::Context, point: [f64; 2], enable: bool) {
        self.open_lean_analysis(ctx);
        let (moments, layers) = analyst_preset(if enable { 2 } else { 0 }).unwrap();
        self.active = 0;
        self.analysis_focus = false;
        self.analysis_pick = false;
        self.analysis_pin = None;
        self.link_cameras = true;
        self.link_times = !enable;
        self.lock_source_frame = !enable;
        let mut camera = self.views[0].camera;
        camera.center = lonlat_to_world(point[0], point[1]);
        if enable { camera.zoom = camera.zoom.clamp(5., 8.); }
        for (i, view) in self.views.iter_mut().enumerate() {
            view.camera_motion.cancel();
            view.recenter_on_ready = false;
            view.camera = camera;
            view.fields_on.clear();
            view.fields_on.extend(layers[i]);
            view.moment = moments[i];
            view.srv = false;
            view.show_radar = !enable;
            view.custom_product = None;
            view.timeline.playing = false;
        }
        self.pane_shown.clear();
        ctx.request_repaint();
    }

    pub(in crate::app) fn open_lean_national(&mut self, ctx: &egui::Context) {
        if self.comparing_forecast() { self.close_forecast_comparison(ctx, true); }
        if self.lean_national_active() { return; }
        self.open_lean_radar(ctx);
        self.workspace_return_session = Some(self.capture_mode_session());
        self.fit_lean_national(ctx.content_rect());
        Self::reset_national_panel(ctx);
        let view = &mut self.views[0];
        view.site = None;
        view.show_radar = false;
        view.show_legend = true;
        view.timeline.go_head();
        self.active_workspace = Some(NATIONAL.into());
        self.hrrr_fcst_hour = FORECAST_HOURS[0];
        self.set_national_source(false);
        // Only a fresh visit resets both layers. Switching to HRRR and back
        // preserves the user's choices and reuses the current analyses.
        self.show_fronts = true;
        self.show_jet_stream = true;
        if self.request_health(jet_stream::LANE).state() == HealthState::Failed {
            self.jet_last_fetch = None;
        }
        if self.request_health(RequestLane::Feed("Surface analysis")).state() == HealthState::Failed {
            self.fronts_last_fetch = None;
        }
        self.filters.outlook_day = 0;
        self.filters.show_alerts = true;
        self.warning_popup = None;
        self.rebuild_overlays();
    }

    pub(super) fn set_workspace_theme(&mut self, theme: crate::workspace_style::Colorway) {
        self.settings.colorway = theme;
        self.apply_workspace_map(theme.basemap(), true);
    }

    pub(super) fn set_lean_basemap(&mut self, style: crate::tiles::BasemapStyle) {
        self.apply_workspace_map(style, false);
    }

    fn apply_workspace_map(&mut self, style: crate::tiles::BasemapStyle, keep_weather: bool) {
        use crate::tiles::BasemapStyle;
        // Satellite and regional observations can themselves occupy the map slot.
        let replace = |map: BasemapStyle| !keep_weather ||
            (!map.timed() && map.weather_product_kind().is_none());
        if replace(BasemapStyle::from_slug(&self.settings.basemap)) {
            style.slug().clone_into(&mut self.settings.basemap);
        }
        self.request_settings_save();
        self.settings_checked = None;
        for view in &mut self.views {
            if replace(view.basemap) { view.basemap = style; }
        }
        // Keep the preference when a mode switch restores a previous view.
        for session in [&mut self.radar_session, &mut self.analyst_session, &mut self.workspace_return_session]
            .into_iter().flatten()
        {
            for pane in &mut session.workspace.panes {
                if replace(BasemapStyle::from_slug(&pane.basemap)) {
                    style.slug().clone_into(&mut pane.basemap);
                }
            }
        }
    }

    pub(in crate::app) fn open_lean_warning_on_map(&mut self, ctx: &egui::Context, lon: f64, lat: f64) -> bool {
        if !self.lean_national_active() { return false; }
        let now = Utc::now();
        let hits: Vec<_> = self.alert_features.iter()
            .filter(|feature| national_warning_priority(feature, now).is_some() && feature.contains(lon, lat))
            .collect();
        let cards = ui::warning_window::cards_for_hits(&hits);
        let Some(first) = cards.first() else { return false };
        let Some(feature) = hits.into_iter().find(|feature|
            feature.alert.as_ref().is_some_and(|alert| alert.id == first.info.id)
        ).cloned() else { return false };
        self.open_lean_radar(ctx);
        self.views[self.active].timeline.go_head();
        self.fit_lean_warning(&feature, None, ctx);
        self.watch_lean_warning(&first.info.id);
        self.warning_context.warning_point(&first.info, [lon, lat]);
        self.open_bulletin_panel(ui::warning_window::WarningPopup::new(cards, true));
        ctx.request_repaint();
        true
    }

    pub(super) fn lean_tilt_controls(&mut self, ui: &mut egui::Ui) {
        use super::lean_chrome::detail;
        detail::heading(ui, egui_phosphor::regular::ANGLE, "Elevation");
        let view = &self.views[self.active];
        let Some(volume) = elevation_volume(view) else {
            detail::hint(ui, "Waiting for the selected radar scan.");
            return;
        };
        if !volume.moments[view.moment.index()] {
            detail::hint(ui, "No elevations available for this product on this scan.");
            return;
        }
        if view.preview_base_product.is_some() {
            if let Some(angle) = volume.elevations.get(view.tilt) {
                detail::status(ui, &format!("{angle:.1}° · Lowest tilt"));
            }
            detail::hint(ui, "Choose Level II for more elevations.");
            return;
        }
        let tilts = volume.available_tilts(view.moment);
        if tilts.is_empty() {
            detail::hint(ui, "No elevations available for this product on this scan.");
            return;
        }
        let latest = |moment, index| {
            let cut = if moment == view.moment && index == view.tilt { view.selected_cut_ms() } else { None };
            volume.observation_time(moment, index, cut).map(|time| time.newest_radial_ms)
        };
        let clock = |time: Option<i64>| time.and_then(DateTime::<Utc>::from_timestamp_millis)
            .map_or_else(|| "—".to_string(), |t| t.format("%H:%M:%S").to_string());
        let newest = tilts.iter().filter_map(|&i| latest(view.moment, i)).max();
        if let Some(status) = volume.live_status.as_ref().filter(|s| s.stream_active) {
            let angle = status.current_elevation_deg.map_or(String::new(), |a| format!(" · receiving {a:.1}°"));
            let expected = if status.cuts_expected > 0 { format!("/{}", status.cuts_expected) } else { String::new() };
            detail::hint(ui, &format!("VCP {} · {}{expected} cuts{angle}", status.vcp, status.cuts_received));
        }
        detail::hint(ui, "Last radial · UTC · newest in green");
        let mut pick = None;
        let space = ui.spacing().item_spacing.x;
        let columns = ((ui.available_width() + space) / (61.0 + space)).floor().clamp(1.0, 6.0) as usize;
        let width = (ui.available_width() + space) / columns as f32 - space;
        for row in tilts.chunks(columns) {
            ui.horizontal(|ui| {
                for &index in row {
                    let label = format!("{:.1}°", volume.elevations[index]);
                    let time = latest(view.moment, index);
                    if detail::timed_tilt(ui, width, index == view.tilt, &label, &clock(time), time.is_some() && time == newest) {
                        pick = Some(volume.elevations[index]);
                    }
                }
            });
        }
        let newest_for = |moment| clock(if view.moment == moment { newest } else {
            volume.available_tilts(moment).into_iter().filter_map(|i| latest(moment, i)).max()
        });
        detail::hint(ui, &format!("REF {}  ·  VEL {}  UTC", newest_for(Moment::Reflectivity), newest_for(Moment::Velocity)));
        if let Some(hint) = self.next_velocity_cut_hint(self.active, ui.ctx()) {
            detail::hint(ui, &hint);
        }
        if let Some(angle) = pick {
            self.apply_elevation(angle);
        }
    }

    pub(super) fn apply_elevation(&mut self, angle: f32) {
            for view in &mut self.views {
                // Multi-pane stations may use different scan strategies. Match angles, not indices.
                let Some(tilt) = elevation_volume(view).and_then(|v| v.available_tilts(view.moment)
                    .into_iter().min_by(|&a, &b| (v.elevations[a] - angle).abs()
                        .total_cmp(&(v.elevations[b] - angle).abs()))
                    .filter(|&i| (v.elevations[i] - angle).abs() < 0.15)) else { continue; };
                view.follow_low_cut = false;
                view.cut_selection = None;
                if view.timeline.cut_playback { view.timeline.enable_cut_playback(false); }
                view.tilt = tilt;
                view.clamp_tilt();
                view.clamp_tilt_to_moment();
            }
    }

    pub(in crate::app) fn lean_analysis_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            let view = &self.views[self.active];
            let selected = analysis_field(view).is_none().then_some((view.moment, view.moment == Moment::Velocity && view.srv));
            ui.menu_button("Products", |ui| {
                ui.set_min_width(210.0);
                ui.spacing_mut().interact_size.y = 34.0;
                let height = (ctx.content_rect().height() - 170.0).clamp(220.0, 460.0);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.strong("Selected pane");
                ui.label("NEXRAD Level II");
                for product in crate::products::PRODUCTS {
                    if ui.selectable_label(selected == Some((product.moment, false)), product.name).clicked() {
                        self.select_analysis_product(product.moment, false, ctx);
                        ui.close();
                    }
                }
                if ui.selectable_label(selected == Some((Moment::Velocity, true)), "Storm-relative velocity (derived)").clicked() {
                    self.select_analysis_product(Moment::Velocity, true, ctx);
                    ui.close();
                }
                ui.separator();
                ui.label("NEXRAD Level III");
                for (layer, label) in [
                    (FieldLayer::StormRelativeVelocity, "Storm-relative velocity (0.5°)"),
                    (FieldLayer::EchoTops, "Echo tops"),
                    (FieldLayer::Vil, "Vertically integrated liquid"),
                    (FieldLayer::Hca, "Hydrometeor classification"),
                    (FieldLayer::Daa, "Digital one-hour accumulation"),
                    (FieldLayer::Oha, "One-hour precipitation total"),
                    (FieldLayer::Dsa, "Storm-total accumulation"),
                ] {
                    self.lean_field_control(ui, layer, label);
                }
                });
            }).response.named("Analysis products");
            ui.menu_button("MRMS", |ui| {
                ui.spacing_mut().interact_size.y = 34.0;
                self.lean_field_control(ui, FieldLayer::Mesh, "Estimated hail size");
                self.lean_field_control(ui, FieldLayer::Rotation, "Rotation tracks");
            }).response.named("Analysis MRMS");
            ui.menu_button("Radar tools", |ui| {
                ui.spacing_mut().interact_size.y = 34.0;
                for (tool, label) in [
                    (MapTool::Interrogate, "Inspect radar value"),
                    (MapTool::BoxZoom, "Zoom to area"),
                    (MapTool::Measure, "Measure distance and bearing"),
                    (MapTool::StormTrack, "Draw storm track"),
                    (MapTool::RegionStats, "Area statistics"),
                    (MapTool::CrossSection, "Cross-section"),
                    (MapTool::Draw, "Draw on the map"),
                ] {
                    if ui.selectable_label(self.tool == tool, label).clicked() {
                        self.apply_palette(PaletteAction::Tool(tool), ctx);
                        ui.close();
                    }
                }
                if self.velocity_pin_menu(ui) { ui.close(); }
            }).response.named("Analysis radar tools");
        });
    }

    pub(super) fn select_analysis_product(&mut self, moment: Moment, relative: bool, ctx: &egui::Context) {
        if self.worldwide_view() { return; }
        // Keep Prism comparisons distinct when a product is already visible.
        let selected = self.active;
        let view = &self.views[selected];
        if !self.phone_active && self.settings.layout == crate::workspace_style::Layout::Prism
            && analysis_field(view).is_none() && (view.moment, view.srv) != (moment, relative) {
            if let Some(peer) = self.views.iter().enumerate().position(|(i, v)| {
                i != selected && v.show_radar && analysis_field(v).is_none()
                    && (v.moment, v.srv) == (moment, relative)
            }) {
                let old = (view.moment, view.srv);
                self.active = peer;
                self.apply_palette(PaletteAction::SetMoment(old.0, old.1), ctx);
                self.active = selected;
            }
        }
        // A previous grid would obscure the newly selected sweep and its readings.
        while let Some((layer, _, _)) = analysis_field(&self.views[self.active]) {
            self.set_field(layer, false);
        }
        self.views[self.active].show_radar = true;
        self.views[self.active].srv = relative;
        self.apply_palette(PaletteAction::SetMoment(moment, relative), ctx);
    }

    // Older shared workspaces can open with fewer than four products.
    pub(super) fn paint_lean_analysis_caption(&self, ui: &egui::Ui, pane: usize, rect: egui::Rect) {
        if !LIGHTWEIGHT_VIEWER || !self.analyst_open || self.comparing_forecast() { return; }
        let view = &self.views[pane];
        let name = match (view.moment, view.srv) {
            (Moment::CorrelationCoefficient, _) => "Correlation coefficient",
            (Moment::Reflectivity, _) => "Reflectivity",
            (moment, srv) => crate::products::name(moment, srv),
        };
        let title = if let Some((layer, product, source)) = analysis_field(view) {
            let status = match self.field_time_status(pane, layer) {
                Some((valid, _, _, true)) if self.field_aligned(pane, layer) =>
                    crate::timefmt::fmt_clock(valid, self.active_tz(), false),
                Some((_, _, _, false)) => "outside selected scan time".into(),
                _ => "waiting".into(),
            };
            format!("{product} · {status} · {source}")
        } else if let Some(time) = view.presented_time() {
            let clock = crate::timefmt::fmt_clock(time, self.active_tz(), false);
            match view.painted_nexrad_level() {
                Some(level) => format!("{name} · {clock} · {}", level.label()),
                None => format!("{name} · {clock}"),
            }
        } else { name.into() };
        let painter = ui.painter().with_clip_rect(rect);
        let text = painter.layout(title, egui::FontId::proportional(13.0), egui::Color32::WHITE,
            (rect.width() - 24.0).max(60.0));
        let has_scale = view.show_legend && view.show_radar && view.volume.is_some();
        let pos = rect.left_top() + egui::vec2(12.0, if has_scale { 28.0 } else { 12.0 });
        painter.rect_filled(egui::Rect::from_min_size(pos, text.size()).expand(5.0), 4.0,
            egui::Color32::from_black_alpha(215));
        painter.galley(pos, text, egui::Color32::WHITE);
    }

    fn lean_field_control(&mut self, ui: &mut egui::Ui, layer: FieldLayer, label: &str) {
        let active = self.views[self.active].fields_on.contains(&layer);
        if ui.selectable_label(active, label).named_toggle(label, active).clicked() {
            let layers: Vec<_> = self.views[self.active].fields_on.iter().copied().collect();
            for layer in layers { self.set_field(layer, false); }
            self.views[self.active].show_radar = true;
            if !active { self.set_field(layer, true); }
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_caption_identifies_the_selected_field_above_the_sweep() {
        let mut view = MapView::new(Some("KDMX".into()), Camera::at_lonlat(-93.7, 41.7, 7.0));
        view.show_radar = false;
        for layer in analyst_preset(2).unwrap().1.into_iter().flatten() {
            view.fields_on.insert(layer);
            assert_eq!(analysis_field(&view).unwrap().0, layer);
            view.fields_on.clear();
        }
        view.show_radar = true;
        assert_eq!(analysis_field(&view), None);
        for (layer, name, source) in [
            (FieldLayer::StormRelativeVelocity, "N0S", "Level III"),
            (FieldLayer::EchoTops, "Echo tops", "Level III"),
            (FieldLayer::Mesh, "MESH", "MRMS"),
        ] {
            view.fields_on.insert(layer);
            assert_eq!(analysis_field(&view), Some((layer, name, source)));
            view.fields_on.remove(&layer);
        }
    }

    #[test]
    fn only_standalone_live_environment_grids_use_their_own_clock() {
        let mut view = MapView::new(Some("KDMX".into()), Camera::at_lonlat(-93.7, 41.7, 7.0));
        view.timeline.go_head();
        let layer = FieldLayer::Cape;
        view.fields_on.insert(layer);
        view.show_radar = true;
        assert_eq!(live_environment_limit(&view, layer), None);
        view.show_radar = false;
        assert_eq!(live_environment_limit(&view, layer), Some(chrono::Duration::hours(2)));
        view.fields_on.insert(FieldLayer::GoesC13);
        view.satellite.follow_radar = true;
        assert_eq!(live_environment_limit(&view, FieldLayer::GoesC13), Some(chrono::Duration::minutes(15)));
        view.satellite.follow_radar = false;
        assert_eq!(live_environment_limit(&view, FieldLayer::GoesC13), None);
        view.timeline.following = false;
        assert_eq!(live_environment_limit(&view, layer), None);
    }

    #[test]
    fn elevation_choices_wait_for_the_selected_station_and_source() {
        let mut view = MapView::new(Some("KDMX".into()), Camera::at_lonlat(-93.7, 41.7, 7.0));
        assert!(elevation_volume(&view).is_none());
        let scan = Arc::new(level2::decode_volume(
            include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec(),
        ).unwrap());
        view.show_volume(scan.clone(), "KDMX20260819_000000_V06".into(), Utc::now());
        assert!(elevation_volume(&view).is_some());
        view.preview_base_product = Some(Moment::Reflectivity);
        assert!(elevation_volume(&view).is_none());
        view.show_volume(scan, "KDMX20260819_000000_N0B".into(), Utc::now());
        assert!(elevation_volume(&view).is_some());
        view.preview_base_product = None;
        assert!(elevation_volume(&view).is_none());
        view.preview_base_product = Some(Moment::Reflectivity);
        view.retained_station = Some("KDMX".into());
        assert!(elevation_volume(&view).is_none());
    }

    #[test]
    fn shared_national_view_requires_one_grid_and_no_station() {
        let mut view = MapView::new(None, Camera::at_lonlat(-95.5, 38.0, 4.0));
        view.show_radar = false;
        for layer in [FieldLayer::Mrms, FieldLayer::Hrrr] {
            view.fields_on.clear();
            view.fields_on.insert(layer);
            assert_eq!(national_source(&view), Some(layer));
        }
        view.fields_on.insert(FieldLayer::Mrms);
        assert_eq!(national_source(&view), None);
        view.fields_on.remove(&FieldLayer::Hrrr);
        view.site = Some("KFWS".into());
        assert_eq!(national_source(&view), None);
        view.site = None;
        view.show_radar = true;
        assert_eq!(national_source(&view), None);
    }

    #[test]
    fn only_a_matching_model_run_and_lead_can_be_displayed() {
        let run = DateTime::parse_from_rfc3339("2026-12-13T23:00:00Z").unwrap().to_utc();
        let valid = run + chrono::Duration::hours(6);
        assert!(matches_forecast_hour(Some(run), valid, 6));
        assert!(!matches_forecast_hour(Some(run), valid, 3));
        assert!(!matches_forecast_hour(None, valid, 6));
        assert!(!matches_forecast_hour(Some(run), valid + chrono::Duration::minutes(5), 6));
    }

    #[test]
    fn national_view_keeps_its_center_and_zoom_when_tilted_and_rotated() {
        for vp in [(393.0, 852.0), (1392.0, 1150.0)] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(vp.0, vp.1));
            let mut camera = national_camera(rect);
            camera.restrict_north_america(vp);
            let original = camera;
            for (pitch, bearing) in [(45., 0.), (60., 90.), (60., 180.), (60., 0.), (0., 0.)] {
                camera.set_orientation(pitch, bearing);
                camera.restrict_north_america(vp);
                assert_eq!(camera.zoom, original.zoom);
                assert!((camera.center.0 - original.center.0).abs() < 1e-12);
                assert!((camera.center.1 - original.center.1).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn national_camera_keeps_the_contiguous_us_inside_a_phone_view() {
        for vp in [(360.0, 640.0), (393.0, 852.0)] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(vp.0, vp.1));
            let mut camera = national_camera(rect);
            camera.restrict_north_america(vp);
            for point in [(-125.0, 50.0), (-66.0, 24.0)] {
                let (x, y) = camera.world_to_screen(lonlat_to_world(point.0, point.1), vp);
                assert!(rect.contains(egui::pos2(x, y)) && y <= rect.bottom() - 112.0, "{x}, {y}");
            }
        }
    }
}
