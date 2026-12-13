//! Lightweight viewer modes, backed by the same panes, timelines, and feeds as the workbench.
use super::*;
use crate::render::FieldLayer;
use crate::render::mercator::lonlat_to_world;
use crate::ui::a11y::Named as _;

const NATIONAL: &str = "National overview";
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
fn analysis_field(view: &MapView) -> Option<(FieldLayer, &'static str, &'static str)> {
    if view.fields_on.is_empty() { return None; }
    let layer = FieldLayer::BASE_DRAW_ORDER.into_iter().rev().find(|&layer| {
        (layer.is_l3_grid() || matches!(layer, FieldLayer::Mesh | FieldLayer::Rotation))
            && view.fields_on.contains(&layer)
    })?;
    let name = if layer == FieldLayer::StormRelativeVelocity { "N0S" } else { layer.descriptor()?.short_name };
    let source = if layer.is_l3_grid() { "Level III" } else { "MRMS" };
    Some((layer, name, source))
}

fn national_camera(rect: egui::Rect) -> Camera {
    let (west, north) = lonlat_to_world(-125.0, 50.0);
    let (east, south) = lonlat_to_world(-66.0, 24.0);
    let fit = (f64::from(rect.width()) / (east - west))
        .min(f64::from(rect.height()) / (south - north));
    Camera {
        center: ((east + west) * 0.5, (north + south) * 0.5),
        zoom: (fit * 0.82 / 256.0).log2().clamp(0.0, 7.0),
        ..Camera::at_lonlat(-97.0, 38.0, 4.0)
    }
}

impl HookEchoApp {
    pub(in crate::app) fn lean_national_active(&self) -> bool {
        LIGHTWEIGHT_VIEWER && self.active_workspace.as_deref() == Some(NATIONAL)
            && self.views.get(self.active).is_some_and(|view| {
                !view.show_radar && view.fields_on.contains(&FieldLayer::Mrms)
            })
    }

    pub(in crate::app) fn open_lean_radar(&mut self, ctx: &egui::Context) {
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
            view.basemap = crate::tiles::BasemapStyle::default();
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
        self.pane_shown.clear();
    }

    pub(in crate::app) fn open_lean_national(&mut self, ctx: &egui::Context) {
        if self.lean_national_active() { return; }
        self.open_lean_radar(ctx);
        self.workspace_return_session = Some(self.capture_mode_session());
        let view = &mut self.views[0];
        view.site = None;
        view.show_radar = false;
        view.camera = national_camera(ctx.content_rect());
        view.camera_placed = true;
        view.camera_motion.cancel();
        view.recenter_on_ready = false;
        view.fields_on.insert(FieldLayer::Mrms);
        view.timeline.go_head();
        self.active_workspace = Some(NATIONAL.into());
        self.show_fronts = true;
        self.filters.outlook_day = 0;
        self.filters.show_alerts = true;
        self.warning_popup = None;
        self.rebuild_overlays();
    }

    pub(super) fn set_lean_basemap(&mut self, style: crate::tiles::BasemapStyle) {
        self.set_basemap(style);
        self.settings_checked = None;
        for view in &mut self.views {
            view.basemap = style;
        }
        // Keep the preference when a mode switch restores a previous view.
        for session in [&mut self.radar_session, &mut self.analyst_session, &mut self.workspace_return_session]
            .into_iter().flatten()
        {
            for pane in &mut session.workspace.panes {
                style.slug().clone_into(&mut pane.basemap);
            }
        }
    }

    pub(in crate::app) fn open_lean_warning_on_map(&mut self, ctx: &egui::Context, lon: f64, lat: f64) -> bool {
        if !self.lean_national_active() { return false; }
        let now = Utc::now();
        let selected = self.alert_features.iter()
            .filter_map(|feature| national_warning_priority(feature, now).map(|priority| (feature, priority)))
            .filter(|(feature, _)| feature.contains(lon, lat))
            .max_by_key(|(_, priority)| *priority)
            .map(|(feature, _)| feature.clone());
        let Some(feature) = selected else { return false };
        self.open_lean_radar(ctx);
        self.views[self.active].timeline.go_head();
        self.fit_lean_warning(&feature, None, ctx);
        if let Some(alert) = &feature.alert {
            self.watch_lean_warning(&alert.id);
        }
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
        let mut pick = None;
        let space = ui.spacing().item_spacing.x;
        let columns = ((ui.available_width() + space) / (59.0 + space)).floor().clamp(1.0, 6.0) as usize;
        let width = (ui.available_width() + space) / columns as f32 - space;
        for row in tilts.chunks(columns) {
            ui.horizontal(|ui| {
                for &index in row {
                    let label = format!("{:.1}°", volume.elevations[index]);
                    if detail::option(ui, width, index == view.tilt, &format!("Select elevation {label}"), &label) {
                        pick = Some(index);
                    }
                }
            });
        }
        if let Some(tilt) = pick {
            for view in &mut self.views {
                view.follow_low_cut = false;
                view.cut_selection = None;
                if view.timeline.cut_playback { view.timeline.enable_cut_playback(false); }
                view.tilt = tilt;
                view.clamp_tilt();
                view.clamp_tilt_to_moment();
            }
        }
    }

    pub(in crate::app) fn lean_analysis_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            let view = &self.views[self.active];
            let selected = (view.moment, view.srv);
            ui.menu_button("Products", |ui| {
                ui.set_min_width(210.0);
                ui.spacing_mut().interact_size.y = 34.0;
                let height = (ctx.content_rect().height() - 170.0).clamp(220.0, 460.0);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.strong("Selected pane");
                ui.label("NEXRAD Level II");
                for product in crate::products::PRODUCTS {
                    if ui.selectable_label(selected == (product.moment, false), product.name).clicked() {
                        self.set_field(FieldLayer::StormRelativeVelocity, false);
                        self.apply_palette(PaletteAction::SetMoment(product.moment, false), ctx);
                        ui.close();
                    }
                }
                if ui.selectable_label(selected == (Moment::Velocity, true), "Storm-relative velocity (derived)").clicked() {
                    self.set_field(FieldLayer::StormRelativeVelocity, false);
                    self.apply_palette(PaletteAction::SetMoment(Moment::Velocity, true), ctx);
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

    pub(super) fn paint_lean_analysis_caption(&self, ui: &egui::Ui, pane: usize, rect: egui::Rect) {
        if !LIGHTWEIGHT_VIEWER || !self.analyst_open { return; }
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
    fn national_camera_keeps_the_contiguous_us_inside_a_phone_view() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360.0, 640.0));
        let camera = national_camera(rect);
        for point in [(-125.0, 50.0), (-66.0, 24.0)] {
            let (x, y) = camera.world_to_screen(lonlat_to_world(point.0, point.1), (rect.width(), rect.height()));
            assert!(rect.contains(egui::pos2(x, y)));
        }
    }
}
