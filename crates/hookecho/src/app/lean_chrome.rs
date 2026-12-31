use super::*;
use crate::theme::glacier;
use crate::ui::a11y::Named as _;

pub(super) mod colors;
pub(super) mod voice;
pub(super) mod arrange;
mod controls;
pub(super) mod layout;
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
#[cfg(target_arch = "wasm32")]
pub(super) mod react;
pub(super) mod library;
mod phone;
mod touch;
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
            view.basemap = self.settings.colorway.basemap();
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
        #[cfg(target_arch = "wasm32")]
        let flex = !phone && self.web_controls() && react::wants_scan();
        #[cfg(target_arch = "wasm32")]
        if !flex && self.web_controls() && (phone || root.available_width() < 820. || ctx.content_rect().height() < 400.) {
            react::frame(self.settings.radar_layout.active.as_deref().unwrap_or(""),
                root.available_width(), ctx.content_rect().height(), ctx.pixels_per_point());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let flex = false;
        // Midnight reserves map space for the warning margin. FlexLayout
        // supplies a separate region once the ribbon has begun its frame.
        if !flex {
            self.alert_margin(root);
        }
        if flex {
            self.instrument_plan = None;
        } else {
            self.prepare_layout(ctx, root.available_rect_before_wrap());
        }
        let template = self.desktop_template(root);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.voice.in_header = template.is_some();
        }
        if !phone && self.monitor.is_none() {
            self.interface_chrome(root, template);
        }
        if flex {
            self.alert_margin(root);
        }
        if !phone && self.monitor.is_none() && !self.comparing_forecast() && !self.settings.layout.experience() {
            self.preset_panels(root);
        }
        // FlexLayout supplies a slot inside its existing header. On the full
        // desktop reserve a row beneath the ribbon, outside the map hit area.
        #[cfg(target_arch = "wasm32")]
        let national_bar = !flex && !phone && self.web_controls() && self.lean_national_active()
            && !self.analyst_open && self.monitor.is_none() && !self.drawer.is_open()
            && !self.forecast_tools.open && !self.map_margin_open() && !self.weather_layers.open
            && !self.map_tools_active() && !self.forecast_briefing.open
            && ctx.data(|d| d.get_temp::<ControlsPage>(egui::Id::new("lightweight_controls_drawer"))).is_none()
            && root.available_width() >= 560. && root.available_height() >= 350.
            && self.national_host(ctx, root.available_rect_before_wrap()).is_none()
            && react::national_ready();
        #[cfg(target_arch = "wasm32")]
        if national_bar {
            egui::Panel::top("National toolbar")
                .exact_size(46.)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
                .show(root, |_| {});
        }
        if let Some(template) = template {
            self.template_panels(root, template);
        }
        let map = root.available_rect_before_wrap();
        self.chrome_rect = map;
        self.update_map_tools(ctx);
        #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
        {
            let id = egui::Id::new("draw_volume");
            if self.tool != MapTool::BoxZoom {
                ctx.data_mut(|d| d.remove::<bool>(id));
            } else if ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
                let help = egui::Area::new(id.with("help")).order(egui::Order::Foreground)
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0., 150.)).show(ctx, |ui| {
                        lean_surface().show(ui, |ui| {
                            glacier::apply(ui);
                            ui.horizontal(|ui| {
                                ui.label("Drag a 3D area · 4–80 km");
                                if ui.button("Cancel").clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    self.tool = MapTool::Interrogate;
                                    self.box_zoom = None;
                                    ctx.data_mut(|d| d.remove::<bool>(id));
                                }
                            });
                        });
                    });
                self.mobile_occlusion.push(help.response.rect);
            }
        }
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
        let mut entering = ctx.data_mut(|data| data.remove_temp::<bool>(focus_id).unwrap_or(false));
        let mut opened_from_library = None;
        let restore = ctx.data_mut(|data| data.remove_temp::<Option<ControlsPage>>(id.with("restore"))).flatten().or(previous);
        if !phone && !self.embed {
            self.take_library_action(ctx, &mut page);
            // A direct link already knows its target tab. Initialize the drawer now,
            // before applying that tab, so next frame's focus cannot reset it.
            if page != previous && page.is_some() {
                entering = true;
                opened_from_library = page;
            }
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
        self.show_instruments(ctx, &mut page);
        let bar = if template.is_some() || (flex && !national && !self.comparing_forecast() && !self.worldwide_view()) {
            egui::Rect::from_min_size(map.left_bottom(), egui::vec2(map.width(),0.))
        } else if self.detached(layout::Part::Playback) {
            // Keep drawer geometry independent of a floating transport.
            egui::Rect::from_min_size(map.left_bottom() - egui::vec2(0.,68.), egui::vec2(map.width(),56.))
        } else if phone {
            self.phone_chrome(ctx, root, map, &mut page)
        } else {
            egui::Area::new(egui::Id::new("lightweight_toolbar"))
            .order(egui::Order::Middle)
            .constrain_to(map)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
            .show(ctx, |ui| self.lean_toolbar(ui, map.width(), &mut page, restore)).response.rect
        };
        if !phone && !self.embed && self.edit_toolbar(ctx, template) {
            page = None;
        }
        if !self.detached(layout::Part::Playback) { self.mobile_occlusion.push(bar); }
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
            let prefs = self.touch_prefs(ctx);
            let field_side = field && map.width() >= 720. && prefs.field_side != 3;
            if field && (previous != page || entering) { self.begin_compass(); }
            if field {
                if let Some(tab) = ctx.data_mut(|d| d.remove_temp::<field::compass::Tab>(id.with("field tab"))) {
                    self.compass.tab = tab;
                }
            }
            let picker = matches!(current, ControlsPage::MapColors { .. });
            // Leave the storm in the center visible while comparing styles.
            let beside = picker && map.width() >= 980.0;
            let frame = national::surface().inner_margin(glacier::PANEL_PADDING);
            let padding = frame.total_margin().sum();
            let width = (map.width() - padding.x - 2. * glacier::GAP).clamp(1., if field { [312., 272., 400.][prefs.field_size as usize] } else { 440. });
            let offset_x = if field_side {
                let edge = (map.width() - width - padding.x) * 0.5 - 10.;
                if prefs.field_side == 2 { edge } else { -edge }
            } else if beside { (map.width() - width - padding.x) * 0.5 - 12. } else { 0. };
            let bottom = bar.top() - glacier::GAP;
            // Leave the station and warning buttons exposed when there is room.
            let available = bottom - map.top();
            let reserve = if field && !field_side { (available * [0.36, 0.55, 0.14][prefs.field_size as usize]).min((available - 250.).max(4.)) }
                else if field_side && available > 460. { 94. }
                // FlexLayout puts the picker in its own column, clear of the map buttons.
                else if (picker && flex) || available < 560. { glacier::GAP }
                // Phone sheets can use the scale's space. Allow an extra line
                // for the station clock where the radar level wraps.
                else if map.width() < 380. && !national && !self.analyst_open { 118. }
                else if map.width() < 480. { 98. }
                else if !beside && !national && !self.analyst_open && self.rain_map() { 174. }
                else { 98. };
            let height = available - padding.y - reserve;
            let slot = arrange::native_slot(ctx, if field {"Compass"} else if picker {"Colors"} else {"Controls"});
            let width=slot.map_or(width, |r|r.width()-padding.x);
            let height=slot.map_or(height, |r|r.height()-padding.y);
            let drawer = egui::Area::new(id)
                .order(egui::Order::Foreground)
                .constrain_to(slot.unwrap_or(map))
                .anchor(if slot.is_some(){egui::Align2::LEFT_TOP}else{egui::Align2::CENTER_BOTTOM},
                    if slot.is_some(){egui::Vec2::ZERO}else{egui::vec2(offset_x, bottom - map.bottom())})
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
                                if field && ui.add(glacier::header_button(ph::SLIDERS_HORIZONTAL)).named("Arrange Compass tools").clicked() {
                                    self.edit_touch(ctx, true);
                                }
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
            if !beside && slot.is_none() { controls_top = Some(drawer.response.rect.top()); }
            #[cfg(target_arch = "wasm32")]
            let bounds = arrange::panel(ctx, if field { "Compass panel" } else if picker { "Colors panel" } else { "Controls panel" }, &drawer.response);
            #[cfg(not(target_arch = "wasm32"))]
            let bounds = drawer.response.rect;
            self.mobile_occlusion.push(bounds);
        }
        if page != previous {
            ctx.data_mut(|data| {
                if let Some(page) = page {
                    data.insert_temp(id, page);
                    if opened_from_library != Some(page) { data.insert_temp(focus_id, true); }
                } else {
                    data.remove::<ControlsPage>(id);
                }
            });
            ctx.request_repaint();
        }

        if !self.embed { self.touch_editor(ctx); }
        if phone {
            if page.is_none() { self.lean_perspective(ctx, map, bar, template); }
            self.lean_warning_details(ctx);
            return;
        }
        self.analysis_charts(ctx, map, page.is_none());
        // The toolbar can switch workspaces in this same frame.
        if self.analysis_grid() {
            self.analysis_top_bar(root, map, bar);
            if page.is_none() { self.lean_perspective(ctx, map, bar, template); }
            self.lean_warning_details(ctx);
            return;
        }
        let national = self.lean_national_active();
        let docked = self.inset_active();
        let modern = self.settings.layout.experience() && !national && !self.embed;
        let inset = if modern || national { 12.0 } else { 32.0 };
        let alerts_rect = if modern || flex { egui::Rect::from_min_size(map.right_top(), egui::Vec2::ZERO) } else {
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
        if !flex && !short_drawer && (page.is_none() || (wide && map.height() >= 720.0)) {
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
                    let c = self.studio_ink();
                    lean_surface().fill(c.surface).stroke(egui::Stroke::new(1., c.border))
                        .show(ui, |ui| self.lean_projection(ui));
                });
            #[cfg(target_arch = "wasm32")]
            let bounds = arrange::panel(ctx, "2D / 3D", &projection.response);
            #[cfg(not(target_arch = "wasm32"))]
            let bounds = projection.response.rect;
            self.mobile_occlusion.push(bounds);
            if !wide {
                crate::ui::drawer::avoid_toolbar(ctx, bounds);
            }
        }
        // The drawer uses the same left edge as the station card. Keep its
        // navigation and the drawing canvas clear even during a feed outage.
        let clock_only = drawer_open || (self.map_tools_active() && map.width() < 600.);
        let covered = short_drawer || controls_top.is_some_and(|y| y - map.top() < 90.);
        #[cfg(target_arch = "wasm32")]
        let web_national = national && self.web_controls() && !phone && !self.analyst_open
            && !covered && !drawer_open && page.is_none() && !self.weather_layers.open
            && !self.map_margin_open() && !self.map_tools_active() && !self.forecast_briefing.open
            && (national_bar || (map.width() >= 560. && map.height() >= 350.
                && (flex || self.national_host(ctx, map).is_some())))
            && self.react_national(ctx, map);
        #[cfg(target_arch = "wasm32")]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("national react"), web_national));
        #[cfg(not(target_arch = "wasm32"))]
        let web_national = false;
        let national_docked = national && template.is_some() && ctx.data(|d| d.get_temp::<bool>(egui::Id::new("desktop national in dock")).unwrap_or(false));
        if !self.analyst_open && !covered && !web_national && !national_docked {
            let status_y = if stacked { alerts_rect.bottom() - map.top() + glacier::GAP } else { inset };
            let host = national.then(|| self.national_host(ctx, map)).flatten();
            let status = egui::Area::new(egui::Id::new("lightweight_status"))
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::LEFT_TOP, host.map_or(egui::vec2(12.0, status_y), |r| r.min - map.min))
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
                                if template.is_some() && !interfaces::desktop::scale_visible(ctx) && !clock_only && controls_top.is_none() {
                                    let (_, r) = ui.allocate_space(egui::vec2(station::INSET_WIDTH, 52.));
                                    self.product_legend(ui, r);
                                } else if !flex && self.shortcuts_folded(ctx) && !self.detached(layout::Part::Station) {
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
        if !flex && modern && page.is_none() && !self.weather_layers.open && !self.drawer.is_open() && !self.map_tools_active() && !self.forecast_tools.open {
            self.interface_map_controls(ctx, map, bar);
            if docked && template.is_none() { self.edge_scale(ctx, map, bar); }
        }
        if page.is_none() { self.lean_perspective(ctx, map, bar, template); }
        self.lean_warning_details(ctx);

    }

    fn lean_projection(&mut self, ui: &mut egui::Ui) {
        let tilted = self.views[self.active].camera.pitch_deg > 0.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for (raised, label, name) in [(false, "2D", "2D map"), (true, "3D", "3D map")] {
                let active = raised == tilted;
                let hint = match (raised, tilted) {
                    (false, _) => "Face north in 2D · Right-drag left or right to rotate the map",
                    (true, true) => "Show or hide 3D controls",
                    (true, false) => "Explore storm volume and map tilt",
                };
                if analysis::projection_segment(ui, active, label)
                    .named_toggle_hint(name, active, hint)
                    .clicked()
                {
                    self.set_projection(ui.ctx(), raised);
                }
            }
        });
    }

    fn set_projection(&mut self, ctx: &egui::Context, raised: bool) {
        let tilted = self.views[self.active].camera.pitch_deg > 0.;
        #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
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
            #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
            if !tilted && !analysis {
                if let Some((site, lon, lat)) = self.volume_focus() {
                    if let Some(object) = self.volume_object() {
                        crate::storm_volume::open(&self.views[self.active], site, lon, lat, object, false, 0.);
                    }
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
                if !self.analyst_open || self.phone_base_pair() {
                    self.lean_radar_source_control(ui);
                    ui.add_space(3.0);
                    ui.separator();
                    ui.add_space(3.0);
                }
                self.lean_tilt_controls(ui);
                if let Some(m) = &self.views[self.active].motion_origin {
                    let reset = ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{} motion · {:.0}° toward · {:.0} kt · {} UTC",
                            m.source, m.direction, m.speed, m.observed.format("%H:%M")));
                        ui.button("Reset motion").named("Reset storm motion").clicked()
                    }).inner;
                    if reset {
                        let (site, observed) = (m.site.clone(), m.observed);
                        for view in &mut self.views {
                            if view.motion_origin.as_ref().is_some_and(|o| o.site == site && o.observed == observed) {
                                view.clear_storm_motion();
                            }
                        }
                    }
                }
                self.radar_comparison_status(ui, 34.);
                let (x, y) = self.views[self.active].camera.center;
                let (lon, lat) = crate::render::mercator::world_to_lonlat(x.rem_euclid(1.), y);
                if let Some(action) = ui.collapsing("Compare radars at map center", |ui| {
                    self.storm_neighbor_ui(ui, self.active, [lon, lat])
                }).body_returned.flatten() {
                    self.apply_storm_neighbor(action, ctx);
                }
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
