//! Desktop layout extensions. Dragging only moves an outline. On release the
//! draft gets one undo step, with no changes to the underlying weather views.
use super::*;
use crate::app::pane_layout::splits::Divider;
use crate::settings::radar_layout::{Chart, Charts, Grid, Host};
use crate::workspace_style::SIGNAL_YELLOW;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    Radar,
    Split(usize),
    National,
    Charts,
}

impl Page {
    fn bounds(self, map: Rect, analysis: bool) -> Rect {
        let top = if self == Self::National {
            76.
        } else if analysis {
            136.
        } else {
            134.
        };
        Rect::from_min_max(
            map.min + vec2(12., top),
            map.max - vec2(if analysis { 12. } else { 68. }, 86.),
        )
    }
    fn host_rect(self, bounds: Rect, host: Host) -> Rect {
        let min = if self == Self::National {
            vec2(325., 230.)
        } else {
            vec2(350., 240.)
        };
        let size = vec2(host.size[0] as f32, host.size[1] as f32)
            .max(min)
            .min(bounds.size());
        Rect::from_min_size(
            bounds.min + (bounds.size() - size) * Vec2::from(host.at),
            size,
        )
    }
}

struct Move {
    start: egui::Pos2,
    rect: Rect,
    size: bool,
}
enum Handle {
    Panel(Move),
    Split(usize, Divider),
}
pub(super) struct Resize {
    bounds: Rect,
    handle: Handle,
}

