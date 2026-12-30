//! Nearby radar masts and the selected station styles shared with the marker picker.
use super::ivory_site_badge;
use crate::settings::SiteMarker;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use wxdata::radar_status::Availability;

const INK: Color32 = Color32::from_rgb(9, 21, 33);

pub(super) fn degraded(availability: Availability) -> bool {
    matches!(
        availability,
        Availability::Delayed | Availability::Stale | Availability::NotOperating
    )
}

/// The unselected site's mast stays in screen space. Only the antenna tip
/// changes color for a delayed, stale or offline station.
pub(super) fn paint_mast(
    painter: &Painter,
    site: Pos2,
    prominent: bool,
    availability: Availability,
    status: Color32,
) {
    const BACK: Color32 = Color32::from_rgb(6, 18, 30);
    const FRONT: Color32 = Color32::from_rgb(244, 251, 255);
    let scale = if prominent { 1.0 } else { 0.82 };
    let at = |x, y| site + vec2(x, y) * scale;
    let tip = at(0.0, -3.0);
    // Paint the complete dark outline first so the fine strokes stay connected
    // over light maps, warning polygons and strong radar returns.
    for (color, width) in [(BACK, 4.25), (FRONT, 1.55)] {
        let stroke = Stroke::new(width * scale, color);
        for side in [-1.0, 1.0] {
            painter.line_segment([at(3.5 * side, 5.6), at(0.0, -2.3)], stroke);
            painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
                [
                    at(3.6 * side, -5.2),
                    at(5.7 * side, -3.0),
                    at(3.6 * side, -0.9),
                ],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
        }
        painter.line_segment([at(-2.4, 3.0), at(2.4, 3.0)], stroke);
    }
    painter.circle_filled(tip, 3.42 * scale, BACK);
    painter.circle_filled(
        tip,
        1.92 * scale,
        if degraded(availability) {
            status
        } else {
            FRONT
        },
    );
}

