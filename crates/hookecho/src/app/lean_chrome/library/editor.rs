use super::*;
use crate::ui::a11y::record_target;
use crate::workspace_style::NEON_GREEN as GREEN;
use egui::{Button, Key, ScrollArea, TextEdit};

#[derive(Default, Clone)]
struct Draft {
    library: Library,
    query: String,
    selected: usize,
    focus: bool,
    reveal_tab: bool,
    reveal_pin: bool,
}
fn btn(ui: &mut Ui, label: &str, name: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, Button::new(label).corner_radius(6))
        .named(name)
        .clicked()
}
fn name_field(ui: &mut Ui, s: &mut String, name: &str, width: f32) {
    let edit = ui.add(
        TextEdit::singleline(s)
            .char_limit(24)
            .hint_text(name)
            .desired_width(width),
    );
    record_target(&edit, name);
    if edit.lost_focus() {
        *s = s.trim().to_owned();
    }
}
fn caption(ui: &mut Ui, s: &str) {
    ui.label(
        RichText::new(s)
            .color(Color32::from_gray(182))
            .size(12.)
            .strong(),
    );
}
fn row(
    ui: &mut Ui,
    text: &str,
    name: &str,
    hint: &str,
    on: bool,
    width: f32,
    draggable: bool,
) -> egui::Response {
    let fg = if on { GREEN } else { Color32::WHITE };
    ui.add_sized(
        [width.max(24.), 34.],
        Button::new(RichText::new(text).color(fg).size(14.))
            .truncate()
            .sense(if draggable {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::click()
            })
            .selected(on)
            .corner_radius(6),
    )
    .named_toggle_hint(name, on, hint)
}

#[derive(Clone, Copy)]
enum Drag {
    Pin(usize),
    Tab(usize),
}

fn drop_target(ui: &Ui, res: &egui::Response, item: Drag) -> Option<Drag> {
    res.dnd_set_drag_payload(item);
    let held = *res.dnd_hover_payload::<Drag>()?;
    if matches!((held, item), (Drag::Tab(_), Drag::Pin(_))) {
        return None;
    }
    ui.painter().rect_stroke(
        res.rect,
        6,
        egui::Stroke::new(1.5, GREEN),
        egui::StrokeKind::Inside,
    );
    res.dnd_release_payload::<Drag>().map(|p| *p)
}

