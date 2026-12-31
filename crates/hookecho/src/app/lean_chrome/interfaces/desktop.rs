//! The desktop shell reads the same panel tree as FlexLayout. Reserve its edges
//! before measuring the live map so pointer events cannot bleed through the docks.
use super::*;
use crate::app::OverlayToggle as Overlay;
use crate::settings::radar_layout::{templates, Tab, Template, Tile};
use crate::settings::ToolbarKey as Tool;

mod panels;

pub(in crate::app::lean_chrome) const LAST_TEMPLATE: &str = "last desktop template";
const STATION: &str = "Desktop station warning button";
const SCALE: &str = "Desktop dock scale";
pub(in crate::app::lean_chrome) fn scale_visible(ctx: &Context) -> bool {
    flag(ctx, SCALE)
}

fn diagram(ui: &Ui, t: &Template, center: egui::Pos2, color: Color32) {
    for (i, &[x, y, w, h]) in t.diagram.iter().enumerate() {
        let r = Rect::from_min_size(center + vec2(x - 12., y - 12.), vec2(w, h));
        ui.painter().rect(
            r,
            1,
            color.gamma_multiply(if i == 0 { 0.88 } else { 0.2 }),
            Stroke::new(1.25, color),
            StrokeKind::Middle,
        );
    }
}

