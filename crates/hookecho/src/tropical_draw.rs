//! Forecast centers and intensity over the NHC cone. Field Atlas paints the
//! polygon. Labels use the projected spacing so they also work in tilted views.
use crate::{
    field_atlas::{self, clip_segment, INK, TROPICAL},
    render::mercator::{lonlat_to_world, Camera},
    settings::PriorityRules,
};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
};
use wxdata::tropical::{saffir_simpson, TrackPoint, TropicalData, TropicalStorm};

const NAVY: Color32 = Color32::from_rgb(12, 26, 44);
const LIGHT: Color32 = Color32::from_rgb(218, 237, 253);

pub fn draw(
    painter: &Painter,
    data: &TropicalData,
    clip: Rect,
    cam: Camera,
    units: &PriorityRules,
    occupied: &mut Vec<Rect>,
    hover: Option<Pos2>,
) {
    let vp = (clip.width(), clip.height());
    let project = |lon, lat| {
        let (x, y) = cam.world_to_screen(lonlat_to_world(lon, lat), vp);
        clip.min + vec2(x, y)
    };
    for feature in data.wind_radii.iter().chain(data.surge.iter()) {
        let style = field_atlas::Style {
            rgb: [feature.stroke[0], feature.stroke[1], feature.stroke[2]],
            fill: 0,
            dash: None,
            emergency: false,
            hazard: false,
            mesoscale: false,
        };
        for ring in &feature.rings {
            if ring.len() < 3 {
                continue;
            }
            let mut pts: Vec<_> = ring.iter().map(|p| project(p[0], p[1])).collect();
            pts.push(pts[0]);
            field_atlas::boundary(painter, &pts, clip, style, 1.0);
        }
    }

    // The pane supplies its toolbar, legend, and other UI bounds in occupied.
    let safe = clip.shrink(8.);
    for storm in &data.storms {
        let center = project(storm.lon, storm.lat);
        let mut points: Vec<_> = forecasts(&storm.points)
            .into_iter()
            .map(|p| (p, project(p.lon, p.lat)))
            .collect();
        let mut segments = Vec::with_capacity(points.len());
        let mut previous = (storm.lon, storm.lat);
        for &(p, _) in &points {
            let (lon, lat) = previous;
            previous = (p.lon, p.lat);
            // Never join across the wrap boundary of a flat map.
            if !cam.globe && (p.lon - lon).abs() > 180. {
                continue;
            }
            if let Some((a, b)) =
                cam.project_segment(lonlat_to_world(lon, lat), lonlat_to_world(p.lon, p.lat), vp)
            {
                if let Some(line) =
                    clip_segment(clip.min + vec2(a.0, a.1), clip.min + vec2(b.0, b.1), clip)
                {
                    segments.push(line);
                }
            }
        }
        track(painter, &segments);
        let mut layout = Layout {
            safe,
            occupied,
            segments: &segments,
        };
        let visible = clip.expand(12.);
        if visible.contains(center) {
            layout
                .occupied
                .push(Rect::from_center_size(center, Vec2::splat(40.)));
        }
        points.retain(|&(_, at)| visible.contains(at) && at.distance(center) > 18.);
        for &(_, at) in &points {
            layout
                .occupied
                .push(Rect::from_center_size(at, Vec2::splat(18.)));
        }
        if visible.contains(center) {
            current(painter, storm, center, units, &mut layout);
        }

        // Prioritize hover, strengthening peaks, then day and half-day leads.
        let focus = hover.and_then(|h| {
            points
                .iter()
                .filter(|(_, at)| h.distance(*at) < 15.)
                .min_by(|(_, a), (_, b)| a.distance_sq(h).total_cmp(&b.distance_sq(h)))
                .map(|(_, at)| *at)
        });
        let peak = points
            .iter()
            .filter(|(p, _)| p.kt.is_finite() && p.kt > storm.intensity_kt)
            .max_by(|(a, _), (b, _)| a.kt.total_cmp(&b.kt))
            .map(|(_, at)| *at);
        points.sort_by_key(|(p, at)| (Some(*at) != focus, Some(*at) != peak, priority(p.tau)));
        let mut marked = Vec::new();
        for (p, at) in points {
            if marked.iter().any(|&other| at.distance(other) < 16.) {
                continue;
            }
            let focused = focus == Some(at);
            let (category, color) = intensity(p.kt);
            let key = focused || peak == Some(at) || priority(p.tau) < 2;
            let labelled = (key || marked.iter().all(|&pt| at.distance(pt) > 55.))
                && forecast(painter, p, at, units, focused, &mut layout);
            marked.push(at);
            let r = if labelled { 6. } else { 3.5 };
            if focused {
                painter.circle_stroke(at, r + 5., Stroke::new(2., color));
            }
            painter.circle_filled(at, r + 3., INK);
            painter.circle(at, r, color, Stroke::new(1.6, Color32::WHITE));
            if !category.is_empty() && labelled {
                painter.circle_filled(at, 2., NAVY);
            }
        }
        if visible.contains(center) {
            let (_, color) = intensity(storm.intensity_kt);
            painter.circle_filled(center, 20., Color32::from_black_alpha(125));
            painter.circle(center, 17., NAVY, Stroke::new(2., color));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                egui_phosphor::regular::HURRICANE,
                FontId::proportional(27.),
                color,
            );
        }
    }
}

