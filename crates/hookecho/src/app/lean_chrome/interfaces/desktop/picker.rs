//! Native desktop layout switcher. The map and all live panels keep running behind it.
use super::*;
use crate::settings::radar_layout::{Factory, Profiles};
use crate::workspace_style::Ink;
use egui::Key;

mod previews;

const BUTTON: &str = "Choose radar layout";
const PICKER: &str = "Desktop radar layouts";

#[derive(Clone, Default)]
struct Picker {
    gallery: Option<previews::Gallery>,
    initialized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Stay,
    Close,
    Compact,
    Previews,
    Use(Factory),
    Controls,
    Saved,
}

pub(super) fn open(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new(PICKER), Picker::default()));
    ctx.request_repaint();
}

pub(in crate::app::lean_chrome::interfaces) fn button(
    ui: &mut Ui,
    r: Rect,
    template: Option<&Template>,
    c: Ink,
) {
    let name = template.map_or("Full map", |t| &t.name);
    let response = ui
        .interact(r, Id::new(BUTTON), Sense::click())
        .named_hint(BUTTON, &format!("{name} · Switch layout"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let expanded = ui.memory(|m| {
        m.top_modal_layer().is_some_and(|layer| {
            layer.id == Id::new(PICKER) || layer.id == Id::new(PICKER).with("previews")
        })
    });
    studio_bar::highlight(ui, &response, expanded, c);
    let center = r.left_center() + vec2(19., 0.);
    if let Some(t) = template {
        diagram(ui, t, center, c.selection_green());
    } else {
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            ph::LAYOUT,
            FontId::proportional(23.),
            c.selection_green(),
        );
    }
    label(
        ui,
        r.with_min_x(r.left() + 34.),
        if expanded {
            ph::CARET_UP
        } else {
            ph::CARET_DOWN
        },
        13.,
        c.text,
    );
    if response.clicked() {
        if let Some(t) = template.filter(|t| editing(ui.ctx(), t)) {
            workspace::leave(ui.ctx(), t, workspace::Exit::Picker);
        } else {
            open(ui.ctx());
        }
    }
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn show_layout_picker(&mut self, ctx: &Context) -> bool {
        let id = Id::new(PICKER);
        let Some(mut picker) = ctx.data_mut(|d| d.remove_temp::<Picker>(id)) else {
            return false;
        };
        match picker.show(ctx, &self.settings.radar_layout, self.studio_ink()) {
            Action::Use(factory) => {
                self.use_radar_layout(ctx, None, factory);
                if let Some(t) = self.settings.radar_layout.template() {
                    if workspace::expanded(ctx, t) {
                        workspace::expand(ctx, t);
                    }
                    if factory == Factory::Workspace {
                        start(self, ctx, t);
                    }
                }
            }
            Action::Controls => toolbar::editor::request(ctx),
            Action::Saved => toolbar::editor::browse(ctx, &self.settings.toolbar),
            Action::Close => ctx.memory_mut(|m| m.request_focus(Id::new(BUTTON))),
            action => {
                match action {
                    Action::Compact => picker = Picker::default(),
                    Action::Previews => picker.gallery = Some(Default::default()),
                    _ => (),
                }
                ctx.data_mut(|d| d.insert_temp(id, picker));
                if action == Action::Stay {
                    return true;
                }
            }
        }
        ctx.request_repaint();
        true
    }
}

impl Picker {
    fn show(&mut self, ctx: &Context, profiles: &Profiles, c: Ink) -> Action {
        let screen = ctx.content_rect();
        let selected = profiles.active.is_none().then_some(profiles.factory);
        let id = Id::new(PICKER);
        let frame = egui::Frame::NONE
            .fill(c.bg)
            .stroke(Stroke::new(1., c.border))
            .corner_radius(12);
        if let Some(gallery) = &mut self.gallery {
            let modal = egui::Modal::new(id.with("previews"))
                .frame(frame.inner_margin(12))
                .show(ctx, |ui| {
                    ui.set_width((screen.width() - 56.).clamp(230., 900.));
                    ui.set_max_height((screen.height() - 60.).max(180.));
                    gallery.show(ui, selected, c)
                });
            return if modal.should_close() {
                if gallery.back() {
                    Action::Stay
                } else {
                    Action::Compact
                }
            } else {
                modal.inner
            };
        }

        let anchor = ctx
            .read_response(Id::new(BUTTON))
            .map_or(vec2(8., 52.), |r| {
                r.rect.left_bottom() - screen.min + vec2(0., 4.)
            });
        let area = egui::Modal::default_area(id).anchor(Align2::LEFT_TOP, anchor);
        let modal = egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::TRANSPARENT)
            .frame(frame.inner_margin(7))
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 32.).clamp(220., 310.));
                ui.spacing_mut().item_spacing = vec2(5., 5.);
                ui.spacing_mut().interact_size.y = 28.;
                let mut action = Action::Stay;
                ui.horizontal(|ui| {
                    ui.add_space(4.);
                    ui.strong("Radar layouts");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(ph::X).named("Close radar layouts").clicked() {
                            action = Action::Close;
                        }
                        if ui
                            .button(format!("{}  Previews", ph::IMAGES))
                            .named("Previews")
                            .clicked()
                        {
                            action = Action::Previews;
                        }
                        if !profiles.saved.is_empty()
                            && ui.button(ph::FOLDER_OPEN).named("Saved layouts").clicked()
                        {
                            action = Action::Saved;
                        }
                    });
                });
                let height = (screen.height() - anchor.y - 145.).max(80.);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        if let Some(t) = self.tiles(ui, selected, c, height) {
                            action = Action::Use(t);
                        }
                    });
                ui.separator();
                let actions = [
                    (ph::MAP_TRIFOLD, "Full map", Action::Use(Factory::Inset)),
                    (ph::LAYOUT, "My workspace", Action::Use(Factory::Workspace)),
                    (ph::ROWS, "My dock", Action::Use(Factory::Dock)),
                    (ph::SLIDERS_HORIZONTAL, "Radar controls", Action::Controls),
                ];
                for pair in actions.chunks(2) {
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                        for &(icon, name, target) in pair {
                            let active = selected.is_some_and(|t| target == Action::Use(t));
                            let button = egui::Button::new(format!("{icon}  {name}"))
                                .selected(active)
                                .min_size(vec2(width, 34.))
                                .truncate();
                            if ui.add(button).named(name).clicked() {
                                action = target;
                            }
                        }
                    });
                }
                action
            });
        if modal.should_close() {
            Action::Close
        } else {
            modal.inner
        }
    }

    fn tiles(
        &mut self,
        ui: &mut Ui,
        selected: Option<Factory>,
        c: Ink,
        height: f32,
    ) -> Option<Factory> {
        let catalog = templates();
        let tile_id = |t: &Template| Id::new((PICKER, t.id));
        let focused = ui.memory(|m| m.focused());
        let mut target = None;
        // The first sizing pass disables widgets, and the opening click would
        // otherwise surrender focus as soon as the selected tile is drawn.
        if !self.initialized && !ui.is_sizing_pass() && !ui.input(|i| i.pointer.any_click()) {
            target = Some(
                catalog
                    .iter()
                    .position(|t| Some(t.id) == selected)
                    .unwrap_or(0),
            );
            self.initialized = true;
        } else if let Some(i) = catalog.iter().position(|t| Some(tile_id(t)) == focused) {
            target = ui.input_mut(|input| {
                let mut pressed = |key| input.consume_key(egui::Modifiers::NONE, key);
                if pressed(Key::ArrowLeft) {
                    Some(i.saturating_sub(1))
                } else if pressed(Key::ArrowRight) {
                    Some((i + 1).min(catalog.len() - 1))
                } else if pressed(Key::ArrowUp) {
                    Some(i.checked_sub(2).unwrap_or(i))
                } else if pressed(Key::ArrowDown) {
                    Some(if i + 2 < catalog.len() { i + 2 } else { i })
                } else if pressed(Key::Home) {
                    Some(0)
                } else if pressed(Key::End) {
                    Some(catalog.len() - 1)
                } else {
                    None
                }
            });
        }
        if let Some(i) = target {
            ui.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                m.request_focus(tile_id(&catalog[i]));
            });
        }
        let spacing = ui.spacing().item_spacing;
        let size = vec2(
            (ui.available_width() - spacing.x) / 2.,
            ((height - 4. * spacing.y) / 5.).clamp(52., 66.),
        );
        let mut choice = None;
        for row in catalog.chunks(2) {
            ui.horizontal(|ui| {
                for t in row {
                    let on = selected == Some(t.id);
                    let (_, r) = ui.allocate_space(size);
                    let response = ui
                        .interact(r, tile_id(t), Sense::click())
                        .named_toggle_hint(&format!("Use {}", t.name), on, &t.hint)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                    let hot = response.hovered() || response.has_focus();
                    let accent = c.selection_green();
                    let fill = if on {
                        c.surface.lerp_to_gamma(accent, 0.16)
                    } else if hot {
                        c.selected()
                    } else {
                        c.surface
                    };
                    let border = if on || hot { accent } else { c.border };
                    let painter = ui.painter_at(r);
                    painter.rect(
                        r,
                        8,
                        fill,
                        Stroke::new(if hot { 1.5 } else { 1. }, border),
                        StrokeKind::Inside,
                    );
                    diagram(
                        ui,
                        t,
                        r.center() - vec2(0., 9.),
                        if on { accent } else { c.muted() },
                    );
                    painter.text(
                        r.center() + vec2(0., 14.),
                        Align2::CENTER_CENTER,
                        &t.name,
                        FontId::proportional(13.),
                        c.text,
                    );
                    if on {
                        painter.text(
                            r.right_top() + vec2(-15., 14.),
                            Align2::CENTER_CENTER,
                            ph::CHECK,
                            FontId::proportional(15.),
                            accent,
                        );
                    }
                    if response.clicked() {
                        choice = Some(t.id);
                    }
                }
            });
        }
        choice
    }
}

#[cfg(test)]
mod tests;