pub(in crate::app::lean_chrome) fn picker(
    ui: &mut Ui,
    selected: Option<&Template>,
) -> Option<&'static Template> {
    let c = active();
    let mut choice = None;
    let columns = if ui.available_width() >= 408. { 2 } else { 1 };
    for row in templates().chunks(columns) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() + ui.spacing().item_spacing.x) / columns as f32
                - ui.spacing().item_spacing.x;
            for t in row {
                let on = selected.is_some_and(|current| current.id == t.id);
                let (r, response) = ui.allocate_exact_size(vec2(width, 44.), Sense::click());
                let response = response
                    .named_toggle_hint(&format!("Use {}", t.name), on, &t.hint)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let hot = response.hovered() || response.has_focus();
                let color = if on || hot {
                    c.selection_green()
                } else {
                    c.text
                };
                ui.painter().rect(
                    r,
                    7,
                    if on || hot { c.selected() } else { c.surface },
                    Stroke::new(1., if on || hot { color } else { c.border }),
                    StrokeKind::Inside,
                );
                diagram(ui, t, r.left_center() + vec2(22., 0.), color);
                label(ui, r.with_min_x(r.left() + 44.), &t.name, 15., color);
                if on {
                    label(ui, r.with_min_x(r.right() - 26.), ph::CHECK, 16., color);
                }
                if response.clicked() {
                    choice = Some(t);
                }
            }
        });
    }
    choice
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn desktop_template(
        &self,
        root: &Ui,
    ) -> Option<&'static Template> {
        let profile = self.settings.radar_layout.template()?;
        let grid = self.analysis_grid()
            && !self.phone_active
            && !self.embed
            && !self.tour.open
            && self.monitor.is_none()
            && self.settings.layout == Sweep;
        ((self.inset_active() || grid)
            && self.layout_draft.is_none()
            && !self.worldwide_view()
            && root.available_width() >= 640.
            && root.available_height() >= 440.)
            .then_some(profile)
    }

    pub(super) fn desktop_header(&mut self, root: &mut Ui, template: &Template) {
        let c = self.studio_ink();
        let header = egui::Panel::top("Desktop radar header")
            .exact_size(52.)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let mut row = ui.max_rect().shrink2(vec2(10., 3.));
                let compact = row.width() < 950.;
                if !compact {
                    logo(ui, row.with_max_x(row.left() + 128.));
                    row.min.x += 139.;
                }
                let layouts = row.with_max_x(row.left() + 54.);
                let picker = ui
                    .interact(layouts, ui.id().with("Layout map"), Sense::click())
                    .named_hint(
                        "Choose radar layout",
                        &format!("{} · Switch layout", template.name),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                studio_bar::highlight(ui, &picker, false, c);
                diagram(
                    ui,
                    template,
                    layouts.left_center() + vec2(19., 0.),
                    c.selection_green(),
                );
                label(
                    ui,
                    layouts.with_min_x(layouts.left() + 34.),
                    ph::CARET_DOWN,
                    13.,
                    c.text,
                );
                if picker.clicked() {
                    toolbar::editor::browse(ui.ctx(), &self.settings.toolbar);
                }
                row.min.x = layouts.right() + 5.;
                let station = row.with_max_x(row.left() + 80.);
                let scan = self.scan_readout(compact);
                if presets::key_with_hint(
                    ui,
                    station,
                    &format!("{} {}", scan.displayed, ph::CARET_DOWN),
                    "Choose radar station",
                    false,
                    &scan.hint,
                )
                .clicked()
                {
                    self.site_dialog = Some(Default::default());
                }
                row.min.x = station.right() + 6.;
                let time = row.with_max_x(row.left() + if compact { 196. } else { 260. });
                self.storyboard(ui, time, c);
                row.min.x = time.right() + 10.;
                let edit = row.with_min_x(row.right() - 44.);
                if presets::key_with_hint(
                    ui,
                    edit,
                    ph::PENCIL_SIMPLE,
                    "Customize",
                    false,
                    "Customize · T",
                )
                .clicked()
                {
                    toolbar::editor::request(ui.ctx());
                }
                let colors = row.with_min_x(edit.left() - 44.).with_max_x(edit.left());
                if key(ui, colors, ph::PALETTE, "Map & colors", false).clicked() {
                    open_colors(ui.ctx(), self.views[self.active].moment);
                }
                let search = row
                    .with_max_x(colors.left())
                    .with_min_x(colors.left() - 40.);
                let find = key(ui, search, ph::MAGNIFYING_GLASS, "Find a tool", false);
                self.tool_search(&find);
                let edge = search.left();
                #[cfg(not(target_arch = "wasm32"))]
                let edge = {
                    let mic = row.with_max_x(edge).with_min_x(edge - 40.);
                    if presets::key_with_hint(
                        ui,
                        mic,
                        ph::MICROPHONE,
                        "Voice commands",
                        false,
                        "Voice commands · Hold M to talk",
                    )
                    .clicked()
                    {
                        self.voice.open_requested = true;
                    }
                    mic.left()
                };
                let warnings = row
                    .with_max_x(edge - 4.)
                    .with_min_x(edge - if compact { 108. } else { 152. });
                if template.id == crate::settings::radar_layout::Factory::Station
                    && flag(ui.ctx(), STATION)
                {
                    row.max.x = edge - 6.;
                } else {
                    self.header_warnings(ui, warnings, compact);
                    row.max.x = warnings.left() - 6.;
                }
                if row.width() > 65. {
                    let view = &self.views[self.active];
                    let product = if view.moment == Moment::Velocity && view.srv {
                        "SRV"
                    } else {
                        view.moment.short_name()
                    };
                    let summary = if row.width() >= 345. {
                        format!(
                            "{product}  ·  {}  ·  {}  ·  {}",
                            scan.clock, scan.age, scan.state
                        )
                    } else if row.width() > 165. {
                        format!("{product}  ·  {}", scan.clock)
                    } else {
                        scan.clock
                    };
                    label(
                        ui,
                        row,
                        &summary,
                        14.,
                        if scan.caution { c.secondary } else { c.text },
                    );
                }
            });
        self.mobile_occlusion.push(header.response.rect);
    }

    fn tool_search(&mut self, response: &egui::Response) {
        use library::Action;
        egui::Popup::from_toggle_button_response(response)
            .width(355.)
            .show(|ui| {
                let id = ui.id().with("tool query");
                let mut query = if response.clicked() {
                    String::new()
                } else {
                    ui.data(|d| d.get_temp::<String>(id).unwrap_or_default())
                };
                let search = ui.add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text("Find a tool, layer or product")
                        .desired_width(f32::INFINITY),
                );
                if response.clicked() {
                    search.request_focus();
                }
                let filter = query.to_lowercase();
                ui.data_mut(|d| d.insert_temp(id, query));
                if filter.is_empty() {
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 48.));
                    self.studio_views(ui, rect);
                    if ui.button("Customize tool sets").clicked() {
                        library::request(ui.ctx());
                        ui.close();
                    }
                }
                let index = self.tool_index(ui.ctx());
                let mut rows: Vec<_> = index
                    .iter()
                    .filter(|e| {
                        !matches!(e.action, Action::Product | Action::Replay)
                            && filter
                                .split_whitespace()
                                .all(|term| e.search.contains(term))
                    })
                    .collect();
                if !filter.is_empty() {
                    // Product commands should come before dozens of matching palettes.
                    rows.sort_by_key(|e| {
                        !matches!(e.action, Action::Palette(PaletteAction::SetMoment(..)))
                    });
                }
                if rows.is_empty() {
                    ui.label("No matching tools");
                }
                egui::ScrollArea::vertical().max_height(256.).show_rows(
                    ui,
                    32.,
                    rows.len(),
                    |ui, range| {
                        for &entry in &rows[range] {
                            let label =
                                format!("{}   {}  ·  {}", entry.icon, entry.name, entry.group);
                            if ui
                                .add_sized(
                                    [ui.available_width(), 32.],
                                    egui::Button::new(label).truncate(),
                                )
                                .clicked()
                            {
                                match entry.action {
                                    Action::Shortcut(tool) => queue_shortcut(ui.ctx(), tool),
                                    action => library::queue(ui.ctx(), action),
                                }
                                ui.close();
                            }
                        }
                    },
                );
            });
    }

    pub(in crate::app::lean_chrome) fn template_panels(
        &mut self,
        root: &mut Ui,
        template: &Template,
    ) {
        root.data_mut(|d| {
            d.insert_temp(Id::new(SCALE), false);
            d.insert_temp(Id::new(STATION), false);
        });
        let id = Id::new(("desktop template", template.id));
        let entry = Id::new(LAST_TEMPLATE);
        let changed = root.data_mut(|d| {
            let last = d.get_temp::<crate::settings::radar_layout::Factory>(entry);
            d.insert_temp(entry, template.id);
            last != Some(template.id)
        });
        if changed
            && template.id == crate::settings::radar_layout::Factory::Compare
            && !self.analysis_grid()
        {
            self.select_studio_view(root.ctx(), 2, false);
        }
        let mut area = root.available_rect_before_wrap();
        if (area.width() < 850. || area.height() < 540.)
            && template.id != crate::settings::radar_layout::Factory::OpenSky
        {
            // Keep every panel reachable without squeezing a small map between rails.
            let mut tabs = Vec::new();
            collect_tabs(&template.tiles, &mut tabs);
            let dock = egui::Panel::bottom(id.with("compact"))
                .default_size(148.)
                .size_range(102. ..=area.height() * 0.48)
                .resizable(true)
                .frame(egui::Frame::NONE.fill(self.studio_ink().bg))
                .show(root, |ui| self.tab_set(ui, &tabs));
            self.mobile_occlusion.push(dock.response.rect);
            return;
        }
        let mut tiles = &template.tiles[..];
        let mut across = true;
        // Walk the path to the single map. At each split allocate its siblings
        // from the outside in. The remaining root rectangle is the map.
        while let Some(index) = tiles.iter().position(Tile::contains_map) {
            let mut remaining: f32 = tiles.iter().map(|t| t.weight).sum();
            for i in (0..index).chain((index + 1..tiles.len()).rev()) {
                let tile = &tiles[i];
                let side = id.with(tile_key(tile));
                let panel = match (across, i < index) {
                    (true, true) => egui::Panel::left(side),
                    (true, false) => egui::Panel::right(side),
                    (false, true) => egui::Panel::top(side),
                    (false, false) => egui::Panel::bottom(side),
                };
                area = root.available_rect_before_wrap();
                let (length, min, max) = if across {
                    (area.width(), 248., area.width() * 0.42)
                } else {
                    (
                        area.height(),
                        if tile.tabs.contains(&Tab::History) {
                            140.
                        } else {
                            102.
                        },
                        (area.height() - 240.).min(area.height() * 0.44),
                    )
                };
                let result = panel
                    .default_size(length * tile.weight / remaining)
                    .size_range(min..=max.max(min))
                    .resizable(true)
                    .frame(egui::Frame::NONE.fill(self.studio_ink().bg))
                    .show(root, |ui| self.tile_content(ui, tile, !across));
                self.mobile_occlusion.push(result.response.rect);
                remaining -= tile.weight;
            }
            tiles = &tiles[index].split;
            across = !across;
        }
    }

    fn tile_content(&mut self, ui: &mut Ui, tile: &Tile, across: bool) {
        // These controls paint into fixed rectangles instead of advancing the cursor.
        ui.expand_to_include_rect(ui.max_rect());
        if tile.split.is_empty() {
            self.tab_set(ui, &tile.tabs);
            return;
        }
        let mut remaining: f32 = tile.split.iter().map(|t| t.weight).sum();
        for (i, child) in tile.split.iter().enumerate() {
            let id = ui.id().with(tile_key(child));
            if i + 1 == tile.split.len() {
                let mut last = child_ui(ui, ui.available_rect_before_wrap(), id);
                self.tile_content(&mut last, child, !across);
                break;
            }
            let (panel, length, min) = if across {
                (egui::Panel::left(id), ui.available_width(), 190.)
            } else {
                (egui::Panel::top(id), ui.available_height(), 100.)
            };
            let max = length - min * (tile.split.len() - i - 1) as f32;
            panel
                .default_size(length * child.weight / remaining)
                .size_range(min..=max.max(min))
                .resizable(true)
                .frame(egui::Frame::NONE.fill(self.studio_ink().bg))
                .show(ui, |ui| self.tile_content(ui, child, !across));
            remaining -= child.weight;
        }
    }

    fn tab_set(&mut self, ui: &mut Ui, tabs: &[Tab]) {
        let c = self.studio_ink();
        let id = ui.id().with("selected tab");
        let mut selected = ui
            .data(|d| d.get_temp::<Tab>(id))
            .filter(|t| tabs.contains(t))
            .unwrap_or(tabs[0]);
        let full = ui.max_rect();
        ui.expand_to_include_rect(full);
        let row = full.with_max_y(full.top() + 32.);
        ui.painter()
            .hline(row.x_range(), row.bottom(), Stroke::new(1., c.border));
        if row.width() < tabs.len() as f32 * 66. {
            let mut bar = child_ui(ui, row, id.with("choices"));
            egui::ComboBox::from_id_salt("Panel")
                .width(row.width() - 4.)
                .selected_text(selected.name())
                .show_ui(&mut bar, |ui| {
                    for &tab in tabs {
                        ui.selectable_value(&mut selected, tab, tab.name());
                    }
                });
        } else {
            let strip = row.with_max_x(row.right().min(row.left() + tabs.len() as f32 * 92.));
            for (i, &tab) in tabs.iter().enumerate() {
                let cell = cells(strip, i, tabs.len());
                let response = ui
                    .interact(cell, id.with(tab), Sense::click())
                    .named_toggle(tab.name(), selected == tab)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    selected = tab;
                }
                let fg = studio_bar::highlight(ui, &response, selected == tab, c);
                ui.painter_at(cell).text(
                    cell.center(),
                    Align2::CENTER_CENTER,
                    tab.name(),
                    FontId::proportional(13.),
                    fg,
                );
            }
        }
        ui.data_mut(|d| d.insert_temp(id, selected));
        if matches!(selected, Tab::Scale | Tab::Colors) {
            ui.data_mut(|d| d.insert_temp(Id::new(SCALE), true));
        }
        let body = full.with_min_y(row.bottom()).shrink2(vec2(8., 4.));
        if body.is_positive() {
            let mut content = child_ui(ui, body, id.with(selected));
            content.visuals_mut().override_text_color = Some(c.text);
            self.panel_body(&mut content, selected);
        }
    }
}

