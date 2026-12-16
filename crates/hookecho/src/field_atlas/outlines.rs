//! Screen-space alert strokes on clipped runs. The pane caches their tessellation.
use super::{Rim, INK};
use crate::settings::AlertStyle;
use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2};

pub(super) fn paint(
    shapes: &mut Vec<Shape>,
    path: &[Pos2],
    rim: Rim,
    design: AlertStyle,
    stroke: Stroke,
    soon: bool,
) {
    use AlertStyle::*;
    let (scale, tier) = match rim {
        Rim::Warning(s) => (s, 0),
        Rim::Watch(s) => (s, 1),
        Rim::Advisory(s) => (s, 2),
    };
    if path.len() < 2 || scale <= 0.0 {
        return;
    }
    let warning = tier == 0;
    let base = [3.2, 2.05, 1.85][tier];
    let mut color = stroke.color;
    let (width, casing) = match design {
        Keyline => (base, 2.7),
        Broadcast => (stroke.width / scale, 3.5),
        Inlay => (if warning { 1.9 } else { 1.1 }, 1.6),
        Index => (base * 0.78, 2.0),
        Thread => (if warning { 2.25 } else { 1.25 }, 1.8),
        Clock => (base * if soon { 1.64 } else { 0.83 }, 2.7),
        Corners => (base * 0.61, 2.7),
        Spotlight => (base * if warning { 1.16 } else { 0.82 }, 2.7),
        Chalk => {
            color = [
                Color32::from_rgb(252, 254, 255),
                Color32::from_rgb(196, 225, 247),
                Color32::from_rgb(163, 188, 209),
            ][tier];
            ([2.5, 2.2, 1.8][tier], 3.0)
        }
        Veil => ([1.9, 1.6, 1.65][tier], 1.9),
        Halo => (base + 0.5, 2.7),
    };
    // Preserve the wide emergency stripe under the atlas's center divider.
    let emergency = warning && stroke.width >= 6.0 * scale;
    let width = if emergency {
        stroke.width / scale
    } else {
        width
    };
    let depth = match design {
        Halo => [16.0, 12.0, 10.0][tier],
        Thread => 10.5,
        Inlay => 6.5,
        Chalk if warning => 6.0,
        _ => 0.0,
    };
    if depth > 0.0 {
        inward_band(
            shapes,
            path,
            rim,
            design,
            Stroke::new(width * scale, color),
            depth * scale,
        );
    }
    // For double lines and stitched rims the inner band carries the pattern.
    for pen in [
        Stroke::new((width + casing) * scale, INK),
        Stroke::new(width * scale, color),
    ] {
        match (design, rim) {
            (Halo | Thread | Inlay, _) => shapes.push(Shape::line(path.to_vec(), pen)),
            (Index, Rim::Watch(_)) => {
                Shape::dashed_line_many(path, pen, 5.0 * scale, 4.0 * scale, shapes)
            }
            (Chalk, Rim::Watch(_)) => {
                Shape::dashed_line_many(path, pen, 9.0 * scale, 6.0 * scale, shapes)
            }
            (Veil, Rim::Watch(_)) => {
                Shape::dashed_line_many(path, pen, 16.0 * scale, 4.0 * scale, shapes)
            }
            (Veil, Rim::Advisory(_)) => {
                Shape::dashed_line_many(path, pen, 2.0 * scale, 3.2 * scale, shapes)
            }
            _ => patterned(shapes, path, rim, pen),
        }
    }
    let guide = match design {
        Clock if soon => 1.05,
        Spotlight if warning => 1.4,
        Halo => 0.78,
        Broadcast if warning => 0.9,
        _ => 0.0,
    };
    if guide > 0.0 {
        patterned(
            shapes,
            path,
            rim,
            Stroke::new(guide * scale, Color32::WHITE),
        );
    }
    if design == Corners && warning && !emergency {
        corners(shapes, path, color, scale);
    }
}

fn patterned(shapes: &mut Vec<Shape>, path: &[Pos2], rim: Rim, stroke: Stroke) {
    if !rim.paint_pattern(path, None, stroke, shapes) {
        shapes.push(Shape::line(path.to_vec(), stroke));
    }
}

