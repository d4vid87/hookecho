//! Small geodesy helpers for map annotations (the measure tool).

/// Great-circle distance (km) and initial bearing (° clockwise from north) between two
/// `[lon, lat]` points (degrees), via the haversine formula on a spherical earth.
pub fn great_circle(a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (lon1, lat1) = (a[0].to_radians(), a[1].to_radians());
    let (lon2, lat2) = (b[0].to_radians(), b[1].to_radians());
    let (dlat, dlon) = (lat2 - lat1, lon2 - lon1);
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    let km = 2.0 * 6371.0088 * h.sqrt().asin();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    let bearing = (y.atan2(x).to_degrees() + 360.0) % 360.0;
    (km, bearing)
}

/// Kilometers in one statute mile — alert radii are set in miles because that's how people
/// describe how far away weather is.
pub const KM_PER_MILE: f64 = 1.609_344;

/// A distance written in the units the region on screen uses: kilometres everywhere except the
/// two US radar networks, which is what `metric` decides (see `App::metric`). `decimals` is the
/// precision the call site wants — most read better whole, the measure tool wants a tenth.
///
/// ponytail: a formatter, not a units system. Nothing here converts back, because nothing but
/// the marker watch radius is stored in miles, and that one converts at its own editor.
pub fn fmt_distance(km: f64, metric: bool, decimals: usize) -> String {
    if metric {
        format!("{km:.*} km", decimals)
    } else {
        format!("{:.*} mi", decimals, km / KM_PER_MILE)
    }
}

/// Kilometers to nautical miles.
pub fn km_to_nmi(km: f64) -> f64 {
    km / 1.852
}

/// Destination `[lon, lat]` reached from `start` heading `bearing_deg` (° from north) for
/// `km` (spherical earth). Used to draw the arrival-cone edges out to a lead distance.
pub fn destination_point(start: [f64; 2], bearing_deg: f64, km: f64) -> [f64; 2] {
    let r = 6371.0088;
    let d = km / r;
    let brg = bearing_deg.to_radians();
    let (lon1, lat1) = (start[0].to_radians(), start[1].to_radians());
    let lat2 = (lat1.sin() * d.cos() + lat1.cos() * d.sin() * brg.cos()).asin();
    let lon2 = lon1 + (brg.sin() * d.sin() * lat1.cos()).atan2(d.cos() - lat1.sin() * lat2.sin());
    [lon2.to_degrees(), lat2.to_degrees()]
}

/// Estimated minutes for a storm at `cell` [lon,lat] moving toward `mvt_deg` (° from north) at
/// `mvt_kt` knots to reach `target` [lon,lat], if the target lies within `half_angle_deg` of the
/// motion vector and no more than `max_min` ahead. `None` = not on the path (behind, off-angle,
/// stationary, or too far). This is the arrival-cone hit test.
pub fn arrival_eta_min(
    cell: [f64; 2],
    mvt_deg: f32,
    mvt_kt: f32,
    target: [f64; 2],
    half_angle_deg: f64,
    max_min: f64,
) -> Option<f64> {
    if mvt_kt <= 1.0 {
        return None; // effectively stationary — no meaningful ETA
    }
    let (km, bearing) = great_circle(cell, target);
    // Angular offset between the motion heading and the direction to the target.
    let mut off = (bearing - mvt_deg as f64).abs() % 360.0;
    if off > 180.0 {
        off = 360.0 - off;
    }
    if off > half_angle_deg {
        return None; // target is outside the forward cone (incl. behind the storm)
    }
    let speed_kmh = mvt_kt as f64 * 1.852;
    // Along-track distance (project onto the motion vector) / speed.
    let along_km = km * off.to_radians().cos();
    let minutes = along_km / speed_kmh * 60.0;
    (minutes >= 0.0 && minutes <= max_min).then_some(minutes)
}

/// How close a storm at `cell` moving toward `dir_deg` at `kt` knots will come to `target`, and
/// when: returns `(km, minutes)` for the minimum distance over the next `max_min` minutes.
///
/// Sampled once a minute along the projected track rather than solved analytically — the great
/// circle makes the closed form fussy, and a chaser cares about the minute, not the second. A
/// receding storm returns `t = 0` (now is as close as it gets).
pub fn closest_approach(
    cell: [f64; 2],
    dir_deg: f64,
    kt: f64,
    target: [f64; 2],
    max_min: f64,
) -> (f64, f64) {
    let mut best = (great_circle(cell, target).0, 0.0);
    if kt <= 1.0 {
        return best; // effectively stationary: it never gets closer than it is now
    }
    let km_per_min = kt * 1.852 / 60.0;
    let mut t = 1.0;
    while t <= max_min {
        let at = destination_point(cell, dir_deg, km_per_min * t);
        let km = great_circle(at, target).0;
        if km < best.0 {
            best = (km, t);
        }
        t += 1.0;
    }
    best
}