impl HookEchoApp {
    pub(super) fn layout_page(&self) -> Page {
        if self.analysis_grid() {
            Page::Split(self.views.len())
        } else if self.lean_national_active() {
            Page::National
        } else {
            Page::Radar
        }
    }
    pub(in crate::app) fn desktop_layout(&self) -> Layout {
        self.layout_draft
            .as_ref()
            .map_or_else(|| self.settings.radar_layout.current(), |d| d.current)
    }
    pub(in crate::app::lean_chrome) fn national_host(
        &self,
        ctx: &Context,
        map: Rect,
    ) -> Option<Rect> {
        if self.phone_active
            || self.embed
            || self.drawer.is_open()
            || self.forecast_tools.open
            || self.map_margin_open()
            || map.width() < 800.
            || map.height() < 450.
        {
            return None;
        }
        let bounds = Page::National.bounds(map, false);
        let editing = self.layout_draft.is_some();
        if !editing && national_focus(ctx) {
            return Some(bounds);
        }
        let host = self
            .desktop_layout()
            .national
            .or_else(|| editing.then_some(Host::NATIONAL))?;
        Some(Page::National.host_rect(bounds, host))
    }
    pub(in crate::app::lean_chrome) fn analysis_charts(
        &mut self,
        ctx: &Context,
        map: Rect,
        clear: bool,
    ) {
        let Some(charts) = self.desktop_layout().charts else {
            return;
        };
        if !clear
            || !(self.analysis_grid() || self.inset_active())
            || self.obs_mode
            || self.monitor.is_some()
            || self.phone_active
            || self.embed
            || self.lean_national_active()
            || self.comparing_forecast()
            || self.map_margin_open()
            || self.weather_layers.open
            || self.forecast_tools.open
            || self.drawer.is_open()
            || self.map_tools_active()
            || self.perspective_expanded(ctx)
            || map.width() < 800.
            || map.height() < 450.
            || self
                .layout_draft
                .as_ref()
                .is_some_and(|d| d.page != Page::Charts)
        {
            return;
        }
        let editing = self.layout_draft.is_some();
        let id = Id::new("Radar chart host");
        let bounds = Page::Charts.bounds(map, self.analysis_grid());
        let mut focused = !editing && flag(ctx, id.with("focus"));
        let mut folded = !editing && flag(ctx, id.with("fold"));
        let mut tab = if editing {
            charts.tab
        } else {
            ctx.data(|d| d.get_temp(id.with("tab")))
                .unwrap_or(charts.tab)
        };
        let pane = charts.pane.map_or(self.active, usize::from);
        let mut rect = if focused {
            bounds
        } else {
            Page::Charts.host_rect(bounds, charts.host)
        };
        if folded {
            rect.set_height(46.);
        }
        let source = self.views.get(pane).map(|v| {
            let code = if v.moment == super::super::Moment::Velocity {
                "Raw VEL"
            } else {
                v.moment.short_name()
            };
            format!("{} · {code}", v.site.as_deref().unwrap_or("No station"))
        });
        #[cfg(target_arch = "wasm32")]
        if !focused && !editing {
            if let Some(transform) = super::super::arrange::placement("Charts", rect) {
                rect = transform * rect;
            }
        }
        let area = egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .constrain(false)
            .fade_in(false)
            .default_size(rect.size());
        area.show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            let r = Rect::from_min_size(ui.min_rect().min, rect.size());
            ui.painter().rect(
                r,
                10,
                Color32::BLACK,
                Stroke::new(1., Color32::from_gray(65)),
                StrokeKind::Inside,
            );
            let mut line = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r.with_max_y(r.top() + 46.).shrink2(vec2(8., 4.)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            line.spacing_mut().item_spacing.x = 2.;
            line.spacing_mut().interact_size.y = 34.;
            for (kind, title) in tabs() {
                if line
                    .add(crate::theme::glacier::tab(tab == kind, title))
                    .named_toggle(&format!("Chart · {title}"), tab == kind)
                    .clicked()
                {
                    tab = kind;
                    folded = false;
                    ctx.data_mut(|d| d.insert_temp(id.with("tab"), tab));
                }
            }
            line.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(crate::theme::glacier::header_button(if folded {
                        ph::CARET_DOWN
                    } else {
                        ph::CARET_UP
                    }))
                    .named(if folded {
                        "Show charts"
                    } else {
                        "Collapse charts"
                    })
                    .clicked()
                {
                    folded = !folded;
                    focused = false;
                }
                if ui
                    .add(crate::theme::glacier::header_button(if focused {
                        ph::CORNERS_IN
                    } else {
                        ph::CORNERS_OUT
                    }))
                    .named(if focused {
                        "Restore chart"
                    } else {
                        "Focus chart"
                    })
                    .clicked()
                {
                    focused = !focused;
                    folded = false;
                }
            });
            if folded {
                return;
            }
            let binding = if charts.pane.is_some() {
                "Pane"
            } else {
                "Active"
            };
            let point = if self.analysis_pin.is_some() {
                "pin"
            } else {
                "center"
            };
            let subtitle = source.map_or_else(
                || format!("Pane {} unavailable · Open Dual or Quad", pane + 1),
                |s| format!("{binding} {}   ·   {s}   ·   {point}", pane + 1),
            );
            ui.painter().text(
                r.min + vec2(14., 55.),
                Align2::LEFT_CENTER,
                subtitle,
                FontId::proportional(13.),
                SIGNAL_YELLOW,
            );
            if pane >= self.views.len() {
                return;
            }
            let content = r.shrink(4.).with_min_y(r.top() + 68.);
            let mut body = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("chart", tab, pane))
                    .max_rect(content)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            body.set_clip_rect(content);
            match tab {
                Chart::Profile => self.ascent_panel(pane, &mut body, true),
                Chart::History => self.pulse_panel(pane, &mut body, false),
                Chart::Section => self.ascent_section(pane, &mut body, false),
            }
        });
        if !editing {
            ctx.data_mut(|d| {
                d.insert_temp(id.with("focus"), focused);
                d.insert_temp(id.with("fold"), folded);
            });
        }
        self.mobile_occlusion.push(rect);
    }
}

