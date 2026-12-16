//! Saved-place appearance and matching samples for the Places panel.
use super::{
    lean_chrome::colors::{choice, choice_label},
    HookEchoApp,
};
use crate::render::mercator::{lonlat_to_world, Camera};
use crate::settings::{Marker, PlaceStyle};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui,
};
use egui_phosphor::regular as ph;

const DARK: Color32 = Color32::from_rgb(10, 23, 36);
const WHITE: Color32 = Color32::from_rgb(244, 250, 255);

impl PlaceStyle {
    fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Halo => "Halo",
            Self::Pin => "Pin",
            Self::Tile => "Tile",
            Self::Minimal => "Minimal",
        }
    }

    fn accent(self) -> Color32 {
        match self {
            Self::Classic => Color32::from_rgba_unmultiplied(203, 210, 204, 196),
            Self::Halo => Color32::from_rgb(97, 202, 255),
            Self::Pin | Self::Tile => Color32::from_rgb(255, 188, 115),
            Self::Minimal => WHITE,
        }
    }

    // The Pin's point is the true coordinate. Its raised head is also tappable.
    pub(super) fn center(self, anchor: Pos2) -> Pos2 {
        if self == Self::Pin {
            anchor - vec2(0., 16.)
        } else {
            anchor
        }
    }

    fn marker_accent(self, glyph: &str, home: bool) -> Color32 {
        if home {
            self.accent()
        } else {
            match glyph {
                ph::BRIEFCASE => Color32::from_rgb(197, 172, 255),
                ph::STAR => Color32::from_rgb(255, 220, 100),
                ph::CAR => Color32::from_rgb(255, 154, 178),
                _ => Color32::from_rgb(127, 228, 235),
            }
        }
    }

    fn marker(
        self,
        painter: &Painter,
        anchor: Pos2,
        glyph: &'static str,
        home: bool,
        photo: Option<egui::TextureId>,
    ) {
        let p = self.center(anchor);
        let accent = self.marker_accent(glyph, home);
        let edge = Stroke::new(1.8, DARK);
        let (ink, size) = match self {
            Self::Halo => {
                painter.circle_filled(p, 16., accent.gamma_multiply(0.22));
                painter.circle(p, 13., DARK, Stroke::new(1.8, accent));
                (accent, 18.)
            }
            Self::Pin => {
                let tip = [p + vec2(-9., 7.), anchor, p + vec2(9., 7.)];
                painter.add(Shape::convex_polygon(tip.to_vec(), accent, edge));
                painter.circle(p, 12.5, accent, edge);
                painter.add(Shape::convex_polygon(tip.to_vec(), accent, Stroke::NONE));
                (DARK, 17.)
            }
            Self::Tile => {
                let tile = Rect::from_center_size(p, vec2(25., 25.));
                painter.rect(tile.expand(1.), 7, accent, edge, StrokeKind::Inside);
                painter.rect_filled(tile.shrink(2.), 5, DARK);
                (WHITE, 17.)
            }
            Self::Minimal => {
                painter.circle(p, 10., accent, edge);
                (DARK, 14.)
            }
            Self::Classic => {
                painter.circle(
                    p,
                    13.,
                    Color32::from_rgb(40, 107, 195),
                    Stroke::new(1.5, Color32::from_rgb(189, 232, 255)),
                );
                (Color32::WHITE, 16.)
            }
        };
        if let Some(id) = photo {
            let radius = if self == Self::Minimal { 8. } else { 10. };
            photo_disc(painter, id, p, radius);
        } else {
            painter.text(
                p,
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(size),
                ink,
            );
        }
    }

    /// Use the same bearings in the sample and on the map. No area fill obscures weather.
    fn ring(self, accent: Color32, mut draw: impl FnMut(f64, f64, &[Stroke])) {
        let edge = Stroke::new(4., Color32::from_rgba_unmultiplied(13, 23, 32, 186));
        let (count, degrees, strokes): (u32, f64, &[Stroke]) = match self {
            Self::Classic => (4, 50., &[edge, Stroke::new(1.6, accent)]),
            Self::Halo => (
                1,
                360.,
                &[
                    Stroke::new(7., accent.gamma_multiply(0.2)),
                    edge,
                    Stroke::new(1.8, accent),
                ],
            ),
            Self::Pin => (16, 14., &[edge, Stroke::new(2.2, accent)]),
            Self::Tile => (4, 74., &[Stroke::new(5., DARK), Stroke::new(2., accent)]),
            Self::Minimal => (8, 28., &[Stroke::new(3., DARK), Stroke::new(1.2, accent)]),
        };
        let step = 360. / count as f64;
        for i in 0..count {
            draw((step - degrees) * 0.5 + i as f64 * step, degrees, strokes);
        }
    }
}

