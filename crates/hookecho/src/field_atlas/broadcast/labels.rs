//! Alternative alert tags share the same cached perimeter anchors as Broadcast.
use super::{banner, expires, title, Anchors, Style, INK};
use crate::settings::AlertStyle;
use chrono::{DateTime, Duration, Utc};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
};
use egui_phosphor::regular as ph;
use wxdata::overlay::{FeatureKind, GeoFeature};
use wxdata::tz::Tz;

const PANEL: Color32 = Color32::from_rgb(12, 23, 39);
const BORDER: Color32 = Color32::from_rgb(65, 80, 101);

fn short_title(f: &GeoFeature, style: Style) -> String {
    if style.emergency {
        return title(f, style, true);
    }
    f.title
        .replace("Severe Thunderstorm", "Severe T-storm")
        .replace("Winter Weather", "Winter Wx")
}

fn remaining(duration: Duration) -> String {
    match duration.num_minutes() {
        _ if duration <= Duration::zero() => "Expired".into(),
        0 => "<1 min".into(),
        m if m < 60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{}h", m / 60),
        m => format!("{}h {}m", m / 60, m % 60),
    }
}

fn dial(painter: &Painter, center: Pos2, color: Color32, left: Duration) {
    let fraction = (left.num_seconds() as f32 / 3600.).clamp(0., 1.);
    painter.circle(center, 7.0, INK, Stroke::new(2.4, BORDER));
    let stroke = Stroke::new(2.4, color);
    if fraction == 1.0 {
        painter.circle_stroke(center, 7., stroke);
    } else if fraction > 0.0 {
        let steps = (fraction * 24.).ceil() as usize;
        let arc = (0..=steps)
            .map(|i| {
                let turn = fraction * i as f32 / steps as f32 - 0.25;
                center + Vec2::angled(turn * std::f32::consts::TAU) * 7.
            })
            .collect();
        painter.add(Shape::line(arc, stroke));
    }
}

fn symbol(painter: &Painter, kind: FeatureKind, center: Pos2, color: Color32) {
    let glyph = match kind {
        FeatureKind::Warning => ph::WARNING,
        FeatureKind::Watch | FeatureKind::WatchBox => ph::CLOCK,
        _ => ph::INFO,
    };
    painter.text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(16.),
        color,
    );
}

// Thread repeats the map pattern in the tag, so severity remains visible without color.
fn thread(painter: &Painter, kind: FeatureKind, center: Pos2, color: Color32) {
    for dy in [-6., 0., 6.] {
        let p = center + vec2(0., dy);
        if kind == FeatureKind::Advisory {
            painter.circle_filled(p, 1.6, color);
        } else {
            let d = vec2(
                4.,
                if kind == FeatureKind::Warning {
                    2.
                } else {
                    -2.
                },
            );
            painter.line_segment([p - d, p + d], Stroke::new(2., color));
        }
    }
}

fn free(rect: Rect, clip: Rect, taken: &[Rect]) -> bool {
    clip.contains_rect(rect) && !taken.iter().any(|r| r.expand(4.).intersects(rect))
}

fn pin(anchors: Anchors, clip: Rect, taken: &[Rect], side: f32) -> Option<Rect> {
    anchors
        .points
        .into_iter()
        .map(|p| Rect::from_center_size(p, Vec2::splat(side)))
        .find(|&r| free(r, clip.shrink(5.), taken))
}

