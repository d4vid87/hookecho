//! Opt-in radar layout editor. All positions are logical points in the local radar map.
//! A draft owns placement only. Instruments keep their normal data and actions.
use super::{ControlsPage, HookEchoApp};
use crate::settings::radar_layout::{Factory, Layout, Placement, Profiles};
use crate::ui::a11y::Named as _;
use crate::workspace_style::NEON_GREEN;
use egui::{
    pos2, vec2, Align2, Color32, Context, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use egui_phosphor::regular as ph;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Station,
    Playback,
    Warnings,
    Legend,
}
pub(super) mod panels;
use panels::{Page, Resize};
use Part::*;
const PARTS: [Part; 4] = [Station, Playback, Warnings, Legend];
impl Part {
    fn name(self) -> &'static str {
        match self {
            Station => "Station",
            Legend => "Color scale",
            Playback => "Playback",
            Warnings => "Warnings",
        }
    }
    fn base(self) -> Vec2 {
        match self {
            Station => vec2(super::station::INSET_WIDTH, 68.),
            Legend => vec2(58., 244.),
            Playback => vec2(568., 56.),
            Warnings => vec2(148., 54.),
        }
    }
    fn slot(self, l: &mut Layout) -> &mut Option<Placement> {
        match self {
            Station => &mut l.station,
            Legend => &mut l.legend,
            Playback => &mut l.playback,
            Warnings => &mut l.warnings,
        }
    }
    fn get(self, mut l: Layout) -> Placement {
        self.slot(&mut l).unwrap_or(Placement {
            scale: 1.,
            at: match self {
                Station => [0., 0.],
                Warnings => [1., 0.],
                Playback => [0.5, 1.],
                Legend => [1., 0.5],
            },
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub rect: Rect,
    pub zoom: f32,
}
impl Geometry {
    // One layer per control. egui applies the same transform to hit testing,
    // popup anchors and paint, including during a resize.
    pub fn area(self, ctx: &Context, k: Part) -> egui::Area {
        let a = egui::Area::new(Id::new(("inset instrument", k)))
            .order(egui::Order::Middle)
            .fixed_pos(egui::Pos2::ZERO)
            .default_size(k.base())
            .constrain(false)
            .fade_in(false);
        ctx.set_transform_layer(
            a.layer(),
            egui::emath::TSTransform::new(self.rect.min.to_vec2(), self.zoom),
        );
        a
    }
}
#[derive(Clone, Copy)]
pub(in crate::app) struct Plan {
    boxes: [Geometry; 4],
    pub layout: Layout,
    pub editing: bool,
}
impl Plan {
    pub(super) fn get(&self, k: Part) -> Geometry {
        self.boxes[k as usize]
    }
    pub(super) fn detached(mut self, k: Part) -> bool {
        self.editing || k.slot(&mut self.layout).is_some()
    }
    fn new(layout: Layout, map: Rect, editing: bool) -> Option<Self> {
        // Temporarily compact crowded floats. Keep the requested sizes for a larger screen.
        [1.5, 1.0, 0.8]
            .into_iter()
            .find_map(|limit| Self::fit(layout, map, editing, limit))
    }
    fn fit(mut layout: Layout, map: Rect, editing: bool, limit: f32) -> Option<Self> {
        let bounds = map.shrink(12.);
        // Allow for the projection and zoom rail, even when temporarily hidden.
        let rail = Rect::from_min_size(map.right_top() - vec2(144., 0.), vec2(144., 122.));
        let mut used = vec![rail];
        let mut boxes = [Geometry {
            rect: Rect::NOTHING,
            zoom: 1.,
        }; 4];
        // Keep the native playback/scale slots clear for unchanged controls.
        let order = if layout.legend.is_none() && layout.playback.is_some() {
            [Legend, Playback, Station, Warnings]
        } else {
            [Playback, Legend, Station, Warnings]
        };
        for k in order {
            let home = k.slot(&mut layout).is_none();
            if !editing && home && matches!(k, Station | Warnings) {
                continue;
            }
            let p = k.get(layout);
            let zoom = p
                .scale
                .min(if home { 1.5 } else { limit })
                .min(bounds.width() / k.base().x)
                .min(bounds.height() / k.base().y);
            if zoom < 0.79 {
                return None;
            }
            let size = k.base() * zoom;
            let travel = bounds.size() - size;
            let mut at = bounds.min + travel * Vec2::from(p.at);
            if home && k == Legend && !editing {
                at.x = map.right() - size.x;
                at.y = at.y.max(map.top() + 130.);
            }
            let mut rect = Rect::from_min_size(at, size);
            let clear = |r: Rect| !used.iter().any(|b| b.expand(9.).intersects(r));
            if !clear(rect) {
                // Try the nearest gap on either axis. Never persist the fallback.
                let mut best = f32::INFINITY;
                let mut xs = vec![at.x, bounds.left(), bounds.right() - size.x];
                let mut ys = vec![at.y, bounds.top(), bounds.bottom() - size.y];
                for b in &used {
                    xs.extend([b.left() - size.x - 10., b.right() + 10.]);
                    ys.extend([b.top() - size.y - 10., b.bottom() + 10.]);
                }
                for x in xs {
                    for &y in &ys {
                        let r = Rect::from_min_size(pos2(x, y), size);
                        let d = r.min.distance_sq(at);
                        if d < best && bounds.contains_rect(r) && clear(r) {
                            best = d;
                            rect = r
                        }
                    }
                }
                if !best.is_finite() {
                    return None;
                }
            }
            used.push(rect);
            boxes[k as usize] = Geometry { rect, zoom };
        }
        Some(Self {
            layout,
            editing,
            boxes,
        })
    }
}

struct Drag {
    before: Layout,
    start: egui::Pos2,
    bounds: Rect,
    control: Geometry,
    resize: bool,
}
pub(in crate::app) struct Draft {
    current: Layout,
    original: Layout,
    profile: Option<String>,
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    selected: Part,
    drag: Option<Drag>,
    naming: Option<String>,
    use_now: bool,
    page: Page,
    resizing: Option<Resize>,
    divider: usize,
    slot: usize,
}
impl Draft {
    fn new(profiles: &Profiles) -> Self {
        let current = profiles.current();
        Self {
            current,
            original: current,
            profile: profiles.active.clone(),
            undo: vec![],
            redo: vec![],
            selected: Station,
            drag: None,
            naming: None,
            use_now: true,
            page: Page::Radar,
            resizing: None,
            divider: 0,
            slot: 0,
        }
    }
    fn remember(&mut self, before: Layout) {
        if before != self.current {
            if self.undo.len() >= 80 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear();
        }
    }
    fn drag_to(&mut self, pt: egui::Pos2) {
        let Some(d) = &self.drag else { return };
        let k = self.selected;
        let delta = pt - d.start;
        let mut p = k.get(d.before);
        if d.resize {
            let size = k.base();
            p.scale = ((d.control.zoom + delta.dot(size) / size.length_sq()) * 100.)
                .round()
                .clamp(80., 150.)
                / 100.;
        }
        let travel = d.bounds.size() - k.base() * p.scale;
        let offset = d.control.rect.min - d.bounds.min + if d.resize { Vec2::ZERO } else { delta };
        let snap = |v: f32, max: f32| {
            if max <= 0. || v < 12. {
                0.
            } else if v > max - 12. {
                1.
            } else if (v - max * 0.5).abs() < 8. {
                0.5
            } else {
                v / max
            }
        };
        p.at = [snap(offset.x, travel.x), snap(offset.y, travel.y)];
        *k.slot(&mut self.current) = Some(p);
    }
    fn handles(&mut self, ui: &mut Ui, map: Rect, plan: &Plan) {
        let ctx = ui.ctx().clone();
        let bounds = map.shrink(12.);
        if self.drag.is_none()
            && self.naming.is_none()
            && !egui::Popup::is_any_open(&ctx)
            && !ctx.text_edit_focused()
        {
            use egui::Key::*;
            for (key, axis, delta) in [
                (ArrowLeft, 0, -1.),
                (ArrowRight, 0, 1.),
                (ArrowUp, 1, -1.),
                (ArrowDown, 1, 1.),
            ] {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
                    let before = self.current;
                    let k = self.selected;
                    let mut p = k.get(before);
                    let travel = bounds.size() - k.base() * p.scale;
                    p.at[axis] = (p.at[axis] + delta * 8. / travel[axis].max(1.)).clamp(0., 1.);
                    *k.slot(&mut self.current) = Some(p);
                    self.remember(before);
                }
            }
        }
        for k in PARTS {
            let g = plan.get(k);
            let r = g.rect;
            let name = k.name();
            let moving = ui
                .interact(r, Id::new(("move layout", k)), Sense::click_and_drag())
                .named_hint(&format!("Move {name}"), "Drag to move")
                .on_hover_cursor(egui::CursorIcon::Grab);
            let grip = Rect::from_center_size(r.right_bottom() - vec2(6., 6.), Vec2::splat(32.));
            let resizing = ui
                .interact(grip, Id::new(("resize layout", k)), Sense::drag())
                .named_hint(&format!("Resize {name}"), "Drag to resize")
                .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
            if moving.clicked() || moving.drag_started() || resizing.drag_started() {
                self.selected = k;
            }
            if moving.drag_started() || resizing.drag_started() {
                if let Some(start) = ctx.input(|i| i.pointer.press_origin()) {
                    self.drag = Some(Drag {
                        before: self.current,
                        start,
                        bounds,
                        control: g,
                        resize: resizing.drag_started(),
                    });
                }
            }
            let active = k == self.selected;
            let fg = if active {
                NEON_GREEN
            } else if moving.hovered() {
                Color32::WHITE
            } else {
                Color32::from_gray(155)
            };
            let painter = ui.painter();
            painter.rect_stroke(
                r.expand(3.),
                9,
                Stroke::new(if active { 2. } else { 1. }, fg),
                StrokeKind::Outside,
            );
            painter.rect_filled(
                Rect::from_center_size(r.right_bottom(), Vec2::splat(12.)),
                3,
                fg,
            );
            if r.top() > map.top() + 24. && k != Warnings {
                let tag = Rect::from_min_size(
                    r.left_top() - vec2(1., 24.),
                    vec2(if k == Legend { 100. } else { 91. }, 21.),
                );
                let tag = tag.translate(vec2((map.right() - tag.right() - 5.).min(0.), 0.));
                painter.rect_filled(tag, 4, Color32::BLACK);
                painter.text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    format!("{}  {name}", ph::ARROWS_OUT),
                    FontId::proportional(12.),
                    fg,
                );
            }
        }
        if let Some(d) = &self.drag {
            if d.bounds != bounds
                || ctx.input(|i| {
                    !i.focused
                        || i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Touch {
                                    phase: egui::TouchPhase::Cancel,
                                    ..
                                }
                            )
                        })
                })
            {
                self.current = d.before;
                self.drag = None;
            } else {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    self.drag_to(pos);
                }
                if !ctx.input(|i| i.pointer.primary_down()) {
                    let before = self.drag.take().unwrap().before;
                    self.remember(before);
                }
            }
            ctx.request_repaint();
        }
    }
}