impl Draft {
    fn catalog(&mut self, ui: &mut Ui, index: &[Entry], height: f32) {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            let search = ui.add_sized(
                [w - 42., 34.],
                TextEdit::singleline(&mut self.query)
                    .hint_text("Search tools, products and settings")
                    .char_limit(96),
            );
            record_target(&search, "Search tools");
            if self.focus {
                search.request_focus();
                self.focus = false;
            }
            if btn(ui, ph::X, "Clear search", !self.query.is_empty()) {
                self.query.clear();
                search.request_focus();
            }
        });
        let query = self.query.to_lowercase();
        let matches: Vec<_> = index
            .iter()
            .filter(|e| query.split_whitespace().all(|term| e.search.contains(term)))
            .collect();
        caption(ui, &format!("AVAILABLE   ·   {}", matches.len()));
        if matches.is_empty() {
            ui.label("No matches. Try a shorter name.");
            return;
        }
        ScrollArea::vertical()
            .id_salt("catalog")
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, 34., matches.len(), |ui, range| {
                for i in range {
                    let e = matches[i];
                    let tab = self.library.current().map(ToolSet::tab);
                    let pinned = tab.is_some_and(|t| t.items.contains(&e.id));
                    let full = tab.is_some_and(|t| t.items.len() >= PINS)
                        || (tab.is_none() && self.library.sets.len() >= SETS);
                    let op = if pinned { "Unpin" } else { "Pin" };
                    let hint = if !pinned && full {
                        "No space left in this tab".into()
                    } else {
                        format!("{} · {}  {}", e.group, e.name, e.hint)
                    };
                    let symbol = if pinned { ph::CHECK } else { ph::PLUS };
                    let label = format!("{symbol}    {}   {}", e.icon, e.name);
                    let width = ui.available_width() - 6.;
                    let response = ui
                        .add_enabled_ui(pinned || !full, |ui| {
                            row(
                                ui,
                                &label,
                                &format!("{op} tool {}", e.name),
                                &hint,
                                pinned,
                                width,
                                false,
                            )
                        })
                        .inner;
                    if response.clicked() {
                        if self.library.active.is_none() {
                            self.library.create(vec![])
                        }
                        if let Some(set) = self.library.current_mut() {
                            let pins = &mut set.tab_mut().items;
                            if pinned {
                                pins.retain(|k| k != &e.id)
                            } else {
                                self.selected = pins.len();
                                pins.push(e.id.clone());
                                self.reveal_pin = true;
                            }
                        }
                    }
                }
            });
    }
    fn stack(&mut self, ui: &mut Ui, index: &[Entry], factory: &[String], height: f32) {
        let w = ui.available_width();
        let Some(set) = self.library.current_mut() else {
            caption(ui, "MIDNIGHT   ·   ORIGINAL SHORTCUTS");
            ui.label("Pin a tool to start a new set, or copy these shortcuts.");
            ScrollArea::vertical()
                .id_salt("original")
                .max_height(height)
                .show(ui, |ui| {
                    for k in factory {
                        if let Some(e) = lookup(index, k) {
                            ui.label(format!("{}    {}", e.icon, e.name));
                        }
                    }
                });
            return;
        };
        let delete = ui
            .horizontal(|ui| {
                name_field(ui, &mut set.name, "Tool set name", (w - 150.).max(68.));
                if btn(ui, "+ Tab", "Add tab", set.tabs.len() < TABS) {
                    set.add_tab();
                    self.reveal_tab = true;
                    self.selected = 0;
                }
                btn(ui, ph::TRASH, "Delete tool set", true)
            })
            .inner;
        if delete {
            let i = self.library.active.take().unwrap();
            self.library.sets.remove(i);
            return;
        }
        let up = ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowUp));
        let down = ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowDown));
        let left = ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowLeft));
        let right = ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowRight));
        if left || right {
            set.move_tab(if left { -1 } else { 1 });
        }
        let mut dropped = None;
        ScrollArea::horizontal()
            .id_salt("tabs")
            .max_height(42.)
            .min_scrolled_width(40.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, t) in set.tabs.iter().enumerate() {
                        let on = set.active == i;
                        let label = if t.name.is_empty() {
                            "Untitled"
                        } else {
                            &t.name
                        };
                        let res = row(
                            ui,
                            label,
                            &format!("Edit tab {label}"),
                            label,
                            on,
                            96.,
                            true,
                        );
                        if res.clicked() {
                            set.active = i;
                            self.selected = 0;
                        }
                        if let Some(item) = drop_target(ui, &res, Drag::Tab(i)) {
                            dropped = Some((item, i));
                        }
                        if on && (left || right || self.reveal_tab) {
                            res.scroll_to_me(None);
                        }
                    }
                });
            });
        self.reveal_tab = false;
        match dropped {
            Some((Drag::Tab(i), j)) if i < set.tabs.len() && i != j => {
                set.active = i;
                set.move_tab(j as isize - i as isize);
                self.selected = 0;
            }
            Some((Drag::Pin(i), j)) if set.transfer(i, j) => {
                self.selected = set.tab().items.len() - 1;
                self.reveal_pin = true;
            }
            _ => {}
        }
        ui.horizontal(|ui| {
            name_field(ui, &mut set.tab_mut().name, "Tab name", (w - 152.).max(50.));
            if btn(ui, ph::CARET_LEFT, "Move tab left", set.active > 0) {
                set.move_tab(-1);
                self.reveal_tab = true;
            }
            if btn(
                ui,
                ph::CARET_RIGHT,
                "Move tab right",
                set.active + 1 < set.tabs.len(),
            ) {
                set.move_tab(1);
                self.reveal_tab = true;
            }
            if btn(ui, ph::TRASH, "Delete tab", set.tabs.len() > 1) {
                set.tabs.remove(set.active);
                set.active = set.active.saturating_sub(1);
                self.selected = 0;
            }
        });
        ui.separator();
        let n = set.tab().items.len();
        self.selected = self.selected.min(n.saturating_sub(1));
        if up || down {
            self.selected = set.move_pin(self.selected, if up { -1 } else { 1 });
        }
        ui.horizontal(|ui| {
            caption(ui, &format!("PINNED   ·   {n} / {PINS}"));
            if btn(ui, "Clear tab", "Clear tab", n > 0) {
                set.tab_mut().items.clear();
            }
        });
        if set.tab().items.is_empty() {
            ui.label("Choose tools on the left. More and Customize stay available even when this tab is empty.");
            return;
        }
        let mut edit = None;
        ScrollArea::vertical()
            .id_salt(("pins", set.active))
            .max_height((height - 113.).max(44.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, k) in set.tab().items.iter().enumerate() {
                    let e = lookup(index, k);
                    let name = e.map_or("Unavailable", |e| e.name.as_str());
                    let label = format!("{}   {}", e.map_or(ph::QUESTION, |e| e.icon), name);
                    let width = ui.available_width() - 130.;
                    ui.horizontal(|ui| {
                        let selected = self.selected == i;
                        let res = row(
                            ui,
                            &label,
                            &format!("Select pin {name}"),
                            name,
                            selected,
                            width,
                            true,
                        );
                        if res.clicked() {
                            self.selected = i;
                        }
                        if let Some(Drag::Pin(from)) = drop_target(ui, &res, Drag::Pin(i)) {
                            if from != i && from < n {
                                edit = Some((from, i as isize - from as isize));
                            }
                        }
                        if selected && (up || down || self.reveal_pin) {
                            res.scroll_to_me(None);
                        }
                        if btn(ui, ph::ARROW_UP, &format!("Move {name} up"), i > 0) {
                            edit = Some((i, -1))
                        }
                        if btn(ui, ph::ARROW_DOWN, &format!("Move {name} down"), i + 1 < n) {
                            edit = Some((i, 1))
                        }
                        if btn(ui, ph::MINUS, &format!("Remove {name}"), true) {
                            edit = Some((i, 0))
                        }
                    });
                }
            });
        self.reveal_pin = false;
        if let Some((i, delta)) = edit {
            self.reveal_pin = true;
            self.selected = if delta == 0 {
                set.tab_mut().items.remove(i);
                i.saturating_sub(1)
            } else {
                set.move_pin(i, delta)
            };
        }
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        index: &[Entry],
        factory: &[String],
        size: egui::Vec2,
    ) -> Option<bool> {
        glacier::apply(ui);
        ui.set_width(size.x);
        ui.spacing_mut().item_spacing = vec2(7., 6.);
        ui.spacing_mut().interact_size = vec2(30., 32.);
        ui.spacing_mut().button_padding = vec2(8., 4.);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tool library").strong().size(23.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_add = self.library.sets.len() < SETS;
                if btn(ui, "+ New set", "New tool set", can_add) {
                    self.library.create(vec![]);
                    self.selected = 0;
                }
                if btn(ui, "Copy", "Copy tool set", can_add) {
                    let source = self.library.current().cloned();
                    self.library.create(factory.to_vec());
                    if let (Some(old), Some(new)) = (source, self.library.current_mut()) {
                        new.tabs = old.tabs;
                        new.active = old.active;
                    }
                }
                let mut active = self.library.active;
                let name = self.library.current().map_or("Midnight", |s| &s.name);
                let pick = egui::ComboBox::from_id_salt("choose set")
                    .width(148.)
                    .selected_text(name)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut active, None, "Midnight")
                            .named("Select Midnight");
                        for (i, s) in self.library.sets.iter().enumerate() {
                            ui.selectable_value(&mut active, Some(i), &s.name)
                                .named(&format!("Select set {}", s.name));
                        }
                    });
                record_target(&pick.response, "Choose tool set");
                if active != self.library.active {
                    self.library.active = active;
                    self.selected = 0;
                }
            });
        });
        ui.separator();
        let body = (size.y - 112.).max(175.);
        ScrollArea::vertical()
            .id_salt("short window")
            .max_height(body)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.columns(2, |cols| {
                    let h = (body - 68.).max(192.);
                    self.catalog(&mut cols[0], index, h);
                    self.stack(&mut cols[1], index, factory, h);
                });
            });
        ui.separator();
        let mut result = None;
        let valid = self.library.valid();
        ui.horizontal(|ui| {
            let w = ui.available_width();
            let text = if !valid {
                "Give each set and tab a unique name."
            } else if w < 680. {
                "Alt + arrows to reorder"
            } else {
                "Drag tools onto tabs     ·     Alt + ↑ ↓   Tool     Alt + ← →   Tab"
            };
            ui.add_sized(
                [w - 222., 36.],
                egui::Label::new(
                    RichText::new(text)
                        .color(if valid {
                            Color32::LIGHT_GRAY
                        } else {
                            Color32::YELLOW
                        })
                        .size(13.),
                )
                .truncate(),
            );
            if btn(ui, "Cancel", "Cancel tools", true) {
                result = Some(false)
            }
            if ui
                .add_enabled(
                    valid,
                    Button::new(RichText::new("Save & use").strong().color(Color32::BLACK))
                        .min_size(vec2(114., 36.))
                        .fill(GREEN)
                        .corner_radius(8),
                )
                .named("Save tools")
                .clicked()
            {
                result = Some(true)
            }
        });
        result
    }
}
impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn show_library(&mut self, ctx: &Context) -> bool {
        let id = Id::new(LIBRARY);
        let mut draft = if let Some(d) = ctx.data_mut(|d| d.remove_temp::<Draft>(id)) {
            d
        } else if ctx.data_mut(|d| d.remove_temp::<bool>(id)).is_some() {
            Draft {
                library: self.settings.toolbar.library.clone(),
                focus: true,
                ..Default::default()
            }
        } else {
            return false;
        };
        let index = self.tool_index(ctx);
        let factory: Vec<_> = self
            .settings
            .toolbar
            .pins
            .iter()
            .copied()
            .map(shortcut_id)
            .collect();
        let size = (ctx.content_rect().size() - vec2(52., 52.))
            .min(vec2(824., 588.))
            .max(vec2(520., 300.));
        let modal = egui::Modal::new(id)
            .backdrop_color(Color32::from_black_alpha(183))
            .frame(national::surface().inner_margin(18).corner_radius(16))
            .show(ctx, |ui| draft.contents(ui, &index, &factory, size));
        if modal.inner == Some(true) && draft.library.valid() {
            if self.settings.toolbar.library != draft.library {
                self.settings.toolbar.library = draft.library;
                self.settings_checked = None;
                self.request_settings_save();
            }
        } else if modal.inner.is_none() && !modal.should_close() {
            ctx.data_mut(|d| d.insert_temp(id, draft));
            return true;
        }
        ctx.request_repaint();
        true
    }
}
