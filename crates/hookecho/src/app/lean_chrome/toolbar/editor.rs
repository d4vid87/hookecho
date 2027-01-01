//! Live top bar editor. Only Done commits the draft.
use super::{paint, HookEchoApp, Key};
use crate::settings::radar_layout::Factory;
use crate::{settings::ToolbarPrefs, ui::a11y::Named as _, workspace_style::Ink};
use egui::{
    vec2, Align2, Color32, Context, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};
use egui_phosphor::regular as ph;

const EDITOR: &str = "Studio pin editor";
pub(in crate::app::lean_chrome) fn request(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new(EDITOR), true));
    ctx.request_repaint();
}

pub(in crate::app::lean_chrome) fn browse(ctx: &Context, prefs: &ToolbarPrefs) {
    let mut editor = Editor::new(prefs);
    editor.saved = true;
    ctx.data_mut(|d| d.insert_temp(Id::new(EDITOR), editor));
    ctx.request_repaint();
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn use_radar_layout(
        &mut self,
        ctx: &Context,
        name: Option<String>,
        factory: Factory,
    ) {
        super::super::layout::panels::reset_focus(ctx);
        if Factory::NATIVE {
            ctx.data_mut(|d| d.remove::<Factory>(Id::new(super::super::interfaces::desktop::LAST_TEMPLATE)));
        }
        self.settings.radar_layout.active = name;
        self.settings.radar_layout.factory = factory;
        self.settings_checked = None;
        self.request_settings_save();
    }

    fn edit_selected_layout(&mut self, ctx: &Context) {
        if let Some(template) = self.settings.radar_layout.template() {
            super::super::interfaces::desktop::start(self, ctx, template);
        } else {
            self.begin_layout();
        }
    }

    pub(in crate::app::lean_chrome) fn edit_toolbar(&mut self, ctx: &Context, template: Option<&crate::settings::radar_layout::Template>) -> bool {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if self.show_layout_picker(ctx) {
            return true;
        }
        if self.show_library(ctx) {
            return true;
        }
        let id = Id::new(EDITOR);
        #[cfg(target_arch = "wasm32")]
        if let Some((action, pins)) = super::super::react::take(ctx) {
            match action.as_str() {
                "save" if self.settings.toolbar.pins != pins => {
                    self.settings.toolbar.pins = pins;
                    self.settings_checked = None;
                    self.request_settings_save();
                }
                "save" => (),
                "touch" => self.edit_touch(ctx, false),
                "library" => super::super::library::request(ctx),
                "saved" => browse(ctx, &self.settings.toolbar),
                _ => self.edit_part(ctx, &action),
            }
            ctx.request_repaint();
            return true;
        }
        let mut editor = if ctx.data_mut(|d| d.remove_temp::<bool>(id)).is_some() {
            #[cfg(target_arch = "wasm32")]
            if super::super::react::open(
                &self.settings.toolbar,
                self.web_layout(ctx),
                self.settings.radar_layout.active.as_deref(),
            ) {
                return true;
            }
            Editor::new(&self.settings.toolbar)
        } else if let Some(editor) = ctx.data_mut(|d| d.remove_temp::<Editor>(id)) {
            editor
        } else {
            return false;
        };
        let layout = template.is_some() || self.can_edit_layout(ctx);
        if editor.saved {
            match saved_picker(ctx, &self.settings.radar_layout, layout) {
                #[cfg(target_arch = "wasm32")]
                Choice::Templates => super::super::react::browse_templates(),
                Choice::Edit => self.edit_selected_layout(ctx),
                Choice::Use(name, factory) => self.use_radar_layout(ctx, name, factory),
                Choice::Close => {}
                Choice::Back => {
                    request(ctx);
                }
                Choice::Stay => {
                    ctx.data_mut(|d| d.insert_temp(id, editor));
                    return true;
                }
            }
            ctx.request_repaint();
            return true;
        }
        let mut open = false;
        if let Some(save) = editor.show_with_layout(
            ctx,
            paint(),
            Some(editor.prefs == self.settings.toolbar),
            layout.then_some((&mut open, editor.prefs == self.settings.toolbar)),
        ) {
            if ctx
                .data_mut(|d| d.remove_temp::<bool>(id.with("touch")))
                .unwrap_or(false)
            {
                self.edit_touch(ctx, false);
            } else if open {
                self.edit_selected_layout(ctx);
            }
            if save && self.settings.toolbar != editor.prefs {
                self.settings.toolbar = editor.prefs;
                self.settings_checked = None;
                self.request_settings_save();
            }
            ctx.request_repaint();
        } else {
            ctx.data_mut(|d| d.insert_temp(id, editor));
        }
        true
    }
}

