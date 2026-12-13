//! Field Atlas map styling. Source geometry, visibility and hit-testing stay untouched.
mod halo;
mod shared_edge;

use chrono::{DateTime, Utc};
use egui::{Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};
use halo::Halo;
use wxdata::overlay::{AlertInfo, FeatureKind, GeoFeature};

pub const INK: Color32 = Color32::from_rgb(7, 14, 21);
pub const TROPICAL: Color32 = Color32::from_rgb(119, 221, 255);
pub const ROTATION: Color32 = Color32::from_rgb(141, 242, 214);

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub rgb: [u8; 3],
    pub fill: u8,
    pub dash: Option<(f32, f32)>,
    pub emergency: bool,
    pub hazard: bool,
    pub mesoscale: bool,
}
impl Style {
    pub fn color(self) -> Color32 {
        Color32::from_rgb(self.rgb[0], self.rgb[1], self.rgb[2])
    }
}

pub fn style(f: &GeoFeature) -> Option<Style> {
    style_and_warning(f).map(|(style, _)| style)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Warning {
    Other,
    FlashFlood,
    SevereThunderstorm,
    Tornado,
}

fn style_and_warning(f: &GeoFeature) -> Option<(Style, Warning)> {
    // PDS/observed/destructive remains a warning, not an invented emergency designation.
    let emergency = f.kind == FeatureKind::Warning
        && f.alert.as_ref().is_some_and(|a| {
            [&a.headline, &a.description].iter().any(|text| {
                let text = text.to_ascii_uppercase();
                text.contains("TORNADO EMERGENCY") || text.contains("FLASH FLOOD EMERGENCY")
            })
        });
    let event = f.alert.as_ref().map_or(f.title.as_str(), |a| a.event.as_str());
    let warning = match (f.kind, event) {
        (FeatureKind::Warning, "Flash Flood Warning") => Warning::FlashFlood,
        (FeatureKind::Warning, "Severe Thunderstorm Warning") => Warning::SevereThunderstorm,
        (FeatureKind::Warning, "Tornado Warning") => Warning::Tornado,
        _ => Warning::Other,
    };
    let (rgb, fill, dash) = match f.kind {
        FeatureKind::Watch | FeatureKind::Advisory | FeatureKind::Statement
            if matches!(event, "Air Quality Alert" | "Air Quality Watch") =>
        {
            ([255, 255, 255], if f.kind == FeatureKind::Statement { 4 } else { 0 }, Some((1.5, 5.0)))
        }
        FeatureKind::Warning if emergency => ([255, 47, 225], 0, None),
        FeatureKind::Warning if warning == Warning::Tornado => ([224, 0, 2], 0, None),
        FeatureKind::Warning if warning == Warning::FlashFlood => ([73, 174, 66], 0, None),
        FeatureKind::Warning
            if f.alert
                .as_ref()
                .map_or(f.title.as_str(), |a| a.event.as_str())
                == "Flood Warning" =>
        {
            ([0, 160, 90], 0, None)
        }
        FeatureKind::Warning if warning == Warning::SevereThunderstorm => ([239, 195, 50], 0, None),
        FeatureKind::Warning if event == "Freeze Warning" =>
            ([f.stroke[0], f.stroke[1], f.stroke[2]], 0, None),
        FeatureKind::Warning
            if matches!(event, "Red Flag Warning" | "Extreme Heat Warning" | "Excessive Heat Warning") =>
        {
            ([f.stroke[0], f.stroke[1], f.stroke[2]], 0, None)
        }
        FeatureKind::Warning => ([255, 117, 93], 0, None),
        FeatureKind::Watch | FeatureKind::WatchBox if event.starts_with("Tornado Watch") => {
            ([230, 40, 40], 0, Some((5.0, 5.0)))
        }
        FeatureKind::Watch if matches!(event, "Fire Weather Watch" | "Extreme Heat Watch" | "Freeze Watch") => {
            ([f.stroke[0], f.stroke[1], f.stroke[2]], 0, Some((5.0, 5.0)))
        }
        FeatureKind::Watch | FeatureKind::WatchBox => ([255, 226, 108], 0, Some((5.0, 5.0))),
        FeatureKind::Advisory if event == "Blowing Dust Advisory" => ([210, 183, 154], 0, None),
        FeatureKind::Advisory if event == "Wind Advisory" => ([135, 185, 214], 0, None),
        FeatureKind::Advisory if event == "Heat Advisory" => {
            ([f.stroke[0], f.stroke[1], f.stroke[2]], 0, Some((1.5, 5.0)))
        }
        FeatureKind::Statement
            if f.alert
                .as_ref()
                .map_or(f.title.as_str(), |a| a.event.as_str())
                == "Special Weather Statement" =>
        {
            ([255, 228, 181], 4, Some((1.5, 5.0)))
        }
        FeatureKind::Advisory => ([114, 186, 255], 0, Some((1.5, 5.0))),
        FeatureKind::Statement => ([114, 186, 255], 4, Some((1.5, 5.0))),
        FeatureKind::MesoDiscussion => (wxdata::spc::DISCUSSION_RGB, 0, None),
        // Wind radii and surge share this kind; keep their source intensity colors and fills.
        FeatureKind::TropicalCone if f.title.ends_with(" cone") => {
            ([119, 221, 255], 10, Some((5.0, 7.0)))
        }
        _ => return None,
    };
    Some((Style {
        rgb,
        fill,
        dash,
        emergency,
        hazard: matches!(f.kind, FeatureKind::Warning | FeatureKind::Watch | FeatureKind::WatchBox
            | FeatureKind::Advisory | FeatureKind::Statement),
        mesoscale: f.kind == FeatureKind::MesoDiscussion,
    }, warning))
}

/// Clip before generating dashes. A zoomed-in state boundary can be millions of pixels long.
pub(crate) fn clip_segment(a: Pos2, b: Pos2, clip: Rect) -> Option<[Pos2; 2]> {
    if clip.contains(a) && clip.contains(b) { return Some([a, b]); }
    let d = b - a;
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for (p, q) in [
        (-d.x, a.x - clip.left()),
        (d.x, clip.right() - a.x),
        (-d.y, a.y - clip.top()),
        (d.y, clip.bottom() - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                lo = lo.max(t);
            } else {
                hi = hi.min(t);
            }
            if lo > hi {
                return None;
            }
        }
    }
    Some([if lo == 0.0 { a } else { a + d * lo }, if hi == 1.0 { b } else { a + d * hi }])
}

/// Basic outlines for technical overlays such as wind tracks and outages.
pub fn boundary(painter: &Painter, points: &[Pos2], clip: Rect, style: Style, scale: f32) {
    let mut shapes = Vec::new();
    boundary_shapes(&mut shapes, points, clip, style, scale);
    painter.extend(shapes);
}

fn boundary_shapes(shapes: &mut Vec<Shape>, points: &[Pos2], clip: Rect, style: Style, scale: f32) {
    if style.mesoscale { return; } // Its inward rim is part of the GPU overlay.
    for pair in points.windows(2) {
        let Some(segment) = clip_segment(pair[0], pair[1], clip.expand(8.0 * scale)) else {
            continue;
        };
        let mut draw = |width, color| {
            let stroke = Stroke::new(width * scale, color);
            if let Some((dash, gap)) = style.dash {
                Shape::dashed_line_many(
                    &segment,
                    stroke,
                    dash * scale,
                    gap * scale,
                    shapes,
                );
            } else {
                shapes.push(Shape::line_segment(segment, stroke));
            }
        };
        if style.hazard {
            if style.emergency {
                draw(6.6, INK);
                draw(4.6, style.color());
                draw(2.0, INK);
            } else {
                draw(3.8, INK);
                draw(1.8, style.color());
            }
        } else {
            draw(6.0, INK);
            draw(1.8, style.color());
        }
    }
}

// Halo keeps an unbroken, dark-backed event color beneath the thin white guide.
fn halo_strokes(width: f32, color: Color32, scale: f32) -> (Option<Stroke>, Stroke) {
    (Some(Stroke::new((width + 1.9) * scale, INK)), Stroke::new(width * scale, color))
}

fn contour_strokes(kind: FeatureKind, style: Style, warning: Warning, local: bool, scale: f32) -> Option<(Option<Stroke>, Stroke)> {
    let color = style.color();
    let width = match kind {
        FeatureKind::Statement => {
            let alpha = if scale > 1.0 { 1.0 } else if local { 0.86 } else { 0.68 };
            let width = if local { 1.25 } else { 0.9 };
            return Some((None, Stroke::new(width * scale, color.gamma_multiply(alpha))));
        }
        FeatureKind::Advisory => 2.65,
        FeatureKind::Watch | FeatureKind::WatchBox => 2.9,
        FeatureKind::Warning if style.emergency => 10.0,
        FeatureKind::Warning if warning == Warning::Tornado => 9.0,
        FeatureKind::Warning if warning != Warning::Other => 5.0,
        FeatureKind::Warning => 3.7,
        _ => return None,
    };
    Some(halo_strokes(width, color, scale))
}

