//! Drawing the surface analysis: frontal polylines with their pips, and H/L pressure centers.
//!
//! The pips are the point of this layer — a colored line is ambiguous in a screenshot and useless
//! to anyone colorblind, whereas triangles-versus-semicircles is the notation everyone learned
//! from a TV weather map. They're emitted into one `egui::Mesh` by walking the polyline in screen
//! space and dropping a glyph every fixed number of pixels, which keeps spacing even regardless of
//! zoom or how the projection stretches a segment.

use crate::field_atlas::clip_segment;
use egui::{vec2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use wxdata::fronts::{Center, FrontKind, SurfaceAnalysis};

/// Screen-space spacing between pips.
const PIP_EVERY_PX: f32 = 40.0;
const PIP_SIZE: f32 = 7.0;
const INK: Color32 = Color32::from_rgb(6, 14, 25);

/// Return the space occupied by the pressure markers for the map label pass.
pub fn draw(
    painter: &Painter,
    analysis: &SurfaceAnalysis,
    clip: Rect,
    to_screen: impl Fn(f64, f64) -> Pos2,
) -> Vec<Rect> {
    for f in &analysis.fronts {
        let pts: Vec<Pos2> = f.pts.iter().map(|&(lo, la)| to_screen(lo, la)).collect();
        let bounds = clip.expand(PIP_SIZE * 2.0);
        if pts.len() < 2 || !Rect::from_points(&pts).intersects(bounds) {
            continue;
        }
        paint_front(
            painter,
            &round_corners(&pts),
            f.kind,
            bounds,
            PIP_EVERY_PX,
            PIP_SIZE,
        );
    }

    // Reserve every visible disk before laying out readings, so a number can never
    // obscure a neighboring center. Keep the more extreme pressure in a tight cluster.
    let compact = clip.width() < 600.0;
    let radius = if compact { 9.0 } else { 11.0 };
    let mut centers = analysis.centers.clone();
    centers.sort_by_key(|c| std::cmp::Reverse(c.mb.abs_diff(1013)));
    let mut occupied = Vec::new();
    let mut visible = Vec::new();
    for center in centers {
        let p = to_screen(center.lon, center.lat);
        let disk = Rect::from_center_size(p, Vec2::splat(2.0 * radius + 4.0));
        if clip.contains(p) && !occupied.iter().any(|r| disk.intersects(*r)) {
            occupied.push(disk);
            visible.push((center, p));
        }
    }
    for (center, p) in visible {
        pressure_badge(painter, center, p, radius, clip, &mut occupied);
    }
    occupied
}

/// Prefer a reading beneath its center. Flip above near the lower edge or a neighbor.
fn reading_rect(p: Pos2, radius: f32, size: Vec2, clip: Rect, occupied: &[Rect]) -> Option<Rect> {
    let offset = radius + 3.0 + size.y * 0.5;
    [offset, -offset]
        .map(|y| Rect::from_center_size(p + vec2(0.0, y), size))
        .into_iter()
        .find(|rect| clip.contains_rect(*rect) && !occupied.iter().any(|r| rect.intersects(*r)))
}

pub(crate) fn pressure_symbol(painter: &Painter, p: Pos2, radius: f32, high: bool) -> Color32 {
    let (fill, edge) = if high {
        (
            Color32::from_rgb(26, 94, 196),
            Color32::from_rgb(148, 205, 255),
        )
    } else {
        (
            Color32::from_rgb(192, 47, 57),
            Color32::from_rgb(255, 167, 154),
        )
    };
    // A soft outer wash separates the disk from radar returns without hiding them.
    painter.circle_filled(p, radius * 1.55, edge.gamma_multiply(0.10));
    painter.circle_filled(p, radius * 1.32, edge.gamma_multiply(0.16));
    painter.circle_filled(p, radius + 2.0, INK);
    painter.circle(p, radius, fill, Stroke::new(1.5, edge));
    painter.circle_filled(p, radius * 0.75, Color32::from_white_alpha(15));

    // Draw the two letterforms at a fixed weight independent of the UI font.
    let stroke = Stroke::new(radius * 0.24, Color32::WHITE);
    let point = |x, y| p + vec2(x, y) * radius;
    let left = if high { -0.36 } else { -0.27 };
    painter.line_segment([point(left, -0.47), point(left, 0.47)], stroke);
    if high {
        painter.line_segment([point(0.36, -0.47), point(0.36, 0.47)], stroke);
        painter.line_segment([point(left, 0.0), point(0.36, 0.0)], stroke);
    } else {
        painter.line_segment([point(left, 0.47), point(0.36, 0.47)], stroke);
    }

    edge
}

fn pressure_badge(
    painter: &Painter,
    center: Center,
    p: Pos2,
    radius: f32,
    clip: Rect,
    occupied: &mut Vec<Rect>,
) {
    let edge = pressure_symbol(painter, p, radius, center.high);
    let font = FontId::proportional(radius + 2.0);
    let value = painter.layout_no_wrap(center.mb.to_string(), font, Color32::WHITE);
    let size = value.size() + vec2(10.0, 3.0);
    if let Some(rect) = reading_rect(p, radius, size, clip, occupied) {
        occupied.push(rect.expand(3.0));
        painter.rect(
            rect,
            6,
            INK.lerp_to_gamma(edge, 0.095),
            Stroke::new(1.0, edge.gamma_multiply(0.82)),
            StrokeKind::Inside,
        );
        painter.galley(rect.center() - value.size() * 0.5, value, Color32::WHITE);
    }
}

/// Round only the immediate corners. A quadratic stays in the corner triangle
/// and never strays more than 5 px from the supplied surface analysis.
fn round_corners(pts: &[Pos2]) -> Vec<Pos2> {
    let mut out = Vec::with_capacity(pts.len() * 5);
    out.push(pts[0]);
    for w in pts.windows(3) {
        let (a, b, c) = (w[0], w[1], w[2]);
        let r = (0.35 * a.distance(b).min(b.distance(c))).min(10.0);
        if r < 1.0 {
            out.push(b);
            continue;
        }
        let left = (a - b).normalized() * r;
        let right = (c - b).normalized() * r;
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            out.push(b + left * ((1.0 - t) * (1.0 - t)) + right * (t * t));
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

fn front_color(kind: FrontKind, interval: usize) -> Color32 {
    const WARM: Color32 = Color32::from_rgb(255, 109, 111);
    match kind {
        FrontKind::Stationary if interval % 2 == 1 => WARM,
        FrontKind::Cold | FrontKind::Stationary => Color32::from_rgb(91, 165, 255),
        FrontKind::Warm => WARM,
        FrontKind::Occluded => Color32::from_rgb(205, 139, 255),
        FrontKind::Trough => Color32::from_rgb(255, 199, 85),
    }
}

/// Reuse the map geometry to keep the key in sync, including alternating sides.
pub(crate) fn front_sample(painter: &Painter, rect: Rect, kind: FrontKind) {
    let rect = rect.shrink(1.0);
    if rect.width() < 2.0 {
        return;
    }
    let y = match kind {
        FrontKind::Stationary | FrontKind::Trough => rect.center().y,
        _ => rect.center().y + 3.0,
    };
    let pts = [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)];
    paint_front(painter, &pts, kind, rect, rect.width() / 2.0, 5.5);
}

fn paint_front(
    painter: &Painter,
    pts: &[Pos2],
    kind: FrontKind,
    bounds: Rect,
    spacing: f32,
    size: f32,
) {
    let (mesh, segments) = front_geometry(pts, kind, bounds, spacing, size);
    let outline = Stroke::new(5.0, INK);
    if kind == FrontKind::Trough {
        for &(seg, _) in &segments {
            painter.line_segment(seg, outline);
        }
    } else {
        painter.add(Shape::line(pts.to_vec(), outline));
    }
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
    if matches!(kind, FrontKind::Trough | FrontKind::Stationary) {
        for (seg, color) in segments {
            painter.line_segment(seg, Stroke::new(2.5, color));
        }
    } else {
        painter.add(Shape::line(
            pts.to_vec(),
            Stroke::new(2.7, front_color(kind, 0)),
        ));
    }
}

/// Keep the phase of alternating strokes and pips along the entire path while
/// bounding generated geometry to the screen, even at neighborhood zoom.
fn front_geometry(
    pts: &[Pos2],
    kind: FrontKind,
    bounds: Rect,
    spacing: f32,
    size: f32,
) -> (Mesh, Vec<([Pos2; 2], Color32)>) {
    let mut mesh = Mesh::default();
    let mut segments = Vec::new();
    let mut distance = 0.0;
    let trough = kind == FrontKind::Trough;
    let step = if trough { 16.0 } else { spacing };
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let seg = b - a;
        let len = seg.length();
        if len < 1e-3 {
            continue;
        }
        let start = distance;
        distance += len;
        let Some([first, last]) = clip_segment(a, b, bounds) else {
            continue;
        };
        let dir = seg / len;
        let nrm = Vec2::new(dir.y, -dir.x);
        let lo = start + first.distance(a);
        let hi = start + last.distance(a);
        let point = |d| a + dir * (d - start);
        for i in (lo / step).floor() as usize..(hi / step).ceil() as usize {
            let base = i as f32 * step;
            let col = front_color(kind, i);
            if trough || kind == FrontKind::Stationary {
                let from = lo.max(base);
                let to = hi.min(base + if trough { 9.0 } else { step });
                if from < to {
                    segments.push(([point(from), point(to)], col));
                }
            }
            let center = base + 0.5 * step;
            if trough || !(lo..hi).contains(&center) {
                continue;
            }
            let warm = kind == FrontKind::Warm
                || (matches!(kind, FrontKind::Stationary | FrontKind::Occluded) && i % 2 == 1);
            let side = if warm && kind == FrontKind::Stationary {
                -nrm
            } else {
                nrm
            };
            let pip = if warm { semicircle } else { triangle };
            for (r, color) in [(size + 1.9, INK), (size, col)] {
                pip(&mut mesh, point(center), dir * r, side * r, color);
            }
        }
    }
    (mesh, segments)
}

/// A cold-front barb: a triangle standing on the line.
fn triangle(mesh: &mut Mesh, at: Pos2, dir: Vec2, nrm: Vec2, col: Color32) {
    let i = mesh.vertices.len() as u32;
    for p in [at - dir * 0.85, at + dir * 0.85, at + nrm * 1.3] {
        mesh.colored_vertex(p, col);
    }
    mesh.add_triangle(i, i + 1, i + 2);
}

/// A warm-front bump: a semicircle fanned out of triangles.
fn semicircle(mesh: &mut Mesh, at: Pos2, dir: Vec2, nrm: Vec2, col: Color32) {
    const STEPS: usize = 10;
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(at, col);
    for k in 0..=STEPS {
        let t = std::f32::consts::PI * (k as f32 / STEPS as f32);
        // Sweep from one side of the line to the other, bulging along the normal.
        let p = at + dir * t.cos() + nrm * t.sin();
        mesh.colored_vertex(p, col);
    }
    for k in 0..STEPS as u32 {
        mesh.add_triangle(base, base + 1 + k, base + 2 + k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn pressure_reading_flips_or_yields_to_other_centers() {
        let clip = Rect::from_min_max(Pos2::ZERO, pos2(200.0, 100.0));
        let p = clip.center();
        let size = vec2(40.0, 16.0);
        let disk = Rect::from_center_size(p, Vec2::splat(26.0));
        let below = reading_rect(p, 11.0, size, clip, &[disk]).unwrap();
        assert!(below.top() > disk.bottom());
        let above = reading_rect(p, 11.0, size, clip, &[disk, below]).unwrap();
        assert!(above.bottom() < disk.top());
        assert!(reading_rect(p, 11.0, size, clip, &[disk, below, above]).is_none());
        let edge = pos2(80.0, 85.0);
        assert!(reading_rect(edge, 11.0, size, clip, &[]).unwrap().bottom() < edge.y);
    }

    #[test]
    fn stationary_key_matches_each_pip_to_its_line() {
        let path = [Pos2::ZERO, pos2(48.0, 0.0)];
        let (mesh, line) =
            front_geometry(&path, FrontKind::Stationary, Rect::EVERYTHING, 24.0, 5.5);
        assert_eq!(line.len(), 2);
        assert_eq!(line[0].1, front_color(FrontKind::Cold, 0));
        assert_eq!(line[1].1, front_color(FrontKind::Warm, 0));
        assert!(mesh
            .vertices
            .iter()
            .any(|v| v.color == line[0].1 && v.pos.y < -2.0));
        assert!(mesh
            .vertices
            .iter()
            .any(|v| v.color == line[1].1 && v.pos.y > 2.0));
    }

    #[test]
    fn trough_dashes_keep_phase_across_segments_and_clips() {
        let path = [Pos2::ZERO, pos2(18.0, 0.0), pos2(1e6, 0.0)];
        let clip = Rect::from_min_max(pos2(17.0, -2.0), pos2(36.0, 2.0));
        let (mesh, segments) =
            front_geometry(&path, FrontKind::Trough, clip, PIP_EVERY_PX, PIP_SIZE);
        assert!(mesh.is_empty());
        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0].0, [pos2(17.0, 0.0), pos2(18.0, 0.0)]);
        assert_eq!(segments[1].0, [pos2(18.0, 0.0), pos2(25.0, 0.0)]);
        assert_eq!(segments[2].0, [pos2(32.0, 0.0), pos2(36.0, 0.0)]);
    }

    #[test]
    fn corner_rounding_preserves_endpoints_and_bounds() {
        let path = [Pos2::ZERO, pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let rounded = round_corners(&path);
        assert_eq!(rounded.first(), path.first());
        assert_eq!(rounded.last(), path.last());
        assert!(rounded.iter().all(|p| p.y <= 5.0 || p.x >= 95.0));
        assert!(!rounded.contains(&path[1]));
    }

    #[test]
    fn clipping_keeps_front_symbol_positions_and_alternation() {
        let path = [pos2(0.0, 0.0), pos2(32.0, 0.0), pos2(1e6, 0.0)];
        let clip = Rect::from_min_max(pos2(50.0, -15.0), pos2(80.0, 15.0));
        let (stationary, _) =
            front_geometry(&path, FrontKind::Stationary, clip, PIP_EVERY_PX, PIP_SIZE);
        let (occluded, _) =
            front_geometry(&path, FrontKind::Occluded, clip, PIP_EVERY_PX, PIP_SIZE);
        assert!(!stationary.is_empty());
        assert!(stationary
            .vertices
            .iter()
            .all(|v| clip.contains(v.pos) && v.pos.y >= -0.001));
        assert!(occluded
            .vertices
            .iter()
            .all(|v| clip.contains(v.pos) && v.pos.y <= 0.001));
    }
}
