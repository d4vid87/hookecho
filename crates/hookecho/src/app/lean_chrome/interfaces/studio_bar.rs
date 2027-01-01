//! Clearline keeps the views and clock visible above a collapsible row of pinned tools.
use super::*;
use crate::settings::ToolbarKey as Tool;
use crate::workspace_style::Ink;

const FOLDED: &str = "Clearline folded";
const ACTION: &str = "Studio action";

pub(in crate::app::lean_chrome) fn queue_shortcut(ctx: &Context, k: Tool) {
    ctx.data_mut(|d| d.insert_temp(Id::new(ACTION), Some(k)));
    ctx.request_repaint();
}

pub(in crate::app::lean_chrome) fn take_shortcut(ctx: &Context) -> Option<Tool> {
    ctx.data_mut(|d| d.remove_temp::<Option<Tool>>(Id::new(ACTION)).flatten())
}

fn title(k: Tool) -> &'static str {
    match k {
        Tool::Controls => "Map controls",
        Tool::Field => "Toggle Field mode",
        Tool::MapTools => "Quick map tools",
        Tool::Mrms => "MRMS mosaic",
        Tool::Spc => "SPC Outlook",
        Tool::Detail => "Radar detail",
        _ => k.description().1,
    }
}

// More takes less than one icon slot so a single overflowing tool
// never forces its neighbor off the ribbon.
const MORE_WIDTH: f32 = 76.;
fn fit(pins: usize, width: f32, extra: bool) -> (usize, bool) {
    // Ten web shortcuts fit alongside Inset at 1280 px.
    let pin = if pins == 10 { 78. } else { 80. };
    if !extra && width >= pin * pins as f32 {
        (pins, false)
    } else {
        (pins.min(((width - MORE_WIDTH) / pin) as usize), true)
    }
}

fn group(k: Tool) -> &'static str {
    match k {
        Tool::Layers | Tool::Mrms | Tool::Spc => "Weather",
        Tool::Places | Tool::Colors | Tool::Forecast => "Map & forecast",
        _ => "Workspace",
    }
}

pub(super) fn highlight(ui: &Ui, res: &egui::Response, on: bool, mut c: Ink) -> Color32 {
    if on {
        c.accent = c.selection_green();
    }
    let card = res.rect.shrink(3.);
    if on || res.hovered() || res.has_focus() {
        let p = ui.painter_at(res.rect);
        p.rect_filled(card, 7, c.selected());
        if on {
            p.hline(
                card.x_range().shrink(9.),
                card.bottom() - 1.,
                Stroke::new(2., c.accent),
            );
        }
        if res.has_focus() {
            p.rect_stroke(card, 7, Stroke::new(1.5, c.accent), StrokeKind::Inside);
        }
        c.accent
    } else {
        c.text
    }
}

fn shortcut(ui: &Ui, cell: Rect, icon: &str, word: &str, fg: Color32) {
    let p = ui.painter_at(cell);
    let size = if cell.height() < 52. { 19. } else { 21. };
    p.text(
        cell.center() - vec2(0., 9.),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(size),
        fg,
    );
    p.text(
        cell.center() + vec2(0., 11.),
        Align2::CENTER_CENTER,
        word,
        FontId::proportional(if cell.width() < 92. { 11.5 } else { 12.5 }),
        fg,
    );
}

fn fold_button(ui: &mut Ui, cell: Rect, folded: bool, c: Ink) {
    let (icon, name) = if folded {
        (ph::CARET_DOWN, "Show shortcuts")
    } else {
        (ph::CARET_UP, "Hide shortcuts")
    };
    let res = ui
        .interact(cell, ui.id().with(FOLDED), Sense::click())
        .named_hint(name, name)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fg = highlight(ui, &res, false, c);
    ui.painter().text(
        cell.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(17.),
        fg,
    );
    if res.clicked() {
        set(ui.ctx(), FOLDED, !folded);
    }
}

impl HookEchoApp {
    pub(in crate::app) fn studio_ink(&self) -> crate::workspace_style::Ink {
        let mut c = active();
        if self.settings.colorway == Colorway::Midnight {
            c.bg = Color32::BLACK;
            c.surface = Color32::BLACK;
            c.border = Color32::from_gray(56);
        }
        c
    }

    pub(in crate::app::lean_chrome) fn inset_active(&self) -> bool {
        self.settings.layout == Sweep && !self.phone_active && self.floating_legend()
    }

    pub(in crate::app::lean_chrome) fn shortcuts_folded(&self, ctx: &Context) -> bool {
        flag(ctx, FOLDED)
    }

