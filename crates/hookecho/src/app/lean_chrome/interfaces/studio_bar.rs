//! Studio keeps view changes above a customizable row of labeled shortcuts.
use super::*;
use crate::settings::ToolbarKey as Tool;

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

// Keep the label with its icon. Reserve overflow only when it has content.
fn fit(pins: usize, width: f32, extra: bool) -> (usize, bool) {
    const PIN: f32 = 112.;
    if !extra && width >= PIN * pins as f32 {
        (pins, false)
    } else {
        (pins.min(((width - 88.) / PIN) as usize), true)
    }
}

// Static examples, independent of the active site, timeline and network.
// Keep the source textures across frames just as the phone picker does.
type Samples = [Option<egui::TextureHandle>; 6];

fn film_frame(ui: &Ui, r: Rect, panes: usize, wipe: bool, images: &mut Samples) {
    let cols = if panes >= 2 { 2 } else { 1 };
    let rows = if panes == 4 { 2 } else { 1 };
    for i in 0..panes.max(1) {
        let col = cells(r, i % cols, cols);
        let h = r.height() / rows as f32;
        let tile = Rect::from_min_size(
            col.min + vec2(0., h * (i / cols) as f32),
            vec2(col.width(), h),
        );
        let source = if panes == 0 { 5 } else { i };
        super::super::setup::Setup::archive(ui, tile.shrink(0.5), source, &mut images[source]);
    }
    if wipe {
        ui.painter()
            .vline(r.center().x, r.y_range(), Stroke::new(2., Color32::WHITE));
        ui.painter().circle_filled(r.center(), 3., Color32::WHITE);
    }
}

impl HookEchoApp {
    pub(in crate::app) fn studio_ink(&self) -> crate::workspace_style::Ink {
        let mut c = active();
        if self.settings.colorway == Colorway::Signal {
            c.bg = Color32::from_rgb(9, 18, 29);
            c.surface = Color32::from_rgb(17, 31, 45);
            c.accent = Color32::from_rgb(255, 223, 135);
            c.border = Color32::from_rgb(46, 65, 84);
        }
        c
    }

