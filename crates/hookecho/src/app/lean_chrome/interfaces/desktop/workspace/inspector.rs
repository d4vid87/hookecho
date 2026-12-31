use super::*;
use library::Entry;

pub(super) const PANELS: [Tab; 21] = {
    use Tab::*;
    [
        Playback, Station, Products, Warnings, Views, Scale, Layers, Places, Tools, Colors,
        Bulletin, Compare, Charts, Events, History, Reports, Pin, FieldTools, Forecast, ModelTime,
        Structure,
    ]
};

pub(super) fn title<'a>(item: &'a Item, index: &'a [Entry]) -> &'a str {
    match item {
        Item::Panel(t) => t.name(),
        Item::Control(k) => match k.as_str() {
            "timeline" => "Timeline",
            "speed" => "Speed",
            "source" => "Source",
            "tilt" => "Tilt",
            "filter" => "Filter",
            _ => library::lookup(index, k).map_or(k.as_str(), |e| &e.name),
        },
    }
}

fn place(e: &mut Editor, dest: Destination) {
    if e.doc.dock.place(e.selected.clone(), dest) {
        e.notice.clear();
    } else {
        e.notice = "Choose another target or unpin the tab.".into();
    }
}
fn panels(ui: &mut Ui, e: &mut Editor, index: &[Entry]) {
    let mut groups = vec![];
    e.doc
        .dock
        .root
        .groups(&mut |tabs, i| groups.push(tabs[i].clone()));
    if !groups.contains(&e.target) {
        e.target = MAP;
    }
    let placed = e.doc.dock.items();
    let pinned = e.doc.dock.pinned.contains(&e.selected);
    ui.spacing_mut().button_padding.x = 4.;
    ui.add(
        egui::TextEdit::singleline(&mut e.query)
            .hint_text("Find a panel or control")
            .desired_width(f32::INFINITY),
    );
    let filter = e.query.trim().to_lowercase();
    let mut items: Vec<_> = PANELS
        .iter()
        .copied()
        .map(Item::Panel)
        .chain(
            ["source", "tilt", "filter", "timeline", "speed"]
                .into_iter()
                .map(|key| Item::Control(key.into())),
        )
        .filter(|i| title(i, index).to_lowercase().contains(&filter))
        .collect();
    items.extend(
        index
            .iter()
            .filter(|entry| filter.split_whitespace().all(|q| entry.search.contains(q)))
            .map(|entry| Item::Control(entry.id.clone())),
    );
    let height = (ui.available_height() - 260.).clamp(80., 410.);
    if items.is_empty() {
        ui.label("No matching panels or controls");
    }
    egui::ScrollArea::vertical()
        .id_salt("catalog")
        .max_height(height)
        .auto_shrink([false, true])
        .show_rows(ui, 28., items.len(), |ui, range| {
            for item in &items[range] {
                let mark = if placed.contains(item) {
                    ph::CHECK
                } else if matches!(item, Item::Panel(_)) {
                    ph::LAYOUT
                } else {
                    ph::PLUS
                };
                let name = title(item, index);
                let tag = if matches!(item, Item::Panel(_)) {
                    "  ·  Panel"
                } else {
                    ""
                };
                let button =
                    egui::Button::selectable(e.selected == *item, format!("{mark}   {name}{tag}"))
                        .truncate()
                        .sense(Sense::click_and_drag());
                let res = ui.add_sized([ui.available_width(), 28.], button);
                res.dnd_set_drag_payload(item.clone());
                if res.clicked() || res.drag_started() {
                    e.selected = item.clone();
                    e.notice.clear();
                }
            }
        });
    ui.separator();
    ui.add(
        egui::Label::new(
            egui::RichText::new(title(&e.selected, index))
                .strong()
                .color(active().selection_green()),
        )
        .truncate(),
    );
    ui.horizontal(|ui| {
        ui.label("Target");
        egui::ComboBox::from_id_salt("target")
            .width(184.)
            .selected_text(title(&e.target, index))
            .show_ui(ui, |ui| {
                for item in groups {
                    let name = title(&item, index).to_owned();
                    ui.selectable_value(&mut e.target, item, name);
                }
            });
    });
    ui.add_enabled_ui(!pinned, |ui| {
        ui.horizontal(|ui| {
            for (edge, name) in [
                (Edge::Left, "Left"),
                (Edge::Right, "Right"),
                (Edge::Top, "Top"),
                (Edge::Bottom, "Bottom"),
            ] {
                if ui.button(name).clicked() {
                    place(e, Destination::Beside(e.target.clone(), edge));
                }
            }
            if ui
                .add_enabled(e.target != MAP, egui::Button::new("Tab"))
                .clicked()
            {
                place(e, Destination::With(e.target.clone()));
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Float").clicked() {
                place(e, Destination::Float);
            }
            ui.menu_button("Drawer", |ui| {
                for (edge, name) in [
                    (Edge::Left, "Left"),
                    (Edge::Right, "Right"),
                    (Edge::Bottom, "Bottom"),
                ] {
                    if ui.button(name).clicked() {
                        place(e, Destination::Drawer(edge));
                        ui.close();
                    }
                }
            });
            if ui
                .add_enabled(placed.contains(&e.selected), egui::Button::new("Remove"))
                .clicked()
            {
                place(e, Destination::Close);
            }
        });
    });
    if pinned && ui.button("Unpin tab").clicked() {
        e.doc.dock.pinned.retain(|t| *t != e.selected);
    }
    if e.notice.is_empty() {
        ui.small("Drag a panel to an edge to split, or onto a tab to group.");
    } else {
        ui.colored_label(active().warning, &e.notice);
    }
}
fn shortcuts(ui: &mut Ui, e: &mut Editor) {
    ui.label("Drag to reorder or drop on the workspace to dock. Hidden shortcuts stay in Tools.");
    ui.separator();
    let pins = &mut e.doc.pins;
    let mut all = pins.clone();
    all.extend(Tool::PINNABLE.into_iter().filter(|k| !pins.contains(k)));
    for (i, k) in all.into_iter().enumerate() {
        let mut shown = pins.contains(&k);
        let (icon, name) = k.studio_label();
        let row = ui
            .horizontal(|ui| {
                let grip = ui
                    .add(egui::Label::new(ph::DOTS_SIX_VERTICAL).sense(Sense::drag()))
                    .on_hover_cursor(egui::CursorIcon::Grab);
                grip.dnd_set_drag_payload(k);
                if ui.checkbox(&mut shown, format!("{icon}  {name}")).changed() {
                    if shown {
                        pins.push(k);
                    } else {
                        pins.retain(|p| *p != k);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            shown && i + 1 < pins.len(),
                            egui::Button::new(ph::ARROW_DOWN),
                        )
                        .named("Move down")
                        .clicked()
                    {
                        pins.swap(i, i + 1);
                    }
                    if ui
                        .add_enabled(
                            shown && i > 0 && i < pins.len(),
                            egui::Button::new(ph::ARROW_UP),
                        )
                        .named("Move up")
                        .clicked()
                    {
                        pins.swap(i, i - 1);
                    }
                });
            })
            .response;
        if row.dnd_hover_payload::<Tool>().is_some() {
            ui.painter().hline(
                row.rect.x_range(),
                row.rect.top(),
                Stroke::new(2., active().selection_green()),
            );
        }
        if let Some(tool) = row.dnd_release_payload::<Tool>() {
            pins.retain(|k| *k != *tool);
            pins.insert(i.min(pins.len()), *tool);
        }
    }
    if ui.button("Reset shortcuts").clicked() {
        *pins = Tool::DEFAULT_PINS.to_vec();
    }
}
fn workspace(ui: &mut Ui, e: &mut Editor, t: &Template, profile: bool) {
    ui.strong(&t.name);
    ui.label("Stack all panels");
    ui.horizontal(|ui| {
        if ui.button("Left").clicked() {
            e.doc.dock.stack(Edge::Left);
        }
        if ui.button("Right").clicked() {
            e.doc.dock.stack(Edge::Right);
        }
    });
    if ui.button("Restore this template").clicked() {
        e.doc.dock = Dock::new(t);
        e.target = MAP;
    }
    ui.separator();
    ui.label("Expanded 3D controls");
    ui.horizontal(|ui| {
        ui.selectable_value(&mut e.doc.dock.dock_camera, false, "Float on map");
        ui.selectable_value(&mut e.doc.dock.dock_camera, true, "Dock panel");
    });
    ui.separator();
    for (route, name) in [
        (Exit::Layouts, "Saved layouts"),
        (Exit::Full, "Full map · Inset"),
        (Exit::Profile, "Map profile"),
        (Exit::Library, "Tool library"),
        (Exit::Touch, "Touch layout"),
        (Exit::Charts, "Charts"),
    ] {
        let enabled = profile || !matches!(route, Exit::Profile | Exit::Charts);
        if ui.add_enabled(enabled, egui::Button::new(name)).clicked() {
            e.leave = Some(route);
        }
    }
    if !profile {
        ui.small("Use a larger, flat radar view with map dialogs closed to edit map profiles.");
    }
}
pub(super) fn show(ui: &mut Ui, e: &mut Editor, t: &Template, index: &[Entry], profile: bool) {
    ui.spacing_mut().interact_size.y = 29.;
    ui.spacing_mut().item_spacing = vec2(5., 5.);
    ui.horizontal(|ui| {
        ui.heading("Edit layout");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(ph::CARET_LEFT).named("Collapse editor").clicked() {
                e.rail = false;
            }
        });
    });
    ui.horizontal(|ui| {
        for (page, name) in [
            (Page::Panels, "Panels"),
            (Page::Shortcuts, "Shortcuts"),
            (Page::Workspace, "Workspace"),
        ] {
            ui.selectable_value(&mut e.page, page, name);
        }
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt(e.page as u8)
        .auto_shrink([false, false])
        .show(ui, |ui| match e.page {
            Page::Panels => panels(ui, e, index),
            Page::Shortcuts => shortcuts(ui, e),
            Page::Workspace => workspace(ui, e, t, profile),
        });
}