/// Limit the offset at tight turns so it cannot run more than halfway along
/// either neighboring segment. Clipped ends use only their visible edge.
fn inset(path: &[Pos2], depth: f32) -> Vec<Pos2> {
    let normal = |v: Vec2| {
        let length = v.length();
        (egui::vec2(-v.y, v.x) / length.max(f32::EPSILON), length)
    };
    let last = path.len() - 1;
    let closed = path[0] == path[last];
    let first = normal(path[1] - path[0]);
    let mut prev = if closed {
        normal(path[last] - path[last - 1])
    } else {
        first
    };
    let mut inner = Vec::with_capacity(path.len());
    for (i, &p) in path.iter().enumerate() {
        let next = if i < last {
            normal(path[i + 1] - p)
        } else if closed {
            first
        } else {
            prev
        };
        let cosine = prev.0.dot(next.0).clamp(-1.0, 1.0);
        let turn = ((1.0 - cosine) / (1.0 + cosine).max(0.001)).sqrt();
        let limit = 0.48 * prev.1.min(next.1) / turn.max(0.001);
        inner.push(p + (prev.0 + next.0) * (depth.min(limit) / (1.0 + cosine).max(0.8)));
        prev = next;
    }
    inner
}

/// One strip per run. Halo uses a third vertex per point for its falloff,
/// avoiding five overlapping translucent strokes on dense coastlines.
fn inward_band(
    shapes: &mut Vec<Shape>,
    path: &[Pos2],
    rim: Rim,
    design: AlertStyle,
    pen: Stroke,
    mut depth: f32,
) {
    let scale = match rim {
        Rim::Warning(s) | Rim::Watch(s) | Rim::Advisory(s) => s,
    };
    if path.first() == path.last() {
        let bounds = Rect::from_points(path);
        depth = depth.min(0.275 * bounds.width().min(bounds.height()));
    }
    if depth <= pen.width * 0.5 + 1.0 {
        return;
    }
    let mut inner = inset(path, depth);
    let halo = design == AlertStyle::Halo;
    let stride = if halo { 3 } else { 2 };
    let dark = INK.gamma_multiply(if design == AlertStyle::Thread {
        0.55
    } else {
        0.8
    });
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(path.len() * stride);
    mesh.reserve_triangles((path.len() - 1) * (stride - 1) * 2);
    for (i, (&a, &b)) in path.iter().zip(&inner).enumerate() {
        if halo {
            mesh.colored_vertex(a, pen.color.gamma_multiply(0.74));
            mesh.colored_vertex(a.lerp(b, 0.46), pen.color.gamma_multiply(0.22));
            mesh.colored_vertex(b, Color32::TRANSPARENT);
        } else {
            mesh.colored_vertex(a, dark);
            mesh.colored_vertex(b, dark);
        }
        if i > 0 {
            for j in 0..stride - 1 {
                let b = (i * stride + j) as u32;
                let a = b - stride as u32;
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(a + 1, b, b + 1);
            }
        }
    }
    shapes.push(Shape::mesh(mesh));
    if halo {
        return;
    }
    if design == AlertStyle::Thread {
        stitches(
            shapes,
            path,
            &inner,
            rim,
            scale,
            pen.color.gamma_multiply(0.87),
        );
    } else {
        for (p, &outer) in inner.iter_mut().zip(path) {
            *p = outer.lerp(*p, 0.68);
        }
        patterned(shapes, &inner, rim, Stroke::new(1.5 * scale, pen.color));
    }
}

/// Space stitches by distance along the whole run. Sample both ends on the
/// actual band so a turn or a tiny source edge cannot produce a stray barb.
fn stitches(
    shapes: &mut Vec<Shape>,
    path: &[Pos2],
    inner: &[Pos2],
    rim: Rim,
    scale: f32,
    color: Color32,
) {
    let (pitch, width, slope) = match rim {
        Rim::Warning(_) => (9.0, 3.2, 1.0),
        Rim::Watch(_) => (12.0, 2.2, -1.0),
        Rim::Advisory(_) => (10.0, 3.1, 0.0),
    };
    let mut offset = pitch * scale * 0.5;
    for i in 1..path.len() {
        let delta = path[i] - path[i - 1];
        let length = delta.length();
        while offset < length {
            let t = offset / length;
            let a = path[i - 1].lerp(path[i], t);
            let b = inner[i - 1].lerp(inner[i], t);
            if slope == 0.0 {
                shapes.push(Shape::circle_filled(a.lerp(b, 0.57), 1.55 * scale, color));
            } else {
                let shift = delta * (slope * 0.34 * a.distance(b) / length);
                let start = a.lerp(b, 0.12) - shift;
                let end = a.lerp(b, 0.84) + shift;
                shapes.push(Shape::line_segment(
                    [start, end],
                    Stroke::new(width * scale, color),
                ));
            }
            offset += pitch * scale;
        }
        offset -= length;
    }
}