#[allow(clippy::too_many_arguments)]
pub(in crate::field_atlas) fn styled_banner(
    painter: &Painter,
    clip: Rect,
    anchors: Anchors,
    feature: &GeoFeature,
    style: Style,
    clock: (Option<Tz>, DateTime<Utc>),
    taken: &mut Vec<Rect>,
    design: AlertStyle,
) -> bool {
    use AlertStyle::*;
    // Never replace an explicit emergency designation with just an icon or clock.
    if design == Broadcast || style.emergency {
        return banner(painter, clip, anchors, feature, style, clock, taken);
    }
    let color = style.color();
    if design == Corners {
        let Some(rect) = pin(anchors, clip, taken, 26.) else {
            return false;
        };
        let radius = if matches!(feature.kind, FeatureKind::Watch | FeatureKind::WatchBox) {
            13
        } else {
            7
        };
        let ink = if egui::Rgba::from(color).intensity() < 0.18 {
            Color32::WHITE
        } else {
            INK
        };
        painter.rect(
            rect,
            radius,
            color,
            Stroke::new(1.5, INK),
            StrokeKind::Outside,
        );
        symbol(painter, feature.kind, rect.center(), ink);
        taken.push(rect);
        return true;
    }
    let compact = clip.width() < 670. || clip.height() < 395.;
    let left = if design == Clock {
        feature
            .alert
            .as_ref()
            .and_then(expires)
            .map(|time| time - clock.1)
    } else {
        None
    };
    let mut name = match design {
        Chalk => title(feature, style, compact),
        Keyline | Halo if !compact => feature.title.clone(),
        _ => short_title(feature, style),
    };
    if let Some(duration) = left {
        name = if compact {
            remaining(duration)
        } else {
            format!("{}   {name}", remaining(duration))
        };
    }

    // Left padding, height, corner radius, border, and text color.
    let (inset, height, radius, edge, text_color) = match design {
        Inlay => (10., 23., 12, color, color),
        Veil => (10., 23., 5, BORDER, color),
        Thread => (18., 24., 4, BORDER, Color32::WHITE),
        Chalk => (10., 23., 4, BORDER, Color32::WHITE),
        Clock => (29., 28., 14, color, color),
        Spotlight => (28., 26., 6, BORDER, Color32::WHITE),
        Keyline | Halo => (28., 26., 6, color, Color32::WHITE),
        Index | Broadcast | Corners => return false, // handled separately
    };
    let font = FontId::proportional(if compact || design == Chalk {
        11.5
    } else {
        12.5
    });
    let text = painter.layout_no_wrap(name, font, text_color);
    let size = vec2(text.size().x + inset + 10., height);
    let tight = matches!(design, Inlay | Veil | Thread | Chalk | Clock);
    let Some((anchor, rect)) = anchors.place_plate(clip, size, taken, tight) else {
        return false;
    };
    let end = rect.shrink(4.).clamp(anchor);
    if !tight || end.distance(anchor) > 12. {
        let line = if design == Spotlight {
            Color32::WHITE
        } else {
            color
        };
        painter.line_segment([anchor, end], Stroke::new(3., INK));
        painter.line_segment([anchor, end], Stroke::new(1.3, line));
        painter.circle(anchor, 3., color, Stroke::new(1.2, INK));
    }
    painter.rect(
        rect,
        radius,
        PANEL,
        Stroke::new(1., edge),
        StrokeKind::Inside,
    );
    let icon = rect.left_center() + vec2(15., 0.);
    match (design, left) {
        (Clock, Some(duration)) => dial(painter, icon, color, duration),
        (Keyline | Halo | Spotlight | Clock, _) => symbol(painter, feature.kind, icon, color),
        (Thread, _) => thread(
            painter,
            feature.kind,
            rect.left_center() + vec2(8., 0.),
            color,
        ),
        (Chalk, _) => {
            painter.rect_filled(
                Rect::from_center_size(rect.left_center() + vec2(3., 0.), vec2(3.5, height - 4.)),
                2.,
                color,
            );
        }
        _ => {}
    }
    painter.galley(
        rect.left_center() + vec2(inset, -text.size().y * 0.5),
        text,
        text_color,
    );
    taken.push(rect);
    true
}

fn legend_position(clip: Rect, size: Vec2, taken: &[Rect]) -> Option<Rect> {
    // Try both sides above the toolbar first, then work upward past occupied areas.
    let area = clip.shrink(12.);
    if area.width() < size.x || area.height() < size.y {
        return None;
    }
    let bottom = (area.bottom() - 50. - size.y).max(area.top());
    for y in [
        bottom,
        area.top() + 82.,
        area.center().y - size.y * 0.5,
        area.bottom() - size.y,
        area.top(),
    ] {
        for x in [area.left(), area.right() - size.x] {
            let rect = Rect::from_min_size(pos2(x, y), size);
            if free(rect, area, taken) {
                return Some(rect);
            }
        }
    }
    None
}

