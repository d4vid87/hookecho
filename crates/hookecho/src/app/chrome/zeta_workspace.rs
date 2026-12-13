//! Reference-inspired desktop workspace, backed by HookEcho's existing actions and public feeds.
//! This is independent chrome: no vendor branding, account UI, or unavailable services.

use super::*;
use crate::ui::a11y::Named as _;

const ACCENT: egui::Color32 = egui::Color32::from_rgb(247, 202, 50);
const MENU_ID: &str = "station_inspector_page";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceMode {
    Radar,
    Mrms,
    Satellite,
    Forecasts,
}

impl SourceMode {
    const ALL: [Self; 4] = [Self::Radar, Self::Mrms, Self::Satellite, Self::Forecasts];
    fn label(self) -> &'static str {
        match self {
            Self::Radar => "Radar",
            Self::Mrms => "MRMS",
            Self::Satellite => "Satellite",
            Self::Forecasts => "Forecasts",
        }
    }
    fn for_action(action: PaletteAction) -> Option<Self> {
        use crate::render::FieldLayer as F;
        use wxdata::field::FieldFamily;
        match action {
            PaletteAction::SetMoment(..) => Some(Self::Radar),
            PaletteAction::ToggleField(field) => {
                if matches!(field, F::MrmsReflectivityTrail | F::SnowBands) {
                    return Some(Self::Mrms);
                }
                match field.descriptor()?.family {
                    FieldFamily::Radar => Some(Self::Radar),
                    FieldFamily::Mrms => Some(Self::Mrms),
                    FieldFamily::Satellite => Some(Self::Satellite),
                    FieldFamily::Model => Some(Self::Forecasts),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    fn animation_source(self) -> crate::settings::AnimationSource {
        use crate::settings::AnimationSource as A;
        match self {
            Self::Radar => A::Radar,
            Self::Mrms => A::Mrms,
            Self::Satellite => A::Satellite,
            Self::Forecasts => A::Forecasts,
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Radar => "Selected station's observed radar",
            Self::Mrms => "NOAA national radar mosaics and derived fields",
            Self::Satellite => "Satellite imagery and lightning products",
            Self::Forecasts => "NOAA NDFD forecasts and model guidance",
        }
    }
}

/// Keep the main products ahead of extended catalogs, regardless of registry insertion order.
/// Search metadata as well as friendly labels so terms such as "reflectivity" find the mosaic.
fn source_product_rows<'a>(
    entries: &'a [PaletteEntry],
    mode: SourceMode,
    query: &str,
) -> Vec<&'a PaletteEntry> {
    use crate::render::FieldLayer as F;
    let query = query.trim().to_lowercase();
    let mut rows: Vec<_> = entries
        .iter()
        .filter(|entry| {
            if SourceMode::for_action(entry.action) != Some(mode) {
                return false;
            }
            if query.is_empty()
                || entry.label.to_lowercase().contains(&query)
                || entry.desc.to_lowercase().contains(&query)
            {
                return true;
            }
            match entry.action {
                PaletteAction::ToggleField(field) => field.descriptor().is_some_and(|descriptor| {
                    descriptor.display_name.to_lowercase().contains(&query)
                        || descriptor
                            .search_aliases
                            .iter()
                            .any(|alias| alias.to_lowercase().contains(&query))
                }),
                _ => false,
            }
        })
        .collect();
    rows.sort_by_key(|entry| {
        matches!(
            entry.action,
            PaletteAction::ToggleField(F::MrmsCatalog(_) | F::GoesCatalog(_))
        )
    });
    rows
}

/// A source choice replaces only other selectable source products. Analysis and auxiliary
/// overlays remain intact. Selecting the already active product is idempotent.
fn source_field_changes(
    enabled: &std::collections::HashSet<crate::render::FieldLayer>,
    choice: PaletteAction,
) -> Vec<crate::render::FieldLayer> {
    let target = match choice {
        PaletteAction::ToggleField(field) => Some(field),
        _ => None,
    };
    let mut changes: Vec<_> = enabled
        .iter()
        .copied()
        .filter(|field| {
            Some(*field) != target
                && SourceMode::for_action(PaletteAction::ToggleField(*field)).is_some()
        })
        .collect();
    if let Some(target) = target {
        if !enabled.contains(&target) {
            changes.push(target);
        }
    }
    changes
}

/// Regional MRMS products have no useful pixels at the default CONUS camera.
/// Frame the published grid footprint when one is chosen from the source menu.
fn regional_mrms_camera(action: PaletteAction) -> Option<crate::render::mercator::Camera> {
    use crate::render::FieldLayer as F;
    let PaletteAction::ToggleField(F::MrmsCatalog(index)) = action else {
        return None;
    };
    let product = wxdata::mrms::CATALOG.get(index as usize)?.product;
    let (lon, lat, zoom) = match product.split_once('/')?.0 {
        "ALASKA" => (-151.0, 61.0, 4.4),
        "HAWAII" => (-157.5, 20.5, 6.1),
        "GUAM" => (145.0, 13.5, 6.3),
        "CARIB" => (-75.0, 17.5, 5.1),
        _ => return None,
    };
    Some(crate::render::mercator::Camera::at_lonlat(lon, lat, zoom))
}

const MINT: egui::Color32 = egui::Color32::from_rgb(167, 223, 204);
const MUTED: egui::Color32 = egui::Color32::from_rgb(172, 193, 202);

#[path = "station_pages.rs"]
mod station_pages;
use station_pages::Page;

enum Nav {
    Page(Page),
    Close,
    Alerts,
}

type InspectorTrail = Vec<(Page, Option<egui::Id>)>;

fn inspector_bounds(map: egui::Rect, compact: bool, home: bool, compare: bool) -> egui::Rect {
    if compact {
        let height = map.height() * 0.60;
        // Keep the four home actions thumb-sized, leaving a map on shorter screens.
        let height = if home { height.max(355.0).min(map.height() * 0.72) } else { height };
        return egui::Rect::from_min_max(egui::pos2(map.left(), map.bottom() - height), map.max);
    }
    let inset = 12.0;
    let preferred = if home { 255.0 } else if compare { 364.0 } else { 298.0 };
    let width = (map.width() - 2.0 * inset).max(1.0).min(preferred);
    let top = (map.height() * 0.15).min(98.0);
    egui::Rect::from_min_max(
        egui::pos2(map.right() - inset - width, map.top() + top),
        egui::pos2(map.right() - inset, map.bottom() - inset),
    )
}

fn inspector_style(ui: &mut egui::Ui, compact: bool) {
    // This dark map surface is also used over the light basemap.
    *ui.visuals_mut() = egui::Visuals::dark();
    ui.visuals_mut().override_text_color = Some(egui::Color32::from_rgb(237, 245, 245));
    ui.visuals_mut().selection.bg_fill = egui::Color32::from_rgb(44, 72, 72);
    ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, MINT);
    ui.visuals_mut().widgets.inactive.bg_fill = egui::Color32::from_rgb(28, 48, 62);
    ui.visuals_mut().widgets.hovered.bg_fill = egui::Color32::from_rgb(40, 62, 75);
    ui.spacing_mut().interact_size.y = if compact { 44.0 } else { 34.0 };
    ui.spacing_mut().button_padding = egui::vec2(7.0, 4.0);
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 3.0);
}

