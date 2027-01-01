//! The editor works on a private snapshot. Radar, replay and weather state
//! stay live, and never enter the layout history.
use super::*;
use crate::settings::radar_layout::{dock::*, Host};
mod camera;
mod inspector;
mod render;
mod slots;

#[derive(Clone, PartialEq)]
struct Snapshot {
    dock: Dock,
    pins: Vec<Tool>,
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Page {
    #[default]
    Panels,
    Shortcuts,
    Workspace,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Exit {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    Picker,
    Layouts,
    Full,
    Profile,
    Library,
    Touch,
    Charts,
}
#[derive(Clone)]
struct Editor {
    original: Snapshot,
    doc: Snapshot,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    gesture: Option<Snapshot>,
    rail: bool,
    live: bool,
    page: Page,
    query: String,
    selected: Item,
    target: Item,
    leave: Option<Exit>,
    finish: Option<bool>,
    notice: String,
}
impl Editor {
    fn new(doc: Snapshot) -> Self {
        Self {
            original: doc.clone(),
            doc,
            undo: vec![],
            redo: vec![],
            gesture: None,
            rail: true,
            live: true,
            page: Page::Panels,
            query: String::new(),
            selected: Item::Panel(Tab::Layers),
            target: MAP,
            leave: None,
            finish: None,
            notice: String::new(),
        }
    }
    fn remember(&mut self, before: Snapshot) {
        if before != self.doc {
            if self.undo.len() >= 64 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear();
        }
    }
    fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(previous) = from.pop() {
            to.push(std::mem::replace(&mut self.doc, previous));
            self.gesture = None;
            self.notice.clear();
        }
    }
}
fn editor(t: &Template) -> Id {
    Id::new(("desktop draft", t.id))
}
pub(super) fn editing(ctx: &Context, t: &Template) -> bool {
    ctx.data(|d| d.get_temp::<bool>(editor(t)).unwrap_or(false))
}
fn update(ctx: &Context, t: &Template, f: impl FnOnce(&mut Editor)) {
    ctx.data_mut(|d| {
        if let Some(e) = d.get_temp_mut_or_default::<Option<Editor>>(editor(t)) {
            f(e);
        }
    });
    ctx.request_repaint();
}
pub(in crate::app::lean_chrome) fn edit_shortcuts(ctx: &Context, t: &Template) -> bool {
    if !editing(ctx, t) {
        return false;
    }
    update(ctx, t, |e| {
        e.rail = true;
        e.page = Page::Shortcuts;
    });
    true
}
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(super) fn leave(ctx: &Context, t: &Template, exit: Exit) {
    update(ctx, t, |e| e.leave = Some(exit));
}
pub(in crate::app::lean_chrome) fn start(app: &HookEchoApp, ctx: &Context, t: &Template) {
    if editing(ctx, t) {
        return;
    }
    let e = Editor::new(Snapshot {
        dock: app.current_dock(t),
        pins: app.settings.toolbar.pins.clone(),
    });
    ctx.data_mut(|d| {
        d.insert_temp(editor(t), Some(e));
        d.insert_temp(editor(t), true);
        d.remove::<Item>(editor(t).with("max"));
    });
    ctx.request_repaint();
}
pub(super) fn expanded(ctx: &Context, t: &Template) -> bool {
    ctx.data(|d| d.get_temp::<Item>(editor(t).with("max")).is_some())
}
pub(super) fn expand(ctx: &Context, t: &Template) {
    let id = editor(t).with("max");
    ctx.data_mut(|d| {
        if d.get_temp::<Item>(id).is_some() {
            d.remove::<Item>(id);
        } else {
            d.insert_temp(id, MAP);
        }
    });
    ctx.request_repaint();
}
pub(super) fn draft_header(ui: &mut Ui, r: Rect, t: &Template) {
    let ctx = ui.ctx().clone();
    // Always move, never clone the undo stack during the paint pass.
    let Some(mut e) = ctx
        .data_mut(|d| d.remove_temp::<Option<Editor>>(editor(t)))
        .flatten()
    else {
        return;
    };
    let hot = !ctx.text_edit_focused()
        && !egui::Popup::is_any_open(&ctx)
        && ctx.memory(|m| m.top_modal_layer().is_none());
    let mut bar = child_ui(ui, r, editor(t));
    bar.spacing_mut().interact_size.y = 32.;
    bar.spacing_mut().item_spacing.x = 6.;
    bar.horizontal_centered(|ui| {
        if r.width() > 720. {
            ui.strong(format!("{}  ·  Draft", t.name));
            ui.separator();
        }
        // Match the more specific chord first. A fast key release may already
        // have cleared the frame's modifier state while the event is still queued.
        let redo_key = hot
            && ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
            });
        let undo_key = hot
            && !redo_key
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        for (redo, icon, name, enabled) in [
            (false, ph::ARROW_U_UP_LEFT, "Undo", !e.undo.is_empty()),
            (true, ph::ARROW_U_UP_RIGHT, "Redo", !e.redo.is_empty()),
        ] {
            let pressed = if redo { redo_key } else { undo_key };
            if ui
                .add_enabled(enabled, egui::Button::new(icon))
                .named(name)
                .clicked()
                || pressed
            {
                e.history(redo);
            }
        }
        ui.checkbox(&mut e.live, "Live resize");
        if expanded(&ctx, t) {
            if ui.button("Restore panels").clicked() {
                expand(&ctx, t);
            }
        } else if ui.selectable_label(e.rail, "Panels").clicked() {
            e.rail = !e.rail;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let c = active();
            let done = egui::Button::new(egui::RichText::new("Save & finish").strong().color(c.bg))
                .fill(c.selection_green());
            if ui.add(done).clicked() {
                e.finish = Some(true);
            }
            if ui.button("Cancel").clicked()
                || (hot
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
            {
                e.finish = Some(false);
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(editor(t), Some(e)));
}

fn confirmation(ctx: &Context, e: &mut Editor) {
    if e.doc == e.original {
        e.finish = Some(false);
        return;
    }
    let modal = egui::Modal::new(Id::new("save dock before leaving")).show(ctx, |ui| {
        ui.heading("Save your layout before leaving?");
        ui.add_space(10.);
        ui.horizontal(|ui| {
            if ui.button("Save & leave").clicked() {
                e.finish = Some(true);
            }
            if ui.button("Discard & leave").clicked() {
                e.finish = Some(false);
            }
            if ui.button("Keep editing").clicked() {
                e.leave = None;
            }
        });
    });
    if modal.should_close() {
        e.leave = None;
    }
}

impl HookEchoApp {
    fn current_dock(&self, t: &Template) -> Dock {
        self.settings
            .radar_layout
            .docks
            .get(&t.id)
            .cloned()
            .unwrap_or_else(|| Dock::new(t))
    }
    fn store_dock(&mut self, t: &Template, dock: Dock) {
        if dock == Dock::new(t) {
            self.settings.radar_layout.docks.remove(&t.id);
        } else if dock.valid() {
            self.settings.radar_layout.docks.insert(t.id, dock);
        }
        self.settings_checked = None;
        self.request_settings_save();
    }
    fn exit_dock(&mut self, ctx: &Context, exit: Exit) {
        match exit {
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            Exit::Picker => super::picker::open(ctx),
            Exit::Layouts => toolbar::editor::browse(ctx, &self.settings.toolbar),
            Exit::Full => {
                self.settings.radar_layout.factory = crate::settings::radar_layout::Factory::Inset;
                self.settings_checked = None;
                self.request_settings_save();
            }
            Exit::Library => library::request(ctx),
            Exit::Touch => self.edit_touch(ctx, false),
            Exit::Profile | Exit::Charts => self.edit_part(
                ctx,
                if exit == Exit::Charts {
                    "charts"
                } else {
                    "layout"
                },
            ),
        }
    }
    pub(super) fn render_dock(&mut self, root: &mut Ui, t: &Template, id: Id) {
        let ctx = root.ctx().clone();
        let mut draft = ctx
            .data_mut(|d| d.remove_temp::<Option<Editor>>(editor(t)))
            .flatten();
        if let Some(e) = draft.as_mut() {
            let before = e.doc.clone();
            let index = self.tool_index(&ctx);
            if e.rail && !expanded(&ctx, t) {
                let rail = egui::Panel::left(id.with("inspector"))
                    .exact_size(272.)
                    .resizable(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(self.studio_ink().bg)
                            .inner_margin(10),
                    )
                    .show(root, |ui| {
                        inspector::show(ui, e, t, &index, self.can_edit_layout(&ctx))
                    });
                self.mobile_occlusion.push(rail.response.rect);
            }
            let result = self.paint_dock(root, t, &mut e.doc.dock, true, e.live);
            if let Some(target) = result.target {
                e.rail = true;
                e.page = Page::Panels;
                e.target = target;
            }
            if result.invalid {
                e.notice = "Choose a different group or unpin this tab first.".into();
            }
            if result.dragging {
                e.gesture.get_or_insert(before);
            } else {
                let previous = e.gesture.take().unwrap_or(before);
                e.remember(previous);
            }
            if e.leave.is_some() {
                confirmation(&ctx, e);
            }
            if let Some(save) = e.finish {
                if save {
                    self.settings.toolbar.pins = e.doc.pins.clone();
                    self.store_dock(t, e.doc.dock.clone());
                }
                ctx.data_mut(|d| {
                    d.remove::<bool>(editor(t));
                    d.remove::<Item>(editor(t).with("max"));
                    d.remove::<Item>(id.with("drawer"));
                });
                if let Some(exit) = e.leave {
                    self.exit_dock(&ctx, exit);
                }
                ctx.request_repaint();
            } else {
                ctx.data_mut(|d| d.insert_temp(editor(t), draft));
            }
        } else {
            let moving = id.with("dragging");
            let pending = ctx
                .data_mut(|d| d.remove_temp::<Option<Dock>>(moving))
                .flatten();
            let dragging = pending.is_some();
            let mut dock = pending.unwrap_or_else(|| self.current_dock(t));
            let result = self.paint_dock(root, t, &mut dock, false, true);
            if result.dragging {
                ctx.data_mut(|d| d.insert_temp(moving, Some(dock)));
            } else if result.changed || dragging {
                self.store_dock(t, dock);
            }
        }
    }
}

#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "android"))))]
mod tests {
    use super::*;
    #[test]
    fn undo_redo_and_cancel_include_draft_pins_and_placement() {
        let t = &templates()[0];
        let initial = Snapshot {
            dock: Dock::new(t),
            pins: Tool::DEFAULT_PINS.to_vec(),
        };
        let mut e = Editor::new(initial.clone());
        e.doc.pins.swap(0, 1);
        assert!(e.doc.dock.place(
            Item::Panel(Tab::Layers),
            Destination::Beside(MAP, Edge::Left)
        ));
        let edited = e.doc.clone();
        e.remember(initial.clone());
        e.history(false);
        assert!(e.doc == initial);
        e.history(true);
        assert!(e.doc == edited);
        e.history(false);
        e.doc.pins.clear();
        e.remember(initial.clone());
        assert!(e.redo.is_empty() && e.original == initial);
    }
}
