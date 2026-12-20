//! Shared editor for the first-run draft and the live interface picker.
//! Only Done commits the draft. The live map remains independent of setup.
use super::{custom, paint, HookEchoApp, Key};
use crate::{
    settings::ToolbarPrefs,
    ui::a11y::Named as _,
    workspace_style::{Ink, Layout},
};
use egui::{
    pos2, vec2, Align2, Color32, Context, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};
use egui_phosphor::regular as ph;

const EDITOR: &str = "bottom bar editor";
const ROW: f32 = 53.;

#[derive(Clone, Copy, Default)]
pub(in crate::app::lean_chrome) struct View {
    national: bool,
    analysis: bool,
    day: bool,
    live: bool,
    player: bool,
}
impl View {
    pub(in crate::app::lean_chrome) fn for_layout(layout: Layout) -> Self {
        let analysis = layout.panes() > 1 || layout == Layout::Atlas;
        Self {
            analysis,
            player: !analysis && layout.experience(),
            ..Self::default()
        }
    }
    fn contains(self, key: Key) -> bool {
        custom::available(
            key,
            self.national,
            self.analysis,
            self.day,
            self.live,
            self.player,
        )
    }
}

pub(in crate::app::lean_chrome) fn request(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new(EDITOR), true));
    ctx.request_repaint();
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn edit_toolbar(&mut self, ctx: &Context) -> bool {
        let id = Id::new(EDITOR);
        let mut editor = if ctx.data_mut(|d| d.remove_temp::<bool>(id)).is_some() {
            let national = self.lean_national_active() || self.comparing_forecast();
            let timeline = &self.views[self.active].timeline;
            Editor::new(
                &self.settings.toolbar,
                View {
                    national,
                    analysis: self.analyst_open && !national,
                    day: self.filters.outlook_day != 0,
                    live: !national && (!timeline.following || timeline.cut_playback),
                    player: self.floating_legend(),
                },
            )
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
    fn description(self) -> (&'static str, &'static str) {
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
        }
    }

    fn context(self) -> &'static str {
        match self {
            Self::Previous | Self::Next => "Analysis",
            Self::Play => "Analysis or original layouts",
            Self::Rain | Self::Velocity => "Original layouts",
            Self::Mrms => "Local radar",
            Self::Spc => "Local or national radar",
            Self::Day => "With SPC outlook",
            Self::Live => "During replay",
            _ => "Radar or analysis",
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
    let name = "Customize bottom bar";
    let response = hit(ui, r, ui.id().with(EDITOR)).named(name);
    panel(ui, r, c, response.hovered() || response.has_focus());
    let status = if prefs.hidden || prefs.disabled.len() == Key::ALL.len() {
        "Hidden"
    } else if prefs.is_standard() {
        "Default"
    } else {
        "Custom"
    };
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
        text(ui, title, Align2::RIGHT_CENTER, status, 12., c.secondary);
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

pub(in crate::app::lean_chrome) fn preview(
    ui: &Ui,
    rect: Rect,
    prefs: &ToolbarPrefs,
    view: View,
    c: Ink,
) {
    let keys = prefs
        .order
        .iter()
        .copied()
        .filter(|&k| view.contains(k) && prefs.enabled(k));
    let count = keys.clone().count();
    if prefs.hidden || count == 0 {
        text(
            ui,
            rect,
            Align2::CENTER_CENTER,
            if prefs.hidden {
                "Hidden  ·  Restore from Switch UI"
            } else {
                "No buttons in this view"
            },
            13.,
            c.secondary,
        );
        return;
    }
    let w = (rect.width() / count as f32).min(45.);
    let d = (w - 1.).min(rect.height()).min(32.);
    for (i, key) in keys.enumerate() {
        let t = Rect::from_center_size(
            rect.center() + vec2((i as f32 + 0.5 - count as f32 / 2.) * w, 0.),
            vec2(d, d),
        );
        let active = key
            == if view.national {
                Key::National
            } else if view.analysis {
                Key::Analysis
            } else {
                Key::Radar
            };
        if active {
            ui.painter().rect_filled(t, 6, c.accent);
        }
        text(
            ui,
            t,
            Align2::CENTER_CENTER,
            key.description().0,
            (d * 0.82).min(20.),
            if active { c.bg } else { c.text },
        );
    }
}

#[derive(Clone, Default)]
pub(in crate::app::lean_chrome) struct Editor {
    pub(in crate::app::lean_chrome) prefs: ToolbarPrefs,
    view: View,
    all: bool,
}

impl Editor {
    pub(in crate::app::lean_chrome) fn new(prefs: &ToolbarPrefs, view: View) -> Self {
        Self {
            prefs: prefs.clone(),
            view,
            all: false,
        }
    }

    pub(in crate::app::lean_chrome) fn show(&mut self, ctx: &Context, c: Ink) -> Option<bool> {
        let screen = ctx.content_rect();
        let pad = if screen.width() < 450. || screen.height() < 460. {
            10
        } else {
            18
        };
        let w = (screen.width() - (pad * 2 + 20) as f32).clamp(224., 520.);
        let h = (screen.height() - (pad * 2 + 20) as f32).clamp(205., 746.);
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
                    "Bottom bar",
                    if small { 20. } else { 24. },
                    c.text,
                );
                let toggle = heading.with_min_x(heading.right() - 122.);
                let bar = hit(ui, toggle, ui.id().with("visible"))
                    .named_toggle("Show bottom bar", !self.prefs.hidden);
                if bar.clicked() {
                    self.prefs.hidden = !self.prefs.hidden;
                }
                let visible = !self.prefs.hidden;
                let track =
                    Rect::from_center_size(toggle.right_center() - vec2(26., 0.), vec2(46., 26.));
                let progress = if crate::ui::motion::reduced() {
                    if visible {
                        1.
                    } else {
                        0.
                    }
                } else {
                    ctx.animate_bool_with_time(bar.id, visible, 0.14)
                };
                ui.painter()
                    .rect_filled(track, 14, if visible { c.accent } else { c.border });
                ui.painter().circle_filled(
                    track.center() + vec2((progress - 0.5) * 20., 0.),
                    10.,
                    if visible { c.bg } else { c.text },
                );
                if bar.has_focus() || bar.hovered() {
                    ui.painter().rect_stroke(
                        track.expand(3.),
                        16,
                        Stroke::new(1., c.accent),
                        StrokeKind::Outside,
                    );
                }
                text(
                    ui,
                    toggle.with_max_x(track.left() - 10.),
                    Align2::RIGHT_CENTER,
                    if visible { "Visible" } else { "Hidden" },
                    14.,
                    c.muted(),
                );
                if !small {
                    let (_, strip) = ui.allocate_space(vec2(w, 54.));
                    panel(ui, strip, c, false);
                    preview(ui, strip.shrink(7.), &self.prefs, self.view, c);
                    ui.add_space(10.);
                }
                let (_, tabs) = ui.allocate_space(vec2(w, 44.));
                let half = tabs.width() / 2.;
                let left = tabs.with_max_x(tabs.left() + half - 2.);
                let right = tabs.with_min_x(tabs.left() + half + 2.);
                for (r, all, title) in [(left, false, "This view"), (right, true, "All buttons")] {
                    let target = hit(ui, r, ui.id().with(all)).named_toggle(title, self.all == all);
                    if target.clicked() {
                        self.all = all;
                    }
                    let on = self.all == all;
                    let tint = if on { c.accent } else { c.muted() };
                    ui.painter()
                        .rect_filled(r, 8, if on { c.selected() } else { c.surface });
                    if target.has_focus() || target.hovered() {
                        ui.painter().rect_stroke(
                            r,
                            8,
                            Stroke::new(1., c.accent),
                            StrokeKind::Inside,
                        );
                    }
                    text(ui, r, Align2::CENTER_CENTER, title, 14., tint);
                }
                if !small {
                    let (_, guide) = ui.allocate_space(vec2(w, 38.));
                    let hint = if self.all {
                        "Buttons appear only in the views that use them."
                    } else {
                        "Drag to reorder. Tap an eye to hide a button."
                    };
                    text(
                        ui,
                        guide,
                        Align2::LEFT_CENTER,
                        hint,
                        if w < 310. { 11.5 } else { 13. },
                        c.muted(),
                    );
                }
                let remain = ui.available_height() - 56.;
                egui::ScrollArea::vertical()
                    .id_salt(("toolbar list", self.all))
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
                    (reset, "Reset", "Reset bottom bar"),
                    (cancel, "Cancel", "Cancel bottom bar"),
                    (save, "Done", "Save bottom bar"),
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
                            self.prefs = ToolbarPrefs::default();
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
        // Map indexes through the selected filter. A move can cross contextual
        // keys, but the relative order of all other buttons stays intact.
        let mut indices = [0; Key::ALL.len()];
        let mut n = 0;
        for (index, &key) in self.prefs.order.iter().enumerate() {
            if self.all || self.view.contains(key) {
                indices[n] = index;
                n += 1;
            }
        }
        let top = ui.cursor().top();
        let clip = ui.clip_rect();
        let width = ui.available_width() - 10.;
        let mut movement = None;
        let mut dragging = None;
        for (i, &index) in indices[..n].iter().enumerate() {
            let key = self.prefs.order[index];
            let (icon, name) = key.description();
            let id = ui.id().with(key);
            let (_, slot) = ui.allocate_space(vec2(width, ROW));
            let r = slot.shrink2(vec2(0., 2.));
            let grab = r.with_max_x(r.left() + 40.);
            let drag = ui
                .interact(grab, id.with("grab"), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            let moving = drag.dragged() || drag.drag_stopped();
            if moving {
                if let Some(pos) = drag.interact_pointer_pos() {
                    let y = pos.y.clamp(clip.top(), clip.bottom());
                    let to = (((y - top) / ROW).floor() as usize).min(n - 1);
                    if drag.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        let edge = (clip.height() * 0.2).min(40.);
                        let offset = (clip.top() + edge - pos.y).max(0.)
                            - (pos.y - clip.bottom() + edge).max(0.);
                        if offset != 0. {
                            ui.scroll_with_delta_animation(
                                vec2(0., offset.clamp(-12., 12.)),
                                egui::style::ScrollAnimation::none(),
                            );
                            ui.ctx().request_repaint();
                        }
                        dragging = Some((to, y, name));
                    }
                    if to != i {
                        movement = Some((index, indices[to]));
                    }
                }
            }
            if ui.is_rect_visible(r) {
                crate::ui::a11y::record_target(&drag, &format!("Drag {name}"));
            }
            let on = self.prefs.enabled(key);
            let button_w = (width * 0.15).clamp(38., 44.);
            let right = r.with_min_x(r.right() - button_w);
            let down = right.translate(vec2(-button_w, 0.));
            let up = down.translate(vec2(-button_w, 0.));
            let main = r.with_min_x(grab.right()).with_max_x(up.left());
            let toggle = hit(ui, right, id.with("eye"))
                .named_toggle(&format!("Show {name} on bottom bar"), on);
            let show = hit(ui, main, id.with("name")).named_toggle(&format!("{name} shortcut"), on);
            if show.clicked() || toggle.clicked() {
                self.prefs.set_enabled(key, !on);
            }
            let hot = moving || toggle.has_focus() || show.has_focus() || show.hovered();
            panel(ui, r, c, hot);
            let muted = c.muted().lerp_to_gamma(c.surface, 0.26);
            for dx in [-3., 3.] {
                for dy in [-6., 0., 6.] {
                    ui.painter().circle_filled(
                        grab.center() + vec2(dx, dy),
                        1.5,
                        if drag.hovered() || moving {
                            c.accent
                        } else {
                            muted
                        },
                    );
                }
            }
            let compact = main.width() < 146.;
            let title = if compact {
                match key {
                    Key::National => "National",
                    Key::Forecast => "Forecast",
                    Key::Previous => "Previous",
                    Key::Colors => "Map colors",
                    _ => name,
                }
            } else {
                name
            };
            let body = if main.width() > 150. {
                text(
                    ui,
                    main,
                    Align2::LEFT_CENTER,
                    icon,
                    20.,
                    if on { c.secondary } else { muted },
                );
                main.with_min_x(main.left() + 30.)
            } else {
                main
            };
            let context = if self.all && !self.view.contains(key) && body.width() >= 120. {
                Some(key.context())
            } else {
                None
            };
            text(
                ui,
                if context.is_some() {
                    body.with_max_y(body.bottom() - 16.)
                } else {
                    body
                },
                Align2::LEFT_CENTER,
                title,
                if compact { 12.5 } else { 14.5 },
                if on { c.text } else { muted },
            );
            if let Some(detail) = context {
                text(
                    ui,
                    body.with_min_y(body.top() + 19.),
                    Align2::LEFT_CENTER,
                    detail,
                    11.,
                    c.muted(),
                );
            }
            for (cell, glyph, direction, next) in [
                (up, ph::CARET_UP, "up", i.checked_sub(1)),
                (down, ph::CARET_DOWN, "down", (i + 1 < n).then_some(i + 1)),
            ] {
                let mut tint = c.border;
                if let Some(next) = next {
                    let action = hit(ui, cell, id.with(direction))
                        .named(&format!("Move {name} {direction}"));
                    tint = c.muted();
                    if action.hovered() || action.has_focus() {
                        ui.painter().rect_filled(cell.shrink(3.), 8, c.selected());
                        tint = c.accent;
                    }
                    if action.clicked() {
                        movement = Some((index, indices[next]));
                        ui.scroll_to_rect(
                            slot.translate(vec2(0., (next as f32 - i as f32) * ROW)),
                            None,
                        );
                    }
                }
                text(ui, cell, Align2::CENTER_CENTER, glyph, 17., tint);
            }
            if toggle.hovered() || toggle.has_focus() {
                ui.painter().rect_filled(right.shrink(3.), 8, c.selected());
            }
            text(
                ui,
                right,
                Align2::CENTER_CENTER,
                if on { ph::EYE } else { ph::EYE_SLASH },
                20.,
                if on { c.accent } else { muted },
            );
        }
        if let Some((from, to)) = movement {
            self.prefs.move_to(from, to);
            ui.ctx().request_repaint();
        }
        if let Some((to, y, name)) = dragging {
            let x = ui.min_rect().left();
            let center = top + (to as f32 + 0.5) * ROW;
            let ghost = Rect::from_center_size(
                pos2(x + width / 2., y.clamp(center - 22., center + 22.)),
                vec2(width, 44.),
            );
            ui.painter().rect_filled(ghost, 9, c.accent);
            text(ui, ghost, Align2::CENTER_CENTER, name, 15., c.bg);
        }
    }
}