/// Frame the selected track only on an explicit “Show on map”. Fit projected
/// centers so a tilted map keeps its orientation and the same labels in view.
pub(crate) fn frame_track(cam: &mut Camera, storm: &TropicalStorm, vp: (f32, f32)) {
    let eye = lonlat_to_world(storm.lon, storm.lat);
    cam.center = eye;
    cam.zoom = 5.;
    let mut centers = vec![eye];
    let (mut west, mut north) = eye;
    let (mut east, mut south) = eye;
    for p in storm.points.iter().filter(|p| is_forecast(p)) {
        let lon = if cam.globe {
            wxdata::overlay::longitude_near(p.lon, storm.lon)
        } else if (p.lon - storm.lon).abs() > 180. {
            // Match the flat track's break at the date line.
            continue;
        } else {
            p.lon
        };
        let (x, y) = lonlat_to_world(lon, p.lat);
        centers.push((x, y));
        west = west.min(x);
        east = east.max(x);
        north = north.min(y);
        south = south.max(y);
    }
    if west == east && north == south {
        return;
    }
    cam.center = (((west + east) * 0.5).rem_euclid(1.), (north + south) * 0.5);
    // Leave space for the eye, the cone cap, and the phone's multi-row dock.
    let vertical = if vp.0 < 630. { 0.22 } else { 0.16 };
    let safe = Rect::from_min_size(Pos2::ZERO, vec2(vp.0, vp.1))
        .shrink2(vec2(vp.0 * 0.16, vp.1 * vertical));
    let (mut low, mut high) = (cam.min_zoom(vp).max(2.), 8.);
    for _ in 0..12 {
        cam.zoom = (low + high) * 0.5;
        if centers.iter().all(|&world| {
            let (x, y) = cam.world_to_screen(world, vp);
            safe.contains(pos2(x, y))
        }) {
            low = cam.zoom;
        } else {
            high = cam.zoom;
        }
    }
    cam.zoom = low;
}

fn is_forecast(p: &TrackPoint) -> bool {
    p.tau.is_none_or(|h| h.is_finite() && h > 0.)
        && (-180.0..=180.0).contains(&p.lon)
        && (-90.0..=90.0).contains(&p.lat)
}

