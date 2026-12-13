//! Live warning projections use the bulletin clock, independent of radar loop playback.
use super::{
    Camera, DateTime, Duration, FeatureKind, GeoFeature, Motion, PaneOverlay, Utc, estimate,
    motion_clock, warning_motion,
};
use crate::render::mercator::{lonlat_to_world, world_to_lonlat};
use crate::settings::Settings;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

const INK: Color32 = Color32::from_rgb(9, 22, 34);
const CYAN: Color32 = Color32::from_rgb(139, 231, 255);
const ICE: Color32 = Color32::from_rgb(214, 250, 255);

/// Select once per overlay revision, including updates that withdraw the motion report.
/// A multipart polygon shares a single bulletin.
pub(in crate::app) fn latest_warnings(features: &[GeoFeature]) -> Vec<usize> {
    let mut latest = std::collections::BTreeMap::new();
    for (i, feature) in features.iter().enumerate() {
        let Some(alert) = &feature.alert else {
            continue;
        };
        if feature.kind != FeatureKind::Warning
            || !matches!(
                alert.event.as_str(),
                "Tornado Warning" | "Tornado Emergency" | "Severe Thunderstorm Warning"
            )
        {
            continue;
        }
        let entry = latest
            .entry(alert.event_key())
            .or_insert((alert.sent_at, i));
        if alert.sent_at > entry.0 {
            *entry = (alert.sent_at, i);
        }
    }
    latest.into_values().map(|(_, i)| i).collect()
}

fn projection(feature: &GeoFeature, now: DateTime<Utc>, minutes: u16) -> Option<Motion<'_>> {
    let alert = feature.alert.as_ref()?;
    if minutes == 0
        || alert.sent_at.is_some_and(|sent| sent > now)
        || !(0.0..=360.0).contains(&alert.motion.as_ref()?.deg)
    {
        return None;
    }
    let mut motion = warning_motion(feature)?;
    let (at, _) = motion_clock(motion, Some(now)).ok()?;
    let end = motion
        .expires?
        .min(at + Duration::minutes(i64::from(minutes)));
    if now >= end {
        return None;
    }
    motion.expires = Some(end);
    Some(motion)
}

// End the line at expiry without rounding it up to the next labeled interval.
fn stops(
    origin: [f64; 2],
    motion: Motion<'_>,
) -> impl Iterator<Item = ([f64; 2], Option<&'static str>)> {
    let span = motion
        .expires
        .zip(motion.at)
        .map_or(Duration::zero(), |(end, at)| end - at);
    [(15, "+15"), (30, "+30"), (45, "+45")]
        .into_iter()
        .take_while(move |&(m, _)| Duration::minutes(m - 15) < span)
        .map(move |(m, label)| {
            let dt = Duration::minutes(m);
            let hours = dt.min(span).num_milliseconds() as f64 / 3_600_000.0;
            let km = hours * f64::from(motion.speed) * 1.852;
            (
                crate::geo::destination_point(origin, f64::from(motion.direction), km),
                (dt <= span).then_some(label),
            )
        })
}

