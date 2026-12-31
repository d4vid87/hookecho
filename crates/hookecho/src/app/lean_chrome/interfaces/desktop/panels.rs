//! Desktop tabs reuse the same station state, warning feed and tool registry as
//! the floating controls. Keep selection and scrolling local to each dock.
use super::*;

fn action(ui: &mut Ui, name: &str) -> bool {
    ui.add(egui::Button::new(name).min_size(vec2(0., 30.)))
        .clicked()
}

fn shortcut(ui: &mut Ui, k: Tool) {
    let (icon, word) = k.studio_label();
    if action(ui, &format!("{icon}  {word}")) {
        queue_shortcut(ui.ctx(), k);
    }
}

impl HookEchoApp {
    pub(super) fn panel_body(&mut self, ui: &mut Ui, tab: Tab) {
        let r = ui.max_rect();
        let width = r.width();
        let row = Rect::from_center_size(r.center(), vec2(width, r.height().min(62.)));
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        ui.spacing_mut().interact_size.y = 28.;
        match tab {
            Tab::Map => unreachable!("map is rendered by the main viewport"),
            Tab::Playback => self.dock_player(ui, row),
            Tab::History => {
                let player = row.with_min_y(r.bottom() - 54.).with_max_y(r.bottom());
                self.dock_player(ui, player);
                if r.height() > 175. {
                    let mut chart =
                        child_ui(ui, r.with_max_y(player.top() - 4.), ui.id().with("history"));
                    self.pulse_panel(self.active, &mut chart, true);
                } else {
                    let stamp = self.scan_readout(false);
                    label(
                        ui,
                        r.with_max_y(player.top()),
                        &format!(
                            "{}   ·   {}   ·   {}",
                            stamp.displayed, stamp.clock, stamp.state
                        ),
                        14.,
                        active().text,
                    );
                }
            }
            Tab::Products if width >= 460. => self.shelf_products(ui, row),
            Tab::Views => self.studio_views(ui, row),
            Tab::Tools if width >= 460. => self.studio_ribbon(ui, row, false),
            Tab::Scale => self.product_legend(ui, row),
            Tab::Station if width >= station::INSET_WIDTH => self.inset_station(
                ui,
                Rect::from_center_size(row.center(), vec2(station::INSET_WIDTH, row.height())),
            ),
            Tab::Warnings => self.warning_strip(ui),
            Tab::Bulletin => self.dispatch_panel(ui, true),
            Tab::Charts => self.dock_charts(ui),
            Tab::Events => {
                egui::ScrollArea::vertical().show(ui, |ui| self.event_library(ui));
            }
            Tab::Compare => {
                let w = width.min(370.);
                self.studio_views(ui, row.with_max_x(row.left() + w));
                let mut extra = child_ui(
                    ui,
                    row.with_min_x(row.left() + w + 8.),
                    ui.id().with("links"),
                );
                extra.horizontal_wrapped(|ui| {
                    self.dock_overlay(ui, "Link maps", Overlay::LinkCameras);
                    self.dock_overlay(ui, "Link times", Overlay::LinkTimes);
                    self.dock_overlay(ui, "Same scan", Overlay::LockSourceFrame);
                    self.dock_pin(ui);
                });
            }
            _ => {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.scrolling_panel(ui, tab, r));
            }
        }
    }

    fn scrolling_panel(&mut self, ui: &mut Ui, tab: Tab, r: Rect) {
        match tab {
            Tab::Products => self.shelf_products(ui, r),
            Tab::Tools => {
                let page =
                    ui.data(|d| d.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer")));
                let mut tools = self.settings.toolbar.pins.clone();
                for k in Tool::PINNABLE {
                    if !tools.contains(&k) {
                        tools.push(k);
                    }
                }
                for tool in tools {
                    let (_, cell) = ui.allocate_space(vec2(ui.available_width(), 36.));
                    self.studio_tool(ui, cell, tool, true, page);
                }
                self.dock_action(ui, "tool.Broadcast", "Broadcast");
            }
            Tab::Station => {
                let info = self.scan_readout(false);
                let station = egui::Button::new(format!(
                    "{}  {}     {}",
                    info.displayed,
                    ph::CARET_DOWN,
                    info.clock
                ))
                .min_size(vec2(ui.available_width(), 34.));
                if ui
                    .add(station)
                    .named_hint("Choose radar station", &info.hint)
                    .clicked()
                {
                    self.site_dialog = Some(Default::default());
                }
                let (_, warnings) = ui.allocate_space(vec2(ui.available_width(), 40.));
                ui.data_mut(|d| d.insert_temp(Id::new(STATION), true));
                self.header_warnings(ui, warnings, false);
                self.station_detail(ui);
                let v = &self.views[self.active];
                let filter = v.active_threshold().map_or_else(
                    || "Map & colors".to_owned(),
                    |n| format!("Filter   {n} {}", v.moment.units()),
                );
                if action(ui, &filter) {
                    open_colors(ui.ctx(), v.moment);
                }
            }
            Tab::Colors => {
                shortcut(ui, Tool::Colors);
                ui.add(
                    egui::Slider::new(&mut self.views[self.active].appearance.opacity, 0.0..=1.0)
                        .text("Opacity"),
                );
                let (_, scale) = ui.allocate_space(vec2(ui.available_width(), 58.));
                self.product_legend(ui, scale);
            }
            Tab::Reports => {
                ui.horizontal_wrapped(|ui| {
                    self.dock_overlay(ui, "Storm reports", Overlay::StormReports);
                    self.dock_action(ui, "menu.trends", "Storm trends");
                    shortcut(ui, Tool::Spc);
                });
            }
            Tab::Places | Tab::Pin => {
                let ([lon, lat], point) = self.forecast_target();
                ui.strong(format!("{point}   {lat:.3}°, {lon:.3}°"));
                ui.label(self.analysis_reading(self.active, [lon, lat]));
                ui.horizontal_wrapped(|ui| {
                    self.dock_pin(ui);
                    if action(ui, "Locate") {
                        library::queue(ui.ctx(), library::Action::Locate);
                    }
                    shortcut(ui, Tool::Places);
                });
                if tab == Tab::Places {
                    let mut go = None;
                    for place in &self.settings.markers {
                        if action(ui, &place.name) {
                            go = Some(place.id.clone());
                        }
                    }
                    if let Some(id) = go {
                        self.show_saved_place(id, ui.ctx());
                    }
                }
            }
            Tab::Layers => {
                ui.horizontal_wrapped(|ui| {
                    shortcut(ui, Tool::Layers);
                    self.dock_action(ui, "menu.browse", "Add layer");
                    self.dock_action(ui, "menu.active", "Active layers");
                });
                ui.separator();
                for (label, layer) in [
                    ("Warnings", Overlay::Alerts),
                    ("Radar sites", Overlay::RadarSites),
                    ("Storm reports", Overlay::StormReports),
                    ("Range rings", Overlay::RangeRings),
                ] {
                    self.dock_overlay(ui, label, layer);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for (id, label) in [
                        ("Storm", "Storms"),
                        ("Obs", "Observations"),
                        ("Sat", "Satellite"),
                        ("Tropical", "Tropical"),
                        ("Cameras", "Cameras"),
                        ("Models", "Models"),
                    ] {
                        self.dock_action(ui, &format!("layers.{id}"), label);
                    }
                    shortcut(ui, Tool::Colors);
                });
            }
            Tab::FieldTools => {
                ui.horizontal_wrapped(|ui| {
                    shortcut(ui, Tool::Field);
                    self.dock_action(ui, "draw.Measure", "Measure");
                    self.dock_action(ui, "draw.Storm track", "Storm track");
                    self.dock_action(ui, "field.Route", "Route");
                    self.dock_action(ui, "field.Offline", "Offline");
                    shortcut(ui, Tool::MapTools);
                });
            }
            Tab::Structure => {
                self.station_detail(ui);
                ui.horizontal_wrapped(|ui| {
                    for (label, raised) in [("2D", false), ("3D", true)] {
                        if ui
                            .selectable_label(
                                (self.views[self.active].camera.pitch_deg > 0.) == raised,
                                label,
                            )
                            .clicked()
                        {
                            self.set_projection(ui.ctx(), raised);
                        }
                    }
                    self.dock_action(ui, "draw.Identify", "Inspect returns");
                    self.dock_pin(ui);
                });
                ui.label("Open Charts for a profile, history or vertical section.");
                if action(ui, "Storm volume") {
                    self.build_volume3d();
                }
                if action(ui, "Open scene in browser ↗") {
                    match self
                        .shared_scene(self.current_scene_time_mode())
                        .and_then(|scene| scene.encode())
                    {
                        Ok(token) => ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                            "https://app.hookecho.io/?dock=volume#scene={token}"
                        ))),
                        Err(error) => self.toast(ToastKind::Error, error.to_string()),
                    }
                }
            }
            Tab::Forecast => {
                ui.label(
                    "Current forecasts use the pin or map center, independent of replay time.",
                );
                ui.horizontal_wrapped(|ui| {
                    self.dock_action(ui, "menu.lab", "Compare models");
                    self.dock_action(ui, "menu.local", "Local forecast");
                    shortcut(ui, Tool::Forecast);
                });
            }
            Tab::ModelTime => {
                ui.horizontal_wrapped(|ui| {
                    self.dock_action(ui, "layers.Models", "Model and forecast hour");
                    if action(ui, "National") {
                        self.select_studio_view(ui.ctx(), 0, false);
                    }
                    self.dock_action(ui, "menu.briefing", "Forecast briefing");
                });
            }
            _ => unreachable!(),
        }
    }

    fn dock_pin(&mut self, ui: &mut Ui) {
        if ui
            .selectable_label(self.analysis_pick, "Pin reading")
            .clicked()
        {
            self.analysis_pick = !self.analysis_pick;
            self.tool = MapTool::Interrogate;
        }
        if self.analysis_pin.is_some() && action(ui, "Clear pin") {
            self.analysis_pin = None;
        }
    }

    fn dock_overlay(&mut self, ui: &mut Ui, name: &str, layer: Overlay) {
        let mut on = *self.overlay_flag(layer);
        if ui.checkbox(&mut on, name).changed() {
            self.apply_palette(PaletteAction::ToggleOverlay(layer), ui.ctx());
        }
    }

    fn dock_action(&mut self, ui: &mut Ui, id: &str, name: &str) {
        if action(ui, name) {
            if let Some(entry) = library::lookup(&self.tool_index(ui.ctx()), id) {
                library::queue(ui.ctx(), entry.action);
            }
        }
    }

    fn dock_charts(&mut self, ui: &mut Ui) {
        let id = ui.id().with("plot");
        let mut index = ui.data(|d| d.get_temp::<usize>(id).unwrap_or_default());
        ui.horizontal(|ui| {
            for (i, name) in ["Profile", "History", "Section"].iter().enumerate() {
                if ui.selectable_value(&mut index, i, *name).clicked() {
                    ui.data_mut(|d| d.insert_temp(id, index));
                }
            }
        });
        let r = ui.available_rect_before_wrap();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let (_, body) = ui.allocate_space(vec2(ui.available_width(), r.height().max(230.)));
            let mut plot = child_ui(ui, body, id.with(index));
            match index {
                0 => self.ascent_panel(self.active, &mut plot, true),
                1 => self.pulse_panel(self.active, &mut plot, true),
                _ => self.ascent_section(self.active, &mut plot, true),
            }
        });
    }

    fn dock_player(&mut self, ui: &mut Ui, row: Rect) {
        if row.width() >= 460. {
            let mut page = None;
            if self.analysis_grid() {
                let mut player = child_ui(ui, row, ui.id().with("linked player"));
                self.desktop_playback(&mut player, row.width(), &mut page);
            } else {
                self.loop_line(ui, row, &mut page);
            }
            if let Some(page) = page {
                ui.data_mut(|d| d.insert_temp(Id::new("lightweight_controls_drawer"), page));
            }
            return;
        }
        let top = row.with_max_y(row.top() + 34.);
        let running = self.views[self.active].timeline.playing;
        for (i, (icon, label, step)) in [
            (ph::SKIP_BACK, "Previous scan", -1),
            (
                if running { ph::PAUSE } else { ph::PLAY },
                if running { "Pause loop" } else { "Play loop" },
                0,
            ),
            (ph::SKIP_FORWARD, "Next scan", 1),
        ]
        .into_iter()
        .enumerate()
        {
            if key(ui, cells(top, i, 4), icon, label, false).clicked() {
                library::queue(ui.ctx(), library::Action::Step(step));
            }
        }
        if key(
            ui,
            cells(top, 3, 4),
            ph::SLIDERS_HORIZONTAL,
            "Playback settings",
            false,
        )
        .clicked()
        {
            library::queue(ui.ctx(), library::Action::Page(ControlsPage::Playback));
        }
        self.scrub_line(ui, row.with_min_y(top.bottom()));
    }
}