fn menu_row(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let text = egui::RichText::new(label).size(14.0);
    let text = if label == "Station radar" { text.color(MINT).strong() } else { text };
    let button = egui::Button::new(text)
        .right_text(if selected { egui_phosphor::regular::CHECK } else { egui_phosphor::regular::CARET_RIGHT })
        .wrap()
        .min_size(egui::vec2(ui.available_width(), ui.spacing().interact_size.y))
        .frame_when_inactive(selected)
        .corner_radius(5.0);
    let response = ui.add(button).named_toggle(label, selected);
    if response.clicked() { response.request_focus(); }
    response
}

fn section(ui: &mut egui::Ui, label: &str) {
    ui.separator();
    ui.label(egui::RichText::new(label).size(12.0).strong().color(MUTED));
}

impl HookEchoApp {
    pub(super) fn zeta_animation_family(&self) -> Option<crate::settings::AnimationSource> {
        let mut modes = SourceMode::ALL.into_iter().filter(|mode| {
            (*mode == SourceMode::Radar && self.views[self.active].show_radar)
                || (*mode == SourceMode::Forecasts && self.views[self.active].basemap.ndfd_layer().is_some())
                || self.views[self.active].fields_on.iter().any(|field| {
                    SourceMode::for_action(PaletteAction::ToggleField(*field)) == Some(*mode)
                })
        });
        let first = modes.next()?;
        modes.next().is_none().then(|| first.animation_source())
    }

    pub(super) fn sync_animation_speed(&mut self, ctx: &egui::Context) {
        let key = egui::Id::new(("zeta_animation_source", self.active));
        let current = self.zeta_animation_family();
        let previous =
            ctx.data_mut(|d| d.get_temp::<Option<crate::settings::AnimationSource>>(key));
        let before = self.settings.source_animation_speeds;
        match previous {
            None => {
                if let Some(current) = current {
                    self.views[self.active].timeline.speed =
                        self.settings.source_animation_speeds.get(current);
                }
            }
            Some(previous) if previous != current => {
                self.views[self.active].timeline.speed = self
                    .settings
                    .source_animation_speeds
                    .switch(previous, current, self.views[self.active].timeline.speed);
            }
            _ => {
                if let Some(current) = current {
                    // History controls can also change speed. Save that edit even if the
                    // user closes the app before switching sources.
                    self.settings.source_animation_speeds.set(current, self.views[self.active].timeline.speed);
                }
            }
        }
        if before != self.settings.source_animation_speeds {
            self.request_settings_save();
        }
        ctx.data_mut(|d| d.insert_temp(key, current));
    }

