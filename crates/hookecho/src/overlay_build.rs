//! CPU tessellation of overlay features into GPU-ready triangles.
//!
//! Fills and outlines of the lon/lat [`GeoFeature`] polygons are projected to world space
//! and tessellated with lyon. Stroke width is set in world units for the current zoom, so
//! the app rebuilds this when the zoom bucket changes (feature counts are small).

use crate::render::mercator::lonlat_to_world;
use crate::render::OverlayVertex;
use crate::settings::AlertStyle;
use chrono::{DateTime, Utc};
use lyon::path::Path;
use lyon::tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, StrokeOptions, StrokeTessellator,
    StrokeVertex, VertexBuffers,
};
use wxdata::overlay::GeoFeature;
use wxdata::placefile::{PlaceItem, PlaceKind};

/// Tessellated overlay geometry ready for a single vertex+index draw.
#[derive(Default)]
pub struct OverlayGeom {
    pub vertices: Vec<OverlayVertex>,
    pub indices: Vec<u32>,
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn color(rgba: [u8; 4]) -> [f32; 4] {
    [
        srgb_to_linear(rgba[0]),
        srgb_to_linear(rgba[1]),
        srgb_to_linear(rgba[2]),
        rgba[3] as f32 / 255.0,
    ]
}

#[cfg(test)]
mod rainfall_border_tests {
    use super::*;
    use wxdata::overlay::FeatureKind;

    fn build_map_with_theme(features: &[GeoFeature], zoom: f64, theme: crate::settings::Theme, border: f32) -> OverlayGeom {
        build_map_with_alerts(features, zoom, theme, border, AlertStyle::default(), Utc::now())
    }

    fn square(title: &str) -> GeoFeature {
        GeoFeature {
            rings: vec![vec![[-98.0, 38.0], [-97.0, 38.0], [-97.0, 39.0], [-98.0, 39.0], [-98.0, 38.0]]],
            fill: [100, 180, 90, 60],
            stroke: [100, 180, 90, 220],
            kind: FeatureKind::Outlook,
            title: title.into(),
            detail: String::new(),
            alert: None,
        }
    }

    #[test]
    fn rainfall_border_control_does_not_change_other_outlooks() {
        let theme = crate::settings::Theme::Dark;
        let ero = square("ERO D1 MRGL");
        let off = build_map_with_theme(std::slice::from_ref(&ero), 6.0, theme, 0.0);
        let wide = build_map_with_theme(&[ero], 6.0, theme, 6.0);
        assert!(wide.indices.len() > off.indices.len());

        let spc = square("SPC D1 MRGL");
        let normal = build_map_with_theme(std::slice::from_ref(&spc), 6.0, theme, 0.0);
        let unchanged = build_map_with_theme(&[spc], 6.0, theme, 6.0);
        assert_eq!(normal.indices, unchanged.indices);
        assert_eq!(normal.vertices.len(), unchanged.vertices.len());
    }

    #[test]
    fn interactive_veil_and_broadcast_alerts_only_tint_the_interior_in_both_themes() {
        use crate::settings::Theme;
        for (kind, event) in [
            (FeatureKind::Warning, "Tornado Warning"),
            (FeatureKind::Warning, "Severe Thunderstorm Warning"),
            (FeatureKind::Warning, "Flash Flood Warning"),
            (FeatureKind::Watch, "Air Quality Watch"),
            (FeatureKind::WatchBox, "Tornado Watch"),
            (FeatureKind::Advisory, "Wind Advisory"),
        ] {
            let mut alert = square(event);
            alert.kind = kind;
            for theme in [Theme::Dark, Theme::HighContrast] {
                let (veil, broadcast) = match kind {
                    FeatureKind::Warning => (69, 20),
                    FeatureKind::Advisory => (46, 10),
                    _ => (29, 8),
                };
                let multiplier = if theme == Theme::HighContrast { 2 } else { 1 };
                for (style, alpha) in [(AlertStyle::Veil, veil), (AlertStyle::Broadcast, broadcast)] {
                    let mesh = build_map_with_alerts(std::slice::from_ref(&alert), 9.0, theme, 0.0, style, Utc::now());
                    assert!(!mesh.indices.is_empty(), "{event} needs a fill in {style:?}");
                    assert!(mesh.vertices.iter().all(|v| v.color[3] == (alpha * multiplier) as f32 / 255.0),
                        "{event} has only a fill in {style:?}, the map draws the outline");
                }
            }
        }
    }

