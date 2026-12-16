//! Broadcast alert outlines and nameplates on the interactive radar map.
mod labels;
pub(super) use labels::{index_labels, styled_banner};

use super::{Style, INK};
use chrono::{DateTime, Utc};
use egui::{pos2, vec2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use wxdata::overlay::{AlertInfo, FeatureKind, GeoFeature};
use wxdata::tz::Tz;

pub(super) const DASH: (f32, f32) = (12.0, 6.0);
pub(super) const DOT: (f32, f32) = (0.3, 4.9);
pub(super) const ADVISORY_WIDTH: f32 = 2.59;

#[derive(Clone, Copy)]
pub(super) enum Rim {
    Warning(f32),
    Watch(f32),
    Advisory(f32),
}

impl Rim {
    pub(super) fn new(kind: FeatureKind, scale: f32) -> Option<Self> {
        match kind {
            FeatureKind::Warning => Some(Self::Warning(scale)),
            FeatureKind::Watch | FeatureKind::WatchBox => Some(Self::Watch(scale)),
            FeatureKind::Advisory => Some(Self::Advisory(scale)),
            _ => None,
        }
    }

    // Run the pattern along the entire clipped path. Restarting it at each
    // source vertex would make detailed coastlines look like solid warnings.
    pub(super) fn paint_pattern(
        self,
        path: &[Pos2],
        casing: Option<Stroke>,
        stroke: Stroke,
        shapes: &mut Vec<Shape>,
    ) -> bool {
        for pen in casing.into_iter().chain([stroke]) {
            match self {
                Self::Warning(_) => return false,
                Self::Watch(scale) => {
                    Shape::dashed_line_many(path, pen, DASH.0 * scale, DASH.1 * scale, shapes)
                }
                Self::Advisory(scale) => shapes.extend(Shape::dotted_line(
                    path,
                    pen.color,
                    (DOT.0 + DOT.1) * scale,
                    pen.width * 0.5,
                )),
            }
        }
        true
    }
}

pub(super) fn expires(info: &AlertInfo) -> Option<DateTime<Utc>> {
    info.timing
        .as_ref()
        .and_then(|t| t.expires.or(t.ends))
        .or(info.expires)
}

fn deadline(info: &AlertInfo, (tz, reference): (Option<Tz>, DateTime<Utc>)) -> Option<String> {
    let time = expires(info)?;
    Some(if time >= reference + chrono::Duration::hours(24) {
        crate::timefmt::fmt_date_clock(time, tz)
    } else {
        crate::timefmt::fmt_clock(time, tz, false)
    })
}

fn title(f: &GeoFeature, style: Style, compact: bool) -> String {
    let mut text = f.title.to_ascii_uppercase();
    if style.emergency && !text.contains("EMERGENCY") {
        text = text.strip_suffix(" WARNING").unwrap_or(&text).to_owned() + " EMERGENCY";
    }
    if compact {
        text = text
            .replace("SEVERE THUNDERSTORM", "SEVERE T-STORM")
            .replace("WINTER WEATHER", "WINTER WX");
    }
    text
}

/// The nearest visible point on each side of the source perimeter. Computing
/// these along with the cached mesh keeps layout independent of vertex count.
#[derive(Clone, Copy)]
pub(super) struct Anchors {
    bounds: Rect,
    points: [Pos2; 4],
}

impl Anchors {
    pub(super) fn point(center: Pos2) -> Self {
        Self {
            bounds: Rect::from_two_pos(center, center),
            points: [center; 4],
        }
    }

    pub(super) fn center(self) -> Pos2 {
        self.bounds.center()
    }

    pub(super) fn perimeter(bounds: Rect, edges: impl Iterator<Item = [Pos2; 2]>) -> Self {
        let targets = [
            bounds.left_center(),
            bounds.right_center(),
            bounds.center_top(),
            bounds.center_bottom(),
        ];
        let mut points = [bounds.center(); 4];
        let mut best = [f32::INFINITY; 4];
        for [a, b] in edges {
            let v = b - a;
            let length_sq = v.length_sq().max(f32::EPSILON);
            for (i, target) in targets.iter().enumerate() {
                let point = a + v * ((*target - a).dot(v) / length_sq).clamp(0.0, 1.0);
                let distance = point.distance_sq(*target);
                if distance < best[i] {
                    points[i] = point;
                    best[i] = distance;
                }
            }
        }
        Self { bounds, points }
    }

    fn place(self, clip: Rect, size: egui::Vec2, taken: &[Rect]) -> Option<(Pos2, Rect)> {
        self.place_plate(clip, size, taken, false)
    }

    fn place_plate(
        self,
        clip: Rect,
        size: egui::Vec2,
        taken: &[Rect],
        tight: bool,
    ) -> Option<(Pos2, Rect)> {
        let clip = clip.shrink(5.0);
        if clip.width() < size.x || clip.height() < size.y {
            return None;
        }
        let gap = if tight {
            6.0
        } else if clip.width() < 550.0 || self.bounds.width() < 75.0 {
            16.0
        } else {
            38.0
        };
        let [left, right, top, bottom] = self.points;
        let mut sides = [(left, -1.0), (right, 1.0)];
        if self.center().x >= clip.center().x {
            sides.swap(0, 1);
        }
        let mut best = None;
        let mut score = f32::INFINITY;
        let mut consider = |anchor: Pos2, center: Pos2| {
            let rect = Rect::from_center_size(center, size);
            if !clip.contains_rect(rect) || taken.iter().any(|r| r.expand(4.0).intersects(rect)) {
                return;
            }
            let line = Rect::from_two_pos(anchor, rect.clamp(anchor));
            if taken.iter().any(|r| r.intersects(line)) {
                return;
            }
            let overlap = self.bounds.intersect(rect);
            let cost = if overlap.is_positive() {
                overlap.area()
            } else {
                0.0
            } + line.size().length();
            if cost < score {
                best = Some((anchor, rect));
                score = cost;
            }
        };
        for (anchor, sign) in sides {
            for dy in [0.0, -42.0, 42.0] {
                consider(anchor, anchor + vec2(sign * (gap + size.x * 0.5), dy));
            }
        }
        for (anchor, sign) in [(top, -1.0), (bottom, 1.0)] {
            let x = anchor
                .x
                .clamp(clip.left() + size.x * 0.5, clip.right() - size.x * 0.5);
            for dy in [gap + 6.0, gap + 42.0] {
                consider(anchor, pos2(x, anchor.y + sign * (dy + size.y * 0.5)));
            }
        }
        best
    }
}

/// Return whether the plate fit, so the overview can budget visible labels.
pub(super) fn banner(
    painter: &Painter,
    clip: Rect,
    anchors: Anchors,
    feature: &GeoFeature,
    style: Style,
    clock: (Option<Tz>, DateTime<Utc>),
    taken: &mut Vec<Rect>,
) -> bool {
    let color = style.color();
    let ink = if egui::Rgba::from(color).intensity() < 0.18 {
        Color32::WHITE
    } else {
        INK
    };
    let compact = clip.width() < 550.0;
    let name = painter.layout_no_wrap(
        title(feature, style, compact),
        FontId::proportional(if compact { 11.0 } else { 11.5 }),
        ink,
    );
    let mut badge = feature
        .alert
        .as_ref()
        .and_then(|a| deadline(a, clock))
        .map(|text| painter.layout_no_wrap(text, FontId::proportional(11.0), Color32::WHITE));
    let width = name.size().x + 20.0;
    if badge
        .as_ref()
        .is_some_and(|b| width + b.size().x + 28.0 > clip.width())
    {
        badge = None;
    }
    let size = vec2(
        width + badge.as_ref().map_or(0.0, |b| b.size().x + 18.0),
        26.0,
    );
    if let Some((anchor, rect)) = anchors.place(clip, size, taken) {
        let end = rect.shrink(6.0).clamp(anchor);
        let elbow = if anchor.x < rect.left() {
            end - vec2(18.0, 0.0)
        } else if anchor.x > rect.right() {
            end + vec2(18.0, 0.0)
        } else {
            end
        };
        for stroke in [Stroke::new(3.4, INK), Stroke::new(1.35, color)] {
            if elbow == end || anchor.y == end.y {
                painter.line_segment([anchor, end], stroke);
            } else {
                painter.add(Shape::line(vec![anchor, elbow, end], stroke));
            }
        }
        painter.circle(anchor, 3.0, color, Stroke::new(1.25, INK));
        painter.rect_filled(rect, 4.0, color);
        painter.rect_stroke(rect, 4.0, Stroke::new(1.5, INK), StrokeKind::Outside);
        painter.galley(
            pos2(rect.left() + 10.0, rect.center().y - name.size().y * 0.5),
            name,
            ink,
        );
        if let Some(time) = badge {
            let mut chip = rect.shrink(2.0);
            chip.min.x = chip.right() - time.size().x - 14.0;
            painter.rect_filled(chip, 3.0, Color32::from_rgb(12, 23, 38));
            painter.galley(chip.center() - time.size() * 0.5, time, Color32::WHITE);
        }
        taken.push(rect);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_uses_free_perimeter_space_around_the_storm_and_controls() {
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(375.0, 800.0));
        let storm = Rect::from_min_max(pos2(96., 288.), pos2(299., 493.));
        let corners = [
            storm.left_top(),
            storm.right_top(),
            storm.right_bottom(),
            storm.left_bottom(),
            storm.left_top(),
        ];
        let anchors = Anchors::perimeter(storm, corners.windows(2).map(|p| [p[0], p[1]]));
        let above = Rect::from_min_max(clip.min, pos2(375., 270.));
        let (anchor, plate) = anchors.place(clip, vec2(245., 26.), &[above]).unwrap();
        assert_eq!(anchor, storm.center_bottom());
        assert!(clip.contains_rect(plate) && !storm.intersects(plate));
        assert!(!plate.intersects(above));
        assert!(anchors.place(clip, vec2(410., 26.), &[]).is_none());
    }
}
