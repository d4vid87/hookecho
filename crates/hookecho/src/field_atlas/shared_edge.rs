//! Display-only topology for Shared edge. Rebuilt with the filtered source generation.
use super::{Features, Prepared};
use i_overlay::core::overlay::ShapeType;
use i_overlay::core::{
    fill_rule::FillRule,
    overlay::{IntOverlayOptions, Overlay},
    overlay_rule::OverlayRule,
};
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::vector::edge::{CLIP_LEFT, CLIP_RIGHT, SUBJ_LEFT, SUBJ_RIGHT};
use std::collections::{BTreeMap, HashMap};
use wxdata::overlay::FeatureKind;

type Point = IntPoint<i64>;
type Contour = Vec<Point>;
// One fixed lattice across dissolving and clipping prevents round-off seams between passes.
const UNITS: f64 = (1_i64 << 36) as f64;

pub(super) struct Path {
    pub points: Vec<(f64, f64)>,
    pub bounds: [f64; 4],
    pub interior: bool,
    pub rgb: [u8; 3],
}

fn push_path(paths: &mut Vec<Path>, line: Contour, interior: bool, rgb: [u8; 3]) {
    if !interior && line.first() == line.last() {
        // Separately rounded intersections can leave a triangle a single lattice unit
        // wide along a shared edge. Its outlined stroke would be thousands of times
        // wider than the gap. The threshold is under one millimeter in projected space.
        let area2: i128 = line
            .windows(2)
            .map(|e| {
                i128::from(e[0].x) * i128::from(e[1].y) - i128::from(e[0].y) * i128::from(e[1].x)
            })
            .sum();
        let perimeter: f64 = line
            .windows(2)
            .map(|e| ((e[0].x - e[1].x) as f64).hypot((e[0].y - e[1].y) as f64))
            .sum();
        if (area2.abs() as f64) < perimeter {
            return;
        }
    }
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut points: Vec<_> = line
        .into_iter()
        .map(|p| {
            let (x, y) = (p.x as f64 / UNITS, p.y as f64 / UNITS);
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x);
            bounds[3] = bounds[3].max(y);
            (x, y)
        })
        .collect();
    // Return to a canonical world copy after dissolving a dateline-spanning group.
    let shift = (0.5 - (bounds[0] + bounds[2]) * 0.5).round();
    bounds[0] += shift;
    bounds[2] += shift;
    for p in &mut points {
        p.0 += shift;
    }
    paths.push(Path {
        points,
        bounds,
        interior,
        rgb,
    });
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while i != parent[i] {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn center_x(p: &Prepared) -> f64 {
    let b = p.rings[0].bounds;
    (b[0] + b[2]) * 0.5
}

pub(super) fn prepare(prepared: &[Prepared], features: Features<'_>) -> Vec<Path> {
    let parts: Vec<_> = prepared
        .iter()
        .filter(|p| p.kind == FeatureKind::Advisory && !p.rings.is_empty())
        .collect();
    let mut parents: Vec<_> = (0..parts.len()).collect();
    // Work on local clusters. An isolated heat/air-quality advisory keeps its event color.
    // Sort by minimum projected y so unrelated latitudes never enter the pairwise check.
    let mut by_y: Vec<_> = (0..parts.len()).collect();
    by_y.sort_unstable_by(|&i, &j| {
        parts[i].rings[0].bounds[1].total_cmp(&parts[j].rings[0].bounds[1])
    });
    for (offset, &i) in by_y.iter().enumerate() {
        let a = parts[i].rings[0].bounds;
        for &j in &by_y[offset + 1..] {
            let b = parts[j].rings[0].bounds;
            if b[1] > a[3] {
                break;
            }
            let shift = (center_x(parts[i]) - center_x(parts[j])).round();
            if a[0] <= b[2] + shift && b[0] + shift <= a[2] {
                let a = root(&mut parents, i);
                let b = root(&mut parents, j);
                parents[b] = a;
            }
        }
    }
    let mut clusters = BTreeMap::<usize, Vec<&Prepared>>::new();
    for (i, part) in parts.into_iter().enumerate() {
        clusters
            .entry(root(&mut parents, i))
            .or_default()
            .push(part);
    }
    let mut paths = Vec::new();
    for cluster in clusters.into_values() {
        dissolve(&cluster, features, &mut paths);
    }
    paths
}

fn union(paths: &[Contour]) -> Vec<Contour> {
    Overlay::from_subj_custom(
        paths,
        IntOverlayOptions::keep_all_points(),
        Default::default(),
    )
    .overlay(OverlayRule::Subject, FillRule::NonZero)
    .into_iter()
    .flatten()
    .collect()
}

fn close(line: &mut Contour) {
    if let Some(&p) = line.first() {
        line.push(p);
    }
}

fn dissolve(parts: &[&Prepared], features: Features<'_>, paths: &mut Vec<Path>) {
    let origin = center_x(parts[0]);
    let mut bulletins = BTreeMap::<(&str, [u8; 3]), Vec<Contour>>::new();
    for p in parts {
        let shift = (origin - center_x(p)).round();
        let feature = &features[p.index];
        let event = feature
            .alert
            .as_ref()
            .map_or(feature.title.as_str(), |alert| alert.event.as_str());
        // Offices may publish the same advisory in multiple adjacent bulletins or duplicate
        // its zones under another hazard. Show boundaries where the set of hazards changes.
        // Original bulletin IDs still drive time filtering, labels and click inspection.
        let contours = bulletins.entry((event, p.style.rgb)).or_default();
        let mut source = Vec::with_capacity(p.rings.len());
        for (i, ring) in p.rings.iter().enumerate() {
            let mut points: Contour = ring
                .points
                .iter()
                .map(|&(x, y)| {
                    Point::new(
                        ((x + shift) * UNITS).round() as i64,
                        (y * UNITS).round() as i64,
                    )
                })
                .collect();
            // Prepared rings all have one winding; GeoFeature defines ring 0 as the shell.
            if i > 0 {
                points.reverse();
            }
            source.push(points);
        }
        // Forecast-zone shells can self-intersect. Resolve filled lobes before adding a
        // neighboring zone so a reversed lobe cannot subtract coverage from its neighbor.
        contours.extend(
            Overlay::from_subj(&source)
                .overlay(OverlayRule::Subject, FillRule::EvenOdd)
                .into_iter()
                .flatten(),
        );
    }
    let hazards: Vec<_> = bulletins
        .into_iter()
        .map(|((_, rgb), contours)| {
            // Keep both sides on the same source edges for the single overlay pass.
            let area = contours
                .iter()
                .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)))
                .map(|(a, b)| i128::from(a.x) * i128::from(b.y) - i128::from(a.y) * i128::from(b.x))
                .sum::<i128>()
                .abs();
            (rgb, contours, area)
        })
        .collect();
    if let [(rgb, contours, _)] = hazards.as_slice() {
        for mut r in union(contours) {
            close(&mut r);
            push_path(paths, r, false, *rgb);
        }
        return;
    }
    // Read both sides of each split segment directly from the overlay graph. Re-clipping
    // a rounded union against its original edges can misclassify coincident boundaries.
    let mut owners = BTreeMap::new();
    for (i, (rgb, subject, area)) in hazards.iter().enumerate() {
        let mut overlay = Overlay::from_subj_custom(
            subject,
            IntOverlayOptions::keep_all_points(),
            Default::default(),
        );
        for (j, (_, other, _)) in hazards.iter().enumerate() {
            if i != j {
                overlay.add_source(other, ShapeType::Clip);
            }
        }
        for edge in overlay.build_separate_vectors(FillRule::NonZero) {
            let left = edge.fill & SUBJ_LEFT != 0;
            let right = edge.fill & SUBJ_RIGHT != 0;
            if left == right {
                continue;
            }
            let inside =
                (left || edge.fill & CLIP_LEFT != 0) && (right || edge.fill & CLIP_RIGHT != 0);
            let ends = if edge.a < edge.b {
                (edge.a, edge.b)
            } else {
                (edge.b, edge.a)
            };
            // Prefer the broader hazard on a shared exterior, the narrower inside.
            // Keep the filled side consistent when joining open, mixed-color contours.
            let forward = left == (edge.a < edge.b);
            let rank = (if inside { -*area } else { *area }, *rgb, forward);
            let assigned = owners.entry((inside, ends)).or_insert(rank);
            *assigned = rank.max(*assigned);
        }
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for ((inside, (a, b)), (_, rgb, forward)) in owners {
        let ends = if forward { (a, b) } else { (b, a) };
        groups.entry((inside, rgb)).or_default().push(ends);
    }
    for ((inside, rgb), edges) in groups {
        trace(&edges, |points| push_path(paths, points, inside, rgb));
    }
}