    pub(super) fn zeta_workspace_controls(&mut self, ctx: &egui::Context) {
        use egui_phosphor::regular as ph;
        let menu_open = Self::station_inspector_open(ctx);
        let active_modes: Vec<_> = SourceMode::ALL
            .into_iter()
            .filter(|mode| {
                (*mode == SourceMode::Radar && self.views[self.active].show_radar)
                    || (*mode == SourceMode::Forecasts && self.views[self.active].basemap.ndfd_layer().is_some())
                    || self.views[self.active].fields_on.iter().any(|field| {
                        SourceMode::for_action(PaletteAction::ToggleField(*field)) == Some(*mode)
                    })
            })
            .collect();
        let source_label = if self.worldwide_view() { "Worldwide radar" } else { match active_modes.as_slice() {
            [mode] => mode.label(),
            [] => "Sources",
            _ => "Mixed sources",
        } };
        let mut choose_source = None;
        let mut choose_ndfd_style = None;
        let mut action = None;
        let mut worldwide = false;
        let mut open_search = false;
        let entries = self.palette_entries();
        let top = egui::Area::new("zeta_workspace_top".into())
            .order(egui::Order::Middle)
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 24.0))
            .show(ctx, |ui| {
                crate::ui::style::zeta_controls(ui);
                crate::ui::style::zeta_glass(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if crate::ui::style::zeta_chip(ui, ph::LIST, crate::ui::style::ZETA_CONTROL_HEIGHT, menu_open)
                            .named_toggle("Open station inspector", menu_open)
                            .clicked()
                        {
                            self.toggle_station_inspector(ctx);
                        }
                        if crate::ui::style::zeta_chip(ui, ph::POWER, crate::ui::style::ZETA_CONTROL_HEIGHT, false)
                            .named("Return to live radar").clicked() {
                            action = Some(PaletteAction::GoLive);
                        }
                        egui::containers::menu::MenuButton::from_button(
                            egui::Button::new(egui::RichText::new(format!("{}  {}", if source_label == "Radar" { "Single site" } else { source_label }, ph::CARET_DOWN))
                                .size(13.0))
                                .min_size(egui::vec2(120.0, crate::ui::style::ZETA_CONTROL_HEIGHT)),
                        )
                        .config(
                            egui::containers::menu::MenuConfig::new()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                        )
                        .ui(ui, |ui| {
                            ui.weak("Choose one source; use Layer manager to combine.");
                            if ui.selectable_label(self.worldwide_view(), "Worldwide radar").clicked() { worldwide = true; ui.close(); }
                            ui.separator();
                            for mode in SourceMode::ALL {
                                ui.menu_button(mode.label(), |ui| {
                                    ui.set_min_width(290.0);
                                    ui.label(mode.description());
                                    ui.separator();
                                    let search_id =
                                        egui::Id::new(("zeta_source_search", mode.label()));
                                    let mut query = ctx.data_mut(|d| {
                                        d.get_temp::<String>(search_id).unwrap_or_default()
                                    });
                                    ui.add(
                                        egui::TextEdit::singleline(&mut query)
                                            .hint_text("Find a product")
                                            .desired_width(290.0),
                                    )
                                    .named("Find a source product");
                                    ctx.data_mut(|d| d.insert_temp(search_id, query.clone()));
                                    let total = source_product_rows(&entries, mode, "").len();
                                    let rows = source_product_rows(&entries, mode, &query);
                                    let ndfd_rows = if mode == SourceMode::Forecasts {
                                        [crate::tiles::BasemapStyle::NdfdRainChance,
                                         crate::tiles::BasemapStyle::NdfdMaxTemp,
                                         crate::tiles::BasemapStyle::NdfdMinTemp,
                                         crate::tiles::BasemapStyle::NdfdAlaskaRainChance,
                                         crate::tiles::BasemapStyle::NdfdAlaskaMaxTemp,
                                         crate::tiles::BasemapStyle::NdfdAlaskaMinTemp,
                                         crate::tiles::BasemapStyle::NdfdHawaiiRainChance,
                                         crate::tiles::BasemapStyle::NdfdHawaiiMaxTemp,
                                         crate::tiles::BasemapStyle::NdfdHawaiiMinTemp]
                                            .into_iter().filter(|style| style.label().to_lowercase().contains(&query.to_lowercase())).count()
                                    } else { 0 };
                                    ui.weak(format!("{} of {} products", rows.len() + ndfd_rows,
                                        total + usize::from(mode == SourceMode::Forecasts) * 9));
                                    if rows.is_empty() && ndfd_rows == 0 {
                                        ui.weak("No matching products.");
                                    }
                                    egui::ScrollArea::vertical()
                                        .id_salt(("zeta_source_products", mode.label(), &query))
                                        .scroll_bar_visibility(
                                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                                        )
                                        .max_height(
                                            (self.chrome_rect.height() - 180.0).clamp(120.0, 420.0),
                                        )
                                        .show(ui, |ui| {
                                            if mode == SourceMode::Forecasts {
                                                for style in [
                                                    crate::tiles::BasemapStyle::NdfdRainChance,
                                                    crate::tiles::BasemapStyle::NdfdMaxTemp,
                                                    crate::tiles::BasemapStyle::NdfdMinTemp,
                                         crate::tiles::BasemapStyle::NdfdAlaskaRainChance,
                                         crate::tiles::BasemapStyle::NdfdAlaskaMaxTemp,
                                         crate::tiles::BasemapStyle::NdfdAlaskaMinTemp,
                                         crate::tiles::BasemapStyle::NdfdHawaiiRainChance,
                                         crate::tiles::BasemapStyle::NdfdHawaiiMaxTemp,
                                         crate::tiles::BasemapStyle::NdfdHawaiiMinTemp,
                                                ] {
                                                    if !query.is_empty() && !style.label().to_lowercase().contains(&query.to_lowercase()) { continue; }
                                                    let selected = self.views[self.active].basemap == style;
                                                    if ui.selectable_label(selected, style.label())
                                                        .named_toggle(style.label(), selected).clicked() {
                                                        choose_ndfd_style = Some(style);
                                                        ui.close();
                                                    }
                                                }
                                            }
                                            for entry in rows {
                                                let selected = entry.on.unwrap_or(false)
                                                    && match entry.action {
                                                        PaletteAction::SetMoment(..) => {
                                                            self.views[self.active].show_radar
                                                                && self.views[self.active]
                                                                    .custom_product
                                                                    .is_none()
                                                        }
                                                        _ => true,
                                                    };
                                                if ui
                                                    .selectable_label(selected, &entry.label)
                                                    .named_toggle(&entry.label, selected)
                                                    .on_hover_text(entry.desc)
                                                    .clicked()
                                                {
                                                    choose_source = Some(entry.action);
                                                    ui.close();
                                                }
                                            }
                                        });
                                })
                                .response
                                .named(mode.label());
                            }
                            ui.separator();
                            if ui.button("Layer manager").named("Layer manager").clicked() {
                                action = Some(PaletteAction::OpenWindow(AppWindow::LayerManager));
                                ui.close();
                            }
                        })
                        .0
                        .named("Weather source mode");
                        open_search = crate::ui::style::zeta_chip(ui, ph::MAGNIFYING_GLASS, crate::ui::style::ZETA_CONTROL_HEIGHT, false)
                            .named("Search places and tools")
                            .clicked();
                    });
                });
            });
        if open_search {
            self.apply_action(BindableAction::CommandSearch, ctx);
        }
        self.mobile_occlusion.push(top.response.rect);
        self.tour_anchors.menu = Some(top.response.rect);
        crate::ui::drawer::avoid_toolbar(ctx, top.response.rect);

        // On narrow desktops the station card follows the source selector instead of colliding.
        let room_for_center = self.chrome_rect.width() >= 820.0;
        let station = self.views[self.active]
            .site
            .clone()
            .unwrap_or_else(|| "Select radar".into());
        let station_status = self.radar_site_status.as_ref().map_or(
            wxdata::radar_status::Availability::Unknown,
            |report| report.availability(&station, Utc::now()),
        );
        let station_status = match station_status {
            wxdata::radar_status::Availability::Recent => "NOAA Level II receipt: recent",
            wxdata::radar_status::Availability::Delayed => "NOAA Level II receipt: delayed",
            wxdata::radar_status::Availability::Stale => "NOAA Level II receipt: stale",
            wxdata::radar_status::Availability::NotOperating => "NOAA RDA: not operating",
            wxdata::radar_status::Availability::Unknown => "NOAA network status: unavailable",
        };
        let scan_status = self.views[self.active].presented_time().map_or_else(
            || "Displayed scan: not loaded".to_owned(),
            |time| format!("Displayed scan: {} min old", Utc::now().signed_duration_since(time).num_minutes().max(0)),
        );
        let station_details = format!("{station_status}\n{scan_status}\nPin color reflects NOAA network status.");
        let station_area = egui::Area::new("zeta_workspace_station".into())
            .order(egui::Order::Middle)
            .constrain_to(self.chrome_rect)
            .anchor(
                if room_for_center {
                    egui::Align2::CENTER_TOP
                } else {
                    egui::Align2::RIGHT_TOP
                },
                egui::vec2(if room_for_center { 0.0 } else { -12.0 }, 24.0),
            )
            .show(ctx, |ui| {
                crate::ui::style::zeta_controls(ui);
                crate::ui::style::zeta_glass(ui).show(ui, |ui| {
                    let view = &self.views[self.active];
                    let show_station_radar = view.show_radar;
                    if view.show_radar {
                        if let Some(volume) = view.volume.as_ref() {
                            let label = volume.vcp.split('(').next().unwrap_or(&volume.vcp).trim();
                            ui.label(
                                egui::RichText::new(if view.retained_station.is_some() {
                                    format!("Previous scan · {label}")
                                } else {
                                    label.to_owned()
                                })
                                .size(10.0)
                                .color(ui.visuals().weak_text_color()),
                            )
                            .on_hover_text(&volume.vcp);
                        }
                    }
                    ui.horizontal(|ui| {
                        if show_station_radar
                            && crate::ui::style::zeta_chip(ui, &format!("{station}  {}", ph::CARET_DOWN), 86.0, false)
                                .named("Select radar station")
                                .on_hover_text(&station_details)
                                .clicked()
                        {
                            action = Some(PaletteAction::OpenWindow(AppWindow::Site));
                        }
                        let mut globe = self.views[self.active].camera.globe;
                        let mut pitch = self.views[self.active].camera.pitch_deg;
                        let mut bearing = self.views[self.active].camera.bearing_deg;
                        egui::containers::menu::MenuButton::from_button(egui::Button::new(format!(
                            "{} {}",
                            if globe {
                                "Globe"
                            } else if pitch > 0.0 {
                                "3D"
                            } else {
                                "2D"
                            },
                            ph::CARET_DOWN
                        )).min_size(egui::vec2(66.0, crate::ui::style::ZETA_CONTROL_HEIGHT)))
                        .config(
                            egui::containers::menu::MenuConfig::new()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                        )
                        .ui(ui, |ui| {
                            if ui
                                .selectable_label(!globe && pitch == 0.0, "2D map · north up")
                                .named_toggle("2D map", !globe && pitch == 0.0)
                                .clicked()
                            {
                                globe = false;
                                pitch = 0.0;
                                bearing = 0.0;
                                ui.close();
                            }
                            if ui
                                .selectable_label(!globe && pitch > 0.0, "3D map")
                                .named_toggle("3D map", !globe && pitch > 0.0)
                                .clicked()
                            {
                                globe = false;
                                if pitch == 0.0 {
                                    pitch = 45.0;
                                }
                                ui.close();
                            }
                            if ui
                                .selectable_label(globe, "Globe")
                                .named_toggle("Globe projection", globe)
                                .clicked()
                            {
                                globe = true;
                                ui.close();
                            }
                            ui.separator();
                            ui.add_enabled_ui(!globe, |ui| {
                                ui.add(
                                    egui::Slider::new(&mut pitch, 0.0..=60.0)
                                        .text("Tilt")
                                        .suffix("°"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut bearing, 0.0..=360.0)
                                        .text("Bearing")
                                        .suffix("°"),
                                );
                                if ui.button("Reset north up").clicked() {
                                    pitch = 0.0;
                                    bearing = 0.0;
                                }
                            });
                            ui.weak("Reflectivity height shows value, not storm altitude. Other products stay flat.");
                        })
                        .0
                        .named("Map projection");
                        if globe != self.views[self.active].camera.globe {
                            self.views[self.active].camera.set_globe(globe);
                        }
                        self.views[self.active]
                            .camera
                            .set_orientation(pitch, bearing);
                    })
                });
            });
        self.mobile_occlusion.push(station_area.response.rect);

        if room_for_center {
            let warning_count = self.active_alert_features().iter()
                .filter(|feature| feature.kind == wxdata::overlay::FeatureKind::Warning)
                .count();
            let alerts = egui::Area::new("zeta_workspace_alerts".into())
                .order(egui::Order::Middle)
                .constrain_to(self.chrome_rect)
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 24.0))
                .show(ctx, |ui| {
                    crate::ui::style::zeta_controls(ui);
                    crate::ui::style::zeta_glass(ui).show(ui, |ui| {
                        let has_alerts = warning_count > 0;
                        let accent = if ui.visuals().dark_mode { ACCENT } else { egui::Color32::from_rgb(134, 79, 0) };
                        let foreground = if has_alerts { accent } else { ui.visuals().weak_text_color() };
                        let button = egui::Button::new(egui::RichText::new(format!("{}  {warning_count} alerts", ph::BELL))
                            .size(13.0).strong().color(foreground))
                            .min_size(egui::vec2(108.0, crate::ui::style::ZETA_CONTROL_HEIGHT))
                            .stroke(egui::Stroke::new(1.0, if has_alerts { accent.gamma_multiply(0.35) } else { ui.visuals().widgets.inactive.bg_stroke.color }));
                        if ui.add(button).named("Open alerts").clicked() {
                            self.open_station_alerts();
                        }
                    });
                });
            self.mobile_occlusion.push(alerts.response.rect);
        }

        if worldwide {
            self.open_worldwide_radar(ctx);
        }
        if let Some(source) = choose_source {
            let regional_camera = regional_mrms_camera(source);
            let speeds_before = self.settings.source_animation_speeds;
            if let Some(previous) = self.zeta_animation_family() {
                self.settings
                    .source_animation_speeds
                    .set(previous, self.views[self.active].timeline.speed);
            }
            if self.views[self.active].basemap.ndfd_layer().is_some() || self.worldwide_view() {
                self.set_basemap(crate::tiles::BasemapStyle::default());
            }
            let changes = source_field_changes(&self.views[self.active].fields_on, source);
            for field in changes {
                self.apply_palette(PaletteAction::ToggleField(field), ctx);
            }
            let radar = matches!(source, PaletteAction::SetMoment(..));
            if radar {
                if self.views[self.active].site.is_none() {
                    let camera = self.views[self.active].camera;
                    let (lon, lat) = crate::render::mercator::world_to_lonlat(camera.center.0, camera.center.1);
                    self.views[self.active].site = crate::geo::nearest_site_id(lon, lat);
                    self.views[self.active].camera_placed = true;
                }
                self.apply_palette(source, ctx);
            }
            self.views[self.active].show_radar = radar;
            if let Some(camera) = regional_camera {
                self.views[self.active].camera.center = camera.center;
                self.views[self.active].camera.zoom = camera.zoom;
            }
            self.sync_animation_speed(ctx);
            if speeds_before != self.settings.source_animation_speeds {
                self.request_settings_save();
            }
            self.panel_open = false;
            self.show_alert_panel = false;
            self.drawer.show_search();
        }
        if let Some(style) = choose_ndfd_style {
            for field in source_field_changes(&self.views[self.active].fields_on,
                PaletteAction::SetMoment(wxdata::level2::Moment::Reflectivity, false)) {
                self.apply_palette(PaletteAction::ToggleField(field), ctx);
            }
            self.views[self.active].show_radar = false;
            self.set_basemap(style);
            self.sync_animation_speed(ctx);
            self.panel_open = false;
            self.show_alert_panel = false;
            self.drawer.show_search();
        }
        if let Some(action) = action {
            self.apply_workspace_menu_action(action, ctx);
        }
        self.station_inspector(ctx);
    }

    pub(in crate::app) fn station_inspector_open(ctx: &egui::Context) -> bool {
        ctx.data(|d| d.get_temp::<Page>(egui::Id::new(MENU_ID)).is_some())
    }

    pub(in crate::app) fn open_station_inspector(&mut self, ctx: &egui::Context) {
        if super::compact(ctx) && self.map_margin_open() {
            self.close_map_margin();
        }
        if !Self::station_inspector_open(ctx) {
            let launcher = ctx.memory(|memory| memory.focused());
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("station_inspector_return"), (self.panel_open, launcher));
                d.insert_temp(egui::Id::new("zeta_display_open"), false);
            });
            self.panel_open = false;
            self.drawer.show_search();
        }
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new(MENU_ID), Page::Home);
            d.remove::<InspectorTrail>(egui::Id::new("station_inspector_trail"));
            d.insert_temp(egui::Id::new("station_inspector_focus"), true);
        });
        ctx.request_repaint();
    }

    pub(in crate::app) fn close_station_inspector(&mut self, ctx: &egui::Context, restore: bool) {
        let previous = ctx.data_mut(|d| {
            d.remove::<Page>(egui::Id::new(MENU_ID));
            d.remove::<InspectorTrail>(egui::Id::new("station_inspector_trail"));
            d.remove::<bool>(egui::Id::new("station_inspector_focus"));
            d.remove_temp::<(bool, Option<egui::Id>)>(egui::Id::new("station_inspector_return"))
        });
        if let Some((panel, launcher)) = previous.filter(|_| restore) {
            self.panel_open = panel;
            self.drawer.resume();
            if let Some(id) = launcher {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        ctx.request_repaint();
    }

    pub(in crate::app) fn toggle_station_inspector(&mut self, ctx: &egui::Context) {
        if super::compact(ctx) && self.map_margin_open() {
            self.close_map_margin();
            if Self::station_inspector_open(ctx) {
                ctx.request_repaint();
                return;
            }
        }
        if Self::station_inspector_open(ctx) {
            self.close_station_inspector(ctx, true);
        } else {
            self.open_station_inspector(ctx);
        }
    }

    pub(in crate::app) fn station_inspector_back(&mut self, ctx: &egui::Context) -> bool {
        if !Self::station_inspector_open(ctx) {
            return false;
        }
        let previous = ctx.data_mut(|d| {
            let trail = d.get_temp_mut_or_default::<InspectorTrail>(egui::Id::new("station_inspector_trail"));
            let parent = trail.pop()?;
            d.insert_temp(egui::Id::new(MENU_ID), parent.0);
            Some(parent)
        });
        if let Some((_, focus)) = previous {
            if let Some(id) = focus { ctx.memory_mut(|m| m.request_focus(id)); }
            ctx.request_repaint();
        } else {
            self.close_station_inspector(ctx, true);
        }
        true
    }

    pub(in crate::app) fn reserve_station_sheet(&self, root: &mut egui::Ui) -> bool {
        let ctx = root.ctx();
        let sheet = if self.map_margin_open() { "map_margin_sheet" }
            else if Self::station_inspector_open(ctx) { "station_inspector" }
            else { return false };
        let Some(rect) = ctx.memory(|m| m.area_rect(egui::Id::new(sheet))) else { return false };
        let height = (root.available_rect_before_wrap().bottom() - rect.top())
            .clamp(0.0, root.available_height());
        // Keep the selected station and playback in the visible map above the touch sheet.
        egui::Panel::bottom("station_sheet_space").exact_size(height).resizable(false)
            .frame(egui::Frame::NONE).show(root, |_| {});
        true
    }

    pub(in crate::app) fn station_inspector(&mut self, ctx: &egui::Context) {
        use egui_phosphor::regular as ph;
        let Some(page) = ctx.data(|d| d.get_temp::<Page>(egui::Id::new(MENU_ID))) else { return };
        let compact = super::compact(ctx);
        let bounds = self.chrome_rect.intersect(ctx.content_rect());
        if !egui::Popup::is_any_open(ctx) && super::open_history_menu(ctx).is_none()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if self.map_margin_open() && (compact || ctx.pointer_hover_pos().is_some_and(|p| p.x > bounds.right())) {
                self.close_map_margin();
            } else {
                self.station_inspector_back(ctx);
            }
            return;
        }
        if compact && self.map_margin_open() { return; }

        let panel = inspector_bounds(bounds, compact, page == Page::Home, page == Page::Compare);
        let mut nav = None;
        let mut back = false;
        let mut close = false;
        let entering = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("station_inspector_focus")).unwrap_or(false));
        let area = egui::Area::new("station_inspector".into())
            .order(egui::Order::Foreground)
            .fixed_pos(panel.min)
            .constrain_to(bounds)
            .movable(false)
            .show(ctx, |ui| {
                inspector_style(ui, compact);
                let inset: i8 = if compact { 14 } else { 12 };
                let body = panel.size() - egui::vec2(2.0, 2.0) * (f32::from(inset) + 1.0);
                let frame = egui::Frame::new()
                    .fill(egui::Color32::from_rgb(20, 36, 49))
                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(65, 84, 98)))
                    .corner_radius(if compact { 3 } else { 10 })
                    .shadow(egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: egui::Color32::from_black_alpha(92) })
                    .inner_margin(egui::Margin::same(inset))
                    .show(ui, |ui| {
                        ui.set_width(body.x.max(1.0));
                        // An Area reuses its last measured height. Let a deeper menu grow beyond the root card.
                        ui.set_max_height(body.y.max(1.0));
                        let body_top = ui.cursor().top();
                        if compact { ui.set_min_height(body.y.max(1.0)); }
                        ui.horizontal(|ui| {
                            let station = self.views[self.active].site.as_deref();
                            if page != Page::Home {
                                let button = ui.button(format!("{} Back", ph::CARET_LEFT)).named("Back in station inspector");
                                if entering { button.request_focus(); }
                                back = button.clicked();
                            }
                            ui.label(egui::RichText::new(if page == Page::Home { "Station inspector" } else { station.unwrap_or("Station inspector") })
                                .size(12.0).strong().color(MUTED));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let size = ui.spacing().interact_size.y;
                                let button = ui.add_sized([size, size], egui::Button::new(ph::X)).named("Close station inspector");
                                if entering && page == Page::Home { button.request_focus(); }
                                close = button.clicked();
                            });
                        });
                        ui.separator();
                        let header = ui.cursor().top() - body_top;
                        egui::ScrollArea::vertical().id_salt(("station_inspector_page", page))
                            .auto_shrink([false, true]).max_height((body.y - header - 4.0).max(25.0))
                            .show(ui, |ui| {
                                if page == Page::Home {
                                    let station = self.views[self.active].site.as_deref();
                                    let location = station.and_then(wxdata::sites::site_by_id).map(|s| s.city);
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(egui::vec2(36.0, 40.0), egui::Sense::hover());
                                        for radius in [15.0, 7.0] {
                                            ui.painter().circle_stroke(r.center(), radius, egui::Stroke::new(1.0, MINT.gamma_multiply(0.65)));
                                        }
                                        ui.painter().circle_filled(r.center(), 2.2, MINT);
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new("SELECTED STATION").size(10.0).strong().color(MUTED));
                                            ui.label(egui::RichText::new(station.unwrap_or("Choose a station")).size(if station.is_some() { 27.0 } else { 19.0 }).strong());
                                            if let Some(city) = location { ui.label(egui::RichText::new(city).size(13.0).color(MUTED)); }
                                        });
                                    });
                                    ui.add_space(4.0);
                                } else {
                                    ui.label(egui::RichText::new(page.title()).size(21.0).strong());
                                    ui.add_space(4.0);
                                }
                                nav = page.show(self, ui);
                            });
                    }).response.rect;
                if compact {
                    ui.painter().hline(frame.x_range().shrink(4.0), frame.top()+1.0, egui::Stroke::new(2.0, MINT));
                } else {
                    ui.painter().vline(frame.left()+1.5, frame.y_range().shrink(7.0), egui::Stroke::new(2.5, MINT));
                }
            });
        self.mobile_occlusion.push(area.response.rect);
        if close {
            self.close_station_inspector(ctx, true);
        } else if back {
            self.station_inspector_back(ctx);
        } else if let Some(nav) = nav {
            match nav {
                Nav::Page(next) if next != page => {
                    let focus = ctx.memory(|m| m.focused());
                    ctx.data_mut(|d| {
                        let trail = d.get_temp_mut_or_default::<InspectorTrail>(egui::Id::new("station_inspector_trail"));
                        if let Some(index) = trail.iter().position(|(p, _)| *p == next) {
                            trail.truncate(index);
                        } else {
                            trail.push((page, focus));
                        }
                        d.insert_temp(egui::Id::new(MENU_ID), next);
                        d.insert_temp(egui::Id::new("station_inspector_focus"), true);
                    });
                }
                Nav::Page(_) => {}
                Nav::Close => self.close_station_inspector(ctx, false),
                Nav::Alerts => self.open_station_alerts(),
            }
            ctx.request_repaint();
        }
    }

    fn apply_workspace_menu_action(&mut self, action: PaletteAction, ctx: &egui::Context) {
        if matches!(action, PaletteAction::OpenWindow(_)) {
            self.panel_open = false;
            self.show_alert_panel = false;
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("quick_launch_home"), false);
                d.remove::<Option<&'static str>>(egui::Id::new("panel_settings_page"));
            });
        }
        self.apply_palette(action, ctx);
        if action == PaletteAction::ToggleOverlay(OverlayToggle::AlertPanel) {
            self.panel_open = self.show_alert_panel;
            self.panel_section = PanelSection::Alerts;
            self.drawer.show_search();
            self.sidebar_focus_search = false;
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("quick_launch_home"), false);
                d.remove::<Option<&'static str>>(egui::Id::new("panel_settings_page"));
            });
        }
    }

}