enum Choice {
    #[cfg(target_arch = "wasm32")]
    Templates,
    Stay,
    Back,
    Close,
    Edit,
    Use(Option<String>, Factory),
}

fn saved_picker(
    ctx: &Context,
    profiles: &crate::settings::radar_layout::Profiles,
    editable: bool,
) -> Choice {
    let mut choice = Choice::Stay;
    let c = paint();
    let modal = egui::Modal::new(Id::new(EDITOR).with("saved layouts"))
        .frame(
            egui::Frame::NONE
                .fill(c.bg)
                .stroke(Stroke::new(1., c.border))
                .corner_radius(16)
                .inner_margin(16),
        )
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(210., if Factory::NATIVE { 536. } else { 410. }));
            ui.spacing_mut().interact_size.y = 44.;
            ui.vertical_centered(|ui| {
                ui.heading(if Factory::NATIVE { "Radar layouts" } else { "Saved layouts" });
                ui.label("Switch the desktop layout and keep your radar view.");
            });
            ui.add_space(8.);
            let list_top = ui.cursor().top();
            #[cfg(target_arch = "wasm32")]
            if super::super::react::can_browse_templates() {
                let button = egui::Button::new(
                    egui::RichText::new("Browse 10 FlexLayout templates   →")
                        .color(c.selection_green())
                        .size(15.),
                )
                .fill(c.surface)
                .min_size(vec2(ui.available_width(), 44.));
                if ui.add(button).named("Browse templates").clicked() {
                    choice = Choice::Templates;
                }
                ui.add_space(4.);
            }
            let height = (ctx.content_rect().height() - 205. - (ui.cursor().top() - list_top))
                .clamp(88., 388.);
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| {
                    if let Some(t) = super::super::interfaces::desktop::picker(ui, profiles.template()) {
                        choice = Choice::Use(None, t.id);
                    }
                    let mut row = |name: Option<&String>, factory: Factory, label: &str| {
                        let active =
                            profiles.active.as_ref() == name && profiles.factory == factory;
                        let caption = if active {
                            format!("{}   {label}", ph::CHECK)
                        } else {
                            label.to_owned()
                        };
                        let color = if active { c.selection_green() } else { c.text };
                        let action = name.map_or_else(
                            || format!("Use {}", label.split("  ·").next().unwrap_or(label)),
                            |key| format!("Use layout {key}"),
                        );
                        let button =
                            egui::Button::new(egui::RichText::new(caption).color(color).size(15.))
                                .fill(if active { c.selected() } else { c.surface })
                                .min_size(vec2(ui.available_width(), 44.))
                                .truncate();
                        if ui.add(button).named_toggle(&action, active).clicked() {
                            choice = Choice::Use(name.cloned(), factory);
                        }
                    };
                    if Factory::NATIVE {
                        row(None, Factory::Inset, "Inset  ·  Factory");
                    } else {
                        row(None, profiles.factory, "Midnight  ·  Factory");
                    }
                    for key in profiles.saved.keys() {
                        row(
                            Some(key),
                            profiles.factory,
                            &super::super::layout::personal_label(key),
                        );
                    }
                });
            if profiles.saved.is_empty() {
                ui.add_space(6.);
                if profiles.template().is_some() {
                    ui.label("Edit layout saves changes to the selected template.");
                } else {
                    ui.label("Choose Edit layout and Save as to add your own.");
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Back").named("Back to Customize").clicked() {
                    choice = Choice::Back;
                }
                if editable && ui.button("Edit layout").named("Edit layout").clicked() {
                    choice = Choice::Edit;
                }
            });
        });

    if modal.should_close() || crate::platform::take_back_pressed() {
        Choice::Close
    } else {
        choice
    }
}

impl Key {
    pub(in crate::app::lean_chrome) fn studio_label(self) -> (&'static str, &'static str) {
        match self {
            Self::Mrms => (ph::MAP_TRIFOLD, "MRMS"),
            Self::Spc => (ph::POLYGON, "SPC"),
            Self::Forecast => (ph::CLOUD_SUN, "Forecast"),
            Self::Controls => (ph::GEAR, "Settings"),
            Self::Field => (ph::COMPASS, "Field mode"),
            _ => self.description(),
        }
    }