enum Exit {
    Stay,
    Cancel,
    Save,
}
pub(super) fn personal_label(name: &str) -> std::borrow::Cow<'_, str> {
    if Factory::reserved(name) {
        format!("{name} · Personal").into()
    } else {
        name.into()
    }
}

fn action(ui: &mut Ui, name: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(name)
            .min_size(vec2(42., 36.))
            .corner_radius(7),
    )
    .named(name)
    .clicked()
}
fn done(ui: &mut Ui, name: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(name).strong().color(Color32::BLACK))
            .fill(NEON_GREEN)
            .min_size(vec2(78., 36.))
            .corner_radius(7),
    )
    .named(name)
    .clicked()
}
impl Draft {
    fn header(&mut self, ui: &mut Ui, profiles: &Profiles, base: Page) -> Exit {
        let factory = if Factory::NATIVE { "Inset" } else { "Midnight" };
        let mut result = Exit::Stay;
        ui.spacing_mut().item_spacing = vec2(7., 6.);
        ui.spacing_mut().interact_size.y = 36.;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::from_gray(21);
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1., NEON_GREEN);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Edit layout")
                    .size(18.)
                    .strong()
                    .color(NEON_GREEN),
            );
            ui.separator();
            if let Some(name) = self.naming.as_mut() {
                let edit = ui
                    .add(
                        egui::TextEdit::singleline(name)
                            .char_limit(32)
                            .desired_width(185.)
                            .hint_text("Layout name"),
                    )
                    .named("Layout name");
                if name.is_empty() && !edit.has_focus() {
                    edit.request_focus();
                }
                let valid = profiles.can_save_as(name.trim());
                if !valid && !name.is_empty() {
                    ui.label("Name in use");
                }
                ui.checkbox(&mut self.use_now, "Use now")
                    .named_toggle("Use now", self.use_now);
                if action(ui, "Back", true) {
                    self.naming = None;
                } else if done(ui, "Save layout", valid)
                    || (valid && edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    self.profile = Some(name.trim().to_owned());
                    result = Exit::Save;
                }
                return;
            }
            let mut profile = self.profile.clone();
            // Do not silently drop edits by switching profiles. The user can
            // save, undo or cancel the draft before choosing a different one.
            let dirty = self.current != self.original;
            ui.add_enabled_ui(!dirty, |ui| {
                egui::ComboBox::from_id_salt("radar layout list")
                    .width(170.)
                    .truncate()
                    .selected_text(
                        profile
                            .as_deref()
                            .map_or(factory.into(), personal_label)
                            .as_ref(),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut profile, None, format!("{factory} · Factory"))
                            .named(&format!("Use {factory}"));
                        for key in profiles.saved.keys() {
                            ui.selectable_value(
                                &mut profile,
                                Some(key.clone()),
                                personal_label(key).as_ref(),
                            )
                            .named(&format!("Use layout {key}"));
                        }
                    })
                    .response
                    .named("Saved layouts");
            })
            .response
            .on_disabled_hover_text("Save, undo or cancel changes before switching layouts");
            if profile != self.profile {
                self.profile = profile;
                self.original = self
                    .profile
                    .as_ref()
                    .and_then(|n| profiles.saved.get(n))
                    .copied()
                    .unwrap_or_default();
                self.current = self.original;
                self.undo.clear();
                self.redo.clear();
            }
            if action(ui, "Undo", !self.undo.is_empty()) {
                self.redo.push(self.current);
                self.current = self.undo.pop().unwrap();
            }
            if action(ui, "Redo", !self.redo.is_empty()) {
                self.undo.push(self.current);
                self.current = self.redo.pop().unwrap();
            }
            if ui.available_width() > 460. && dirty {
                ui.label(
                    egui::RichText::new("Unsaved").color(crate::workspace_style::SIGNAL_YELLOW),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let new = dirty && self.profile.is_none();
                if done(ui, "Done", !new || profiles.saved.len() < 64) {
                    if new {
                        self.naming = Some(String::new())
                    } else {
                        result = Exit::Save
                    }
                }
                if action(ui, "Cancel", true) {
                    result = Exit::Cancel;
                }
                if action(ui, "Save as", profiles.saved.len() < 64) {
                    self.naming = Some(String::new());
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.available_width() < 860. {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.spacing_mut().button_padding.x = 4.;
            }
            if base != Page::National {
                let charts = self.page == Page::Charts;
                let title = if charts {
                    if base == Page::Radar {
                        "Controls"
                    } else {
                        "Panes"
                    }
                } else {
                    "Charts"
                };
                if action(ui, title, true) {
                    self.page = if charts { base } else { Page::Charts };
                }
                ui.separator();
            }
            if self.page != Page::Radar {
                self.panel_controls(ui);
                return;
            }
            egui::ComboBox::from_id_salt("layout control")
                .width(122.)
                .selected_text(self.selected.name())
                .show_ui(ui, |ui| {
                    for k in PARTS {
                        ui.selectable_value(&mut self.selected, k, k.name())
                            .named(&format!("Select {}", k.name()));
                    }
                })
                .response
                .named("Layout control");
            let before = self.current;
            let k = self.selected;
            let mut p = k.get(before);
            let positions = [
                ("Top left", [0., 0.]),
                ("Top center", [0.5, 0.]),
                ("Top right", [1., 0.]),
                ("Left edge", [0., 0.5]),
                ("Right edge", [1., 0.5]),
                ("Bottom left", [0., 1.]),
                ("Bottom center", [0.5, 1.]),
                ("Bottom right", [1., 1.]),
            ];
            let slot = k.slot(&mut self.current);
            let position = if slot.is_none() {
                "Original"
            } else {
                positions
                    .iter()
                    .find(|(_, a)| p.at == *a)
                    .map_or("Floating", |e| e.0)
            };
            egui::ComboBox::from_id_salt("layout dock")
                .width(150.)
                .selected_text(format!("Move · {position}"))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(slot.is_none(), "Original")
                        .named("Original position")
                        .clicked()
                    {
                        *slot = None;
                    }
                    for (label, at) in positions {
                        if ui
                            .selectable_label(slot.is_some() && at == p.at, label)
                            .named(label)
                            .clicked()
                        {
                            *slot = Some(Placement { at, ..p });
                        }
                    }
                })
                .response
                .named("Move to");
            for delta in [-0.1, 0.1] {
                let less = delta < 0.;
                if !less {
                    ui.label(
                        egui::RichText::new(format!("{:.0}%", p.scale * 100.))
                            .color(Color32::WHITE),
                    );
                }
                if ui
                    .add_enabled(
                        if less {
                            p.scale > 0.801
                        } else {
                            p.scale < 1.499
                        },
                        egui::Button::new(if less { "−" } else { "+" }).min_size(vec2(38., 36.)),
                    )
                    .named(if less {
                        "Shrink control"
                    } else {
                        "Enlarge control"
                    })
                    .clicked()
                {
                    p.scale = ((p.scale + delta) * 100.).round().clamp(80., 150.) / 100.;
                    *slot = Some(p);
                }
            }
            if ui.available_width() > 555. {
                ui.label(
                    egui::RichText::new("Drag or Alt + arrows to move  ·  Drag square to resize")
                        .color(Color32::LIGHT_GRAY),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action(ui, &format!("Restore {factory}"), true) {
                    self.current = Layout::default();
                }
                if action(ui, "Reset item", k.slot(&mut self.current).is_some()) {
                    *k.slot(&mut self.current) = None;
                }
            });
            self.remember(before);
        });
        result
    }
}