fn photo_disc(painter: &Painter, id: egui::TextureId, center: Pos2, radius: f32) {
    painter.add(
        egui::epaint::RectShape::filled(
            Rect::from_center_size(center, egui::Vec2::splat(radius * 2.)),
            egui::CornerRadius::same(radius as u8),
            Color32::WHITE,
        )
        .with_texture(id, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))),
    );
}

impl HookEchoApp {
    pub(super) fn place_style_picker(&mut self, ui: &mut Ui) {
        use PlaceStyle::*;
        let current = self.settings.place_style;
        let mut picked = current;
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
        let map = self.views[self.active].basemap;
        for row in [[Halo, Pin], [Tile, Minimal]] {
            ui.horizontal(|ui| {
                for style in row {
                    let selected = current == style;
                    let (rect, response) = choice(
                        ui,
                        vec2(width, 120.),
                        selected,
                        &format!("Place style: {}", style.label()),
                    );
                    if response.clicked() {
                        picked = style;
                    }
                    let sample =
                        Rect::from_min_size(rect.min + vec2(5., 5.), vec2(width - 10., 82.));
                    crate::ui::basemap_picker::preview(ui, &mut self.tiles, sample, map);
                    let painter = ui.painter_at(sample);
                    let home = sample.center();
                    let r = (sample.width() * 0.22).min(32.);
                    style.ring(style.accent(), |start, span, strokes| {
                        let points: Vec<_> = bearings(start, span)
                            .map(|angle| {
                                home + egui::Vec2::angled((angle as f32 - 90.).to_radians()) * r
                            })
                            .collect();
                        for &stroke in strokes {
                            painter.add(Shape::line(points.clone(), stroke));
                        }
                    });
                    let x = (sample.width() * 0.36).min(sample.width() * 0.5 - 16.);
                    let dy = if style == Pin { 9. } else { 0. };
                    style.marker(&painter, home, ph::HOUSE, true, None);
                    style.marker(
                        &painter,
                        home + vec2(-x, dy - 14.),
                        ph::BRIEFCASE,
                        false,
                        None,
                    );
                    style.marker(&painter, home + vec2(x, dy + 14.), ph::MAP_PIN, false, None);
                    choice_label(ui, rect, rect.bottom() - 17., style.label(), selected);
                }
            });
        }
        let (rect, response) = choice(
            ui,
            vec2(ui.available_width(), 44.),
            current == Classic,
            "Place style: Classic",
        );
        choice_label(
            ui,
            rect,
            rect.center().y,
            Classic.label(),
            current == Classic,
        );
        if response.clicked() {
            picked = Classic;
        }
        if picked != current {
            self.settings.place_style = picked;
            self.settings_checked = None;
            self.request_settings_save();
            ui.ctx().request_repaint();
        }
    }
}

fn bearings(start: f64, span: f64) -> impl Iterator<Item = f64> {
    let steps = (span / 2.5).ceil() as usize;
    (0..=steps).map(move |i| start + span * i as f64 / steps as f64)
}

// Use identical world copies and distances for shield placement and marker drawing.
pub(super) fn place_projection(cam: &Camera, map: Rect) -> impl Fn(f64, f64) -> Pos2 + '_ {
    let (center_lon, _) = crate::render::mercator::world_to_lonlat(cam.center.0, cam.center.1);
    move |lon, lat| {
        let lon = wxdata::overlay::longitude_near(lon, center_lon);
        let (x, y) = cam.world_to_screen(lonlat_to_world(lon, lat), (map.width(), map.height()));
        map.min + vec2(x, y)
    }
}

