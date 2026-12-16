use super::*;

/// One freehand annotation stroke: a lon/lat polyline and its screen-space pen style.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct Stroke2d {
    pub points: Vec<[f64; 2]>,
    pub color: egui::Color32,
    pub width: f32,
}

/// The four annotation colours, picked to stay legible over both radar and satellite basemaps.
pub(crate) const DRAW_COLORS: [egui::Color32; 4] = [
    egui::Color32::from_rgb(255, 80, 80),
    egui::Color32::from_rgb(255, 215, 60),
    egui::Color32::from_rgb(90, 220, 255),
    egui::Color32::WHITE,
];

/// Append `pt` to the newest stroke, or start one in the chosen pen style.
pub(crate) fn draw_append(
    strokes: &mut Vec<Stroke2d>,
    pt: [f64; 2],
    color: egui::Color32,
    width: f32,
    new_stroke: bool,
) {
    if new_stroke || strokes.is_empty() {
        strokes.push(Stroke2d {
            points: vec![pt],
            color,
            width,
        });
        return;
    }
    let last = strokes.last_mut().expect("checked non-empty");
    // Skip points the previous one already covers — a 60 fps drag would otherwise pile up
    // thousands of coincident vertices.
    if last.points.last() != Some(&pt) {
        last.points.push(pt);
    }
}

/// Cut only the painted portion under an eraser drag. Clipping in screen space keeps the brush
/// the same size at every zoom; the surviving endpoints return to lon/lat with their stroke.
pub(super) fn erase_strokes_at(strokes: &mut Vec<Stroke2d>, cam: &crate::render::mercator::Camera, vp: (f32, f32), cursor: (f32, f32)) -> bool {
    let radius_sq = 11.0_f64.powi(2);
    let screen = |ll: [f64; 2]| {
        let world = crate::render::mercator::lonlat_to_world(ll[0], ll[1]);
        let (x, y) = cam.world_to_screen(world, vp);
        (f64::from(x), f64::from(y))
    };
    let mut changed = false;
    let mut result = Vec::with_capacity(strokes.len());
    for stroke in strokes.drain(..) {
        if stroke.points.len() < 2 {
            if stroke.points.first().is_some_and(|&point| {
                let p = screen(point);
                (p.0 - f64::from(cursor.0)).powi(2) + (p.1 - f64::from(cursor.1)).powi(2) <= radius_sq
            }) {
                changed = true;
            } else {
                result.push(stroke);
            }
            continue;
        }
        let mut kept = Vec::new();
        let mut current = Vec::new();
        let mut stroke_changed = false;
        for pair in stroke.points.windows(2) {
            let (a, b) = (screen(pair[0]), screen(pair[1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let (ox, oy) = (a.0 - f64::from(cursor.0), a.1 - f64::from(cursor.1));
            let quadratic_a = dx * dx + dy * dy;
            let quadratic_b = 2.0 * (ox * dx + oy * dy);
            let quadratic_c = ox * ox + oy * oy - radius_sq;
            let mut cuts = vec![0.0, 1.0];
            let discriminant = quadratic_b * quadratic_b - 4.0 * quadratic_a * quadratic_c;
            if quadratic_a > 1e-12 && discriminant > 0.0 {
                let root = discriminant.sqrt();
                for t in [(-quadratic_b - root) / (2.0 * quadratic_a), (-quadratic_b + root) / (2.0 * quadratic_a)] {
                    if t > 0.0 && t < 1.0 { cuts.push(t); }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for interval in cuts.windows(2) {
                let midpoint = (interval[0] + interval[1]) * 0.5;
                let mx = ox + midpoint * dx;
                let my = oy + midpoint * dy;
                if mx * mx + my * my <= radius_sq {
                    stroke_changed = true;
                    if current.len() >= 2 { kept.push(std::mem::take(&mut current)); }
                    current.clear();
                } else {
                    let interpolate = |t: f64| [
                        pair[0][0] + t * (pair[1][0] - pair[0][0]),
                        pair[0][1] + t * (pair[1][1] - pair[0][1]),
                    ];
                    let start = interpolate(interval[0]);
                    let end = interpolate(interval[1]);
                    if current.last() != Some(&start) {
                        if current.len() >= 2 { kept.push(std::mem::take(&mut current)); }
                        current.push(start);
                    }
                    current.push(end);
                }
            }
        }
        if current.len() >= 2 { kept.push(current); }
        if stroke_changed {
            changed = true;
            result.extend(kept.into_iter().map(|points| Stroke2d { points, color: stroke.color, width: stroke.width }));
        } else {
            result.push(stroke);
        }
    }
    *strokes = result;
    changed
}

/// Sample the whole pointer movement so a quick eraser stroke cannot leave gaps between frames.
pub(super) fn erase_strokes_along(strokes: &mut Vec<Stroke2d>, cam: &crate::render::mercator::Camera, vp: (f32, f32), from: Option<(f32, f32)>, to: (f32, f32)) -> bool {
    let Some(from) = from else { return erase_strokes_at(strokes, cam, vp, to); };
    let distance = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
    let steps = (distance / 5.5).ceil().max(1.0) as usize;
    let mut changed = false;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        changed |= erase_strokes_at(strokes, cam, vp, (from.0 + t * (to.0 - from.0), from.1 + t * (to.1 - from.1)));
    }
    changed
}

pub(super) fn annotations_geojson(strokes: &[Stroke2d]) -> anyhow::Result<String> {
    let features: Vec<_> = strokes
        .iter()
        .filter(|stroke| stroke.points.len() >= 2)
        .map(|stroke| {
            anyhow::ensure!(
                stroke.points.iter().all(|point| point[0].is_finite()
                    && point[1].is_finite()
                    && (-180.0..=180.0).contains(&point[0])
                    && (-90.0..=90.0).contains(&point[1])),
                "annotation has invalid coordinates"
            );
            let [r, g, b, a] = stroke.color.to_srgba_unmultiplied();
            Ok(serde_json::json!({
                "type": "Feature",
                "geometry": {"type": "LineString", "coordinates": stroke.points},
                "properties": {
                    "source": "HookEcho annotation",
                    "stroke": format!("#{r:02x}{g:02x}{b:02x}"),
                    "stroke-opacity": f64::from(a) / 255.0,
                    "stroke-width": stroke.width,
                }
            }))
        })
        .collect::<anyhow::Result<_>>()?;
    anyhow::ensure!(!features.is_empty(), "no complete annotations to export");
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "type": "FeatureCollection", "features": features
    }))?)
}

