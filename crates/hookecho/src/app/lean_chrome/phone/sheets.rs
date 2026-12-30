//! One action registry for shortcuts, More, Arc's fan and sheet navigation.
use super::*;
use crate::app::weather_layers::Layer;
use crate::render::FieldLayer;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(in crate::app::lean_chrome) enum Sheet {
    Switch,
    More,
    Product,
    Compare,
    Archive,
    Station,
    Spc,
    Edit,
    Assign(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app::lean_chrome) enum Action {
    Show(Sheet),
    Layers,
    Models,
    Places,
    Gps,
    View,
    Alerts,
    Sites,
    National,
    Local,
    RadarDetail,
    MapTools,
    Forecast,
    Mrms,
    Controls,
    Colors,
    Playback,
    Setup,
    Radius,
    GoLive,
    ModelToggle,
    Center,
    Hand,
    Compass,
    Arrange,
}

use Action::*;

pub(in crate::app::lean_chrome) const TOOLS: [Action; 20] = [
    Layers,
    Models,
    Show(Sheet::Compare),
    Show(Sheet::Product),
    Places,
    Gps,
    View,
    Show(Sheet::Archive),
    Sites,
    RadarDetail,
    National,
    Mrms,
    Show(Sheet::Spc),
    Forecast,
    MapTools,
    Colors,
    Controls,
    Playback,
    Show(Sheet::Station),
    Compass,
];

impl Action {
    pub(in crate::app::lean_chrome) fn info(self) -> (&'static str, &'static str) {
        match self {
            Show(Sheet::Switch) => (ph::LAYOUT, "Switch interface"),
            Show(Sheet::More) => (ph::DOTS_THREE, "More tools"),
            Show(Sheet::Product) => (ph::BROADCAST, "Product"),
            Show(Sheet::Compare) => (ph::COLUMNS, "Compare"),
            Show(Sheet::Archive) => (ph::CLOCK_COUNTER_CLOCKWISE, "Archive"),
            Show(Sheet::Station) => (ph::BROADCAST, "Station"),
            Show(Sheet::Spc) => (ph::WARNING, "SPC outlook"),
            Show(Sheet::Edit | Sheet::Assign(_)) => (ph::PENCIL_SIMPLE, "Edit shortcuts"),
            Layers => (ph::STACK, "Layers"),
            Models => (ph::CLOUD_RAIN, "Models"),
            Places => (ph::MAP_PIN, "Places"),
            Radius => (ph::HOUSE, "Radius"),
            Gps => (ph::CROSSHAIR, "GPS"),
            Center => (ph::CROSSHAIR, "Center"),
            View => (ph::CUBE, "3D view"),
            Alerts => (ph::BELL, "Alerts"),
            Sites => (ph::BROADCAST, "Radar sites"),
            National => (ph::GLOBE_HEMISPHERE_WEST, "National"),
            Local => (ph::BROADCAST, "Local radar"),
            RadarDetail => (ph::ANGLE, "Source & tilt"),
            MapTools => (ph::PENCIL_RULER, "Map tools"),
            Forecast => (ph::CLOUD_SUN, "Forecast tools"),
            Mrms => (ph::STACK_SIMPLE, "MRMS"),
            Controls => (ph::SLIDERS_HORIZONTAL, "Controls"),
            Colors => (ph::PALETTE, "Map & colors"),
            Playback => (ph::PLAY, "Playback"),
            Setup => (ph::GEAR, "Set up workspace"),
            GoLive => (ph::BROADCAST, "Go live"),
            ModelToggle => (ph::CLOUD_RAIN, "Forecast"),
            Hand => (ph::ARROWS_LEFT_RIGHT, "Switch hand"),
            Compass => (ph::COMPASS, "Compass"),
            Arrange => (ph::LAYOUT, "Touch layout"),
        }
    }
}

fn defaults(layout: Phone) -> [Action; 3] {
    match layout {
        Phone::Midnight => [Layers, Models, Show(Sheet::Compare)],
        Phone::Arc => [Layers, Models, View],
        Phone::Beacon => [Show(Sheet::Product), Layers, Radius],
        Phone::Reel => [Layers, Gps, View],
        Phone::Tandem => [Center, Layers, View],
    }
}

fn shortcut_offset(layout: Phone) -> usize {
    Phone::ALL.iter().position(|p| *p == layout).unwrap_or_default() * 3
}

fn shortcut_set(layout: Phone, stored: &[String]) -> [Action; 3] {
    let fallback = defaults(layout);
    let mut result = fallback;
    for (index, item) in result.iter_mut().enumerate() {
        let Some(name) = stored.get(index) else {
            return fallback;
        };
        let Some(&action) = TOOLS
            .iter()
            .chain(fallback.iter())
            .find(|a| a.info().1 == name)
        else {
            return fallback;
        };
        *item = action;
    }
    if result[0] == result[1] || result[0] == result[2] || result[1] == result[2] {
        fallback
    } else {
        result
    }
}

fn row(ui: &mut Ui, icon: &str, title: &str, selected: bool) -> bool {
    let c = crate::workspace_style::active();
    let r = ui.allocate_space(vec2(ui.available_width(), 49.)).1;
    let res = hit(ui, r, title);
    ui.painter().rect_filled(
        r,
        11,
        if selected || res.hovered() {
            c.selected()
        } else {
            c.bg
        },
    );
    label(
        ui,
        r.with_max_x(r.left() + 54.),
        Align2::CENTER_CENTER,
        icon,
        18.,
        c.accent,
    );
    label(
        ui,
        r.with_min_x(r.left() + 54.).with_max_x(r.right() - 32.),
        Align2::LEFT_CENTER,
        title,
        15.,
        c.text,
    );
    label(
        ui,
        r.with_min_x(r.right() - 34.),
        Align2::CENTER_CENTER,
        if selected { ph::CHECK } else { ph::CARET_RIGHT },
        16.,
        c.muted(),
    );
    res.clicked()
}

impl HookEchoApp {
    fn shortcut_layout(&self) -> Phone {
        if self.analysis_grid() { Phone::Tandem } else { self.settings.phone_layout }
    }

    pub(super) fn shortcuts(&self, ctx: &Context) -> [Action; 3] {
        let actions = self.base_shortcuts();
        self.touch_prefs(ctx).shortcuts.map(|i| actions[i])
    }

    pub(in crate::app::lean_chrome) fn base_shortcuts(&self) -> [Action; 3] {
        let layout = self.shortcut_layout();
        let saved = &self.settings.phone_shortcuts;
        shortcut_set(layout, saved.get(shortcut_offset(layout)..).unwrap_or_default())
    }

    fn edit_shortcut(&mut self, ctx: &Context, index: usize, action: Action) {
        let index = self.touch_prefs(ctx).shortcuts[index];
        let mut set = self.base_shortcuts();
        if let Some(old) = set.iter().position(|a| *a == action) {
            set.swap(old, index);
        } else {
            set[index] = action;
        }
        self.save_shortcuts(ctx, set);
    }

    fn save_shortcuts(&mut self, ctx: &Context, set: [Action; 3]) {
        let offset = shortcut_offset(self.shortcut_layout());
        let saved = &mut self.settings.phone_shortcuts;
        saved.resize(Phone::ALL.len() * 3, String::new());
        for (i, entry) in set.iter().enumerate() {
            saved[offset + i] = entry.info().1.into();
        }
        self.request_settings_save();
        ctx.request_repaint();
    }

    fn run_phone_action(
        &mut self,
        ctx: &Context,
        action: Action,
        page: &mut Option<ControlsPage>,
    ) -> Option<Sheet> {
        match action {
            Show(sheet) => return Some(sheet),
            Layers => self.toggle_weather_layers(),
            Models => {
                if !self.phone_model_active() {
                    self.phone_model_toggle(ctx);
                }
                if self.phone_model_active() {
                    self.inspect_weather_layer(Layer::Models);
                }
            }
            ModelToggle => self.phone_model_toggle(ctx),
            Gps => {
                self.open_lean_location(None);
                self.request_lean_fix();
            }
            Places => self.open_lean_location(None),
            Radius => self.open_lean_location(self.selected_saved_place().map(str::to_owned)),
            Center => {
                let point = self.analysis_pin.or_else(|| {
                    let site = self.views[self.active].site.as_deref()?;
                    let site = wxdata::sites::site_by_id(site)?;
                    Some([site.longitude as f64, site.latitude as f64])
                });
                if let Some([lon, lat]) = point {
                    let view = &mut self.views[self.active];
                    view.camera_motion.cancel();
                    view.camera.center = crate::render::mercator::lonlat_to_world(lon, lat);
                }
            }
            View => self.set_projection(ctx, self.views[self.active].camera.pitch_deg <= 0.),
            Alerts => self.open_station_alerts(),
            Sites => self.site_dialog = Some(Default::default()),
            MapTools => self.open_map_tools(),
            Forecast => self.toggle_forecast_tools(),
            National => {
                self.open_lean_national(ctx);
                self.sync_weather_layers(ctx);
            }
            Local => {
                self.open_lean_radar(ctx);
                self.sync_weather_layers(ctx);
            }
            Mrms => self.apply_palette(PaletteAction::ToggleField(FieldLayer::Mrms), ctx),
            Colors => {
                *page = Some(ControlsPage::MapColors {
                    from_display: false,
                })
            }
            Controls => *page = Some(ControlsPage::Home),
            RadarDetail => *page = Some(ControlsPage::RadarDetail),
            Playback => *page = Some(ControlsPage::Playback),
            Setup => self.tour.start(),
            GoLive => self.apply_palette(PaletteAction::GoLive, ctx),
            Compass => *page = Some(ControlsPage::Field),
            Arrange => self.edit_touch(ctx, false),
            Hand => {
                self.settings.phone_left_handed = !self.settings.phone_left_handed;
                self.request_settings_save();
            }
        }
        ctx.request_repaint();
        None
    }

    pub(super) fn phone_sheets(
        &mut self,
        ctx: &Context,
        map: Rect,
        action: Option<Action>,
        page: &mut Option<ControlsPage>,
    ) {
        let id = Id::new("phone bottom sheet");
        let mut current = ctx.data(|d| d.get_temp::<Sheet>(id));
        if let Some(action) = action {
            current = self.run_phone_action(ctx, action, page);
        }
        let Some(sheet) = current else { return };
        let theme = crate::workspace_style::active();
        let mut choice = None;
        let mut close = false;
        let title = match sheet {
            Sheet::More => "More tools",
            Sheet::Product => "Radar product",
            Sheet::Station => "Radar station",
            Sheet::Switch => "Switch interface",
            Sheet::Compare => "Choose panes",
            Sheet::Archive => "Radar archive",
            Sheet::Spc => "SPC outlook",
            Sheet::Edit => "Edit shortcuts",
            Sheet::Assign(_) => "Choose shortcut",
        };
        let area = egui::Modal::default_area(id.with(sheet))
            .anchor(Align2::CENTER_BOTTOM, vec2(0., 0.))
            .default_height(map.height())
            .fade_in(false)
            .constrain_to(map);
        let result = egui::Modal::new(id.with(sheet))
            .area(area)
            .frame(
                egui::Frame::NONE
                    .fill(theme.surface)
                    .corner_radius(20)
                    .inner_margin(14),
            )
            .show(ctx, |ui| {
                ui.set_max_height((map.height() - 28.).max(90.));
                ui.set_width((map.width() - 28.).clamp(160., 460.));
                glacier::apply(ui);
                ui.spacing_mut().item_spacing = vec2(6., 6.);
                ui.spacing_mut().interact_size.y = 44.;
                let header = ui.allocate_space(vec2(ui.available_width(), 46.)).1;
                let exit = header.with_min_x(header.right() - 46.);
                let title_rect = header.with_max_x(exit.left());
                #[cfg(not(target_arch = "wasm32"))]
                let title_rect = if sheet == Sheet::More {
                    let voice = title_rect.with_min_x(title_rect.right() - 82.);
                    ui.painter().rect_filled(voice.shrink2(vec2(2., 4.)), 12, theme.selected());
                    label(ui, voice, Align2::CENTER_CENTER, &format!("{} Voice", ph::MICROPHONE), 15., theme.accent);
                    if hit(ui, voice, "Voice commands").clicked() {
                        self.voice.open_from_phone = true;
                        close = true;
                    }
                    title_rect.with_max_x(voice.left() - 4.)
                } else {
                    title_rect
                };
                label(
                    ui,
                    title_rect,
                    Align2::LEFT_CENTER,
                    title,
                    21.,
                    theme.text,
                );
                label(ui, exit, Align2::CENTER_CENTER, ph::X, 22., theme.text);
                close |= hit(ui, exit, "Close sheet").clicked();
                egui::ScrollArea::vertical()
                    .id_salt(sheet)
                    .max_height((map.height() - 110.).max(90.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        match sheet {
                            Sheet::Switch => {
                                if row(ui, ph::SLIDERS_HORIZONTAL, "Touch layout", false) { choice = Some(Arrange); }
                                if (self.settings.phone_on_desktop || self.touch_prefs(ctx).dock)
                                    && !Self::handset_screen(ctx)
                                    && row(ui, ph::LAYOUT, "Return to desktop", false)
                                {
                                    self.settings.phone_on_desktop = false;
                                    self.settings.touch_layout.slots[Self::touch_slot(ctx)].dock = false;
                                    // Return to the same active map and split panes.
                                    self.sync_weather_layers(ctx);
                                    self.request_settings_save();
                                    close = true;
                                }
                                if let Some(next) =
                                    setup::phone_choices(ui, self.settings.phone_layout)
                                {
                                    self.apply_phone_layout(ctx, next);
                                    close = true;
                                }
                            }
                            Sheet::More | Sheet::Assign(_) => {
                                let assigning = matches!(sheet, Sheet::Assign(_));
                                if !assigning && row(ui, ph::LAYOUT, "Touch layout", false) { choice = Some(Arrange); }
                                let visible = self.shortcuts(ctx);
                                let external =
                                    self.lean_national_active() || self.comparing_forecast();
                                let list: Vec<_> = self.touch_prefs(ctx).tools
                                    .into_iter()
                                    .map(|index| TOOLS[index])
                                    .filter(|a| {
                                        if external {
                                            return matches!(
                                                a,
                                                Places
                                                    | Gps
                                                    | Show(Sheet::Spc)
                                                    | Forecast
                                                    | MapTools
                                                    | Controls
                                                    | Colors
                                            );
                                        }
                                        if assigning {
                                            return true;
                                        }
                                        !visible.contains(a)
                                            || map.height() < 530.
                                            || self.perspective_expanded(ctx)
                                    })
                                    .collect();
                                let n = if ui.available_width() < 310. { 2 } else { 3 };
                                for chunk in list.chunks(n) {
                                    let r = ui.allocate_space(vec2(ui.available_width(), 66.)).1;
                                    for (i, &a) in chunk.iter().enumerate() {
                                        let key = cells(r, i, n).shrink2(vec2(2., 0.));
                                        let (icon, name) = if a == View && sheet == Sheet::More {
                                            self.key_title(a)
                                        } else {
                                            a.info()
                                        };
                                        let res = hit(ui, key, name);
                                        let on = match a {
                                            Mrms => self.views[self.active]
                                                .fields_on
                                                .contains(&FieldLayer::Mrms),
                                            Show(Sheet::Spc) => self.filters.outlook_day != 0,
                                            Models => self.phone_model_active(),
                                            View => self.views[self.active].camera.pitch_deg > 0.,
                                            _ => false,
                                        };
                                        ui.painter().rect_filled(
                                            key,
                                            12,
                                            if res.hovered() || on {
                                                theme.selected()
                                            } else {
                                                theme.bg
                                            },
                                        );
                                        if a == View && sheet == Sheet::More {
                                            label(ui, key, Align2::CENTER_CENTER, icon, 15., theme.text);
                                        } else {
                                            label(
                                                ui,
                                                key.with_max_y(key.top() + 40.),
                                                Align2::CENTER_CENTER,
                                                icon,
                                                21.,
                                                theme.accent,
                                            );
                                            label(
                                                ui,
                                                key.with_min_y(key.top() + 34.)
                                                    .with_max_y(key.bottom() - 6.),
                                                Align2::CENTER_CENTER,
                                                name,
                                                13.,
                                                theme.text,
                                            );
                                        }
                                        if res.clicked() {
                                            if let Sheet::Assign(index) = sheet {
                                                self.edit_shortcut(ctx, index, a);
                                                choice = Some(Show(Sheet::Edit));
                                            } else {
                                                choice = Some(a);
                                            }
                                        }
                                    }
                                }
                                if !assigning {
                                    if !self.views[self.active].timeline.following
                                        && row(ui, ph::BROADCAST, "Go live", false)
                                    {
                                        choice = Some(GoLive);
                                    }
                                    if !external
                                        && row(ui, ph::PENCIL_SIMPLE, "Edit shortcuts", false)
                                    {
                                        choice = Some(Show(Sheet::Edit));
                                    }
                                    if row(ui, ph::GEAR, "Set up workspace", false) {
                                        choice = Some(Setup);
                                    }
                                }
                            }
                            Sheet::Edit => {
                                for (i, a) in self.shortcuts(ctx).into_iter().enumerate() {
                                    let (icon, name) = a.info();
                                    if row(ui, icon, &format!("{}    {name}", i + 1), false) {
                                        choice = Some(Show(Sheet::Assign(i)));
                                    }
                                }
                                if row(ui, ph::ARROW_CLOCKWISE, "Restore layout shortcuts", false) {
                                    self.save_shortcuts(ctx, defaults(self.shortcut_layout()));
                                }
                            }
                            Sheet::Compare => {
                                let layouts = ui.allocate_space(vec2(ui.available_width(), 80.)).1;
                                let split = if map.height() >= map.width() { ph::ROWS } else { ph::COLUMNS };
                                for (i, (count, icon, name, short)) in [
                                    (1, ph::SQUARE, "Single pane", "Single"),
                                    (2, split, "Dual pane", "Dual"),
                                    (4, ph::SQUARES_FOUR, "Four panes", "Four"),
                                ].into_iter().enumerate() {
                                    let key = cells(layouts, i, 3).shrink2(vec2(2., 0.));
                                    let selected = self.views.len() == count;
                                    let response = hit(ui, key, name);
                                    let ink = if selected { theme.accent } else { theme.text };
                                    let fill = if selected || response.hovered() { theme.selected() } else { theme.bg };
                                    ui.painter().rect(key, 13, fill, Stroke::new(1., if selected {
                                        theme.accent
                                    } else { theme.border }), StrokeKind::Inside);
                                    label(ui, key.with_max_y(key.top() + 49.), Align2::CENTER_CENTER, icon, 25., ink);
                                    label(ui, key.with_min_y(key.top() + 40.).with_max_y(key.bottom() - 6.),
                                        Align2::CENTER_CENTER, if key.width() < 93. { short } else { name }, 14., ink);
                                    if response.clicked() {
                                        if !selected { self.phone_compare(ctx, count); }
                                        close = true;
                                    }
                                }
                                if self.analysis_grid() {
                                    if row(ui, ph::LINK_SIMPLE, "Link maps", self.link_cameras) {
                                        self.link_cameras = !self.link_cameras;
                                    }
                                    if row(ui, ph::CLOCK, "Link times", self.link_times) {
                                        self.link_times = !self.link_times;
                                    }
                                    if row(
                                        ui,
                                        ph::CORNERS_OUT,
                                        if self.analysis_focus { "Restore grid" } else { "Focus active pane" },
                                        self.analysis_focus,
                                    ) {
                                        self.analysis_focus = !self.analysis_focus;
                                        close = true;
                                    }
                                }
                            }
                            Sheet::Product => {
                                for index in [0, 1, 6, 3, 2, 4, 5, 7] {
                                    let srv = index == 7;
                                    let p = &crate::products::PRODUCTS[if srv { 1 } else { index }];
                                    let v = &self.views[self.active];
                                    let name = crate::products::name(p.moment, srv);
                                    if row(
                                        ui,
                                        if srv { "SRV" } else { p.short },
                                        name,
                                        v.moment == p.moment && v.srv == srv && v.show_radar,
                                    ) {
                                        if self.model_only(self.active) {
                                            self.phone_model_toggle(ctx);
                                        }
                                        self.select_analysis_product(p.moment, srv, ctx);
                                        close = true;
                                    }
                                }
                            }
                            Sheet::Station => {
                                ui.scope(|ui| {
                                    self.lean_radar_status(
                                        ui,
                                        ui.available_width(),
                                        false,
                                        map.height(),
                                    );
                                });
                                self.radar_recovery(ui);
                                self.lean_mrms_status(ui);
                                close |= self.site_dialog.is_some()
                                    || ui.data(|d| {
                                        d.get_temp::<ControlsPage>(Id::new(
                                            "lightweight_controls_drawer",
                                        ))
                                        .is_some()
                                    });
                                if row(ui, ph::ANGLE, "Source & tilt", false) {
                                    choice = Some(RadarDetail);
                                }
                                if row(ui, ph::CLOCK_COUNTER_CLOCKWISE, "Archive", false) {
                                    choice = Some(Show(Sheet::Archive));
                                }
                                if !self.views[self.active].timeline.following
                                    && row(ui, ph::BROADCAST, "Go live", false)
                                {
                                    choice = Some(GoLive);
                                }
                            }
                            Sheet::Archive => close |= self.event_library(ui),
                            Sheet::Spc => {
                                for (day, name) in
                                    ["Off", "Day 1", "Day 2", "Day 3"].into_iter().enumerate()
                                {
                                    if row(
                                        ui,
                                        ph::WARNING,
                                        name,
                                        self.filters.outlook_day == day as u8,
                                    ) {
                                        self.apply_palette(
                                            PaletteAction::SetOutlookDay(day as u8),
                                            ctx,
                                        );
                                        close = true;
                                    }
                                }
                            }
                        }
                        ui.add_space(4.);
                    });
            });
        self.mobile_occlusion.push(map);
        if close || result.should_close() {
            current = None;
        } else if let Some(action) = choice {
            current = self.run_phone_action(ctx, action, page);
        }
        ctx.data_mut(|d| {
            if let Some(sheet) = current {
                d.insert_temp(id, sheet);
            } else {
                d.remove::<Sheet>(id)
            }
        });
        if current != Some(sheet) {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrupt_or_repeated_shortcuts_restore_a_working_dock() {
        for layout in Phone::ALL {
            for names in [vec![], vec!["missing".into()], vec!["GPS".into(); 3]] {
                assert!(shortcut_set(layout, &names) == defaults(layout));
            }
            let customized = ["Archive", "Places", "Layers"].map(String::from);
            assert!(shortcut_set(layout, &customized) == [Show(Sheet::Archive), Places, Layers]);
        }
    }
}