/// Simplify in screen points, after removing county seams and clipping the visible runs.
fn simplify_contour(points: Vec<Pos2>, tolerance: f32) -> Vec<Pos2> {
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

// An entire island or clipped run can fit inside one stroke. In particular, the
// normal closed-ring simplifier preserves *every* source point if fewer than three
// corners survive. At continental scale thousands of those outlines can become
// hundreds of thousands of vertices for the same few screen pixels.
fn compact_alert_mark(points: &[Pos2], stroke: Stroke) -> Option<Shape> {
    let bounds = Rect::from_points(points);
    let side = stroke.width.clamp(1.0, 2.0);
    if bounds.width().max(bounds.height()) > side {
        return None;
    }
    Some(Shape::rect_filled(Rect::from_center_size(bounds.center(), egui::Vec2::splat(side)),
        0.0, stroke.color))
}

/// Join only contiguous clipped edges. Passing separate paths to egui keeps gaps open at
/// the viewport, the globe horizon, and removed county seams.
fn contour_paths(
    shapes: &mut Vec<Shape>,
    edges: impl Iterator<Item = [Pos2; 2]>,
    (casing, stroke): (Option<Stroke>, Stroke),
    halo: Option<Halo>,
    tolerance: f32,
    mut accents: Option<WarningAccents<'_>>,
) {
    // Retain the original paths, picks and warning accents. Only simplify the
    // painted overview on Family Hub, never the local storm-scale view.
    let overview = crate::family_hub() && tolerance > 0.0;
    let mut finish = |points: &mut Vec<Pos2>| {
        if points.len() < 2 { return; }
        if overview && accents.is_none() {
            if let Some(mark) = compact_alert_mark(points, stroke) {
                shapes.push(mark);
                points.clear();
                return;
            }
        }
        // The last edge already returns to the first vertex. Egui's open stroker bevels
        // sharp turns; its closed stroker can extend an acute miter far outside the polygon.
        let path = simplify_contour(std::mem::take(points), tolerance);
        if !overview {
            if let Some(halo) = halo { halo.fade(&path, stroke, shapes); }
        }
        if let Some(casing) = casing { shapes.push(Shape::line(path.clone(), casing)); }
        if let Some(accents) = &mut accents {
            accents.pulse.push(Shape::line(path.clone(), accents.glow));
            if let Some(divider) = accents.divider {
                shapes.push(Shape::line(path.clone(), stroke));
                shapes.push(Shape::line(path, divider));
                return;
            }
        }
        if let Some(halo) = halo {
            shapes.push(Shape::line(path.clone(), stroke));
            halo.highlight(path, shapes);
        } else {
            shapes.push(Shape::line(path, stroke));
        }
    };
    let mut points = Vec::new();
    for [a, b] in edges {
        if a == b { continue; }
        if points.last() != Some(&a) {
            finish(&mut points);
            points.push(a);
        }
        points.push(b);
    }
    finish(&mut points);
}

struct WarningAccents<'a> {
    pulse: &'a mut Vec<Shape>,
    glow: Stroke,
    divider: Option<Stroke>,
}

/// Technical overlays keep their existing label treatment.
pub fn label(
    painter: &Painter,
    clip: Rect,
    anchor: Pos2,
    text: &str,
    style: Style,
    taken: &mut Vec<Rect>,
) {
    label_with_icon(painter, clip, anchor, text, style, None, taken);
}

fn label_with_icon(
    painter: &Painter,
    clip: Rect,
    anchor: Pos2,
    text: &str,
    style: Style,
    icon: Option<&str>,
    taken: &mut Vec<Rect>,
) {
    let text = if style.mesoscale {
        text.strip_prefix("Mesoscale Discussion ").filter(|id| id.starts_with("MD ")).unwrap_or(text)
    } else { text };
    let text: String = if text.chars().count() > 42 {
        text.chars().take(39).chain("…".chars()).collect()
    } else {
        text.to_owned()
    };
    let color = style.color();
    let (font, text_color, padding) = if icon.is_some() {
        (FontId::proportional(12.0), Color32::from_rgb(245, 249, 255), egui::vec2(9.0, 6.0))
    } else if style.hazard {
        (FontId::proportional(11.0), Color32::from_rgb(226, 235, 243), egui::vec2(10.0, 6.0))
    } else if style.mesoscale {
        (FontId::monospace(11.0), Color32::from_rgb(238, 223, 255), egui::vec2(6.0, 3.0))
    } else {
        (FontId::monospace(11.0), color, egui::vec2(6.0, 4.0))
    };
    let galley = painter.layout_no_wrap(text, font, text_color);
    let marker_space = if icon.is_some() { 19.0 } else if style.mesoscale { 8.0 } else { 0.0 };
    let size = galley.size() + padding * 2.0 + egui::vec2(marker_space, 0.0);
    let offsets = if icon.is_some() {
        [
            egui::vec2(16.0, -size.y * 0.5),
            egui::vec2(-size.x - 16.0, -size.y * 0.5),
            egui::vec2(-size.x * 0.5, 16.0),
        ]
    } else {
        [
            if style.mesoscale { egui::vec2(-size.x * 0.5, 4.0) } else { egui::vec2(8.0, -size.y - 7.0) },
            egui::vec2(8.0, 8.0),
            egui::vec2(-size.x - 8.0, 8.0),
        ]
    };
    for offset in offsets {
        let rect = Rect::from_min_size(anchor + offset, size);
        if !clip.contains_rect(rect.expand(4.0))
            || taken.iter().any(|r| r.expand(3.0).intersects(rect))
        {
            continue;
        }
        taken.push(rect);
        if let Some(icon) = icon {
            painter.line_segment([anchor, rect.center()], Stroke::new(3.5, INK));
            painter.line_segment([anchor, rect.center()], Stroke::new(1.4, color));
            painter.circle(anchor, 2.5, color, Stroke::new(1.0, INK));
            painter.rect_filled(rect, 5.0, Color32::from_rgb(13, 22, 34));
            painter.rect_stroke(rect, 5.0, Stroke::new(1.5, INK), egui::StrokeKind::Outside);
            painter.rect_stroke(rect, 5.0, Stroke::new(1.15, color), egui::StrokeKind::Inside);
            painter.text(egui::pos2(rect.left() + 15.0, rect.center().y), egui::Align2::CENTER_CENTER,
                icon, FontId::proportional(15.0), color);
        } else if style.hazard {
            painter.line_segment([anchor, rect.center()], Stroke::new(0.8, color.gamma_multiply(0.5)));
            painter.rect_filled(rect, 7.0, Color32::from_rgb(16, 29, 41));
            painter.rect_stroke(rect, 7.0, Stroke::new(0.8, Color32::from_rgb(70, 88, 102)), egui::StrokeKind::Inside);
            painter.line_segment(
                [rect.left_top() + egui::vec2(2.0, 6.0), rect.left_bottom() + egui::vec2(2.0, -6.0)],
                Stroke::new(2.0, color),
            );
        } else if style.mesoscale {
            painter.rect_filled(rect, 4.0, Color32::from_rgb(20, 28, 41));
            painter.circle_filled(egui::pos2(rect.left() + padding.x + 2.0, rect.center().y), 2.0, color);
        } else {
            painter.line_segment([anchor, rect.center()], Stroke::new(1.0, color));
            painter.rect_filled(rect, 2.0, INK);
            painter.rect_stroke(rect, 2.0, Stroke::new(0.8, color), egui::StrokeKind::Inside);
            for (p, dx, dy) in [
                (rect.left_top(), -1.0, -1.0),
                (rect.right_bottom(), 1.0, 1.0),
            ] {
                painter.line_segment(
                    [
                        p + egui::vec2(dx * 4.0, 0.0),
                        p + egui::vec2(dx * 4.0, dy * 4.0),
                    ],
                    Stroke::new(1.0, color),
                );
                painter.line_segment(
                    [
                        p + egui::vec2(0.0, dy * 4.0),
                        p + egui::vec2(dx * 4.0, dy * 4.0),
                    ],
                    Stroke::new(1.0, color),
                );
            }
        }
        painter.galley(rect.min + padding + egui::vec2(marker_space, 0.0), galley, text_color);
        break;
    }
}

#[cfg(test)]
pub fn draw(
    painter: &Painter,
    features: &[GeoFeature],
    clip: Rect,
    zoom: f64,
    scale: f32,
    to_screen: impl Fn(f64, f64) -> Pos2,
) {
    let painter = painter.with_clip_rect(clip);
    let mut styled: Vec<_> = features
        .iter()
        .filter_map(|f| style(f).map(|s| (f, s)))
        .collect();
    styled.sort_by_key(|(f, s)| (s.emergency, f.kind.z()));
    // Draw all boundaries first; labels then get priority in reverse severity order.
    let mut candidates = Vec::new();
    for (f, s) in styled {
        let mut anchor = None;
        for ring in &f.rings {
            if ring.len() < 3 {
                continue;
            }
            let mut pts: Vec<_> = ring.iter().map(|p| to_screen(p[0], p[1])).collect();
            let bounds = pts
                .iter()
                .fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(*p, *p)));
            if !bounds.intersects(clip) {
                continue;
            }
            if anchor.is_none() && bounds.width() >= 45.0 && bounds.height() >= 35.0 {
                anchor = pts
                    .iter()
                    .copied()
                    .filter(|p| clip.shrink(12.0).contains(*p))
                    .min_by(|a, b| a.y.total_cmp(&b.y));
            }
            pts.push(pts[0]);
            boundary(&painter, &pts, clip, s, scale);
        }
        if let Some(p) = anchor {
            candidates.push((f, s, p));
        }
    }
    if zoom >= 5.0 {
        let mut taken = Vec::new();
        for (f, s, p) in candidates.into_iter().rev() {
            let title = if s.emergency {
                format!("EMERGENCY · {}", f.title)
            } else {
                f.title.clone()
            };
            label(&painter, clip, p, &title, s, &mut taken);
        }
    }
}

