//! A small session-only palette. Shapes become ordinary geographic strokes,
//! so linked views, exports, undo and the existing eraser agree.
mod identify;
pub(super) mod palette;
use super::*;
use crate::{
    geo::{destination_point, great_circle},
    ui::{a11y::Named as _, forecast_style as fs, m3, motion},
};
use egui::{vec2, Color32, Rect, RichText, Ui};
use egui_phosphor::regular as ph;

#[derive(Default, Clone, Copy, PartialEq)]
enum Shape {
    #[default]
    Pen,
    Circle,
    Arrow,
}

#[derive(Default)]
pub(super) struct Tools {
    open: bool,
    shape: Shape,
    start: Option<[f64; 2]>,
    timed: bool,
    fading: Option<(usize, Instant)>,
    identify: Option<identify::Pick>,
}

impl Tools {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn identifying(&self) -> bool {
        self.identify.is_some()
    }

    pub(super) fn ink(&self, i: usize, color: Color32) -> Color32 {
        if let Some((_, started)) = self.fading.filter(|(first, _)| i >= *first) {
            return color
                .gamma_multiply(((15. - started.elapsed().as_secs_f32()) / 3.).clamp(0., 1.));
        }
        color
    }
}

fn outline(shape: Shape, a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    let (km, back) = great_circle(b, a);
    match shape {
        Shape::Circle => (0..=64)
            .map(|i| destination_point(a, i as f64 * 360. / 64., km))
            .collect(),
        Shape::Arrow => vec![
            a,
            b,
            destination_point(b, back - 28., km * 0.16),
            b,
            destination_point(b, back + 28., km * 0.16),
        ],
        Shape::Pen => vec![a, b],
    }
}

impl HookEchoApp {
    pub(super) fn draw_map_shape(&mut self, pt: [f64; 2], new: bool, ctx: &egui::Context) {
        if new {
            self.map_tools.start = Some(pt);
        }
        if LIGHTWEIGHT_VIEWER && self.map_tools.timed {
            let first = self.map_tools.fading.map_or(self.strokes.len(), |f| f.0);
            self.map_tools.fading = Some((first, Instant::now()));
            ctx.request_repaint_after(Duration::from_secs(12));
        }
        if !new && self.map_tools.shape != Shape::Pen {
            if let (Some(a), Some(stroke)) = (self.map_tools.start, self.strokes.last_mut()) {
                stroke.points = outline(self.map_tools.shape, a, pt);
            }
        } else {
            draw_append(&mut self.strokes, pt, self.draw_color, self.draw_width, new);
        }
    }

    pub(super) fn update_map_tools(&mut self, ctx: &egui::Context) {
        if let Some((first, started)) = self.map_tools.fading {
            let age = started.elapsed().as_secs_f32();
            if age >= 15. && !self.draw_gesture_active {
                self.strokes.truncate(first);
                self.map_tools.fading = None;
                self.draw_undo.retain(|before| before.len() < first);
                self.draw_redo.clear();
            } else if age >= 12. {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        }
        if self.map_tools.open
            && (self.analysis_pick
                || self.velocity_pin_pick_pending()
                || !matches!(
                    self.tool,
                    MapTool::Interrogate | MapTool::Measure | MapTool::StormTrack | MapTool::Draw
                ))
        {
            self.map_tools.open = false;
            self.map_tools.identify = None;
        }
        if self.map_tools.open
            && !self.map_margin_open()
            && !self.weather_layers.open
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.finish_map_tools();
        }
    }

    pub(super) fn finish_map_tools(&mut self) {
        self.tool = MapTool::Interrogate;
        self.map_tools.open = false;
        self.map_tools.shape = Shape::Pen;
        self.map_tools.identify = None;
        self.draw_eraser = false;
    }

    pub(super) fn open_map_tools(&mut self) {
        self.analysis_pick = false;
        self.cancel_velocity_pin_pick();
        self.storm_inspector.cancel_pick();
        self.tool = MapTool::Interrogate;
        self.map_tools.open = true;
    }

    pub(super) fn map_tools_active(&self) -> bool {
        // Analysis and keyboard shortcuts can select a tool directly.
        self.map_tools.open
            || matches!(
                self.tool,
                MapTool::Measure | MapTool::StormTrack | MapTool::Draw
            )
    }