impl HookEchoApp {
    pub(super) fn can_edit_layout(&self, ctx: &Context) -> bool {
        let screen = ctx.content_rect();
        (self.inset_active() && self.views.len() == 1
            || self.analysis_grid()
                && !self.analysis_focus
                && self.prism_wipe(ctx, screen).is_none()
            || self.lean_national_active())
            && !self.phone_active
            && !self.embed
            && !self.obs_mode
            && self.monitor.is_none()
            && !self.comparing_forecast()
            && !self.shortcuts_folded(ctx)
            && !self.map_margin_open()
            && screen.width() >= 820.
            && screen.height() >= 600.
            && self.views[self.active].camera.pitch_deg == 0.
            && !self.views[self.active].camera.globe
            && ctx.data(|data| {
                data.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer"))
                    .is_none()
            })
            && !self.weather_layers.open
            && !self.drawer.is_open()
            && !self.forecast_tools.open
            && !self.map_tools_active()
    }
    #[cfg(target_arch = "wasm32")]
    pub(super) fn web_layout(&self, ctx: &Context) -> &'static str {
        if !self.can_edit_layout(ctx) {
            return "";
        }
        match self.layout_page() {
            Page::Radar => "radar",
            Page::National => "national",
            _ => "panes",
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn edit_part(&mut self, ctx: &Context, action: &str) {
        if !self.can_edit_layout(ctx) {
            return;
        }
        let mut draft = Draft::new(&self.settings.radar_layout);
        draft.page = self.layout_page();
        match action {
            "layout" => (),
            "charts" if draft.page != Page::National => draft.page = Page::Charts,
            name if draft.page == Page::Radar => {
                let Some(part) = PARTS.into_iter().find(|k| k.name() == name) else {
                    return;
                };
                draft.selected = part;
            }
            _ => return,
        }
        self.layout_draft = Some(draft);
    }

    pub(super) fn begin_layout(&mut self) {
        let mut draft = Draft::new(&self.settings.radar_layout);
        draft.page = self.layout_page();
        self.layout_draft = Some(draft);
    }
    pub(super) fn prepare_layout(&mut self, ctx: &Context, screen: Rect) {
        self.instrument_plan = None;
        // A factory layout has no detached controls. Skip context and drawer lookups
        // on the default render path, even if inactive layouts are saved.
        if self.layout_draft.is_none() && self.settings.radar_layout.active.is_none() {
            return;
        }
        if self.layout_draft.is_some() && (screen.width() < 820. || screen.height() < 600.) {
            let mut cancel = false;
            egui::Modal::new(Id::new("Resume layout")).show(ctx, |ui| {
                ui.label("Widen the radar window to resume editing (820 × 600).");
                cancel = action(ui, "Cancel layout edits", true);
            });
            if cancel || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.layout_draft = None;
            } else if let Some(d) = self.layout_draft.as_mut() {
                d.resizing = None;
                if let Some(drag) = d.drag.take() {
                    d.current = drag.before;
                }
            }
            return;
        }
        if !self.can_edit_layout(ctx) {
            self.layout_draft = None;
            return;
        }
        if !self.inset_active() {
            return;
        }
        let editing = self
            .layout_draft
            .as_ref()
            .is_some_and(|d| d.page == Page::Radar);
        let l = self
            .layout_draft
            .as_ref()
            .map_or_else(|| self.settings.radar_layout.current(), |d| d.current);
        if !editing && l == Layout::default() {
            return;
        }
        let height = if ctx.input(|i| i.has_touch_screen()) {
            150.
        } else {
            118.
        };
        let map = screen.with_min_y(screen.top() + height);
        self.instrument_plan = Plan::new(l, map, editing);
        if self.instrument_plan.is_none() {
            self.layout_draft = None;
        }
    }