pub(super) fn routes_geojson(routes: &[wxdata::route::Route]) -> anyhow::Result<String> {
    let features: Vec<_> = routes
        .iter()
        .enumerate()
        .map(|(index, route)| {
            anyhow::ensure!(
                route.points.len() >= 2
                    && route.points.iter().all(|point| point[0].is_finite()
                        && point[1].is_finite()
                        && (-180.0..=180.0).contains(&point[0])
                        && (-90.0..=90.0).contains(&point[1])),
                "route has invalid coordinates"
            );
            Ok(serde_json::json!({
                "type": "Feature",
                "geometry": {"type": "LineString", "coordinates": route.points},
                "properties": {
                    "source": "HookEcho route",
                    "route_index": index,
                    "primary": index == 0,
                    "distance_m": route.distance_m,
                    "duration_s": route.duration_s,
                }
            }))
        })
        .collect::<anyhow::Result<_>>()?;
    anyhow::ensure!(!features.is_empty(), "no routes to export");
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "type": "FeatureCollection", "features": features
    }))?)
}

pub(super) fn alerts_geojson(
    features: &[wxdata::overlay::GeoFeature],
    bounds: (f64, f64, f64, f64),
) -> anyhow::Result<String> {
    let (vx0, vy0, vx1, vy1) = bounds;
    let mut exported = Vec::new();
    for feature in features {
        let Some(alert) = &feature.alert else { continue };
        let Some((x0, y0, x1, y1)) = feature.bbox() else { continue };
        if y1 < vy0 || y0 > vy1 || !overlay::longitude_ranges_overlap(x0, x1, vx0, vx1) { continue; }
        let mut rings = feature.rings.clone();
        anyhow::ensure!(!rings.is_empty(), "alert polygon has no rings");
        for ring in &mut rings {
            anyhow::ensure!(
                ring.len() >= 3 && ring.iter().all(|point| point[0].is_finite()
                    && point[1].is_finite()
                    && (-180.0..=180.0).contains(&point[0])
                    && (-90.0..=90.0).contains(&point[1])),
                "alert polygon has invalid coordinates"
            );
            if ring.first() != ring.last() { ring.push(ring[0]); }
        }
        exported.push(serde_json::json!({
            "type": "Feature",
            "geometry": {"type": "Polygon", "coordinates": rings},
            "properties": {
                "source": alert.provenance.as_ref().map_or("Weather alert", |info| &info.distribution),
                "issuing_authority": alert.provenance.as_ref().and_then(|info| info.issuer.as_deref()),
                "id": alert.id,
                "event": alert.event,
                "headline": alert.headline,
                "area": alert.area,
                "description": alert.description,
                "instruction": alert.instruction,
                "expires": alert.expires,
                "vtec": alert.vtec,
            }
        }));
    }
    anyhow::ensure!(!exported.is_empty(), "no alert polygons in view");
    let json = serde_json::to_string_pretty(&serde_json::json!({
        "type": "FeatureCollection", "features": exported
    }))?;
    anyhow::ensure!(json.len() <= 64 * 1024 * 1024, "alert GeoJSON exceeds 64 MB");
    Ok(json)
}

pub(super) fn contours_geojson(
    lines: &[wxdata::contour::ContourLine],
    source: &str,
    product: &str,
    units: Option<&str>,
    valid: chrono::DateTime<Utc>,
) -> anyhow::Result<String> {
    let features: Vec<_> = lines
        .iter()
        .map(|line| {
            anyhow::ensure!(
                line.pts.len() >= 2 && line.pts.iter().all(|&(lon, lat)| lon.is_finite()
                    && lat.is_finite()
                    && (-180.0..=180.0).contains(&lon)
                    && (-90.0..=90.0).contains(&lat)),
                "contour has invalid coordinates"
            );
            Ok(serde_json::json!({
                "type": "Feature",
                "geometry": {"type": "LineString", "coordinates": line.pts},
                "properties": {
                    "source": source,
                    "product": product,
                    "level": line.level,
                    "units": units,
                    "valid_time": valid,
                }
            }))
        })
        .collect::<anyhow::Result<_>>()?;
    anyhow::ensure!(!features.is_empty(), "no contour lines to export");
    let json = serde_json::to_string(&serde_json::json!({
        "type": "FeatureCollection", "features": features
    }))?;
    anyhow::ensure!(json.len() <= 64 * 1024 * 1024, "contour GeoJSON exceeds 64 MB");
    Ok(json)
}