    /// Follow the pointer between taps without committing a point or changing the saved track.
    pub(super) fn preview_map_tool(
        &self,
        p: &egui::Painter,
        cam: &crate::render::mercator::Camera,
        rect: Rect,
        cursor: egui::Pos2,
    ) {
        let origin = match self.tool {
            MapTool::Measure if self.measure.len() == 1 => self.measure[0],
            MapTool::StormTrack if !self.manual_storm_track.endpoint_set => {
                let Some(origin) = self.manual_storm_track.origin else {
                    return;
                };
                origin
            }
            _ => return,
        };
        let vp = (rect.width(), rect.height());
        let Some(world) = cam.pick_world((cursor.x - rect.left(), cursor.y - rect.top()), vp)
        else {
            return;
        };
        let (lon, lat) = crate::render::mercator::world_to_lonlat(world.0, world.1);
        let point = [lon, lat];
        let (end, label, color) = if self.tool == MapTool::StormTrack {
            // Use the same speed limit and projection as the final track.
            let mut track = ManualStormTrack {
                ..self.manual_storm_track
            };
            track.click(point);
            let end = track.point_at(track.horizon_min).unwrap_or(point);
            (
                end,
                format!(
                    "{:.0} kt  ·  {:.0}°  ·  +{} min",
                    track.speed_kt, track.bearing_deg, track.horizon_min
                ),
                crate::workspace_style::NEON_GREEN,
            )
        } else {
            let (km, bearing) = great_circle(origin, point);
            (
                point,
                format!(
                    "{}  ·  {bearing:.0}° {}",
                    crate::geo::fmt_distance(km, self.metric(), 1),
                    crate::geo::compass(bearing as f32)
                ),
                fs::GOLD,
            )
        };
        for stroke in [
            egui::Stroke::new(4., fs::BASE),
            egui::Stroke::new(1.5, color),
        ] {
            crate::geo::paint_path(p, cam, rect, &[origin, end], stroke);
        }
        let (x, y) =
            cam.world_to_screen(crate::render::mercator::lonlat_to_world(end[0], end[1]), vp);
        p.circle(
            rect.min + vec2(x, y),
            5.,
            fs::BASE,
            egui::Stroke::new(2., color),
        );
        let galley = p.layout_no_wrap(label, egui::FontId::proportional(13.), color);
        let size = galley.size() + vec2(16., 10.);
        if size.x + 8. < rect.width() && size.y + 8. < rect.height() {
            let dy = if cursor.y < rect.top() + size.y + 20. {
                1.
            } else {
                -1.
            };
            let center = rect
                .shrink2(size * 0.5 + vec2(4., 4.))
                .clamp(cursor + vec2(0., dy * (size.y * 0.5 + 16.)));
            let badge = Rect::from_center_size(center, size);
            p.rect(
                badge,
                7,
                fs::BASE,
                egui::Stroke::new(1., color),
                egui::StrokeKind::Inside,
            );
            p.galley(badge.min + vec2(8., 5.), galley, color);
        }
    }

    pub(super) fn quick_tools(&mut self, ctx: &egui::Context, map: Rect, bar: Rect) {
        let active = self.map_tools_active();
        let arrival = motion::rise(
            ctx,
            egui::Id::new("map_tools_entry"),
            active,
            m3::DUR_LONG,
            |t| t,
        );
        if !active {
            return;
        }
        self.map_tools.open = true;
        // A custom dock may consist of just the Map tools shortcut.
        let width = bar.width().clamp(320., 424.).min(map.width() - 2. * m3::SP_2);
        let room = (bar.top() - map.top() - 92.).max(60.);
        let slot = super::lean_chrome::arrange::native_slot(ctx, "Map tools");
        let width=slot.map_or(width, |r| r.width());
        let room=slot.map_or(room, |r| r.height());
        let area = egui::Area::new(egui::Id::new("quick_tools"))
            .fade_in(!motion::reduced())
            .order(egui::Order::Foreground)
            .constrain_to(slot.unwrap_or(map))
            .anchor(if slot.is_some(){egui::Align2::LEFT_TOP}else{egui::Align2::RIGHT_BOTTOM},
                if slot.is_some(){egui::Vec2::ZERO}else{vec2(
                    (bar.right() - map.right()).min(-m3::SP_2),
                    bar.top() - map.bottom() - m3::SP_2,
                )})
            .show(ctx, |ui| {
                fs::apply(ui);
                ui.set_width(width);
                ui.set_max_height(room);
                let frame = egui::Frame::new()
                    .fill(fs::BASE)
                    .corner_radius(15)
                    .stroke(egui::Stroke::new(1., crate::theme::glacier::EDGE))
                    .shadow(egui::Shadow {
                        offset: [0, 4],
                        blur: 16,
                        spread: 0,
                        color: Color32::from_black_alpha(105),
                    })
                    .inner_margin(crate::theme::glacier::PANEL_PADDING);
                frame.show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(room - frame.total_margin().sum().y)
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.map_tool_palette(ui, arrival));
                });
            });
        #[cfg(target_arch = "wasm32")]
        let bounds = super::lean_chrome::arrange::panel(ctx, "Map tools panel", &area.response);
        #[cfg(not(target_arch = "wasm32"))]
        let bounds = area.response.rect;
        self.mobile_occlusion.push(bounds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shapes_preserve_target_and_radius() {
        let a = [-96.0, 34.];
        let b = [-95.8, 34.1];
        let ring = outline(Shape::Circle, a, b);
        assert!(great_circle(ring[0], *ring.last().unwrap()).0 < 1e-6);
        for p in ring {
            assert!((great_circle(a, p).0 - great_circle(a, b).0).abs() < 1e-5);
        }
        let arrow = outline(Shape::Arrow, a, b);
        assert_eq!(&arrow[..2], &[a, b]);
        assert_eq!(arrow[3], b);
        assert!(great_circle(arrow[2], arrow[4]).0 > 0.);
    }
}