fn corners(shapes: &mut Vec<Shape>, path: &[Pos2], color: Color32, scale: f32) {
    let last = path.len() - 1;
    let mut previous: Option<Pos2> = None;
    for i in 0..last {
        if i == 0 && path[0] != path[last] {
            continue;
        }
        let p = path[i];
        if previous.is_some_and(|q| p.distance(q) < 10.0 * scale) {
            continue;
        }
        let a = path[if i == 0 { last - 1 } else { i - 1 }] - p;
        let b = path[i + 1] - p;
        if a.length().max(b.length()) < 7.0 * scale || a.normalized().dot(b.normalized()) < -0.98 {
            continue;
        }
        let tip = |v: Vec2| p + v * (10.0 * scale / v.length().max(0.01)).min(0.38);
        for stroke in [
            Stroke::new(6.3 * scale, INK),
            Stroke::new(4.2 * scale, color),
        ] {
            shapes.push(Shape::line(vec![tip(a), p, tip(b)], stroke));
        }
        previous = Some(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn all_designs_preserve_the_emergency_stripe_for_the_center_divider() {
        let path = [pos2(0., 0.), pos2(40., 0.), pos2(40., 40.)];
        for design in AlertStyle::ALL {
            let mut shapes = Vec::new();
            let scale = 0.75;
            let stroke = Stroke::new(7.0 * scale, Color32::RED);
            paint(
                &mut shapes,
                &path,
                Rim::Warning(scale),
                design,
                stroke,
                true,
            );
            assert!(
                shapes.iter().any(|shape| {
                    matches!(shape, Shape::Path(line)
                    if line.points == path && line.stroke.width == stroke.width)
                }),
                "{design:?}"
            );
        }
    }

    #[test]
    fn halo_stays_inward_and_shrinks_at_a_short_coastal_step() {
        let path = [pos2(0., 0.), pos2(40., 0.), pos2(40., 2.), pos2(80., 2.)];
        let mut shapes = Vec::new();
        paint(
            &mut shapes,
            &path,
            Rim::Warning(1.0),
            AlertStyle::Halo,
            Stroke::new(4., Color32::RED),
            false,
        );
        let Shape::Mesh(mesh) = &shapes[0] else {
            panic!("expected an inward fade")
        };
        assert!(mesh.is_valid());
        assert_eq!(mesh.vertices[2].pos, pos2(0., 16.));
        for point in &path[1..3] {
            assert!(mesh
                .vertices
                .iter()
                .any(|v| v.color == Color32::TRANSPARENT && v.pos.distance(*point) < 1.5));
        }
        let hole = [pos2(80., 0.), pos2(0., 0.)];
        assert_eq!(inset(&hole, 16.), [pos2(80., -16.), pos2(0., -16.)]);
    }

    #[test]
    fn thread_continues_over_short_edges_and_reverses_for_watches() {
        let path: Vec<_> = (0..=36).map(|i| pos2(i as f32, 0.)).collect();
        for (rim, count, rising) in [(Rim::Warning(1.), 4, true), (Rim::Watch(1.), 3, false)] {
            let mut shapes = Vec::new();
            paint(
                &mut shapes,
                &path,
                rim,
                AlertStyle::Thread,
                Stroke::new(2., Color32::YELLOW),
                false,
            );
            let marks: Vec<_> = shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::LineSegment { points, .. } => Some(points),
                    _ => None,
                })
                .collect();
            assert_eq!(marks.len(), count);
            assert!(marks
                .iter()
                .all(|p| (p[1].x > p[0].x) == rising && p[1].y > p[0].y));
        }
    }

    #[test]
    fn clock_emphasizes_expiring_watches_without_restarting_their_dashes() {
        let path: Vec<_> = (0..=36).map(|i| pos2(i as f32, 0.)).collect();
        let lines = |soon| {
            let mut shapes = Vec::new();
            paint(
                &mut shapes,
                &path,
                Rim::Watch(1.),
                AlertStyle::Clock,
                Stroke::new(2., Color32::YELLOW),
                soon,
            );
            shapes
        };
        let ordinary = lines(false);
        let soon = lines(true);
        let has_guide = |shape: &Shape| matches!(shape, Shape::LineSegment { stroke, .. } if stroke.color == Color32::WHITE);
        assert!(!ordinary.iter().any(has_guide));
        assert!(soon.iter().any(has_guide));
        assert!(soon
            .iter()
            .all(|s| matches!(s, Shape::LineSegment { points, .. }
            if points[1].x <= 12. || points[0].x >= 18.)));
    }
}
