//! Shared editor for the first-run draft and the live interface picker.
//! Only Done commits the draft. The live map remains independent of setup.
use super::{paint, HookEchoApp, Key};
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

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn edit_toolbar(&mut self, ctx: &Context) -> bool {
        let id = Id::new(EDITOR);
        let mut editor = if ctx.data_mut(|d| d.remove_temp::<bool>(id)).is_some() {
            Editor::new(&self.settings.toolbar)
        } else if let Some(editor) = ctx.data_mut(|d| d.remove_temp::<Editor>(id)) {
            editor
        } else {
            return false;
        };
        if let Some(save) = editor.show(ctx, paint()) {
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

impl Key {
    pub(in crate::app::lean_chrome) fn studio_label(self) -> (&'static str, &'static str) {
        match self {
            Self::Mrms => (ph::STACK_SIMPLE, "MRMS"),
            Self::Spc => (ph::WARNING, "SPC"),
            Self::Forecast => (ph::CLOUD_SUN, "Forecast"),
            Self::Controls => (ph::GEAR, "Settings"),
            Self::Colors => (ph::PALETTE, "Map and Colors"),
            Self::MapTools => (ph::PENCIL_RULER, "Map Tools"),
            Self::Field => (ph::CROSSHAIR, "Field Mode"),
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

pub(in crate::app::lean_chrome) fn shortcut(ui: &mut Ui, prefs: &ToolbarPrefs, c: Ink) -> bool {
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), 46.));
    let name = "Customize top bar";
    let response = hit(ui, r, ui.id().with(EDITOR)).named(name);
    panel(ui, r, c, response.hovered() || response.has_focus());
    let status = format!("{} / {} pinned", prefs.pins.len(), Key::PINNABLE.len());
    text(
        ui,
        r.shrink(12.),
        Align2::LEFT_CENTER,
        ph::SLIDERS_HORIZONTAL,
        20.,
        c.secondary,
    );
    let right = r.right() - 32.;
    let title = r.with_min_x(r.left() + 41.).with_max_x(right);
    text(
        ui,
        title,
        Align2::LEFT_CENTER,
        name,
        if r.width() < 310. { 13. } else { 15. },
        c.text,
    );
    if r.width() > 278. {
        text(ui, title, Align2::RIGHT_CENTER, &status, 12., c.secondary);
    }
    text(
        ui,
        r.shrink(11.),
        Align2::RIGHT_CENTER,
        ph::CARET_RIGHT,
        15.,
        c.accent,
    );
    response.clicked()
}

#[derive(Clone, Default)]
pub(in crate::app::lean_chrome) struct Editor {
    pub(in crate::app::lean_chrome) prefs: ToolbarPrefs,
}
impl Editor {
    pub(in crate::app::lean_chrome) fn new(prefs: &ToolbarPrefs) -> Self {
        Self {
            prefs: prefs.clone(),
        }
    }

    pub(in crate::app::lean_chrome) fn show(&mut self, ctx: &Context, c: Ink) -> Option<bool> {
        let screen = ctx.content_rect();
        let pad = if screen.width() < 450. || screen.height() < 460. {
            10
        } else {
            18
        };
        let w = (screen.width() - (pad * 2 + 20) as f32).clamp(224., 446.);
        let h = (screen.height() - (pad * 2 + 20) as f32).clamp(205., 620.);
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
                    "Customize shortcuts",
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