/// The bearing to drive to get off a storm's path fastest: perpendicular to the storm motion, on
/// whichever side `target` already sits (crossing in front of the storm is how chasers die).
pub fn escape_bearing(cell: [f64; 2], dir_deg: f64, target: [f64; 2]) -> f64 {
    let (_, to_target) = great_circle(cell, target);
    // Signed angle from the motion vector to the target direction, in (-180, 180].
    let mut off = (to_target - dir_deg) % 360.0;
    if off > 180.0 {
        off -= 360.0;
    }
    if off < -180.0 {
        off += 360.0;
    }
    // Target on the right of the track → flee right (+90°), else left.
    let turn = if off >= 0.0 { 90.0 } else { -90.0 };
    (dir_deg + turn + 360.0) % 360.0
}

/// Prefer the full-product NEXRAD network where it covers the location, otherwise the
/// nearest supported radar. Nominal range bounds selection, not feed health or beam coverage.
pub fn nearest_site_id(lon: f64, lat: f64) -> Option<String> {
    nearest_nexrad_site_id(lon, lat)
        .or_else(|| nearest_matching_site(lon, lat, |_| true))
}

/// NEXRAD-only algorithm products must not query a nearby TDWR or European radar.
pub fn nearest_nexrad_site_id(lon: f64, lat: f64) -> Option<String> {
    nearest_matching_site(lon, lat, wxdata::sites::is_nexrad)
}

/// Nominal range only. A specific sweep may have fewer gates.
pub(crate) fn site_distance_in_range(site: &wxdata::sites::SiteEntry, lon: f64, lat: f64) -> Option<f64> {
    use wxdata::sites::Network;
    let distance = great_circle([lon, lat], [site.longitude as f64, site.latitude as f64]).0;
    let range = match wxdata::sites::network(site.id) {
        Network::Nexrad => 460.0,
        Network::Tdwr => 90.0,
        Network::Dwd | Network::Opera => 250.0,
    };
    (distance <= range).then_some(distance)
}

fn nearest_matching_site(lon: f64, lat: f64, supported: impl Fn(&str) -> bool) -> Option<String> {
    if !lon.is_finite() || !lat.is_finite() || !(-180.0..=180.0).contains(&lon)
        || !(-90.0..=90.0).contains(&lat) { return None; }
    wxdata::sites::all().filter(|site| supported(site.id)).filter_map(|site| {
        site_distance_in_range(site, lon, lat).map(|distance| (site.id, distance))
    }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id.to_string())
}

/// 16-point compass label for a bearing in degrees. Lives here rather than beside any one caller
/// because the widget caption, the status report and the spoken scripts all want the same words.
pub fn compass(deg: f32) -> &'static str {
    const D: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    D[((deg.rem_euclid(360.0) / 22.5).round() as usize) % 16]
}

/// The adjacent Mercator world that displays the other half of a date-line polygon.
pub fn date_line_copy(west: f64, east: f64) -> Option<f64> {
    if west < -180.0 {
        Some(1.0)
    } else if east > 180.0 {
        Some(-1.0)
    } else {
        None
    }
}

fn path_world_copies(
    points: &[[f64; 2]],
    globe: bool,
) -> impl Iterator<Item = f64> {
    let copy = if globe {
        None
    } else {
        let (west, east) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY),
            |(w, e), point| (w.min(point[0]), e.max(point[0])));
        date_line_copy(west, east)
    };
    [Some(0.0), copy].into_iter().flatten()
}

/// Douglas-Peucker simplification in the caller's coordinates. Keep both endpoints
/// and fall back to the original ring if it would collapse below three corners.
pub(crate) fn simplify_contour(points: Vec<egui::Pos2>, tolerance: f32) -> Vec<egui::Pos2> {
    if tolerance <= 0.0 || points.len() < 4 {
        return points;
    }
    let mut result = vec![points[0]];
    let mut runs = vec![(0, points.len() - 1)];
    let tolerance_sq = tolerance * tolerance;
    while let Some((first, last)) = runs.pop() {
        let start = points[first];
        let delta = points[last] - start;
        let length_sq = delta.length_sq();
        let farthest = (first + 1..last).filter_map(|i| {
            let t = if length_sq == 0.0 { 0.0 } else {
                ((points[i] - start).dot(delta) / length_sq).clamp(0.0, 1.0)
            };
            let error = points[i].distance_sq(start + delta * t);
            (error > tolerance_sq).then_some((i, error))
        }).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((mid, _)) = farthest {
            runs.extend([(mid, last), (first, mid)]);
        } else {
            result.push(points[last]);
        }
    }
    if points.first() == points.last() && result.len() < 4 {
        return points;
    }
    result
}