    #[test]
    fn discussion_rim_fades_into_the_footprint_and_leaves_holes_clear() {
        use crate::settings::Theme;
        for zoom in [4.75, 9.0, 18.0] {
            let origin = lonlat_to_world(-81.0, 26.0);
            let wpp = 1.0 / (256.0 * 2f64.powf(zoom));
            let ring = |lo, hi| {
                [(lo, lo), (lo, hi), (hi, hi), (hi, lo), (lo, lo)]
                    .map(|(x, y)| {
                        let (lon, lat) = crate::render::mercator::world_to_lonlat(
                            origin.0 + x * wpp,
                            origin.1 + y * wpp,
                        );
                        [lon, lat]
                    })
                    .to_vec()
            };
            let mut md = square("Mesoscale Discussion MD 2478");
            md.kind = FeatureKind::MesoDiscussion;
            md.fill[3] = 0;
            // Same winding on purpose; both ring orientations occur in saved GeoJSON.
            md.rings = vec![ring(0.0, 100.0), ring(40.0, 60.0)];
            let features = std::slice::from_ref(&md);
            for theme in [Theme::Dark, Theme::HighContrast] {
                let meshes = [
                    build_map_with_theme(features, zoom, theme, 0.0),
                    build_with_theme(features, zoom, theme),
                ];
                for mesh in meshes {
                    let alpha_at = |x: f64, y: f64| {
                        mesh.indices
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .find_map(|tri| {
                                let edge = |a: usize, b: usize| {
                                    let [ax, ay] = mesh.vertices[tri[a] as usize].precise_world();
                                    let [bx, by] = mesh.vertices[tri[b] as usize].precise_world();
                                    (bx - ax) * (origin.1 + y * wpp - ay)
                                        - (by - ay) * (origin.0 + x * wpp - ax)
                                };
                                let sides = [edge(0, 1), edge(1, 2), edge(2, 0)];
                                (sides.iter().all(|v| *v >= 0.0) || sides.iter().all(|v| *v <= 0.0))
                                    .then(|| mesh.vertices[tri[0] as usize].color[3])
                            })
                            .unwrap_or(0.0)
                    };
                    let scale = f64::from(crate::theme::overlay_stroke_scale(theme));
                    let [trace, middle, inner] =
                        [0.8, 3.0, 6.0].map(|depth| alpha_at(depth * scale, 26.3));
                    assert!(
                        trace > middle && middle > inner && inner > 0.0,
                        "{zoom} {theme:?}: {trace}, {middle}, {inner}"
                    );
                    assert_eq!(alpha_at(-0.2, 26.3), 0.0, "no exterior halo");
                    assert_eq!(alpha_at(21.0, 26.3), 0.0, "clear interior");
                    assert_eq!(alpha_at(40.2, 51.0), 0.0, "no tint inside a hole");
                    assert_eq!(
                        alpha_at(39.2, 51.0),
                        trace,
                        "hole rim belongs to the footprint"
                    );
                }
            }
        }
    }

    #[test]
    fn alert_fill_tags_cover_both_date_line_copies_and_leave_other_layers_untouched() {
        let mut f = square("Pacific warning");
        f.rings = vec![vec![[179., 50.], [-179., 50.], [-179., 52.], [179., 52.]]];
        for kind in [FeatureKind::Warning, FeatureKind::Watch, FeatureKind::WatchBox,
                     FeatureKind::Advisory, FeatureKind::Statement, FeatureKind::Outlook] {
            f.kind = kind;
            let alert = !matches!(kind, FeatureKind::Statement | FeatureKind::Outlook);
            let mesh = |design| build_map_with_alerts(std::slice::from_ref(&f), 6.,
                crate::settings::Theme::Dark, 1., design, Utc::now());
            let veil = mesh(AlertStyle::Veil);
            assert!(!veil.vertices.is_empty());
            for v in &veil.vertices {
                let copy = v.precise_world()[0] < 0.5;
                let expected = match (alert, copy) {
                    (true, true) => OverlayVertex::ALERT_COPY,
                    (true, false) => OverlayVertex::ALERT_FILL,
                    (false, true) => 2.,
                    (false, false) => 0.,
                };
                assert_eq!(v.offset[2], expected, "{kind:?}");
            }
            assert_eq!(mesh(AlertStyle::Halo).indices.is_empty(), alert);
        }
    }