/// Ordered borrowed slices let each pane interleave its alerts with shared overlays.
#[derive(Clone, Copy)]
pub struct Features<'a>(pub [&'a [GeoFeature]; 3]);

impl<'a> Features<'a> {
    pub fn iter(self) -> impl Iterator<Item = &'a GeoFeature> { self.0.into_iter().flatten() }

    pub fn get(self, mut index: usize) -> Option<&'a GeoFeature> {
        for section in self.0 {
            if let Some(feature) = section.get(index) { return Some(feature); }
            index -= section.len();
        }
        None
    }
}

impl std::ops::Index<usize> for Features<'_> {
    type Output = GeoFeature;
    fn index(&self, index: usize) -> &Self::Output { self.get(index).expect("prepared feature index") }
}

#[derive(Default)]
/// Cache painted hazard outlines and labels independently of source hit-test geometry.
pub struct Cache {
    generation: Option<u64>,
    prepared: Vec<Prepared>,
    advisories: Vec<shared_edge::Path>,
    panes: std::collections::HashMap<usize, Pane>,
}
struct Prepared {
    kind: FeatureKind,
    index: usize,
    style: Style,
    warning: Warning,
    key: String,
    issued: Option<DateTime<Utc>>,
    rings: Vec<WorldRing>,
    date_line_copy: Option<f64>,
}
struct WorldRing {
    points: Vec<(f64, f64)>,
    bounds: [f64; 4],
    exterior: Vec<bool>,
}
#[derive(PartialEq)]
struct ViewKey {
    center: (f64, f64),
    zoom: f64,
    globe: bool,
    pitch_deg: f64,
    bearing_deg: f64,
    clip: Rect,
    scale: f32,
    ppp: f32,
    selected_warning: Option<(String, Option<DateTime<Utc>>)>,
    site_bounds: Option<Rect>,
}
struct Pane {
    key: ViewKey,
    mesh: std::sync::Arc<egui::Mesh>,
    pulses: Vec<(usize, egui::Mesh)>,
    labels: Vec<(usize, Style, Pos2)>,
}
const INDIVIDUAL_LABEL_ZOOM: f64 = 7.0;
const ADVISORY_LABEL_ZOOM: f64 = 9.0;

fn edge_key(a: (f64, f64), b: (f64, f64)) -> ([(u64, u64); 2], i32) {
    let a = (a.0.to_bits(), a.1.to_bits());
    let b = (b.0.to_bits(), b.1.to_bits());
    if a < b {
        ([a, b], 1)
    } else {
        ([b, a], -1)
    }
}

impl Cache {
    fn prepare(&mut self, generation: u64, features: Features<'_>) {
        if self.generation == Some(generation) {
            return;
        }
        self.generation = Some(generation);
        self.panes.clear();
        self.prepared = features
            .iter()
            .enumerate()
            .filter_map(|(index, f)| {
                let (style, warning) = style_and_warning(f)?;
                let key = f
                    .alert
                    .as_ref()
                    .map(|a| a.id.clone())
                    .unwrap_or_else(|| format!("{:?}:{}:{}", f.kind, f.title, f.detail));
                let origin = f.rings.iter().find_map(|ring| ring.first())?[0];
                let rings = f
                    .rings
                    .iter()
                    .filter(|r| r.len() >= 3)
                    .map(|ring| {
                        let ring = wxdata::overlay::continuous_longitudes(ring, origin);
                        let mut points: Vec<_> = ring
                            .iter()
                            .map(|p| crate::render::mercator::lonlat_to_world(p[0], p[1]))
                            .collect();
                        let mut bounds = [
                            f64::INFINITY,
                            f64::INFINITY,
                            f64::NEG_INFINITY,
                            f64::NEG_INFINITY,
                        ];
                        for &(x, y) in &points {
                            bounds[0] = bounds[0].min(x);
                            bounds[1] = bounds[1].min(y);
                            bounds[2] = bounds[2].max(x);
                            bounds[3] = bounds[3].max(y);
                        }
                        // Normalize winding so identical duplicate parts do not erase their
                        // outline, while opposite sides of a shared county edge cancel.
                        let area: f64 = points
                            .iter()
                            .zip(points.iter().cycle().skip(1))
                            .take(points.len())
                            .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
                            .sum();
                        if area < 0.0 {
                            points.reverse();
                        }
                        WorldRing {
                            exterior: vec![true; points.len()],
                            points,
                            bounds,
                        }
                    })
                    .collect();
                Some(Prepared {
                    kind: f.kind,
                    index,
                    style,
                    warning,
                    key,
                    issued: f.alert.as_ref().and_then(|alert| alert.sent_at),
                    rings,
                    date_line_copy: f.bbox().and_then(|(west, _, east, _)| crate::geo::date_line_copy(west, east)),
                })
            })
            .collect();
        self.advisories = shared_edge::prepare(&self.prepared, features);
        // Remove interior seams and paint each remaining edge of a bulletin once.
        // Different alerts, nonmatching edges, fills and source hit-test geometry stay intact.
        let mut groups = std::collections::HashMap::new();
        let mut counts = std::collections::HashMap::new();
        for p in self.prepared.iter().filter(|p| p.kind != FeatureKind::Advisory) {
            let next = groups.len();
            let group = *groups.entry(p.key.clone()).or_insert(next);
            for r in &p.rings {
                for i in 0..r.points.len() {
                    let (edge, sign) = edge_key(r.points[i], r.points[(i + 1) % r.points.len()]);
                    *counts.entry((group, edge)).or_insert(0_i32) += sign;
                }
            }
        }
        for p in self.prepared.iter_mut().filter(|p| p.kind != FeatureKind::Advisory) {
            let group = groups[&p.key];
            for r in &mut p.rings {
                for i in 0..r.points.len() {
                    let (edge, sign) = edge_key(r.points[i], r.points[(i + 1) % r.points.len()]);
                    let balance = counts.get_mut(&(group, edge)).expect("counted edge");
                    r.exterior[i] = balance.signum() == sign;
                    if r.exterior[i] { *balance = 0; }
                }
            }
        }
        self.prepared
            .sort_by_key(|p| (p.style.emergency, p.kind.z(), p.warning));
    }