#[cfg(test)]
mod source_tests {
    use super::*;
    use crate::render::FieldLayer as F;

    #[test]
    fn station_inspector_leaves_space_for_map_margin_and_phone_controls() {
        let map = egui::Rect::from_min_size(egui::pos2(20.0, 10.0), egui::vec2(670.0, 805.0));
        for (home, compare) in [(true, false), (false, false), (false, true)] {
            let inspector = inspector_bounds(map, false, home, compare);
            assert!(map.contains_rect(inspector));
            assert_eq!(inspector.right(), map.right() - 12.0);
            assert!(inspector.top() >= map.top() + 90.0);
        }
        let phone = egui::Rect::from_min_size(egui::pos2(0.0, 34.0), egui::vec2(390.0, 810.0));
        let sheet = inspector_bounds(phone, true, true, false);
        assert_eq!(sheet.x_range(), phone.x_range());
        assert_eq!(sheet.bottom(), phone.bottom());
        assert!(sheet.top() > phone.top() + 300.0);
        let small = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 540.0));
        assert!(inspector_bounds(small, true, true, false).height() >= 355.0);
    }

    fn field_entry(field: F) -> PaletteEntry {
        PaletteEntry {
            label: field.descriptor().unwrap().display_name.into(),
            category: "test",
            action: PaletteAction::ToggleField(field),
            on: Some(false),
            desc: "",
            common: false,
            key: None,
            health: None,
            favorite: false,
            recent: None,
        }
    }

    #[test]
    fn mrms_menu_keeps_core_products_before_every_extended_catalog_product() {
        // The registry emits its entire 63-product catalog before the primary fields.
        let mut entries: Vec<_> = (0..wxdata::mrms::CATALOG.len())
            .map(|index| field_entry(F::MrmsCatalog(index as u8)))
            .collect();
        let core = [
            F::Mrms,
            F::MrmsLowLevel,
            F::Rotation,
            F::Mesh,
            F::Lightning,
            F::AzShear,
            F::AzShearMid,
            F::Posh,
            F::MrmsEchoTop18,
            F::MrmsVil,
            F::PrecipRate,
            F::Qpe1h,
            F::Qpe3h,
            F::Qpe6h,
            F::Qpe12h,
            F::Qpe24h,
            F::PrecipType,
            F::FlashFlood,
            F::HailSwath,
            F::MrmsReflectivityTrail,
            F::SnowBands,
        ];
        entries.extend(core.into_iter().map(field_entry));
        entries.push(field_entry(F::GoesC13));
        let rows = source_product_rows(&entries, SourceMode::Mrms, "");
        assert_eq!(rows.len(), core.len() + wxdata::mrms::CATALOG.len());
        for (row, field) in rows.iter().zip(core) {
            assert_eq!(row.action, PaletteAction::ToggleField(field));
        }
        for (row, index) in rows[core.len()..].iter().zip(0..) {
            assert_eq!(
                row.action,
                PaletteAction::ToggleField(F::MrmsCatalog(index))
            );
        }
    }

    #[test]
    fn product_search_finds_metadata_and_keeps_extended_products_reachable() {
        let mut mosaic = field_entry(F::Mrms);
        mosaic.label = "National mosaic (MRMS)".into();
        let entries = vec![
            field_entry(F::MrmsCatalog(0)),
            mosaic,
            field_entry(F::GoesC13),
            field_entry(F::Qpe1h),
        ];
        let rows = source_product_rows(&entries, SourceMode::Mrms, " REFLECTIVITY ");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, PaletteAction::ToggleField(F::Mrms));
        let rows = source_product_rows(&entries, SourceMode::Mrms, "30 dbz");
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].action,
            PaletteAction::ToggleField(F::MrmsCatalog(0))
        );
        assert!(source_product_rows(&entries, SourceMode::Mrms, "unavailable product").is_empty());
        assert_eq!(source_product_rows(&entries, SourceMode::Mrms, "").len(), 3);
    }

    #[test]
    fn choosing_regional_mrms_frames_its_coverage() {
        for (region, expected_lon) in [
            ("ALASKA", -151.0),
            ("HAWAII", -157.5),
            ("GUAM", 145.0),
            ("CARIB", -75.0),
        ] {
            for (index, _) in wxdata::mrms::CATALOG.iter().enumerate().filter(|(_, entry)|
                entry.product.starts_with(region)) {
                let camera = regional_mrms_camera(PaletteAction::ToggleField(F::MrmsCatalog(index as u8))).unwrap();
                let (lon, _) = crate::render::mercator::world_to_lonlat(camera.center.0, camera.center.1);
                assert!((lon - expected_lon).abs() < 0.01);
                assert!(camera.zoom > 4.0);
            }
        }
        assert!(regional_mrms_camera(PaletteAction::ToggleField(F::Mrms)).is_none());
    }

    #[test]
    fn catalog_selection_replaces_other_sources_and_keeps_family_for_speed() {
        let enabled = std::collections::HashSet::from([F::Mrms, F::GoesC13, F::RtmaTemp2m]);
        let choice = PaletteAction::ToggleField(F::MrmsCatalog(0));
        assert_eq!(
            SourceMode::for_action(choice).unwrap().animation_source(),
            crate::settings::AnimationSource::Mrms
        );
        let mut next = enabled.clone();
        for field in source_field_changes(&enabled, choice) {
            if !next.remove(&field) {
                next.insert(field);
            }
        }
        assert_eq!(
            next,
            std::collections::HashSet::from([F::MrmsCatalog(0), F::RtmaTemp2m])
        );
        assert!(source_field_changes(&next, choice).is_empty());
        // Point lightning is an auxiliary overlay, not a raster replacement.
        assert_eq!(
            SourceMode::for_action(PaletteAction::ToggleOverlay(OverlayToggle::GlmLightning)),
            None
        );
    }

    #[test]
    fn source_product_selection_replaces_weather_and_preserves_analysis() {
        let mut enabled = std::collections::HashSet::from([F::Mrms, F::GoesC13, F::RtmaTemp2m]);
        let choice = PaletteAction::ToggleField(F::Hrrr);
        for field in source_field_changes(&enabled, choice) {
            if !enabled.remove(&field) {
                enabled.insert(field);
            }
        }
        assert_eq!(
            enabled,
            std::collections::HashSet::from([F::Hrrr, F::RtmaTemp2m])
        );
        assert!(source_field_changes(&enabled, choice).is_empty());
        let radar = PaletteAction::SetMoment(Moment::Velocity, true);
        assert_eq!(source_field_changes(&enabled, radar), vec![F::Hrrr]);
    }

    #[test]
    fn source_groups_use_field_metadata_and_do_not_classify_tools() {
        assert_eq!(
            SourceMode::for_action(PaletteAction::ToggleField(F::GoesC13)),
            Some(SourceMode::Satellite)
        );
        assert_eq!(
            SourceMode::for_action(PaletteAction::ToggleField(F::Qpe1h)),
            Some(SourceMode::Mrms)
        );
        assert_eq!(
            SourceMode::for_action(PaletteAction::ToggleField(F::GlobalWind10m)),
            Some(SourceMode::Forecasts)
        );
        assert_eq!(
            SourceMode::for_action(PaletteAction::ToggleField(F::Vil)),
            Some(SourceMode::Radar)
        );
        assert_eq!(
            SourceMode::for_action(PaletteAction::ToggleField(F::RtmaTemp2m)),
            None
        );
        assert_eq!(
            SourceMode::for_action(PaletteAction::OpenWindow(AppWindow::Help)),
            None
        );
    }
}