    pub(super) fn detached(&self, k: Part) -> bool {
        self.instrument_plan.is_some_and(|p| p.detached(k))
    }

    pub(super) fn show_instruments(&mut self, ctx: &Context, page: &mut Option<ControlsPage>) {
        let Some(plan) = self.instrument_plan else {
            return;
        };
        let ink = self.studio_ink();
        for k in [Station, Playback, Warnings] {
            if !plan.detached(k) {
                continue;
            }
            let g = plan.get(k);
            let area = g.area(ctx, k);
            #[cfg(target_arch = "wasm32")]
            let bounds = super::arrange::layer(
                ctx,
                k.name(),
                area.layer(),
                Rect::from_min_size(egui::Pos2::ZERO, k.base()),
                egui::emath::TSTransform::new(g.rect.min.to_vec2(), g.zoom),
            );
            #[cfg(not(target_arch = "wasm32"))]
            let bounds = g.rect;
            area.show(ctx, |ui| {
                let r = Rect::from_min_size(ui.min_rect().min, k.base());
                ui.set_min_size(k.base());
                ui.set_max_size(k.base());
                if k != Playback {
                    ui.painter().rect(
                        r,
                        9,
                        ink.surface,
                        Stroke::new(1., ink.border),
                        StrokeKind::Inside,
                    );
                }
                match k {
                    Station => self.inset_station(ui, r),
                    Playback => self.loop_line(ui, r, page),
                    Warnings => {
                        let badge = self.lean_warning_button(ui, false);
                        self.tour_anchors.alerts = Some(g.rect);
                        if badge.clicked() {
                            self.weather_layers.open = false;
                            self.open_station_alerts();
                            *page = None;
                        }
                    }
                    Legend => unreachable!(),
                }
            });
            self.mobile_occlusion.push(bounds);
        }
    }