pub(super) fn watch_radius_km(m: &Marker) -> Option<f64> {
    (m.alert_radius_mi.is_finite() && m.alert_radius_mi > 0.)
        .then_some(m.alert_radius_mi * crate::geo::KM_PER_MILE)
}

impl HookEchoApp {
    pub(super) fn paint_saved_places(
        &self,
        painter: &Painter,
        cam: &Camera,
        map: Rect,
        idx: usize,
        pressure_bounds: &[Rect],
    ) {
        if self.settings.markers.is_empty() {
            return;
        }
        let style = self.settings.place_style;
        let classic = style == PlaceStyle::Classic;
        let project = place_projection(cam, map);
        let positions = self.settings.markers.iter().filter_map(|m| {
            let p = project(m.lon, m.lat);
            if !map.contains(p) {
                return None;
            }
            let glyph = crate::ui::marker_window::builtin_icon(m.icon.as_deref(), m.home);
            Some((m, p, glyph, watch_radius_km(m)))
        });
        // Draw all watch rings underneath the symbols, including nearby places.
        let mut occupied = pressure_bounds.to_vec();
        for (m, p, glyph, radius) in positions.clone() {
            occupied.push(Rect::from_center_size(style.center(p), vec2(28., 28.)));
            if let Some(km) = radius {
                let origin = [m.lon, m.lat];
                let [lon, lat] = crate::geo::destination_point(origin, 90., km);
                let r = p.distance(project(lon, lat));
                if r > 4. && r < 4000. {
                    let accent = style.marker_accent(glyph.unwrap_or(ph::MAP_PIN), m.home);
                    style.ring(accent, |start, span, strokes| {
                        let arc: Vec<_> = bearings(start, span)
                            .map(|angle| crate::geo::destination_point(origin, angle, km))
                            .collect();
                        for &stroke in strokes {
                            crate::geo::paint_path(painter, cam, map, &arc, stroke);
                        }
                    });
                }
            }
        }
        for (m, p, glyph, radius) in positions {
            let photo = m
                .icon
                .as_ref()
                .and_then(|n| self.marker_icon_tex.get(n))
                .and_then(|t| t.as_ref())
                .map(|tex| tex.id());
            let distance = radius.map(|km| crate::geo::fmt_distance(km, self.metric_in(idx), 0));
            if !classic {
                style.marker(painter, p, glyph.unwrap_or(ph::MAP_PIN), m.home, photo);
            } else if let Some(id) = photo {
                let r = crate::ui::marker_window::ICON_D / 2.;
                photo_disc(painter, id, p, r);
                painter.circle_stroke(p, r, Stroke::new(1.5, Color32::from_white_alpha(230)));
            } else if let Some(icon) = glyph {
                style.marker(painter, p, icon, m.home, None);
            } else {
                let col = crate::theme::accent(self.settings.theme);
                painter.circle(p, 4., col, Stroke::new(1.5, Color32::WHITE));
            }
            style.place_label(painter, map, p, m, distance, &mut occupied);
        }
    }
}

impl PlaceStyle {
    fn place_label(
        self,
        painter: &Painter,
        map: Rect,
        anchor: Pos2,
        marker: &Marker,
        distance: Option<String>,
        occupied: &mut Vec<Rect>,
    ) {
        let home = marker.home;
        let label = if home { "Home" } else { marker.name.trim() };
        if label.is_empty() {
            return;
        }
        // A long business name or address must never push the distance off the label.
        let classic = self == Self::Classic;
        let font = FontId::proportional(if classic { 11. } else { 12. });
        let suffix =
            distance.map(|d| painter.layout_no_wrap(format!(" · {d}"), font.clone(), WHITE));
        let suffix_width = suffix.as_ref().map_or(0., |s| s.size().x);
        let mut job = egui::text::LayoutJob::simple_singleline(label.into(), font, WHITE);
        let width = (map.width() * 0.5).min(154.);
        job.wrap = egui::text::TextWrapping::truncate_at_width((width - suffix_width).max(24.));
        let text = painter.layout_job(job);
        let size = text.size() + vec2(12. + suffix_width, 6.);
        if let Some(area) = label_area(map, self.center(anchor), size, home, occupied) {
            if classic {
                painter.rect_filled(area, 3, Color32::from_rgb(20, 31, 42));
            } else {
                let color = if home {
                    self.accent()
                } else {
                    Color32::from_rgb(82, 103, 123)
                };
                painter.rect(area, 6, DARK, Stroke::new(1., color), StrokeKind::Inside);
            }
            if let Some(suffix) = suffix {
                painter.galley(area.min + vec2(6. + text.size().x, 3.), suffix, WHITE);
            }
            painter.galley(area.min + vec2(6., 3.), text, WHITE);
            occupied.push(area.expand(2.));
        }
    }
}