fn forecasts(points: &[TrackPoint]) -> Vec<&TrackPoint> {
    let mut result: Vec<_> = points.iter().filter(|p| is_forecast(p)).collect();
    // Some feeds only provide valid-time strings. Preserve their original order.
    if result.iter().all(|p| p.tau.is_some()) {
        result.sort_by(|a, b| {
            a.tau
                .partial_cmp(&b.tau)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    result
}

fn priority(tau: Option<f32>) -> u8 {
    match tau {
        Some(h) if h % 24. == 0. => 0,
        Some(h) if h % 12. == 0. => 1,
        _ => 2,
    }
}

fn intensity(kt: f32) -> (&'static str, Color32) {
    if !kt.is_finite() || kt <= 0. {
        return ("", LIGHT);
    }
    let (cat, [r, g, b]) = saffir_simpson(kt);
    // Lighten the original intensity swatches for dark text.
    let lift = |x: u8| x.saturating_add((255 - x) / 4);
    (cat, Color32::from_rgb(lift(r), lift(g), lift(b)))
}

fn track(painter: &Painter, segments: &[[Pos2; 2]]) {
    for (width, color) in [(6., INK), (2.6, TROPICAL)] {
        for &line in segments {
            painter.line_segment(line, Stroke::new(width, color));
        }
    }
    for &[a, b] in segments {
        if a.distance(b) < 62. {
            continue;
        }
        let mid = a.lerp(b, 0.5);
        let dir = (b - a).normalized();
        let wing = dir.rot90() * 5.;
        let base = mid - dir * 4.;
        painter.add(Shape::convex_polygon(
            vec![base - wing, mid + dir * 7., base + wing],
            Color32::WHITE,
            Stroke::new(1.4, INK),
        ));
    }
}

struct Layout<'a> {
    safe: Rect,
    occupied: &'a mut Vec<Rect>,
    segments: &'a [[Pos2; 2]],
}

impl Layout<'_> {
    /// Try both sides before moving the label up or down. Reject placements over
    /// the track itself as well as markers, other labels, and reserved controls.
    fn place(&mut self, at: Pos2, size: Vec2, gap: f32, left: bool) -> Option<Rect> {
        let dx = if left { -1. } else { 1. };
        let offset = size.x * 0.5 + gap;
        for delta in [
            vec2(dx * offset, 0.),
            vec2(-dx * offset, 0.),
            vec2(dx * offset, -size.y),
            vec2(-dx * offset, -size.y),
            vec2(dx * offset, size.y),
            vec2(-dx * offset, size.y),
            vec2(0., -gap - size.y * 0.5),
            vec2(0., gap + size.y * 0.5),
            // Compact screens can have the eye and several fixes within one
            // label width. Try a longer vertical leader before dropping a fix.
            vec2(0., -gap - size.y * 2.5),
            vec2(0., gap + size.y * 2.5),
        ] {
            let mut rect = Rect::from_center_size(at + delta, size);
            if delta.x == 0. {
                // A vertical leader can end off-center when the eye is near an edge.
                let shift = (self.safe.left() - rect.left()).max(0.)
                    + (self.safe.right() - rect.right()).min(0.);
                rect = rect.translate(vec2(shift, 0.));
            }
            if self.safe.contains_rect(rect)
                && !self.occupied.iter().any(|r| r.intersects(rect.expand(4.)))
                && !self
                    .segments
                    .iter()
                    .any(|&[a, b]| clip_segment(a, b, rect.expand(7.)).is_some())
            {
                self.occupied.push(rect);
                return Some(rect);
            }
        }
        None
    }
}

fn card(painter: &Painter, at: Pos2, rect: Rect, color: Color32) {
    let line = [at, rect.clamp(at)];
    painter.line_segment(line, Stroke::new(3., INK));
    painter.line_segment(line, Stroke::new(1.3, color));
    painter.rect_filled(
        rect.translate(vec2(0., 2.)).expand(1.),
        8.,
        Color32::from_black_alpha(95),
    );
    painter.rect_filled(rect, 7., NAVY);
    painter.rect_stroke(
        rect,
        7.,
        Stroke::new(1., color.gamma_multiply(0.65)),
        StrokeKind::Inside,
    );
}

fn badge(painter: &Painter, center: Pos2, cat: &str, color: Color32) {
    if cat.is_empty() {
        return;
    }
    let rect = Rect::from_center_size(center, vec2(46., 20.));
    painter.rect_filled(rect, 4., color);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        cat,
        FontId::proportional(12.),
        INK,
    );
}