    #[test]
    fn date_line_mesh_has_two_short_planar_copies_and_one_globe_copy() {
        let mut f = square("Pacific warning");
        f.rings = vec![vec![[179.0, 50.0], [-179.0, 50.0], [-179.0, 52.0], [179.0, 52.0]]];
        let mesh = build(&[f], 6.0);
        assert!(!mesh.indices.is_empty());
        assert!(mesh.vertices.iter().any(|v| v.offset[2] == 2.0 && v.precise_world()[0] < 0.0));
        assert!(mesh.vertices.iter().any(|v| v.offset[2] == 0.0 && v.precise_world()[0] > 1.0));
        for tri in mesh.indices.as_chunks::<3>().0 {
            let x = |i| mesh.vertices[tri[i] as usize].precise_world()[0];
            assert!((x(0) - x(1)).abs() < 0.01 && (x(0) - x(2)).abs() < 0.01);
        }
    }

    #[test]
    fn street_zoom_polygons_keep_subpixel_vertices_and_stroke_width() {
        let origin = lonlat_to_world(139.75, 35.68);
        let wpp = 1.0 / (256.0 * 2f64.powi(20));
        let mut feature = square("Tiny polygon");
        feature.fill = [255, 255, 255, 255];
        feature.stroke = [255, 0, 0, 255];
        feature.rings = vec![[(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0), (0.0, 0.0)]
            .map(|(x, y)| {
                let (lon, lat) = crate::render::mercator::world_to_lonlat(origin.0 + x*wpp, origin.1 + y*wpp);
                [lon, lat]
            }).to_vec()];
        let mesh = build(&[feature], 20.0);
        assert!(!mesh.indices.is_empty());
        for vertex in &mesh.vertices {
            let world = vertex.precise_world();
            let px = [(world[0] - origin.0) / wpp, (world[1] - origin.1) / wpp];
            assert!(px.iter().all(|&p| (-0.81..=8.81).contains(&p)), "stroke exceeded 1.6px: {px:?}");
        }
        for expected in [[0.0, 0.0], [8.0, 0.0], [8.0, 8.0], [0.0, 8.0]] {
            assert!(mesh.vertices.iter().any(|vertex| {
                let world = vertex.precise_world();
                vertex.color[1] == 1.0 && ((world[0] - origin.0)/wpp - expected[0]).abs() < 0.001
                    && ((world[1] - origin.1)/wpp - expected[1]).abs() < 0.001
            }), "tessellation lost tiny polygon corner {expected:?}");
        }
    }
}

/// Build tessellated fills + outlines for `features` at `zoom` (normal theme).
pub fn build(features: &[GeoFeature], zoom: f64) -> OverlayGeom {
    build_with_theme(features, zoom, crate::settings::Theme::Dark)
}

/// Build tessellated fills + outlines for `features` at `zoom`, scaled by `theme`.
///
/// High-contrast (`Theme::HighContrast`) doubles the outline width and boosts fill/stroke
/// alphas via `crate::theme` so warning polygons remain legible against both imagery and
/// bright radar — driven from `theme.rs`, not hardcoded in the overlay.
pub fn build_with_theme(
    features: &[GeoFeature],
    zoom: f64,
    theme: crate::settings::Theme,
) -> OverlayGeom {
    build_polygons(features, zoom, theme, None, None)
}

/// Field Atlas paints interactive boundaries in screen space except for the discussion
/// rim, which shares one clipped mesh with the headless renderer.
/// Headless exports retain their existing complete GPU outlines.
pub(crate) fn build_map_with_alerts(
    features: &[GeoFeature], zoom: f64, theme: crate::settings::Theme, ero_border_px: f32,
    design: AlertStyle, reference: DateTime<Utc>,
) -> OverlayGeom {
    build_polygons(features, zoom, theme, Some((design, reference)), Some(ero_border_px))
}

fn build_polygons(
    features: &[GeoFeature], zoom: f64, theme: crate::settings::Theme,
    atlas: Option<(AlertStyle, DateTime<Utc>)>, ero_border_px: Option<f32>,
) -> OverlayGeom {
    let mut geom = OverlayGeom::default();
    let mut fill_tess = FillTessellator::new();
    let mut stroke_tess = StrokeTessellator::new();
    let scale = crate::theme::overlay_stroke_scale(theme);
    // ~1.6 px outline in world units at this zoom, scaled for high contrast.
    let stroke_w = (1.6 * scale as f64 / (256.0 * 2f64.powf(zoom))) as f32;
    let fill_opts = FillOptions::default().with_tolerance(stroke_w * 0.5);
    for f in features {
        let origin = f.rings.iter().flatten().next().map_or((0.0, 0.0), |p| lonlat_to_world(p[0], p[1]));
        let mut buf = VertexBuffers::new();
        if f.kind == wxdata::overlay::FeatureKind::MesoDiscussion {
            discussion_rim(f, origin, zoom, theme, &mut fill_tess, &mut buf);
        } else {
            let atlas_style = atlas.and_then(|(design, reference)| crate::field_atlas::map_style(f, design, reference));
            // Tag only interactive alert fills. Moving the slider needs just a camera
            // uniform change, even when the shared mesh also includes outlooks.
            let alert_fill = atlas.is_some() && crate::field_atlas::is_alert_polygon(f.kind);
            let offset = [0.0, 0.0, if alert_fill { OverlayVertex::ALERT_FILL } else { 0.0 }];
            if atlas_style.is_some_and(|style| style.fill == 0) {
                // Field Atlas draws the outline. Transparent fills need no GPU geometry.
                continue;
            }
            let path = feature_path(f, origin);
            let base_fill = atlas_style.map_or(f.fill, |s| [s.rgb[0], s.rgb[1], s.rgb[2], s.fill]);
            let (fill_rgba, stroke_rgba) = high_contrast_feature_colors(base_fill, f.stroke, theme);
            let fill = color(fill_rgba);
            let stroke = color(stroke_rgba);

            let _ = fill_tess.tessellate_path(
                &path,
                &fill_opts,
                &mut BuffersBuilder::new(&mut buf, |v: FillVertex| OverlayVertex::new([origin.0 + v.position().x as f64, origin.1 + v.position().y as f64], fill, offset)),
            );
            if atlas_style.is_none() {
                let ero = f.kind == wxdata::overlay::FeatureKind::Outlook && f.title.starts_with("ERO D");
                let border_px = if ero { ero_border_px.unwrap_or(1.6) } else { 1.6 };
                if border_px > 0.0 {
                    let width = (border_px * scale / (256.0 * 2f64.powf(zoom)) as f32).max(f32::MIN_POSITIVE);
                    let opts = StrokeOptions::default()
                        .with_line_width(width)
                        .with_tolerance(width * 0.5);
                    let _ = stroke_tess.tessellate_path(
                        &path,
                        &opts,
                        &mut BuffersBuilder::new(&mut buf, |v: StrokeVertex| OverlayVertex::new([origin.0 + v.position().x as f64, origin.1 + v.position().y as f64], stroke, [0.0; 3])),
                    );
                }
            }
        }
        // Only seam-crossing features need a second planar mesh. The globe already wraps.
        if let Some(copy) = f.bbox().and_then(|(west, _, east, _)| crate::geo::date_line_copy(west, east)) {
            let base = buf.vertices.len() as u32;
            buf.vertices.reserve(base as usize);
            for i in 0..base as usize {
                let vertex = buf.vertices[i];
                let [x, y] = vertex.precise_world();
                let copy_tag = if vertex.offset[2] == OverlayVertex::ALERT_FILL { OverlayVertex::ALERT_COPY } else { 2.0 };
                buf.vertices.push(OverlayVertex::new([x + copy, y], vertex.color, [0.0, 0.0, copy_tag]));
            }
            let count = buf.indices.len();
            buf.indices.reserve(count);
            for i in 0..count {
                buf.indices.push(buf.indices[i] + base);
            }
        }
        append(&mut geom, buf);
    }
    geom
}

/// Three disjoint inward bands leave the radar untouched on both sides of the rim.
fn discussion_rim(
    feature: &GeoFeature,
    origin: (f64, f64),
    zoom: f64,
    theme: crate::settings::Theme,
    tessellator: &mut FillTessellator,
    buffer: &mut VertexBuffers<OverlayVertex, u32>,
) {
    use i_overlay::core::fill_rule::FillRule;
    use i_overlay::float::simplify::SimplifyShape;
    use i_overlay::mesh::float::outline::offset::OutlineOffset;
    use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};