fn tabs() -> [(Chart, &'static str); 3] {
    [
        (Chart::Profile, "Profile"),
        (Chart::History, "History"),
        (Chart::Section, "Section"),
    ]
}
fn flag(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp(id)).unwrap_or(false)
}
pub(in crate::app::lean_chrome) fn national_focus(ctx: &Context) -> bool {
    flag(ctx, Id::new("Focus National"))
}
pub(in crate::app::lean_chrome) fn reset_focus(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove::<bool>(Id::new("Focus National"));
        let id = Id::new("Radar chart host");
        d.remove::<bool>(id.with("focus"));
        d.remove::<bool>(id.with("fold"));
        d.remove::<Chart>(id.with("tab"));
    });
}
fn set_grid(l: &mut Layout, n: usize, g: Grid) {
    let slot = if n == 2 { &mut l.dual } else { &mut l.quad };
    if slot.unwrap_or_default() != g {
        *slot = Some(g);
    }
}
fn grid(l: Layout, n: usize) -> Grid {
    if n == 2 { l.dual } else { l.quad }.unwrap_or_default()
}
impl Draft {
    fn host(&mut self) -> Option<&mut Host> {
        match self.page {
            Page::National => Some(self.current.national.get_or_insert(Host::NATIONAL)),
            Page::Charts => self.current.charts.as_mut().map(|c| &mut c.host),
            _ => None,
        }
    }
    pub(super) fn panel_controls(&mut self, ui: &mut Ui) {
        let before = self.current;
        if let Page::Split(n) = self.page {
            let mut g = grid(before, n);
            for (rows, name) in [(false, "Columns"), (true, "Rows")] {
                if ui
                    .selectable_label(rows == g.rows, name)
                    .named_toggle(name, rows == g.rows)
                    .clicked()
                {
                    g.rows = rows;
                    self.divider = 0;
                }
            }
            if n == 4 {
                let names = if g.rows {
                    ["Height", "Top", "Bottom"]
                } else {
                    ["Width", "Left", "Right"]
                };
                egui::ComboBox::from_id_salt("Divider")
                    .width(78.)
                    .selected_text(names[self.divider])
                    .show_ui(ui, |ui| {
                        for (i, name) in names.into_iter().enumerate() {
                            ui.selectable_value(&mut self.divider, i, name).named(name);
                        }
                    })
                    .response
                    .named("Choose divider");
            }
            let share = &mut g.shares[self.divider];
            if action(ui, "−", *share > 15) {
                *share -= 1;
            }
            ui.label(egui::RichText::new(format!("{}%", share)).color(NEON_GREEN));
            if action(ui, "+", *share < 85) {
                *share += 1;
            }
            if n == 2 && action(ui, "65/35", true) {
                *share = 65;
            }
            if action(ui, "Equal", true) {
                g.shares = [50; 3];
            }
            ui.separator();
            self.slot = self.slot.min(n - 1);
            let pane = g.order[self.slot] as usize;
            let name = |i: usize| format!("Pane {}", i + 1);
            egui::ComboBox::from_id_salt("slot")
                .width(88.)
                .selected_text(name(pane))
                .show_ui(ui, |ui| {
                    for (slot, &id) in g.order.iter().take(n).enumerate() {
                        ui.selectable_value(&mut self.slot, slot, name(id as usize))
                            .named(&format!("Arrange pane {}", id + 1));
                    }
                })
                .response
                .named("Choose pane");
            if action(ui, "Swap", true) {
                let other = (self.slot + 1) % n;
                g.order.swap(self.slot, other);
                self.slot = other;
            }
            let scale = &mut g.vertical_scale[pane];
            if ui
                .selectable_label(*scale, "Side scale")
                .named_toggle("Side scale", *scale)
                .clicked()
            {
                *scale = !*scale;
            }
            if action(ui, "Reset", true) {
                if n == 2 {
                    self.current.dual = None;
                } else {
                    self.current.quad = None;
                }
            } else {
                set_grid(&mut self.current, n, g);
            }
        } else {
            if self.page == Page::Charts {
                if self.current.charts.is_none() {
                    if action(ui, "Add chart", true) {
                        self.current.charts = Some(Charts::default());
                    }
                    ui.label("Storm profile, echo history and cross-section");
                    self.remember(before);
                    return;
                }
                let c = self.current.charts.as_mut().unwrap();
                let name =
                    |p: Option<u8>| p.map_or("Active pane".into(), |p| format!("Pane {}", p + 1));
                egui::ComboBox::from_id_salt("chart source")
                    .width(114.)
                    .selected_text(name(c.pane))
                    .show_ui(ui, |ui| {
                        for p in [None, Some(0), Some(1), Some(2), Some(3)] {
                            ui.selectable_value(&mut c.pane, p, name(p))
                                .named(&format!("Bind chart to {}", name(p)));
                        }
                    })
                    .response
                    .named("Chart source");
                for (tab, label) in tabs() {
                    ui.selectable_value(&mut c.tab, tab, label)
                        .named(&format!("Start on {label}"));
                }
            } else {
                ui.strong("National");
            }
            if ui
                .menu_button("Move to", |ui| {
                    for (name, x, y) in [
                        ("Top left", 0., 0.),
                        ("Top right", 1., 0.),
                        ("Bottom left", 0., 1.),
                        ("Bottom right", 1., 1.),
                    ] {
                        if ui.button(name).named(name).clicked() {
                            self.host().unwrap().at = [x, y];
                            ui.close();
                        }
                    }
                })
                .response
                .named("Move panel")
                .clicked()
            {
                ui.ctx().request_repaint();
            }
            for (name, size) in [("Compact", [352, 245]), ("Large", [580, 540])] {
                if action(ui, name, true) {
                    self.host().unwrap().size = size;
                }
            }
            if self.page == Page::National {
                if action(ui, "Reset", true) {
                    self.current.national = None;
                }
            } else if action(ui, "Remove", true) {
                self.current.charts = None;
            }
        }
        self.remember(before);
    }