/// Number only visible pins that have a corresponding row in the key. Dropping
/// the lowest-priority rows first keeps the two in sync in a crowded pane.
pub(in crate::field_atlas) fn index_labels<'a>(
    painter: &Painter,
    clip: Rect,
    entries: impl Iterator<Item = (&'a GeoFeature, Style, Anchors)>,
    taken: &mut Vec<Rect>,
) {
    let limit = if clip.width() < 670. || clip.height() < 395. {
        3
    } else {
        6
    };
    let mut labels = Vec::with_capacity(limit);
    let start = taken.len();
    let font = FontId::proportional(11.5);
    for (feature, style, anchors) in entries {
        let Some(rect) = pin(anchors, clip, taken, 23.) else {
            continue;
        };
        let name =
            painter.layout_no_wrap(short_title(feature, style), font.clone(), Color32::WHITE);
        if name.size().x + 49. > clip.width() - 24. {
            continue;
        }
        taken.push(rect);
        labels.push((name, style.color()));
        if labels.len() == limit {
            break;
        }
    }
    while !labels.is_empty() {
        let width = labels
            .iter()
            .map(|(name, _)| name.size().x)
            .fold(0_f32, f32::max);
        let size = vec2(width + 49., labels.len() as f32 * 26. + 12.);
        let Some(key) = legend_position(clip, size, taken) else {
            labels.pop();
            taken.pop();
            continue;
        };
        painter.rect(key, 9., PANEL, Stroke::new(1., BORDER), StrokeKind::Inside);
        for (i, (name, color)) in labels.into_iter().enumerate() {
            let point = taken[start + i].center();
            let row = key.min + vec2(19., 19. + i as f32 * 26.);
            for (center, radius, ink) in [(point, 11.5, Color32::WHITE), (row, 8.6, color)] {
                painter.circle(center, radius, INK, Stroke::new(1.75, color));
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    i + 1,
                    FontId::proportional(11.),
                    ink,
                );
            }
            painter.galley(row + vec2(16., -name.size().y * 0.5), name, Color32::WHITE);
        }
        taken.push(key);
        break;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning() -> GeoFeature {
        GeoFeature {
            kind: FeatureKind::Warning,
            title: "Tornado Warning".into(),
            rings: vec![],
            fill: [0; 4],
            stroke: [255; 4],
            detail: String::new(),
            alert: None,
        }
    }

    fn painted_text(output: &egui::FullOutput) -> Vec<&str> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn compact_tags_leave_room_for_radar_and_never_replace_emergency_text_with_a_symbol() {
        use AlertStyle::*;
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(375., 700.));
        let feature = warning();
        let mut style = crate::field_atlas::style(&feature).unwrap();
        for design in [
            Keyline, Broadcast, Inlay, Thread, Clock, Corners, Spotlight, Chalk, Veil, Halo,
        ] {
            let _ = ctx.run_ui(Default::default(), |ui| {
                let mut taken = Vec::new();
                assert!(styled_banner(
                    ui.painter(),
                    clip,
                    Anchors::point(clip.center()),
                    &feature,
                    style,
                    (None, Utc::now()),
                    &mut taken,
                    design
                ));
                assert!(clip.contains_rect(taken[0]));
                if design == Corners {
                    assert_eq!(taken[0].size(), Vec2::splat(26.));
                }
            });
        }
        style.emergency = true;
        let output = ctx.run_ui(Default::default(), |ui| {
            assert!(styled_banner(
                ui.painter(),
                clip,
                Anchors::point(clip.center()),
                &feature,
                style,
                (None, Utc::now()),
                &mut vec![],
                Corners
            ));
        });
        assert_eq!(painted_text(&output), ["TORNADO EMERGENCY"]);
    }

    #[test]
    fn clock_uses_the_frame_time_and_falls_back_to_the_name_without_an_expiry() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(365., 650.));
        let now = DateTime::from_timestamp(1_600_000_000, 0).unwrap();
        let mut feature = warning();
        feature.alert = Some(
            serde_json::from_value(serde_json::json!({
                "id":"sample", "event": feature.title, "headline":"Test", "area":"Test",
                "description":"", "instruction":""
            }))
            .unwrap(),
        );
        for (seconds, expected) in [
            (Some(5400), "1h 30m"),
            (Some(900), "15 min"),
            (Some(50), "<1 min"),
            (Some(-5), "Expired"),
            (None, "Tornado Warning"),
        ] {
            feature.alert.as_mut().unwrap().expires = seconds.map(|s| now + Duration::seconds(s));
            let output = ctx.run_ui(Default::default(), |ui| {
                assert!(styled_banner(
                    ui.painter(),
                    clip,
                    Anchors::point(clip.center()),
                    &feature,
                    crate::field_atlas::style(&feature).unwrap(),
                    (None, now),
                    &mut vec![],
                    AlertStyle::Clock
                ));
            });
            assert!(painted_text(&output).contains(&expected));
        }
    }

    #[test]
    fn index_labels_skip_occupied_pins_and_keep_their_numbers_in_sync() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(365., 650.));
        let feature = warning();
        let style = crate::field_atlas::style(&feature).unwrap();
        let output = ctx.run_ui(Default::default(), |ui| {
            let mut taken = vec![Rect::from_center_size(pos2(100., 250.), vec2(40., 40.))];
            let entries = [100., 160., 210.]
                .into_iter()
                .map(|x| (&feature, style, Anchors::point(pos2(x, 250.))));
            index_labels(ui.painter(), clip, entries, &mut taken);
            assert_eq!(taken.len(), 4);
            assert_eq!(taken[1].center(), pos2(160., 250.));
            for (i, rect) in taken.iter().enumerate() {
                assert!(free(*rect, clip, &taken[..i]));
            }
        });
        assert_eq!(
            painted_text(&output),
            ["1", "1", "Tornado Warning", "2", "2", "Tornado Warning"]
        );
    }

    #[test]
    fn index_does_not_leave_orphan_numbers_when_the_key_cannot_fit() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(365., 60.));
        let feature = warning();
        let style = crate::field_atlas::style(&feature).unwrap();
        let output = ctx.run_ui(Default::default(), |ui| {
            let mut taken = Vec::new();
            let entries = std::iter::once((&feature, style, Anchors::point(clip.center())));
            index_labels(ui.painter(), clip, entries, &mut taken);
            assert!(taken.is_empty());
        });
        assert!(painted_text(&output).is_empty());
    }
}
