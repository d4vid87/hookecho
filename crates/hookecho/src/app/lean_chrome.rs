use super::*;
use crate::theme::glacier;
use crate::ui::a11y::Named as _;

pub(super) mod colors;
mod controls;
mod events;
mod studio;
pub(super) mod signal_glass;
pub(super) mod detail;
pub(super) mod analysis;
mod national;
pub(super) mod perspective;
mod storm_profile;
mod playback;
mod recovery;
mod station;
pub(super) mod monitor;
mod toolbar;
mod phone;
mod artwork;
mod daily;
mod dispatch;
mod dimensions;
pub(super) mod interfaces;
pub(super) mod setup;
pub(super) mod presets;

pub(super) fn open_warning_preferences(ctx: &egui::Context) {
    let id = egui::Id::new("lightweight_controls_drawer");
    ctx.data_mut(|data| {
        data.insert_temp(id, ControlsPage::WarningPreferences);
        data.insert_temp(id.with("focus"), true);
    });
}

pub(super) fn open_colors(ctx: &egui::Context, moment: Moment) {
    let id = egui::Id::new("lightweight_controls_drawer");
    ctx.data_mut(|data| {
        data.insert_temp(id, ControlsPage::MapColors { from_display: false });
        data.insert_temp(id.with("focus"), true);
        data.insert_temp(id.with("palette"),Some(moment));
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ControlsPage {
    Home,
    Studio,
    Field,
    Settings,
    MapColors { from_display: bool },
    Playback,
    Display,
    RadarDetail,
    WarningPreferences,
}

impl ControlsPage {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Controls",
            Self::Studio => "HookEcho Studio",
            Self::Field => "Field mode",
            Self::Settings => "Settings",
            Self::MapColors { .. } => "Map & colors",
            Self::Playback => "Playback",
            Self::Display => "Display",
            Self::RadarDetail => "Radar detail",
            Self::WarningPreferences => "Warning preferences",
        }
    }
}

fn offer_workspace_setup(setup_done: bool, query: &str, hub_bookmark: bool) -> bool {
    let mut flags = query.trim_start_matches('?').split('&');
    let requested = flags.clone().any(|p| matches!(p, "tour" | "setup"));
    let bulletin = flags.any(|p| p.starts_with("bulletin="));
    !bulletin && (requested || (!setup_done && !hub_bookmark))
}

impl HookEchoApp {
    pub(super) fn start_lightweight(&mut self, ctx: &egui::Context) {
        self.open_lean_radar(ctx);
        // Apply after session recovery, before explicit scene or goto overrides.
        self.set_station_gate(self.settings.gate_filter(false));
        self.firstrun.open = false;
        self.weather_layers.almanac_obs = true;
        // Ordinary station and scene links can be someone's first visit. Leave
        // bookmarked appliance feeds, alerts and program output unobstructed.
        #[cfg(target_arch = "wasm32")]
        let (query, hub_bookmark, linked) = web_sys::window().map(|window| {
            let location = window.location();
            let bookmark = crate::family_hub() && location.hash().is_ok_and(|h| {
                h.starts_with("#scene=") || (h.starts_with("#goto=") && !h.ends_with(",launch"))
            });
            (location.search().unwrap_or_default(), bookmark, location.hash().is_ok_and(|h| h.starts_with("#scene=") || h.starts_with("#goto=")))
        }).unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        let (query, hub_bookmark, linked) = (String::new(), false, false);
        if !self.embed && program_output().is_none() &&
            offer_workspace_setup(self.settings.setup_done, &query, hub_bookmark) {
            self.tour.start();
        }
        self.quick_start_offer = false;
        self.station_inspector_due = None;
        self.panel_open = false;
        self.basemap_open = false;
        self.obs_mode = false;
        self.autoplay_pending = true;
        self.active_workspace = None;
        for overlay in OverlayToggle::ALL {
            *self.overlay_flag(overlay) = overlay.visible_in_lightweight();
        }
        self.filters = OverlayFilters {
            show_alerts: true,
            show_mds: false,
            show_watches: false,
            show_cells: false,
            show_tracks: false,
            ..Default::default()
        };
        let view = &mut self.views[self.active];
        if view.basemap.weather_product_kind().is_some() {
            view.basemap = crate::tiles::BasemapStyle::default();
        }
        view.show_radar = true;
        view.show_legend = true;
        view.fields_on.clear();
        view.moment = Moment::Reflectivity;
        view.custom_product = None;
        view.tilt = 0;
        view.srv = false;
        view.timeline.go_head();
        view.satellite.time = None;
        self.rebuild_overlays();
        // At construction egui may still report its placeholder viewport. A saved
        // desktop preset must never build its panes before we know the screen size.
        self.initial_layout_pending = !self.tour.open && !self.embed && !linked
            && program_output().is_none() && !query.contains("bulletin=");
    }

    pub(super) fn restore_initial_layout(&mut self, ctx: &egui::Context) {
        if self.phone_active {
            if self.settings.phone_layout == crate::workspace_style::PhoneLayout::Tandem {
                self.phone_compare(ctx, 2);
            }
        } else if self.settings.layout != crate::workspace_style::Layout::Harbor {
            self.apply_layout(ctx);
        }
    }

    pub(super) fn uses_single_phone_pane(&self, ctx: &egui::Context) -> bool {
        self.views.len() > 1 && (!LIGHTWEIGHT_VIEWER || self.comparing_forecast()) && chrome::compact(ctx)
    }

    pub(super) fn lean_chrome(&mut self, ctx: &egui::Context, root: &mut egui::Ui) {
        let phone = self.phone_active;
        if !phone && self.monitor.is_none() {
            self.interface_chrome(root);
        }
        if !phone && self.monitor.is_none() && !self.comparing_forecast() && !self.settings.layout.experience() {
            self.preset_panels(root);
        }
        let map = root.available_rect_before_wrap();
        self.chrome_rect = map;
        self.update_map_tools(ctx);
        if self.monitor_mode(ctx, map) { return; }
        // The phone's warning sheet already owns the bottom edge and its footer.
        if self.map_margin_open() && ctx.content_rect().width() < 600.0 {
            // Keep the model time visible above the live warning sheet.
            if self.national_forecast() || (self.lean_national_active() && self.national_timeline.previewing()) {
                let status = egui::Area::new("national_forecast_time".into())
                    .order(egui::Order::Foreground)
                    .constrain_to(map)
                    .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 12.0))
                    .show(ctx, |ui| national::surface().show(ui, |ui| {
                        glacier::apply(ui);
                        self.lean_national_panel(ui, map, map.width() - 24.0, true);
                    }));
                self.mobile_occlusion.push(status.response.rect);
            }
            return;
        }
        let national = self.lean_national_active();
        let id = egui::Id::new("lightweight_controls_drawer");
        let previous = ctx.data(|data| data.get_temp::<ControlsPage>(id));
        let mut page = previous.filter(|page| !national || *page != ControlsPage::RadarDetail);
        let focus_id = id.with("focus");
        let entering = ctx.data_mut(|data| data.remove_temp::<bool>(focus_id).unwrap_or(false));
        let restore = ctx.data_mut(|data| data.remove_temp::<Option<ControlsPage>>(id.with("restore"))).flatten().or(previous);
        if !phone && !self.embed {
            if let Some(tool) = interfaces::take_shortcut(ctx) {
                if !national || tool != crate::settings::ToolbarKey::Detail {
                    self.run_shortcut(ctx, tool, &mut page);
                }
            }
        }
        if page.is_some()
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|memory| memory.top_modal_layer().is_none())
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            page = None;
        }

        // A touch can raise the bar in the same pass that reopens Places.
        // Keep it below foreground dialogs even when their hit areas overlap.
        let bar = if phone {
            self.phone_chrome(ctx, root, map, &mut page)
        } else {
            egui::Area::new(egui::Id::new("lightweight_toolbar"))
            .order(egui::Order::Middle)
            .constrain_to(map)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
            .show(ctx, |ui| self.lean_toolbar(ui, map.width(), &mut page, restore)).response.rect
        };
        if !phone && !self.embed && self.edit_toolbar(ctx) {
            page = None;
        }
        self.mobile_occlusion.push(bar);
        crate::ui::drawer::avoid_footer(ctx, bar);
        if self.weather_layers.open {
            page = None;
            self.show_weather_layers(ctx, map, bar);
        } else if page.is_none() {
            self.weather_layer_stamp(ctx, map, bar);
            if !self.tour.open && !self.drawer.is_open() && !self.map_margin_open() && !self.comparing_forecast() {
                self.quick_tools(ctx, map, bar);
            }
        }
        let mut controls_top = None;
        if let Some(current) = page {
            use egui_phosphor::regular as ph;
            let field = current == ControlsPage::Field;
            let field_side = field && map.width() >= 720.;
            if field && (previous != page || entering) { self.begin_compass(); }
            let picker = matches!(current, ControlsPage::MapColors { .. });
            // Leave the storm in the center visible while comparing styles.
            let beside = picker && map.width() >= 980.0;
            let frame = national::surface().inner_margin(glacier::PANEL_PADDING);
            let padding = frame.total_margin().sum();
            let width = (map.width() - padding.x - 2. * glacier::GAP).clamp(1., if field { 312. } else { 440. });
            let offset_x = if field_side { -(map.width() - width - padding.x) * 0.5 + 10. } else if beside { (map.width() - width - padding.x) * 0.5 - 12. } else { 0. };
            let bottom = bar.top() - glacier::GAP;
            // Leave the station and warning buttons exposed when there is room.
            let available = bottom - map.top();
            let reserve = if field && !field_side { (available * 0.36).min((available - 250.).max(4.)) }
                else if field_side && available > 460. { 94. }
                else if available < 560. { glacier::GAP }
                // Phone sheets can use the scale's space. Allow an extra line
                // for the station clock where the radar level wraps.
                else if map.width() < 380. && !national && !self.analyst_open { 118. }
                else if map.width() < 480. { 98. }
                else if !beside && !national && !self.analyst_open && self.rain_map() { 174. }
                else { 98. };
            let height = available - padding.y - reserve;
            let drawer = egui::Area::new(id)
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::CENTER_BOTTOM,
                    egui::vec2(offset_x, bottom - map.bottom()))
                .show(ctx, |ui| {
                    frame.show(ui, |ui| {
                        ui.set_width(width);
                        crate::ui::forecast_style::apply(ui);
                        // The Area's last measured height can be shorter than the next page.
                        ui.set_max_height(height.max(70.0));
                        ui.spacing_mut().interact_size.y = glacier::TARGET;
                        let top = ui.cursor().top();
                        ui.horizontal(|ui| {
                            let root_page = matches!(current, ControlsPage::Home | ControlsPage::RadarDetail);
                            if !root_page {
                                let (parent, name) = match current {
                                    ControlsPage::MapColors { from_display: true } => (ControlsPage::Display, "Back to display"),
                                    ControlsPage::Field | ControlsPage::Studio | ControlsPage::Settings | ControlsPage::MapColors { .. } => (ControlsPage::Home, "Back to map controls"),
                                    _ => (ControlsPage::Settings, "Back to settings"),
                                };
                                let back = ui.add(glacier::header_button(ph::CARET_LEFT).frame_when_inactive(true)).named(name);
                                if entering { back.request_focus(); }
                                if back.clicked() { page = Some(parent); }
                            }
                            if current == ControlsPage::Home {
                                ui.label(egui::RichText::new(ph::SLIDERS_HORIZONTAL).size(23.0).color(glacier::accent()));
                            }
                            let title = if field {
                                ui.label(egui::RichText::new(ph::COMPASS).size(23.0).color(glacier::accent()));
                                "Compass"
                            } else if current == ControlsPage::WarningPreferences && width < 300. {
                                "Warnings"
                            } else {
                                current.title()
                            };
                            ui.heading(egui::RichText::new(title).size(19.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let close = if picker || current == ControlsPage::RadarDetail {
                                    egui::Button::new(egui::RichText::new("Done").strong().color(glacier::ON_ACCENT))
                                        .fill(glacier::accent()).corner_radius(9).min_size(egui::vec2(66.0, glacier::TARGET))
                                } else {
                                    glacier::header_button(ph::X)
                                };
                                let close = ui.add(close).named("Close controls");
                                if entering && root_page { close.request_focus(); }
                                if close.clicked() {
                                    page = None;
                                    ctx.data_mut(|data| data.insert_temp(id.with("restore"), Some(current)));
                                }
                            });
                        });
                        if current != ControlsPage::Home { ui.separator(); }
                        if picker {
                            let remaining = height - (ui.cursor().top() - top);
                            if self.lean_colors(ui, remaining, entering) {
                                self.start_identifying();
                                page = None;
                            }
                            return;
                        }
                        if field { self.field_tabs(ui); }
                        let header = ui.cursor().top() - top;
                        let scroll = egui::ScrollArea::vertical().id_salt((current, field.then_some(self.compass.tab)))
                            .auto_shrink([false, true]).max_height((height - header).max(25.0));
                        let scroll = if entering { scroll.vertical_scroll_offset(0.0) } else { scroll };
                        scroll.show(ui, |ui| self.lean_controls_page(ui, ctx, current, &mut page));
                    });
                });
            if !beside { controls_top = Some(drawer.response.rect.top()); }
            self.mobile_occlusion.push(drawer.response.rect);
        }
        if page != previous {
            ctx.data_mut(|data| {
                if let Some(page) = page {
                    data.insert_temp(id, page);
                    data.insert_temp(focus_id, true);
                } else {
                    data.remove::<ControlsPage>(id);
                }
            });
            ctx.request_repaint();
        }

        if phone {
            if page.is_none() { self.lean_perspective(ctx, map, bar); }
            self.lean_warning_details(ctx);
            return;
        }
        // The toolbar can switch workspaces in this same frame.
        if self.analysis_grid() {
            self.analysis_top_bar(root, map, bar);
            if page.is_none() { self.lean_perspective(ctx, map, bar); }
            self.lean_warning_details(ctx);
            return;
        }
        let national = self.lean_national_active();
        let docked = self.inset_active();
        let modern = self.settings.layout.experience() && !national && !self.embed;
        let inset = if modern || national { 12.0 } else { 32.0 };
        let alerts_rect = if modern { egui::Rect::from_min_size(map.right_top(), egui::Vec2::ZERO) } else {
        let alerts = egui::Area::new(egui::Id::new("lightweight_warning_button"))
            .order(egui::Order::Foreground)
            .constrain_to(map)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, inset))
            .show(ctx, |ui| {
                lean_surface().show(ui, |ui| {
                    glacier::apply(ui);
                    if self.lean_warning_button(ui, map.width() < 560.0).clicked() {
                        self.weather_layers.open = false;
                        if self.map_margin_open() { self.close_map_margin(); }
                        else { self.open_station_alerts(); }
                        ctx.data_mut(|data| data.remove::<ControlsPage>(id));
                    }
                });
            });
        self.tour_anchors.alerts = Some(alerts.response.rect);
        self.mobile_occlusion.push(alerts.response.rect);
        alerts.response.rect
        };
        // Keep the view switch under the legend. On phones the station card can
        // occupy the entire left side, so stack the switch below Warnings.
        let wide = map.width() >= 890.0 && !modern;
        let stacked = national && map.width() < 380.0;
        let drawer_open = self.drawer.is_open() || self.forecast_tools.open;
        let short_drawer = drawer_open && bar.top() - map.top() < 400.;
        if !short_drawer && (page.is_none() || (wide && map.height() >= 720.0)) {
            let (anchor, offset) = if modern {
                (egui::Align2::RIGHT_TOP, egui::vec2(-10., inset))
            } else if wide {
                (egui::Align2::CENTER_TOP, egui::vec2(0.0, inset))
            } else if stacked {
                (egui::Align2::LEFT_TOP, egui::vec2(12.0, inset))
            } else {
                (egui::Align2::RIGHT_TOP, egui::vec2(-12.0, alerts_rect.bottom() - map.top() + glacier::GAP))
            };
            let projection = egui::Area::new("lightweight_projection".into())
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(anchor, offset)
                .show(ctx, |ui| {
                    lean_surface().show(ui, |ui| self.lean_projection(ui, wide));
                });
            self.mobile_occlusion.push(projection.response.rect);
            if !wide {
                crate::ui::drawer::avoid_toolbar(ctx, projection.response.rect);
            }
        }
        // The drawer uses the same left edge as the station card. Keep its
        // navigation and the drawing canvas clear even during a feed outage.
        let clock_only = drawer_open || (self.map_tools_active() && map.width() < 600.);
        let covered = short_drawer || controls_top.is_some_and(|y| y - map.top() < 90.);
        if !self.analyst_open && !covered {
            let status_y = if stacked { alerts_rect.bottom() - map.top() + glacier::GAP } else { inset };
            let status = egui::Area::new(egui::Id::new("lightweight_status"))
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, status_y))
                .show(ctx, |ui| {
                    // Leave space for the perspective switch and compact drawers.
                    let console = !docked && !national && !self.embed && !clock_only && page.is_none()
                        && (if wide { map.width() >= 1160. } else { map.width() >= 620. })
                        && bar.top() - map.top() - status_y >= 208.;
                    let frame = if docked || national { national::surface() } else if console {
                        station::console_surface()
                    } else { station::surface(map.width()) };
                    // No map surface unless folded controls or contextual notices need it.
                    let mut prepared = frame.begin(ui);
                    let mut contents = |ui: &mut egui::Ui| {
                        glacier::apply(ui);
                        if national {
                            let available = if stacked { map.width() - 24.0 } else {
                                alerts_rect.left() - map.left() - 20.0
                            };
                            let compact = drawer_open || (page.is_some() && (map.width() < 1160.0 || map.height() < 710.0))
                                || (page.is_none() && self.perspective_expanded(ctx) && map.height() < 800.);
                            self.lean_national_panel(ui, map, available, compact);
                        } else {
                            // Leave room for both the view switch and Warnings on narrow maps.
                            let edge = if wide { map.center().x - 82. } else { map.right() - 120. };
                            let available = edge.min(alerts_rect.left()) - ui.cursor().left() - glacier::GAP - frame.total_margin().right;
                            if docked {
                                ui.set_max_width(station::INSET_WIDTH);
                                if self.shortcuts_folded(ctx) {
                                    let (_, station) = ui.allocate_space(egui::vec2(station::INSET_WIDTH, 72.));
                                    self.inset_station(ui, station);
                                }
                                if clock_only || controls_top.is_some() { return; }
                            } else {
                                if clock_only {
                                    ui.set_width(available.clamp(88., 252.));
                                    self.station_clock(ui);
                                    return;
                                }
                                let room = controls_top.unwrap_or(bar.top()) - ui.cursor().top();
                                let compact = room < 185.
                                    || (page.is_some() && (map.width() < 980. || map.height() < 710.))
                                    || (room < 385. && (self.perspective_expanded(ctx) || self.interrupted_station()));
                                if console {
                                    ui.set_width(454.);
                                    self.station_console(ui);
                                } else {
                                    self.lean_radar_status(ui, available, compact, room);
                                }
                                if controls_top.is_some() { return; }
                                if !console && !self.embed && available >= 180. && bar.top() - ui.cursor().top() >= 55. {
                                    self.station_detail(ui);
                                }
                            }
                            self.radar_recovery(ui);
                            if let Some(filter) = self.mask_caption(self.active) {
                                if ui.link(filter).clicked() { open_colors(ui.ctx(),self.views[self.active].moment); }
                            }
                            self.lean_mrms_status(ui);
                            if self.filters.show_alerts {
                                if let Some(notice) = self.archive_warning_notice(self.archive_warning_frame()) {
                                    ui.small(notice);
                                }
                            }
                            self.lean_warning_status(ui);
                        }
                        let day = self.filters.outlook_day;
                        if day != 0 {
                            let status = self.displayed_outlook().and_then(|layer| layer.area_status.as_deref());
                            if let Some(status) = status {
                                ui.small(format!("Current SPC Day {day} · {status}"));
                            } else if !self.views[self.active].timeline.following {
                                ui.small(format!("Current SPC Day {day} outlook"));
                            }
                        }
                    };
                    contents(&mut prepared.content_ui);
                    if prepared.content_ui.min_rect().height() > 0. { prepared.end(ui); }
                });
            self.mobile_occlusion.push(status.response.rect);
            if drawer_open && !national {
                crate::ui::drawer::avoid_toolbar(ctx, status.response.rect);
            }
        }
        if modern && page.is_none() && !self.weather_layers.open && !self.drawer.is_open() && !self.map_tools_active() && !self.forecast_tools.open {
            self.interface_map_controls(ctx, map, bar);
            if docked { self.edge_scale(ctx, map, bar); }
        }
        if page.is_none() { self.lean_perspective(ctx, map, bar); }
        self.lean_warning_details(ctx);
    }

    fn lean_projection(&mut self, ui: &mut egui::Ui, wide: bool) {
        use egui_phosphor::regular as ph;
        let tilted = self.views[self.active].camera.pitch_deg > 0.0;
        let analysis = self.analysis_grid();
        let inset = self.inset_active();
        if !self.embed && !inset {
            if let Some(sheet) = artwork::image(ui, "console") {
                let width = if wide { 112. } else { 92. };
                let (_, r) = ui.allocate_space(egui::vec2(width, 44.));
                for (i, (tile, name, hint)) in [
                    (artwork::Tile::Flat,"2D map","Return to a flat, north-up map"),
                    (artwork::Tile::Raised,"3D map", if tilted { "Show or hide 3D controls" } else { "Explore map tilt and storm height" }),
                ].into_iter().enumerate() {
                    let raised = i == 1;
                    let cell = presets::cells(r,i,2);
                    let res = ui.interact(cell,ui.id().with(name),egui::Sense::click())
                        .named_toggle_hint(name,raised == tilted,hint)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let tint = if tilted && !raised { egui::Color32::from_gray(110) } else { egui::Color32::WHITE };
                    tile.draw(ui, &sheet, cell, tint);
                    if (tilted && raised) || res.has_focus() || res.hovered() {
                        let border = cell.shrink(2.);
                        ui.painter().rect(border, 14, egui::Color32::from_rgba_unmultiplied(0,150,255,48),
                            egui::Stroke::new(if raised == tilted {2.} else {1.}, glacier::ACCENT),egui::StrokeKind::Inside);
                    }
                    if res.clicked() { self.set_projection(ui.ctx(), raised); }
                }
                return;
            }
        }
        if analysis {
            ui.painter().rect_filled(
                ui.max_rect().shrink2(egui::vec2(0., 3.)), 10, glacier::TINT,
            );
        }
        ui.horizontal(|ui| {
            glacier::apply(ui);
            ui.spacing_mut().item_spacing.x = 3.0;
            for (raised, icon, label, name) in [
                (false, ph::MAP_TRIFOLD, "2D", "2D map"),
                (true, ph::CUBE, if cfg!(all(feature = "experimental-volume", target_arch = "wasm32")) { "3D" } else { "Tilt" }, "3D map"),
            ] {
                let active = raised == tilted;
                let choice = if analysis || inset {
                    analysis::projection_segment(ui, wide && !inset, active, if inset && raised { "3D" } else { label })
                } else {
                    let text = egui::RichText::new(label).strong().size(15.0);
                    let button = if wide {
                        glacier::tab(active, (egui::RichText::new(icon).size(19.0), text))
                    } else {
                        glacier::tab(active, text)
                    };
                    ui.add(button.corner_radius(7).min_size(egui::vec2(if wide { 68.0 } else { 44.0 }, 44.0)))
                };
                let choice = choice.named_toggle(name, active);
                let hint = if raised && tilted { "Show or hide 3D controls" }
                    else if raised { "Explore storm volume and map tilt" }
                    else { "Return to a flat, north-up map" };
                if choice.on_hover_text(hint).clicked() {
                    self.set_projection(ui.ctx(), raised);
                }
            }
        });
    }

    fn set_projection(&mut self, ctx: &egui::Context, raised: bool) {
        let tilted = self.views[self.active].camera.pitch_deg > 0.;
        #[cfg(all(feature = "experimental-volume", target_arch = "wasm32"))]
        let analysis = self.analysis_grid();
        let view = &mut self.views[self.active];
        view.camera_motion.cancel();
        view.camera.set_globe(false);
        if raised {
            if !tilted {
                view.camera.set_orientation(perspective::DEFAULT_TILT_DEG, view.camera.bearing_deg);
            }
            perspective::toggle(ctx, tilted);
            // Keep the original pane and tilt controls ready behind the viewer.
            // Never substitute a live volume for playback or linked comparisons.
            #[cfg(all(feature = "experimental-volume", target_arch = "wasm32"))]
            if !tilted && !analysis && view.timeline.following {
                if let Some((site, lon, lat)) = self.volume_focus() {
                    crate::storm_volume::open(site, lon, lat);
                }
            }
        } else {
            view.camera.reset_orientation();
            perspective::clear(ctx);
        }
    }

    fn lean_controls_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, current: ControlsPage, page: &mut Option<ControlsPage>) {
        match current {
            ControlsPage::Home => self.controls_home(ui, ctx, page),
            ControlsPage::Settings => controls::settings_index(ui, page),
            ControlsPage::Studio => self.studio_panel(ui, page),
            ControlsPage::Field => self.field_panel(ui),
            ControlsPage::Playback => self.lean_playback_settings(ui),
            ControlsPage::MapColors { .. } => unreachable!("Map & colors has a fixed tab bar"),
            ControlsPage::Display => {
                if self.map_colors_shortcut(ui) {
                    *page = Some(ControlsPage::MapColors { from_display: true });
                }
                let camera = &mut self.views[self.active].camera;
                if camera.pitch_deg > 0.0 {
                    ui.strong("Tilted map");
                    let (mut tilt, mut bearing) = (camera.pitch_deg, camera.bearing_deg);
                    let angle = ui.add(egui::Slider::new(&mut tilt, 2.0..=60.0).suffix("°").text("Map tilt"));
                    let rotation = ui.add(egui::Slider::new(&mut bearing, 0.0..=359.0).suffix("°").text("Bearing"));
                    if angle.changed() || rotation.changed() {
                        camera.set_orientation(tilt, bearing);
                        self.views[self.active].camera_motion.cancel();
                    }
                }
                if !self.lean_national_active() {
                    ui.strong("Radar edges");
                    self.radar_sampling_controls(ui);
                }
                let opacity = ui.add(egui::Slider::new(&mut self.views[self.active].appearance.opacity, 0.0..=1.0)
                    .text("Radar opacity"));
                crate::ui::a11y::record_target(&opacity, "Radar opacity");
                if ui.checkbox(&mut self.settings.reduce_motion, "Reduce motion").changed() {
                    self.request_settings_save();
                }
            }
            ControlsPage::RadarDetail => {
                if !self.analyst_open {
                    self.lean_radar_source_control(ui);
                    ui.add_space(3.0);
                    ui.separator();
                    ui.add_space(3.0);
                }
                self.lean_tilt_controls(ui);
            }
            ControlsPage::WarningPreferences => {
                ui.strong("Storm tracks");
                ui.label("Time marks show estimated positions every 15 minutes after the report. Tracks end when the warning expires.");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let width = (ui.available_width() - 12.0) / 4.0;
                    for minutes in [0, 15, 30, 45] {
                        let selected = self.settings.warning_horizon() == minutes;
                        let (label, name) = if minutes == 0 {
                            ("Off".to_owned(), "Warning tracks off".to_owned())
                        } else {
                            (format!("{minutes} min"), format!("Time marks: {minutes} min"))
                        };
                        let button = glacier::tab(selected, egui::RichText::new(label)
                            .size(if width < 72.0 { 12.0 } else { 14.0 })).corner_radius(8);
                        if ui.add_sized([width, 44.0], button).named_toggle(&name, selected).clicked() {
                            self.settings.warning_track_minutes = minutes;
                            self.settings_checked = None;
                            self.request_settings_save();
                        }
                    }
                });
                ui.separator();
                ui.label("Only warnings within a saved place’s watch radius sound the tone. Edit each radius in Places.");
                let mute = ui.checkbox(&mut self.settings.mute_alerts, "Mute warning tone");
                crate::ui::a11y::record_target(&mute, "Mute warning tone");
                if mute.changed() { self.request_settings_save(); }
            }
        }
    }

    fn set_lean_palette(&mut self, moment: Moment, value: Option<String>) {
        let key = moment.short_name();
        self.settings.set_palette_for(moment, value);
        for view in &mut self.views {
            view.appearance.palettes.remove(key);
        }
        for session in [&mut self.radar_session, &mut self.analyst_session, &mut self.workspace_return_session]
            .into_iter().flatten() {
            for pane in &mut session.workspace.panes {
                pane.appearance.palettes.remove(key);
            }
        }
        self.settings_checked = None;
        self.request_settings_save();
    }

    fn lean_playback_settings(&mut self, ui: &mut egui::Ui) {
        self.lean_loop_presets(ui);
        self.lean_loop_controls(ui);
        let mut hold = self.settings.playback_end_hold().as_secs_f32();
        let hold_slider = ui.add(egui::Slider::new(&mut hold, 0.0..=5.0)
            .step_by(0.5).suffix(" s").text("Hold newest scan"));
        crate::ui::a11y::record_target(&hold_slider, "Hold newest scan");
        let hold_changed = hold_slider.changed();
        if hold_changed {
            self.settings.playback_hold_ms = (hold * 1000.0).round() as u32;
            self.request_settings_save();
        }
    }

    // The local scan and national mosaic arrive independently. Keep both clocks
    // together and leave a usable mosaic visible during a background refresh.
    fn lean_mrms_status(&mut self, ui: &mut egui::Ui) {
        use crate::render::FieldLayer::Mrms;
        let view = &self.views[self.active];
        if !view.fields_on.contains(&Mrms) || self.radar_only_active() {
            return;
        }
        let health = self.request_health(RequestLane::Field(Mrms)).state();
        let stamp = self.field_state(self.active, Mrms)
            .and_then(|s| s.metadata.as_ref()).map(|(_, stamp)| stamp.valid_time);
        let failed = health == HealthState::Failed;
        let (text, loading, retry) = if self.model_only(self.active) {
            ("MRMS hidden · Forecast only".into(), false, false)
        } else if self.satellite_only(self.active) {
            ("MRMS hidden · Satellite only".into(), false, false)
        } else if let Some(time) = stamp.filter(|_| self.field_aligned(self.active, Mrms)) {
            let clock = crate::timefmt::fmt_clock(time, self.settings.tz_for(view.site.as_deref()), false);
            let age = (Utc::now() - time).num_minutes().max(0);
            let text = if failed {
                format!("MRMS delayed · {clock} · {age} min ago")
            } else if !view.timeline.following {
                format!("MRMS · {clock}")
            } else {
                format!("MRMS · {clock} · {age} min ago")
            };
            (text, false, failed)
        } else if stamp.is_some() && !view.timeline.following {
            ("No MRMS for this scan".into(), false, false)
        } else if health == HealthState::Fetching || (stamp.is_none() && !failed) {
            ("Loading MRMS…".into(), true, false)
        } else if stamp.is_some() {
            ("MRMS out of date".into(), false, true)
        } else {
            ("MRMS unavailable".into(), false, true)
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            ui.spacing_mut().item_spacing.x = 5.0;
            let color = if retry { egui::Color32::from_rgb(255, 211, 129) } else { glacier::accent() };
            if loading {
                ui.add(egui::Spinner::new().size(13.0).color(color));
            } else {
                ui.label(egui::RichText::new(egui_phosphor::regular::STACK_SIMPLE).color(color));
            }
            let label = ui.label(egui::RichText::new(text).size(12.0).color(color));
            if loading {
                crate::ui::a11y::record_target(&label, "Loading MRMS");
            }
            if retry && ui.button("Retry").named("Retry MRMS").clicked() {
                self.fields.entry(Mrms).or_default().last_fetch = None;
                ui.ctx().request_repaint();
            }
        });
    }
}

fn lean_surface() -> egui::Frame {
    egui::Frame::new()
        .fill(glacier::panel())
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(81, 97, 107)))
        .corner_radius(10)
        .inner_margin(6)
}

#[test]
fn workspace_setup_starts_on_a_new_device_and_respects_direct_alerts() {
    assert!(offer_workspace_setup(false, "", false));
    assert!(!offer_workspace_setup(true, "", false));
    assert!(!offer_workspace_setup(false, "?hub=rf27", true));
    assert!(offer_workspace_setup(true, "?archive&tour", false));
    assert!(!offer_workspace_setup(false, "?tour&bulletin=alert", false));
}
