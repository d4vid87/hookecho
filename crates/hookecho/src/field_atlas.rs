//! Field Atlas map styling. Source geometry, visibility and hit-testing stay untouched.
mod broadcast;
mod outlines;
mod preview;
mod shared_edge;
mod spotlight;

pub(crate) use preview::alert_preview;
use crate::settings::AlertStyle;

use chrono::{DateTime, Utc};
use egui::{Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};
use broadcast::{Anchors, Rim};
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

pub(crate) fn is_alert_polygon(kind: FeatureKind) -> bool {
    Rim::new(kind, 1.).is_some()
}

fn expires_soon(f: &GeoFeature, reference: DateTime<Utc>) -> bool {
    f.alert.as_ref().and_then(broadcast::expires).is_some_and(|end| {
        end > reference && end - reference <= chrono::Duration::minutes(15)
    })
}

/// Fade only the interiors over one zoom level. Use the pane's continuous
/// zoom even during a pinch, when the polygon mesh is still cached.
pub(crate) fn alert_fill_opacity(percent: u8, zoom: f64, fade_zoom: f64) -> f32 {
    let t = (fade_zoom - zoom).clamp(0.0, 1.0) as f32;
    let fade = t * t * (3.0 - 2.0 * t);
    f32::from(percent.min(100)) / 100.0 * fade
}

fn alert_fill(design: AlertStyle, rim: Rim, soon: bool) -> u8 {
    use AlertStyle::*;
    let tier = match rim {
        Rim::Warning(_) => 0,
        Rim::Watch(_) => 1,
        Rim::Advisory(_) => 2,
    };
    match design {
        Keyline => [11, 5, 12][tier],
        Broadcast => [20, 8, 10][tier],
        Index => [26, 7, 11][tier],
        Clock if soon => 41,
        Clock => [0, 0, 11][tier],
        Veil => [69, 29, 46][tier],
        Inlay | Thread | Corners | Spotlight | Chalk | Halo => 0,
    }
}