    fn build(&self, ctx: &egui::Context, key: ViewKey) -> Pane {
        use crate::render::mercator::Camera;
        let cam = Camera {
            center: key.center,
            zoom: key.zoom,
            globe: key.globe,
            pitch_deg: key.pitch_deg,
            bearing_deg: key.bearing_deg,
            north_america: false,
        };
        let vp = (key.clip.width(), key.clip.height());
        let padding = 26.0 * key.scale; // 16 px halo at the maximum join extension.
        let (lo, hi) = cam.visible_bounds((vp.0 + 2.0 * padding, vp.1 + 2.0 * padding));
        let project = |p| {
            let (x, y) = cam.world_to_screen(p, vp);
            key.clip.min + egui::vec2(x, y)
        };
        let mut shapes = Vec::new();
        let mut selected_outline = Vec::new();
        let mut pulses = Vec::new();
        let mut labels = Vec::new();
        let mut label_seen = std::collections::HashSet::new();
        let project_edge = |start, end| {
            let (a, b) = if key.globe || key.pitch_deg != 0.0 {
                let (a, b) = cam.project_segment(start, end, vp)?;
                (key.clip.min + egui::vec2(a.0, a.1), key.clip.min + egui::vec2(b.0, b.1))
            } else {
                (project(start), project(end))
            };
            clip_segment(a, b, key.clip.expand(padding))
        };
        let mut advisories = Some(&self.advisories);
        let selected_color = Color32::from_rgb(229, 247, 255);
        let tolerance = ((INDIVIDUAL_LABEL_ZOOM - key.zoom) * 0.7).clamp(0.0, 1.75) as f32;
        let divider_opacity = ((key.zoom - 5.5) / 1.5).clamp(0.0, 1.0) as f32;
        for p in &self.prepared {
            let local = key.zoom >= INDIVIDUAL_LABEL_ZOOM;
            let map_scale = if local { key.scale } else { 0.88 * key.scale };
            let show_label = if p.kind == FeatureKind::Advisory {
                key.zoom >= ADVISORY_LABEL_ZOOM
            } else {
                local || p.style.emergency
            };
            if p.kind == FeatureKind::Advisory {
                if let Some(paths) = advisories.take() {
                    for path in paths {
                        if path.interior && divider_opacity == 0.0 { continue; }
                        let [x0, y0, x1, y1] = path.bounds;
                        if y1 < lo.1 || y0 > hi.1 { continue; }
                        let copies = if key.globe {
                            [Some((key.center.0 - (x0 + x1) * 0.5).round()), None]
                        } else {
                            let copy = if x0 < 0.0 { Some(1.0) } else if x1 > 1.0 { Some(-1.0) } else { None };
                            [Some(0.0), copy]
                        };
                        let (strokes, halo) = if path.interior {
                            ((None, path.divider(local, key.scale, divider_opacity)), None)
                        } else {
                            let [r, g, b] = path.rgb;
                            (halo_strokes(2.65, Color32::from_rgb(r, g, b), map_scale),
                                Halo::new(FeatureKind::Advisory, map_scale, false))
                        };
                        for shift in copies.into_iter().flatten() {
                            if x1 + shift < lo.0 || x0 + shift > hi.0 { continue; }
                            let edges = path.points.windows(2).filter_map(|e|
                                project_edge((e[0].0 + shift, e[0].1), (e[1].0 + shift, e[1].1)));
                            contour_paths(&mut shapes, edges, strokes, halo, tolerance, None);
                        }
                    }
                }
                if !show_label { continue; }
            }
            let compact = (vp.0.min(vp.1) / 520.0).clamp(0.6, 1.0);
            let scale = match p.kind {
                FeatureKind::Warning => map_scale * compact,
                FeatureKind::Watch | FeatureKind::WatchBox => map_scale,
                _ => key.scale,
            };
            let contour = contour_strokes(p.kind, p.style, p.warning, local, scale);
            let mut pulse_shapes = Vec::new();
            // Keep storm-scale warning boundaries exact. At national scale
            // suppress subpixel turns that would stack many translucent bands.
            let tolerance = if p.kind == FeatureKind::Warning { tolerance.min(0.65) } else { tolerance };
            for (ring_index, ring, shift) in p.rings.iter().enumerate().flat_map(|(i, ring)| {
                if key.globe {
                    let center = (ring.bounds[0] + ring.bounds[2]) * 0.5;
                    [Some((key.center.0 - center).round()), None]
                } else {
                    [Some(0.0), p.date_line_copy]
                }.into_iter().flatten().map(move |shift| (i, ring, shift))
            }) {
                let [x0, y0, x1, y1] = ring.bounds;
                let (x0, x1) = (x0 + shift, x1 + shift);
                if x1 < lo.0 || y1 < lo.1 || x0 > hi.0 || y0 > hi.1 {
                    continue;
                }
                let shifted = |(x, y)| (x + shift, y);
                if p.style.mesoscale {
                    // The GPU projects the rim. Put the ID outside a visible perimeter
                    // vertex so the middle of the discussion stays available for radar.
                    if show_label && !label_seen.contains(&p.key) {
                        let anchor = ring.points.iter().copied().map(shifted)
                            .filter(|&w| cam.point_visible(w, vp)).map(project)
                            .filter(|&s| key.clip.contains(s)).max_by(|a, b| a.y.total_cmp(&b.y));
                        if let Some(anchor) = anchor {
                            labels.push((p.index, p.style, anchor));
                            label_seen.insert(&p.key);
                        }
                    }
                    continue;
                }
                if p.kind == FeatureKind::Advisory {
                    // Advisory boundaries are drawn together above. Keep the individual labels.
                } else if p.style.hazard || key.globe || key.pitch_deg != 0.0 || !show_label {
                    let edges = || ring.exterior.iter().enumerate().filter_map(|(i, &exterior)| {
                        if !exterior { return None; }
                        let start = shifted(ring.points[i]);
                        let end = shifted(ring.points[(i + 1) % ring.points.len()]);
                        project_edge(start, end)
                    });
                    if let Some(strokes) = contour {
                        if p.kind == FeatureKind::Warning && key.selected_warning.as_ref()
                            .is_some_and(|(id, issued)| *id == p.key && *issued == p.issued)
                        {
                            let existing = strokes.0.unwrap_or(strokes.1).width;
                            contour_paths(&mut selected_outline, edges(), (
                                Some(Stroke::new(existing + 6.0 * scale, INK)),
                                Stroke::new(existing + 3.6 * scale, selected_color),
                            ), None, tolerance, None);
                        }
                        let accents = (p.style.emergency || p.warning != Warning::Other).then(|| WarningAccents {
                            pulse: &mut pulse_shapes,
                            glow: Stroke::new(strokes.1.width + 7.0 * scale, p.style.color()),
                            divider: p.style.emergency.then(|| Stroke::new(2.0 * scale, INK)),
                        });
                        // Prepared rings all wind alike. Hole rims face out into the alert.
                        let halo = Halo::new(p.kind, scale, ring_index > 0);
                        contour_paths(&mut shapes, edges(), strokes, halo, tolerance, accents);
                    } else {
                        let stroke = Stroke::new(1.1 * key.scale, p.style.color());
                        for edge in edges() {
                            if p.style.hazard {
                                boundary_shapes(&mut shapes, &edge, key.clip, p.style, key.scale);
                            } else if let Some((dash, gap)) = p.style.dash {
                                Shape::dashed_line_many(&edge, stroke, dash, gap, &mut shapes);
                            } else {
                                shapes.push(Shape::line_segment(edge, stroke));
                            }
                        }
                    }
                } else {
                    // Subpixel simplification affects paint only, never source inspection.
                    let mut pts = Vec::with_capacity(ring.points.len());
                    for &w in &ring.points {
                        let s = project(shifted(w));
                        if pts
                            .last()
                            .is_none_or(|last: &Pos2| last.distance_sq(s) >= 0.64)
                        {
                            pts.push(s);
                        }
                    }
                    if pts.len() >= 3 {
                        pts.push(pts[0]);
                        boundary_shapes(&mut shapes, &pts, key.clip, p.style, key.scale);
                    }
                }
                if !show_label {
                    continue;
                }
                let bounds = if key.globe || key.pitch_deg != 0.0 || key.bearing_deg != 0.0 {
                    let mut bounds = Rect::NOTHING;
                    for &point in &ring.points {
                        let point = shifted(point);
                        if cam.point_visible(point, vp) { bounds.extend_with(project(point)); }
                    }
                    if !bounds.is_positive() { continue; }
                    bounds
                } else { Rect::from_two_pos(project((x0, y0)), project((x1, y1))) };
                if bounds.width() >= 25.0 && label_seen.insert(&p.key) {
                    let visible = bounds.intersect(key.clip);
                    // Point the label at a visible edge, leaving the storm core uncovered.
                    // When the alert surrounds the entire view, keep the in-view fallback.
                    let mut anchor = visible.center();
                    if matches!(p.kind, FeatureKind::Warning | FeatureKind::Watch | FeatureKind::WatchBox | FeatureKind::Advisory) {
                        let right_label = Rect::from_center_size(
                            visible.right_center() + egui::vec2(80.0, 0.0), egui::vec2(200.0, 40.0),
                        );
                        let target = if right_label.right() <= key.clip.right()
                            && !key.site_bounds.is_some_and(|r| r.intersects(right_label)) {
                            visible.right_center()
                        } else {
                            visible.left_center()
                        };
                        let mut best = f32::INFINITY;
                        for (i, &exterior) in ring.exterior.iter().enumerate() {
                            if !exterior { continue; }
                            let start = shifted(ring.points[i]);
                            let end = shifted(ring.points[(i + 1) % ring.points.len()]);
                            let Some([a, b]) = project_edge(start, end) else { continue; };
                            let Some([a, b]) = clip_segment(a, b, key.clip.shrink(16.0)) else { continue; };
                            let v = b - a;
                            let point = a + v * ((target - a).dot(v) / v.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
                            let distance = point.distance_sq(target);
                            if distance < best {
                                anchor = point;
                                best = distance;
                            }
                        }
                    }
                    labels.push((p.index, p.style, anchor));
                }
            }
            if !pulse_shapes.is_empty() {
                pulses.push((p.index, tessellate_mesh(ctx, &key, pulse_shapes)));
            }
        }
        selected_outline.append(&mut shapes);
        Pane {
            mesh: std::sync::Arc::new(tessellate_mesh(ctx, &key, selected_outline)),
            key,
            pulses,
            labels,
        }
    }

    /// Return the occupied label and site bounds so later annotations can avoid them.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &egui::Ui,
        pane: usize,
        generation: u64,
        features: Features<'_>,
        clip: Rect,
        cam: crate::render::mercator::Camera,
        scale: f32,
        selected_warning: Option<(&str, Option<DateTime<Utc>>)>,
        site_bounds: Option<Rect>,
        pulse: impl Fn(&AlertInfo) -> f32,
    ) -> Vec<Rect> {
        self.prepare(generation, features);
        let key = ViewKey {
            center: cam.center,
            zoom: cam.zoom,
            globe: cam.globe,
            pitch_deg: cam.pitch_deg,
            bearing_deg: cam.bearing_deg,
            clip,
            scale,
            ppp: ui.ctx().pixels_per_point(),
            site_bounds,
            selected_warning: selected_warning.map(|(id, issued)| (id.to_owned(), issued)),
        };
        if self.panes.get(&pane).is_none_or(|p| p.key != key) {
            // No frame reuses this screen-space mesh once the camera moves. Drop it
            // before allocating its replacement on a memory-constrained display.
            if crate::family_hub() { self.panes.remove(&pane); }
            let built = self.build(ui.ctx(), key);
            self.panes.insert(pane, built);
        }
        let cached = &self.panes[&pane];
        let painter = ui.painter().with_clip_rect(clip);
        // Keep the cased boundary opaque and stationary over the animated accent.
        for (index, mesh) in &cached.pulses {
            let Some(alert) = features[*index].alert.as_ref() else { continue; };
            let opacity = pulse(alert).clamp(0.0, 1.0) * 0.55;
            if opacity > 0.0 {
                let mut mesh = mesh.clone();
                for vertex in &mut mesh.vertices {
                    vertex.color = vertex.color.gamma_multiply(opacity);
                }
                painter.add(Shape::Mesh(std::sync::Arc::new(mesh)));
            }
        }
        painter.add(Shape::Mesh(cached.mesh.clone()));
        let mut taken: Vec<_> = site_bounds.into_iter().collect();
        for &(i, s, p) in cached.labels.iter().rev() {
            use egui_phosphor::regular::{CLOCK, INFO, WARNING};
            let icon = match features[i].kind {
                FeatureKind::Warning => Some(WARNING),
                FeatureKind::Watch | FeatureKind::WatchBox => Some(CLOCK),
                FeatureKind::Advisory => Some(INFO),
                _ => None,
            };
            label_with_icon(&painter, clip, p, &features[i].title, s, icon, &mut taken);
        }
        taken
    }
}

