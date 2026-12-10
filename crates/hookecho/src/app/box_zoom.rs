//! Drag between opposite corners to select the area to fit in the pane.
use super::{map_input_at, HookEchoApp, MapTool};
use egui::{Context, Event, PointerButton, Pos2, Rect};

pub(super) struct Drag {
    pane: usize,
    bounds: Rect,
    origin: Pos2,
    preview: Option<Rect>,
    pub(super) cancelled: bool,
}

fn selection(bounds: Rect, origin: Pos2, cursor: Pos2) -> Option<Rect> {
    let rect = Rect::from_two_pos(origin, cursor).intersect(bounds);
    (rect.width().min(rect.height()) >= 6.0).then_some(rect)
}

impl HookEchoApp {
    /// Claim the whole press, including its release, so a cancelled or tiny box can't become a tap or pan.
    pub(super) fn handle_box_zoom(
        &mut self,
        ctx: &Context,
        pane: usize,
        bounds: Rect,
        quiet: bool,
    ) -> bool {
        let armed = self.tool == MapTool::BoxZoom;
        let shortcut = self.tool == MapTool::Interrogate;
        let start = ctx.input(|i| {
            if !quiet || !i.focused || !i.pointer.button_pressed(PointerButton::Primary) {
                return None;
            }
            i.events.iter().find_map(|e| match e {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } if armed || (shortcut && modifiers.shift_only()) => Some(*pos),
                _ => None,
            })
        });
        let vp = (bounds.width(), bounds.height());
        if let Some(origin) = start.filter(|&p| {
            bounds.contains(p)
                && map_input_at(ctx, p, &self.mobile_occlusion)
                && !self.lens_contains(pane, bounds, p)
                && self.views[pane]
                    .camera
                    .pick_world((p.x - bounds.left(), p.y - bounds.top()), vp)
                    .is_some()
        }) {
            self.active = pane;
            self.last_tap = None;
            self.tap_zoom = None;
            self.last_site_tap = None;
            self.station_inspector_due = None;
            self.follow_cell = None;
            self.views[pane].recenter_on_ready = false;
            self.box_zoom = Some(Drag {
                pane,
                bounds,
                origin,
                preview: None,
                cancelled: false,
            });
        }
        let Some(drag) = self.box_zoom.as_mut().filter(|drag| drag.pane == pane) else {
            return false;
        };
        let (down, released, pos, interrupted) = ctx.input(|i| {
            let released = i.events.iter().find_map(|event| match event {
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } => Some(*pos),
                _ => None,
            });
            (
                i.pointer.primary_down(),
                released.is_some(),
                released.or(i.pointer.interact_pos()),
                !i.focused
                    || i.events.iter().any(|event| {
                        matches!(
                            event,
                            Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            } | Event::WindowFocused(false)
                        )
                    }),
            )
        });
        drag.cancelled |= !quiet || bounds != drag.bounds || interrupted || !(armed || shortcut);
        drag.preview = if drag.cancelled {
            None
        } else {
            pos.and_then(|p| selection(bounds, drag.origin, p))
        };
        if released || !down {
            if let Some(rect) = drag.preview.filter(|_| released) {
                let view = &mut self.views[pane];
                view.camera_motion.zoom_to_box(
                    &mut view.camera,
                    rect.translate(-bounds.min.to_vec2()),
                    vp,
                    self.settings.reduce_motion,
                );
                if armed {
                    self.tool = MapTool::Interrogate;
                }
            }
            self.box_zoom = None;
        }
        true
    }

    pub(super) fn paint_box_zoom(&self, pane: usize, painter: &egui::Painter) {
        if let Some(rect) = self
            .box_zoom
            .as_ref()
            .filter(|d| d.pane == pane)
            .and_then(|d| d.preview)
        {
            painter.rect_filled(
                rect,
                0,
                egui::Color32::from_rgba_unmultiplied(228, 100, 194, 55),
            );
            painter.rect_stroke(
                rect,
                0,
                (3.0, egui::Color32::from_black_alpha(170)),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect,
                0,
                (1.5, egui::Color32::from_rgb(255, 218, 247)),
                egui::StrokeKind::Inside,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Vec2;

    #[test]
    fn box_zoom_keeps_the_drag_corners_in_any_direction() {
        let pane = Rect::from_min_size(egui::pos2(20.0, 60.0), Vec2::new(600.0, 400.0));
        let origin = egui::pos2(320.0, 250.0);
        for delta in [
            Vec2::new(-20.0, 40.0),
            Vec2::new(20.0, -40.0),
            Vec2::new(60.0, 20.0),
            Vec2::new(-60.0, -20.0),
        ] {
            let rect = selection(pane, origin, origin + delta).unwrap();
            assert_eq!(rect, Rect::from_two_pos(origin, origin + delta));
        }
        assert!(selection(pane, origin, origin + Vec2::splat(2.0)).is_none());
        assert!(selection(pane, origin, origin + Vec2::new(40.0, 2.0)).is_none());
        let near_edge = egui::pos2(30.0, 250.0);
        let clipped = selection(pane, near_edge, pane.max + Vec2::splat(25.0)).unwrap();
        assert_eq!(clipped, Rect::from_min_max(near_edge, pane.max));
    }
}
