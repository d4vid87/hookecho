//! The compact and expanded camera share one normalized position per template.
//! Keep pointer motion out of persistence and history until the drag ends.
use super::*;

fn position(region: Rect, size: egui::Vec2, at: [f32; 2]) -> egui::Pos2 {
    region.min + (region.size() - size).max(egui::Vec2::ZERO) * egui::Vec2::from(at)
}

impl HookEchoApp {
    pub(in crate::app::lean_chrome) fn camera_grip(
        &mut self,
        ctx: &Context,
        t: &Template,
        region: Rect,
        size: egui::Vec2,
        compact: bool,
        right: bool,
    ) -> egui::Pos2 {
        use egui::{Key, Modifiers, Vec2};
        const GRIP: f32 = 26.;
        let size = size + vec2(GRIP, 0.);
        let id = editor(t).with("camera grip");
        let draft = editing(ctx, t);
        let saved = if draft {
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<Option<Editor>>(editor(t))
                    .as_ref()
                    .and_then(|e| e.doc.dock.camera)
            })
        } else {
            self.settings
                .radar_layout
                .docks
                .get(&t.id)
                .and_then(|d| d.camera)
        };
        let default_x = if compact {
            0.5
        } else if right {
            1.
        } else {
            0.
        };
        let home = saved.unwrap_or([default_x, 1.]);
        let at = ctx.data(|d| d.get_temp::<[f32; 2]>(id)).unwrap_or(home);
        let pos = position(region, size, at);
        let grip = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(region)
            .show(ctx, |ui| {
                ui.add_sized(
                    [GRIP - 2., 44.],
                    egui::Button::new(ph::DOTS_SIX_VERTICAL).sense(Sense::click_and_drag()),
                )
                .named_hint(
                    "Move 3D controls",
                    "Drag or use arrow keys to move. Double-click or press Home to reset.",
                )
                .on_hover_cursor(egui::CursorIcon::Grab)
            })
            .inner;
        self.mobile_occlusion.push(grip.rect);
        let mut reset = grip.double_clicked();
        let mut delta = grip.drag_delta();
        if grip.has_focus() {
            ctx.input_mut(|i| {
                reset |= i.consume_key(Modifiers::NONE, Key::Home);
                for (key, dir) in [
                    (Key::ArrowLeft, -Vec2::X),
                    (Key::ArrowRight, Vec2::X),
                    (Key::ArrowUp, -Vec2::Y),
                    (Key::ArrowDown, Vec2::Y),
                ] {
                    if i.consume_key(Modifiers::SHIFT, key) {
                        delta += 40. * dir;
                    } else if i.consume_key(Modifiers::NONE, key) {
                        delta += 8. * dir;
                    }
                }
            });
        }
        let travel = (region.size() - size).max(Vec2::splat(1.));
        let next: [f32; 2] = (Vec2::from(at) + delta / travel)
            .clamp(Vec2::ZERO, Vec2::splat(1.))
            .into();
        if grip.dragged() {
            ctx.data_mut(|d| d.insert_temp(id, next));
            ctx.request_repaint();
        } else {
            ctx.data_mut(|d| d.remove::<[f32; 2]>(id));
            if reset || delta != Vec2::ZERO || grip.drag_stopped() {
                let camera = (!reset).then_some(next);
                if draft {
                    update(ctx, t, |e| {
                        let before = e.doc.clone();
                        e.doc.dock.camera = camera;
                        e.remember(before);
                    });
                } else {
                    let mut dock = self.current_dock(t);
                    dock.camera = camera;
                    self.store_dock(t, dock);
                }
                ctx.request_repaint();
            }
        }
        pos + vec2(GRIP, 0.)
    }
}

#[cfg(test)]
#[test]
fn camera_grip_keeps_both_sizes_inside_the_resized_map() {
    for region in [vec2(1100., 620.), vec2(460., 374.)] {
        let map = Rect::from_min_size(pos2(50., 80.), region);
        for size in [vec2(220., 56.), vec2(350., 286.)] {
            for at in [[0., 0.], [1., 1.], [0.3, 0.6]] {
                assert!(map.contains_rect(Rect::from_min_size(position(map, size, at), size)));
            }
        }
    }
}
