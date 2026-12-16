//! Spotlight cuts the visible warnings out of one translucent, pane-local mesh.
use super::Prepared;
use crate::render::mercator::Camera;
use egui::{epaint::Vertex, Color32, Mesh, Rect};
use i_overlay::{
    core::{fill_rule::FillRule, overlay::Overlay, overlay_rule::OverlayRule},
    i_float::int::point::IntPoint,
};
use lyon::{
    math::point,
    path::Path,
    tessellation::{BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers},
};
use wxdata::overlay::FeatureKind;

// A shared subpixel lattice keeps adjacent county seams closed across both passes.
// Use i64 because perspective projection near the camera can produce very large values.
type Point = IntPoint<i64>;
const SCALE: f32 = 16.0;

fn snap((x, y): (f32, f32)) -> Point {
    Point::new((x * SCALE).round() as i64, (y * SCALE).round() as i64)
}

pub(super) fn shade(prepared: &[Prepared], camera: &Camera, clip: Rect) -> Option<Mesh> {
    let vp = (clip.width(), clip.height());
    let pane = [(0., 0.), (vp.0, 0.), vp, (0., vp.1)].map(snap);
    let (lo, hi) = camera.visible_bounds(vp);
    let mut windows = Vec::new();
    for warning in prepared.iter().filter(|p| p.kind == FeatureKind::Warning) {
        let mut rings = Vec::new();
        for ring in &warning.rings {
            let [x0, y0, x1, y1] = ring.bounds;
            let copies = if camera.globe {
                [Some((camera.center.0 - (x0 + x1) * 0.5).round()), None]
            } else {
                [Some(0.), warning.date_line_copy]
            };
            for dx in copies.into_iter().flatten() {
                if x1 + dx < lo.0 || y1 < lo.1 || x0 + dx > hi.0 || y0 > hi.1 {
                    continue;
                }
                let mut path = Vec::with_capacity(ring.points.len());
                let shifted = |&(x, y): &(f64, f64)| (x + dx, y);
                if camera.globe || camera.pitch_deg != 0.0 {
                    // Include the intersections with the hemisphere or near plane.
                    for (a, b) in ring.points.iter().zip(ring.points.iter().cycle().skip(1)) {
                        if let Some((a, b)) = camera.project_segment(shifted(a), shifted(b), vp) {
                            path.extend([snap(a), snap(b)]);
                        }
                    }
                } else {
                    path.extend(
                        ring.points
                            .iter()
                            .map(shifted)
                            .map(|p| snap(camera.world_to_screen(p, vp))),
                    );
                }
                path.dedup();
                if path.len() >= 3 {
                    rings.push(path);
                }
            }
        }
        if !rings.is_empty() {
            // Resolve each feature's holes independently, including a hole enclosing
            // the viewport. A bounding-box hit alone must never darken the pane.
            windows.extend(
                Overlay::from_subj_and_clip(&rings, &pane)
                    .overlay(OverlayRule::Intersect, FillRule::EvenOdd),
            );
        }
    }
    if windows.is_empty() {
        return None;
    }
    // Intersections have consistent winding. Nonzero preserves the clear window
    // wherever two different warnings overlap.
    let outside = Overlay::from_subj_and_clip(&pane, &windows)
        .overlay(OverlayRule::Difference, FillRule::NonZero);
    if outside.is_empty() {
        return None;
    }
    let mut path = Path::builder();
    let xy = |p: &Point| point(p.x as f32 / SCALE, p.y as f32 / SCALE);
    for ring in outside.iter().flatten() {
        if let Some((first, rest)) = ring.split_first() {
            path.begin(xy(first));
            for p in rest {
                path.line_to(xy(p));
            }
            path.end(true);
        }
    }
    let color = Color32::from_rgba_unmultiplied(3, 10, 21, 143);
    let mut buf = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path.build(),
            &FillOptions::even_odd(),
            &mut BuffersBuilder::new(&mut buf, |v: FillVertex| {
                let p = v.position();
                Vertex::untextured(clip.min + egui::vec2(p.x, p.y), color)
            }),
        )
        .ok()?;
    Some(Mesh {
        indices: buf.indices,
        vertices: buf.vertices,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_atlas::{Cache, Features};
    use crate::render::mercator::world_to_lonlat;
    use wxdata::overlay::GeoFeature;

    fn polygon(kind: FeatureKind, rings: Vec<Vec<[f64; 2]>>) -> GeoFeature {
        GeoFeature {
            kind,
            rings,
            fill: [255; 4],
            stroke: [255; 4],
            title: "Test".into(),
            detail: String::new(),
            alert: None,
        }
    }

    fn mask(features: &[GeoFeature]) -> Option<Mesh> {
        let mut cache = Cache::default();
        cache.prepare(1, Features([features, &[], &[]]));
        let pane = Rect::from_min_size(egui::pos2(120., 80.), egui::vec2(100., 100.));
        shade(&cache.prepared, &Camera::at_lonlat(0., 0., 6.), pane)
    }

    fn square(min: f32, max: f32) -> Vec<[f64; 2]> {
        let cam = Camera::at_lonlat(0., 0., 6.);
        [(min, min), (max, min), (max, max), (min, max)]
            .map(|p| {
                let (x, y) = cam.screen_to_world(p, (100., 100.));
                let (lon, lat) = world_to_lonlat(x, y);
                [lon, lat]
            })
            .to_vec()
    }

    #[test]
    fn only_visible_warning_areas_activate_spotlight() {
        assert!(mask(&[
            polygon(FeatureKind::Watch, vec![square(10., 40.)]),
            polygon(FeatureKind::Advisory, vec![square(10., 40.)]),
            polygon(FeatureKind::Warning, vec![square(-40., -10.)]),
            polygon(
                FeatureKind::Warning,
                vec![square(-20., 120.), square(-10., 110.)]
            ),
        ])
        .is_none());
    }

    #[test]
    fn clipped_warning_union_stays_clear_and_holes_stay_shaded() {
        let mesh = mask(&[
            polygon(
                FeatureKind::Warning,
                vec![square(-20., 60.), square(10., 20.)],
            ),
            polygon(FeatureKind::Warning, vec![square(40., 90.)]),
        ])
        .unwrap();
        let area: f32 = mesh
            .triangles()
            .map(|tri| {
                let [a, b, c] = tri.map(|i| mesh.vertices[i as usize].pos);
                (b - a).rot90().dot(c - a).abs() * 0.5
            })
            .sum();
        assert_eq!(area, 10000. - (3600. - 100. + 2500. - 400.));
        assert!(mesh
            .vertices
            .iter()
            .all(|v| (120.0..=220.0).contains(&v.pos.x)
                && (80.0..=180.0).contains(&v.pos.y)
                && v.color.a() == 143));
    }
}