    pub(super) fn panel_handles(&mut self, ui: &mut Ui, map: Rect, full: Rect) {
        let ctx = ui.ctx().clone();
        let before = self.current;
        let pen = Stroke::new(2., NEON_GREEN);
        let mut bounds = full;
        if let Page::Split(n) = self.page {
            let mut g = grid(before, n);
            let s = g.split(full, n);
            for (i, d) in s.dividers.into_iter().enumerate() {
                let Some(d) = d else { continue };
                let a = d.axis;
                let mut center = d.bounds.center();
                center[a] = d.edge;
                let mut size = d.bounds.size();
                size[a] = 24.;
                size[1 - a] -= 28.;
                let r = Rect::from_center_size(center, size);
                let response = ui
                    .interact(r, Id::new(("pane divider", i)), Sense::click_and_drag())
                    .on_hover_cursor(if a == 0 {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                let name = format!("Resize split {}", i + 1);
                crate::ui::a11y::record_target(&response, &name);
                response.widget_info(|| egui::WidgetInfo::slider(true, g.shares[i] as f64, &name));
                if response.clicked() || response.drag_started() || response.gained_focus() {
                    self.divider = i;
                }
                if response.double_clicked() {
                    g.shares[i] = 50;
                }
                if response.drag_started() {
                    self.resizing = Some(Resize {
                        bounds,
                        handle: Handle::Split(i, d),
                    });
                }
                let col = if i == self.divider {
                    NEON_GREEN
                } else {
                    Color32::WHITE
                };
                size[a] = 2.;
                ui.painter()
                    .rect_filled(Rect::from_center_size(center, size), 0, col);
                let grip = Rect::from_center_size(center, vec2(60., 32.));
                ui.painter().rect(
                    grip,
                    8,
                    Color32::BLACK,
                    Stroke::new(1., col),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    center,
                    Align2::CENTER_CENTER,
                    format!("{}%", d.percentage(center)),
                    FontId::proportional(14.),
                    col,
                );
            }
            for (slot, &pane) in g.order[..n].iter().enumerate() {
                let r = s.panes[pane as usize];
                let tag = Rect::from_center_size(r.center(), vec2(100., 38.));
                let name = format!("Pane {}", pane + 1);
                if ui
                    .interact(tag, Id::new(("arrange", pane)), Sense::click())
                    .named(&name)
                    .clicked()
                {
                    self.slot = slot;
                }
                let col = if self.slot == slot {
                    NEON_GREEN
                } else {
                    Color32::WHITE
                };
                ui.painter().rect(
                    tag,
                    9,
                    Color32::BLACK,
                    Stroke::new(1., col),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(15.),
                    col,
                );
            }
            if self.naming.is_none() && !egui::Popup::is_any_open(&ctx) {
                let keys = if s.dividers[self.divider].unwrap().axis == 0 {
                    [egui::Key::ArrowLeft, egui::Key::ArrowRight]
                } else {
                    [egui::Key::ArrowUp, egui::Key::ArrowDown]
                };
                for (key, delta) in keys.into_iter().zip([-1, 1]) {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
                        let v = &mut g.shares[self.divider];
                        *v = v.saturating_add_signed(delta).clamp(15, 85);
                    }
                }
            }
            set_grid(&mut self.current, n, g);
        } else {
            let host = if self.page == Page::National {
                before.national.unwrap_or(Host::NATIONAL)
            } else if let Some(c) = before.charts {
                c.host
            } else {
                return;
            };
            bounds = self.page.bounds(map, full.top() > map.top() + 30.);
            let r = self.page.host_rect(bounds, host);
            let mover = ui
                .interact(r, Id::new("move panel"), Sense::drag())
                .named("Drag panel")
                .on_hover_cursor(egui::CursorIcon::Grab);
            let grip = Rect::from_center_size(r.max - vec2(8., 8.), Vec2::splat(34.));
            let resize = ui
                .interact(grip, Id::new("size panel"), Sense::drag())
                .named("Resize panel")
                .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
            ui.painter().rect_stroke(r, 10, pen, StrokeKind::Outside);
            ui.painter().rect_filled(grip.shrink(9.), 3, NEON_GREEN);
            if mover.drag_started() || resize.drag_started() {
                if let Some(start) = ctx.input(|i| i.pointer.press_origin()) {
                    self.resizing = Some(Resize {
                        bounds,
                        handle: Handle::Panel(Move {
                            start,
                            rect: r,
                            size: resize.drag_started(),
                        }),
                    });
                }
            }
        }
        if let Some(d) = &self.resizing {
            if bounds != d.bounds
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
                self.resizing = None;
                return;
            }
            let release = ctx.input(|i| !i.pointer.primary_down());
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                match &d.handle {
                    Handle::Split(i, divider) => {
                        if let Page::Split(n) = self.page {
                            let mut g = grid(before, n);
                            g.shares[*i] = divider.percentage(p);
                            let new = g.split(full, n).dividers[*i].unwrap();
                            let mut point = new.bounds.min;
                            let mut end = new.bounds.max;
                            point[new.axis] = new.edge;
                            end[new.axis] = new.edge;
                            ui.painter()
                                .line_segment([point, end], Stroke::new(3., SIGNAL_YELLOW));
                            if release {
                                set_grid(&mut self.current, n, g);
                            }
                        }
                    }
                    Handle::Panel(m) => {
                        let delta = p - m.start;
                        let mut size = m.rect.size();
                        if m.size {
                            size = self
                                .page
                                .host_rect(
                                    bounds,
                                    Host {
                                        at: [0.; 2],
                                        size: [
                                            (size.x + delta.x).max(1.) as u16,
                                            (size.y + delta.y).max(1.) as u16,
                                        ],
                                    },
                                )
                                .size();
                        }
                        let travel = bounds.size() - size;
                        let offset =
                            m.rect.min - bounds.min + if m.size { Vec2::ZERO } else { delta };
                        let at = (offset / travel.max(Vec2::splat(1.)))
                            .clamp(Vec2::ZERO, Vec2::splat(1.));
                        ui.painter().rect_stroke(
                            Rect::from_min_size(bounds.min + travel * at, size),
                            10,
                            Stroke::new(2., SIGNAL_YELLOW),
                            StrokeKind::Inside,
                        );
                        if release {
                            let resizing = m.size;
                            let Some(host) = self.host() else {
                                self.resizing = None;
                                return;
                            };
                            host.at = at.into();
                            if resizing {
                                host.size = [size.x.min(4096.) as u16, size.y.min(4096.) as u16];
                            }
                        }
                    }
                }
            }
            if release {
                self.resizing = None;
            }
            ctx.request_repaint();
        }
        self.remember(before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_bounds_keep_controls_visible_and_recover_saved_size() {
        let host = Host {
            at: [1., 1.],
            size: [630, 560],
        };
        for page in [Page::Charts, Page::National] {
            for size in [vec2(804., 450.), vec2(1800., 1060.)] {
                let bounds = page.bounds(Rect::from_min_size(egui::pos2(12., 118.), size), true);
                let rect = page.host_rect(bounds, host);
                assert!(bounds.contains_rect(rect));
                assert_eq!(rect.max, bounds.max);
                assert_eq!(rect.size(), vec2(630., 560.).min(bounds.size()));
            }
        }
    }
}