    let ppw = 256.0 * 2f64.powf(zoom);
    let contours: Vec<Vec<[f64; 2]>> = feature
        .rings
        .iter()
        .map(|ring| {
            wxdata::overlay::continuous_longitudes(ring, origin.0 * 360.0 - 180.0)
                .iter()
                .map(|&[lon, lat]| {
                    let (x, y) = lonlat_to_world(lon, lat);
                    [(x - origin.0) * ppw, (y - origin.1) * ppw]
                })
                .collect()
        })
        .collect();
    // GeoJSON and older saved geometry can wind either way. Normalize holes before
    // offsetting so their rims occupy the surrounding discussion footprint.
    let footprint = contours.simplify_shape(FillRule::EvenOdd);
    // A small discussion at continental zoom should still have a clear window.
    let bounds = contours.iter().flatten().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[left, top, right, bottom], &[x, y]| {
            [left.min(x), top.min(y), right.max(x), bottom.max(y)]
        },
    );
    let short_side = (bounds[2] - bounds[0]).min(bounds[3] - bounds[1]);
    let width_scale =
        f64::from(crate::theme::overlay_stroke_scale(theme)).min(short_side * 0.22 / 7.5);
    let mut outer = footprint.clone();
    for (depth, alpha, contrast_alpha) in [(1.7, 167, 245), (4.0, 65, 90), (7.5, 23, 32)] {
        if outer.is_empty() {
            break;
        }
        let inset = footprint
            .outline(&OutlineStyle::new(-depth * width_scale).line_join(LineJoin::Round(0.3)));
        let mut path = Path::builder();
        for ring in outer.iter().chain(&inset).flatten() {
            if let Some((first, rest)) = ring.split_first() {
                let point = |p: &[f64; 2]| lyon::math::point(p[0] as f32, p[1] as f32);
                path.begin(point(first));
                for p in rest {
                    path.line_to(point(p));
                }
                path.end(true);
            }
        }
        let [r, g, b] = wxdata::spc::DISCUSSION_RGB;
        let rgba = color([
            r,
            g,
            b,
            if crate::theme::is_high_contrast(theme) {
                contrast_alpha
            } else {
                alpha
            },
        ]);
        // Even-odd fill of the two nested perimeters yields only the band between them,
        // including where erosion splits a narrow peninsula or enlarges a hole.
        let _ = tessellator.tessellate_path(
            &path.build(),
            &FillOptions::even_odd(),
            &mut BuffersBuilder::new(&mut *buffer, |v: FillVertex| {
                let p = v.position();
                OverlayVertex::new(
                    [
                        origin.0 + f64::from(p.x) / ppw,
                        origin.1 + f64::from(p.y) / ppw,
                    ],
                    rgba,
                    [0.0; 3],
                )
            }),
        );
        outer = inset;
    }
}