    pub(in crate::app) fn layout_modal(&mut self, ctx: &Context, map: Rect, full: Rect) {
        if ctx.content_rect().width() < 820. || ctx.content_rect().height() < 600. {
            return;
        }
        let base = self.layout_page();
        let Some(mut d) = self.layout_draft.take() else {
            return;
        };
        let screen = ctx.content_rect();
        let area = egui::Area::new(Id::new("Layout editing"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .default_size(screen.size())
            .fade_in(false)
            .constrain(false);
        let modal = egui::Modal::new(area.layer().id)
            .area(area)
            .frame(egui::Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let bar = screen.with_max_y(map.top());
                ui.painter().rect_filled(bar, 0, Color32::BLACK);
                ui.painter().hline(
                    bar.x_range(),
                    bar.bottom(),
                    Stroke::new(1., Color32::from_gray(57)),
                );
                let mut header = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(bar.shrink2(vec2(16., 10.)))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                let exit = d.header(&mut header, &self.settings.radar_layout, base);
                if d.page == Page::Radar {
                    if let Some(plan) = self.instrument_plan.filter(|p| p.editing) {
                        d.handles(ui, map, &plan);
                    }
                } else {
                    d.panel_handles(ui, map, full);
                }
                exit
            });
        let mut exit = modal.inner;
        if !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if let Some(drag) = d.drag.take() {
                d.current = drag.before;
            } else if d.resizing.take().is_none() && d.naming.take().is_none() {
                exit = Exit::Cancel;
            }
        }
        self.mobile_occlusion.push(screen);
        match exit {
            Exit::Stay => self.layout_draft = Some(d),
            Exit::Cancel => ctx.request_repaint(),
            Exit::Save => {
                let prefs = &mut self.settings.radar_layout;
                if d.current == Layout::default() && d.original != d.current && d.naming.is_none() {
                    d.profile = None;
                }
                if let Some(name) = &d.profile {
                    prefs.saved.insert(name.clone(), d.current);
                }
                if d.naming.is_none() || d.use_now {
                    panels::reset_focus(ctx);
                    if Factory::NATIVE
                        && d.profile.is_none()
                        && (prefs.active.is_some() || d.current != d.original)
                    {
                        prefs.factory = Factory::Inset;
                    }
                    prefs.active = d.profile;
                }
                self.settings_checked = None;
                self.request_settings_save();
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_avoids_other_controls_and_rail() {
        let p = Some(Placement {
            scale: 1.,
            at: [1., 0.],
        });
        let layout = Layout {
            legend: p,
            playback: p,
            station: p,
            warnings: p,
            ..Default::default()
        };
        for (width, height) in [(1468., 1150.), (1280., 800.), (960., 720.), (820., 600.)] {
            let map = Rect::from_min_max(pos2(0., 118.), pos2(width, height));
            let plan = Plan::new(layout, map, true).unwrap();
            for k in PARTS {
                let r = plan.get(k).rect;
                assert!(map.contains_rect(r));
                assert!(!r.intersects(Rect::from_min_size(
                    map.right_top() - vec2(144., 0.),
                    vec2(144., 122.)
                )));
                for other in PARTS {
                    if other != k {
                        assert!(!r.intersects(plan.get(other).rect));
                    }
                }
            }
            assert_eq!(layout, plan.layout);
        }
    }
    #[test]
    fn layout_drag_clamps_snaps_and_records_one_undo() {
        let mut d = Draft::new(&Profiles::default());
        let map = Rect::from_min_max(pos2(0., 118.), pos2(1468., 1150.));
        let control = Plan::new(d.current, map, true).unwrap().get(Station);
        d.drag = Some(Drag {
            before: d.current,
            start: control.rect.center(),
            bounds: map.shrink(12.),
            control,
            resize: false,
        });
        d.drag_to(map.center());
        assert_eq!(d.current.station.unwrap().at, [0.5, 0.5]);
        d.drag_to(pos2(-25., 4000.));
        assert_eq!(d.current.station.unwrap().at, [0., 1.]);
        let before = d.drag.take().unwrap().before;
        d.remember(before);
        assert_eq!(d.undo, vec![Layout::default()]);
        assert_eq!(d.original, Layout::default());
    }
    #[test]
    fn layout_does_not_displace_untouched_header_controls() {
        let map = Rect::from_min_max(pos2(0., 118.), pos2(1468., 1150.));
        let l = Layout {
            legend: Some(Placement {
                at: [0., 0.5],
                scale: 1.2,
            }),
            ..Default::default()
        };
        let plan = Plan::new(l, map, false).unwrap();
        assert!(plan.detached(Legend));
        for k in [Station, Warnings, Playback] {
            assert!(!plan.detached(k));
        }
        assert_eq!(plan.get(Legend).rect.left(), 12.);
    }
}