/// Paint geographic paths with hemisphere clipping in globe mode.
pub fn paint_path(painter: &egui::Painter, camera: &crate::render::mercator::Camera, rect: egui::Rect, points: &[[f64; 2]], stroke: egui::Stroke) {
    if points.len() < 2 { return; }
    let vp = (rect.width(), rect.height());
    let points = wxdata::overlay::continuous_longitudes(points, camera.center.0 * 360.0 - 180.0);
    for copy in path_world_copies(&points, camera.globe) {
        let world = |ll: [f64; 2]| crate::render::mercator::lonlat_to_world(ll[0] + 360.0 * copy, ll[1]);
        if !camera.globe && camera.pitch_deg == 0.0 {
            let path = points.iter().map(|&ll| {
                let p = camera.world_to_screen(world(ll), vp);
                rect.min + egui::vec2(p.0, p.1)
            }).collect();
            painter.add(egui::Shape::line(path, stroke));
        } else {
            for pair in points.windows(2) {
                if let Some((a,b)) = camera.project_segment(world(pair[0]), world(pair[1]), vp) {
                    painter.line_segment([rect.min + egui::vec2(a.0,a.1), rect.min + egui::vec2(b.0,b.1)], stroke);
                }
            }
        }
    }
}

/// Project the visible copies of a small convex ring, clipping its edges at the horizon.
pub fn project_ring<'a>(
    camera: &'a crate::render::mercator::Camera,
    rect: egui::Rect,
    points: &'a [[f64; 2]],
) -> impl Iterator<Item = Vec<egui::Pos2>> + 'a {
    let points = wxdata::overlay::continuous_longitudes(points, camera.center.0 * 360.0 - 180.0);
    path_world_copies(&points, camera.globe).map(move |copy| project_ring_copy(camera, rect, &points, copy))
        .filter(move |part| {
            part.len() >= 3 && egui::Rect::from_points(part).intersects(rect)
        })
}

fn project_ring_copy(camera: &crate::render::mercator::Camera, rect: egui::Rect, points: &[[f64; 2]], copy: f64) -> Vec<egui::Pos2> {
    let vp = (rect.width(), rect.height());
    let world = |p: [f64; 2]| crate::render::mercator::lonlat_to_world(p[0] + 360.0 * copy, p[1]);
    if !camera.globe && camera.pitch_deg == 0.0 {
        return points.iter().map(|&p| {
            let p = camera.world_to_screen(world(p), vp);
            rect.min + egui::vec2(p.0,p.1)
        }).collect();
    }
    let mut out = Vec::new();
    for i in 0..points.len() {
        let a = world(points[i]);
        let b = world(points[(i + 1) % points.len()]);
        if let Some((a,b)) = camera.project_segment(a,b,vp) {
            for p in [a,b] {
                let p = rect.min + egui::vec2(p.0,p.1);
                if out.last().is_none_or(|last: &egui::Pos2| last.distance_sq(p) > 0.001) { out.push(p); }
            }
        }
    }
    if out.len() > 1 && out.first() == out.last() { out.pop(); }
    out
}