pub(crate) fn map_style(f: &GeoFeature, design: AlertStyle, reference: DateTime<Utc>) -> Option<Style> {
    let mut s = style(f)?;
    if let Some(rim) = Rim::new(f.kind, 1.0) {
        s.fill = alert_fill(design, rim, design == AlertStyle::Clock && expires_soon(f, reference));
    }
    Some(s)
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
    let source = [f.stroke[0], f.stroke[1], f.stroke[2]];
    let (rgb, fill, dash) = match f.kind {
        FeatureKind::Warning => {
            let color = match event {
                _ if emergency => [255, 47, 225],
                "Tornado Warning" => [255, 82, 87],
                "Severe Thunderstorm Warning" => [255, 222, 80],
                "Flash Flood Warning" | "Flood Warning" => [69, 236, 173],
                "Winter Storm Warning" => [255, 136, 115],
                "Gale Warning" | "Special Marine Warning" => [255, 158, 101],
                "High Wind Warning" => [255, 128, 104],
                "Freeze Warning" | "Red Flag Warning" | "Extreme Heat Warning" | "Excessive Heat Warning" => source,
                _ => [255, 120, 108],
            };
            (color, 20, None)
        }
        FeatureKind::Watch | FeatureKind::WatchBox => {
            let color = match event {
                "Air Quality Alert" | "Air Quality Watch" => [255; 3],
                "Fire Weather Watch" | "Extreme Heat Watch" | "Freeze Watch" => source,
                "Flood Watch" | "Flash Flood Watch" => [67, 231, 198],
                _ if event.starts_with("Severe Thunderstorm Watch") => [255, 226, 108],
                _ => [243, 162, 255],
            };
            (color, 8, Some(broadcast::DASH))
        }
        FeatureKind::Advisory => {
            let color = match event {
                "Air Quality Alert" | "Air Quality Watch" => [255; 3],
                "Blowing Dust Advisory" => [210, 183, 154],
                "Wind Advisory" => [135, 185, 214],
                "Heat Advisory" => source,
                _ => [117, 206, 255],
            };
            (color, 10, Some(broadcast::DOT))
        }
        FeatureKind::Statement => {
            let color = match event {
                "Air Quality Alert" | "Air Quality Watch" => [255; 3],
                "Special Weather Statement" => [255, 228, 181],
                _ => [114, 186, 255],
            };
            (color, 4, Some((1.5, 5.0)))
        }
        FeatureKind::MesoDiscussion => (wxdata::spc::DISCUSSION_RGB, 0, None),
        // Wind radii and surge share this kind; keep their source intensity colors and fills.
        FeatureKind::TropicalCone if f.title.ends_with(" cone") => {
            ([98, 210, 255], 32, Some((7.0, 5.0)))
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

fn cased_strokes(width: f32, color: Color32, scale: f32) -> (Option<Stroke>, Stroke) {
    (Some(Stroke::new((width + 3.5) * scale, INK)), Stroke::new(width * scale, color))
}

fn contour_strokes(kind: FeatureKind, style: Style, warning: Warning, local: bool, scale: f32) -> Option<(Option<Stroke>, Stroke)> {
    let color = style.color();
    let width = match kind {
        FeatureKind::Statement => {
            let alpha = if scale > 1.0 { 1.0 } else if local { 0.86 } else { 0.68 };
            let width = if local { 1.25 } else { 0.9 };
            return Some((None, Stroke::new(width * scale, color.gamma_multiply(alpha))));
        }
        FeatureKind::Advisory => broadcast::ADVISORY_WIDTH,
        FeatureKind::Watch | FeatureKind::WatchBox => 2.87,
        FeatureKind::Warning if style.emergency => 7.0,
        FeatureKind::Warning if warning == Warning::Tornado => 5.0,
        FeatureKind::Warning if warning != Warning::Other => 4.5,
        FeatureKind::Warning => 4.0,
        _ => return None,
    };
    Some(cased_strokes(width, color, scale))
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
    treatment: Option<(Rim, AlertStyle, bool)>,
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
        let path = crate::geo::simplify_contour(std::mem::take(points), tolerance);
        if let Some((rim, design, soon)) = treatment {
            if design != AlertStyle::Broadcast {
                outlines::paint(shapes, &path, rim, design, stroke, soon);
                if let Some(accents) = &mut accents {
                    accents.pulse.push(Shape::line(path.clone(), accents.glow));
                    if let Some(divider) = accents.divider {
                        shapes.push(Shape::line(path, divider));
                    }
                }
                return;
            }
            if rim.paint_pattern(&path, casing, stroke, shapes) { return; }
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
        if let Some((Rim::Warning(scale), _, _)) = treatment {
            shapes.push(Shape::line(path.clone(), stroke));
            let guide = Color32::from_rgba_unmultiplied(255, 244, 217, 219);
            shapes.push(Shape::line(path, Stroke::new(0.9 * scale, guide)));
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
    let text = if style.mesoscale {
        text.strip_prefix("Mesoscale Discussion ").filter(|id| id.starts_with("MD ")).unwrap_or(text)
    } else { text };
    let text: String = if text.chars().count() > 42 {
        text.chars().take(39).chain("…".chars()).collect()
    } else {
        text.to_owned()
    };
    let color = style.color();
    let (font, text_color, padding) = if style.hazard {
        (FontId::proportional(11.0), Color32::from_rgb(226, 235, 243), egui::vec2(10.0, 6.0))
    } else if style.mesoscale {
        (FontId::monospace(11.0), Color32::from_rgb(238, 223, 255), egui::vec2(6.0, 3.0))
    } else {
        (FontId::monospace(11.0), color, egui::vec2(6.0, 4.0))
    };
    let galley = painter.layout_no_wrap(text, font, text_color);
    let marker_space = if style.mesoscale { 8.0 } else { 0.0 };
    let size = galley.size() + padding * 2.0 + egui::vec2(marker_space, 0.0);
    let offsets = [
        if style.mesoscale { egui::vec2(-size.x * 0.5, 4.0) } else { egui::vec2(8.0, -size.y - 7.0) },
        egui::vec2(8.0, 8.0),
        egui::vec2(-size.x - 8.0, 8.0),
    ];
    for offset in offsets {
        let rect = Rect::from_min_size(anchor + offset, size);
        if !clip.contains_rect(rect.expand(4.0))
            || taken.iter().any(|r| r.expand(3.0).intersects(rect))
        {
            continue;
        }
        taken.push(rect);
        if style.hazard {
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
        if let Some(p) = anchor.filter(|_| f.kind != FeatureKind::TropicalCone) {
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
    design: AlertStyle,
    selected_warning: Option<(String, Option<DateTime<Utc>>)>,
}
struct Pane {
    key: ViewKey,
    mesh: std::sync::Arc<egui::Mesh>,
    other: std::sync::Arc<egui::Mesh>,
    pulses: Vec<(usize, egui::Mesh)>,
    labels: Vec<(usize, Style, Anchors)>,
}

const INDIVIDUAL_LABEL_ZOOM: f64 = 7.0;
const OVERVIEW_LABEL_ZOOM: f64 = 4.0;
const UNLIMITED_BANNER_ZOOM: f64 = 8.25;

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

    fn build(&self, ctx: &egui::Context, key: ViewKey, features: Features<'_>, reference: DateTime<Utc>) -> Pane {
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
        let padding = 16.0 * key.scale; // Allow room for the selected rim and warning pulse.
        let (lo, hi) = cam.visible_bounds((vp.0 + 2.0 * padding, vp.1 + 2.0 * padding));
        let project = |p| {
            let (x, y) = cam.world_to_screen(p, vp);
            key.clip.min + egui::vec2(x, y)
        };
        let mut alert_shapes = Vec::new();
        let mut other_shapes = Vec::new();
        let mut selected_outline = Vec::new();
        if key.design == AlertStyle::Spotlight {
            if let Some(shade) = spotlight::shade(&self.prepared, &cam, key.clip) {
                selected_outline.push(Shape::mesh(shade));
            }
        }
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
            let rim = Rim::new(p.kind, map_scale);
            let shapes = if rim.is_some() { &mut alert_shapes } else { &mut other_shapes };
            let soon = key.design == AlertStyle::Clock && expires_soon(&features[p.index], reference);
            let show_label = (local || p.style.emergency || (rim.is_some() && key.zoom >= OVERVIEW_LABEL_ZOOM))
                && (rim.is_none() || key.design != AlertStyle::Halo);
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
                        let (strokes, edge) = if path.interior {
                            ((None, path.divider(local, key.scale, divider_opacity)), None)
                        } else {
                            let [r, g, b] = path.rgb;
                            (cased_strokes(broadcast::ADVISORY_WIDTH, Color32::from_rgb(r, g, b), map_scale), rim)
                        };
                        for shift in copies.into_iter().flatten() {
                            if x1 + shift < lo.0 || x0 + shift > hi.0 { continue; }
                            let edges = path.points.windows(2).filter_map(|e|
                                project_edge((e[0].0 + shift, e[0].1), (e[1].0 + shift, e[1].1)));
                            contour_paths(shapes, edges, strokes, edge.map(|r| (r, key.design, false)), tolerance, None);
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
            // suppress subpixel turns on dense coastlines.
            let tolerance = if p.kind == FeatureKind::Warning { tolerance.min(0.65) } else { tolerance };
            for (ring_index, ring, shift) in p.rings.iter().enumerate().flat_map(|(ring_index, ring)| {
                if key.globe {
                    let center = (ring.bounds[0] + ring.bounds[2]) * 0.5;
                    [Some((key.center.0 - center).round()), None]
                } else {
                    [Some(0.0), p.date_line_copy]
                }.into_iter().flatten().map(move |shift| (ring_index, ring, shift))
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
                            labels.push((p.index, p.style, Anchors::point(anchor)));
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
                        let treatment = Rim::new(p.kind, scale).map(|r| (r, key.design, soon));
                        // Prepared rings share a winding for seam removal. Reverse holes
                        // for inward bands, keeping the source and hit geometry intact.
                        if ring_index > 0 && key.design != AlertStyle::Broadcast {
                            contour_paths(shapes, edges().rev().map(|[a, b]| [b, a]), strokes, treatment, tolerance, accents);
                        } else {
                            contour_paths(shapes, edges(), strokes, treatment, tolerance, accents);
                        }
                    } else {
                        let stroke = Stroke::new(1.1 * key.scale, p.style.color());
                        for edge in edges() {
                            if p.style.hazard {
                                boundary_shapes(shapes, &edge, key.clip, p.style, key.scale);
                            } else if let Some((dash, gap)) = p.style.dash {
                                Shape::dashed_line_many(&edge, stroke, dash, gap, shapes);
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
                        boundary_shapes(shapes, &pts, key.clip, p.style, key.scale);
                    }
                }
                // The storm and timed waypoints label the cone in tropical_draw.
                if !show_label || p.kind == FeatureKind::TropicalCone {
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
                let large_enough = if rim.is_some() {
                    p.style.emergency || bounds.width().max(bounds.height()) >= 20.0
                } else { bounds.width() >= 25.0 };
                let visible = bounds.intersect(key.clip);
                if !large_enough || !visible.is_positive() || label_seen.contains(&p.key) { continue; }
                let anchors = if rim.is_some() {
                    // Retain several perimeter positions so a narrow pane can place
                    // the name above or below the storm without moving its pointer.
                    let edges = ring.exterior.iter().enumerate().filter_map(|(i, &exterior)| {
                        if !exterior { return None; }
                        let start = shifted(ring.points[i]);
                        let end = shifted(ring.points[(i + 1) % ring.points.len()]);
                        let [a, b] = project_edge(start, end)?;
                        clip_segment(a, b, key.clip.shrink(8.0))
                    });
                    Anchors::perimeter(visible, edges)
                } else {
                    Anchors::point(visible.center())
                };
                labels.push((p.index, p.style, anchors));
                label_seen.insert(&p.key);
            }
            if !pulse_shapes.is_empty() {
                pulses.push((p.index, tessellate_mesh(ctx, &key, pulse_shapes)));
            }
        }
        selected_outline.append(&mut alert_shapes);
        Pane {
            mesh: std::sync::Arc::new(tessellate_mesh(ctx, &key, selected_outline)),
            other: std::sync::Arc::new(tessellate_mesh(ctx, &key, other_shapes)),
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
        design: AlertStyle,
        selected_warning: Option<(&str, Option<DateTime<Utc>>)>,
        occupied: &[Rect],
        clock: (Option<wxdata::tz::Tz>, DateTime<Utc>),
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
            design,
            selected_warning: selected_warning.map(|(id, issued)| (id.to_owned(), issued)),
        };
        if self.panes.get(&pane).is_none_or(|p| p.key != key) {
            // No frame reuses this screen-space mesh once the camera moves. Drop it
            // before allocating its replacement on a memory-constrained display.
            if crate::family_hub() { self.panes.remove(&pane); }
            let built = self.build(ui.ctx(), key, features, clock.1);
            self.panes.insert(pane, built);
        }
        // Only the overlay shader applies fill opacity. Keep all map annotations at full strength.
        let cached = &self.panes[&pane];
        let painter = ui.painter().with_clip_rect(clip);
        if !cached.other.is_empty() { painter.add(Shape::Mesh(cached.other.clone())); }
        // Keep the cased boundary stationary over the animated accent.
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
        if !cached.mesh.is_empty() { painter.add(Shape::Mesh(cached.mesh.clone())); }
        let mut taken = occupied.to_vec();
        if design == AlertStyle::Index {
            let entries = cached.labels.iter().rev().filter_map(|&(i, s, anchors)| {
                let f = &features[i];
                is_alert_polygon(f.kind).then_some((f, s, anchors))
            });
            broadcast::index_labels(&painter, clip, entries, &mut taken);
        }
        // Keep repeated bulletins from obscuring the map at national and regional
        // scales. Only count successful placements, and always try emergencies.
        let per_event = if cam.zoom < INDIVIDUAL_LABEL_ZOOM { 1 } else { 2 };
        let limit = (clip.area() / 80_000.0).ceil() as usize;
        let mut shown = Vec::new();
        for &(i, s, p) in cached.labels.iter().rev() {
            let f = &features[i];
            if Rim::new(f.kind, scale).is_none() {
                label(&painter, clip, p.center(), &f.title, s, &mut taken);
                continue;
            }
            if matches!(design, AlertStyle::Index | AlertStyle::Halo) { continue; }
            let limited = cam.zoom < UNLIMITED_BANNER_ZOOM && !s.emergency;
            let title = f.title.as_str();
            if limited && (shown.len() >= limit
                || shown.iter().filter(|&&t| t == title).count() >= per_event)
            {
                continue;
            }
            if broadcast::styled_banner(&painter, clip, p, f, s, clock, &mut taken, design) && limited {
                shown.push(title);
            }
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
    fn close_zoom_clears_alert_interiors_and_restores_the_saved_strength() {
        for percent in [0, 25, 57, 100, 255] {
            let saved = f32::from(percent.min(100)) / 100.0;
            let opacity = |zoom| alert_fill_opacity(percent, zoom, AlertStyle::DEFAULT_FADE_ZOOM);
            assert_eq!(opacity(4.5), saved);
            assert_eq!(opacity(6.35), saved);
            assert_eq!(opacity(6.85), saved * 0.5);
            assert_eq!(opacity(7.35), 0.0);
            assert_eq!(opacity(7.357643), 0.0);
            assert_eq!(opacity(9.504), 0.0);
            assert_eq!(opacity(16.0), 0.0);
            assert_eq!(opacity(6.0), saved);
            for end in [4.0, 9.65, 16.0] {
                assert_eq!(alert_fill_opacity(percent, end - 1., end), saved);
                assert_eq!(alert_fill_opacity(percent, end - 0.5, end), saved * 0.5);
                assert_eq!(alert_fill_opacity(percent, end, end), 0.);
            }
        }
    }

    #[test]
    fn changing_alert_appearance_keeps_source_and_non_alert_layers_intact() {
        use crate::render::mercator::Camera;
        use std::sync::Arc;
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 600.));
        let cam = Camera::at_lonlat(0.5, 0.5, 8.);
        let mut warning = feature(FeatureKind::Warning);
        warning.title = "Flood Warning".into();
        let mut statement = feature(FeatureKind::Statement);
        statement.title = "Statement".into();
        let features = [warning, statement];
        let mut cache = Cache::default();
        let draw = |cache: &mut Cache, design| {
            let frame = ctx.run_ui(Default::default(), |ui| {
                cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1., design,
                    None, &[], (None, Utc::now()), |_| 0.);
            });
            frame.shapes.into_iter().filter_map(|shape| match shape.shape {
                Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            }).collect::<Vec<_>>()
        };
        let labels = draw(&mut cache, AlertStyle::Veil);
        assert!(labels.iter().any(|s| s == "Flood Warning"));
        assert!(labels.iter().any(|s| s == "Statement"));
        let original = cache.panes[&0].mesh.clone();
        let other = cache.panes[&0].other.clone();
        assert!(!other.is_empty());
        assert_eq!(draw(&mut cache, AlertStyle::Veil), labels);
        assert!(Arc::ptr_eq(&original, &cache.panes[&0].mesh));
        assert!(Arc::ptr_eq(&other, &cache.panes[&0].other));
        assert_eq!(draw(&mut cache, AlertStyle::Halo), ["Statement"]);
        assert!(!Arc::ptr_eq(&original, &cache.panes[&0].mesh));
        for style in AlertStyle::ALL {
            draw(&mut cache, style);
            assert!(!cache.panes[&0].mesh.is_empty(), "{style:?}");
        }
        assert_eq!(cache.prepared.len(), features.len());
        assert_eq!(draw(&mut cache, AlertStyle::Veil), labels);
    }

    #[test]
    fn clock_edges_and_fills_follow_the_displayed_frame() {
        let mut f = feature(FeatureKind::Warning);
        let end = DateTime::from_timestamp(1_600_000_000, 0).unwrap();
        f.alert = Some(serde_json::from_value(serde_json::json!({
            "id": "fixture", "event": "Flood Warning", "headline": "Flood Warning",
            "area": "Fixture", "description": "", "instruction": "", "expires": end
        })).unwrap());
        for (seconds, soon) in [(901, false), (900, true), (1, true), (0, false), (-1, false)] {
            let when = end - chrono::Duration::seconds(seconds);
            assert_eq!(expires_soon(&f, when), soon);
            assert_eq!(map_style(&f, AlertStyle::Clock, when).unwrap().fill, if soon { 41 } else { 0 });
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
                cache.draw(ui, pane, generation, Features([&features, &[], &[]]), clip, cam, 1.0,
                    AlertStyle::default(), None, &[], (None, Utc::now()), |_| 0.0);
            })
        };
        draw(&mut cache, 1, cam, 0);
        let wide = draw(&mut cache, 1, cam, 0);
        let labels: Vec<_> = wide.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        }).collect();
        assert_eq!(labels, ["TORNADO EMERGENCY", "Wind Advisory"], "national labels respect alert priority");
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
        assert_eq!(cache.panes[&1].labels.len(), 4, "regional views include advisory labels");
        assert!(local.shapes.iter().any(|shape| matches!(&shape.shape,
            Shape::Text(text) if text.galley.text() == "MD 1248")), "compact discussion ID on the perimeter");
        draw(&mut cache, 1, Camera::at_lonlat(-98.0, 35.0, 9.0), 1);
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
            cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1.0, AlertStyle::default(), None, &[], (None, Utc::now()), |_| 0.0);
        });
        let mesh = cache.panes[&0].other.clone();
        let start = std::time::Instant::now();
        for _ in 0..5 {
            let _ = ctx.run_ui(Default::default(), |ui| {
                cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1.0, AlertStyle::default(), None, &[], (None, Utc::now()), |_| 0.0);
            });
        }
        eprintln!("1,000 polygon parts, five CPU paint passes: original {:?}, cached {:?} (not full browser frame time)",old,start.elapsed());
        assert!(std::sync::Arc::ptr_eq(&mesh, &cache.panes[&0].other));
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
            assert_eq!(style(&tornado).unwrap().rgb, [243, 162, 255]);
            tornado.title = "Severe Thunderstorm Watch 0639".into();
            assert_eq!(style(&tornado).unwrap().rgb, [255, 226, 108]);
        }
        assert_eq!(md.rgb, wxdata::spc::DISCUSSION_RGB);
        assert_eq!(md.fill, 0);
        assert!(md.mesoscale);
        assert!(md.dash.is_none());
        assert_eq!(warning.fill, 20);
        assert_eq!(watch.fill, 8);
        assert!(style(&feature(FeatureKind::Outlook)).is_none());
        let mut flood = feature(FeatureKind::Warning);
        flood.title = "Flood Warning".into();
        assert_eq!(style(&flood).unwrap().rgb, [69, 236, 173]);
        flood.title = "Flash Flood Warning".into();
        assert_eq!(style(&flood).unwrap().rgb, [69, 236, 173]);
        flood.title = "Severe Thunderstorm Warning".into();
        assert_eq!(style(&flood).unwrap().rgb, [255, 222, 80]);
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
            [117, 206, 255]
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
        assert_eq!(tornado.rgb, [255, 82, 87]);
        assert_eq!(tornado.fill, 20);
        alert.alert.as_mut().unwrap().headline = "Tornado Emergency".into();
        let emergency = style(&alert).unwrap();
        assert!(emergency.emergency);
        assert_eq!(emergency.rgb, [255, 47, 225]);
        assert_eq!(emergency.fill, 20);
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
                        cache.draw(ui, 0, 1, Features([&pair, &[], &[]]), clip, cam, 1.0, AlertStyle::default(), None, &[], (None, Utc::now()), |_| 0.0);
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
        assert_eq!(crate::geo::simplify_contour(vec![a, z, b, c, a], 1.5), [a, b, c, a]);
        let tiny = vec![a, egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0), a];
        assert_eq!(crate::geo::simplify_contour(tiny.clone(), 1.5), tiny);
    }

    #[test]
    fn broadcast_patterns_keep_gaps_across_short_edges_and_a_solid_warning_guide() {
        let pts = (0..=20).map(|i| egui::pos2(i as f32, 0.0)).collect::<Vec<_>>();
        let paint = |kind| {
            let mut shapes = Vec::new();
            contour_paths(&mut shapes, pts.windows(2).map(|p| [p[0], p[1]]),
                cased_strokes(2.9, Color32::YELLOW, 1.0), Rim::new(kind, 1.0).map(|r| (r, AlertStyle::Broadcast, false)), 1.5, None);
            shapes
        };
        for kind in [FeatureKind::Watch, FeatureKind::WatchBox] {
            let shapes = paint(kind);
            assert!(matches!(&shapes[..], [
                Shape::LineSegment { stroke: casing, .. }, Shape::LineSegment { .. },
                Shape::LineSegment { points: first, stroke }, Shape::LineSegment { points: second, .. }
            ] if casing.color == INK && stroke.color == Color32::YELLOW
                && first == &[pts[0], pts[12]] && second == &[pts[18], pts[20]]));
        }
        let dots = paint(FeatureKind::Advisory);
        assert_eq!(dots.len(), 8);
        for (i, dot) in dots.iter().enumerate() {
            let Shape::Circle(dot) = dot else { panic!("expected advisory dot") };
            assert_eq!(dot.fill, if i < 4 { INK } else { Color32::YELLOW });
            assert!((dot.center.x - (i % 4) as f32 * 5.2).abs() < 0.01);
        }
        let warning = paint(FeatureKind::Warning);
        assert_eq!(warning.len(), 3);
        for path in warning {
            assert!(matches!(path, Shape::Path(p) if p.points == [pts[0],pts[20]]));
        }
    }

    #[test]
    fn broadcast_nameplates_use_bulletin_times_when_available_including_on_small_screens() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(355.0, 500.0));
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let mut f = feature(FeatureKind::Warning);
        f.title = "Severe Thunderstorm Warning".into();
        f.alert = Some(serde_json::from_value(serde_json::json!({
            "id":"test", "event":f.title, "headline":"Test", "area":"Test",
            "description":"", "instruction":""
        })).unwrap());
        for (expiry, ends, legacy, expected) in [
            (Some(30), Some(10), Some(10), Some(30)),
            (None, Some(10), None, Some(10)),
            (None, None, Some(15), Some(15)),
            (None, None, None, None),
            (Some(1600), None, None, Some(1600)),
        ] {
            let time = |minutes| now + chrono::Duration::minutes(minutes);
            let info = f.alert.as_mut().unwrap();
            info.expires = legacy.map(time);
            info.timing = (expiry.is_some() || ends.is_some()).then(|| wxdata::overlay::AlertTiming {
                expires: expiry.map(time), ends: ends.map(time), ..Default::default()
            });
            let output = ctx.run_ui(Default::default(), |ui| {
                let mut taken = Vec::new();
                assert!(broadcast::banner(ui.painter(), clip, Anchors::point(clip.center()), &f, style(&f).unwrap(),
                    (None, now), &mut taken));
                assert!(clip.contains_rect(taken[0]));
            });
            let texts: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect();
            assert_eq!(texts[0], "SEVERE T-STORM WARNING");
            let stamp = expected.map(|minutes| if minutes >= 1440 {
                crate::timefmt::fmt_date_clock(time(minutes), None)
            } else { crate::timefmt::fmt_clock(time(minutes), None, false) });
            assert_eq!(texts.get(1).copied(), stamp.as_deref());
        }
    }

    #[test]
    fn zoom_limits_repeated_labels_without_dropping_polygons() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(1350.0, 920.0));
        let alerts = [-1.05, 0.0, 1.05].map(|offset| {
            let mut a = feature(FeatureKind::Warning);
            a.title = "Winter Storm Warning".into();
            a.detail = format!("Bulletin {offset}");
            for point in &mut a.rings[0] { point[1] += offset; }
            a
        });
        let mut cache = Cache::default();
        for (style, label) in [
            (AlertStyle::Veil, "Winter Storm Warning"),
            (AlertStyle::Broadcast, "WINTER STORM WARNING"),
        ] {
            for (zoom, expected) in [(5.0, 1), (7.75, 2), (8.5, 3)] {
                let cam = crate::render::mercator::Camera::at_lonlat(0.5, 0.5, zoom);
                let output = ctx.run_ui(Default::default(), |ui| {
                    cache.draw(ui, 0, 1, Features([&alerts, &[], &[]]), clip, cam, 1.0,
                        style, None, &[], (None, Utc::now()), |_| 0.0);
                });
                assert_eq!(cache.panes[&0].labels.len(), alerts.len());
                assert_eq!(output.shapes.iter().filter(|s| matches!(&s.shape,
                    Shape::Text(t) if t.galley.text() == label)).count(), expected, "{style:?} at zoom {zoom}");
            }
        }
    }

    #[test]
    fn broadcast_labels_move_clear_of_the_selected_radar() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let cam = crate::render::mercator::Camera::at_lonlat(0.5, 0.5, 8.0);
        let mut alert = feature(FeatureKind::Warning);
        alert.title = "Tornado Warning".into();
        let alerts = [alert];
        let mut cache = Cache::default();
        let mut draw = |badge: Option<Rect>| {
            let mut rects = Vec::new();
            let _ = ctx.run_ui(Default::default(), |ui| {
                rects = cache.draw(ui, 0, 1, Features([&alerts, &[], &[]]), clip, cam,
                    1.0, AlertStyle::Broadcast, None, badge.as_slice(), (None, Utc::now()), |_| 0.0);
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
                cache.draw(ui, 0, 1, Features([&pair, &[], &[]]), clip, cam, 1.0, AlertStyle::default(), None, &[], (None, Utc::now()), |_| 0.0);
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
    fn broadcast_alert_perimeters_preserve_hazard_tiers_at_both_map_scales() {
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
        for (event, width, fill) in [("Severe Thunderstorm Warning", 4.5, 20), ("Tornado Warning", 5.0, 20),
            ("Flash Flood Warning", 4.5, 20), ("Flood Warning", 4.0, 20), ("Freeze Warning", 4.0, 20),
            ("Winter Storm Warning", 4.0, 20), ("High Wind Warning", 4.0, 20)] {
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
                cache.draw(ui, 0, 1, Features([&features, &[], &[]]), clip, cam, 1.0, AlertStyle::default(), selected, &[], (None, Utc::now()), |alert| {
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
        let colors = [[69, 236, 173], [255, 222, 80], [255, 82, 87], [255, 47, 225]];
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
            assert_eq!(dash, match kind {
                FeatureKind::Watch | FeatureKind::WatchBox => (12.0, 6.0),
                FeatureKind::Advisory => (0.3, 4.9),
                _ => (1.5, 5.0),
            });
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