    pub(in crate::app::lean_chrome) fn description(self) -> (&'static str, &'static str) {
        match self {
            Self::Radar => (ph::CROSSHAIR, "Radar"),
            Self::National => (ph::GLOBE, "National Overview"),
            Self::Analysis => (ph::SQUARES_FOUR, "Analysis"),
            Self::Controls => (ph::SLIDERS_HORIZONTAL, "Controls"),
            Self::Detail => (ph::BROADCAST, "Source & tilt"),
            Self::Previous => (ph::SKIP_BACK, "Previous scan"),
            Self::Play => (ph::PLAY, "Play / pause"),
            Self::Next => (ph::SKIP_FORWARD, "Next scan"),
            Self::Rain => (ph::CLOUD_RAIN, "Rain"),
            Self::Velocity => (ph::WIND, "Velocity"),
            Self::Mrms => (ph::STACK_SIMPLE, "MRMS"),
            Self::Spc => (ph::WARNING, "SPC outlook"),
            Self::Day => (ph::CALENDAR, "Outlook day"),
            Self::Live => (ph::BROADCAST, "Go live"),
            Self::Layers => (ph::STACK, "Layers"),
            Self::Forecast => (ph::CLOUD_SUN, "Forecast tools"),
            Self::Places => (ph::MAP_PIN, "Places"),
            Self::Colors => (ph::PALETTE, "Map & colors"),
            Self::MapTools => (ph::PENCIL_RULER, "Map tools"),
            Self::Field => (ph::CROSSHAIR, "Field mode"),
            #[cfg(target_arch = "wasm32")]
            Self::Broadcast => (ph::MONITOR_PLAY, "Broadcast"),
        }
    }
}

fn text(ui: &Ui, r: Rect, align: Align2, s: &str, size: f32, color: Color32) {
    ui.painter_at(r).text(
        align.pos_in_rect(&r),
        align,
        s,
        FontId::proportional(size),
        color,
    );
}