/// Project an egui raster annotation as a curved mesh instead of a flat image.
pub fn paint_image(painter: &egui::Painter, camera: &crate::render::mercator::Camera, rect: egui::Rect, texture: egui::TextureId, bounds: [f64; 4]) {
    let vp = (rect.width(), rect.height());
    let mut mesh = egui::Mesh::with_texture(texture);
    for y in 0..16 { for x in 0..16 {
        for triangle in [[(0,0),(1,0),(1,1)], [(0,0),(1,1),(0,1)]] {
            let vertices = triangle.map(|(dx,dy)| {
                let uv = egui::vec2((x+dx) as f32/16.0,(y+dy) as f32/16.0);
                let world = (bounds[0] + uv.x as f64 * (bounds[2]-bounds[0]), bounds[1] + uv.y as f64 * (bounds[3]-bounds[1]));
                let screen = camera.world_to_screen(world,vp);
                (world, egui::epaint::Vertex { pos: rect.min + egui::vec2(screen.0,screen.1), uv: egui::pos2(uv.x,uv.y), color: egui::Color32::WHITE })
            });
            if vertices.iter().all(|(world,_)| camera.point_visible(*world, vp)) {
                let base = mesh.vertices.len() as u32;
                mesh.vertices.extend(vertices.map(|(_,vertex)| vertex));
                mesh.add_triangle(base,base+1,base+2);
            }
        }
    } }
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_site_to_okc_is_ktlx() {
        // Oklahoma City sits right by the KTLX (Twin Lakes) radar.
        assert_eq!(nearest_site_id(-97.5, 35.47).as_deref(), Some("KTLX"));
    }

    #[test]
    fn nearest_site_selects_europe_and_rejects_uncovered_locations() {
        for (lon, lat, network) in [
            (8.68, 50.11, wxdata::sites::Network::Dwd),
            (2.35, 48.86, wxdata::sites::Network::Opera),
        ] {
            let id = nearest_site_id(lon, lat).expect("European station");
            assert_eq!(wxdata::sites::network(&id), network);
        }
        for (lon, lat) in [(151.21, -33.87), (139.69, 35.68), (0.0, 0.0), (181.0, 20.0), (0.0, f64::NAN)] {
            assert!(nearest_site_id(lon, lat).is_none(), "{lon}, {lat}");
        }
        assert_eq!(nearest_site_id(-80.273, 26.688).as_deref(), Some("KAMX"));
        assert_eq!(nearest_nexrad_site_id(-80.273, 26.688).as_deref(), Some("KAMX"));
        assert!(nearest_nexrad_site_id(2.35, 48.86).is_none());
    }

    #[test]
    fn one_degree_north_is_60nmi() {
        let (km, brg) = great_circle([-97.0, 35.0], [-97.0, 36.0]);
        assert!(
            (km_to_nmi(km) - 60.0).abs() < 0.5,
            "≈60 nmi/deg lat, got {}",
            km_to_nmi(km)
        );
        assert!(
            brg.abs() < 0.5 || (brg - 360.0).abs() < 0.5,
            "due north, got {brg}"
        );
    }

    #[test]
    fn due_east_bearing_90() {
        let (_, brg) = great_circle([-97.0, 35.0], [-96.0, 35.0]);
        assert!((brg - 90.0).abs() < 1.0, "≈east, got {brg}");
    }

    #[test]
    fn arrival_eta_on_path() {
        // Storm at (-97,35) moving due east (90°) at 30 kt; target 1° east (~48 nmi).
        let eta = arrival_eta_min([-97.0, 35.0], 90.0, 30.0, [-96.0, 35.0], 20.0, 240.0)
            .expect("target is on the path");
        // ~48 nmi / 30 kt = ~1.6 h ≈ 96 min.
        assert!((eta - 96.0).abs() < 8.0, "ETA ~96 min, got {eta}");
    }

    #[test]
    fn closest_approach_runs_the_storm_over_you() {
        // Storm 1° west of the chaser moving due east at 30 kt: it passes right over them.
        let (km, min) = closest_approach([-98.0, 35.0], 90.0, 30.0, [-97.0, 35.0], 240.0);
        assert!(km < 3.0, "should nearly hit, got {km} km");
        // ~91 km at 55.6 km/h ≈ 98 min.
        assert!((min - 98.0).abs() < 10.0, "ETA ~98 min, got {min}");
    }

    #[test]
    fn closest_approach_receding_storm_is_closest_now() {
        // Storm already east of the chaser, still moving east — it only gets farther.
        let (km, min) = closest_approach([-96.0, 35.0], 90.0, 40.0, [-97.0, 35.0], 240.0);
        assert_eq!(min, 0.0, "closest approach is now");
        assert!(km > 80.0, "still ~91 km away, got {km}");
    }

    #[test]
    fn escape_bearing_points_away_from_the_track() {
        // Eastbound storm, chaser to the north → flee north.
        let b = escape_bearing([-97.0, 35.0], 90.0, [-97.0, 36.0]);
        assert!(b.min(360.0 - b) < 1.0, "expected ~0° (north), got {b}");
        // Same storm, chaser to the south → flee south.
        let b = escape_bearing([-97.0, 35.0], 90.0, [-97.0, 34.0]);
        assert!((b - 180.0).abs() < 1.0, "expected ~180° (south), got {b}");
    }

    #[test]
    fn arrival_eta_rejects_off_path_and_behind() {
        // Target to the north (off the eastward cone).
        assert!(arrival_eta_min([-97.0, 35.0], 90.0, 30.0, [-97.0, 36.0], 20.0, 240.0).is_none());
        // Target behind (to the west) of an eastbound storm.
        assert!(arrival_eta_min([-97.0, 35.0], 90.0, 30.0, [-98.0, 35.0], 20.0, 240.0).is_none());
        // Stationary storm.
        assert!(arrival_eta_min([-97.0, 35.0], 90.0, 0.5, [-96.0, 35.0], 20.0, 240.0).is_none());
    }

    #[test]
    fn distances_read_in_the_units_of_the_region() {
        assert_eq!(fmt_distance(32.18688, false, 0), "20 mi");
        assert_eq!(fmt_distance(32.18688, true, 0), "32 km");
        assert_eq!(fmt_distance(1.609_344, false, 1), "1.0 mi");
        assert_eq!(fmt_distance(0.0, true, 1), "0.0 km");
    }
}