fn child_ui(ui: &mut Ui, rect: Rect, id: Id) -> Ui {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .id_salt(id)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.shrink_clip_rect(rect);
    child
}

fn tile_key(tile: &Tile) -> Tab {
    tile.tabs
        .first()
        .copied()
        .unwrap_or_else(|| tile_key(&tile.split[0]))
}

fn collect_tabs(tiles: &[Tile], tabs: &mut Vec<Tab>) {
    for tile in tiles {
        tabs.extend(tile.tabs.iter().copied().filter(|t| *t != Tab::Map));
        collect_tabs(&tile.split, tabs);
    }
}

impl Tab {
    fn name(self) -> &'static str {
        use Tab::*;
        match self {
            Map => "Map",
            Views => "Views",
            Station => "Station",
            Products => "Products",
            Tools => "Tools",
            Scale => "Scale",
            Playback => "Playback",
            Events => "Events",
            Compare => "Compare",
            FieldTools => "Field tools",
            Structure => "Structure",
            History => "History",
            Charts => "Charts",
            ModelTime => "Model time",
            Bulletin => "Bulletin",
            Colors => "Colors",
            Reports => "Reports",
            Warnings => "Warnings",
            Places => "Places",
            Forecast => "Forecast",
            Layers => "Layers",
            Pin => "Pin",
        }
    }
}