    pub(super) fn clearline_navigation(&mut self, root: &mut Ui, show_panel: bool, alert: bool) {
        let ctx = root.ctx().clone();
        let c = self.studio_ink();
        let w = root.available_width();
        #[cfg(target_arch = "wasm32")]
        if self.web_controls() && !self.phone_active && super::super::react::wants_scan() {
            use super::super::react;
            // Canvas-backed tools also publish their bounds inside the docked map.
            react::frame(
                self.settings.radar_layout.active.as_deref().unwrap_or(""),
                w,
                ctx.content_rect().height(),
                ctx.pixels_per_point(),
            );
            // The map owns no toolbar space while the desktop layout owns the controls.
            self.studio_views(root, Rect::ZERO);
            react::dock(self, &ctx);
            let page =
                ctx.data(|d| d.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer")));
            react::ribbon(&ctx, Rect::ZERO, Rect::ZERO);
            for &k in &self.settings.toolbar.pins {
                let (on, enabled) = self.tool_state(k, page);
                react::tool(
                    k,
                    on,
                    enabled,
                    k == Tool::Layers && self.weather_layer_count() > 0,
                );
            }
            if self.settings.toolbar.library.current().is_some() {
                egui::Panel::top("Personal tools")
                    .exact_size(56.)
                    .show(root, |ui| self.tool_ribbon(ui, ui.max_rect(), page, false));
            }
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if self.web_controls() && w >= 820. && !self.phone_active {
            super::super::react::frame(
                self.settings.radar_layout.active.as_deref().unwrap_or(""),
                w,
                ctx.content_rect().height(),
                ctx.pixels_per_point(),
            );
        }
        let split = w < 820.;
        let short = ctx.content_rect().height() < 600.;
        let folded = flag(&ctx, FOLDED);
        let header = if short { 48. } else { 58. };
        let tabs = if split { 52. } else { 0. };
        let ribbon = if folded {
            0.
        } else if self.inset_active() && ctx.input(|i| i.has_touch_screen()) {
            92.
        } else if short {
            52.
        } else {
            60.
        };
        let bar = egui::Panel::top("interface bar")
            .exact_size(header + tabs + ribbon)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let full = ui.max_rect();
                let pad = if split { 4. } else { 14. };
                let top = full.with_max_y(full.top() + header);
                let mut r = top.shrink2(vec2(pad, 2.));
                if w >= 1000. || (split && w >= 600.) {
                    let width = if w >= 1100. { 128. } else { 102. };
                    arrange::control(ui, "Logo", r.with_max_x(r.left() + width), |ui, r| {
                        logo(ui, r)
                    });
                    r.min.x += width + 12.;
                }
                #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                if w >= 640.
                    && ctx.content_rect().height() >= 440.
                    && self.settings.layout == Sweep
                    && self.settings.radar_layout.template().is_none()
                    && self.layout_draft.is_none()
                    && !self.tour.open
                    && !self.worldwide_view()
                {
                    desktop::picker::button(ui, r.with_max_x(r.left() + 54.), None, c);
                    r.min.x += 59.;
                }
                if !split {
                    arrange::control(
                        ui,
                        "Fold toolbar",
                        r.with_min_x(r.right() - 44.),
                        |ui, r| fold_button(ui, r, folded, c),
                    );
                    r.max.x -= 46.;
                }
                if alert && !self.detached(layout::Part::Warnings) {
                    let cell = r.with_min_x(r.right() - if w < 960. { 120. } else { 148. });
                    self.header_warnings(ui, cell, w < 960.);
                    r.max.x = cell.left() - 7.;
                }

                let panel_width = if show_panel { 44. } else { 0. };
                let room = r.width() - panel_width - if split { 0. } else { 358. };
                let actions = r.with_min_x(r.right() - room.clamp(140., 268.));
                self.storyboard(ui, actions, c);
                r.max.x = actions.left() - 4.;
                if show_panel {
                    let hidden = flag(&ctx, COLLAPSED);
                    let (icon, word) = if hidden {
                        (ph::SIDEBAR, "Show panel")
                    } else {
                        (ph::ARROWS_OUT, "Expand map")
                    };
                    if key(ui, r.with_min_x(r.right() - panel_width), icon, word, false).clicked() {
                        set(&ctx, COLLAPSED, !hidden);
                    }
                    r.max.x -= panel_width;
                }
                let mut views = if split {
                    full.with_min_y(top.bottom())
                        .with_max_y(top.bottom() + tabs)
                        .shrink2(vec2(pad, 0.))
                } else {
                    r.with_min_y(top.top()).with_max_y(top.bottom())
                };
                if split {
                    fold_button(ui, views.with_min_x(views.right() - 44.), folded, c);
                    views.max.x -= 46.;
                }
                // Keep the compact React edit button in the header, clear of
                // station metadata and the map even when a reading is pinned.
                #[cfg(target_arch = "wasm32")]
                if !split && self.web_controls() && ctx.content_rect().height() >= 400. {
                    views.max.x -= 48.;
                }
                self.studio_views(ui, views);
                let band = full.with_min_y(top.bottom() + tabs);
                if !folded {
                    ui.painter().rect_filled(band, 0, c.surface);
                    ui.painter()
                        .hline(full.x_range(), band.top(), Stroke::new(1., c.border));
                    self.studio_ribbon(ui, band.shrink2(vec2(pad, 2.)), true);
                }
                ui.painter().hline(
                    full.x_range(),
                    full.bottom() - 0.5,
                    Stroke::new(1., c.border),
                );
            });
        self.mobile_occlusion.push(bar.response.rect);
    }