fn tessellate_mesh(ctx: &egui::Context, key: &ViewKey, shapes: Vec<Shape>) -> egui::Mesh {
    let clipped = shapes.into_iter().map(|shape| egui::epaint::ClippedShape {
        clip_rect: key.clip,
        shape,
    }).collect();
    let mut mesh = egui::Mesh::default();
    for p in ctx.tessellate(clipped, key.ppp) {
        if let egui::epaint::Primitive::Mesh(m) = p.primitive {
            mesh.append(m);
        }
    }
    mesh
}

pub fn rotation_marker(painter: &Painter, p: Pos2) {
    painter.circle_filled(p, 11.0, INK);
    painter.circle_stroke(p, 10.0, Stroke::new(1.8, ROTATION));
    painter.circle_stroke(p, 5.0, Stroke::new(1.0, ROTATION));
    for d in [
        egui::vec2(1.0, 0.0),
        egui::vec2(-1.0, 0.0),
        egui::vec2(0.0, 1.0),
        egui::vec2(0.0, -1.0),
    ] {
        painter.line_segment([p + d * 13.0, p + d * 17.0], Stroke::new(1.2, INK));
        painter.line_segment([p + d * 13.0, p + d * 17.0], Stroke::new(0.8, ROTATION));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn feature(kind: FeatureKind) -> GeoFeature {
        GeoFeature {
            rings: vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]],
            fill: [255; 4],
            stroke: [255; 4],
            kind,
            title: "Sample".into(),
            detail: String::new(),
            alert: None,
        }
    }
    #[test]
    fn outlines_and_individual_labels_follow_zoom_and_feed_changes() {
        use crate::render::mercator::Camera;
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let mut a = feature(FeatureKind::Statement);
        a.rings = vec![vec![
            [-100.0, 35.0],
            [-98.0, 35.0],
            [-98.0, 36.0],
            [-100.0, 36.0],
        ]];
        let mut features = vec![a.clone(), a.clone()];
        let mut advisory = a.clone();
        advisory.kind = FeatureKind::Advisory;
        advisory.title = "Wind Advisory".into();
        features.push(advisory);
        let mut md = a.clone();
        md.kind = FeatureKind::MesoDiscussion;
        md.title = "Mesoscale Discussion MD 1248".into();
        features.push(md);
        let mut emergency = a;
        emergency.kind = FeatureKind::Warning;
        emergency.title = "Tornado Emergency".into();
        emergency.alert = Some(serde_json::from_value(serde_json::json!({
            "id": "tor-1", "event": "Tornado Warning", "headline": "Tornado Emergency",
            "area": "Test only", "description": "", "instruction": ""
        })).unwrap());
        features.push(emergency);
        let mut cache = Cache::default();
        let cam = Camera::at_lonlat(-98.0, 35.0, 5.0);
        let draw = |cache: &mut Cache, generation, cam, pane| {
            ctx.run_ui(Default::default(), |ui| {
                cache.draw(ui, pane, generation, Features([&features, &[], &[]]), clip, cam, 1.0, None, None, |_| 0.0);
            })
        };
        draw(&mut cache, 1, cam, 0);
        let wide = draw(&mut cache, 1, cam, 0);
        let labels: Vec<_> = wide.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        }).collect();
        assert_eq!(labels, [egui_phosphor::regular::WARNING, "Tornado Emergency"], "only emergency labels appear at wide zoom");
        assert_eq!(cache.prepared.len(), features.len(), "polygon parts stay intact");
        let mesh = cache.panes[&0].mesh.clone();
        assert!(!mesh.vertices.is_empty());
        let start = std::time::Instant::now();
        for _ in 0..20 {
            draw(&mut cache, 1, cam, 0);
        }
        eprintln!(
            "20 warm outline frames: {:?}; shared mesh reused",
            start.elapsed()
        );
        assert!(std::sync::Arc::ptr_eq(&mesh, &cache.panes[&0].mesh));
        let local = draw(&mut cache, 1, Camera::at_lonlat(-98.0, 35.0, 8.0), 1);
        assert_eq!(cache.panes[&1].labels.len(), 3, "regional views leave shared advisory edges clear");
        assert!(local.shapes.iter().any(|shape| matches!(&shape.shape,
            Shape::Text(text) if text.galley.text() == "MD 1248")), "compact discussion ID on the perimeter");
        draw(&mut cache, 1, Camera::at_lonlat(-98.0, 35.0, ADVISORY_LABEL_ZOOM), 1);
        assert!(cache.panes[&1].labels.iter().any(|&(id, _, _)| features[id].kind == FeatureKind::Advisory));
        draw(&mut cache, 1, Camera::at_lonlat(50.0, 0.0, 8.0), 0);
        assert!(
            cache.panes[&0].mesh.vertices.is_empty(),
            "offscreen rings culled"
        );
        draw(&mut cache, 2, cam, 0);
        assert_eq!(cache.panes.len(), 1, "old pane generation evicted");
        assert!(!std::sync::Arc::ptr_eq(&mesh, &cache.panes[&0].mesh));
    }

    #[test]
    fn family_hub_tiny_contours_keep_their_location_and_color_at_constant_cost() {
        let stroke = Stroke::new(3.0, Color32::RED);
        let mut ring: Vec<_> = (0..1000).map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 1000.0;
            egui::pos2(30.0 + a.cos() * 0.4, 12.0 + a.sin() * 0.4)
        }).collect();
        ring.push(ring[0]);
        let Some(Shape::Rect(mark)) = compact_alert_mark(&ring, stroke) else { panic!("missing mark") };
        assert_eq!(mark.fill, stroke.color);
        assert_eq!(mark.rect.center(), egui::pos2(30.0, 12.0));
        assert!(mark.rect.contains_rect(Rect::from_points(&ring)));
        ring[10].x += 3.0;
        assert!(compact_alert_mark(&ring, stroke).is_none());
    }

    #[test]
    fn nationwide_outline_work_is_reused_during_playback() {
        use crate::render::mercator::{lonlat_to_world, Camera};
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let cam = Camera::at_lonlat(-97.0, 38.0, 4.5);
        let features: Vec<_> = (0..1000)
            .map(|i| {
                let mut f = feature(FeatureKind::Statement);
                let lon = -122.0 + (i % 50) as f64;
                let lat = 26.0 + (i / 50) as f64;
                f.title = format!("Statement {}", i / 10);
                f.rings = vec![(0..40)
                    .map(|j| {
                        let a = j as f64 * std::f64::consts::TAU / 40.0;
                        [lon + a.cos() * 0.6, lat + a.sin() * 0.6]
                    })
                    .collect()];
                f
            })
            .collect();
        let start = std::time::Instant::now();
        for _ in 0..5 {
            let _ = ctx.run_ui(Default::default(), |ui| {
                draw(ui.painter(), &features, clip, cam.zoom, 1.0, |lon, lat| {
                    let (x, y) = cam.world_to_screen(lonlat_to_world(lon, lat), (1200.0, 800.0));
                    egui::pos2(x, y)
                })
            });
        }
        let old = start.elapsed();
        let mut cache = Cache::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1.0, None, None, |_| 0.0);
        });
        let mesh = cache.panes[&0].mesh.clone();
        let start = std::time::Instant::now();
        for _ in 0..5 {
            let _ = ctx.run_ui(Default::default(), |ui| {
                cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1.0, None, None, |_| 0.0);
            });
        }
        eprintln!("1,000 polygon parts, five CPU paint passes: original {:?}, cached {:?} (not full browser frame time)",old,start.elapsed());
        assert!(std::sync::Arc::ptr_eq(&mesh, &cache.panes[&0].mesh));
        assert_eq!(cache.prepared.len(), 1000);
        assert!(!mesh.vertices.is_empty());
    }

    #[test]
    fn shared_county_edges_disappear_only_within_the_same_bulletin() {
        let a = feature(FeatureKind::Watch);
        let mut b = a.clone();
        for p in &mut b.rings[0] {
            p[0] += 1.0;
        }
        let mut cache = Cache::default();
        cache.prepare(1, Features([&[a.clone(), b.clone()], &[], &[]]));
        assert_eq!(
            cache
                .prepared
                .iter()
                .flat_map(|p| &p.rings)
                .flat_map(|r| &r.exterior)
                .filter(|&&x| !x)
                .count(),
            2
        );
        b.title = "Different watch".into();
        cache.prepare(2, Features([&[a.clone(), b], &[], &[]]));
        assert!(cache
            .prepared
            .iter()
            .flat_map(|p| &p.rings)
            .flat_map(|r| &r.exterior)
            .all(|&x| x));
        cache.prepare(3, Features([&[a.clone(), a], &[], &[]]));
        assert_eq!(
            cache.prepared.iter().flat_map(|p| &p.rings).flat_map(|r| &r.exterior)
                .filter(|&&visible| visible).count(),
            4, "duplicate polygon parts paint a single perimeter"
        );
    }

    #[test]
    fn styles_keep_hazard_roles_distinct_and_do_not_invent_emergencies() {
        let warning = style(&feature(FeatureKind::Warning)).unwrap();
        let watch = style(&feature(FeatureKind::Watch)).unwrap();
        let md = style(&feature(FeatureKind::MesoDiscussion)).unwrap();
        assert!(warning.dash.is_none() && !warning.emergency);
        assert!(watch.dash.is_some());
        for kind in [FeatureKind::Watch, FeatureKind::WatchBox] {
            let mut tornado = feature(kind);
            tornado.title = "Tornado Watch 0638".into();
            assert_eq!(style(&tornado).unwrap().rgb, [230, 40, 40]);
            tornado.title = "Severe Thunderstorm Watch 0639".into();
            assert_eq!(style(&tornado).unwrap().rgb, [255, 226, 108]);
        }
        assert_eq!(md.rgb, wxdata::spc::DISCUSSION_RGB);
        assert_eq!(md.fill, 0);
        assert!(md.mesoscale);
        assert!(md.dash.is_none());
        assert_eq!(warning.fill, 0);
        assert_eq!(watch.fill, 0);
        assert!(style(&feature(FeatureKind::Outlook)).is_none());
        let mut flood = feature(FeatureKind::Warning);
        flood.title = "Flood Warning".into();
        assert_eq!(style(&flood).unwrap().rgb, [0, 160, 90]);
        flood.title = "Flash Flood Warning".into();
        assert_eq!(style(&flood).unwrap().rgb, [73, 174, 66]);
        flood.title = "Severe Thunderstorm Warning".into();
        assert_eq!(style(&flood).unwrap().rgb, [239, 195, 50]);
        let mut statement = feature(FeatureKind::Statement);
        statement.title = "Special Weather Statement".into();
        assert_eq!(style(&statement).unwrap().rgb, [255, 228, 181]);
        statement.alert = Some(
            serde_json::from_value(serde_json::json!({
                "id":"sws", "event":"Special Weather Statement", "headline":"Test",
                "area":"Test only", "description":"", "instruction":""
            }))
            .unwrap(),
        );
        statement.title = "A different display title".into();
        assert_eq!(style(&statement).unwrap().rgb, [255, 228, 181]);
        statement.alert.as_mut().unwrap().event = "Marine Weather Statement".into();
        assert_eq!(style(&statement).unwrap().rgb, [114, 186, 255]);
        assert_eq!(
            style(&feature(FeatureKind::Advisory)).unwrap().rgb,
            [114, 186, 255]
        );
        let mut alert = feature(FeatureKind::Warning);
        alert.alert=Some(serde_json::from_value(serde_json::json!({
            "id":"test", "event":"Tornado Warning", "headline":"Particularly Dangerous Situation",
            "area":"Test only", "description":"", "instruction":""
        })).unwrap());
        assert!(
            !style(&alert).unwrap().emergency,
            "PDS is not an emergency designation"
        );
        let tornado = style(&alert).unwrap();
        assert_eq!(tornado.rgb, [224, 0, 2]);
        assert_eq!(tornado.fill, 0, "Halo leaves the center clear");
        alert.alert.as_mut().unwrap().headline = "Tornado Emergency".into();
        let emergency = style(&alert).unwrap();
        assert!(emergency.emergency);
        assert_eq!(emergency.rgb, [255, 47, 225]);
        assert_eq!(emergency.fill, 0);
        alert.alert.as_mut().unwrap().headline = "Flash Flood Emergency".into();
        assert!(style(&alert).unwrap().emergency);
        alert.kind = FeatureKind::Watch;
        assert!(
            !style(&alert).unwrap().emergency,
            "watch text cannot promote a watch to emergency"
        );
        for (kind, event) in [(FeatureKind::Statement, "Air Quality Alert"), (FeatureKind::Watch, "Air Quality Watch")] {
            let mut air = feature(kind);
            air.title = event.into();
            assert_eq!(style(&air).unwrap().rgb, [255, 255, 255]);
            air.alert = Some(serde_json::from_value(serde_json::json!({
                "id":"air", "event":event, "headline":"Test",
                "area":"Test only", "description":"", "instruction":""
            })).unwrap());
            air.title = "Custom label".into();
            assert_eq!(style(&air).unwrap().rgb, [255, 255, 255]);
        }
        let mut tropical = feature(FeatureKind::TropicalCone);
        for title in ["Storm 34 kt wind", "Surge: 3 ft"] {
            tropical.title = title.into();
            assert!(style(&tropical).is_none());
        }
        tropical.title = "Storm cone".into();
        assert!(style(&tropical).is_some());
    }
    #[test]
    fn shared_county_seam_is_absent_from_watch_and_emergency_meshes_at_both_zooms() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0));
        let seam = Rect::from_center_size(clip.center(), egui::vec2(4.0, 12.0));
        for (kind, headline) in [(FeatureKind::Watch, "Watch"), (FeatureKind::Warning, "Tornado Emergency")] {
            let mut left = feature(kind);
            left.alert = Some(serde_json::from_value(serde_json::json!({
                "id":"county-pair","event":"Tornado","headline":headline,
                "area":"Test only","description":"","instruction":""
            })).unwrap());
            let mut right = left.clone();
            for point in &mut right.rings[0] { point[0] += 1.0; }
            for zoom in [5.65, 8.25] {
                let cam = crate::render::mercator::Camera::at_lonlat(1.0, 0.5, zoom);
                for same_bulletin in [true, false] {
                    right.alert.as_mut().unwrap().id = if same_bulletin { "county-pair" } else { "other" }.into();
                    let pair = [left.clone(), right.clone()];
                    let mut cache = Cache::default();
                    let _ = ctx.run_ui(Default::default(), |ui| {
                        cache.draw(ui, 0, 1, Features([&pair, &[], &[]]), clip, cam, 1.0, None, None, |_| 0.0);
                    });
                    let mesh = &cache.panes[&0].mesh;
                    assert!(!mesh.vertices.is_empty());
                    let paints_seam = mesh.triangles().any(|triangle| {
                        let points = triangle.map(|i| mesh.vertices[i as usize].pos);
                        Rect::from_points(&points).intersects(seam)
                    });
                    assert_eq!(paints_seam, !same_bulletin, "{headline} at zoom {zoom}");
                }
            }
        }
    }

    #[test]
    fn hazard_perimeters_join_exterior_edges_without_bridging_gaps() {
        let a = egui::pos2(0.0, 0.0);
        let b = egui::pos2(10.0, 0.0);
        let c = egui::pos2(8.0, 10.0);
        let d = egui::pos2(30.0, 30.0);
        let e = egui::pos2(40.0, 30.0);
        let strokes = (None, Stroke::new(1.0, Color32::WHITE));
        let mut shapes = Vec::new();
        contour_paths(&mut shapes, [[a,b], [b,b], [b,c], [c,a], [d,e]].into_iter(), strokes, None, 0.0, None);
        assert_eq!(shapes.len(), 2);
        assert!(matches!(&shapes[0], Shape::Path(p) if !p.closed && p.points == [a,b,c,a]));
        assert!(matches!(&shapes[1], Shape::Path(p) if !p.closed && p.points == [d,e]));
    }

    #[test]
    fn overview_contours_remove_small_zigzags_and_keep_tiny_closed_warning_areas() {
        let a = egui::pos2(0.0, 0.0);
        let z = egui::pos2(12.0, 0.6);
        let b = egui::pos2(24.0, 0.0);
        let c = egui::pos2(24.0, 14.0);
        assert_eq!(simplify_contour(vec![a, z, b, c, a], 1.5), [a, b, c, a]);
        let tiny = vec![a, egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0), a];
        assert_eq!(simplify_contour(tiny.clone(), 1.5), tiny);
    }

    #[test]
    fn halo_guides_continue_across_short_edges_with_an_unbroken_color_underneath() {
        let pts = (0..=20).map(|i| egui::pos2(i as f32, 0.0)).collect::<Vec<_>>();
        for (kind, length, step) in [
            (FeatureKind::Watch, 10.0, 16.0),
            (FeatureKind::WatchBox, 10.0, 16.0),
            (FeatureKind::Advisory, 0.7, 5.7),
        ] {
            let mut shapes = Vec::new();
            let strokes = halo_strokes(2.9, Color32::YELLOW, 1.0);
            contour_paths(&mut shapes, pts.windows(2).map(|p| [p[0], p[1]]),
                strokes, Halo::new(kind, 1.0, false), 1.5, None);
            assert!(matches!(&shapes[0], Shape::Mesh(_)));
            for path in &shapes[1..3] {
                assert!(matches!(path, Shape::Path(p) if p.points == [pts[0],pts[20]]));
            }
            assert!(matches!(&shapes[3..], [Shape::LineSegment { points: first, stroke },
                Shape::LineSegment { points: second, .. }, ..]
                if stroke.color == Color32::WHITE && first[0].x == 0.0 &&
                    (first[1].x - length).abs() < 0.001 && (second[0].x - step).abs() < 0.001));
        }
    }

    #[test]
    fn halo_fades_into_each_alert_without_painting_its_center_or_the_outside() {
        use crate::render::mercator::{lonlat_to_world, Camera};
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let cam = Camera::at_lonlat(0.5, 0.5, 9.0);
        let (left, _) = cam.world_to_screen(lonlat_to_world(0.0, 0.5), (800.0,600.0));
        for kind in [FeatureKind::Warning, FeatureKind::Watch, FeatureKind::WatchBox, FeatureKind::Advisory] {
            let mut alert = feature(kind);
            for _ in 0..2 {
                alert.rings[0].reverse();
                let mut cache = Cache::default();
                let _ = ctx.run_ui(Default::default(), |ui| {
                    cache.draw(ui, 0, 1, Features([std::slice::from_ref(&alert), &[], &[]]),
                        clip, cam, 1.0, None, None, |_| 0.0);
                });
                let mesh = &cache.panes[&0].mesh;
                let fade = style(&alert).unwrap().color().gamma_multiply(0.22);
                assert!(mesh.vertices.iter().any(|v| v.color == fade && v.pos.x > left + 4.0 && v.pos.x < left + 9.0), "{kind:?}");
                assert!(mesh.vertices.iter().all(|v| v.pos.x >= left - 4.0), "{kind:?}");
                assert!(mesh.triangles().all(|tri| {
                    !Rect::from_points(&tri.map(|i| mesh.vertices[i as usize].pos)).contains(clip.center())
                }), "{kind:?}");
            }
        }
    }

    #[test]
    fn halo_labels_move_clear_of_the_selected_radar() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let cam = crate::render::mercator::Camera::at_lonlat(0.5, 0.5, 8.0);
        let mut alert = feature(FeatureKind::Warning);
        alert.title = "Tornado Warning".into();
        let alerts = [alert];
        let mut cache = Cache::default();
        let mut draw = |badge| {
            let mut rects = Vec::new();
            let _ = ctx.run_ui(Default::default(), |ui| {
                rects = cache.draw(ui, 0, 1, Features([&alerts, &[], &[]]), clip, cam,
                    1.0, None, badge, |_| 0.0);
            });
            rects
        };
        let ordinary = draw(None);
        assert_eq!(ordinary.len(), 1);
        let badge = Rect::from_center_size(ordinary[0].center(), egui::vec2(85.0, 36.0));
        let moved = draw(Some(badge));
        assert_eq!(moved.len(), 2, "both the site and warning must remain visible");
        assert!(!moved[1].intersects(badge));
        assert_eq!(draw(None), ordinary);
    }

    #[test]
    fn halo_hole_fades_towards_the_alert_for_either_input_winding() {
        use crate::render::mercator::{lonlat_to_world, Camera};
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let cam = Camera::at_lonlat(0.5, 0.5, 9.0);
        let (x, _) = cam.world_to_screen(lonlat_to_world(0.25, 0.5), (800.0, 600.0));
        for kind in [FeatureKind::Warning, FeatureKind::Watch, FeatureKind::Advisory] {
            let mut alert = feature(kind);
            alert.rings.push(vec![[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]);
            let fade = style(&alert).unwrap().color().gamma_multiply(0.22);
            for _ in 0..2 {
                alert.rings[1].reverse();
                let mut cache = Cache::default();
                let _ = ctx.run_ui(Default::default(), |ui| {
                    cache.draw(ui, 0, 1, Features([std::slice::from_ref(&alert), &[], &[]]),
                        clip, cam, 1.0, None, None, |_| 0.0);
                });
                let mesh = &cache.panes[&0].mesh;
                assert!(mesh.vertices.iter().any(|v| v.color == fade && v.pos.x < x - 4.0 && v.pos.x > x - 9.0),
                    "hole must fade away from the opening for {kind:?}");
                assert!(mesh.vertices.iter().all(|v| v.color != fade || (v.pos.x - x).abs() > 9.0 || v.pos.x < x));
            }
        }
    }

    #[test]
    fn halo_does_not_fold_over_a_short_coastal_step() {
        let path = [egui::pos2(0.0, 0.0), egui::pos2(40.0, 0.0),
            egui::pos2(40.0, 2.0), egui::pos2(80.0, 2.0)];
        let mut shapes = Vec::new();
        Halo::new(FeatureKind::Warning, 1.0, false).unwrap().fade(
            &path, Stroke::new(3.7, Color32::RED), &mut shapes);
        let Shape::Mesh(mesh) = &shapes[0] else { panic!("expected halo") };
        for point in &path[1..3] {
            let corner = mesh.vertices.iter().find(|v| v.color == Color32::TRANSPARENT
                && v.pos.distance(*point) < 1.5);
            assert!(corner.is_some(), "the inset must shrink with the short segment");
        }
    }

    #[test]
    fn advisory_dividers_return_on_zoom_without_changing_bulletin_coverage() {
        use crate::render::mercator::{lonlat_to_world, Camera};
        let advisory = |title: &str, west, east| {
            let mut f = feature(FeatureKind::Advisory);
            f.title = title.into();
            f.rings = vec![vec![[west, 38.0], [east, 38.0], [east, 40.0], [west, 40.0]]];
            f
        };
        let pair = [
            advisory("Wind Advisory", -115.0, -112.0),
            advisory("Blowing Dust Advisory", -113.0, -110.0),
        ];
        assert!(pair.iter().all(|f| f.contains(-112.5, 39.0)));
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let ctx = egui::Context::default();
        let mut cache = Cache::default();
        for (zoom, has_divider) in [(4.69, false), (7.1, true)] {
            let cam = Camera::at_lonlat(-112.5, 39.0, zoom);
            let (x, y) = cam.world_to_screen(lonlat_to_world(-112.0, 39.0), (800.0, 600.0));
            let divider = Rect::from_center_size(egui::pos2(x, y), egui::vec2(2.0, 2.0));
            let _ = ctx.run_ui(Default::default(), |ui| {
                cache.draw(ui, 0, 1, Features([&pair, &[], &[]]), clip, cam, 1.0, None, None, |_| 0.0);
            });
            let mesh = &cache.panes[&0].mesh;
            assert!(!mesh.vertices.is_empty(), "still draws the outer contour");
            assert_eq!(mesh.triangles().any(|tri| {
                Rect::from_points(&tri.map(|i| mesh.vertices[i as usize].pos)).intersects(divider)
            }), has_divider);
        }
    }

    #[test]
    fn acute_hazard_rings_stay_within_the_stroke_width_of_source_geometry() {
        let ctx = egui::Context::default();
        let a = egui::pos2(40.0, 60.0);
        let b = egui::pos2(140.0, 60.0);
        let c = egui::pos2(41.0, 60.1);
        let clip = Rect::from_min_max(Pos2::ZERO, egui::pos2(300.0, 200.0));
        let bounds = Rect::from_points(&[a, b, c]).expand(4.0);
        let output = ctx.run_ui(Default::default(), |ui| {
            let mut shapes = Vec::new();
            contour_paths(&mut shapes, [[a,b],[b,c],[c,a]].into_iter(),
                (Some(Stroke::new(3.2, INK)), Stroke::new(1.8, Color32::WHITE)), None, 0.0, None);
            ui.painter().with_clip_rect(clip).extend(shapes);
        });
        let meshes = ctx.tessellate(output.shapes, 1.0);
        let mut vertices = 0;
        for primitive in meshes {
            if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive {
                vertices += mesh.vertices.len();
                assert!(mesh.vertices.iter().all(|vertex| bounds.contains(vertex.pos)),
                    "acute joins must not generate long false line segments");
            }
        }
        assert!(vertices > 0);
    }

    #[test]
    fn continuous_alert_perimeters_preserve_hazard_tiers_at_both_map_scales() {
        let advisory = style(&feature(FeatureKind::Advisory)).unwrap();
        let watch = style(&feature(FeatureKind::Watch)).unwrap();
        let mut warning = feature(FeatureKind::Warning);
        warning.title = "Flood Warning".into();
        let warning = style(&warning).unwrap();
        for local in [false, true] {
            let (advisory_casing, outline) = contour_strokes(FeatureKind::Advisory, advisory, Warning::Other, local, 1.0).unwrap();
            let (warning_casing, warning_outline) = contour_strokes(FeatureKind::Warning, warning, Warning::Other, local, 1.0).unwrap();
            assert_eq!(advisory_casing.unwrap().color, INK);
            assert_eq!(warning_casing.unwrap().color, INK);
            assert_eq!(warning_outline.color, warning.color());
            assert_eq!(outline.color, advisory.color());
            let contrast = contour_strokes(FeatureKind::Advisory, advisory, Warning::Other, local, 2.2).unwrap().1;
            assert!(contrast.width > outline.width);
            assert_eq!(contrast.color, advisory.color());
            let (watch_casing, watch_outline) = contour_strokes(FeatureKind::Watch, watch, Warning::Other, local, 1.0).unwrap();
            assert_eq!(watch_casing.unwrap().color, INK);
            assert_eq!(watch_outline.color, watch.color());
            assert!(outline.width < watch_outline.width && watch_outline.width < warning_outline.width);
            let (_, emergency) = contour_strokes(FeatureKind::Warning, Style { emergency: true, ..warning }, Warning::Other, local, 1.0).unwrap();
            assert!(emergency.width > warning_outline.width);
        }
    }

    #[test]
    fn warning_contours_are_bold_at_storm_scale_and_keep_the_radar_clear() {
        let mut warning = feature(FeatureKind::Warning);
        for (event, width, fill) in [("Severe Thunderstorm Warning", 5.0, 0), ("Tornado Warning", 9.0, 0),
            ("Flash Flood Warning", 5.0, 0), ("Flood Warning", 3.7, 0), ("Freeze Warning", 3.7, 0),
            ("Winter Storm Warning", 3.7, 0), ("High Wind Warning", 3.7, 0)] {
            warning.title = event.into();
            for scale in [0.5, 1.0, crate::theme::overlay_stroke_scale(crate::settings::Theme::HighContrast)] {
                let (style, rank) = style_and_warning(&warning).unwrap();
                let (casing, outline) = contour_strokes(warning.kind, style, rank, true, scale).unwrap();
                let casing = casing.expect("dark casing separates warnings from radar");
                assert_eq!(casing.color, INK);
                assert!(casing.width > outline.width);
                assert_eq!(outline, Stroke::new(width * scale, style.color()));
                assert_eq!(style.fill, fill);
            }
        }
    }

    #[test]
    fn warning_priority_stays_in_order_while_cached_pulse_changes_opacity() {
        let warning = |event: &str, headline: &str| {
            let mut warning = feature(FeatureKind::Warning);
            warning.title = event.into();
            warning.alert = Some(serde_json::from_value(serde_json::json!({
                "id": headline, "event": event, "headline": headline,
                "area": "Test only", "description": "", "instruction": ""
            })).unwrap());
            warning
        };
        let features = [
            warning("Tornado Warning", "Tornado Emergency"),
            warning("Tornado Warning", "Tornado Warning"),
            warning("Severe Thunderstorm Warning", "Severe Thunderstorm Warning"),
            warning("Flash Flood Warning", "Flash Flood Warning"),
        ];
        let ctx = egui::Context::default();
        let cam = crate::render::mercator::Camera::at_lonlat(0.5, 0.5, 8.0);
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut cache = Cache::default();
        let mut draw = |strength, selected| {
            ctx.run_ui(Default::default(), |ui| {
                cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1.0, selected, None, |alert| {
                    if alert.id == "Tornado Warning" { strength } else { 0.0 }
                });
            }).shapes.into_iter().filter_map(|shape| match shape.shape {
                Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            }).collect::<Vec<_>>()
        };
        let quiet = draw(0.0, None);
        let low = draw(0.25, None);
        let high = draw(1.0, None);
        let selected = draw(0.0, Some(("Tornado Warning", None)));
        let different_revision = draw(0.0, Some(("Tornado Warning", DateTime::from_timestamp(1_000_000, 0))));
        let closed = draw(0.0, None);
        assert!(selected[0].vertices.iter().any(|v| v.color == Color32::from_rgb(229, 247, 255)));
        assert!(closed[0].vertices == quiet[0].vertices);
        assert!(different_revision[0].vertices == quiet[0].vertices);
        assert_eq!((quiet.len(), low.len(), high.len()), (1, 2, 2));
        let colors = [[73, 174, 66], [239, 195, 50], [224, 0, 2], [255, 47, 225]];
        let order = colors.map(|[r, g, b]| {
            quiet[0].vertices.iter().position(|vertex| vertex.color == Color32::from_rgb(r, g, b)).unwrap()
        });
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(std::sync::Arc::ptr_eq(&quiet[0], &low[1]));
        assert!(std::sync::Arc::ptr_eq(&quiet[0], &high[1]));
        assert_eq!(low[0].indices, high[0].indices);
        assert!(low[0].vertices.iter().zip(&high[0].vertices).all(|(low, high)| low.pos == high.pos));
        let opacity = |mesh: &egui::Mesh| mesh.vertices.iter().map(|v| v.color.a()).max().unwrap();
        assert!(opacity(&low[0]) < opacity(&high[0]));
    }

    #[test]
    fn quiet_contour_preserves_patterned_hazards_and_emergency_double_edges() {
        let clip = Rect::from_min_max(Pos2::ZERO, egui::pos2(100.0, 100.0));
        let points = [egui::pos2(10.0, 10.0), egui::pos2(90.0, 10.0)];
        for kind in [FeatureKind::Watch, FeatureKind::WatchBox, FeatureKind::Advisory, FeatureKind::Statement] {
            let style = style(&feature(kind)).unwrap();
            assert!(style.hazard);
            let dash = style.dash.unwrap();
            assert_eq!(dash, if matches!(kind, FeatureKind::Watch | FeatureKind::WatchBox) { (5.0, 5.0) } else { (1.5, 5.0) });
            let mut shapes = Vec::new();
            boundary_shapes(&mut shapes, &points, clip, style, 1.0);
            assert!(shapes.len() > 2, "watch/advisory boundaries remain segmented");
            assert!(shapes.iter().all(|s| matches!(s, Shape::LineSegment { stroke, .. }
                if *stroke == Stroke::new(3.8, INK) || *stroke == Stroke::new(1.8, style.color()))));
        }
        let mut emergency = feature(FeatureKind::Warning);
        emergency.alert = Some(serde_json::from_value(serde_json::json!({
            "id":"emergency", "event":"Tornado Warning", "headline":"Tornado Emergency",
            "area":"Test only", "description":"", "instruction":""
        })).unwrap());
        let style = style(&emergency).unwrap();
        let mut shapes = Vec::new();
        boundary_shapes(&mut shapes, &points, clip, style, 1.0);
        let strokes: Vec<_> = shapes.iter().filter_map(|s| match s {
            Shape::LineSegment { stroke, .. } => Some(*stroke), _ => None,
        }).collect();
        assert_eq!(strokes, [Stroke::new(6.6, INK), Stroke::new(4.6, style.color()), Stroke::new(2.0, INK)]);
        assert!(!super::style(&feature(FeatureKind::MesoDiscussion)).unwrap().hazard);
    }

    #[test]
    fn fire_and_heat_map_edges_and_labels_keep_the_alert_color() {
        for (kind, event) in [
            (FeatureKind::Watch, "Fire Weather Watch"),
            (FeatureKind::Watch, "Extreme Heat Watch"),
            (FeatureKind::Warning, "Red Flag Warning"),
            (FeatureKind::Warning, "Extreme Heat Warning"),
            (FeatureKind::Warning, "Excessive Heat Warning"),
            (FeatureKind::Advisory, "Heat Advisory"),
        ] {
            let mut alert = feature(kind);
            alert.title = event.into();
            let rgb = match event {
                "Extreme Heat Watch" => [166, 94, 42],
                "Heat Advisory" => [190, 117, 66],
                _ => [205, 133, 63],
            };
            alert.stroke = [rgb[0], rgb[1], rgb[2], 235];
            assert_eq!(style(&alert).unwrap().rgb, rgb, "{event}");
        }
    }

    #[test]
    fn freeze_watch_map_edge_and_label_are_dark_blue() {
        let mut alert = feature(FeatureKind::Watch);
        alert.title = "Freeze Watch".into();
        alert.stroke = [49, 99, 179, 235];
        assert_eq!(style(&alert).unwrap().rgb, [49, 99, 179]);
        alert.kind = FeatureKind::Warning;
        alert.title = "Freeze Warning".into();
        alert.stroke = [0, 153, 255, 235];
        let warning = style(&alert).unwrap();
        assert_eq!(warning.rgb, [0, 153, 255]);
        assert!(warning.hazard);
    }

    #[test]
    fn clipping_bounds_work_at_high_zoom_and_preserve_crossing_edges() {
        let r = Rect::from_min_max(Pos2::ZERO, egui::pos2(100.0, 100.0));
        assert_eq!(
            clip_segment(egui::pos2(-1e6, 50.0), egui::pos2(1e6, 50.0), r),
            Some([egui::pos2(0.0, 50.0), egui::pos2(100.0, 50.0)])
        );
        assert!(clip_segment(egui::pos2(-100.0, -10.0), egui::pos2(200.0, -10.0), r).is_none());
        let ctx = egui::Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            let features = [
                feature(FeatureKind::Warning),
                feature(FeatureKind::Watch),
                feature(FeatureKind::MesoDiscussion),
            ];
            draw(ui.painter(), &features, r, 8.0, 1.0, |x, y| {
                egui::pos2(x as f32 * 80.0 + 10.0, y as f32 * 80.0 + 10.0)
            });
        });
        assert!(!out.shapes.is_empty());
    }
}
