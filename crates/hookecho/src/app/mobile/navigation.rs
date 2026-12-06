//! Phone navigation. Data and actions stay in the shared app; this is its own presentation.

use egui::{vec2, Color32, RichText};
use egui_phosphor::regular as ph;

use super::super::{
    AppWindow, HookEchoApp, MapTool, PaletteAction, PaletteEntry, PanelSection, ViewMode,
};
use crate::ui::a11y::Named as _;

impl HookEchoApp {
    pub(crate) fn mobile_navigation(&mut self, ctx: &egui::Context) {
        let radar_focus = cfg!(target_os = "android") && !self.analyst_open;
        #[cfg(target_os = "android")]
        if let Some(command) = crate::platform::quiet_shelf::take_action() {
            self.quiet_shelf_action(&command, ctx);
        }
        // The keyboard leaves little vertical room; search uses the whole remaining viewport.
        if (self.panel_open && self.sidebar_focus_search)
            || self.settings_window.open
            || self.marker_window.open
            || self.help_hub.open
            || self.tour.open
            || self.site_dialog.is_some()
            || self.forecast_open
        {
            return;
        }
        let site = self.views[self.active]
            .site
            .clone()
            .unwrap_or_else(|| "Choose radar".into());
        let forecast_style = self.views[self.active].basemap.ndfd_layer()
            .filter(|_| !self.views[self.active].show_radar)
            .map(|_| self.views[self.active].basemap);
        let product = forecast_style.map_or(self.views[self.active].moment.short_name(), |style| style.label());
        let (alert_count, _) = self.alert_badge();
        let signal_alert = if radar_focus {
            let (point, reference) = self.priority_reference();
            crate::ui::priority::rows(
                self.active_alert_features(),
                &self.settings.priority_rules,
                point,
                self.priority_time(),
            ).first().and_then(|feature| {
                let alert = feature.alert.as_ref()?;
                let place = if feature.contains(point.0, point.1) {
                    format!("Over {reference}")
                } else {
                    format!("{} from {reference}", crate::geo::fmt_distance(feature.distance_km(point.0, point.1), self.metric(), 0))
                };
                let expiry = alert.expires.map(|time| {
                    match self.active_tz() {
                        Some(zone) => time.with_timezone(&zone).format("%-I:%M %p").to_string(),
                        None => time.format("%-I:%M %p").to_string(),
                    }
                });
                Some((alert.event.clone(), format!("{place}{}", expiry.map_or(String::new(), |time| format!(" · expires {time}")))))
            })
        } else { None };
        let archive = self.archive_bucket().is_some();
        let (freshness, freshness_color) = if archive {
            ("Archive", Color32::from_rgb(111, 194, 255))
        } else {
            crate::ui::layers_panel::health_look(self.radar_health().state())
        };
        let age = self.views[self.active].volume.as_ref().map(|scan| {
            if archive {
                scan.time.format("%b %-d, %Y").to_string()
            } else {
                format!("{}m ago", (chrono::Utc::now() - scan.time).num_minutes().max(0))
            }
        });
        let mut action = None;
        let mut open_alerts = false;
        let mut mode = None;
        let mut product_anchor = None;
        let mut menu_anchor = None;
        let inspector_enabled = self.settings.radar_workspace;
        let inspector_open = inspector_enabled && Self::station_inspector_open(ctx);
        let header = egui::Area::new("mobile_header".into())
            .order(egui::Order::Foreground)
            .fixed_pos(if radar_focus {
                egui::pos2(ctx.content_rect().left() + 10.0, ctx.content_rect().top() + 12.0)
            } else {
                egui::pos2(self.chrome_rect.left() + 10.0, self.chrome_rect.top() + 30.0)
            })
            .show(ctx, |ui| {
                ui.set_width((self.chrome_rect.width() - 20.0).max(200.0));
                if radar_focus {
                    ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                    ui.spacing_mut().interact_size.y = 24.0;
                }
                ui.horizontal(|ui| {
                    let site_label = wxdata::sites::site_by_id(&site).map_or_else(|| site.clone(), |s| format!("{site} · {}", s.city));
                    let radar = ui.add_sized([ui.available_width() - 112.0, 48.0], egui::Button::new(RichText::new(site_label).size(13.0)).wrap())
                        .named("Choose radar station");
                    product_anchor = Some(radar.rect);
                    if radar.clicked() { self.apply_palette(PaletteAction::OpenWindow(AppWindow::Site), ctx); }
                    if ui
                        .add_sized(
                            [48.0, 48.0],
                            egui::Button::new(ph::MAGNIFYING_GLASS)
                                .fill(if radar_focus { Color32::from_rgb(15, 43, 67) } else { ui.visuals().widgets.inactive.bg_fill })
                                .stroke(if radar_focus { egui::Stroke::new(1.0, Color32::from_rgb(75, 117, 150)) } else { ui.visuals().widgets.inactive.bg_stroke })
                                .corner_radius(9.0),
                        )
                        .named("Search places, sites, products, and tools")
                        .clicked()
                    {
                        self.panel_section = PanelSection::Tools;
                        self.show_alert_panel = false;
                        self.panel_open = true;
                        self.sidebar_focus_search = true;
                    }
                    let menu = ui
                        .add_sized(
                            [48.0, 48.0],
                            egui::Button::new(if inspector_enabled || radar_focus { ph::LIST } else { ph::MAP_PIN })
                                .fill(if radar_focus { Color32::from_rgb(15, 43, 67) } else { ui.visuals().widgets.inactive.bg_fill })
                                .stroke(if radar_focus { egui::Stroke::new(1.0, Color32::from_rgb(75, 117, 150)) } else { ui.visuals().widgets.inactive.bg_stroke })
                                .corner_radius(9.0),
                        )
                        .named_toggle(if inspector_enabled {
                            "Open station inspector"
                        } else if radar_focus {
                            "Open map menu"
                        } else {
                            "Custom locations"
                        }, inspector_open);
                    menu_anchor = Some(menu.rect);
                    if menu.clicked() {
                        if inspector_enabled {
                            self.toggle_station_inspector(ctx);
                        } else if radar_focus {
                            #[cfg(target_os = "android")]
                            if crate::platform::quiet_shelf::show(
                                "Tools",
                                &site,
                                product,
                                alert_count as i32,
                            ) {
                                return;
                            }
                            self.panel_section = PanelSection::Tools;
                            self.show_alert_panel = false;
                            self.panel_open = true;
                        } else {
                            action = Some(PaletteAction::OpenWindow(AppWindow::Markers));
                        }
                    }
                });
                if inspector_enabled && (inspector_open || self.map_margin_open()) && self.chrome_rect.height() < 640.0 {
                    return;
                }
                self.radar_identity_controls(ui);
                if radar_focus {
                    ui.horizontal(|ui| {
                        let badge = || egui::Frame::new()
                            .fill(Color32::from_rgb(14, 38, 60))
                            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(78, 137, 179)))
                            .corner_radius(12.0)
                            .inner_margin(egui::Margin::symmetric(6, 2));
                        badge().show(ui, |ui| {
                            ui.label(RichText::new(if forecast_style.is_some() {
                                format!("● {site} · Forecast")
                            } else { format!("● {site} · {freshness}") })
                                .size(10.0).color(if forecast_style.is_some() { Color32::from_rgb(111, 194, 255) } else { freshness_color }).strong());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            badge().show(ui, |ui| {
                                ui.label(RichText::new(if forecast_style.is_some() {
                                    "NOAA/NWS · valid time below".to_owned()
                                } else { format!("{product} · {}", age.clone().unwrap_or_else(|| "waiting".to_owned())) }).size(10.0));
                            });
                        });
                    });
                } else {
                    if forecast_style.is_some() {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(14, 38, 60))
                            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(78, 137, 179)))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.colored_label(Color32::from_rgb(111, 194, 255),
                                    "● NOAA/NWS forecast · valid time below");
                            });
                    } else {
                        ui.colored_label(freshness_color, match age {
                            Some(ref age) => format!("● {freshness} · scan {age}"),
                            None => format!("● {freshness} · waiting for scan"),
                        });
                    }
                }
                if self.analyst_open {
                    ui.label(format!("Editing {} · {} | Maps {} · Times {}", crate::products::name(self.views[self.active].moment, self.views[self.active].srv), site, if self.link_cameras { "linked" } else { "independent" }, if self.link_times { "linked" } else { "independent" }));
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized([108.0, 48.0], egui::Button::new("← Radar"))
                            .named("Back to Radar view")
                            .clicked()
                        {
                            mode = Some(ViewMode::Radar);
                        }
                        egui::ScrollArea::horizontal().show(ui, |ui| {
                            for i in 0..self.views.len() {
                                if ui
                                    .add_sized(
                                        [156.0, 48.0],
                                        egui::Button::new(self.pane_identity(i))
                                            .selected(i == self.active),
                                    )
                                    .named(&format!("Show {}", self.pane_identity(i)))
                                    .clicked()
                                {
                                    self.active = i;
                                }
                            }
                        });
                    });
                }
            });
        self.mobile_occlusion.push(header.response.rect);
        crate::ui::drawer::avoid_toolbar(ctx, header.response.rect);
        self.tour_anchors.product = product_anchor;
        self.tour_anchors.menu = menu_anchor;

        let station_sheet = inspector_enabled && (Self::station_inspector_open(ctx) || self.map_margin_open());
        if radar_focus
            && !station_sheet
            && !self.panel_open
            && !crate::platform::quiet_shelf_open()
            && (alert_count > 0 || signal_alert.is_some())
        {
            let beacon = egui::Area::new("mobile_signal_alert".into())
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(
                    self.chrome_rect.left() + 10.0,
                    self.chrome_rect.bottom() - 210.0,
                ))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(14, 38, 60))
                        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(102, 152, 190)))
                        .corner_radius(10.0)
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.set_width(self.chrome_rect.width() - 36.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.colored_label(Color32::from_rgb(255, 171, 140),
                                        RichText::new(format!("{} {}", ph::WARNING,
                                            signal_alert.as_ref().map_or_else(|| format!("{alert_count} nearby alerts"), |(event, _)| event.clone())))
                                            .size(14.0).strong());
                                    if let Some((_, detail)) = &signal_alert {
                                        ui.label(RichText::new(detail).size(10.0).color(Color32::from_rgb(169, 193, 210)));
                                    }
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        open_alerts = ui
                                            .small_button("View")
                                            .named("View nearby alerts")
                                            .clicked();
                                    },
                                );
                            });
                        });
                });
            self.mobile_occlusion.push(beacon.response.rect);
        }

        if !station_sheet && (radar_focus || !cfg!(target_os = "android") || self.analyst_open) {
            let bottom = self.chrome_rect.bottom() - 4.0;
            let destinations = egui::Area::new("mobile_destinations".into())
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(self.chrome_rect.left() + if radar_focus { 8.0 } else { 0.0 }, bottom - if radar_focus { 38.0 } else { 68.0 }))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(if radar_focus { Color32::TRANSPARENT } else { Color32::from_rgb(22, 28, 36) })
                        .stroke(if radar_focus { egui::Stroke::NONE } else { egui::Stroke::new(1.0, Color32::from_rgb(53, 66, 80)) })
                        .show(ui, |ui| {
                            ui.set_width(self.chrome_rect.width() - if radar_focus { 16.0 } else { 0.0 });
                            ui.horizontal(|ui| {
                                if radar_focus { ui.spacing_mut().item_spacing.x = 4.0; }
                                if radar_focus { ui.spacing_mut().interact_size.y = 30.0; }
                                let (count, _) = self.alert_badge();
                                let destinations = if radar_focus {
                                    [
                                        (
                                            "Radar".to_string(),
                                            ph::RADIO_BUTTON,
                                            PanelSection::Radar,
                                        ),
                                        (
                                            "Forecast".to_string(),
                                            ph::CROSSHAIR,
                                            PanelSection::Tools,
                                        ),
                                        (format!("Alerts {count}"), ph::BELL, PanelSection::Alerts),
                                        ("Places".to_string(), ph::MAP_PIN, PanelSection::Tools),
                                    ]
                                } else {
                                    [
                                        (
                                            "Radar".to_string(),
                                            ph::RADIO_BUTTON,
                                            PanelSection::Radar,
                                        ),
                                        ("Layers".to_string(), ph::STACK, PanelSection::Overlays),
                                        (format!("Alerts {count}"), ph::BELL, PanelSection::Alerts),
                                        ("Tools".to_string(), ph::WRENCH, PanelSection::Tools),
                                    ]
                                };
                                for (label, icon, section) in destinations {
                                    let selected = if radar_focus {
                                        label == "Radar"
                                            && !self.panel_open
                                            && self.tool != MapTool::Forecast
                                            || label == "Forecast" && self.tool == MapTool::Forecast
                                    } else {
                                        self.panel_open
                                            && self.panel_section == section
                                            && !self.sidebar_focus_search
                                    };
                                    let button = egui::Button::new(
                                        RichText::new(if radar_focus { label.clone() } else { format!("{icon}\n{label}") }).size(if radar_focus { 11.0 } else { 14.0 }).color(
                                            if selected {
                                                if radar_focus { Color32::from_rgb(7, 26, 41) } else { Color32::WHITE }
                                            } else {
                                                Color32::from_gray(205)
                                            },
                                        ),
                                    )
                                    .selected(!radar_focus && selected)
                                    .fill(if radar_focus && selected {
                                        Color32::from_rgb(106, 188, 249)
                                    } else if radar_focus {
                                        Color32::from_rgb(21, 48, 70)
                                    } else {
                                        Color32::from_rgb(40, 49, 58)
                                    })
                                    .stroke(if radar_focus { egui::Stroke::new(1.0, Color32::from_rgb(75, 117, 150)) } else { egui::Stroke::NONE })
                                    .corner_radius(8.0)
                                    .min_size(vec2((self.chrome_rect.width() - if radar_focus { 42.0 } else { 28.0 }) / 4.0, if radar_focus { 34.0 } else { 56.0 }));
                                    let name = match section {
                                        PanelSection::Radar => "Radar controls",
                                        PanelSection::Overlays => "Layers",
                                        PanelSection::Alerts => "Alerts",
                                        PanelSection::Tools => "Tools",
                                    };
                                    if ui.add(button).named(name).clicked() {
                                        if inspector_enabled && section == PanelSection::Alerts {
                                            open_alerts = true;
                                        } else if radar_focus && label == "Forecast" {
                                            action = Some(PaletteAction::Tool(MapTool::Forecast));
                                        } else if radar_focus && label == "Places" {
                                            action =
                                                Some(PaletteAction::OpenWindow(AppWindow::Markers));
                                        } else if radar_focus && section == PanelSection::Radar {
                                            #[cfg(target_os = "android")]
                                            if crate::platform::quiet_shelf::show(
                                                "Radar",
                                                &site,
                                                product,
                                                count as i32,
                                            ) {
                                                return;
                                            }
                                            self.panel_section = section;
                                            self.panel_open = true;
                                        } else if radar_focus && section == PanelSection::Alerts {
                                            #[cfg(target_os = "android")]
                                            if crate::platform::quiet_shelf::show(
                                                "Alerts",
                                                &site,
                                                product,
                                                count as i32,
                                            ) {
                                                return;
                                            }
                                            self.panel_section = section;
                                            self.show_alert_panel = true;
                                            self.panel_open = true;
                                        } else if selected {
                                            self.panel_open = false;
                                        } else {
                                            self.panel_section = section;
                                            self.show_alert_panel = section == PanelSection::Alerts;
                                            self.panel_open = true;
                                            self.sidebar_focus_search = false;
                                            ctx.data_mut(|data| {
                                                data.remove::<Option<&'static str>>(egui::Id::new(
                                                    "panel_settings_page",
                                                ))
                                            });
                                        }
                                    }
                                }
                            });
                        });
                });
            self.mobile_occlusion.push(destinations.response.rect);
            self.tour_anchors.menu = Some(destinations.response.rect);
        }
        if open_alerts && inspector_enabled {
            self.open_station_alerts();
        } else if open_alerts {
            #[cfg(target_os = "android")]
            if crate::platform::quiet_shelf::show("Alerts", &site, product, alert_count as i32) {
                return;
            }
            self.panel_section = PanelSection::Alerts;
            self.show_alert_panel = true;
            self.panel_open = true;
        }
        if let Some(action) = action {
            self.apply_palette(action, ctx);
        }
        if let Some(mode) = mode {
            self.switch_mode(mode, ctx);
        }
        if inspector_enabled {
            self.station_inspector(ctx);
        }
    }

    #[cfg(target_os = "android")]
    fn quiet_shelf_action(&mut self, command: &str, ctx: &egui::Context) {
        match command {
            "radar" | "layers" | "alerts" => {
                self.panel_section = match command {
                    "layers" => PanelSection::Overlays,
                    "alerts" => PanelSection::Alerts,
                    _ => PanelSection::Radar,
                };
                self.show_alert_panel = command == "alerts";
                self.sidebar_focus_search = false;
                self.panel_open = true;
            }
            "markers" => self.apply_palette(PaletteAction::OpenWindow(AppWindow::Markers), ctx),
            "forecast" => self.apply_palette(PaletteAction::Tool(MapTool::Forecast), ctx),
            "box_zoom" => self.apply_palette(PaletteAction::Tool(MapTool::BoxZoom), ctx),
            "storms" => self.apply_palette(PaletteAction::OpenWindow(AppWindow::StormTable), ctx),
            "settings" => self.apply_palette(PaletteAction::OpenWindow(AppWindow::Settings), ctx),
            "help" => self.apply_palette(PaletteAction::OpenWindow(AppWindow::Help), ctx),
            "alert_rules" => {
                self.apply_palette(PaletteAction::OpenWindow(AppWindow::AlertRules), ctx)
            }
            "sensors" => self.show_sensors = true,
            "analyst" => self.switch_mode(ViewMode::Analyst, ctx),
            _ => log::warn!("unknown Quiet Shelf action: {command}"),
        }
    }

    pub(crate) fn mobile_more(
        &mut self,
        ui: &mut egui::Ui,
        entries: &[PaletteEntry],
    ) -> Option<PaletteAction> {
        let mut action = None;
        ui.spacing_mut().interact_size.y = 48.0;
        let box_zoom = self.tool == MapTool::BoxZoom;
        if ui
            .add_sized([ui.available_width(), 48.0], egui::Button::new("Zoom to area").selected(box_zoom))
            .named_toggle("Zoom to area", box_zoom)
            .clicked()
        {
            return Some(PaletteAction::Tool(MapTool::BoxZoom));
        }
        if ui
            .button(if self.analyst_open {
                "Analyst layout and presets"
            } else {
                "Open Analyst Workstation"
            })
            .clicked()
        {
            if !self.analyst_open {
                self.switch_mode(ViewMode::Analyst, ui.ctx());
            }
            self.panel_open = true;
            self.panel_section = PanelSection::Tools;
        }
        if self.analyst_open {
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["Tornado", "Hail", "Mesoscale", "Forecast"]
                    .iter()
                    .enumerate()
                {
                    if ui.button(*label).clicked() {
                        action = Some(PaletteAction::ApplyAnalystPreset(i as u8));
                    }
                }
            });
            ui.horizontal(|ui| {
                for n in [1, 2, 4] {
                    if ui
                        .selectable_label(self.views.len() == n, format!("{n} panes"))
                        .clicked()
                    {
                        self.set_pane_count(n);
                    }
                }
            });
            ui.checkbox(&mut self.link_cameras, "Link maps");
            ui.checkbox(&mut self.link_times, "Link time");
            ui.checkbox(&mut self.analyst_inspector_open, "Inspector");
        }
        ui.separator();
        for (label, window) in [
            ("Custom locations", AppWindow::Markers),
            ("Settings", AppWindow::Settings),
            ("Help", AppWindow::Help),
            ("Walkthrough", AppWindow::Tour),
        ] {
            if ui
                .add_sized([ui.available_width(), 48.0], egui::Button::new(label))
                .clicked()
            {
                action = Some(PaletteAction::OpenWindow(window));
            }
        }
        if ui
            .add_sized(
                [ui.available_width(), 48.0],
                egui::Button::new("Hide controls for full map"),
            )
            .clicked()
        {
            self.mobile_chrome_hidden = true;
            self.panel_open = false;
        }
        ui.separator();
        ui.label("Workspaces");
        if let Some(picked) = crate::ui::layers_panel::workspace_shortcuts(ui, entries) {
            action = Some(picked);
        }
        action
    }
}
