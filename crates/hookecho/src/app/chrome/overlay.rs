//! The floating map-first chrome: search pill and the panels that
//! slide over the map (layers/alerts, basemap).
//!
//! The map runs edge to edge underneath all of it. Nothing here is docked, so a closed panel
//! costs the map nothing.

use super::*;
use crate::ui::a11y::Named as _;

fn matching_sites(query: &str, limit: usize) -> Vec<&'static wxdata::sites::SiteEntry> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() { return Vec::new(); }
    let mut sites: Vec<_> = wxdata::sites::all().filter_map(|site| {
        let id = site.id.to_ascii_lowercase();
        let city = site.city.to_ascii_lowercase();
        let state = site.state.to_ascii_lowercase();
        let rank = if id == needle { 0 }
            else if id.starts_with(&needle) { 1 }
            else if city.starts_with(&needle) { 2 }
            else if id.contains(&needle) { 3 }
            else if city.contains(&needle) { 4 }
            else if state == needle { 5 }
            else { return None; };
        Some((rank, site))
    }).collect();
    sites.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(b.1.id)));
    sites.into_iter().take(limit).map(|(_, site)| site).collect()
}

#[cfg(test)]
mod site_search_tests {
    use super::matching_sites;

    #[test]
    fn exact_site_id_leads_mixed_network_search() {
        assert_eq!(matching_sites("tdfw", 3)[0].id, "TDFW");
        assert_eq!(matching_sites("KEAX", 3)[0].id, "KEAX");
        assert!(matching_sites("Kansas City", 6).iter().any(|site| site.id == "KEAX"));
    }
}

/// The floating panel's geometry: left margin, top offset, width.
const PANEL_X: f32 = 10.0;
// Keep the menu/search pill visible above the panel so there is always a way back.
const PANEL_TOP: f32 = 104.0;
const PANEL_W: f32 = 372.0;
const RIGHT_PANEL: egui::Vec2 = egui::vec2(-70.0, 44.0);
/// What the scrubber pill needs along the bottom edge, plus a margin.
const SCRUBBER_CLEARANCE: f32 = 144.0;

/// Is this the phone layout? Same surfaces, same registry, same state — a thumb-sized pill across
/// the top, and panels that come up from the bottom edge as
/// modal sheets instead of floating beside the map.
fn phone(ctx: &egui::Context) -> bool {
    cfg!(target_os = "android") || compact(ctx)
}

/// Is this a compact-width screen?
///
/// The touch layout and the sheet layout are two different questions, and a tablet answers them
/// differently: it wants the big targets and the top pill, and it has room to put the panel beside
/// the map like a desktop does rather than over it. M3 calls the line 600 dp; the same line moves
/// a phone in landscape onto the tablet layout, which is the right answer there too.
/// Height must not select phone controls: desktop embeds can be wide but short.
pub(crate) fn compact(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < 600.0
}

/// Does this screen get bottom sheets instead of a docked panel?
fn sheets(ctx: &egui::Context) -> bool {
    phone(ctx) && compact(ctx)
}

/// Where the phone's chrome starts: under the status bar and the color-scale strips.
fn phone_top(ctx: &egui::Context) -> f32 {
    let content = ctx.content_rect();
    (content.top() - ctx.viewport_rect().top()).max(0.0) + 26.0
}