fn label_area(map: Rect, p: Pos2, size: egui::Vec2, home: bool, occupied: &[Rect]) -> Option<Rect> {
    let dx = vec2(17. + size.x * 0.5, 0.);
    let dy = vec2(0., 18. + size.y * 0.5);
    let options = if home {
        [dy, -dy, dx, -dx]
    } else {
        [dx, -dx, dy, -dy]
    };
    if size.x > map.width() || size.y > map.height() {
        return None;
    }
    let bounds = map.shrink2(size * 0.5);
    options.into_iter().find_map(|offset| {
        // Slide parallel to the edge only. A label must never slide onto its own icon.
        let mut center = p + offset;
        if offset.x == 0. {
            center.x = center.x.clamp(bounds.left(), bounds.right());
        } else {
            center.y = center.y.clamp(bounds.top(), bounds.bottom());
        }
        let rect = Rect::from_center_size(center, size);
        (map.contains_rect(rect) && !occupied.iter().any(|other| other.intersects(rect)))
            .then_some(rect)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_place_rings_use_each_radius_and_keep_the_distance_visible() {
        let markers: Vec<Marker> = serde_json::from_str(
            r#"[
            {"name":"House","home":true,"lat":33,"lon":-96,"alert_radius_mi":5},
            {"name":"Work","icon":"builtin:work","lat":33,"lon":-96.1,"alert_radius_mi":10},
            {"name":"A long address that needs truncation on the map","lat":33.1,"lon":-96}
        ]"#,
        )
        .unwrap();
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let map = Rect::from_min_size(Pos2::ZERO, vec2(300., 350.));
            let mut occupied = Vec::new();
            for (i, marker) in markers.iter().enumerate() {
                let distance =
                    watch_radius_km(marker).map(|km| crate::geo::fmt_distance(km, false, 0));
                PlaceStyle::Tile.place_label(
                    ui.painter(),
                    map,
                    pos2(75., 40. + 100. * i as f32),
                    marker,
                    distance,
                    &mut occupied,
                );
            }
        });
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if !t.galley.elided => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        for expected in ["Home", "Work", " · 5 mi", " · 10 mi", " · 20 mi"] {
            assert!(labels.contains(&expected), "{labels:?}");
        }
        let mut pin = markers[2].clone();
        for radius in [0., -1., f64::NAN, f64::INFINITY] {
            pin.alert_radius_mi = radius;
            assert_eq!(watch_radius_km(&pin), None);
        }
    }

    #[test]
    fn place_labels_move_away_from_map_edges_and_nearby_places() {
        let map = Rect::from_min_size(Pos2::ZERO, vec2(300., 200.));
        let point = pos2(274., 100.);
        let size = vec2(72., 22.);
        let left = label_area(map, point, size, false, &[]).unwrap();
        assert!(left.right() < point.x);
        let alternate = label_area(map, point, size, false, &[left]).unwrap();
        assert!(map.contains_rect(alternate));
        assert!(!left.intersects(alternate));
        let home = pos2(150., 100.);
        let below = label_area(map, home, size, true, &[]).unwrap();
        let next = label_area(map, home, size, true, &[below]).unwrap();
        assert!(below.top() > home.y && next.bottom() < home.y);
        let low = Rect::from_center_size(home + vec2(40., 22.), vec2(26., 26.));
        assert!(below.intersects(low));
        assert_eq!(label_area(map, home, size, true, &[low]), Some(next));
    }
}
