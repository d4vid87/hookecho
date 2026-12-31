use super::*;
use inspector::title;

#[derive(Default)]
pub(super) struct Outcome {
    pub dragging: bool,
    pub changed: bool,
    pub invalid: bool,
    pub target: Option<Item>,
    movement: Option<(Item, Destination)>,
    pin: Option<Item>,
    select: Option<Item>,
}

struct Group {
    rect: Rect,
    tabs: Vec<Item>,
    active: usize,
}
fn minimum(node: &Node) -> egui::Vec2 {
    match node {
        Node::Group { tabs, .. } if tabs.contains(&MAP) => vec2(320., 220.),
        Node::Group { tabs, .. } => vec2(
            218.,
            if tabs.contains(&Item::Panel(Tab::History)) {
                140.
            } else {
                102.
            },
        ),
        Node::Split {
            children,
            horizontal,
            ..
        } => {
            let (a, b) = (minimum(&children[0]), minimum(&children[1]));
            let axis = usize::from(!horizontal);
            let mut m = a.max(b);
            m[axis] = a[axis] + b[axis] + 5.;
            m
        }
    }
}
struct Frame<'a> {
    id: Id,
    edit: bool,
    live: bool,
    index: &'a [library::Entry],
    groups: Vec<Group>,
    result: Outcome,
}
impl Frame<'_> {
    fn split(&mut self, ui: &Ui, node: &mut Node, rect: Rect, path: u32) {
        match node {
            Node::Group { tabs, active } => self.groups.push(Group {
                rect,
                tabs: tabs.clone(),
                active: *active,
            }),
            Node::Split {
                children,
                horizontal,
                share,
            } => {
                let axis = usize::from(!*horizontal);
                let len = (rect.size()[axis] - 5.).max(1.);
                let a = minimum(&children[0])[axis];
                let b = minimum(&children[1])[axis];
                let scale = (len / (a + b)).min(1.);
                let min = a * scale;
                let max = (len - b * scale).max(min);
                let start = rect.min[axis];
                let mut pos = (len * *share).clamp(min, max);
                let mut handle = rect;
                handle.min[axis] = start + pos;
                handle.max[axis] = start + pos + 5.;
                let response = ui
                    .interact(handle, self.id.with(("split", path)), Sense::drag())
                    .on_hover_cursor(if *horizontal {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                let dragging = response.dragged();
                self.result.dragging |= dragging;
                if dragging || response.drag_stopped() {
                    self.result.changed = true;
                    if let Some(p) = response.interact_pointer_pos() {
                        let next = (p[axis] - start - 2.5).clamp(min, max);
                        if self.live || !dragging {
                            *share = (next / len).clamp(0.01, 0.99);
                            pos = next;
                        }
                        handle.min[axis] = start + next;
                        handle.max[axis] = start + next + 5.;
                    }
                }
                let c = active();
                let color = if dragging || response.hovered() {
                    c.selection_green()
                } else {
                    c.border
                };
                ui.painter().rect_filled(handle, 0, color);
                let mut first = rect;
                first.max[axis] = start + pos;
                let mut second = rect;
                second.min[axis] = start + pos + 5.;
                self.split(ui, &mut children[0], first, path * 2);
                self.split(ui, &mut children[1], second, path * 2 + 1);
            }
        }
    }
    fn drop_zone(&mut self, ui: &Ui, area: Rect, target: &Item, tab: bool) {
        if !self.edit {
            return;
        }
        let source = egui::DragAndDrop::payload::<Item>(ui.ctx())
            .map(|item| item.as_ref().clone())
            .or_else(|| {
                egui::DragAndDrop::payload::<Tool>(ui.ctx())
                    .map(|tool| Item::Control(library::shortcut_id(*tool)))
            });
        let Some(source) = source else {
            return;
        };
        let Some(p) = ui.ctx().pointer_hover_pos().filter(|p| area.contains(*p)) else {
            return;
        };
        if &source == target {
            return;
        }
        let d = (p - area.min) / area.size();
        let mut preview = area;
        let dest = if tab || (*target != MAP && d.x.min(1. - d.x).min(d.y).min(1. - d.y) > 0.24) {
            Destination::With(target.clone())
        } else {
            let edge = if d.x.min(1. - d.x) < d.y.min(1. - d.y) {
                if d.x < 0.5 {
                    preview.max.x = area.center().x;
                    Edge::Left
                } else {
                    preview.min.x = area.center().x;
                    Edge::Right
                }
            } else if d.y < 0.5 {
                preview.max.y = area.center().y;
                Edge::Top
            } else {
                preview.min.y = area.center().y;
                Edge::Bottom
            };
            Destination::Beside(target.clone(), edge)
        };
        let c = active().selection_green();
        ui.ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                self.id.with("highlight"),
            ))
            .rect(
                preview.shrink(1.),
                4,
                c.gamma_multiply(0.21),
                Stroke::new(2., c),
                StrokeKind::Inside,
            );
        if ui.input(|i| i.pointer.any_released()) {
            self.result.movement = Some((source, dest));
        }
    }

    fn menu(&mut self, ui: &mut Ui, item: &Item, pinned: bool) {
        ui.menu_button(ph::DOTS_THREE, |ui| {
            if ui
                .button(if pinned { "Unpin tab" } else { "Pin tab" })
                .clicked()
            {
                self.result.pin = Some(item.clone());
                ui.close();
            }
            ui.add_enabled_ui(!pinned, |ui| {
                let mut action = |ui: &mut Ui, label: &str, to: Destination| {
                    if ui.button(label).clicked() {
                        self.result.movement = Some((item.clone(), to));
                        ui.close();
                    }
                };
                action(ui, "Float", Destination::Float);
                for (edge, name) in [
                    (Edge::Left, "left"),
                    (Edge::Right, "right"),
                    (Edge::Top, "top"),
                    (Edge::Bottom, "bottom"),
                ] {
                    action(ui, &format!("Dock {name}"), Destination::Beside(MAP, edge));
                    if edge != Edge::Top {
                        action(ui, &format!("{name} drawer"), Destination::Drawer(edge));
                    }
                }
                action(ui, "Close tab", Destination::Close);
            });
        })
        .response
        .named("Tab options");
    }

    fn group(
        &mut self,
        app: &mut HookEchoApp,
        ui: &mut Ui,
        group: Group,
        dock: &Dock,
        t: &Template,
        compact: bool,
    ) {
        let c = app.studio_ink();
        let full = group.rect;
        if full.width() < 55. || full.height() < 45. {
            return;
        }
        let current = &group.tabs[group.active];
        let pinned = dock.pinned.contains(current);
        let mut row = full.with_max_y(full.top() + 32.);
        ui.painter().rect_filled(full, 0, c.bg);
        ui.painter()
            .hline(row.x_range(), row.bottom(), Stroke::new(1., c.border));
        let mut bar = child_ui(ui, row, self.id.with(("bar", &group.tabs[0])));
        bar.spacing_mut().item_spacing.x = 2.;
        bar.spacing_mut().interact_size.y = 26.;
        bar.spacing_mut().button_padding.x = 4.;
        let width = if self.edit { 114. } else { 32. };
        if row.width() > width + 55. {
            row.max.x -= width;
            let mut tools = child_ui(
                &mut bar,
                full.with_min_x(row.right()).with_max_y(row.bottom()),
                self.id.with(("buttons", current)),
            );
            tools.horizontal_centered(|ui| {
                let max_id = editor(t).with("max");
                let zoom = expanded(ui.ctx(), t);
                if ui
                    .button(if zoom { ph::ARROWS_IN } else { ph::ARROWS_OUT })
                    .named(if zoom {
                        "Restore panels"
                    } else {
                        "Maximize panel"
                    })
                    .clicked()
                {
                    ui.data_mut(|d| {
                        if zoom {
                            d.remove::<Item>(max_id);
                        } else {
                            d.insert_temp(max_id, current.clone());
                        }
                    });
                }
                if self.edit {
                    if ui.button(ph::PLUS).named("Add to this group").clicked() {
                        self.result.target = Some(current.clone());
                    }
                    self.menu(ui, current, pinned);
                    if ui
                        .add_enabled(!pinned, egui::Button::new(ph::X))
                        .named("Close tab")
                        .clicked()
                    {
                        self.result.movement = Some((current.clone(), Destination::Close));
                    }
                }
            });
        }
        let mut strip = child_ui(&mut bar, row, self.id.with(("tabs", &group.tabs[0])));
        let count = group.tabs.len();
        let too_many = row.width() < count as f32 * 78.;
        let tab_name = |item: &Item| {
            let text = match item {
                Item::Panel(Tab::Products) if app.lean_national_active() => "National controls",
                Item::Panel(Tab::Playback | Tab::History) if app.lean_national_active() => {
                    "Model playback"
                }
                _ => title(item, self.index),
            };
            if dock.pinned.contains(item) {
                format!("{} {text}", ph::PUSH_PIN)
            } else {
                text.to_string()
            }
        };
        let labels: Vec<_> = group.tabs.iter().map(tab_name).collect();
        if too_many {
            if self.edit && !pinned {
                let grip = strip
                    .interact(
                        row.with_max_x(row.left() + 24.),
                        strip.id().with("drag"),
                        Sense::drag(),
                    )
                    .named("Drag tab")
                    .on_hover_cursor(egui::CursorIcon::Grab);
                label(&strip, grip.rect, ph::DOTS_SIX_VERTICAL, 17., c.text);
                grip.dnd_set_drag_payload(current.clone());
                row.min.x += 24.;
            }
            let mut popup = child_ui(&mut strip, row, self.id.with(("choices", current)));
            egui::ComboBox::from_id_salt("Panel")
                .width(row.width() - 4.)
                .selected_text(&labels[group.active])
                .show_ui(&mut popup, |ui| {
                    for (i, tab) in group.tabs.iter().enumerate() {
                        if ui.selectable_label(i == group.active, &labels[i]).clicked() {
                            self.result.select = Some(tab.clone());
                        }
                    }
                });
            self.drop_zone(ui, row, current, true);
        } else {
            let tabs = row.with_max_x(row.right().min(row.left() + count as f32 * 102.));
            for (i, item) in group.tabs.iter().enumerate() {
                let cell = cells(tabs, i, count);
                let drag = self.edit && !dock.pinned.contains(item);
                let response = strip
                    .interact(
                        cell,
                        strip.id().with(item),
                        if drag {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        },
                    )
                    .named_toggle(&labels[i], i == group.active)
                    .on_hover_cursor(if drag {
                        egui::CursorIcon::Grab
                    } else {
                        egui::CursorIcon::PointingHand
                    });
                if response.clicked() {
                    self.result.select = Some(item.clone());
                }
                if drag {
                    response.dnd_set_drag_payload(item.clone());
                }
                let fg = studio_bar::highlight(&strip, &response, i == group.active, c);
                strip.painter_at(cell).text(
                    cell.center(),
                    Align2::CENTER_CENTER,
                    &labels[i],
                    FontId::proportional(13.),
                    fg,
                );
                self.drop_zone(ui, cell, item, true);
            }
            if row.right() > tabs.right() {
                self.drop_zone(ui, row.with_min_x(tabs.right()), current, true);
            }
        }
        let area = full.with_min_y(row.bottom());
        let body = area.shrink2(vec2(8., 4.));
        if body.width() > 110. && body.height() > 24. {
            let mut content = child_ui(ui, body, self.id.with(("body", current)));
            content.visuals_mut().override_text_color = Some(c.text);
            self.content(app, &mut content, current, dock);
        }
        if !compact {
            self.drop_zone(ui, area, current, false);
        }
    }
}