    pub(super) fn header_warnings(&mut self, ui: &mut Ui, cell: Rect, compact: bool) {
        let ctx = ui.ctx().clone();
        let alerts = arrange::control(ui, "Warnings", cell, |ui, cell| {
            let mut right = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(cell)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            glacier::apply(&mut right);
            self.lean_warning_button(&mut right, compact)
        });
        self.tour_anchors.alerts = Some(cell);
        if alerts.clicked() {
            self.weather_layers.open = false;
            if self.map_margin_open() {
                self.close_map_margin();
            } else {
                self.open_station_alerts();
            }
            ctx.data_mut(|d| {
                d.remove::<ControlsPage>(Id::new("lightweight_controls_drawer"))
            });
        }
    }

    pub(in crate::app::lean_chrome) fn select_studio_view(
        &mut self,
        ctx: &egui::Context,
        panes: usize,
        wipe: bool,
    ) {
        self.finish_map_tools();
        self.weather_layers.open = false;
        ctx.data_mut(|d| d.remove::<ControlsPage>(Id::new("lightweight_controls_drawer")));
        match panes {
            0 => self.open_lean_national(ctx),
            1 if self.analysis_grid() => self.apply_interface(ctx, Sweep),
            1 => self.open_lean_radar(ctx),
            _ => self.prism_count(ctx, panes, wipe),
        }
        self.sync_weather_layers(ctx);
        ctx.request_repaint();
    }