impl HookEchoApp {
    /// The main panel: everything that isn't the map, floating over the map's left edge.
    ///
    /// Holds the whole action registry (products, layers, tools, windows — searchable) with the
    /// app's own commands below it, plus the alerts tab. Closed by default; the search pill and
    /// keyboard shortcuts are the ways in.
    pub(crate) fn panel(&mut self, ctx: &egui::Context, root: &mut egui::Ui) {
        // The tour's product stop spotlights the site and tilt rows, which are in here.
        if self.tour.wants_panel() {
            self.panel_open = true;
            self.show_alert_panel = false;
        }
        if self.primary_surface() != PrimarySurface::Panel {
            return;
        }
        crate::prof_scope!("panel");
        self.hint(
            "info_links",
            "Open Details beside a row to learn what it does \u{2014} including what the \
             abbreviation means",
        );
        let spotter_options_was = (self.settings.spotter_range_km, self.settings.spotter_max_age_minutes);
        let accent = crate::theme::accent(self.settings.theme);
        let entries = self.palette_entries();
        let mut query = std::mem::take(&mut self.layers_query);
        let (mut chosen, mut fly_to, mut picked_site) = (None, None, None);
        let mut opts = ui::layer_options::UiActions::default();
        let mut focus_search = std::mem::take(&mut self.sidebar_focus_search);
        let section = if self.show_alert_panel { PanelSection::Alerts } else { self.panel_section };
        let alerts_tab = section == PanelSection::Alerts;
        let settings_id = egui::Id::new("panel_settings_page");
        let mut settings_page =
            ctx.data_mut(|d| d.get_temp::<Option<&'static str>>(settings_id).flatten());
        if self.tour.wants_panel() {
            settings_page = None;
        }
        let settings_page_was = settings_page;
        let (alert_count, _) = self.alert_badge();
        let bounds = self.view_bounds();
        let feats = if alerts_tab {
            self.active_alert_features().to_vec()
        } else {
            Vec::new()
        };
        let alert_feed = alerts_tab.then(|| {
            let health = self.request_health(RequestLane::Feed("Weather alerts"));
            let frame = self.archive_warning_frame();
            let saved_places_covered = self.settings.markers.iter().all(|marker| {
                self.alert_coverage.covers_watch(crate::app::warning_tones::watch_bounds(marker.lon, marker.lat, marker.alert_radius_mi))
            });
            ui::alert_panel::FeedStatus {
                archived: frame != DisplayedOverlayFrame::Live,
                archive_notice: self.archive_warning_notice(frame),
                view_covered: self.alert_coverage.covers(bounds),
                saved_places_covered,
                last_success: health.last_success,
                freshness_window: health.freshness_window,
                failed: health.error.is_some(),
            }
        });
        let mut muted = self.settings.mute_alerts;
        let mut alert_hit = None;
        let mut export_alerts = false;
        // Read before the panel closure: the Layer options callback runs inside a `&mut self`
        // borrow and can only touch plain fields, not `&self` methods.
        let l3_site = self.views[self.active].site.clone();
        let tz = self.active_tz();
        let mosaic = self.mosaic_status();
        let cpc_health = self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .health(&RequestLane::Feed("CPC outlook"));
        let cpc_feature_count = self.cpc_features.len();
        let fire_weather_health = self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .health(&RequestLane::Feed("SPC fire weather"));
        let fire_weather_feature_count = self.fire_weather_features.len();
        let winter_snow_health = self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .health(&RequestLane::Feed("Winter snow probability"));
        let winter_ice_health = self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .health(&RequestLane::Feed("Winter ice probability"));
        let winter_snow_feature_count = self.winter_snow_features.len();
        let winter_ice_feature_count = self.winter_ice_features.len();
        let analysis_point = crate::render::mercator::world_to_lonlat(
            self.views[self.active].camera.center.0,
            self.views[self.active].camera.center.1,
        );
        let mut etop_dbz = self.settings.etop_dbz;
        let mut hide = false;
        // Height budget: the search pill above, the scrubber pill below (which is centred and
        // grows with the window, so on a narrow one it would otherwise run under this panel).
        let context_bar = !phone(ctx);
        let all_id = egui::Id::new("context_all_controls");
        let mut all_controls = ctx.data_mut(|d| d.get_temp::<bool>(all_id).unwrap_or(false));
        // Global search always uses the complete registry, even after a focused menu or settings page.
        if context_bar && focus_search { all_controls = true; settings_page = None; }
        let wide_library = context_bar && all_controls && settings_page.is_none() && !alerts_tab && self.chrome_rect.width() >= 650.0;
        let panel_top = if context_bar { 120.0 } else { PANEL_TOP + if self.analyst_open { 54.0 } else { 0.0 } };
        let max_h = (self.chrome_rect.height() - panel_top - if context_bar { 30.0 } else { SCRUBBER_CLEARANCE }).max(160.0);
        // Read before the body closure takes `&mut self`.
        let chrome = self.chrome_rect;
        // One body, two presentations: a floating card beside the map on a desktop, a modal
        // bottom sheet on a phone. The content is identical — that is the point of the wave, and
        // why the phone's own menu sheet could be deleted rather than kept in sync.
        let sheets_layout = sheets(ctx);
        let analyst_dock = self.analyst_open && !context_bar;
        let mut sheet_close = false;
        let search_page = focus_search;
        let home_id = egui::Id::new(super::clearview::HOME_KEY);
        let mut home = context_bar && ctx.data_mut(|d| d.get_temp::<bool>(home_id).unwrap_or(false));
        if focus_search || self.tour.wants_panel() || settings_page.is_some() || alerts_tab { home = false; }
        let mut selected_card = None;
        let mut compare_four = false;
        let mut body = |ui: &mut egui::Ui| {
            if home {
                crate::ui::style::glass(ui, 252).inner_margin(18).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Explore your radar");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("×").named("Close menu").clicked() { hide = true; }
                        });
                    });
                    ui.weak("What would you like to explore?");
                    ui.add_space(16.0);
                    selected_card = super::clearview::launch_cards(ui);
                    ui.add_space(3.0);
                    compare_four = ui.add_sized([ui.available_width(), 42.0], egui::Button::new("Compare radar products  →"))
                        .on_hover_text("Open four panels; Back to radar returns to one map").clicked();
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("All controls").clicked() {
                            home = false;
                            selected_card = Some(PanelSection::Tools);
                            all_controls = true;
                        }
                        ui.menu_button("Workspaces", |ui| {
                            if let Some(action) = ui::layers_panel::workspace_shortcuts(ui, &entries) { chosen = Some(action); ui.close(); }
                        });
                    });
                });
                return;
            }
            if context_bar && ui.button("‹ Menu").named("Back to Quick Launch").clicked() {
                home = true;
                settings_page = None;
                all_controls = false;
                query.clear();
            }
            if section == PanelSection::Radar && settings_page.is_none() {
                self.product_section(ui, &mut opts);
                return;
            }
            if sheets_layout && section == PanelSection::Tools && settings_page.is_none() {
                if focus_search {
                    let response = ui.add_sized([ui.available_width(), 48.0], egui::TextEdit::singleline(&mut query).hint_text("Search places, sites, products, tools"));
                    if !response.has_focus() { response.request_focus(); }
                    if query.trim().is_empty() {
                        ui.weak("Type a place, radar site, product, or tool");
                    } else {
                        let sites = matching_sites(&query, 6);
                        if !sites.is_empty() { ui.label("Radar sites"); }
                        for site in sites {
                            if ui.add_sized([ui.available_width(), 48.0], egui::Button::new(format!("{} · {}, {}", site.id, site.city, site.state))).clicked() {
                                picked_site = Some(site.id.to_string());
                                focus_search = false;
                                hide = true;
                            }
                        }
                        ui.label("Places");
                        if ui.add_sized([ui.available_width(), 48.0], egui::Button::new(format!("Find place: {}", query.trim()))).clicked() {
                            fly_to = Some(query.trim().to_string());
                            focus_search = false;
                            hide = true;
                        }
                        let hits = crate::ui::layers_panel::matches(&entries, &query);
                        for (group, category) in [("Radar sites and products", "Radar"), ("Site radar products", "Radar site"), ("Layers", "National"), ("Severe weather", "Severe"), ("Tools", "Tools")] {
                            let group_hits: Vec<_> = hits.iter().copied().filter(|&i| entries[i].category == category).take(8).collect();
                            if !group_hits.is_empty() { ui.label(group); }
                            for i in group_hits {
                                if ui.add_sized([ui.available_width(), 48.0], egui::Button::new(&entries[i].label)).clicked() {
                                    chosen = Some(entries[i].action);
                                    focus_search = false;
                                    hide = true;
                                }
                            }
                        }
                        // Remaining catalog families stay reachable without adding another menu.
                        for i in hits.into_iter().filter(|&i| !["Radar", "Radar site", "National", "Severe", "Tools"].contains(&entries[i].category)).take(8) {
                            if ui.add_sized([ui.available_width(), 48.0], egui::Button::new(format!("{} · {}", entries[i].category, entries[i].label))).clicked() {
                                chosen = Some(entries[i].action);
                                focus_search = false;
                                hide = true;
                            }
                        }
                    }
                } else {
                    hide |= self.velocity_pin_menu(ui);
                    hide |= self.storm_slots_menu(ui);
                    chosen = self.mobile_more(ui, &entries);
                }
                return;
            }
            let split_library = context_bar && all_controls && settings_page.is_none() && !alerts_tab && chrome.width() >= 650.0;
            (if sheets_layout {
                egui::Frame::NONE
            } else if split_library || settings_page == Some("Outlooks") {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(23, 38, 56, 246))
                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(89, 123, 152)))
                    .corner_radius(16)
                    .inner_margin(18)
            } else {
                crate::ui::style::glass(ui, 250)
            }).show(ui, |ui| {
                if sheets_layout { ui.spacing_mut().interact_size.y = 48.0; }
                if split_library {
                    ui.visuals_mut().faint_bg_color = egui::Color32::from_rgb(32, 51, 67);
                    ui.visuals_mut().weak_text_color = Some(egui::Color32::from_rgb(160, 185, 204));
                    ui.visuals_mut().widgets.noninteractive.bg_stroke.color = egui::Color32::from_rgb(61, 91, 113);
                }
                if !context_bar && section == PanelSection::Tools && settings_page.is_none() {
                    hide |= self.velocity_pin_menu(ui);
                    hide |= self.storm_slots_menu(ui);
                }
                if context_bar && settings_page.is_none() {
                    if split_library {
                        ui.label(egui::RichText::new("CATEGORIES AND TOOLS SIDE BY SIDE").size(10.0).color(egui::Color32::from_rgb(140, 172, 204)));
                    }
                    ui.horizontal(|ui| {
                        ui.heading(if split_library { "Your map, organized." } else if all_controls { if query.is_empty() { "All controls" } else { "Search" } } else { match section { PanelSection::Overlays => "Weather layers", PanelSection::Alerts => "Alerts", PanelSection::Tools => "Analysis tools", PanelSection::Radar => "Radar" } });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("×").named("Close menu").clicked() { hide = true; }
                        });
                    });
                    if split_library {
                        ui.weak("Search and switch without losing your place.");
                    }
                    ui.add_space(10.0);
                    if all_controls && !split_library && ui.button("‹ Back to focused menu").clicked() { all_controls = false; }
                    if !all_controls && matches!(section, PanelSection::Overlays | PanelSection::Tools) {
                        if section == PanelSection::Tools && !self.settings.radar_workspace {
                            hide |= self.velocity_pin_menu(ui);
                            hide |= self.storm_slots_menu(ui);
                        }
                        chosen = ui::layers_panel::context_catalog(ui, &entries, section == PanelSection::Tools, accent);
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.menu_button("Workspaces", |ui| {
                                if let Some(action) = ui::layers_panel::workspace_shortcuts(ui, &entries) { chosen = Some(action); ui.close(); }
                            });
                            if ui.button("Map settings").clicked() { settings_page = Some("Map settings"); }
                            if ui.button("Share").named("Share this view").clicked() {
                                settings_page = Some("Preferences");
                                ctx.data_mut(|d| d.insert_temp(egui::Id::new("preferences_section"), "Share"));
                            }
                            if ui.button("All controls").clicked() { all_controls = true; }
                        });
                        return;
                    }
                }
                if let Some(page) = settings_page.filter(|_| !alerts_tab) {
                    let section_id = egui::Id::new("preferences_section");
                    let section = if page == "Preferences" {
                        ui.ctx()
                            .data_mut(|d| d.get_temp::<&'static str>(section_id))
                    } else {
                        None
                    };
                    ui.horizontal(|ui| {
                        if ui
                            .button(if section.is_some() {
                                "‹ Back"
                            } else {
                                "‹ All controls"
                            })
                            .named(if section.is_some() { "Back to preferences" } else { "Back to all controls" })
                            .clicked()
                        {
                            if section.is_some() {
                                ui.ctx().data_mut(|d| d.remove::<&'static str>(section_id));
                            } else {
                                settings_page = None;
                                all_controls = true;
                                selected_card = Some(PanelSection::Tools);
                            }
                        }
                        ui.label(
                            egui::RichText::new(if page == "Outlooks" { "Outlook library" } else { section.unwrap_or(page) })
                                .size(20.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(egui_phosphor::regular::X)
                                .named("Close settings panel")
                                .clicked()
                            {
                                hide = true;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    if page == "Map settings" {
                        self.map_rows(ui, &mut opts);
                    } else if page == "Outlooks" || page == "Spotters" {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(ui.id().with("layer_settings_section"), page)
                        });
                        let glm_options = self.show_glm
                            || self.views[self.active]
                                .fields_on
                                .contains(&crate::render::FieldLayer::GlmFed);
                        let ero_archive_empty = self.filters.ero_archive.is_some()
                            && self.ero_loaded.as_ref()
                                == Some(&(self.filters.ero_day, self.filters.ero_archive.clone()))
                            && self.ero_features.is_empty();
                        crate::ui::layer_options::show(
                            ui,
                            &mut self.filters,
                            &self.ero_issues,
                            ero_archive_empty,
                            &mut self.settings.priority_rules,
                            &mut self.fields,
                            &self.views[self.active].fields_on.clone(),
                            &mut self.rotation_minutes,
                            &mut self.reflectivity_trail_minutes,
                            &mut self.reflectivity_trail_threshold,
                            &mut self.hail_minutes,
                            &mut self.hail_threshold_inches,
                            &mut self.hrrr_fcst_hour,
                            &mut self.refs_fcst_hour,
                            &mut self.refs_dbz_threshold,
                            self.hrrr_valid,
                            tz,
                            &mut self.env_cape_ml,
                            &mut self.env_srh_km,
                            &mut self.env_model,
                            &mut self.contour_kind,
                            &mut etop_dbz,
                            &mut self.snow_hours,
                            &self.show_tropical,
                            &mut self.tropical_wind_kt,
                            &mut self.tropical_surge,
                            l3_site.as_deref(),
                            &mut self.global_model,
                            &mut self.global_fcst_hour,
                            &mut self.analysis_source,
                            analysis_point,
                            &self.metars,
                            &self.stations.obs,
                            &mut self.diff_field,
                            self.diff_valid.as_ref(),
                            &mut self.settings.lightning_minutes,
                            glm_options,
                            &mut self.settings.glm_goes_west,
                            self.settings.temp_unit,
                            self.views[self.active].abi_scene.get_or_insert(self.settings.abi_scene),
                            self.show_spotters,
                            self.show_local_tracks,
                            &mut self.settings.spotter_range_km,
                            &mut self.settings.spotter_max_age_minutes,
                            &mut self.settings.detectors,
                            Some(mosaic.as_str()),
                            self.gefs_distribution.as_ref(),
                            self.gefs_postage.as_ref(),
                            &cpc_health,
                            cpc_feature_count,
                            &fire_weather_health,
                            fire_weather_feature_count,
                            &winter_snow_health,
                            &winter_ice_health,
                            winter_snow_feature_count,
                            winter_ice_feature_count,
                            &mut opts,
                        );
                    } else {
                        self.app_rows(ui);
                    }
                    return;
                }
                if section == PanelSection::Overlays && !context_bar {
                    if let Some(action) = ui::layers_panel::primary_controls(
                        ui, &entries, self.filters.outlook_day, self.filters.outlook_kind, self.analyst_open,
                    ) { chosen = Some(action); }
                    return;
                }
                if section == PanelSection::Alerts {
                    if !sheets_layout { ui.heading("Severe weather alerts"); }
                    let mut show_alerts = self.filters.show_alerts;
                    if ui.checkbox(&mut show_alerts, "Show warnings on map").changed() {
                        chosen = Some(PaletteAction::ToggleOverlay(OverlayToggle::Alerts));
                    }
                    ui.separator();
                    alert_hit = ui::alert_panel::body(
                        ui,
                        &feats,
                        bounds,
                        &self.settings.markers,
                        alert_feed.as_ref().expect("alerts tab has feed status"),
                        &mut muted,
                        &mut export_alerts,
                    );
                    return;
                }
                if !split_library {
                    ui.menu_button("Workspaces ▾", |ui| {
                        if let Some(action) = ui::layers_panel::workspace_shortcuts(ui, &entries) {
                            chosen = Some(action);
                            ui.close();
                        }
                    });
                    ui.separator();
                }
                // A drag rewrites the order in place, so persist it when it moves.
                let order_was = self.settings.layer_order.clone();
                let site_query_before = query.clone();
                let site_hits = if split_library { matching_sites(&query, 3) } else { Vec::new() };
                let site_hits_present = !site_hits.is_empty();
                let optional_action = ui::layers_panel::body(
                    ui,
                    &entries,
                    &mut query,
                    accent,
                    // Leave room for the disclosures under the tree, whatever the window
                    // height. In the sheet there is no height to read yet — it scrolls — so
                    // the tree takes half the screen and the rest scrolls past it.
                    if split_library {
                        let available = ctx.content_rect().height() - 330.0;
                        if !site_hits_present {
                            available.clamp(280.0, 600.0)
                        } else {
                            (available - 100.0).clamp(180.0, 500.0)
                        }
                    } else if sheets_layout {
                        chrome.height() * 0.5
                    } else {
                        420.0
                    },
                    std::mem::take(&mut focus_search),
                    &mut self.settings.layer_order,
                    self.filters.outlook_day,
                    self.filters.outlook_kind,
                    |ui| {
                        // Knobs for the layers that are already on, drawn between the Radar group
                        // and the rest. Collapsed by default: the list is still the panel's job.
                        egui::CollapsingHeader::new("Layer settings")
                            .default_open(false)
                            .show(ui, |ui| {
                                let glm_options = self.show_glm
                                    || self.views[self.active]
                                        .fields_on
                                        .contains(&crate::render::FieldLayer::GlmFed);
                                let ero_archive_empty = self.filters.ero_archive.is_some()
                                    && self.ero_loaded.as_ref()
                                        == Some(&(self.filters.ero_day, self.filters.ero_archive.clone()))
                                    && self.ero_features.is_empty();
                                crate::ui::layer_options::show(
                                    ui,
                                    &mut self.filters,
                                    &self.ero_issues,
                                    ero_archive_empty,
                                    &mut self.settings.priority_rules,
                                    &mut self.fields,
                                    &self.views[self.active].fields_on.clone(),
                                    &mut self.rotation_minutes,
                                    &mut self.reflectivity_trail_minutes,
                                    &mut self.reflectivity_trail_threshold,
                                    &mut self.hail_minutes,
                                    &mut self.hail_threshold_inches,
                                    &mut self.hrrr_fcst_hour,
                                    &mut self.refs_fcst_hour,
                                    &mut self.refs_dbz_threshold,
                                    self.hrrr_valid,
                                    tz,
                                    &mut self.env_cape_ml,
                                    &mut self.env_srh_km,
                                    &mut self.env_model,
                                    &mut self.contour_kind,
                                    &mut etop_dbz,
                                    &mut self.snow_hours,
                                    &self.show_tropical,
                                    &mut self.tropical_wind_kt,
                                    &mut self.tropical_surge,
                                    l3_site.as_deref(),
                                    &mut self.global_model,
                                    &mut self.global_fcst_hour,
                                    &mut self.analysis_source,
                                    analysis_point,
                                    &self.metars,
                                    &self.stations.obs,
                                    &mut self.diff_field,
                                    self.diff_valid.as_ref(),
                                    &mut self.settings.lightning_minutes,
                                    glm_options,
                                    &mut self.settings.glm_goes_west,
                                    self.settings.temp_unit,
                            self.views[self.active].abi_scene.get_or_insert(self.settings.abi_scene),
                                    self.show_spotters,
                                    self.show_local_tracks,
                                    &mut self.settings.spotter_range_km,
                                    &mut self.settings.spotter_max_age_minutes,
                                    &mut self.settings.detectors,
                                    Some(mosaic.as_str()),
                                    self.gefs_distribution.as_ref(),
                                    self.gefs_postage.as_ref(),
                                    &cpc_health,
                                    cpc_feature_count,
                                    &fire_weather_health,
                                    fire_weather_feature_count,
                                    &winter_snow_health,
                                    &winter_ice_health,
                                    winter_snow_feature_count,
                                    winter_ice_feature_count,
                                    &mut opts,
                                );
                            });
                    },
                );
                if optional_action.is_some() { chosen = optional_action; }
                self.settings.etop_dbz = etop_dbz;
                if self.settings.layer_order != order_was {
                    self.request_settings_save();
                }
                // Place search folds in here rather than keeping a pill of its own: action
                // matches rank first, and this row is the explicit "I meant a place" answer.
                if !query.trim().is_empty() {
                    ui.add_space(4.0);
                    if split_library {
                        let sites = if query == site_query_before { site_hits } else { matching_sites(&query, 3) };
                        if !sites.is_empty() { ui.label("Radar sites"); }
                        for site in sites {
                            if ui.add_sized([ui.available_width(), 34.0], egui::Button::new(format!("{} · {}, {}", site.id, site.city, site.state))).clicked() {
                                picked_site = Some(site.id.to_string());
                                hide = true;
                            }
                        }
                    }
                    let w = ui.available_width();
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(format!(
                                    "{}  Fly to \u{201c}{}\u{201d}",
                                    egui_phosphor::regular::MAP_PIN,
                                    query.trim()
                                ))
                                .size(13.0),
                            )
                            .min_size(egui::vec2(w, 34.0))
                            .corner_radius(10.0),
                        )
                        .named("Search the place name and move the map there")
                        .clicked()
                    {
                        fly_to = Some(query.trim().to_string());
                        hide = true;
                    }
                }
                if !split_library {
                ui.add_space(4.0);
                for (label, icon) in [
                    ("Map settings", egui_phosphor::regular::GEAR),
                    ("Share this view", egui_phosphor::regular::SHARE_NETWORK),
                ] {
                    if ui
                        .add_sized(
                            egui::vec2(ui.available_width(), 34.0),
                            egui::Button::new(format!("{icon}  {label}  ›")).corner_radius(9.0),
                        )
                        .clicked()
                    {
                        if label == "Share this view" {
                            settings_page = Some("Preferences");
                            ctx.data_mut(|d| d.insert_temp(egui::Id::new("preferences_section"), "Share"));
                        } else {
                            settings_page = Some(label);
                        }
                    }
                }
                }
            });
            if self.analyst_open && (sheets_layout || chrome.width() < 1200.0)
                && self.analyst_inspector_open && !alerts_tab && settings_page.is_none()
            {
                ui.add_space(12.0);
                self.workbench_inspector_body(ui);
            }
        };
        if sheets(ctx) {
            let title = match section {
                PanelSection::Radar => "Radar".to_string(),
                PanelSection::Overlays => "Layers".to_string(),
                PanelSection::Alerts => format!("Alerts in view ({alert_count})"),
                PanelSection::Tools => if search_page { "Search" } else { "Tools" }.to_string(),
            };
            let sheet_area = if search_page {
                egui::Rect::from_min_max(chrome.min + egui::vec2(0.0, 4.0), chrome.max - egui::vec2(0.0, 4.0))
            } else {
                egui::Rect::from_min_max(
                    egui::pos2(if chrome.width() > chrome.height() { chrome.center().x } else { chrome.left() }, (phone_top(ctx) + 42.0).min(chrome.bottom() - 190.0)),
                    egui::pos2(chrome.right(), chrome.bottom() - if cfg!(target_os = "android") && !analyst_dock { 4.0 } else { 76.0 }),
                )
            };
            let rect = crate::app::mobile::sheet::modal_sheet(
                ctx,
                sheet_area,
                match section {
                    PanelSection::Radar => "m_panel_radar",
                    PanelSection::Overlays => "m_panel_overlays",
                    PanelSection::Alerts => "m_panel_alerts",
                    PanelSection::Tools => if search_page { "m_search" } else { "m_panel_tools" },
                },
                &title,
                &mut sheet_close,
                body,
            );
            // Two-finger gestures are read raw off the input state, which knows nothing about
            // egui's layers — without this rect a pinch on the sheet zoomed the map under it.
            self.mobile_occlusion.push(rect);
        } else if analyst_dock {
            let panel = egui::Panel::left("analyst_product_dock")
                .resizable(true)
                .default_size(PANEL_W)
                .size_range(300.0..=480.0)
                .show(root, |ui| {
                    ui.add_space(panel_top - 10.0);
                    egui::ScrollArea::vertical()
                        .id_salt(("analyst_product_scroll", settings_page_was, section))
                        .show(ui, |ui| body(ui));
                });
            self.mobile_occlusion.push(panel.response.rect);
        } else {
            let mut floating_scroll_offset = 0.0;
            let panel = egui::Area::new(egui::Id::new("panel"))
                .constrain_to(chrome)
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(if context_bar { 16.0 } else { PANEL_X }, panel_top))
                .show(ctx, |ui| {
                    ui.set_width(if wide_library {
                        (chrome.width() - 32.0).min(720.0)
                    } else if settings_page_was == Some("Outlooks") {
                        (chrome.width() - 48.0).min(460.0)
                    } else if phone(ctx) {
                        crate::ui::m3::RAIL_W
                    } else {
                        PANEL_W
                    });
                    ui.set_max_height(if wide_library { (ctx.content_rect().height() - 150.0).max(440.0) } else { max_h });
                    if wide_library { ui.set_min_height((ctx.content_rect().height() - 180.0).max(420.0)); }
                    if wide_library {
                        body(ui);
                    } else {
                    let scroll = egui::ScrollArea::vertical()
                            .id_salt(("floating_panel_scroll", settings_page_was, section))
                        .max_height(max_h)
                        .show(ui, |ui| {
                            body(ui);
                        });
                    floating_scroll_offset = scroll.state.offset.y;
                    }
                });
            self.mobile_occlusion.push(panel.response.rect);
            if settings_page_was == Some("Outlooks")
                && settings_page == Some("Outlooks")
                && floating_scroll_offset > 60.0
            {
                egui::Area::new("outlooks_sticky_header".into())
                    .order(egui::Order::Foreground)
                    .fixed_pos(panel.response.rect.min)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(29, 36, 41))
                            .stroke(ui.visuals().window_stroke)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(panel.response.rect.width() - 24.0);
                                ui.horizontal(|ui| {
                                    if ui.button("‹ All controls").clicked() {
                                        settings_page = None;
                                        all_controls = true;
                                        selected_card = Some(PanelSection::Tools);
                                    }
                                    ui.heading("Outlooks");
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.button(egui_phosphor::regular::X)
                                            .named("Close settings panel").clicked() {
                                            hide = true;
                                        }
                                    });
                                });
                            });
                    });
            }
        }
        if spotter_options_was != (self.settings.spotter_range_km, self.settings.spotter_max_age_minutes) {
            self.request_settings_save();
        }
        ctx.data_mut(|d| { d.insert_temp(settings_id, settings_page); d.insert_temp(all_id, all_controls); });
        self.panel_section = selected_card.unwrap_or(if home { PanelSection::Radar } else { section });
        self.show_alert_panel = self.panel_section == PanelSection::Alerts;
        if selected_card.is_some() { home = false; }
        ctx.data_mut(|d| d.insert_temp(home_id, home));
        if compare_four {
            self.switch_mode(ViewMode::Analyst, ctx);
            self.set_pane_count(4);
            self.panel_open = false;
        }
        if sheets_layout && section == PanelSection::Tools && !hide && !sheet_close {
            self.sidebar_focus_search = focus_search;
        }
        self.settings.mute_alerts = muted;
        if hide || sheet_close {
            self.panel_open = false;
        }
        if let Some((id, lon, lat)) = alert_hit {
            // Fly the active camera to the alert and open its bulletin.
            let cam = &mut self.views[self.active].camera;
            cam.center = crate::render::mercator::lonlat_to_world(lon, lat);
            cam.zoom = cam.zoom.max(8.0);
            self.open_alert_popup(&id);
        }
        if export_alerts {
            self.export_alerts_in_view(bounds);
        }
        // `query` is the live text; `self.layers_query` was taken from at the top of the frame.
        let searched = !query.trim().is_empty();
        self.layers_query = query;
        self.apply_ui_actions(opts, ctx);
        if let Some(a) = chosen {
            // Picking a search hit means you're done searching: clear the query so the tree comes
            // back. Browsing the list without a query is the opposite — you're flipping layers on
            // and off, so it stays put.
            if searched || matches!(a, PaletteAction::OpenWindow(_)) {
                self.layers_query.clear();
            }
            self.apply_palette(a, ctx);
        }
        if let Some(site) = picked_site {
            self.geocode_nav = None;
            self.place_status = None;
            if let Some(entry) = wxdata::sites::site_by_id(&site) {
                let zoom = self.views[self.active].camera.zoom.max(8.0);
                self.goto_view(&site, entry.longitude as f64, entry.latitude as f64, zoom, None);
            }
            self.layers_query.clear();
        }
        if let Some(place) = fly_to {
            self.layers_query.clear();
            self.geocode_request_next = self.geocode_request_next.wrapping_add(1);
            let request_id = self.geocode_request_next;
            let view = &self.views[self.active];
            self.geocode_nav = Some(super::GeocodeNavigation {
                request_id,
                view_index: self.active,
                camera: view.camera,
                site: view.site.clone(),
            });
            self.save_offer = None; // a new search retires the previous offer
            self.place_status = Some(("Searching…".to_string(), Instant::now()));
            let http = self.http.clone();
            let tx = self.geocode_tx.clone();
            let ctx2 = ctx.clone();
            self.spawner.spawn(async move {
                let _ = tx.send((request_id, wxdata::geocode::search(&http, &place).await));
                ctx2.request_repaint();
            });
        }
    }

    /// Fixed mode, section, and search controls remain reachable above the scrolling panel.
    pub(crate) fn search_pill(&mut self, ctx: &egui::Context) {
        if !phone(ctx) {
            if self.settings.radar_workspace {
                self.zeta_workspace_controls(ctx);
                self.zeta_display_settings(ctx);
            } else {
                self.clearview_controls(ctx);
            }
            return;
        }
        let mut switch_to = None;
        let mut open_settings = false;
        let mut anchor = None;
        let inspector_enabled = self.settings.radar_workspace;
        let inspector_open = inspector_enabled && Self::station_inspector_open(ctx);
        let width = if phone(ctx) {
            (self.chrome_rect.width() - 20.0).max(280.0)
        } else {
            560.0
        };
        egui::Area::new(egui::Id::new("search_pill"))
            .order(egui::Order::Foreground)
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(PANEL_X, if phone(ctx) { phone_top(ctx) } else { 10.0 }))
            .show(ctx, |ui| {
                crate::ui::style::glass(ui, 238).show(ui, |ui| {
                    ui.set_width(width);
                    if phone(ctx) { ui.spacing_mut().interact_size.y = 44.0; }
                    ui.horizontal(|ui| {
                        let menu = ui.button(egui_phosphor::regular::LIST)
                            .named_toggle(
                                if inspector_enabled { "Open station inspector" } else { "Show or hide the panel" },
                                if inspector_enabled { inspector_open } else { self.panel_open },
                            );
                        anchor = Some(menu.rect);
                        if menu.clicked() {
                            if inspector_enabled {
                                self.toggle_station_inspector(ctx);
                            } else {
                                self.panel_open = !self.panel_open;
                            }
                        }
                        for (label, mode) in [(if self.analyst_open { "← Back to radar" } else { "Radar" }, ViewMode::Radar), ("Analyst", ViewMode::Analyst)] {
                            if ui.selectable_label(self.analyst_open == (mode == ViewMode::Analyst), label)
                                .named(if mode == ViewMode::Radar { "Switch to Radar view" } else { "Switch to Analyst view" }).clicked() {
                                switch_to = Some(mode);
                            }
                        }
                        let search_label = if phone(ctx) {
                            egui_phosphor::regular::MAGNIFYING_GLASS.to_owned()
                        } else {
                            format!("{} Search", egui_phosphor::regular::MAGNIFYING_GLASS)
                        };
                        if ui.button(search_label)
                            .named("Search layers, tools, places").clicked() {
                            self.panel_open = true;
                            self.panel_section = PanelSection::Tools;
                            self.show_alert_panel = false;
                            self.sidebar_focus_search = true;
                            self.drawer.show_search();
                        }
                        if ui.button(egui_phosphor::regular::GEAR).named("Open settings").clicked() {
                            open_settings = true;
                        }
                    });
                    if self.panel_open && !self.drawer.is_open() {
                        ui.horizontal(|ui| {
                            let (count, _) = self.alert_badge();
                            for (label, target) in [
                                ("Radar".to_string(), PanelSection::Radar),
                                ("Layers".to_string(), PanelSection::Overlays),
                                (format!("Alerts {count}"), PanelSection::Alerts),
                                ("Tools".to_string(), PanelSection::Tools),
                            ] {
                                if ui.selectable_label(self.panel_section == target, label).clicked() {
                                    self.panel_section = target;
                                    self.show_alert_panel = target == PanelSection::Alerts;
                                    ctx.data_mut(|d| d.remove::<Option<&'static str>>(egui::Id::new("panel_settings_page")));
                                }
                            }
                        });
                    }
                    if self.analyst_open && !self.drawer.is_open() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("Editing {}", self.pane_identity(self.active)));
                            ui.menu_button("Preset", |ui| {
                                for (i, label) in ["Tornado", "Hail", "Mesoscale", "Forecast"].iter().enumerate() {
                                    if ui.button(*label).clicked() {
                                        self.apply_palette(PaletteAction::ApplyAnalystPreset(i as u8), ctx);
                                        ui.close();
                                    }
                                }
                            });
                            if sheets(ctx) {
                                ui.menu_button("Layout", |ui| {
                                    ui.label("Panes");
                                    for n in [1, 2, 4] {
                                        if ui.selectable_label(self.views.len() == n, n.to_string()).clicked() {
                                            self.set_pane_count(n);
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    ui.checkbox(&mut self.link_cameras, "Link maps");
                                    ui.checkbox(&mut self.link_times, "Link time");
                                    ui.checkbox(&mut self.analyst_inspector_open, "Inspector");
                                });
                            } else {
                                for n in [1, 2, 4] {
                                    if ui.selectable_label(self.views.len() == n, n.to_string()).clicked() {
                                        self.set_pane_count(n);
                                    }
                                }
                                ui.checkbox(&mut self.link_cameras, "Maps").on_hover_text("Link map positions");
                                ui.checkbox(&mut self.link_times, "Time").on_hover_text("Link timelines");
                                ui.checkbox(&mut self.analyst_inspector_open, "Inspector");
                            }
                        });
                    }
                });
            });
        if let Some(mode) = switch_to { self.switch_mode(mode, ctx); }
        if open_settings { self.apply_palette(PaletteAction::OpenWindow(AppWindow::Settings), ctx); }
        self.tour_anchors.menu = anchor;
        if inspector_enabled {
            self.station_inspector(ctx);
        }
    }

    /// Background picker beside the map.
    pub(crate) fn basemap_panel(&mut self, ctx: &egui::Context) {
        if !self.basemap_open {
            return;
        }
        let mut picked = None;
        let chrome = self.chrome_rect;
        if sheets(ctx) {
            // The phone gets the chip row above the grid: the eight common styles are one tap
            // each, and the grid is for the other forty.
            let mut close = false;
            let sheet_area = egui::Rect::from_min_max(
                egui::pos2(if chrome.width() > chrome.height() { chrome.center().x } else { chrome.left() }, (phone_top(ctx) + 42.0).min(chrome.bottom() - 190.0)),
                egui::pos2(chrome.right(), chrome.bottom() - if cfg!(target_os = "android") { 4.0 } else { 76.0 }),
            );
            let rect = crate::app::mobile::sheet::modal_sheet(
                ctx,
                sheet_area,
                "m_basemap",
                "Background map",
                &mut close,
                |ui| {
                    self.basemap_chips(ui);
                },
            );
            self.mobile_occlusion.push(rect);
            if close {
                self.basemap_open = false;
            }
            return;
        }
        egui::Area::new(egui::Id::new("basemap_panel"))
            .constrain_to(chrome)
            .anchor(egui::Align2::RIGHT_TOP, RIGHT_PANEL)
            .show(ctx, |ui| {
                crate::ui::style::glass(ui, 238).show(ui, |ui| {
                    ui.set_max_width(460.0);
                    egui::ScrollArea::vertical()
                        .max_height((chrome.height() - 120.0).max(200.0))
                        .show(ui, |ui| {
                            let current = self.views[self.active].basemap;
                            picked = crate::ui::basemap_picker::grid(
                                ui,
                                &mut self.tiles,
                                current,
                                &self.settings,
                            );
                        });
                });
            });
        if let Some(s) = picked {
            self.set_basemap(s);
            self.basemap_open = false;
        }
    }
}

#[cfg(test)]
mod layout_tests {
    #[test]
    fn compact_layout_depends_on_width_not_height() {
        for (width, height, expected) in [
            (900.0, 450.0, false), // Wide, short website embed.
            (600.0, 400.0, false), // Desktop breakpoint.
            (599.0, 800.0, true),
            (390.0, 844.0, true), // Portrait phone.
            (390.0, 300.0, true), // Narrow embed.
            (1280.0, 720.0, false),
        ] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                assert_eq!(super::compact(ui.ctx()), expected, "{width}x{height}");
            });
        }
    }
}