impl SiteMarker {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Sweep => "Sweep",
            Self::Beacon => "Beacon",
            Self::Focus => "Focus",
            Self::Diamond => "Diamond",
        }
    }

    fn accent(self) -> Color32 {
        match self {
            Self::Sweep => crate::workspace_style::NEON_GREEN,
            Self::Beacon => Color32::from_rgb(139, 201, 255),
            Self::Focus => Color32::from_rgb(255, 212, 134),
            Self::Diamond => Color32::from_rgb(253, 245, 229),
        }
    }

    pub(super) fn badge(self, painter: &Painter, p: Pos2, map: Rect, id: &str) {
        let badge = ivory_site_badge(p, map);
        let accent = self.accent();
        let (fill, text, edge, radius) = match self {
            Self::Diamond => (
                Color32::from_rgb(21, 26, 32),
                accent,
                Color32::from_rgb(130, 131, 120),
                4,
            ),
            Self::Focus => (INK, accent, accent, 5),
            _ => (accent, INK, INK, 10),
        };
        painter.rect(
            badge,
            radius,
            fill,
            Stroke::new(1.2, edge),
            StrokeKind::Inside,
        );
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            id,
            FontId::monospace(13.0),
            text,
        );
    }

    pub(super) fn paint(
        self,
        painter: &Painter,
        p: Pos2,
        map: Rect,
        id: &str,
        status: Option<Color32>,
        locator: bool,
    ) {
        self.badge(painter, p, map, id);
        let accent = self.accent();
        let stroke = Stroke::new(1.8, accent);
        let dot = status.unwrap_or(accent);
        match self {
            Self::Diamond => {
                if locator {
                    painter.circle_stroke(p, 16.0, Stroke::new(3.5, INK));
                    painter.circle_stroke(p, 16.0, Stroke::new(1.5, accent));
                }
                let diamond = |r: f32| {
                    vec![
                        p - vec2(0.0, r),
                        p + vec2(r, 0.0),
                        p + vec2(0.0, r),
                        p - vec2(r, 0.0),
                    ]
                };
                let ivory = Color32::from_rgb(244, 236, 219);
                let dark = Color32::from_rgb(21, 26, 32);
                painter.add(Shape::convex_polygon(diamond(12.8), dark, Stroke::NONE));
                painter.add(Shape::convex_polygon(
                    diamond(11.0),
                    ivory,
                    Stroke::new(1.6, ivory),
                ));
                painter.add(Shape::convex_polygon(
                    diamond(3.3),
                    status.unwrap_or(dark),
                    Stroke::NONE,
                ));
                return;
            }
            Self::Sweep => {
                // Station glyphs use screen pixels, never a geographic coverage radius.
                painter.circle(p, 13.0, INK, Stroke::new(3.5, INK));
                painter.circle_stroke(p, 13.0, Stroke::new(1.5, accent));
                painter.circle_stroke(p, 7.5, Stroke::new(1.0, accent.gamma_multiply(0.42)));
                for i in 0..6 {
                    let end = -0.63 - i as f32 * 0.19;
                    let at = |angle| p + egui::Vec2::angled(angle) * 12.0;
                    painter.add(Shape::convex_polygon(
                        vec![p, at(end), at(end - 0.2)],
                        accent.gamma_multiply(0.80 - i as f32 * 0.13),
                        Stroke::NONE,
                    ));
                }
                painter.line_segment([p, p + vec2(11.0, -8.0)], stroke);
                if locator {
                    for d in [egui::Vec2::X, egui::Vec2::Y, -egui::Vec2::X, -egui::Vec2::Y] {
                        painter.line_segment([p + d * 11.0, p + d * 16.0], stroke);
                    }
                }
            }
            Self::Beacon => {
                for side in [-1.0, 1.0] {
                    for r in [9.0, 14.0] {
                        let points: Vec<_> = (-5..=5)
                            .map(|step| p + egui::Vec2::angled(step as f32 * 0.16) * (r * side))
                            .collect();
                        painter.add(Shape::line(points.clone(), Stroke::new(4.5, INK)));
                        painter.add(Shape::line(points, Stroke::new(2.2, accent)));
                    }
                }
            }
            Self::Focus => {
                for x in [-1.0, 1.0] {
                    for y in [-1.0, 1.0] {
                        let corner = p + vec2(10.0 * x, 10.0 * y);
                        let points = [
                            corner - vec2(x * 6.0, 0.0),
                            corner,
                            corner - vec2(0.0, y * 6.0),
                        ];
                        painter.add(Shape::line(points.to_vec(), Stroke::new(4.5, INK)));
                        painter.add(Shape::line(points.to_vec(), stroke));
                    }
                }
            }
        }
        let radius = if self == Self::Sweep && status.is_none() {
            3.2
        } else {
            4.7
        };
        painter.circle(p, radius, dot, Stroke::new(2.0, INK));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_mast_keeps_status_visible_inside_the_smallest_tap_target() {
        let site = egui::pos2(100.0, 100.0);
        let status = Color32::from_rgb(211, 65, 75);
        let target = Rect::from_center_size(site, vec2(24.0, 24.0));
        for prominent in [true, false] {
            for availability in [
                Availability::Recent,
                Availability::Unknown,
                Availability::Stale,
                Availability::Delayed,
                Availability::NotOperating,
            ] {
                let draw = egui::Context::default().run_ui(Default::default(), |ui| {
                    paint_mast(ui.painter(), site, prominent, availability, status);
                });
                let mut tip = None;
                let mut arcs = 0;
                for shape in &draw.shapes {
                    match &shape.shape {
                        Shape::QuadraticBezier(_) => arcs += 1,
                        Shape::Circle(circle) => tip = Some(circle.fill),
                        Shape::LineSegment { .. } => {}
                        _ => continue,
                    }
                    assert!(target.contains_rect(shape.shape.visual_bounding_rect()));
                }
                assert_eq!(arcs, 4); // Two radio arcs, each with a dark outline.
                let normal = matches!(availability, Availability::Recent | Availability::Unknown);
                assert_eq!(
                    tip,
                    Some(if normal {
                        Color32::from_rgb(244, 251, 255)
                    } else {
                        status
                    })
                );
            }
        }
    }
}
