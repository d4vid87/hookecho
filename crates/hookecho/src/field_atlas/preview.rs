//! Miniature alert swatches. Use the map pens at a fixed strength so even a
//! fully transparent map still has an identifiable set of choices.
use super::{alert_fill, cased_strokes, contour_paths, AlertStyle, Rim, INK};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect, Shape, Stroke};
use egui_phosphor::regular as ph;

pub(crate) fn alert_preview(painter: &Painter, rect: Rect, design: AlertStyle) {
    use AlertStyle::*;
    let at = |x: f32, y: f32| rect.min + rect.size() * vec2(x, y);
    let dark = Color32::from_rgb(11, 22, 35);
    let coral = Color32::from_rgb(255, 123, 103);
    let lilac = Color32::from_rgb(233, 157, 254);
    let road = Stroke::new(0.8, Color32::from_rgb(51, 74, 96));
    painter.rect_filled(rect, 5, dark);
    for x in [0.16, 0.54, 0.82] {
        painter.line_segment([at(x, 0.), at(x + 0.05, 1.)], road);
    }
    painter.add(Shape::line(
        vec![at(0., 0.72), at(0.4, 0.56), at(0.71, 0.6), at(1., 0.31)],
        Stroke::new(1.25, Color32::from_rgb(75, 101, 127)),
    ));
    if design == Spotlight {
        painter.rect_filled(rect, 5, Color32::from_black_alpha(174));
    }
    let warning = [
        at(0.09, 0.27),
        at(0.49, 0.13),
        at(0.63, 0.32),
        at(0.49, 0.85),
        at(0.16, 0.79),
    ];
    let watch = [
        at(0.68, 0.23),
        at(0.92, 0.23),
        at(0.9, 0.81),
        at(0.54, 0.81),
    ];
    let scale = 0.65;
    let mut shapes = Vec::new();
    for (points, rim, color, width) in [
        (&watch[..], Rim::Watch(scale), lilac, 2.87),
        (&warning[..], Rim::Warning(scale), coral, 4.0),
    ] {
        let soon = matches!(rim, Rim::Warning(_));
        let fill = if design == Spotlight && soon {
            Color32::from_rgb(34, 53, 74)
        } else {
            color.gamma_multiply(f32::from(alert_fill(design, rim, soon)) / 255.)
        };
        if fill != Color32::TRANSPARENT {
            shapes.push(Shape::convex_polygon(points.to_vec(), fill, Stroke::NONE));
        }
        let edges = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(&a, &b)| [a, b]);
        contour_paths(
            &mut shapes,
            edges,
            cased_strokes(width, color, scale),
            Some((rim, design, soon)),
            0.,
            None,
        );
    }
    painter.extend(shapes);
    let center = at(0.33, 0.49);
    match design {
        Index | Corners => {
            for (p, color, label) in [
                (
                    center,
                    coral,
                    if design == Index { "1" } else { ph::WARNING },
                ),
                (
                    at(0.77, 0.5),
                    lilac,
                    if design == Index { "2" } else { ph::CLOCK },
                ),
            ] {
                painter.circle(p, 8., color, Stroke::new(1.4, INK));
                painter.text(
                    p,
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(11.),
                    INK,
                );
            }
        }
        Clock | Broadcast => {
            let (text, fg, bg) = if design == Clock {
                ("12 min", Color32::WHITE, INK)
            } else {
                ("8 PM", INK, coral)
            };
            let tag = Rect::from_center_size(center, vec2(37., 14.));
            painter.rect_filled(tag, 3, bg);
            painter.text(
                pos2(tag.center().x, tag.center().y),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(10.),
                fg,
            );
        }
        _ => {}
    }
}