// Draw the actual panel proportions around the archive sample during setup.
pub(in crate::app::lean_chrome) fn preview(
    ui: &Ui,
    rect: Rect,
    tiles: &[Tile],
    across: bool,
    c: crate::workspace_style::Ink,
) -> Rect {
    let mut map = Rect::NOTHING;
    let mut start = rect.min;
    for tile in tiles {
        let mut size = rect.size();
        size[usize::from(!across)] *= tile.weight / 100.;
        let r = Rect::from_min_size(start, size).shrink(1.);
        start[usize::from(!across)] += size[usize::from(!across)];
        if !tile.split.is_empty() {
            map = map.union(preview(ui, r, &tile.split, !across, c));
        } else if tile.contains_map() {
            map = r;
        } else {
            ui.painter_at(r).rect(
                r,
                3,
                c.surface,
                Stroke::new(1., c.border),
                StrokeKind::Inside,
            );
            let mut line = r.shrink(5.);
            for (i, t) in tile.tabs.iter().enumerate() {
                let label = ui.painter_at(r).text(
                    line.left_top(),
                    Align2::LEFT_TOP,
                    t.name(),
                    FontId::proportional(11.),
                    if i == 0 {
                        c.selection_green()
                    } else {
                        c.muted()
                    },
                );
                if r.width() > 235. {
                    line.min.x = label.right() + 12.;
                } else {
                    line.min.y = label.bottom() + 6.;
                }
            }
        }
    }
    map
}

#[cfg(all(
    test,
    feature = "lightweight-viewer",
    not(any(target_arch = "wasm32", target_os = "android"))
))]
mod tests;