fn current(
    painter: &Painter,
    storm: &TropicalStorm,
    at: Pos2,
    units: &PriorityRules,
    layout: &mut Layout<'_>,
) {
    let (cat, color) = intensity(storm.intensity_kt);
    let mut details = if cat.is_empty() {
        String::new()
    } else {
        units.format_track_speed(storm.intensity_kt)
    };
    if let Some(mb) = storm.pressure_mb {
        if !details.is_empty() {
            details.push_str("   ·   ");
        }
        details.push_str(&format!("{mb:.0} mb"));
    }
    let title = painter.layout_no_wrap(
        storm.name.clone(),
        FontId::proportional(16.),
        Color32::WHITE,
    );
    let info = painter.layout_no_wrap(details, FontId::proportional(13.), LIGHT);
    let size = vec2(
        (title.size().x + 62.).max(info.size().x) + 24.,
        if info.is_empty() { 38. } else { 59. },
    );
    let wide = layout.safe.width() > 650.;
    let Some(rect) = layout
        .place(at, size, if wide { 166. } else { 105. }, true)
        .or_else(|| layout.place(at, size, 62., true))
        .or_else(|| layout.place(at, size, 28., true))
    else {
        return;
    };
    card(painter, at, rect, color);
    badge(painter, rect.right_top() + vec2(-34., 19.), cat, color);
    painter.galley(
        rect.min + vec2(12., 19. - title.size().y * 0.5),
        title,
        Color32::WHITE,
    );
    painter.galley(rect.min + vec2(12., 41. - info.size().y * 0.5), info, LIGHT);
}

fn forecast(
    painter: &Painter,
    point: &TrackPoint,
    at: Pos2,
    units: &PriorityRules,
    focused: bool,
    layout: &mut Layout<'_>,
) -> bool {
    let (cat, color) = intensity(point.kt);
    let mut when = point.label.trim().to_owned();
    if let Some(h) = point.tau.filter(|h| h.is_finite() && *h > 0.) {
        let lead = format!("+{h} h");
        if focused && !when.is_empty() && !when.starts_with('+') {
            when = format!("{when}  ·  {lead}");
        } else {
            when = lead;
        }
    }
    let mut wind = if cat.is_empty() {
        String::new()
    } else {
        units.format_track_speed(point.kt)
    };
    if focused {
        if !wind.is_empty() && units.track_speed_unit != 2 {
            wind.push_str(&format!("  ·  {:.0} kt", point.kt));
        }
        if let Some(mb) = point.mb {
            if !wind.is_empty() {
                wind.push_str("  ·  ");
            }
            wind.push_str(&format!("{mb:.0} mb"));
        }
    }
    if when.is_empty() && wind.is_empty() {
        return false;
    }
    let time = painter.layout_no_wrap(when, FontId::proportional(13.), Color32::WHITE);
    let speed = painter.layout_no_wrap(wind, FontId::proportional(12.), LIGHT);
    let badge_width = if cat.is_empty() { 0. } else { 53. };
    let base = badge_width
        + if time.is_empty() {
            0.
        } else {
            time.size().x.max(38.) + 12.
        }
        + 5.;
    let width = base
        + if speed.is_empty() {
            0.
        } else {
            speed.size().x + 12.
        };
    let gap = if layout.safe.width() > 650. {
        79. + point.tau.unwrap_or(0.).min(48.)
    } else {
        21.
    };
    let mut full = layout.place(at, vec2(width, 30.), gap, false);
    if full.is_none() {
        // A diagonal track can graze the corner of a close phone label even
        // when there is ample horizontal space just beyond it.
        let alternate = if gap > 21. { 21. } else { 42. };
        full = layout.place(at, vec2(width, 30.), alternate, false);
    }
    let rect = if let Some(rect) = full {
        rect
    } else if focused {
        // Extra detail should never displace the regular label.
        return forecast(painter, point, at, units, false, layout);
    } else if !time.is_empty() && !cat.is_empty() {
        // Keep the hour and intensity on narrow panes, even when the wind will not fit.
        let Some(rect) = layout.place(at, vec2(base, 30.), 16., false) else {
            return false;
        };
        rect
    } else {
        return false;
    };
    card(painter, at, rect, color);
    let y = rect.center().y;
    badge(painter, pos2(rect.left() + 28., y), cat, color);
    painter.galley(
        pos2(rect.left() + badge_width + 7., y - time.size().y * 0.5),
        time,
        Color32::WHITE,
    );
    if full.is_some() {
        painter.galley(
            pos2(
                rect.right() - 11. - speed.size().x,
                y - speed.size().y * 0.5,
            ),
            speed,
            LIGHT,
        );
    }
    true
}

#[cfg(test)]
mod tests;