#[derive(Default)]
pub(in crate::app) struct Tracks {
    pub(in crate::app) etas: Vec<(f64, usize, usize)>,
    occupied: Vec<Rect>,
    labels: Vec<(Pos2, &'static str)>,
}

pub(in crate::app) fn paint(
    painter: &Painter,
    rect: Rect,
    camera: &Camera,
    overlay: &PaneOverlay,
    settings: &Settings,
    now: DateTime<Utc>,
) -> Tracks {
    let mut etas = Vec::new();
    let mut occupied = Vec::new();
    let mut labels = Vec::new();
    let vp = (rect.width(), rect.height());
    let center_lon = world_to_lonlat(camera.center.0, camera.center.1).0;
    let world = |[lon, lat]: [f64; 2]| {
        lonlat_to_world(wxdata::overlay::longitude_near(lon, center_lon), lat)
    };
    let screen = |(x, y)| rect.min + vec2(x, y);
    let visible = |w| {
        camera
            .point_visible(w, vp)
            .then(|| screen(camera.world_to_screen(w, vp)))
            .filter(|p| rect.contains(*p))
    };
    for &fi in &overlay.track_indices {
        let Some(motion) = projection(&overlay.alerts[fi], now, settings.warning_horizon()) else {
            continue;
        };
        for (mi, marker) in settings.markers.iter().enumerate() {
            if let Ok((_, remaining)) = estimate(motion, Some(now), [marker.lon, marker.lat]) {
                etas.push((remaining as f64, mi, fi));
            }
        }
        // Multiple points describe simultaneous origins along a line, not a history.
        for &origin in motion.origins {
            if !(-180.0..=180.0).contains(&origin[0]) || !(-85.0..=85.0).contains(&origin[1]) {
                continue;
            }
            let start = world(origin);
            let mut prev = start;
            let mut dots = [None; 3];
            for (index, (point, label)) in stops(origin, motion).enumerate() {
                let next = world(point);
                if let Some(segment) = camera
                    .project_segment(prev, next, vp)
                    .and_then(|(a, b)| crate::field_atlas::clip_segment(screen(a), screen(b), rect))
                    .filter(|[a, b]| a.is_finite() && b.is_finite() && a.distance_sq(*b) > 0.01)
                {
                    painter.line_segment(segment, Stroke::new(5.0, INK));
                    painter.extend(Shape::dashed_line(
                        &segment,
                        Stroke::new(2.65, CYAN),
                        6.0,
                        5.0,
                    ));
                }
                dots[index] = visible(next).zip(label);
                prev = next;
            }
            let anchor = visible(start);
            if let Some(p) = anchor {
                painter.circle_filled(p, 11.5, INK);
                painter.circle_stroke(p, 9.4, Stroke::new(2.7, ICE));
                painter.circle_filled(p, 4.2, CYAN);
                occupied.push(Rect::from_center_size(p, vec2(26.0, 26.0)));
            }
            // On a regional map retain the furthest readable mark first.
            let mut last: Option<Pos2> = None;
            for (p, label) in dots.into_iter().rev().flatten() {
                if anchor.is_some_and(|a| a.distance(p) < 18.0)
                    || last.is_some_and(|a| a.distance(p) < 13.0)
                {
                    continue;
                }
                painter.circle(p, 5.7, ICE, Stroke::new(2.6, INK));
                painter.circle_filled(p, 2.4, Color32::from_rgb(28, 142, 166));
                occupied.push(Rect::from_center_size(p, vec2(16.0, 16.0)));
                labels.push((p, label));
                last = Some(p);
            }
        }
    }
    Tracks {
        etas,
        occupied,
        labels,
    }
}

impl Tracks {
    pub(in crate::app) fn paint_labels(&self, painter: &Painter, rect: Rect, mut taken: Vec<Rect>) {
        for &(p, label) in &self.labels {
            let Some(tag) = [vec2(0., 22.), vec2(29., 0.), vec2(-29., 0.), vec2(0., -22.)]
                .into_iter()
                .map(|offset| Rect::from_center_size(p + offset, vec2(36., 20.)))
                .find(|tag| {
                    rect.contains_rect(*tag)
                        && !self.occupied.iter().any(|b| b.intersects(*tag))
                        && !taken.iter().any(|b| b.expand(2.).intersects(*tag))
                })
            else {
                continue;
            };
            painter.rect(
                tag,
                6,
                INK,
                Stroke::new(1., Color32::from_rgb(110, 167, 185)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                tag.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(12.),
                ICE,
            );
            taken.push(tag);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{DisplayedOverlayFrame, PaneOverlayKey};
    use crate::geo::great_circle;

    fn warning() -> (GeoFeature, DateTime<Utc>) {
        let json = serde_json::json!({"type":"FeatureCollection", "features":[{
            "type":"Feature", "geometry":{"type":"Polygon","coordinates":[[[-99,34],[-97,34],[-97,36],[-99,34]]]},
            "properties":{
                "id":"fixture", "event":"Severe Thunderstorm Warning",
                "sent":"2026-05-01T12:00:00Z","expires":"2026-05-01T13:00:00Z",
                "parameters":{"eventMotionDescription":["2026-05-01T12:00:00Z...storm...270DEG...40KT...3500,9800"]}
            }
        }]});
        let feature = wxdata::alerts::parse_alerts(&json.to_string())
            .unwrap()
            .remove(0);
        let at = feature.alert.as_ref().unwrap().sent_at.unwrap();
        (feature, at)
    }

    #[test]
    fn lead_times_start_at_observation_and_stop_at_expiry() {
        let (mut f, at) = warning();
        let now = at + Duration::minutes(7);
        let marks = |f: &GeoFeature, minutes| {
            let motion = projection(f, now, minutes).unwrap();
            stops(motion.origins[0], motion).collect::<Vec<_>>()
        };
        let points = marks(&f, Settings::default().warning_horizon());
        assert_eq!(
            points.iter().filter_map(|p| p.1).collect::<Vec<_>>(),
            ["+15", "+30", "+45"]
        );
        let (km, bearing) = great_circle([-98., 35.], points[2].0);
        assert!((km - 55.56).abs() < 0.01 && (bearing - 90.).abs() < 0.01);
        assert_eq!(marks(&f, 15), points[..1]);
        assert_eq!(marks(&f, 30), points[..2]);
        f.alert.as_mut().unwrap().expires = Some(at + Duration::minutes(22));
        let partial = marks(&f, 45);
        assert_eq!(partial.len(), 2);
        assert_eq!(partial[0], points[0]);
        assert_eq!(partial[1].1, None);
        assert!((great_circle([-98., 35.], partial[1].0).0 - 40. * 1.852 * 22. / 60.).abs() < 0.01);
    }

    #[test]
    fn suppress_invalid_motion_and_superseded_or_unrelated_bulletins() {
        let (f, at) = warning();
        assert!(projection(&f, at, 0).is_none());
        assert!(projection(&f, at + Duration::minutes(16), 45).is_none());
        let mut newer = f.clone();
        let alert = newer.alert.as_mut().unwrap();
        alert.sent_at = Some(at + Duration::minutes(1));
        alert.motion = None;
        assert!(projection(&newer, at + Duration::minutes(2), 45).is_none());
        let mut flood = f.clone();
        flood.alert.as_mut().unwrap().event = "Flash Flood Warning".into();
        assert_eq!(latest_warnings(&[f.clone(), f.clone(), newer, flood]), [2]);
        for (observed, speed, end) in [
            (None, 40., 60),
            (Some(at + Duration::minutes(1)), 40., 60),
            (Some(at), 0., 60),
            (Some(at), f32::NAN, 60),
            (Some(at), 40., 0),
        ] {
            let mut bad = f.clone();
            let alert = bad.alert.as_mut().unwrap();
            alert.expires = Some(at + Duration::minutes(end));
            let m = alert.motion.as_mut().unwrap();
            m.observed_at = observed;
            m.kt = speed;
            assert!(projection(&bad, at, 45).is_none());
        }
    }

    #[test]
    fn rendered_time_labels_follow_the_selected_horizon_and_clear_when_disabled() {
        let (f, at) = warning();
        let overlay = PaneOverlay {
            key: PaneOverlayKey {
                shared_generation: 1,
                archive_generation: 0,
                frame: DisplayedOverlayFrame::Live,
                live_minute: 0,
            },
            revision: 1,
            alerts: vec![f],
            track_indices: vec![0],
        };
        let ctx = egui::Context::default();
        for (minutes, expected) in [
            (45, vec!["+15", "+30", "+45"]),
            (30, vec!["+15", "+30"]),
            (15, vec!["+15"]),
            (0, vec![]),
        ] {
            let settings = Settings {
                warning_track_minutes: minutes,
                ..Default::default()
            };
            let camera = Camera::at_lonlat(-97.7, 35., 9.);
            let output = ctx.run_ui(Default::default(), |ui| {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(800., 500.));
                let tracks = paint(ui.painter(), rect, &camera, &overlay, &settings, at);
                // Simulate a warning title right over the preferred +45 position.
                let taken = tracks
                    .labels
                    .first()
                    .map(|(p, _)| Rect::from_center_size(*p + vec2(0., 22.), vec2(110., 24.)))
                    .into_iter()
                    .collect();
                tracks.paint_labels(ui.painter(), rect, taken);
            });
            let mut labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect();
            labels.sort();
            assert_eq!(labels, expected);
        }
    }
}