// Restore contiguous strokes for the renderer, stopping at junctions and color changes.
fn trace(edges: &[(Point, Point)], mut emit: impl FnMut(Contour)) {
    let mut neighbors = HashMap::<Point, Vec<usize>>::new();
    for (i, &(a, b)) in edges.iter().enumerate() {
        neighbors.entry(a).or_default().push(i);
        neighbors.entry(b).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    for cycles in [false, true] {
        for (i, &(a, b)) in edges.iter().enumerate() {
            if used[i] {
                continue;
            }
            let mut node = if cycles || neighbors[&a].len() != 2 {
                a
            } else if neighbors[&b].len() != 2 {
                b
            } else {
                continue;
            };
            let reverse = node != a;
            let mut next = i;
            let mut points = vec![node];
            while !used[next] {
                used[next] = true;
                let (a, b) = edges[next];
                node = if a == node { b } else { a };
                points.push(node);
                let links = &neighbors[&node];
                if links.len() != 2 {
                    break;
                }
                next = if links[0] == next { links[1] } else { links[0] };
            }
            if reverse {
                points.reverse();
            }
            emit(points);
        }
    }
}

impl Path {
    pub(super) fn divider(&self, local: bool, scale: f32, opacity: f32) -> egui::Stroke {
        let [r, g, b] = self.rgb;
        let width = if local { 1.1 } else { 0.8 };
        let alpha = if scale > 1.0 { 0.95 } else { 0.76 };
        egui::Stroke::new(
            width * scale,
            egui::Color32::from_rgb(r, g, b).gamma_multiply(alpha * opacity),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_atlas::{Cache, Features};
    use crate::render::mercator::lonlat_to_world;
    use wxdata::overlay::GeoFeature;

    fn rect(id: &str, west: f64, east: f64, south: f64, north: f64) -> GeoFeature {
        GeoFeature {
            kind: FeatureKind::Advisory,
            title: id.into(),
            detail: String::new(),
            alert: None,
            stroke: [255; 4],
            fill: [0; 4],
            rings: vec![vec![
                [west, south],
                [east, south],
                [east, north],
                [west, north],
            ]],
        }
    }

    // Count painted horizontal or vertical boundaries passing through a point away from vertices.
    fn lines_at(cache: &Cache, lon: f64, lat: f64) -> (usize, usize) {
        let (x, y) = lonlat_to_world(lon, lat);
        let mut count = (0, 0);
        let tol = 1.0 / UNITS;
        for path in &cache.advisories {
            for e in path.points.windows(2) {
                let [(x0, y0), (x1, y1)] = [e[0], e[1]];
                let px = x + ((x0 + x1) * 0.5 - x).round();
                let vertical = (px - x0).abs() <= tol
                    && (px - x1).abs() <= tol
                    && y0.min(y1) < y
                    && y < y0.max(y1);
                let horizontal = (y - y0).abs() <= tol
                    && (y - y1).abs() <= tol
                    && x0.min(x1) < px
                    && px < x0.max(x1);
                if vertical || horizontal {
                    if path.interior {
                        count.1 += 1;
                    } else {
                        count.0 += 1;
                    }
                }
            }
        }
        count
    }

    #[test]
    fn mixed_and_single_color_exteriors_keep_the_alert_on_the_same_side() {
        let (x, y) = lonlat_to_world(1.0, 1.0);
        for event in ["Wind Advisory", "Blowing Dust Advisory"] {
            let pair = [
                rect("Wind Advisory", 0., 1., 0., 2.),
                rect(event, 1., 2., 0., 2.),
            ];
            let mut cache = Cache::default();
            cache.prepare(1, Features([&pair, &[], &[]]));
            let mut count = 0;
            for path in cache.advisories.iter().filter(|p| !p.interior) {
                for e in path.points.windows(2) {
                    let [(a, b), (c, d)] = [e[0], e[1]];
                    assert!(
                        (c - a) * (y - b) - (d - b) * (x - a) > 0.0,
                        "{event}: {e:?}"
                    );
                    count += 1;
                }
            }
            assert!(count >= 4);
        }
    }

    #[test]
    fn joined_zones_keep_only_true_bulletin_transitions_and_rebuild_after_filtering() {
        let west = rect("Wind", 0., 1., 0., 2.);
        let east = rect("Wind", 1., 2., 0., 2.);
        let dust = rect("Dust", 0.5, 1.5, 0., 2.);
        let mut warning = dust.clone();
        warning.kind = FeatureKind::Warning;
        let features = [west, east, dust.clone(), warning];
        let mut cache = Cache::default();
        cache.prepare(1, Features([&features, &[], &[]]));
        assert_eq!(lines_at(&cache, 1., 0.7), (0, 0), "no county seam");
        assert_eq!(
            lines_at(&cache, 1.2, 0.),
            (1, 0),
            "coincident outer boundaries paint once"
        );
        assert_eq!(
            lines_at(&cache, 0.5, 0.7),
            (0, 1),
            "second bulletin starts here"
        );
        assert_eq!(
            lines_at(&cache, 1.5, 0.7),
            (0, 1),
            "second bulletin ends here"
        );
        assert_eq!(cache.prepared.last().unwrap().kind, FeatureKind::Warning);
        assert_eq!(wxdata::overlay::hit_all(features.iter(), 0.6, 0.7).len(), 3);
        cache.prepare(2, Features([&[dust], &[], &[]]));
        assert_eq!(
            lines_at(&cache, 0.5, 0.7),
            (1, 0),
            "sole surviving alert owns the boundary"
        );
    }

    #[test]
    fn crossing_bulletins_split_at_the_intersection_and_coincident_boundaries_draw_once() {
        let a = rect("A", 0., 2., 0., 2.);
        let b = rect("B", 1., 3., 1., 3.);
        let c = rect("C", 3., 4., 1., 3.);
        let mut cache = Cache::default();
        cache.prepare(1, Features([&[a, b, c], &[], &[]]));
        assert_eq!(lines_at(&cache, 2., 0.5), (1, 0));
        assert_eq!(lines_at(&cache, 2., 1.5), (0, 1));
        assert_eq!(lines_at(&cache, 3., 1.5), (0, 1));
    }

    #[test]
    fn holes_and_disjoint_parts_remain_open_in_arbitrary_ring_winding() {
        let mut donut = rect("Donut", 0., 4., 0., 4.);
        let hole = rect("Hole", 1., 3., 1., 3.);
        donut.rings.push(hole.rings[0].clone()); // Data producers vary in ring direction.
        let mut cache = Cache::default();
        cache.prepare(1, Features([&[donut.clone()], &[], &[]]));
        assert_eq!(
            lines_at(&cache, 1., 1.5),
            (1, 0),
            "uncovered hole has an outer rim"
        );
        assert!(!donut.contains(2., 2.));
        let island = rect("Island", 1.5, 2.5, 1.5, 2.5);
        cache.prepare(2, Features([&[donut.clone(), island], &[], &[]]));
        assert_eq!(lines_at(&cache, 1.5, 1.8), (1, 0));
        cache.prepare(3, Features([&[donut, hole], &[], &[]]));
        assert_eq!(
            lines_at(&cache, 1., 1.5),
            (0, 1),
            "filled hole separates two bulletins"
        );
    }

    #[test]
    fn dust_keeps_its_own_divider_and_a_disjoint_island_keeps_its_palette() {
        let wind = rect("Wind Advisory", 0., 4., 0., 4.);
        let dust = rect("Blowing Dust Advisory", 1., 3., 0., 4.);
        let mut cache = Cache::default();
        // In the Phoenix feed one Wind Advisory bulletin and Blowing Dust Advisory have
        // identical zones, alongside separate wind bulletins in neighboring zones.
        let mut features = vec![
            rect("Wind Advisory", 0., 1., 0., 4.),
            rect("Wind Advisory", 1., 3., 0., 4.),
            rect("Wind Advisory", 3., 4., 0., 4.),
            dust,
        ];
        for (i, f) in features.iter_mut().enumerate() {
            f.alert = Some(
                serde_json::from_value(serde_json::json!({
                    "id":format!("bulletin-{i}"), "event": f.title, "headline":f.title,
                    "area":"", "description":"", "instruction":""
                }))
                .unwrap(),
            );
        }
        cache.prepare(1, Features([&features, &[], &[]]));
        assert_eq!(lines_at(&cache, 1., 1.), (0, 1));
        assert_eq!(wxdata::overlay::hit_all(features.iter(), 2., 1.).len(), 2);
        assert!(cache
            .advisories
            .iter()
            .filter(|p| p.interior)
            .all(|p| p.rgb == [210, 183, 154]));
        assert!(cache
            .advisories
            .iter()
            .filter(|p| !p.interior)
            .all(|p| p.rgb == [135, 185, 214]));
        let mut donut = wind;
        donut
            .rings
            .push(rect("hole", 1., 3., 1., 3.).rings.remove(0));
        let mut heat = rect("Heat Advisory", 1.5, 2.5, 1.5, 2.5);
        heat.stroke = [190, 117, 66, 255];
        cache.prepare(2, Features([&[donut, heat], &[], &[]]));
        assert_eq!(cache.advisories.len(), 3);
        assert_eq!(
            cache
                .advisories
                .iter()
                .filter(|p| p.rgb == [190, 117, 66])
                .count(),
            1
        );
        assert!(cache.advisories.iter().all(|p| !p.interior));
    }

    #[test]
    fn submillimeter_rounding_sliver_cannot_draw_a_long_false_outline() {
        let a = Point::new(12_485_737_172, 27_658_435_799);
        let b = Point::new(12_507_328_363, 27_673_735_811);
        let mut paths = Vec::new();
        push_path(
            &mut paths,
            vec![a, b, Point::new(b.x + 1, b.y), a],
            false,
            [255; 3],
        );
        assert!(paths.is_empty());
        push_path(
            &mut paths,
            vec![a, b, Point::new(b.x + 20, b.y), a],
            false,
            [255; 3],
        );
        assert_eq!(paths.len(), 1);
    }

    #[test]
    fn joined_dateline_parts_do_not_grow_a_world_wide_edge() {
        let a = rect("Wind", 178., -179., 0., 2.);
        let b = rect("Dust", -179., -177., 0., 2.);
        let mut cache = Cache::default();
        cache.prepare(1, Features([&[a, b], &[], &[]]));
        assert_eq!(lines_at(&cache, -179., 0.75), (0, 1));
        assert_eq!(lines_at(&cache, 178., 0.75), (1, 0));
        assert!(cache
            .advisories
            .iter()
            .all(|p| p.bounds[2] - p.bounds[0] < 0.1));
    }
}