    pub(super) fn studio_views(&mut self, ui: &mut Ui, mut r: Rect) {
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
        let prism = self.settings.layout == Prism;
        let national = self.lean_national_active() || self.comparing_forecast();
        let analysis = self.analysis_grid();
        let point = self.analysis_pin.filter(|_| self.interface_pin_enabled());
        let slots = if prism { 5 } else { 4 };
        let width = (r.width() - if point.is_some() { 42. } else { 0. }).min(slots as f32 * 98.);
        let views = r.with_max_x(r.left() + width);
        let wipe =
            prism && analysis && self.views.len() == 2 && flag(&ctx, WIPE) && self.link_cameras;
        let count = if national {
            0
        } else if analysis {
            self.views.len()
        } else {
            1
        };
        #[cfg(target_arch = "wasm32")]
        let requested = super::super::react::take_view(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        let requested: Option<usize> = None;
        #[cfg(target_arch = "wasm32")]
        let mut current = -1;
        for (i, (panes, icon, word, name, hint)) in [
            (
                1,
                ph::BROADCAST,
                "Radar",
                "Local radar",
                "Show one radar station",
            ),
            (
                0,
                ph::GLOBE_HEMISPHERE_WEST,
                "National",
                "National Overview",
                "See combined U.S. radar and forecasts",
            ),
            (
                2,
                ph::COLUMNS,
                "Dual",
                "Dual Pane",
                "Compare two linked radar products side by side",
            ),
            (
                4,
                ph::SQUARES_FOUR,
                "Quad",
                "Quad Pane",
                "Compare four linked radar products in a grid",
            ),
            (
                2,
                ph::ARROWS_LEFT_RIGHT,
                "Wipe",
                "Wipe comparison",
                "Drag a divider between two radar products",
            ),
        ]
        .into_iter()
        .take(slots)
        .enumerate()
        {
            let cell = cells(views, i, slots);
            let selected = count == panes && (i == 4) == wipe && !self.comparing_forecast();
            let clicked = r.is_positive()
                && arrange::control(ui, word, cell, |ui, cell| {
                    let res = ui
                        .interact(cell, ui.id().with(name), Sense::click())
                        .named_toggle_hint(name, selected, hint)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let fg = highlight(ui, &res, selected, c);
                    // Keep the full name in the accessibility tree at compact widths.
                    let p = ui.painter_at(cell);
                    let caption = p.layout_no_wrap(word.into(), FontId::proportional(13.), fg);
                    let inline = cell.width() >= 91.;
                    let stacked = !inline && cell.width() >= caption.size().x + 4.;
                    let offset = if inline {
                        vec2(-0.5 * caption.size().x - 3., 0.)
                    } else if stacked {
                        vec2(0., -9.)
                    } else {
                        egui::Vec2::ZERO
                    };
                    p.text(
                        cell.center() + offset,
                        Align2::CENTER_CENTER,
                        icon,
                        FontId::proportional(21.),
                        fg,
                    );
                    if inline || stacked {
                        let at = cell.center() + if inline { vec2(13., 0.) } else { vec2(0., 11.) };
                        p.galley(at - caption.size() * 0.5, caption, fg);
                    }
                    res
                })
                .clicked();
            #[cfg(target_arch = "wasm32")]
            if selected {
                current = i as i32;
            }
            if clicked || requested == Some(i) {
                if selected && self.analysis_focus {
                    self.analysis_focus = false;
                } else if !selected {
                    self.select_studio_view(&ctx, panes, i == 4);
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        if self.web_controls() {
            super::super::react::views(&ctx, views, slots, current);
        }
        if !r.is_positive() {
            return;
        }
        r.min.x = views.right() + 2.;
        if let Some([lon, lat]) = point {
            let value = self.analysis_reading(self.active, [lon, lat]);
            let text = if r.width() > 260. {
                format!("{lat:.3}°, {lon:.3}°    {value}   {}", ph::X)
            } else if r.width() > 90. {
                format!("{value}   {}", ph::X)
            } else {
                ph::X.to_owned()
            };
            let hint = format!("Clear pinned readings · {lat:.3}°, {lon:.3}°  {value}");
            if arrange::control(ui, "Pinned reading", r, |ui, r| {
                presets::key_with_hint(ui, r, &text, "Clear pinned readings", false, &hint)
            })
            .clicked()
            {
                self.analysis_pin = None;
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app::lean_chrome) fn web_controls(&self) -> bool {
        self.layout_draft.is_none()
            && !self.embed
            && !self.tour.open
            && !self.obs_mode
    }

    pub(super) fn studio_ribbon(&mut self, ui: &mut Ui, mut r: Rect, station_on_bar: bool) {
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
        if station_on_bar && self.inset_active() && !self.detached(layout::Part::Station) {
            let station = r.with_max_x(r.left() + station::INSET_WIDTH);
            arrange::control(ui, "Station", station, |ui, r| self.inset_station(ui, r));
            r.min.x = station.right() + 8.;
            ui.painter()
                .vline(r.left(), r.y_range().shrink(4.), Stroke::new(1., c.border));
            r.min.x += 4.;
        }
        let national = self.lean_national_active() || self.comparing_forecast();
        // National already has a dedicated mosaic selector. In Dual and Quad
        // MRMS targets the active pane and the SPC outlook is a shared overlay.
        let available = |k: Tool| k != Tool::Mrms || !national;
        let pins: Vec<_> = self
            .settings
            .toolbar
            .pins
            .iter()
            .copied()
            .filter(|&k| available(k))
            .collect();
        let page = ctx.data(|d| d.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer")));
        let detail = !national
            && !self.inset_active()
            && (self.analysis_grid()
                || self.drawer.is_open()
                || self.forecast_tools.open
                || page.is_some()
                || ctx.content_rect().height() < 440.);
        let day = self.filters.outlook_day;
        let extra = detail || day != 0 || pins.len() < Tool::PINNABLE.len() - usize::from(national);
        let edit = r.with_min_x(r.right() - 92.);
        if self.settings.toolbar.library.current().is_some() && edit.left() - r.left() >= 285. {
            arrange::control(ui, "Tool set", r.with_max_x(edit.left()), |ui, r| {
                self.tool_ribbon(ui, r, page, detail)
            });
        } else {
            let (n, more) = fit(pins.len(), edit.left() - r.left(), extra);
            r.max.x = edit.left() - if more { MORE_WIDTH } else { 0. };
            // Leave the customization target fixed as contextual tools appear.
            let slots = r.with_max_x(r.right().min(r.left() + 192. * n as f32));
            #[cfg(target_arch = "wasm32")]
            if self.web_controls() {
                super::super::react::ribbon(&ctx, slots, edit);
            }
            for (i, &k) in pins[..n].iter().enumerate() {
                let cell = cells(slots, i, n);
                if i > 0 && group(k) != group(pins[i - 1]) {
                    ui.painter().vline(
                        cell.left(),
                        cell.y_range().shrink(14.),
                        Stroke::new(1., c.border),
                    );
                }
                arrange::control(ui, k.studio_label().1, cell, |ui, cell| {
                    self.studio_tool(ui, cell, k, false, page)
                });
            }
            if more {
                let tools = edit.with_min_x(r.right()).with_max_x(edit.left());
                self.studio_overflow(ui, tools, Some(&pins[n..]), page, detail);
            }
        }
        ui.painter().vline(
            edit.left(),
            edit.y_range().shrink(9.),
            Stroke::new(1., c.border),
        );
        let res = arrange::control(ui, "Customize", edit, |ui, edit| {
            let res = ui
                .interact(edit, ui.id().with("studio edit"), Sense::click())
                .named_hint("Edit top bar", "Edit layout or customize shortcuts · T")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let fg = highlight(ui, &res, false, c);
            shortcut(ui, edit, ph::SLIDERS_HORIZONTAL, "Customize", fg);
            res
        });
        if res.clicked() {
            toolbar::editor::request(&ctx);
        }
    }

    pub(in crate::app::lean_chrome) fn tool_ribbon(
        &mut self,
        ui: &mut Ui,
        mut r: Rect,
        page: Option<ControlsPage>,
        detail: bool,
    ) {
        use library::Action;
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
        let index = self.tool_index(&ctx);
        let lib = &self.settings.toolbar.library;
        let set = lib.current().unwrap();
        let tab = set.tab();
        let width = (r.width() - MORE_WIDTH).max(0.);
        let stack = r.with_max_x(r.left() + width.min(116.));
        let switch = ui
            .interact(stack, ui.id().with("tool set"), Sense::click())
            .named_hint(
                "Switch tool set",
                &format!("{} · {}   ▾", set.name, tab.name),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let fg = highlight(ui, &switch, true, c);
        let short = |s: &str, n: usize| {
            if s.chars().count() > n {
                format!(
                    "{}…",
                    s.chars().take(n.saturating_sub(1)).collect::<String>()
                )
            } else {
                s.to_owned()
            }
        };
        let p = ui.painter_at(stack);
        p.text(
            stack.center() - vec2(0., 10.),
            Align2::CENTER_CENTER,
            short(&set.name, 12),
            FontId::proportional(11.),
            c.text,
        );
        p.text(
            stack.center() + vec2(0., 9.),
            Align2::CENTER_CENTER,
            format!("{} {}", short(&tab.name, 10), ph::CARET_DOWN),
            FontId::proportional(13.),
            fg,
        );
        let mut switch_to = None;
        let popup = egui::Popup::from_toggle_button_response(&switch)
            .width(228.)
            .frame(national::surface().inner_margin(10))
            .show(|ui| {
                glacier::apply(ui);
                ui.set_width(212.);
                ui.spacing_mut().interact_size.y = 34.;
                if ui
                    .button("Midnight")
                    .named("Use Midnight toolbar")
                    .clicked()
                {
                    switch_to = Some((None, 0));
                    ui.close();
                }
                if ui
                    .button("Edit tool sets")
                    .named("Edit tool sets")
                    .clicked()
                {
                    library::request(&ctx);
                    ui.close();
                }
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 260.).max(90.))
                    .show(ui, |ui| {
                        for (i, s) in lib.sets.iter().enumerate() {
                            ui.separator();
                            ui.strong(&s.name);
                            for (j, t) in s.tabs.iter().enumerate() {
                                let on = lib.active == Some(i) && s.active == j;
                                if ui
                                    .selectable_label(on, &t.name)
                                    .named_toggle(&format!("Use {} / {}", s.name, t.name), on)
                                    .clicked()
                                {
                                    switch_to = Some((Some(i), j));
                                    ui.close();
                                }
                            }
                        }
                    });
            });
        if let Some(menu) = popup {
            self.mobile_occlusion.push(menu.response.rect);
        }
        r.min.x = stack.right();
        let more = r.with_min_x(r.right() - MORE_WIDTH);
        r.max.x = more.left();
        // Page long rows so even popup launchers have a stable anchor outside More.
        let items: Vec<_> = tab
            .items
            .iter()
            .filter_map(|k| library::lookup(&index, k))
            .filter(|e| {
                !(matches!(e.action, Action::Shortcut(Tool::Mrms))
                    && (self.lean_national_active() || self.comparing_forecast()))
            })
            .collect();
        let capacity = (r.width() / 94.) as usize;
        let mut start = 0;
        let mut count = items.len();
        if count > capacity {
            let per = ((r.width() - 46.) / 84.).floor().max(1.) as usize;
            let pages = count.div_ceil(per);
            let id = ui.id().with(("tool page", lib.active, set.active));
            let current = ctx
                .data(|d| d.get_temp::<usize>(id).unwrap_or(0))
                .min(pages - 1);
            let next = r.with_min_x(r.right() - 46.);
            if key(
                ui,
                next,
                &format!("{}/{} ›", current + 1, pages),
                "Next tool page",
                false,
            )
            .clicked()
            {
                ctx.data_mut(|d| d.insert_temp(id, (current + 1) % pages));
            }
            r.max.x = next.left();
            start = current * per;
            count = (count - start).min(per);
        }
        if count == 0
            && r.width() > 92.
            && key(
                ui,
                r.with_max_x(r.left() + r.width().min(158.)),
                "+ Add tools",
                "Add tools",
                false,
            )
            .clicked()
        {
            library::request(&ctx);
        }
        let slots = r.with_max_x(r.right().min(r.left() + count as f32 * 158.));
        for (i, e) in items[start..start + count].iter().enumerate() {
            let cell = cells(slots, i, count);
            arrange::control(ui, &format!("Tool · {}", e.name), cell, |ui, cell| {
                if let Action::Shortcut(k) = e.action {
                    self.studio_tool(ui, cell, k, false, page);
                    return;
                }
                let on = self.tool_active(e.action, page);
                let res = ui
                    .interact(cell, ui.id().with(&e.id), Sense::click())
                    .named_toggle_hint(&format!("Run {}", e.name), on, &e.name)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let color = highlight(ui, &res, on, c);
                let icon = if matches!(e.action, Action::Step(0)) && on {
                    ph::PAUSE
                } else {
                    e.icon
                };
                shortcut(
                    ui,
                    cell,
                    icon,
                    &short(&e.name, ((cell.width() - 8.) / 7.) as usize),
                    color,
                );
                match e.action {
                    Action::Replay => self.archive_menu(&res),
                    Action::Product if self.lean_national_active() || self.comparing_forecast() => {
                        if res.clicked() {
                            self.toast(ToastKind::Info, "Switch to local radar to use this tool.");
                        }
                    }
                    Action::Product => self.moment_menu(&res),
                    _ if res.clicked() => library::queue(&ctx, e.action),
                    _ => {}
                }
            });
        }
        self.studio_overflow(ui, more, None, page, detail);
        if let Some((active, tab)) = switch_to {
            let library = &mut self.settings.toolbar.library;
            library.active = active;
            if let Some(s) = library.current_mut() {
                s.active = tab;
            }
            self.settings_checked = None;
            self.request_settings_save();
            ctx.request_repaint();
        }
    }

    fn studio_overflow(
        &mut self,
        ui: &mut Ui,
        tools: Rect,
        overflow: Option<&[Tool]>,
        page: Option<ControlsPage>,
        detail: bool,
    ) {
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
        let button = arrange::control(ui, "More tools", tools, |ui, tools| {
            presets::key_with_hint(
                ui,
                tools,
                &format!("More {}", ph::CARET_DOWN),
                "Tools",
                false,
                "More tools",
            )
        });
        let popup = egui::Popup::from_toggle_button_response(&button)
            .width(232.)
            .gap(6.)
            .frame(
                egui::Frame::NONE
                    .fill(c.surface)
                    .inner_margin(8)
                    .corner_radius(13)
                    .stroke(Stroke::new(1., c.border)),
            )
            .show(|ui| {
                ui.set_width(216.);
                ui.spacing_mut().item_spacing.y = 2.;
                let height = (ctx.content_rect().height() - tools.bottom() - 32.).max(90.);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .id_salt("studio_tools")
                    .max_height(height)
                    .show(ui, |ui| {
                        let row =
                            |ui: &mut Ui| ui.allocate_space(vec2(ui.available_width(), 44.)).1;
                        let national = self.lean_national_active() || self.comparing_forecast();
                        // Overflow continues the user's ribbon in its saved order.
                        // Only the unpinned catalog is organized by category.
                        for &k in overflow.unwrap_or_default() {
                            let cell = row(ui);
                            self.studio_tool(ui, cell, k, true, page);
                        }
                        let unpinned: Vec<_> = Tool::PINNABLE
                            .into_iter()
                            .filter(|&k| {
                                (k != Tool::Mrms || !national)
                                    && (overflow.is_none()
                                        || !self.settings.toolbar.pins.contains(&k))
                            })
                            .collect();
                        for section in ["Weather", "Map & forecast", "Workspace"] {
                            let mut items = unpinned
                                .iter()
                                .copied()
                                .filter(|k| group(*k) == section)
                                .peekable();
                            if items.peek().is_some() {
                                ui.label(egui::RichText::new(section).small().color(c.muted()));
                            }
                            for k in items {
                                let cell = row(ui);
                                self.studio_tool(ui, cell, k, true, page);
                            }
                        }
                        // Detail stays accessible even when a drawer covers the station.
                        if detail {
                            let cell = row(ui);
                            self.studio_tool(ui, cell, Tool::Detail, true, page);
                        }
                        let day = self.filters.outlook_day;
                        if day != 0 {
                            ui.label("SPC outlook");
                            let cell = row(ui);
                            for d in 1..=3 {
                                if key(
                                    ui,
                                    cells(cell, d - 1, 3),
                                    &format!("Day {d}"),
                                    &format!("SPC outlook Day {d}"),
                                    day == d as u8,
                                )
                                .clicked()
                                {
                                    self.apply_palette(PaletteAction::SetOutlookDay(d as u8), &ctx);
                                    ui.close();
                                }
                            }
                        }
                    });
            });
        if let Some(menu) = popup {
            self.mobile_occlusion.push(menu.response.rect);
        }
    }

    fn tool_state(&self, k: Tool, page: Option<ControlsPage>) -> (bool, bool) {
        let on = match k {
            Tool::Layers => self.weather_layers.open,
            Tool::Forecast => self.forecast_tools.open,
            Tool::Places => self.lean_warnings.location_open,
            Tool::MapTools => self.map_tools_active(),
            Tool::Mrms => self.views[self.active]
                .fields_on
                .contains(&crate::render::FieldLayer::Mrms),
            Tool::Spc => self.filters.outlook_day != 0,
            Tool::Colors => matches!(page, Some(ControlsPage::MapColors { .. })),
            Tool::Detail => page == Some(ControlsPage::RadarDetail),
            Tool::Field => page == Some(ControlsPage::Field),
            // Settings owns all subpages except the dedicated tool panels.
            Tool::Controls => page.is_some_and(|page| {
                !matches!(
                    page,
                    ControlsPage::MapColors { .. }
                        | ControlsPage::RadarDetail
                        | ControlsPage::Field
                        | ControlsPage::Playback
                        | ControlsPage::WarningPreferences
                )
            }),
            _ => false,
        };
        let enabled = k != Tool::MapTools
            || !(self.comparing_forecast() || (self.drawer.is_open() && !self.forecast_tools.open));
        (on, enabled)
    }

    pub(super) fn studio_tool(
        &mut self,
        ui: &mut Ui,
        cell: Rect,
        k: Tool,
        menu: bool,
        page: Option<ControlsPage>,
    ) {
        let c = self.studio_ink();
        let (icon, word) = k.studio_label();
        let (on, enabled) = self.tool_state(k, page);
        #[cfg(target_arch = "wasm32")]
        if !menu {
            super::super::react::tool(
                k,
                on,
                enabled,
                k == Tool::Layers && self.weather_layer_count() > 0,
            );
        }
        let res = ui.interact(
            cell,
            ui.id().with(("tool", k)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let res = match k {
            #[cfg(target_arch = "wasm32")]
            Tool::Broadcast => res.named_hint("Broadcast", "Open Broadcast Mode in a new tab"),
            _ => res.named_toggle_hint(
                title(k),
                on,
                match k {
                    Tool::Layers => "Satellite, observations and forecast models",
                    Tool::Mrms => "Show or hide the combined MRMS radar image",
                    Tool::Spc => "Show or hide the SPC severe weather outlook",
                    Tool::Places => "Search for a location or check saved places",
                    Tool::Colors => "Change the basemap, radar colors and warning styles",
                    Tool::Forecast => "Local forecasts and outdoor planning",
                    Tool::Controls => "Change playback, layout and radar preferences",
                    Tool::Field => "GPS tracking, routes and offline maps",
                    Tool::MapTools if !enabled => "Close the open panel to use map tools",
                    Tool::MapTools => "Measure distance or draw a track",
                    _ => title(k),
                },
            ),
        };
        let fg = if enabled {
            highlight(ui, &res, on, c)
        } else {
            c.muted()
        };
        let painter = ui.painter_at(cell);
        if menu {
            painter.text(
                cell.left_center() + vec2(23., 0.),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(21.),
                fg,
            );
            painter.text(
                cell.left_center() + vec2(46., 0.),
                Align2::LEFT_CENTER,
                word,
                FontId::proportional(14.),
                fg,
            );
        } else {
            shortcut(ui, cell, icon, word, fg);
        }
        if k == Tool::Layers && self.weather_layer_count() > 0 {
            ui.painter()
                .circle_filled(cell.right_top() + vec2(-8., 9.), 3., c.accent);
        }
        if menu && on {
            label(
                ui,
                cell.with_min_x(cell.right() - 28.),
                ph::CHECK,
                16.,
                c.selection_green(),
            );
        }
        if enabled {
            if res.secondary_clicked() {
                toolbar::editor::request(ui.ctx());
            }
            if res
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                match k {
                    #[cfg(target_arch = "wasm32")]
                    Tool::Broadcast => {
                        // Open during the click, before the browser loses user activation.
                        let result = web_sys::window()
                            .and_then(|w| w.location().origin().ok())
                            .ok_or_else(|| "Browser address unavailable".to_owned())
                            .and_then(|origin| {
                                crate::platform::open_url(&format!("{origin}/broadcast/"))
                            });
                        if let Err(error) = result {
                            self.toast(ToastKind::Error, error);
                        }
                    }
                    _ => queue_shortcut(ui.ctx(), k),
                }
                if menu && ui.stack().iter().any(|s| s.kind() == Some(egui::UiKind::Popup)) {
                    ui.close();
                }
            }
        }
    }

    pub(in crate::app::lean_chrome) fn desktop_playback(
        &mut self,
        ui: &mut Ui,
        width: f32,
        page: &mut Option<ControlsPage>,
    ) {
        let national = self.lean_national_active() || self.comparing_forecast();
        if national
            || (self.chrome_rect.height() < 420.
                && (page.is_some() || self.forecast_tools.open || self.map_tools_active()))
        {
            ui.allocate_space(vec2(1., 0.));
            return;
        }
        let linked = self.analysis_grid();
        let inset = self.inset_active();
        let span = (width - 16.).clamp(
            1.,
            if inset {
                568.
            } else if linked {
                670.
            } else {
                788.
            },
        );
        let (_, mut r) = ui.allocate_space(vec2(span, 56.));
        if linked {
            let steps = r.with_max_x(r.left() + 88.);
            presets::frame(ui, steps);
            for (i, (name, glyph, step)) in [
                ("Previous scan in linked panes", ph::SKIP_BACK, -1),
                ("Next scan in linked panes", ph::SKIP_FORWARD, 1),
            ]
            .into_iter()
            .enumerate()
            {
                if key(ui, cells(steps, i, 2), glyph, name, false).clicked() {
                    self.views[self.active].timeline.step(step);
                }
            }
            r.min.x = steps.right() + 5.;
        } else if !inset {
            let legend = r.with_max_x(r.left() + (r.width() * 0.46).min(244.));
            if self.floating_legend() {
                self.product_legend(ui, legend);
            } else {
                // Harbor and the original workspaces already have a full-width color legend.
                presets::frame(ui, legend);
                self.product_strip(
                    ui,
                    legend,
                    false,
                    self.settings.layout == Beacon && legend.width() >= 240.,
                );
            }
            r.min.x = legend.right() + 8.;
        }
        arrange::control(ui, "Playback", r, |ui, r| self.loop_line(ui, r, page));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clearline_reserves_more_only_when_needed() {
        assert_eq!(fit(10, 780., false), (10, false));
        assert_eq!(fit(10, 779., false), (9, true));
        assert_eq!(fit(10, 856., true), (10, true));
        assert_eq!(fit(9, 720., false), (9, false));
        assert_eq!(fit(9, 719., false), (8, true));
        assert_eq!(fit(9, 796., true), (9, true));
        assert_eq!(fit(8, 640., false), (8, false));
        assert_eq!(fit(8, 639., false), (7, true));
        assert_eq!(fit(8, 716., true), (8, true));
        assert_eq!(fit(3, 156., true), (1, true));
        assert_eq!(fit(0, 100., true), (0, true));
    }
}