/// Append tessellated placefile line/polygon geometry to `geom` (text/icons are drawn by the
/// egui painter). Items must be pre-filtered by threshold/time, and come paired with their
/// placefile's opacity (the Layer Manager's per-file dimmer). Line widths honor `zoom`.
pub fn append_placefiles(geom: &mut OverlayGeom, items: &[(&PlaceItem, f32)], zoom: f64) {
    append_placefiles_with_theme(geom, items, zoom, crate::settings::Theme::Dark)
}

/// Theme-aware variant: high-contrast doubles placefile line widths via `theme.rs`.
pub fn append_placefiles_with_theme(
    geom: &mut OverlayGeom,
    items: &[(&PlaceItem, f32)],
    zoom: f64,
    theme: crate::settings::Theme,
) {
    let mut fill_tess = FillTessellator::new();
    let mut stroke_tess = StrokeTessellator::new();
    let scale = crate::theme::overlay_stroke_scale(theme);
    let px = |w: f32| (w as f64 / (256.0 * 2f64.powf(zoom))) as f32;

    // World units per screen pixel at this zoom. `Object:` bodies are in pixels, and this is
    // what turns them into geometry — the overlay is retessellated when the zoom bucket changes,
    // so an anchored symbol keeps its size on screen instead of growing with the map.
    let world_per_px = 1.0 / (256.0 * 2f64.powf(zoom));
    for (item, opacity) in items {
        let color = |c: [u8; 4]| {
            let mut c = color(c);
            c[3] *= opacity;
            c
        };
        // Anchored (Object) coordinates are `[x_right, y_up]` pixel offsets; plain ones are
        // `[lon, lat]`. One closure so every statement below projects the same way.
        let project = |p: [f64; 2]| -> (f64, f64) {
            match item.anchor {
                Some([lon, lat]) => {
                    let (ax, ay) = lonlat_to_world(lon, lat);
                    (ax + p[0] * world_per_px, ay - p[1] * world_per_px)
                }
                None => lonlat_to_world(p[0], p[1]),
            }
        };
        match &item.kind {
            PlaceKind::Line {
                color: col,
                width,
                pts,
            } => {
                let stroke = color(*col);
                let origin = pts.first().map_or((0.0, 0.0), |p| project(*p));
                let mut b = Path::builder();
                let mut it = pts.iter().map(|&p| {
                    let (wx, wy) = project(p);
                    lyon::math::point((wx - origin.0) as f32, (wy - origin.1) as f32)
                });
                if let Some(first) = it.next() {
                    b.begin(first);
                    for p in it {
                        b.line_to(p);
                    }
                    b.end(false);
                }
                let path = b.build();
                let opts = StrokeOptions::default()
                    .with_line_width(px(*width * scale).max(px(1.0 * scale)))
                    .with_line_cap(lyon::path::LineCap::Round)
                    .with_line_join(lyon::path::LineJoin::Round);
                let mut buf: VertexBuffers<OverlayVertex, u32> = VertexBuffers::new();
                let _ = stroke_tess.tessellate_path(
                    &path,
                    &opts,
                    &mut BuffersBuilder::new(&mut buf, |v: StrokeVertex| OverlayVertex::new([origin.0 + v.position().x as f64, origin.1 + v.position().y as f64], stroke, [0.0; 3])),
                );
                append(geom, buf);
            }
            PlaceKind::Polygon { color: col, rings } => {
                let fill = color(*col);
                let origin = rings.iter().flatten().next().map_or((0.0, 0.0), |p| project(*p));
                let mut b = Path::builder();
                for ring in rings {
                    let mut it = ring.iter().map(|&p| {
                        let (wx, wy) = project(p);
                        lyon::math::point((wx - origin.0) as f32, (wy - origin.1) as f32)
                    });
                    if let Some(first) = it.next() {
                        b.begin(first);
                        for p in it {
                            b.line_to(p);
                        }
                        b.end(true);
                    }
                }
                let path = b.build();
                let opts = FillOptions::default();
                let mut buf: VertexBuffers<OverlayVertex, u32> = VertexBuffers::new();
                let _ = fill_tess.tessellate_path(
                    &path,
                    &opts,
                    &mut BuffersBuilder::new(&mut buf, |v: FillVertex| OverlayVertex::new([origin.0 + v.position().x as f64, origin.1 + v.position().y as f64], fill, [0.0; 3])),
                );
                append(geom, buf);
            }
            PlaceKind::Triangles { verts } => {
                // No tessellator: the file already emitted triangles, so these go straight into
                // the buffers.
                let base = geom.vertices.len() as u32;
                for (p, c) in verts {
                    let (wx, wy) = project(*p);
                    geom.vertices.push(OverlayVertex::new([wx, wy], color(*c), [0.0; 3]));
                }
                geom.indices.extend(0..verts.len() as u32);
                geom.indices
                    .iter_mut()
                    .rev()
                    .take(verts.len())
                    .for_each(|i| *i += base);
            }
            PlaceKind::Image { verts, .. } => {
                // Fallback until the textured path lands: translucent white triangles so the
                // placement is visible and hit-testable. The full textured quad will sample the
                // image via its UVs; this path only proves the geometry survived the parse.
                let base = geom.vertices.len() as u32;
                let col = {
                    let mut c = color([255, 255, 255, 160]);
                    c[3] *= *opacity;
                    c
                };
                for (p, _uv) in verts {
                    let (wx, wy) = project(*p);
                    geom.vertices.push(OverlayVertex::new([wx, wy], col, [0.0; 3]));
                }
                geom.indices.extend(0..verts.len() as u32);
                geom.indices
                    .iter_mut()
                    .rev()
                    .take(verts.len())
                    .for_each(|i| *i += base);
            }
            PlaceKind::Text { .. } | PlaceKind::Icon { .. } => {} // painter pass
        }
    }
}

