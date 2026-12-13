//! Screen-space alert rims. The mesh is part of the cached pane, so playback
//! doesn't rebuild the gradient or recompute the dash pattern on each frame.
use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2};
use wxdata::overlay::FeatureKind;

#[derive(Clone, Copy)]
pub(super) struct Halo {
    depth: f32,
    guide: Stroke,
    pattern: Option<(f32, f32)>,
}

impl Halo {
    pub(super) fn new(kind: FeatureKind, scale: f32, hole: bool) -> Option<Self> {
        let (depth, pattern) = match kind {
            FeatureKind::Warning => (16.0, None),
            FeatureKind::Watch | FeatureKind::WatchBox => (12.0, Some((10.0, 6.0))),
            FeatureKind::Advisory => (10.0, Some((0.7, 5.0))),
            _ => return None,
        };
        Some(Self {
            depth: if hole { -depth } else { depth } * scale,
            guide: Stroke::new(0.78 * scale, Color32::WHITE),
            pattern: pattern.map(|(dash, gap)| (dash * scale, gap * scale)),
        })
    }

    pub(super) fn highlight(self, path: Vec<Pos2>, shapes: &mut Vec<Shape>) {
        if let Some((length, gap)) = self.pattern {
            Shape::dashed_line_many(&path, self.guide, length, gap, shapes);
        } else {
            shapes.push(Shape::line(path, self.guide));
        }
    }

    pub(super) fn fade(self, path: &[Pos2], stroke: Stroke, shapes: &mut Vec<Shape>) {
        let closed = path.first() == path.last();
        let mut depth = self.depth;
        if closed {
            // Leave a clear center even at continental zoom.
            let bounds = Rect::from_points(path);
            let limit = 0.275 * bounds.width().min(bounds.height());
            depth = depth.clamp(-limit, limit);
        }
        if depth.abs() <= stroke.width * 0.5 + 1.0 {
            return;
        }

        // The alert is on the (-dy, dx) side of each directed segment.
        // At clipped ends, use just the visible edge. Never close across gaps.
        let normal = |v: Vec2| {
            let length = v.length();
            (egui::vec2(-v.y, v.x) / length.max(f32::EPSILON), length)
        };
        let mut mesh = Mesh::default();
        mesh.vertices.reserve(path.len() * 3);
        mesh.indices.reserve((path.len() - 1) * 12);
        let last = path.len() - 1;
        let mut prev = if closed {
            normal(path[last] - path[last - 1])
        } else {
            normal(path[1] - path[0])
        };
        for (i, &point) in path.iter().enumerate() {
            let next = if i < last {
                normal(path[i + 1] - point)
            } else if closed {
                normal(path[1] - path[0])
            } else {
                prev
            };
            // Limit the miter's run along either edge to half its length. This
            // prevents the strip folding over itself on detailed coastlines.
            let cosine = prev.0.dot(next.0).clamp(-1.0, 1.0);
            let turn = ((1.0 - cosine) / (1.0 + cosine).max(0.001)).sqrt();
            let limit = 0.48 * prev.1.min(next.1) / turn.max(0.001);
            let inset = (prev.0 + next.0) * (depth.clamp(-limit, limit) / (1.0 + cosine).max(0.8));
            prev = next;
            mesh.colored_vertex(point, stroke.color.gamma_multiply(0.74));
            mesh.colored_vertex(point + inset * 0.46, stroke.color.gamma_multiply(0.22));
            mesh.colored_vertex(point + inset, Color32::TRANSPARENT);
            if i > 0 {
                let base = (i as u32 - 1) * 3;
                for j in [base, base + 1] {
                    mesh.add_triangle(j, j + 3, j + 1);
                    mesh.add_triangle(j + 1, j + 3, j + 4);
                }
            }
        }
        shapes.push(Shape::mesh(mesh));
    }
}