fn hit(ui: &Ui, r: Rect, id: Id) -> Response {
    ui.interact(r, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn panel(ui: &Ui, rect: Rect, c: Ink, hot: bool) {
    ui.painter().rect(
        rect,
        10,
        if hot { c.selected() } else { c.surface },
        Stroke::new(1., if hot { c.accent } else { c.border }),
        StrokeKind::Inside,
    );
}

#[derive(Clone, Default)]
struct Editor {
    prefs: ToolbarPrefs,
    saved: bool,
}
impl Editor {
    fn new(prefs: &ToolbarPrefs) -> Self {
        Self {
            prefs: prefs.clone(),
            saved: false,
        }
    }

    fn show_with_layout(
        &mut self,
        ctx: &Context,
        c: Ink,
        library: Option<bool>,
        open: Option<(&mut bool, bool)>,
    ) -> Option<bool> {
        let screen = ctx.content_rect();
        let pad = if screen.width() < 450. || screen.height() < 460. {
            10
        } else {
            18
        };
        let w = (screen.width() - (pad * 2 + 20) as f32).clamp(224., 446.);
        // Leave room for every shortcut when the screen is tall enough.
        // Short screens keep the same scrollable list and fixed footer.
        let links = 3 * usize::from(library.is_some()) + usize::from(open.is_some());
        let full_height = 80. + 48. * links as f32 + 52. * Key::PINNABLE.len() as f32 + 56.;
        let h = (screen.height() - (pad * 2 + 20) as f32).clamp(205., full_height);
        let small = h < 425.;
        let mut result = None;
        let modal = egui::Modal::new(Id::new(EDITOR))
            .backdrop_color(Color32::from_black_alpha(174))
            .frame(
                egui::Frame::NONE
                    .fill(c.bg)
                    .stroke(Stroke::new(1., c.border))
                    .corner_radius(18)
                    .inner_margin(pad),
            )
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.set_height(h);
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                let (_, heading) = ui.allocate_space(vec2(w, if small { 44. } else { 50. }));
                text(
                    ui,
                    heading,
                    Align2::LEFT_CENTER,
                    if self.prefs.library.active.is_some() {
                        "Midnight shortcuts"
                    } else {
                        "Customize shortcuts"
                    },
                    if small { 20. } else { 24. },
                    c.text,
                );
                text(
                    ui,
                    heading,
                    Align2::RIGHT_CENTER,
                    &format!("{} / {}", self.prefs.pins.len(), Key::PINNABLE.len()),
                    15.,
                    c.secondary,
                );
                if !small {
                    let (_, hint) = ui.allocate_space(vec2(w, 30.));
                    text(
                        ui,
                        hint,
                        Align2::LEFT_CENTER,
                        "Use + or − to show or hide tools. Arrows change the order.",
                        13.,
                        c.muted(),
                    );
                }
                if let Some(enabled) = library {
                    let (_, row) = ui.allocate_space(vec2(w, 48.));
                    let r = row.with_max_y(row.bottom() - 6.);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    if !enabled {
                        child.disable();
                    }
                    let res = hit(&child, r, ui.id().with("library")).named("Tool library");
                    panel(ui, r, c, res.hovered() || res.has_focus());
                    text(
                        ui,
                        r.shrink(12.),
                        Align2::LEFT_CENTER,
                        "Tool library",
                        15.,
                        if enabled {
                            c.selection_green()
                        } else {
                            c.muted()
                        },
                    );
                    text(
                        ui,
                        r.shrink(12.),
                        Align2::RIGHT_CENTER,
                        "Search, sets & tabs  ›",
                        13.,
                        c.muted(),
                    );
                    if res.clicked() {
                        super::super::library::request(ctx);
                        result = Some(false);
                    }
                }
                if let Some((open, enabled)) = open {
                    let (_, row) = ui.allocate_space(vec2(w, 48.));
                    let r = row.with_max_y(row.bottom() - 6.);
                    let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    if !enabled {
                        row_ui.disable();
                    }
                    let res = hit(&row_ui, r, ui.id().with("layout")).named("Edit layout");
                    panel(ui, r, c, res.hovered() || res.has_focus());
                    text(
                        ui,
                        r.shrink(12.),
                        Align2::LEFT_CENTER,
                        "Edit layout",
                        15.,
                        if enabled {
                            c.selection_green()
                        } else {
                            c.muted()
                        },
                    );
                    text(
                        ui,
                        r.shrink(12.),
                        Align2::RIGHT_CENTER,
                        if enabled {
                            "Controls, panes & charts  ›"
                        } else {
                            "Save or cancel shortcuts first"
                        },
                        13.,
                        c.muted(),
                    );
                    if res.clicked() {
                        *open = true;
                        result = Some(false);
                    }
                }
                if let Some(enabled) = library {
                    if h >= 390. {
                        let (_, row) = ui.allocate_space(vec2(w, 48.));
                        let r = row.with_max_y(row.bottom() - 4.);
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                        if !enabled {
                            child.disable();
                        }
                        let res = hit(&child, r, ui.id().with("saved")).named("Saved layouts");
                        panel(ui, r, c, res.hovered() || res.has_focus());
                        text(
                            ui,
                            r.shrink(12.),
                            Align2::LEFT_CENTER,
                            "Saved layouts",
                            15.,
                            if enabled {
                                c.selection_green()
                            } else {
                                c.muted()
                            },
                        );
                        if r.width() > 300. {
                            text(
                                ui,
                                r.shrink(12.),
                                Align2::RIGHT_CENTER,
                                "Switch or reset  ›",
                                13.,
                                c.muted(),
                            );
                        }
                        if res.clicked() {
                            self.saved = true;
                            ctx.request_repaint();
                        }
                    }
                    if h >= 340. {
                        let (_, row) = ui.allocate_space(vec2(w, 48.));
                        let r = row.with_max_y(row.bottom() - 6.);
                        let res = hit(ui, r, ui.id().with("touch"));
                        let res = if enabled {
                            res.named("Touch layout")
                        } else {
                            res
                        };
                        panel(ui, r, c, enabled && (res.hovered() || res.has_focus()));
                        text(
                            ui,
                            r.shrink(12.),
                            Align2::LEFT_CENTER,
                            "Touch layout",
                            15.,
                            if enabled {
                                c.selection_green()
                            } else {
                                c.muted()
                            },
                        );
                        text(
                            ui,
                            r.shrink(12.),
                            Align2::RIGHT_CENTER,
                            "Dock, Compass & 3D  ›",
                            13.,
                            c.muted(),
                        );
                        if enabled && res.clicked() {
                            ctx.data_mut(|d| d.insert_temp(Id::new(EDITOR).with("touch"), true));
                            result = Some(false);
                        }
                    }
                }
                let remain = ui.available_height() - 56.;
                egui::ScrollArea::vertical()
                    .id_salt("Studio list")
                    .auto_shrink([false, false])
                    .min_scrolled_height(20.)
                    .max_height(remain)
                    .show(ui, |ui| self.list(ui, c));
                ui.add_space(10.);
                let (_, footer) = ui.allocate_space(vec2(w, 46.));
                let save = footer.with_min_x(footer.right() - (w * 0.34).min(154.));
                let cancel = footer
                    .with_max_x(save.left() - 6.)
                    .with_min_x(save.left() - 6. - (w * 0.29).min(102.));
                let reset = footer.with_max_x((cancel.left() - 6.).min(footer.left() + 106.));
                for (r, label, name) in [
                    (reset, "Reset", "Reset pins"),
                    (cancel, "Cancel", "Cancel pins"),
                    (save, "Done", "Save pins"),
                ] {
                    let action = hit(ui, r, ui.id().with(name)).named(name);
                    let primary = r == save;
                    let hot = action.hovered() || action.has_focus();
                    if primary {
                        ui.painter()
                            .rect_filled(r, 10, if hot { c.secondary } else { c.accent });
                    } else if hot || r == cancel {
                        panel(ui, r, c, hot);
                    }
                    text(
                        ui,
                        r,
                        Align2::CENTER_CENTER,
                        label,
                        15.,
                        if primary {
                            c.bg
                        } else if r == reset {
                            c.secondary
                        } else {
                            c.text
                        },
                    );
                    if action.clicked() {
                        if r == reset {
                            self.prefs.pins = Key::DEFAULT_PINS.to_vec();
                        } else {
                            result = Some(primary);
                        }
                    }
                }
            });
        if modal.should_close() || crate::platform::take_back_pressed() {
            result = Some(false);
        }
        crate::platform::set_back_consumed(result.is_none());
        result
    }

    fn list(&mut self, ui: &mut Ui, c: Ink) {
        let pins = &mut self.prefs.pins;
        let mut keys = pins.clone();
        keys.extend(Key::PINNABLE.into_iter().filter(|k| !pins.contains(k)));
        let n = pins.len();
        for (i, k) in keys.into_iter().enumerate() {
            let (icon, caption) = k.studio_label();
            let name = k.description().1;
            let pinned = i < n;
            let (_, row) = ui.allocate_space(vec2(ui.available_width(), 52.));
            let cell = row.shrink2(vec2(0., 2.));
            let id = ui.id().with(k);
            let right = cell.right() - 44.;
            let label = cell.with_max_x(if pinned { right - 80. } else { right });
            let toggle =
                hit(ui, cell.with_min_x(right), id).named_toggle(&format!("Pin {name}"), pinned);
            let body = hit(ui, label, id.with("label")).named_toggle(name, pinned);
            let hot = toggle.hovered() || toggle.has_focus() || body.hovered() || body.has_focus();
            if pinned || hot {
                panel(ui, cell, c, hot);
            }
            let shade = if pinned { c.secondary } else { c.text };
            text(ui, cell.shrink(12.), Align2::LEFT_CENTER, icon, 19., shade);
            text(
                ui,
                label.with_min_x(cell.left() + 41.),
                Align2::LEFT_CENTER,
                caption,
                14.,
                shade,
            );
            text(
                ui,
                cell.with_min_x(right),
                Align2::CENTER_CENTER,
                if pinned { ph::MINUS } else { ph::PLUS },
                19.,
                shade,
            );
            if toggle.clicked() || body.clicked() {
                if pinned {
                    pins.remove(i);
                } else {
                    pins.push(k);
                }
                ui.ctx().request_repaint();
            }
            if pinned {
                for (offset, icon, dir, to) in [
                    (80., ph::CARET_UP, "up", i.checked_sub(1)),
                    (40., ph::CARET_DOWN, "down", (i + 1 < n).then_some(i + 1)),
                ] {
                    let Some(to) = to else { continue };
                    let r = cell
                        .with_min_x(right - offset)
                        .with_max_x(right - offset + 40.);
                    let move_pin = hit(ui, r, id.with(dir)).named(&format!("Move {name} {dir}"));
                    if move_pin.hovered() || move_pin.has_focus() {
                        ui.painter().rect_filled(r.shrink(3.), 7, c.selected());
                    }
                    text(ui, r, Align2::CENTER_CENTER, icon, 17., c.text);
                    if move_pin.clicked() {
                        pins.swap(i, to);
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
    }
}