/// Build a closed lyon path relative to a nearby origin, before narrowing to lyon's f32.
fn feature_path(f: &GeoFeature, origin: (f64, f64)) -> Path {
    let mut b = Path::builder();
    for ring in &f.rings {
        let ring = wxdata::overlay::continuous_longitudes(ring, origin.0 * 360.0 - 180.0);
        let mut pts = ring.iter().map(|&[lon, lat]| {
            let (wx, wy) = lonlat_to_world(lon, lat);
            lyon::math::point((wx - origin.0) as f32, (wy - origin.1) as f32)
        });
        if let Some(first) = pts.next() {
            b.begin(first);
            for p in pts {
                b.line_to(p);
            }
            b.end(true);
        }
    }
    b.build()
}

fn append(geom: &mut OverlayGeom, buf: VertexBuffers<OverlayVertex, u32>) {
    let base = geom.vertices.len() as u32;
    geom.vertices.extend(buf.vertices);
    geom.indices
        .extend(buf.indices.into_iter().map(|i| i + base));
}

fn high_contrast_feature_colors(
    fill: [u8; 4],
    stroke: [u8; 4],
    theme: crate::settings::Theme,
) -> ([u8; 4], [u8; 4]) {
    if crate::theme::is_high_contrast(theme) {
        let (fill_a, stroke_a) = crate::theme::warning_alpha_for(theme);
        // Keep the original RGB and scale the fill alpha by the same factor the warning fill gets
        // (45 -> 90, so 2x). Scaling rather than raising to a floor, because the fills are not all
        // meant to be equally visible: a watch box is stored at alpha 18 precisely so it reads as
        // a backdrop to the warnings drawn inside it. A floor of 90 erased that ordering and put
        // the watch at the same weight as the tornado warning on top of it.
        let scale = |a: u8, target: u8, from: u8| {
            (a as u16 * target as u16 / from as u16).min(255) as u8
        };
        let boosted_fill = [fill[0], fill[1], fill[2], scale(fill[3], fill_a, 45)];
        // Outlines are the one thing high contrast does raise outright — an edge is either legible
        // or it is not, and every feature here already stores its stroke near-opaque.
        let boosted_stroke = [stroke[0], stroke[1], stroke[2], stroke_a];
        (boosted_fill, boosted_stroke)
    } else {
        (fill, stroke)
    }
}