    pub(super) fn studio_navigation(&mut self, root: &mut Ui, show_panel: bool, alert: bool) {
        let ctx = root.ctx().clone();
        let c = self.studio_ink();
        let w = root.available_width();
        let split = w < 820.;
        let short = ctx.content_rect().height() < 600.;
        let header = if short { 44. } else { 56. };
        let tabs = if split { 40. } else { 0. };
        let ribbon = if short { 44. } else { 68. };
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
                    logo(ui, r, c.text);
                    r.min.x += 145.;
                }
                if alert {
                    let mut right = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(r)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    glacier::apply(&mut right);
                    let alerts = self.lean_warning_button(&mut right, w < 680.);
                    self.tour_anchors.alerts = Some(alerts.rect);
                    r.max.x = alerts.rect.left() - 7.;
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

                let panel_width = if show_panel { 42. } else { 0. };
                let room = r.width() - panel_width - if split { 0. } else { 336. };
                let actions = r.with_min_x(r.right() - room.clamp(188., 466.));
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
                let views = if split {
                    full.with_min_y(top.bottom())
                        .with_max_y(top.bottom() + tabs)
                        .shrink2(vec2(pad, 0.))
                } else {
                    r.with_min_y(top.top()).with_max_y(top.bottom())
                };
                let band = full.with_min_y(top.bottom() + tabs);
                ui.painter().rect_filled(band, 0, c.surface);
                for y in [band.top(), band.bottom() - 0.5] {
                    ui.painter()
                        .hline(full.x_range(), y, Stroke::new(1., c.border));
                }
                self.studio_views(ui, views);
                self.studio_ribbon(ui, band.shrink2(vec2(pad, 2.)));
            });
        self.mobile_occlusion.push(bar.response.rect);
    }

    fn studio_views(&mut self, ui: &mut Ui, mut r: Rect) {
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
        let prism = self.settings.layout == Prism;
        let national = self.lean_national_active() || self.comparing_forecast();
        let analysis = self.analysis_grid();
        let point = self.analysis_pin.filter(|_| self.interface_pin_enabled());
        let slots = if prism { 5 } else { 4 };
        let width = (r.width() - if point.is_some() { 42. } else { 0. }).min(slots as f32 * 134.);
        let id = Id::new("Studio filmstrip");
        let mut images = ctx
            .data_mut(|d| d.remove_temp::<Samples>(id))
            .unwrap_or_default();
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
        for (i, (panes, word, name, hint)) in [
            (1, "Local", "Local radar", "Show one radar station"),
            (
                0,
                "National",
                "National Overview",
                "See combined U.S. radar and forecasts",
            ),
            (
                2,
                "Dual Pane",
                "Dual Pane",
                "Compare two linked radar products side by side",
            ),
            (
                4,
                "Quad Pane",
                "Quad Pane",
                "Compare four linked radar products in a grid",
            ),
            (
                2,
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
            let res = ui
                .interact(cell, ui.id().with(name), Sense::click())
                .named_toggle_hint(name, selected, hint)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let hot = res.hovered() || res.has_focus();
            let painter = ui.painter_at(cell);
            let card = Rect::from_center_size(
                cell.center(),
                vec2(cell.width() - 4., (cell.height() - 4.).min(44.)),
            );
            if selected || hot {
                painter.rect(
                    card,
                    7,
                    if selected {
                        c.bg.lerp_to_gamma(c.accent, 0.12)
                    } else {
                        c.selected()
                    },
                    Stroke::new(
                        1.,
                        if res.has_focus() {
                            c.accent
                        } else if selected {
                            c.bg.lerp_to_gamma(c.accent, 0.4)
                        } else {
                            c.border
                        },
                    ),
                    StrokeKind::Inside,
                );
            }
            let size = if cell.width() >= 106. { 14. } else { 12. };
            let ink = if selected {
                c.accent
            } else if hot {
                c.text
            } else {
                c.muted()
            };
            let label = if cell.width() < 72. {
                word.replace(' ', "\n")
            } else {
                word.to_owned()
            };
            let text = painter.layout_no_wrap(label, FontId::proportional(size), ink);
            // Keep the complete label even when a sidebar or pin leaves little space.
            let w = (card.width() - text.size().x - 20.).min(42.);
            let mut center = card.center();
            if w >= 24. {
                let thumb = Rect::from_center_size(
                    card.left_center() + vec2(6. + w * 0.5, 0.),
                    vec2(w, (card.height() - 10.).min(w * 0.8)),
                );
                film_frame(ui, thumb, panes, i == 4, &mut images);
                if selected {
                    painter.rect_stroke(thumb, 5, Stroke::new(1., c.accent), StrokeKind::Outside);
                }
                center.x = (thumb.right() + card.right()) * 0.5;
            }
            painter.galley(center - text.size() * 0.5, text, ink);
            if res.clicked() && (!selected || self.analysis_focus) {
                self.finish_map_tools();
                self.weather_layers.open = false;
                ctx.data_mut(|d| d.remove::<ControlsPage>(Id::new("lightweight_controls_drawer")));
                match panes {
                    0 => self.open_lean_national(&ctx),
                    1 if analysis => self.apply_interface(&ctx, Sweep),
                    1 => self.open_lean_radar(&ctx),
                    _ => self.prism_count(&ctx, panes, i == 4),
                }
                self.sync_weather_layers(&ctx);
                ctx.request_repaint();
            }
        }
        ctx.data_mut(|d| d.insert_temp(id, images));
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
            if presets::key_with_hint(ui, r, &text, "Clear pinned readings", false, &hint).clicked()
            {
                self.analysis_pin = None;
            }
        }
    }

    fn studio_ribbon(&mut self, ui: &mut Ui, mut r: Rect) {
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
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
            && (self.analysis_grid()
                || self.drawer.is_open()
                || self.forecast_tools.open
                || page.is_some()
                || ctx.content_rect().height() < 440.);
        let day = self.filters.outlook_day;
        let extra = detail || day != 0 || pins.len() < Tool::PINNABLE.len() - usize::from(national);
        let edit = r.with_min_x(r.right() - if r.width() >= 900. { 118. } else { 99. });
        let (n, more) = fit(pins.len(), edit.left() - r.left(), extra);
        r.max.x = edit.left() - if more { 88. } else { 0. };
        // Keep targets stationary as context tools (e.g. SPC days) appear.
        let slots = if !more && fit(n, r.width(), true).0 == n {
            r.with_max_x(r.right() - 88.)
        } else {
            r
        };
        let slots = slots.with_max_x(slots.right().min(slots.left() + 192. * n as f32));
        for (i, &k) in pins[..n].iter().enumerate() {
            self.studio_tool(ui, cells(slots, i, n), k, false, page);
        }
        if more {
            let tools = edit.with_min_x(r.right()).with_max_x(edit.left());
            self.studio_overflow(ui, tools, &pins[n..], page, detail);
        }
        ui.painter().vline(
            edit.left(),
            edit.y_range().shrink(9.),
            Stroke::new(1., c.border),
        );
        let res = ui
            .interact(edit, ui.id().with("studio edit"), Sense::click())
            .named_hint("Edit top bar", "Show, hide or reorder shortcuts · T")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if res.hovered() || res.has_focus() {
            ui.painter().rect_filled(edit.shrink(3.), 7, c.selected());
        }
        ui.painter().text(
            edit.center(),
            Align2::CENTER_CENTER,
            format!("{}  Edit bar", ph::SLIDERS_HORIZONTAL),
            FontId::proportional(14.),
            c.accent,
        );
        if res.clicked() {
            toolbar::editor::request(&ctx);
        }
    }

    fn studio_overflow(
        &mut self,
        ui: &mut Ui,
        tools: Rect,
        overflow: &[Tool],
        page: Option<ControlsPage>,
        detail: bool,
    ) {
        let ctx = ui.ctx().clone();
        let c = self.studio_ink();
        let button = presets::key_with_hint(
            ui,
            tools,
            &format!("More {}", ph::CARET_DOWN),
            "Tools",
            false,
            "More tools",
        );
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
                            |ui: &mut Ui| ui.allocate_space(vec2(ui.available_width(), 41.)).1;
                        let national = self.lean_national_active() || self.comparing_forecast();
                        let unpinned = Tool::PINNABLE.into_iter().filter(|&k| {
                            (k != Tool::Mrms || !national)
                                && !self.settings.toolbar.pins.contains(&k)
                        });
                        let keys: Vec<_> = overflow.iter().copied().chain(unpinned).collect();
                        for k in keys {
                            let cell = row(ui);
                            self.studio_tool(ui, cell, k, true, page);
                        }
                        // Detail stays accessible even when a drawer covers the station.
                        if detail {
                            let cell = row(ui);
                            self.studio_tool(ui, cell, Tool::Detail, true, page);
                        }
                        let day = self.filters.outlook_day;
                        if day != 0 {
                            ui.label("Storm outlook");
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

    fn studio_tool(
        &mut self,
        ui: &mut Ui,
        cell: Rect,
        k: Tool,
        menu: bool,
        page: Option<ControlsPage>,
    ) {
        let c = self.studio_ink();
        let (icon, word) = k.studio_label();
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
        let res = ui
            .interact(
                cell,
                ui.id().with(("tool", k)),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .named_toggle_hint(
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
            );
        let hot = res.hovered() || res.has_focus();
        if hot || on {
            ui.painter().rect_filled(cell.shrink(2.), 8, c.selected());
        }
        let fg = if !enabled {
            c.muted()
        } else if hot || on {
            c.accent
        } else {
            c.text
        };
        if menu {
            label(
                ui,
                cell.shrink2(vec2(10., 0.)),
                icon,
                18.,
                if on { c.secondary } else { fg },
            );
            label(ui, cell.with_min_x(cell.left() + 35.), word, 14., fg);
        } else {
            let compact = cell.height() <= 44.;
            let painter = ui.painter_at(cell);
            painter.text(
                cell.center() - vec2(0., if compact { 8. } else { 11. }),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(if compact { 17. } else { 22. }),
                if enabled { c.accent } else { fg },
            );
            painter.text(
                cell.center() + vec2(0., if compact { 10. } else { 14. }),
                Align2::CENTER_CENTER,
                word,
                FontId::proportional(if compact { 12. } else { 14. }),
                fg,
            );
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
                c.secondary,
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
                queue_shortcut(ui.ctx(), k);
                if menu {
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
        let span = (width - 16.).clamp(1., if linked { 670. } else { 788. });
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
        } else {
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
        self.loop_line(ui, r, page);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filmstrip_uses_the_right_archive_tiles_and_reuses_textures() {
        let ctx = Context::default();
        let mut images = Samples::default();
        let frame = Rect::from_min_size(pos2(10., 10.), vec2(42., 32.));
        for (count, wipe, expected) in [
            (1, false, &[0][..]),
            (0, false, &[5]),
            (2, false, &[0, 1]),
            (4, false, &[0, 1, 2, 3]),
            (2, true, &[0, 1]),
        ] {
            let output = ctx.run_ui(Default::default(), |ui| {
                film_frame(ui, frame, count, wipe, &mut images);
            });
            let mut tiles = Vec::new();
            for item in &output.shapes {
                if let egui::Shape::Rect(tile) = &item.shape {
                    if tile.brush.is_some() {
                        assert!(frame.contains_rect(tile.rect));
                        tiles.push(tile.fill_texture_id());
                    }
                }
            }
            let ids: Vec<_> = expected
                .iter()
                .map(|&i: &usize| images[i].as_ref().unwrap().id())
                .collect();
            assert_eq!(tiles, ids);
            if wipe {
                assert!(output.textures_delta.set.is_empty());
            }
        }
    }

    #[test]
    fn studio_keeps_labels_and_reserves_more_only_when_needed() {
        assert_eq!(fit(9, 1008., false), (9, false));
        assert_eq!(fit(9, 1007., false), (8, true));
        assert_eq!(fit(9, 1096., true), (9, true));
        assert_eq!(fit(8, 896., false), (8, false));
        assert_eq!(fit(8, 895., false), (7, true));
        assert_eq!(fit(8, 984., true), (8, true));
        assert_eq!(fit(3, 200., true), (1, true));
        assert_eq!(fit(0, 100., true), (0, true));
    }
}
