//! Transient canvas panels retain their own lifecycle. Store their edge and
//! fraction, never the open state, so closing one immediately frees the map.
use super::*;

pub(super) fn arrange(
    app: &mut HookEchoApp,
    ui: &Ui,
    mut map: Rect,
    dock: &mut Dock,
    edit: bool,
    live: bool,
    result: &mut render::Outcome,
) -> Rect {
    let ctx = ui.ctx();
    let page = ctx.data(|d| d.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer")));
    let tool = if app.weather_layers.open {
        Some("Layers")
    } else if let Some(page) = page {
        Some(match page {
            ControlsPage::Field => "Compass",
            ControlsPage::MapColors { .. } => "Colors",
            _ => "Controls",
        })
    } else if app.map_tools_active() {
        Some("Map tools")
    } else if dock.dock_camera && app.perspective_expanded(ctx) {
        Some("3D controls")
    } else {
        None
    };
    let Some(name) = tool else { return map };
    let id = Id::new(("native slot", name));
    let (mut edge, mut share) = dock.slots.get(name).copied().unwrap_or((Edge::Right, 0.37));
    if map.width() < 565. {
        edge = Edge::Bottom;
    }
    if map.height() < 365. && matches!(edge, Edge::Top | Edge::Bottom) {
        edge = Edge::Right;
    }
    let axis = usize::from(matches!(edge, Edge::Top | Edge::Bottom));
    let first = matches!(edge, Edge::Left | Edge::Top);
    let len = map.size()[axis];
    let min = if axis == 0 { 265. } else { 200. };
    let max = len - if axis == 0 { 275. } else { 155. };
    if min > max {
        return map;
    }
    let mut rect = map;
    let mut divider = map;
    let size = (len * share).clamp(min, max);
    if first {
        rect.max[axis] = map.min[axis] + size;
        divider.min[axis] = rect.max[axis];
        divider.max[axis] = rect.max[axis] + 5.;
    } else {
        rect.min[axis] = map.max[axis] - size;
        divider.min[axis] = rect.min[axis] - 5.;
        divider.max[axis] = rect.min[axis];
    }
    let grab = ui
        .interact(divider, id.with("divider"), Sense::drag())
        .on_hover_cursor(if axis == 0 {
            egui::CursorIcon::ResizeHorizontal
        } else {
            egui::CursorIcon::ResizeVertical
        });
    result.dragging |= grab.dragged();
    if grab.dragged() || grab.drag_stopped() {
        if let Some(p) = grab.interact_pointer_pos() {
            let size = if first {
                p[axis] - map.min[axis]
            } else {
                map.max[axis] - p[axis]
            };
            share = (size.clamp(min, max) / len).clamp(0.1, 0.9);
            if live || grab.drag_stopped() {
                dock.slots.insert(name.into(), (edge, share));
                result.changed = true;
            } else {
                divider.min[axis] = p[axis] - 2.;
                divider.max[axis] = p[axis] + 2.;
            }
        }
    }
    if first {
        map.min[axis] = rect.max[axis] + 5.;
    } else {
        map.max[axis] = rect.min[axis] - 5.;
    }
    let c = app.studio_ink();
    ui.painter().rect_filled(
        divider,
        0,
        if grab.hovered() || grab.dragged() {
            c.selection_green()
        } else {
            c.border
        },
    );
    ui.painter().rect_filled(rect, 0, c.bg);
    app.mobile_occlusion.push(rect);
    if edit {
        let tab = rect.with_max_y(rect.top() + 32.);
        let handle = ui
            .interact(tab, id.with("drag"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        label(
            ui,
            tab.shrink(4.),
            &format!("{}  {name}   ·   Drag to dock", ph::DOTS_SIX_VERTICAL),
            14.,
            c.selection_green(),
        );
        if handle.dragged() || handle.drag_stopped() {
            if let Some(p) = handle.interact_pointer_pos().filter(|p| map.contains(*p)) {
                let d = (p - map.min) / map.size();
                let axis = usize::from(d.x.min(1. - d.x) > d.y.min(1. - d.y));
                let mut preview = map;
                let edge = if d[axis] < 0.5 {
                    preview.max[axis] = map.center()[axis];
                    if axis == 0 {
                        Edge::Left
                    } else {
                        Edge::Top
                    }
                } else {
                    preview.min[axis] = map.center()[axis];
                    if axis == 0 {
                        Edge::Right
                    } else {
                        Edge::Bottom
                    }
                };
                ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id))
                    .rect_filled(preview, 0, c.selection_green().gamma_multiply(0.24));
                if handle.drag_stopped() {
                    dock.slots.insert(name.into(), (edge, share));
                }
            }
        }
        rect.min.y += 32.;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(id, (pass, rect)));
    map
}