#[cfg(test)]
mod high_contrast_tests {
    use super::*;
    use crate::settings::Theme;

    #[test]
    fn high_contrast_brightens_fills_without_flattening_them() {
        // A watch box (alpha 18) and a warning polygon (alpha 45) as they are stored. High
        // contrast has to make both more visible and still leave the watch behind the warning —
        // raising every fill to a floor made them the same weight, which is the one thing a
        // backdrop must never do.
        let watch = high_contrast_feature_colors([230, 200, 30, 18], [230, 200, 30, 235], Theme::HighContrast);
        let warning = high_contrast_feature_colors([230, 40, 40, 45], [230, 40, 40, 235], Theme::HighContrast);
        assert_eq!(warning.0[3], 90, "the warning fill hits its high-contrast target");
        assert_eq!(watch.0[3], 36, "the watch fill is scaled by the same factor, not floored");
        assert!(watch.0[3] < warning.0[3]);
        // Outlines are raised outright, and the RGB is never touched.
        assert_eq!(watch.1[3], 255);
        assert_eq!(watch.0[..3], [230, 200, 30]);
    }

    #[test]
    fn an_ordinary_theme_changes_nothing() {
        let f = [230, 40, 40, 45];
        let s = [230, 40, 40, 235];
        assert_eq!(high_contrast_feature_colors(f, s, Theme::Dark), (f, s));
    }
}