fn reserve(root: &mut Ui, map: Rect, id: Id) {
    let r = root.available_rect_before_wrap();
    for (size, panel) in [
        (map.left() - r.left(), egui::Panel::left(id.with("left"))),
        (
            r.right() - map.right(),
            egui::Panel::right(id.with("right")),
        ),
        (map.top() - r.top(), egui::Panel::top(id.with("top"))),
        (
            r.bottom() - map.bottom(),
            egui::Panel::bottom(id.with("bottom")),
        ),
    ] {
        if size > 0.1 {
            panel
                .exact_size(size)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE)
                .show(root, |_| {});
        }
    }
}

impl Frame<'_> {
    fn content(&mut self, app: &mut HookEchoApp, ui: &mut Ui, item: &Item, dock: &Dock) {
        let r = ui.max_rect();
        ui.expand_to_include_rect(r);
        match item {
            Item::Panel(Tab::Map) => {}
            Item::Panel(Tab::Playback | Tab::Products | Tab::History)
                if app.lean_national_active() =>
            {
                ui.data_mut(|d| d.insert_temp(Id::new("desktop national in dock"), true));
                egui::ScrollArea::vertical()
                    .show(ui, |ui| app.lean_national_panel(ui, r, r.width(), false));
            }
            Item::Panel(tab) => {
                if matches!(tab, Tab::Scale | Tab::Colors) {
                    ui.data_mut(|d| d.insert_temp(Id::new(SCALE), true));
                }
                if self.index.is_empty() || !self.controls(app, ui, *tab, dock) {
                    app.panel_body(ui, *tab);
                }
            }
            Item::Control(key) => self.command(app, ui, key),
        }
    }
    fn command(&self, app: &mut HookEchoApp, ui: &mut Ui, id: &str) {
        use library::Action;
        match id {
            "timeline" => {
                app.scrub_line(ui, ui.max_rect());
                return;
            }
            "speed" => {
                egui::ScrollArea::vertical().show(ui, |ui| app.lean_loop_controls(ui));
                return;
            }
            "source" | "tilt" => {
                let (source, angle) = app.radar_values();
                if ui
                    .button(if id == "source" {
                        format!("Source   {source}")
                    } else {
                        format!("Tilt   {angle}")
                    })
                    .clicked()
                {
                    library::queue(ui.ctx(), Action::Page(ControlsPage::RadarDetail));
                }
                return;
            }
            "filter" => {
                if ui.button("Filter").clicked() {
                    open_colors(ui.ctx(), app.views[app.active].moment);
                }
                return;
            }
            _ => {}
        }
        let Some(entry) = library::lookup(self.index, id) else {
            ui.label("Control unavailable");
            return;
        };
        let button = ui.button(format!("{}  {}", entry.icon, entry.name));
        match entry.action {
            Action::Product => app.moment_menu(&button),
            Action::Replay => app.archive_menu(&button),
            Action::Shortcut(k) if button.clicked() => queue_shortcut(ui.ctx(), k),
            action if button.clicked() => library::queue(ui.ctx(), action),
            _ => {}
        }
    }
    fn controls(&mut self, app: &mut HookEchoApp, ui: &mut Ui, tab: Tab, dock: &Dock) -> bool {
        let ids: Vec<String> = match tab {
            Tab::Views => [
                "menu.radar",
                "menu.national",
                "menu.dual",
                "menu.quad",
                "menu.flat",
                "menu.raised",
                "menu.zoom-in",
                "menu.zoom-out",
                "menu.reading",
                "menu.gps",
            ]
            .map(String::from)
            .into(),
            Tab::Station => [
                "menu.sites",
                "menu.warnings",
                "action.GoLive",
                "menu.replay",
                "source",
                "tilt",
                "filter",
            ]
            .map(String::from)
            .into(),
            Tab::Playback => [
                "menu.back",
                "menu.play",
                "menu.next",
                "menu.restart",
                "timeline",
                "speed",
            ]
            .map(String::from)
            .into(),
            Tab::Products => self
                .index
                .iter()
                .filter(|e| {
                    matches!(
                        e.action,
                        library::Action::Palette(PaletteAction::SetMoment(..))
                    )
                })
                .map(|e| e.id.clone())
                .collect(),
            Tab::Tools => {
                let mut keys = app.settings.toolbar.pins.clone();
                keys.extend(
                    Tool::PINNABLE
                        .into_iter()
                        .filter(|k| !app.settings.toolbar.pins.contains(k)),
                );
                keys.into_iter()
                    .map(library::shortcut_id)
                    .chain(std::iter::once("tool.Broadcast".into()))
                    .collect()
            }
            _ => return false,
        };
        let items = dock.items();
        let full = ids
            .iter()
            .all(|id| !items.contains(&Item::Control(id.clone())));
        if !self.edit && full {
            return false;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 32.;
                ui.horizontal_wrapped(|ui| {
                    for key in ids {
                        let item = Item::Control(key.clone());
                        if items.contains(&item) {
                            continue;
                        }
                        if self.edit {
                            let res = ui
                                .add(
                                    egui::Button::new(format!(
                                        "{} {}",
                                        ph::DOTS_SIX_VERTICAL,
                                        title(&item, self.index)
                                    ))
                                    .sense(Sense::drag()),
                                )
                                .on_hover_cursor(egui::CursorIcon::Grab);
                            res.dnd_set_drag_payload(item);
                        } else if key == "timeline" {
                            let (_, r) =
                                ui.allocate_space(vec2(ui.available_width().max(144.), 34.));
                            app.scrub_line(ui, r);
                        } else if key == "speed" {
                            if ui.button("Speed").clicked() {
                                library::queue(
                                    ui.ctx(),
                                    library::Action::Page(ControlsPage::Playback),
                                );
                            }
                        } else {
                            self.command(app, ui, &key);
                        }
                    }
                });
            });
        true
    }
    fn drawers(&mut self, app: &mut HookEchoApp, root: &mut Ui, dock: &Dock) {
        let id = self.id.with("drawer");
        let mut current = root.data(|d| d.get_temp::<Item>(id));
        for edge in [Edge::Left, Edge::Right, Edge::Bottom] {
            if !dock.drawers.iter().any(|(_, e)| *e == edge) {
                continue;
            }
            let panel = |id| match edge {
                Edge::Left => egui::Panel::left(id),
                Edge::Right => egui::Panel::right(id),
                _ => egui::Panel::bottom(id),
            };
            let bottom = edge == Edge::Bottom;
            let strip = panel(id.with(edge as u8))
                .exact_size(if bottom { 34. } else { 88. })
                .resizable(false)
                .frame(egui::Frame::NONE.fill(active().bg))
                .show(root, |ui| {
                    let buttons = |ui: &mut Ui| {
                        for (item, _) in dock.drawers.iter().filter(|(_, e)| *e == edge) {
                            let active = current.as_ref() == Some(item);
                            let r = ui.add_sized(
                                [84., 30.],
                                egui::Button::selectable(active, title(item, self.index))
                                    .truncate()
                                    .sense(Sense::click_and_drag()),
                            );
                            if self.edit {
                                r.dnd_set_drag_payload(item.clone());
                            }
                            if r.clicked() {
                                current = (!active).then(|| item.clone());
                            }
                        }
                    };
                    if bottom {
                        egui::ScrollArea::horizontal().show(ui, |ui| ui.horizontal(buttons));
                    } else {
                        egui::ScrollArea::vertical().show(ui, buttons);
                    }
                });
            app.mobile_occlusion.push(strip.response.rect);
            if let Some(item) = current
                .as_ref()
                .filter(|item| dock.drawers.contains(&((*item).clone(), edge)))
            {
                let max = if bottom {
                    root.available_height() - 225.
                } else {
                    root.available_width() - 320.
                };
                if max < 140. {
                    continue;
                }
                let panel = panel(id.with(("open", edge as u8)))
                    .resizable(true)
                    .default_size(290.)
                    .size_range(140. ..=max)
                    .show(root, |ui| self.content(app, ui, item, dock));
                app.mobile_occlusion.push(panel.response.rect);
            }
        }
        root.data_mut(|d| {
            if let Some(item) = current {
                d.insert_temp(id, item);
            } else {
                d.remove::<Item>(id);
            }
        });
    }
    fn floats(&mut self, app: &mut HookEchoApp, ui: &Ui, dock: &mut Dock, area: Rect) {
        let ctx = ui.ctx();
        for i in 0..dock.floats.len() {
            let (item, host) = dock.floats[i].clone();
            let size = vec2(host.size[0] as f32, host.size[1] as f32).min(area.size());
            let pos = area.min + (area.size() - size) * vec2(host.at[0], host.at[1]);
            let id = self.id.with(("float", &item));
            let mut open = true;
            let mut window = egui::Window::new(title(&item, self.index))
                .id(id)
                .constrain_to(area)
                .collapsible(false)
                .default_pos(pos)
                .default_size(size)
                .min_size(vec2(200., 145.));
            // egui remembers window geometry independently of the dock. Reapply
            // snapshots after cancel, undo, a fresh float, or a workspace resize.
            let state = id.with("rendered host");
            let previous = ctx.data(|d| d.get_temp::<(Host, Rect, u64)>(state));
            let pass = ctx.cumulative_pass_nr();
            if previous
                .is_none_or(|(last, bounds, n)| last != host || bounds != area || n + 1 < pass)
            {
                window = window.fixed_pos(pos).fixed_size(size);
            }
            if self.edit {
                window = window.open(&mut open);
            }
            if let Some(output) = window.show(ctx, |ui| {
                if self.edit {
                    ui.horizontal(|ui| {
                        let drag = ui
                            .add(
                                egui::Label::new(format!("{} Drag to dock", ph::DOTS_SIX_VERTICAL))
                                    .sense(Sense::drag()),
                            )
                            .on_hover_cursor(egui::CursorIcon::Grab);
                        drag.dnd_set_drag_payload(item.clone());
                        if ui.button("Dock right").clicked() {
                            self.result.movement =
                                Some((item.clone(), Destination::Beside(MAP, Edge::Right)));
                        }
                    });
                }
                let rect = ui.available_rect_before_wrap();
                ui.expand_to_include_rect(rect);
                let mut child = child_ui(ui, rect, id.with("content"));
                self.content(app, &mut child, &item, dock);
            }) {
                let rect = output.response.rect;
                app.mobile_occlusion.push(rect);
                // Title-bar drags move the frame past the original press. Keep
                // tracking it until release even when the pointer leaves the frame.
                let tracking = id.with("moving");
                let down = ctx.input(|i| i.pointer.primary_down());
                let released = ctx.input(|i| i.pointer.primary_released());
                let began = ctx.input(|i| {
                    i.pointer.primary_pressed()
                        && i.pointer
                            .press_origin()
                            .is_some_and(|p| rect.expand(10.).contains(p))
                });
                let moving = ctx.data_mut(|d| {
                    let moving = began || d.get_temp::<bool>(tracking).unwrap_or(false);
                    if moving && down {
                        d.insert_temp(tracking, true);
                    } else {
                        d.remove::<bool>(tracking);
                    }
                    moving
                });
                if moving && (down || released) {
                    let size = rect.size();
                    let at = ((rect.min - area.min) / (area.size() - size).max(vec2(1., 1.)))
                        .clamp(egui::Vec2::ZERO, vec2(1., 1.));
                    self.result.changed = true;
                    dock.floats[i].1 = Host {
                        at: at.into(),
                        size: [
                            size.x.clamp(180., 4096.) as u16,
                            size.y.clamp(180., 4096.) as u16,
                        ],
                    };
                    self.result.dragging |= down;
                }
            }
            ctx.data_mut(|d| d.insert_temp(state, (dock.floats[i].1, area, pass)));
            if !open {
                self.result.movement = Some((item, Destination::Close));
            }
        }
    }
}
impl HookEchoApp {
    pub(super) fn paint_dock(
        &mut self,
        root: &mut Ui,
        t: &Template,
        dock: &mut Dock,
        edit: bool,
        live: bool,
    ) -> Outcome {
        let id = Id::new(("desktop template", t.id));
        let ctx = root.ctx().clone();
        ctx.data_mut(|d| d.insert_temp(Id::new("desktop national in dock"), false));
        let max_id = editor(t).with("max");
        let max = ctx.data(|d| d.get_temp::<Item>(max_id));
        if max == Some(MAP) {
            return Outcome::default();
        }
        let items = dock.items();
        let index = (edit || items.iter().any(|i| matches!(i, Item::Control(_))))
            .then(|| self.tool_index(&ctx));
        let mut frame = Frame {
            id,
            edit,
            live,
            index: index.as_ref().map_or(&[], |i| i.as_slice()),
            groups: vec![],
            result: Outcome::default(),
        };
        if max.is_none() {
            frame.drawers(self, root, dock);
        }
        let area = root.available_rect_before_wrap();
        let mut map = area;
        let min = minimum(&dock.root);
        let compact = !edit
            && (area.width() < min.x
                || area.height() < min.y
                || area.width() < 850.
                || area.height() < 540.);
        let compact_key = id.with("compact tab");
        if let Some(item) = max {
            if let Some(Node::Group { tabs, active }) = dock.root.find(&item) {
                frame.groups.push(Group {
                    rect: area,
                    tabs: tabs.clone(),
                    active: *active,
                });
                map.max.y = map.min.y + (area.height() * 0.22).max(150.);
                frame.groups[0].rect.min.y = map.bottom() + 4.;
            } else {
                ctx.data_mut(|d| d.remove::<Item>(max_id));
            }
        } else if compact {
            let mut tabs = vec![];
            dock.root
                .groups(&mut |group, _| tabs.extend(group.iter().filter(|i| **i != MAP).cloned()));
            if !tabs.is_empty() {
                let active = ctx
                    .data(|d| d.get_temp::<Item>(compact_key))
                    .and_then(|v| tabs.iter().position(|i| *i == v))
                    .unwrap_or(0);
                map.max.y -= (area.height() * 0.38).clamp(96., 158.);
                frame.groups.push(Group {
                    rect: area.with_min_y(map.bottom() + 4.),
                    tabs,
                    active,
                });
            }
        } else {
            frame.split(root, &mut dock.root, area, 1);
            if let Some(group) = frame.groups.iter().find(|g| g.tabs.contains(&MAP)) {
                map = group.rect;
            }
        }
        if !expanded(&ctx, t) {
            map = super::slots::arrange(self, root, map, dock, edit, live, &mut frame.result);
        }
        reserve(root, map, id);
        for group in std::mem::take(&mut frame.groups) {
            if group.tabs.contains(&MAP) {
                continue;
            }
            self.mobile_occlusion.push(group.rect);
            frame.group(self, root, group, dock, t, compact);
        }
        frame.drop_zone(root, map, &MAP, false);
        if !expanded(&ctx, t) {
            frame.floats(self, root, dock, area);
        }
        let mut result = frame.result;
        if let Some(item) = result.select.take() {
            if compact {
                ctx.data_mut(|d| d.insert_temp(compact_key, item.clone()));
            }
            if let Some(Node::Group { tabs, active }) = dock.root.find(&item) {
                *active = tabs.iter().position(|t| *t == item).unwrap();
                result.changed = true;
            }
        }
        if let Some(item) = result.pin.take() {
            if dock.pinned.contains(&item) {
                dock.pinned.retain(|t| *t != item);
            } else {
                dock.pinned.push(item);
            }
        }
        if let Some((item, to)) = result.movement.take() {
            result.invalid = !dock.place(item, to);
            ctx.data_mut(|d| d.remove::<Item>(max_id));
            ctx.request_repaint();
        }
        result
    }
}
