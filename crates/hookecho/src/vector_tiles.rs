//! Vector (MVT) basemap: fetch OpenFreeMap `.pbf` tiles, tessellate to GPU triangles via the
//! shared overlay pipeline, and extract place/road labels for the egui text pass.
//!
//! The tile template comes from the OpenFreeMap TileJSON at runtime (its snapshot segment
//! rotates, so it can't be hardcoded). Tiles are gzip-compressed; we sniff `0x1f 0x8b` and
//! gunzip. All fetch + decode + tessellate work runs on the tokio pool; the UI thread only
//! makes GPU buffers from the finished `(vertices, indices, labels)` triples.

use crate::basemap_style;
use crate::render::mercator::Camera;
use crate::render::{OverlayVertex, PendingVectorTile, TileId, VisibleTile};
use crate::tiles::tile_cover;
use lru::LruCache;
use lyon::path::Path;
use lyon::tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
};
use mvt_reader::feature::Value;
use mvt_reader::Reader;
use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

const TILEJSON_URL: &str = "https://tiles.openfreemap.org/planet";
pub(crate) mod identify;
const MAX_VECTOR_Z: u8 = 14;
/// How many tessellated vector tiles to keep on the GPU. Vertex buffers are a few hundred KB
/// each, so a phone gets a smaller resting set than a desktop.
const VECTOR_TILE_CACHE: usize = if cfg!(target_os = "android") { 96 } else { 256 };
const HUB_TILE_CACHE: usize = 48;
const HUB_VISIBLE_TILES: usize = 24;
const HUB_INFLIGHT: usize = 2;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; hookecho/0.0; +github.com/d4vid87/hookecho)";

// Fill layers in painter's-algorithm order (drawn after the background quad, before strokes).
const FILL_LAYERS: &[(&str, &str)] = &[
    ("landcover", "class"),
    ("landuse", "class"),
    ("park", "class"),
    ("water", "class"),
    // Buildings only exist in the tiles from z13 (checked against the OpenFreeMap tilejson), so
    // this costs nothing at the zooms most of the app is used at.
    ("building", "class"),
];
/// Stroke layers, drawn last (over the fills), in draw order.
///
/// `transportation` appears twice on purpose: the first pass lays the casings for every road, the
/// second lays the roads on top. Casing-then-road per feature would let the next road's casing
/// paint over the previous road.
const STROKE_LAYERS: &[(&str, &str, StrokePass)] = &[
    ("waterway", "", StrokePass::Road),
    ("aeroway", "class", StrokePass::Road),
    ("transportation", "class", StrokePass::Casing),
    ("transportation", "class", StrokePass::Road),
    ("boundary", "admin_level", StrokePass::Road),
];

// The Blue Map is primarily a radar canvas at regional scales. Keep its local-road and
// built-up-area detail for closer views, where it is useful for storm spotting.
fn blue_regional_detail_visible(layer: &str, class: &str, zoom: f64) -> bool {
    match (layer, class) {
        ("landuse", "residential" | "suburb" | "neighbourhood" | "commercial" | "industrial") => zoom >= 9.0,
        ("transportation", "primary") => zoom >= 7.5,
        ("transportation", "secondary") => zoom >= 9.0,
        ("transportation", "tertiary") => zoom >= 11.0,
        _ => true,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StrokePass {
    Casing,
    Road,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RoadShield {
    None,
    Interstate,
    Us,
    State,
    Other,
}

/// A map label to draw with the egui painter (never appears in GPU/headless PNGs).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PlaceLabel {
    pub world: [f64; 2],
    pub name: String,
    /// OpenMapTiles `rank` (lower = more important); used for collision priority.
    pub rank: i64,
    /// True for city and town names; their own `min_zoom` still controls visibility.
    pub city: bool,
    /// Standard road-sign shape for a route reference; street names use `None`.
    pub shield: RoadShield,
    /// Camera zoom below which this label is not worth the screen space.
    pub min_zoom: f32,
}

fn through_interstate(name: &str) -> bool {
    name.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u16>().is_ok_and(|n| n < 100)
}

impl PlaceLabel {
    pub fn visible_at(&self, zoom: f64) -> bool {
        zoom >= self.min_zoom as f64 && (zoom >= 8.0 || self.shield != RoadShield::Interstate
            || through_interstate(&self.name))
    }

    pub fn visible_stable(&self, zoom: f64, returning: bool) -> bool {
        self.visible_at(if returning { zoom + 0.12 } else { zoom - 0.12 })
    }

    pub fn priority(&self) -> u8 {
        if self.city && self.rank <= 3 { 0 }
        else if self.shield == RoadShield::Interstate { 1 }
        else if self.city { 2 }
        else { 3 }
    }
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
    // There are only 256 possible inputs. Compute the same transfer function
    // once per worker, including the greys used on every building wall.
    static LINEAR: std::sync::LazyLock<[f32; 256]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|i| srgb_to_linear(i as u8)));
    let linear = &*LINEAR;
    [
        linear[rgba[0] as usize],
        linear[rgba[1] as usize],
        linear[rgba[2] as usize],
        rgba[3] as f32 / 255.0,
    ]
}

/// Stringify a feature property (Strings pass through, numbers stringify) for style matching.
fn prop(props: &Option<HashMap<String, Value>>, key: &str) -> String {
    match props.as_ref().and_then(|p| p.get(key)) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Int(i)) | Some(Value::SInt(i)) => i.to_string(),
        Some(Value::UInt(u)) => u.to_string(),
        Some(Value::Double(d)) => (*d as i64).to_string(),
        Some(Value::Float(f)) => (*f as i64).to_string(),
        _ => String::new(),
    }
}

fn number_prop(props: &Option<HashMap<String, Value>>, key: &str) -> Option<f32> {
    let value = props.as_ref()?.get(key)?;
    let number = match value {
        Value::Int(v) | Value::SInt(v) => *v as f32,
        Value::UInt(v) => *v as f32,
        Value::Float(v) => *v,
        Value::Double(v) => *v as f32,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

/// OpenMapTiles supplies render heights in metres. A missing height stays flat rather than
/// inventing a tower, and corrupt/outlier values cannot stretch a tile across the screen.
fn building_heights(props: &Option<HashMap<String, Value>>) -> Option<(f32, f32)> {
    let top = number_prop(props, "render_height")
        .or_else(|| number_prop(props, "height"))?
        .clamp(0.0, 450.0);
    let base = number_prop(props, "render_min_height")
        .or_else(|| number_prop(props, "min_height"))
        .unwrap_or(0.0)
        .clamp(0.0, top);
    (top > base + 0.5).then_some((base, top))
}

/// Negative offset.z marks an elevated vertex in the shared overlay shader. One metre is
/// reserved for the marker, so a zero-metre wall base is distinct from ordinary fill geometry.
fn building_vertex(world: [f64; 2], metres: f32, rgba: [u8; 4]) -> OverlayVertex {
    OverlayVertex::new(world, color(rgba), [0.0, 0.0, -(metres + 1.0)])
}

fn append_building_walls(
    out: &mut VertexBuffers<OverlayVertex, u32>,
    geometry: &geo_types::Geometry<f32>,
    tile: (f64, f64, f64, f64),
    base_height: f32,
    roof_height: f32,
) {
    let (tx, ty, n, extent) = tile;
    let mut wall = |ring: &geo_types::LineString<f32>| {
        let mut edge = |a: geo_types::Coord<f32>, b: geo_types::Coord<f32>| {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let length = dx.hypot(dy);
            if length < 0.5 { return; }
            let light = ((dy * -0.5 - dx * -0.8) / length).clamp(-1.0, 1.0);
            let shade = (0.62 + 0.22 * light).clamp(0.40, 0.84);
            let grey = (170.0 * shade) as u8;
            let rgba = [grey, grey, grey, 153];
            let world = |p: geo_types::Coord<f32>| {
                [(tx + p.x as f64 / extent) / n, (ty + p.y as f64 / extent) / n]
            };
            let (a, b) = (world(a), world(b));
            let first = out.vertices.len() as u32;
            out.vertices.extend_from_slice(&[
                building_vertex(a, base_height, rgba),
                building_vertex(b, base_height, rgba),
                building_vertex(b, roof_height, rgba),
                building_vertex(a, roof_height, rgba),
            ]);
            out.indices.extend_from_slice(&[
                first, first + 1, first + 2, first, first + 2, first + 3,
            ]);
        };
        for pair in ring.0.windows(2) { edge(pair[0], pair[1]); }
        if let (Some(first), Some(last)) = (ring.0.first(), ring.0.last()) {
            if first != last { edge(*last, *first); }
        }
    };
    let mut polygon = |p: &geo_types::Polygon<f32>| {
        wall(p.exterior());
        for ring in p.interiors() { wall(ring); }
    };
    match geometry {
        geo_types::Geometry::Polygon(p) => polygon(p),
        geo_types::Geometry::MultiPolygon(mp) => { for p in &mp.0 { polygon(p); } }
        _ => {}
    }
}

/// Tile-local `(lx, ly)` in `0..extent` -> normalized mercator world point for tile `(z,x,y)`.
fn tw(lx: f32, ly: f32, n: f64, tx: f64, ty: f64, extent: f64) -> [f64; 2] {
    let wx = (tx + lx as f64 / extent) / n;
    let wy = (ty + ly as f64 / extent) / n;
    [wx, wy]
}

fn tile_point(lx: f32, ly: f32, extent: f64) -> lyon::math::Point {
    lyon::math::point(lx / extent as f32, ly / extent as f32)
}

fn add_ring(
    b: &mut lyon::path::path::Builder,
    ring: &geo_types::LineString<f32>,
    closed: bool,
    extent: f64,
) {
    let mut it = ring.0.iter();
    if let Some(c0) = it.next() {
        b.begin(tile_point(c0.x, c0.y, extent));
        for c in it {
            b.line_to(tile_point(c.x, c.y, extent));
        }
        b.end(closed);
    }
}

// Limit tessellation of subpixel bends in regional linework. Keep both ends
// of each run so adjoining tiles and intersections still meet. Bound the
// simplifier's work even when a tile contains a long, jagged river.
fn add_regional_line(
    b: &mut lyon::path::path::Builder,
    line: &geo_types::LineString<f32>,
    extent: f64,
    tolerance: f32,
) {
    if line.0.len() < 4 {
        add_ring(b, line, false, extent);
        return;
    }
    let mut run = line.0.as_slice();
    b.begin(tile_point(run[0].x, run[0].y, extent));
    while run.len() > 1 {
        let end = (run.len() - 1).min(128);
        let points = run[..=end].iter().map(|p| egui::pos2(p.x, p.y)).collect();
        for p in crate::geo::simplify_contour(points, tolerance).into_iter().skip(1) {
            b.line_to(tile_point(p.x, p.y, extent));
        }
        run = &run[end..];
    }
    b.end(false);
}

/// Gunzip if the bytes are a gzip stream, else pass through (OpenFreeMap serves `.pbf` gzipped).
fn maybe_gunzip(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    const MAX_INFLATED_BYTES: u64 = 16 * 1024 * 1024;
    anyhow::ensure!(bytes.len() <= crate::tiles::MAX_TILE_BYTES, "Vector tile exceeds size limit");
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes).take(MAX_INFLATED_BYTES + 1).read_to_end(&mut out)?;
        anyhow::ensure!(out.len() as u64 <= MAX_INFLATED_BYTES, "Decompressed vector tile exceeds size limit");
        return Ok(out);
    }
    Ok(bytes.to_vec())
}

pub(crate) fn validate_tile(bytes: &[u8]) -> anyhow::Result<()> {
    let reader = Reader::new(maybe_gunzip(bytes)?)?;
    for layer in reader.get_layer_metadata()? {
        let name = layer.name.as_str();
        if FILL_LAYERS.iter().any(|(fill, _)| name == *fill)
            || STROKE_LAYERS.iter().any(|(stroke, _, _)| name == *stroke)
        {
            reader.get_features(layer.layer_index)?;
        }
    }
    Ok(())
}

/// Background geometry, foreground geometry, and labels for one vector tile.
pub type TileGeometry = (
    Vec<OverlayVertex>,
    Vec<u32>,
    Vec<OverlayVertex>,
    Vec<u32>,
    Vec<PlaceLabel>,
);

/// Decode + style + tessellate one MVT tile. Pure (no GPU/network); returns overlay geometry
/// (with a background land quad baked in) plus its city/town labels.
pub fn build_tile(
    bytes: &[u8],
    id: TileId,
    palette: basemap_style::Palette,
    tess_zoom: f64,
) -> anyhow::Result<TileGeometry> {
    build_tile_with_theme(bytes, id, palette, tess_zoom, crate::settings::Theme::Dark)
}

/// Theme-aware variant: high-contrast scales stroke widths via `crate::theme::vector_stroke_scale`.
pub fn build_tile_with_theme(
    bytes: &[u8],
    id: TileId,
    palette: basemap_style::Palette,
    tess_zoom: f64,
    theme: crate::settings::Theme,
) -> anyhow::Result<TileGeometry> {
    build_tile_detail(bytes, id, palette, tess_zoom, theme, false, basemap_style::MapDetailStyle::default())
}

fn build_tile_detail(bytes: &[u8], id: TileId, palette: basemap_style::Palette,
    tess_zoom: f64, theme: crate::settings::Theme, simplified: bool,
    details: basemap_style::MapDetailStyle,
) -> anyhow::Result<TileGeometry> {
    let (z, tx, ty) = id;
    let n = (1u64 << z) as f64;
    let (txf, tyf) = (tx as f64, ty as f64);

    // Lyon offsets indices from the existing vertex count. Write each feature
    // into its final mesh instead of allocating and copying a mesh per path.
    let mut ground = VertexBuffers::<OverlayVertex, u32>::with_capacity(0, 0);
    let mut foreground = VertexBuffers::<OverlayVertex, u32>::with_capacity(0, 0);
    let mut buildings = VertexBuffers::<OverlayVertex, u32>::with_capacity(0, 0);

    // Background land quad covering the whole tile — skipped entirely by the overlay palette,
    // which draws on top of raster imagery and must not hide it.
    if let Some(bg) = basemap_style::style(palette).background {
        let bg = color(bg);
        let (x0, y0) = (txf / n, tyf / n);
        let (x1, y1) = ((txf + 1.0) / n, (tyf + 1.0) / n);
        ground.vertices.extend_from_slice(&[
            OverlayVertex::new([x0, y0], bg, [0.0; 3]),
            OverlayVertex::new([x1, y0], bg, [0.0; 3]),
            OverlayVertex::new([x1, y1], bg, [0.0; 3]),
            OverlayVertex::new([x0, y1], bg, [0.0; 3]),
        ]);
        ground.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    }

    let reader = Reader::new(maybe_gunzip(bytes)?)?;
    let names = reader.get_layer_names()?;
    let meta = reader.get_layer_metadata()?;
    let extent_of = |i: usize| meta.get(i).map(|m| m.extent as f64).unwrap_or(4096.0);

    let mut fill_t = FillTessellator::new();
    let mut stroke_t = StrokeTessellator::new();
    let px_to_tile = n / (256.0 * 2f64.powf(tess_zoom));
    let theme_scale = crate::theme::vector_stroke_scale(theme);

    // Fills.
    for (layer, key) in FILL_LAYERS {
        if (simplified && *layer != "water") || basemap_style::skip_fill_layer(palette, layer) {
            continue;
        }
        let Some(i) = names.iter().position(|nm| nm == layer) else {
            continue;
        };
        let extent = extent_of(i);
        let feats = reader.get_features(i)?;
        for f in &feats {
            if *layer == "building"
                && tess_zoom < if details.extrude_buildings { 13.0 } else { 14.0 }
            {
                continue;
            }
            let cls = prop(&f.properties, key);
            if palette == basemap_style::Palette::Blue
                && !blue_regional_detail_visible(layer, &cls, tess_zoom)
            {
                continue;
            }
            let Some(c) = basemap_style::fill(palette, layer, &cls) else {
                continue;
            };
            let mut b = Path::builder();
            let mut any = false;
            match &f.geometry {
                geo_types::Geometry::Polygon(p) => {
                    add_ring(&mut b, p.exterior(), true, extent);
                    for r in p.interiors() {
                        add_ring(&mut b, r, true, extent);
                    }
                    any = true;
                }
                geo_types::Geometry::MultiPolygon(mp) => {
                    for p in &mp.0 {
                        add_ring(&mut b, p.exterior(), true, extent);
                        for r in p.interiors() {
                            add_ring(&mut b, r, true, extent);
                        }
                        any = true;
                    }
                }
                _ => {}
            }
            if !any {
                continue;
            }
            let path = b.build();
            let fill = color(c);
            let opts = FillOptions::default().with_fill_rule(FillRule::EvenOdd);
            let heights = if *layer == "building" && details.extrude_buildings {
                building_heights(&f.properties)
            } else {
                None
            };
            let buf = if heights.is_some() { &mut buildings } else { &mut ground };
            let start = buf.vertices.len();
            let _ = fill_t.tessellate_path(
                &path,
                &opts,
                &mut BuffersBuilder::new(buf, |v: FillVertex| {
                    let p = v.position();
                    OverlayVertex::new([(txf + p.x as f64) / n, (tyf + p.y as f64) / n], fill, [0.0; 3])
                }),
            );
            if let Some((base, top)) = heights {
                for vertex in &mut buf.vertices[start..] {
                    *vertex = building_vertex(vertex.precise_world(), top, [170, 170, 170, 153]);
                }
                append_building_walls(buf, &f.geometry, (txf, tyf, n, extent), base, top);
            }
        }
    }

    // At national scale the highway network obscures state borders and echoes.
    // Omit geometry and route shields together, including on cached parent tiles.
    let first_roads = if palette.radar_roads() { 6.0 } else { 0.0 };
    let draw_roads = details.show_city_roads && tess_zoom >= first_roads;
    // Both road passes share decoded geometry and properties.
    let mut stroke_features = Vec::new();
    let mut stroke_layer = None;
    for (layer, key, pass) in STROKE_LAYERS {
        if *layer == "transportation"
            && (!draw_roads || (matches!(pass, StrokePass::Casing) && !palette.road_casings()))
        {
            continue;
        }
        let Some(i) = names.iter().position(|nm| nm == layer) else {
            continue;
        };
        let extent = extent_of(i);
        let shared_road = *layer == "transportation" && palette.shared_roads();
        let regional_line = palette.shared_roads() && tess_zoom < 12.0
            && matches!(*layer, "transportation" | "waterway");
        if stroke_layer != Some(i) {
            stroke_features = reader.get_features(i)?;
            stroke_layer = Some(i);
        }
        // Draw mainlines last at interchanges without another geometry or GPU pass.
        let mut interstate_indices = Vec::new();
        for f in &stroke_features {
            if *layer == "boundary" && prop(&f.properties, "maritime") == "1" {
                continue;
            }
            let cls = prop(&f.properties, key);
            if palette == basemap_style::Palette::Blue
                && !blue_regional_detail_visible(layer, &cls, tess_zoom)
            {
                continue;
            }
            if *layer == "transportation" {
                let min_zoom = match (palette, cls.as_str()) {
                    (p, "tertiary") if p.radar_roads() => 11.0,
                    (p, "secondary") if p.radar_roads() => 9.0,
                    (_, "service" | "track") => 14.0,
                    (_, "path" | "footway" | "cycleway" | "pedestrian") => 15.0,
                    (_, "minor" | "street") => 12.0,
                    (_, "tertiary") => 10.0,
                    (_, "secondary") => 8.0,
                    (_, "primary") => 7.0,
                    _ => 0.0,
                };
                if tess_zoom < min_zoom {
                    continue;
                }
                if shared_road && cls == "service" && matches!(
                    f.properties.as_ref().and_then(|p| p.get("service")),
                    Some(Value::String(kind)) if matches!(kind.as_str(), "parking_aisle" | "driveway")
                ) {
                    continue;
                }
            }
            // County lines only once they're readable; at CONUS zooms they're visual noise.
            if *layer == "boundary" && cls == "6" && z < 7 {
                continue;
            }
            let highway = if shared_road { obsidian_highway(&cls, &f.properties) } else { None };
            let interstate = highway == Some(RoadShield::Interstate);
            let styled = match pass {
                StrokePass::Casing => basemap_style::casing_with_details(palette, layer, &cls, details),
                StrokePass::Road if interstate => Some(basemap_style::interstate(palette)),
                StrokePass::Road => basemap_style::stroke_with_details(palette, layer, &cls, details),
            };
            let Some((c, wpx)) = styled else {
                continue;
            };
            let w = (wpx as f64 * px_to_tile * theme_scale as f64) as f32;
            let mut b = Path::builder();
            let lines = match &f.geometry {
                geo_types::Geometry::LineString(ls) => std::slice::from_ref(ls),
                geo_types::Geometry::MultiLineString(mls) => mls.0.as_slice(),
                _ => continue,
            };
            for ls in lines {
                if regional_line {
                    add_regional_line(&mut b, ls, extent, (0.35 * extent * px_to_tile) as f32);
                } else {
                    add_ring(&mut b, ls, false, extent);
                }
            }
            let path = b.build();
            let stroke = color(c);
            // Square caps close joins between the many short road segments without
            // tessellating two semicircles for each one.
            let cap = if shared_road || regional_line {
                lyon::path::LineCap::Square
            } else {
                lyon::path::LineCap::Round
            };
            let opts = StrokeOptions::default()
                .with_tolerance((px_to_tile * 0.25) as f32)
                .with_line_width(w)
                .with_line_cap(cap)
                .with_line_join(lyon::path::LineJoin::Round);
            // At regional scale the maps differ in which landmarks stay over the radar.
            let over_radar = match (*layer, palette) {
                ("boundary", p) if p.shared_roads() => true,
                ("transportation", p) if p.shared_roads() => (tess_zoom >= 12.0 && cls != "service")
                    || highway.is_some(),
                ("transportation", p) => !p.radar_roads() || tess_zoom >= 12.0 || matches!(cls.as_str(), "motorway" | "trunk"),
                _ => false,
            };
            let buf = if over_radar { &mut foreground } else { &mut ground };
            // Interstate vertices keep feature order. Only their triangle draw
            // order changes so the mainline remains on top at interchanges.
            if interstate {
                std::mem::swap(&mut buf.indices, &mut interstate_indices);
            }
            let _ = stroke_t.tessellate_path(
                &path,
                &opts,
                &mut BuffersBuilder::new(buf, |v: StrokeVertex| {
                    // Keep the centerline geographic; expand its edges in screen pixels on the GPU.
                    let p = v.position_on_path();
                    let normal = v.normal();
                    let half_px = (w as f64 / px_to_tile * 0.5) as f32;
                    OverlayVertex::new([(txf + p.x as f64) / n, (tyf + p.y as f64) / n], stroke,
                        [normal.x * half_px, normal.y * half_px,
                            if *layer == "transportation" { 1.0 } else { 0.0 }])
                }),
            );
            if interstate {
                std::mem::swap(&mut buf.indices, &mut interstate_indices);
            }
        }
        foreground.indices.extend(interstate_indices);
    }

    // Buildings stand above the ground and radar. Keeping them in the foreground geometry also
    // avoids rebuilding a separate GPU pipeline; the shader culls them in flat/globe views.
    let base = foreground.vertices.len() as u32;
    foreground.vertices.extend(buildings.vertices);
    foreground.indices.extend(buildings.indices.into_iter().map(|i| i + base));

    let labels = if details.show_city_roads {
        extract_labels(&reader, &names, n, txf, tyf, simplified, draw_roads.then_some(palette))
    } else { Vec::new() };
    Ok((ground.vertices, ground.indices, foreground.vertices, foreground.indices, labels))
}

/// Pull place, road, and selected POI labels from the vector tile.
fn extract_labels(
    reader: &Reader,
    names: &[String],
    n: f64,
    txf: f64,
    tyf: f64,
    simplified: bool,
    road_style: Option<basemap_style::Palette>,
) -> Vec<PlaceLabel> {
    let mut out = Vec::new();
    if let Some(i) = names.iter().position(|nm| nm == "place") {
        let extent = reader
            .get_layer_metadata()
            .ok()
            .and_then(|m| m.get(i).map(|l| l.extent as f64))
            .unwrap_or(4096.0);
        for f in reader.get_features(i).unwrap_or_default() {
            let Some((city, min_zoom)) = place_visibility(&prop(&f.properties, "class")) else {
                continue;
            };
            let name = {
                let en = prop(&f.properties, "name:en");
                if en.is_empty() {
                    prop(&f.properties, "name")
                } else {
                    en
                }
            };
            if name.is_empty() {
                continue;
            }
            // OpenMapTiles encodes place labels as single-point MultiPoints.
            let pt = match &f.geometry {
                geo_types::Geometry::Point(p) => Some((p.x(), p.y())),
                geo_types::Geometry::MultiPoint(mp) => mp.0.first().map(|p| (p.x(), p.y())),
                _ => None,
            };
            if let Some((px, py)) = pt {
                let p = tw(px, py, n, txf, tyf, extent);
                let rank = match f.properties.as_ref().and_then(|p| p.get("rank")) {
                    Some(Value::Int(r)) | Some(Value::SInt(r)) => *r,
                    Some(Value::UInt(r)) => *r as i64,
                    _ => 100,
                };
                out.push(PlaceLabel {
                    world: p,
                    name,
                    rank,
                    city,
                    shield: RoadShield::None,
                    min_zoom,
                });
            }
        }
    }
    if let Some(palette) = road_style {
        out.extend(extract_road_labels(reader, names, n, txf, tyf, palette));
    }
    if !simplified {
        out.extend(extract_airport_labels(reader, names, n, txf, tyf));
        out.extend(extract_pois(reader, names, n, txf, tyf));
    }
    out
}

fn extract_airport_labels(
    reader: &Reader,
    names: &[String],
    n: f64,
    txf: f64,
    tyf: f64,
) -> Vec<PlaceLabel> {
    let Some(i) = names.iter().position(|nm| nm == "aerodrome_label") else {
        return Vec::new();
    };
    let extent = reader
        .get_layer_metadata()
        .ok()
        .and_then(|m| m.get(i).map(|l| l.extent as f64))
        .unwrap_or(4096.0);
    reader
        .get_features(i)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| {
            if prop(&f.properties, "iata").is_empty() {
                return None;
            }
            let name = ["name:en", "name_en", "name"]
                .into_iter()
                .map(|key| prop(&f.properties, key))
                .find(|name| !name.is_empty())?;
            let (px, py) = match &f.geometry {
                geo_types::Geometry::Point(p) => Some((p.x(), p.y())),
                geo_types::Geometry::MultiPoint(mp) => mp.0.first().map(|p| (p.x(), p.y())),
                _ => None,
            }?;
            let p = tw(px, py, n, txf, tyf, extent);
            Some(PlaceLabel {
                world: p,
                name: format!("✈ {name}"),
                rank: 80,
                city: false,
                shield: RoadShield::None,
                min_zoom: 10.0,
            })
        })
        .collect()
}

fn place_visibility(cls: &str) -> Option<(bool, f32)> {
    match cls {
        "city" => Some((true, 0.0)),
        "town" => Some((true, 6.0)),
        "village" => Some((false, 8.5)),
        "suburb" | "neighbourhood" => Some((false, 11.5)),
        _ => None,
    }
}

// Both transportation layers carry the network, but only transportation_name
// has the route number. Keep ramps and state routes behind the radar.
fn obsidian_highway(class: &str, props: &Option<HashMap<String, Value>>) -> Option<RoadShield> {
    if !matches!(class, "motorway" | "trunk") || number_prop(props, "ramp") == Some(1.0) {
        return None;
    }
    let Value::String(network) = props.as_ref()?.get("network")? else { return None };
    match network.as_str() {
        "us-interstate" => Some(RoadShield::Interstate),
        "us-highway" => Some(RoadShield::Us),
        _ => None,
    }
}

fn road_label(
    cls: &str,
    network: &str,
    name: String,
    reference: String,
) -> Option<(String, f32, i64, RoadShield)> {
    let (min_zoom, rank, prefer_ref): (f32, i64, bool) = match cls {
        "motorway" => (6.0, 100, true),
        "trunk" => (6.0, 110, true),
        "primary" => (8.0, 120, true),
        "secondary" => (9.5, 130, true),
        "tertiary" => (12.0, 140, false),
        "minor" | "service" => (14.0, 160, false),
        _ => (13.0, 150, false),
    };
    let shield = match network {
        "us-interstate" => RoadShield::Interstate,
        "us-highway" => RoadShield::Us,
        "us-state" => RoadShield::State,
        _ if !reference.is_empty() => RoadShield::Other,
        _ => RoadShield::None,
    };
    let min_zoom = match shield {
        RoadShield::Us => min_zoom.max(6.0),
        RoadShield::State => min_zoom.max(7.5),
        RoadShield::Other => min_zoom.max(9.0),
        _ => min_zoom,
    };
    let label = if shield != RoadShield::None || prefer_ref && !reference.is_empty() {
        reference
    } else if !name.is_empty() {
        name
    } else {
        reference
    };
    (!label.is_empty()).then_some((label, min_zoom, rank, shield))
}

fn road_anchors(geometry: &geo_types::Geometry<f32>, alternate_min: f32) -> Vec<(f32, f32)> {
    let lines = match geometry {
        geo_types::Geometry::LineString(line) => std::slice::from_ref(line),
        geo_types::Geometry::MultiLineString(lines) => lines.0.as_slice(),
        _ => return Vec::new(),
    };
    let mut anchors = Vec::new();
    for line in lines {
        let length = |pair: &[geo_types::Coord<f32>]| {
            (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y)
        };
        let total: f32 = line.0.windows(2).map(length).sum();
        if total <= 0.0 || !total.is_finite() {
            continue;
        }
        let fractions: &[f32] = if total >= alternate_min { &[0.5, 0.25, 0.75] } else { &[0.5] };
        for fraction in fractions {
            let mut remaining = total * fraction;
            for pair in line.0.windows(2) {
                let distance = length(pair);
                if distance > 0.0 && remaining <= distance {
                    let t = remaining / distance;
                    anchors.push((
                        pair[0].x + t * (pair[1].x - pair[0].x),
                        pair[0].y + t * (pair[1].y - pair[0].y),
                    ));
                    break;
                }
                remaining -= distance;
            }
        }
    }
    anchors
}

/// OpenMapTiles supplies pre-selected road-name geometry in `transportation_name`, so labels use
/// the same request/cache/collision path as place names.
fn extract_road_labels(
    reader: &Reader,
    names: &[String],
    n: f64,
    txf: f64,
    tyf: f64,
    palette: basemap_style::Palette,
) -> Vec<PlaceLabel> {
    let Some(i) = names.iter().position(|nm| nm == "transportation_name") else {
        return Vec::new();
    };
    let extent = reader
        .get_layer_metadata()
        .ok()
        .and_then(|m| m.get(i).map(|l| l.extent as f64))
        .unwrap_or(4096.0);
    let shared = palette.shared_roads();
    let mut out = Vec::new();
    for f in reader.get_features(i).unwrap_or_default() {
        // Exit numbers are points, not roads. Skip them before copying names and refs.
        if !matches!(f.geometry, geo_types::Geometry::LineString(_) | geo_types::Geometry::MultiLineString(_)) {
            continue;
        }
        let class = prop(&f.properties, "class");
        if shared && basemap_style::stroke(palette, "transportation", &class).is_none() {
            continue;
        }
        let name = {
            let en = prop(&f.properties, "name:en");
            if en.is_empty() {
                prop(&f.properties, "name")
            } else {
                en
            }
        };
        let Some((name, mut min_zoom, mut rank, shield)) = road_label(
            &class,
            &prop(&f.properties, "network"),
            name,
            prop(&f.properties, "ref"),
        ) else {
            continue;
        };
        if shared && shield != RoadShield::None {
            if obsidian_highway(&class, &f.properties).is_some() {
                // Through routes (including I-35E/W) get first choice over beltways.
                if shield == RoadShield::Interstate && through_interstate(&name) {
                    rank = 90;
                }
            } else if !(class == "primary" && shield == RoadShield::Us) {
                // A cached child tile can appear before the matching zoom level.
                min_zoom = min_zoom.max(10.0);
            }
        } else if shared && matches!(class.as_str(), "minor" | "street") {
            min_zoom = 12.5;
        }
        // Quarter points on short segments would put all three candidates on top
        // of each other. Keep alternatives at least 12 nominal pixels apart.
        let alternate_min = match (shield, shared) {
            (RoadShield::None, _) => f32::INFINITY,
            (_, true) => extent as f32 * (48.0 / 256.0),
            _ => 0.0,
        };
        for (px, py) in road_anchors(&f.geometry, alternate_min) {
            let p = tw(px, py, n, txf, tyf, extent);
            out.push(PlaceLabel {
                world: p,
                name: name.clone(),
                rank,
                city: false,
                shield,
                min_zoom,
            });
        }
    }
    out
}

/// The handful of POI classes worth a label on a weather map: somewhere to be, or somewhere to
/// take shelter. The full `poi` layer is hundreds of classes and would bury the map.
///
/// ponytail: fixed class list. If it ever needs to be user-configurable, it becomes a setting,
/// not a bigger list.
const POI_CLASSES: &[&str] = &[
    "hospital",
    "college",
    "town_hall",
    "police",
    "fire_station",
    "stadium",
    "airport",
    "aerodrome",
    "railway",
];

/// Most labels any one tile may contribute. The first pass of this shipped with `school` and
/// `park` in the class list and no cap, and downtown Oklahoma City came out as a solid mat of
/// text with the map invisible underneath. Both the list and this number exist because of that.
const MAX_POIS_PER_TILE: usize = 12;

/// Pull the interesting subset of the `poi` layer. Present in the tiles from z11.
fn extract_pois(reader: &Reader, names: &[String], n: f64, txf: f64, tyf: f64) -> Vec<PlaceLabel> {
    let Some(i) = names.iter().position(|nm| nm == "poi") else {
        return Vec::new();
    };
    let extent = reader
        .get_layer_metadata()
        .ok()
        .and_then(|m| m.get(i).map(|l| l.extent as f64))
        .unwrap_or(4096.0);
    let mut out = Vec::new();
    for f in reader.get_features(i).unwrap_or_default() {
        let cls = prop(&f.properties, "class");
        if !POI_CLASSES.contains(&cls.as_str()) {
            continue;
        }
        let name = {
            let en = prop(&f.properties, "name:en");
            if en.is_empty() {
                prop(&f.properties, "name")
            } else {
                en
            }
        };
        if name.is_empty() {
            continue;
        }
        let pt = match &f.geometry {
            geo_types::Geometry::Point(p) => Some((p.x(), p.y())),
            geo_types::Geometry::MultiPoint(mp) => mp.0.first().map(|p| (p.x(), p.y())),
            _ => None,
        };
        if let Some((px, py)) = pt {
            let p = tw(px, py, n, txf, tyf, extent);
            out.push(PlaceLabel {
                world: p,
                name,
                // Below every town: the collision pass drops these first when space runs out.
                rank: 500,
                city: false,
                shield: RoadShield::None,
                min_zoom: 14.0,
            });
        }
        if out.len() >= MAX_POIS_PER_TILE {
            break;
        }
    }
    out
}

pub(crate) struct NamedHighway {
    pub name: String,
    pub points: Vec<[f64; 2]>,
}

/// Read towns and named centerlines in one pass, without tessellating another map tile.
pub(crate) fn track_geography(
    bytes: &[u8], (z, x, y): TileId,
) -> anyhow::Result<(Vec<NamedHighway>, Vec<PlaceLabel>)> {
    use geo_types::Geometry;
    let reader = Reader::new(maybe_gunzip(bytes)?)?;
    let metadata = reader.get_layer_metadata()?;
    let n = (1u32 << z) as f64;
    let names: Vec<_> = metadata.iter().map(|layer| layer.name.clone()).collect();
    let towns = extract_labels(&reader, &names, n, f64::from(x), f64::from(y), true, None);
    let Some(layer) = metadata.iter().position(|layer| layer.name == "transportation_name") else {
        return Ok((Vec::new(), towns));
    };
    let extent = f64::from(metadata[layer].extent);
    anyhow::ensure!(extent > 0.0, "Invalid road tile extent");
    let mut highways = Vec::new();
    for feature in reader.get_features(layer)? {
        let class = prop(&feature.properties, "class");
        let reference = prop(&feature.properties, "ref");
        if !matches!(class.as_str(), "motorway" | "trunk" | "primary" | "secondary") {
            continue;
        }
        let name = if reference.is_empty() {
            prop(&feature.properties, "name")
        } else if reference.as_bytes()[0].is_ascii_digit() {
            match prop(&feature.properties, "network").as_str() {
                "us-interstate" => format!("I-{reference}"),
                "us-highway" => format!("US {reference}"),
                "us-state" => format!("State {reference}"),
                _ => reference,
            }
        } else {
            reference
        };
        if name.is_empty() { continue; }
        let lines = match &feature.geometry {
            Geometry::LineString(line) => std::slice::from_ref(line),
            Geometry::MultiLineString(lines) => lines.0.as_slice(),
            _ => continue,
        };
        for line in lines.iter().filter(|line| line.0.len() >= 2) {
            let points = line.0.iter().map(|point| {
                let [wx, wy] = tw(point.x, point.y, n, f64::from(x), f64::from(y), extent);
                crate::render::mercator::world_to_lonlat(wx, wy)
            }).map(|(lon, lat)| [lon, lat]).collect();
            highways.push(NamedHighway { name: name.clone(), points });
        }
    }
    Ok((highways, towns))
}

pub(crate) fn fill_template(template: &str, z: u8, x: u32, y: u32) -> String {
    template
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string())
}

/// Fetch the OpenFreeMap tile URL template from TileJSON, disk-cached with a TTL.
/// `// ponytail: 12h TTL over the rotating snapshot; add 404-driven refetch if a snapshot is
/// pulled mid-session before the TTL expires.`
pub async fn fetch_tilejson(
    client: &reqwest::Client,
    cache_dir: Option<&std::path::Path>,
) -> Option<String> {
    if let Some(dir) = cache_dir {
        let p = dir.join("tilejson.txt");
        if let Ok(meta) = std::fs::metadata(&p) {
            if let Ok(modt) = meta.modified() {
                if modt
                    .elapsed()
                    .map(|e| e.as_secs() < 12 * 3600)
                    .unwrap_or(false)
                {
                    if let Ok(s) = crate::image_load::read(&p).and_then(|bytes| Ok(String::from_utf8(bytes)?)) {
                        return Some(s.trim().to_string());
                    }
                }
            }
        }
    }
    let fallback = crate::offline::snapshot().and_then(|pack| pack.vector_template.clone());
    #[cfg(target_arch = "wasm32")]
    if !web_sys::window().is_some_and(|w| w.navigator().on_line()) { return fallback; }
    let body = crate::tiles::load_tile_bytes(client, TILEJSON_URL, None).await;
    let body = match body { Ok(bytes) => bytes, Err(_) => return fallback };
    let v: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let t = v["tiles"].get(0)?.as_str()?.to_string();
    if let Some(dir) = cache_dir {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join("tilejson.txt"), &t);
    }
    Some(t)
}

/// A requested tile remains useful while moving if it overlaps a visible tile: the renderer
/// draws either parent or child tiles as a fallback while exact detail is loading.
fn tile_overlaps_view(id: TileId, visible: &[VisibleTile]) -> bool {
    visible.iter().any(|tile| {
        let (z, x, y) = tile.id;
        if id.0 <= z {
            (x >> (z - id.0), y >> (z - id.0)) == (id.1, id.2)
        } else {
            (id.1 >> (id.0 - z), id.2 >> (id.0 - z)) == (x, y)
        }
    })
}

/// Headless helper: fetch + tessellate all `visible` vector tiles, returning GPU-ready geometry
/// and the merged label list (no async drain loop).
pub async fn fetch_visible_vector(
    client: &reqwest::Client,
    template: &str,
    palette: basemap_style::Palette,
    tess_zoom: f64,
    visible: &[VisibleTile],
) -> (Vec<PendingVectorTile>, Vec<PlaceLabel>) {
    let mut out = Vec::new();
    let mut labels = Vec::new();
    for v in visible {
        let (z, x, y) = v.id;
        let url = fill_template(template, z, x, y);
        let id = v.id;
        match crate::tiles::load_tile_decoded(client, &url, None, |bytes| async move {
            wxdata::task::blocking(move || build_tile(&bytes, id, palette, tess_zoom)).await?
        }).await {
            Ok((verts, indices, foreground_vertices, foreground_indices, lbls)) => {
                labels.extend(lbls.into_iter().map(|mut label| {
                    label.world[0] += v.world_copy() as f64;
                    label
                }));
                out.push(PendingVectorTile {
                    id, vertices: verts, indices, foreground_vertices, foreground_indices,
                });
            }
            Err(e) => log::warn!("vector tile {url}: {e}"),
        }
    }
    (out, labels)
}

/// Vector tile fetches allowed out at once.
///
/// Four in the browser leaves two of Chrome's six origin connections for radar and feeds while
/// letting a visible 2×2 block arrive together.
const MAX_INFLIGHT: usize = if cfg!(target_arch = "wasm32") { 4 } else { 6 };

/// How long a tile fetch may take before the slot is taken back. Generous — a slow tile is still
/// worth having — but finite, which on wasm it otherwise is not.
const TILE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a failed tile is left alone before the next visibility pass retries it.
///
/// Not optional. A failure now takes its id out of `requested` so it *can* be retried, and
/// `request_missing` runs every frame — without a cooldown a provider answering 404 turns into
/// hundreds of requests a second. Same number, same reason, as the raster manager's.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(serde::Serialize, serde::Deserialize)]
struct FetchedVector {
    id: TileId,
    // Keep indices compact as varints. Vertex data is already packed for the GPU.
    #[serde(with = "wxdata::worker_array")]
    vertices: Vec<OverlayVertex>,
    indices: Vec<u32>,
    #[serde(with = "wxdata::worker_array")]
    foreground_vertices: Vec<OverlayVertex>,
    foreground_indices: Vec<u32>,
    labels: Vec<PlaceLabel>,
}

// Reuse the radar worker and its transferred buffers: no additional worker or WASM heap.
#[cfg(any(target_arch = "wasm32", test))]
type VectorJob<'a> = (&'a [u8], TileId, basemap_style::Palette, f64, crate::settings::Theme, bool, basemap_style::MapDetailStyle);

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn build_worker_tile(payload: &[u8]) -> anyhow::Result<Vec<u8>> {
    let (bytes, id, palette, zoom, theme, simplified, details): VectorJob = postcard::from_bytes(payload)?;
    let (vertices, indices, foreground_vertices, foreground_indices, labels) =
        build_tile_detail(bytes, id, palette, zoom, theme, simplified, details)?;
    Ok(postcard::to_allocvec(&FetchedVector {
        id, vertices, indices, foreground_vertices, foreground_indices, labels,
    })?)
}

struct PreloadCandidates {
    camera: Camera,
    viewport: (f32, f32),
    tiles: Box<[VisibleTile]>,
}

/// Async vector-tile manager for the GUI (mirrors [`crate::tiles::TileManager`]).
pub struct VectorTileManager {
    family_hub: bool,
    last_request_zoom: Option<f64>,
    detail_level: std::cell::Cell<crate::tiles::DetailLevel>,
    spawner: crate::rt::Spawner,
    client: reqwest::Client,
    tx: Sender<(u64, Result<FetchedVector, TileId>)>,
    rx: Receiver<(u64, Result<FetchedVector, TileId>)>,
    deferred_ready: Option<(u64, Result<FetchedVector, TileId>)>,
    render_generation: u64,
    /// On Family Hub this counts finished meshes in the receive queue as well as active fetches.
    inflight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Tiles whose fetch failed, and when. Retried after [`RETRY_AFTER`].
    failed: HashMap<TileId, wxdata::clock::Instant>,
    /// Repaint handle, so a finished tile draws now instead of at the next idle heartbeat.
    ctx: Option<egui::Context>,
    requested: HashSet<TileId>,
    /// Tessellated tiles live on the GPU; this mirrors them so the oldest can be dropped. A
    /// HashSet here meant a long pan grew vertex buffers until the style changed.
    uploaded: LruCache<TileId, u64>,
    /// Ids the LRU pushed out, handed to the renderer to free.
    vevicted: Vec<TileId>,
    labels: HashMap<TileId, Vec<PlaceLabel>>,
    /// Bumped on every change to `labels` (see [`Self::label_generation`]).
    label_gen: u64,
    /// Geometry residency changes with labels; LRU reordering alone leaves protection valid.
    protected_gen: Option<u64>,
    protected: crate::render::VectorSelection<TileId>,
    palette: basemap_style::Palette,
    theme: crate::settings::Theme,
    simplified: bool,
    details: basemap_style::MapDetailStyle,
    cache_root: Option<PathBuf>,
    template: Option<String>,
    template_tx: Sender<Option<String>>,
    template_rx: Receiver<Option<String>>,
    template_requested: bool,
    template_failed: Option<wxdata::clock::Instant>,
    speculative: Option<TileId>,
    /// Preload geography depends on the camera, while request eligibility changes as tiles arrive.
    preload_candidates: Option<PreloadCandidates>,
}

impl VectorTileManager {
    pub fn new(spawner: crate::rt::Spawner) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let (template_tx, template_rx) = std::sync::mpsc::channel();
        let client =
            crate::platform::http_timeouts(reqwest::Client::builder().user_agent(USER_AGENT))
                .build()
                .expect("build reqwest client");
        let cache_root = crate::paths::cache_dir().map(|d| d.join("vector"));
        let family_hub = crate::family_hub();
        // The vector cache grew forever; the raster one has been swept at startup all along.
        if let Some(root) = cache_root.clone() {
            crate::tiles::sweep_later(root, "vector tile cache", crate::tiles::tile_cache_bytes());
        }
        Self {
            family_hub,
            spawner,
            client,
            tx,
            rx,
            ctx: None,
            requested: HashSet::new(),
            inflight: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            failed: HashMap::new(),
            uploaded: LruCache::new(NonZeroUsize::new(if family_hub { HUB_TILE_CACHE } else { VECTOR_TILE_CACHE }).unwrap()),
            vevicted: Vec::new(),
            labels: HashMap::new(),
            render_generation: 0,
            label_gen: 0,
            protected_gen: None,
            protected: crate::render::VectorSelection::default(),
            palette: basemap_style::Palette::Dark,
            theme: crate::settings::Theme::Dark,
            simplified: false,
            details: basemap_style::MapDetailStyle::default(),
            cache_root,
            template: None,
            template_tx,
            template_rx,
            template_requested: false,
            template_failed: None,
            speculative: None,
            preload_candidates: None,
            deferred_ready: None,
            last_request_zoom: None,
            detail_level: std::cell::Cell::new(crate::tiles::DetailLevel::default()),
        }
    }

    /// Repaint handle for the fetch tasks — set once at startup.
    pub fn set_ctx(&mut self, ctx: egui::Context) {
        self.ctx = Some(ctx);
    }

    /// Switch palette. Returns true if changed (caller should clear the GPU vector cache).
    ///
    /// Colors are baked in at tessellation, so a palette change has to re-tessellate everything —
    /// the same cost the dark/light switch always paid. ponytail: draw-time color indirection if
    /// palette switching ever stops being a rare user action.
    pub fn set_style(&mut self, palette: basemap_style::Palette) -> bool {
        if self.palette == palette {
            return false;
        }
        self.palette = palette;
        self.render_generation += 1;
        self.requested.clear();
        self.failed.clear();
        self.uploaded.clear();
        self.labels.clear();
        self.label_gen += 1;
        self.speculative = None;
        true
    }

    /// Switch theme-driven stroke scale (high contrast). Returns true if changed.
    pub fn set_theme(&mut self, theme: crate::settings::Theme) -> bool {
        if self.theme == theme {
            return false;
        }
        self.theme = theme;
        self.render_generation += 1;
        self.requested.clear();
        self.uploaded.clear();
        self.labels.clear();
        self.label_gen += 1;
        self.speculative = None;
        true
    }

    pub fn set_simplified(&mut self, simplified: bool) -> bool {
        if self.simplified == simplified { return false; }
        self.simplified = simplified;
        self.render_generation += 1;
        self.requested.clear();
        self.failed.clear();
        self.uploaded.clear();
        self.labels.clear();
        self.label_gen += 1;
        self.speculative = None;
        true
    }

    /// Apply resolved basemap detail preferences. Returns true when the caller must clear its
    /// GPU vector buffers. Raw tile bytes stay cached; only derived geometry/labels are stale.
    pub fn set_details(&mut self, details: basemap_style::MapDetailStyle) -> bool {
        let details = details.normalized();
        if self.details == details { return false; }
        self.details = details;
        self.render_generation += 1;
        self.requested.clear();
        self.failed.clear();
        self.uploaded.clear();
        self.labels.clear();
        self.label_gen += 1;
        self.speculative = None;
        self.deferred_ready = None;
        true
    }

    pub fn visible(&self, cam: &Camera, viewport_px: (f32, f32)) -> Vec<VisibleTile> {
        let mut detail = self.detail_level.get();
        let bias = if self.family_hub { -1.0 } else { 0.0 };
        let mut cover = detail.cover(cam, viewport_px, MAX_VECTOR_Z, bias);
        self.detail_level.set(detail);
        // Coarsen the complete view instead of clipping the edges. At z2 there are only
        // sixteen distinct meshes, even when a wide view spans multiple world copies.
        while self.family_hub && cover.len() > HUB_VISIBLE_TILES && cover[0].id.0 > 2 {
            cover = tile_cover(cam, viewport_px, cover[0].id.0 - 1, bias);
        }
        cover
    }

    fn slots_full(&self) -> bool {
        let active = self.inflight.load(std::sync::atomic::Ordering::Relaxed);
        if self.family_hub {
            active + usize::from(self.deferred_ready.is_some()) >= HUB_INFLIGHT
        } else {
            active >= MAX_INFLIGHT
        }
    }

    fn distance_sq(tile: &VisibleTile, cam: &Camera) -> f64 {
        let x = (tile.world_min[0] + tile.world_max[0]) as f64 * 0.5 - cam.center.0;
        let y = (tile.world_min[1] + tile.world_max[1]) as f64 * 0.5 - cam.center.1;
        x * x + y * y
    }

    fn centered(mut tiles: Vec<VisibleTile>, cam: &Camera) -> Vec<VisibleTile> {
        tiles.sort_by(|a, b| Self::distance_sq(a, cam).total_cmp(&Self::distance_sq(b, cam)));
        tiles
    }

    fn backdrop(cam: &Camera, viewport: (f32, f32), full: &[VisibleTile]) -> Vec<VisibleTile> {
        let z = full.first().map_or(2, |tile| tile.id.0.saturating_sub(2).max(2));
        Self::centered(tile_cover(cam, viewport, z, 0.0), cam)
    }

    /// A low-detail geographic backdrop arrives before fine streets. Existing renderer parent
    /// fallback draws these tiles while requested children are still loading.
    pub fn request_view(&mut self, cam: &Camera, viewport: (f32, f32), moving: bool,
        _quality: crate::settings::MapQuality) -> Vec<VisibleTile> {
        // Return the geographic order for drawing and label caches. Only downloads need priority sorting.
        let full = self.visible(cam, viewport);
        let previous_zoom = self.last_request_zoom.replace(cam.zoom);
        let zooming = moving && previous_zoom.is_some_and(|last| (cam.zoom - last).abs() > 1e-5);
        self.ensure_template();
        if self.template.is_none() || self.slots_full() {
            return full;
        }
        let mut missing: Vec<_> = full.iter().copied()
            .filter(|tile| !self.uploaded.contains(&tile.id)).collect();
        if missing.is_empty() {
            if !self.family_hub && !moving && self.speculative.is_none() && full.first().is_some_and(|tile| tile.id.0 < MAX_VECTOR_Z) {
                self.preload_next(cam, viewport);
            }
        } else {
            let mut uncovered = Vec::new();
            let mut nearest_refinement = None;
            missing.retain(|tile| {
                let fallback = self.fallback_distance(tile.id);
                if fallback.is_none() { uncovered.push(*tile); }
                if !self.can_request(tile.id) { return false; }
                if zooming && fallback == Some(1) {
                    let distance = Self::distance_sq(tile, cam);
                    if nearest_refinement.is_none_or(|(best, _)| distance < best) {
                        nearest_refinement = Some((distance, *tile));
                    }
                    return false;
                }
                true
            });
            if !uncovered.is_empty() {
                let backdrop: Vec<_> = Self::backdrop(cam, viewport, &full).into_iter()
                    .filter(|tile| tile_overlaps_view(tile.id, &uncovered)).collect();
                self.request_missing(&backdrop);
            }
            if !self.slots_full() {
                self.request_missing(&Self::centered(missing, cam));
            }
            // Keep one central tile refining as the user zooms; uncovered areas take the available slots first.
            if let Some((_, tile)) = nearest_refinement {
                if self.inflight.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                    self.request_missing(std::slice::from_ref(&tile));
                }
            }
        }
        full
    }

    fn fallback_distance(&self, (z, x, y): TileId) -> Option<u8> {
        // A resident parent covers a zoom-in. Four resident children already cover a zoom-out.
        if (z > 0 && self.uploaded.contains(&(z - 1, x >> 1, y >> 1)))
            || (z < MAX_VECTOR_Z && (0..2).all(|dy| (0..2).all(|dx|
                self.uploaded.contains(&(z + 1, x * 2 + dx, y * 2 + dy)))))
        {
            return Some(1);
        }
        (2..=z).find(|&shift| self.uploaded.contains(&(z - shift, x >> shift, y >> shift)))
    }

    fn preload_next(&mut self, cam: &Camera, viewport: (f32, f32)) {
        if self.preload_candidates.as_ref().is_none_or(|last| last.camera != *cam || last.viewport != viewport) {
            let mut near = Self::centered(tile_cover(cam, viewport, MAX_VECTOR_Z, 1.0), cam);
            near.truncate(4);
            self.preload_candidates = Some(PreloadCandidates {
                camera: *cam, viewport, tiles: near.into_boxed_slice(),
            });
        }
        let Some(tile) = self.preload_candidates.as_ref().and_then(|near|
            near.tiles.iter().find(|tile| self.can_request(tile.id))).copied() else { return };
        self.request_missing(std::slice::from_ref(&tile));
        if self.requested.contains(&tile.id) { self.speculative = Some(tile.id); }
    }

    fn can_request(&self, id: TileId) -> bool {
        !self.uploaded.contains(&id) && !self.requested.contains(&id)
            && !self.failed.get(&id).is_some_and(|t| t.elapsed() < RETRY_AFTER)
    }

    /// Kick off tilejson + tile fetches for anything visible and not yet requested.
    /// Start the TileJSON fetch if it hasn't run, and take its result if it has.
    ///
    /// Called on every vector frame, and once at startup — a chase pack can ask for vector tiles
    /// while a raster basemap is showing, and without the template `pack_jobs` would quietly
    /// return nothing.
    pub fn ensure_template(&mut self) {
        while let Ok(t) = self.template_rx.try_recv() {
            self.template_requested = false;
            self.template_failed = t.is_none().then(wxdata::clock::Instant::now);
            self.template = t;
        }
        if self.template.is_some() || self.template_requested
            || self.template_failed.is_some_and(|t| t.elapsed() < RETRY_AFTER) {
            return;
        }
        self.template_requested = true;
        let client = self.client.clone();
        let tx = self.template_tx.clone();
        let dir = self.cache_root.clone();
        self.spawner.spawn(async move {
            let t = wxdata::task::timeout(TILE_TIMEOUT, fetch_tilejson(&client, dir.as_deref()))
                .await.ok().flatten();
            let _ = tx.send(t);
        });
    }

    pub fn request_missing(&mut self, visible: &[VisibleTile]) {
        self.ensure_template();
        let Some(template) = self.template.as_deref() else {
            return;
        };
        let generation = self.render_generation;
        let palette = self.palette;
        let theme = self.theme;
        let simplified = self.simplified;
        let details = self.details;
        let family_hub = self.family_hub;
        for v in visible {
            if self.slots_full() { break; }
            if !self.can_request(v.id) { continue; }
            self.requested.insert(v.id);
            let (z, x, y) = v.id;
            let tess_zoom = z as f64;
            let url = fill_template(template, z, x, y);
            let path = self
                .cache_root
                .as_ref()
                .map(|d| d.join(format!("{z}/{x}/{y}.pbf")));
            let client = self.client.clone();
            let tx = self.tx.clone();
            let id = v.id;
            let ctx = self.ctx.clone();
            let inflight = self.inflight.clone();
            self.inflight.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.spawner.spawn(async move {
                let started = wxdata::clock::Instant::now();
                let result = wxdata::task::timeout(
                    TILE_TIMEOUT + crate::tiles::BACKSTOP,
                    crate::tiles::load_tile_decoded(&client, &url, path.as_deref(), |bytes| async move {
                        #[cfg(target_arch = "wasm32")]
                        {
                            let payload = postcard::to_allocvec(&(bytes, id, palette, tess_zoom, theme, simplified, details))?;
                            let encoded = match wxdata::wasm_worker::tessellate_vector(&payload).await {
                                Ok(encoded) => encoded,
                                Err(wxdata::wasm_worker::Error::Unavailable) => build_worker_tile(&payload)?,
                                Err(e) => return Err(anyhow::anyhow!("vector tile worker: {e}")),
                            };
                            let tile = postcard::from_bytes::<FetchedVector>(&encoded)?;
                            anyhow::ensure!(tile.id == id, "Vector tile worker returned a different tile");
                            Ok(tile)
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        wxdata::task::blocking(move || {
                            let (vertices, indices, foreground_vertices, foreground_indices, labels) =
                                build_tile_detail(&bytes, id, palette, tess_zoom, theme, simplified, details)?;
                            Ok(FetchedVector { id, vertices, indices, foreground_vertices, foreground_indices, labels })
                        }).await?
                    }),
                ).await.ok().and_then(Result::ok).ok_or(id);
                log::debug!("basemap tile {id:?}: fetch and processing {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
                let _ = tx.send((generation, result));
                if !family_hub { inflight.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); }
                if let Some(ctx) = ctx { ctx.request_repaint(); }
            });
        }
    }

    /// Whether the vector basemap can be pre-downloaded yet (its tile-URL template has been
    /// fetched from TileJSON — happens shortly after the first vector view).
    pub fn packable(&self) -> bool {
        self.template.is_some()
    }

    /// Max zoom the vector source serves (for the chase-pack depth cap).
    pub fn max_pack_z(&self) -> u8 {
        MAX_VECTOR_Z
    }

    pub fn offline_template(&self) -> Option<String> {
        self.template.clone()
    }

    /// Build the `(url, cache_path)` jobs for an offline chase pack of the lon/lat bbox over
    /// `z_lo..=z_hi` (capped at the vector max zoom). Empty until the URL template is known. The
    /// `.pbf` cache path is snapshot-agnostic so a dark/light switch keeps the pre-downloads.
    pub fn pack_jobs(
        &self,
        min_lon: f64,
        min_lat: f64,
        max_lon: f64,
        max_lat: f64,
        z_lo: u8,
        z_hi: u8,
    ) -> Vec<crate::tiles::PackJob> {
        let root = self.cache_root.clone().or_else(|| cfg!(target_arch = "wasm32").then(|| PathBuf::from("vector")));
        let (Some(template), Some(root)) = (self.template.as_ref(), root.as_ref()) else {
            return Vec::new();
        };
        let z_hi = z_hi.min(MAX_VECTOR_Z);
        crate::tiles::pack_tile_ids(min_lon, min_lat, max_lon, max_lat, z_lo, z_hi)
            .into_iter()
            .map(|(z, x, y)| {
                (
                    fill_template(template, z, x, y),
                    root.join(format!("{z}/{x}/{y}.pbf")),
                )
            })
            .collect()
    }

    /// A pane stopped using vector tiles. Keep resident tiles for a later switch back, but
    /// discard queued tessellations without uploading them or blocking a future request.
    pub fn discard_pending(&mut self) {
        while let Some((generation, result)) = self.next_result() {
            if generation != self.render_generation { continue; }
            let id = match result { Ok(tile) => tile.id, Err(id) => id };
            self.requested.remove(&id);
            if self.speculative == Some(id) { self.speculative = None; }
        }
    }

    fn next_result(&mut self) -> Option<(u64, Result<FetchedVector, TileId>)> {
        self.deferred_ready.take().or_else(|| {
            let result = self.rx.try_recv().ok()?;
            // Release the slot here even for failed or stale jobs. A deferred upload is
            // counted separately in slots_full until it is consumed or discarded.
            if self.family_hub {
                self.inflight.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            }
            Some(result)
        })
    }

    /// Drain finished tessellations into upload-ready tiles (each returned once).
    pub fn drain_ready(&mut self) -> Vec<PendingVectorTile> {
        self.drain_ready_budget(&mut crate::map_work::UploadBudget::legacy_batch())
    }

    pub fn drain_ready_budget(&mut self, budget: &mut crate::map_work::UploadBudget) -> Vec<PendingVectorTile> {
        self.drain_ready_for_view(budget, &[])
    }

    /// Old view completions must not spend the upload budget ahead of tiles covering the
    /// camera's current view. Downloads often finish after the gesture ends; filtering only
    /// while moving misses them. Keep the one intentional speculative preload. Raw bytes remain
    /// in the tile cache, and removing `requested` lets a later view request them again.
    pub fn drain_ready_for_view(&mut self, budget: &mut crate::map_work::UploadBudget,
        visible: &[VisibleTile]) -> Vec<PendingVectorTile> {
        let mut ready = Vec::new();
        // Bound upload batches rather than allowing completed downloads to monopolize one
        // render frame. Leave the remainder queued and explicitly schedule the next frame.
        let mut examined = 0;
        while !budget.exhausted() && examined < 32 {
            let Some((generation, f)) = self.next_result() else { break };
            examined += 1;
            let completed_id = match &f { Ok(tile) => tile.id, Err(id) => *id };
            if generation != self.render_generation {
                continue;
            }
            let speculative = self.speculative == Some(completed_id);
            if speculative { self.speculative = None; }
            let f = match f {
                Ok(f) => f,
                // Out of `requested` so the next visibility pass is the retry, and into `failed`
                // so that pass is not the very next frame.
                Err(id) => {
                    self.requested.remove(&id);
                    self.failed.insert(id, wxdata::clock::Instant::now());
                    continue;
                }
            };
            if self.uploaded.peek(&f.id) == Some(&generation) {
                continue; // already resident at this generation
            }
            // Already resident children can fill gaps, but a zoom-out must not upload
            // newly finished detail that is finer than the requested view.
            if !visible.is_empty() && !speculative && ((self.family_hub && f.id.0 > visible[0].id.0)
                || !tile_overlaps_view(f.id, visible)) {
                self.requested.remove(&f.id);
                wxdata::stats::bump(wxdata::stats::Counter::VectorTileOffscreenSkips);
                continue;
            }
            let bytes = (f.vertices.len() + f.foreground_vertices.len()) * std::mem::size_of::<OverlayVertex>()
                + (f.indices.len() + f.foreground_indices.len()) * std::mem::size_of::<u32>();
            if !budget.take(bytes) {
                self.deferred_ready = Some((generation, Ok(f)));
                break;
            }
            match self.uploaded.push(f.id, generation) {
                Some((id, _)) if id == f.id => {} // refreshed in place
                Some((id, _)) => {
                    self.requested.remove(&id);
                    self.labels.remove(&id);
                    self.label_gen += 1;
                    self.vevicted.push(id);
                }
                None => {}
            }
            self.failed.remove(&f.id);
            self.labels.insert(f.id, f.labels);
            self.label_gen += 1;
            ready.push(PendingVectorTile {
                id: f.id,
                vertices: f.vertices,
                indices: f.indices,
                foreground_vertices: f.foreground_vertices,
                foreground_indices: f.foreground_indices,
            });
            wxdata::stats::bump(wxdata::stats::Counter::VectorTileUploads);
        }
        // The request pass runs before this drain. Refill Hub slots even if all results were stale.
        if budget.exhausted() || self.deferred_ready.is_some() || examined == 32
            || (self.family_hub && examined > 0) {
            if let Some(ctx) = &self.ctx {
                ctx.request_repaint();
            }
        }
        ready
    }

    /// Vector tiles the LRU pushed out since the last call, for the renderer to free.
    pub fn take_evicted(&mut self) -> Vec<TileId> {
        std::mem::take(&mut self.vevicted)
    }

    /// Keep this frame's tiles at the front of the LRU so a wide view can't evict what it draws.
    pub fn touch_visible(&mut self, visible: &[VisibleTile]) {
        self.protected.update(visible.iter().map(|tile| tile.id),
            self.protected_gen != Some(self.label_gen), || crate::render::select_vector_tiles(
                &visible.iter().map(|tile| tile.id).collect::<Vec<_>>(),
                self.uploaded.iter().map(|(id, _)| *id), self.family_hub));
        self.protected_gen = Some(self.label_gen);
        // Zoom-out can draw several cached children for every visible tile.
        let want = if self.family_hub { HUB_TILE_CACHE } else {
            VECTOR_TILE_CACHE.max(visible.len().max(self.protected.selected().len()) + 8)
        };
        for id in self.protected.selected() {
            self.uploaded.promote(id);
        }
        while self.uploaded.len() > want {
            if let Some((id, _)) = self.uploaded.pop_lru() {
                self.requested.remove(&id);
                self.labels.remove(&id);
                self.label_gen += 1;
                self.vevicted.push(id);
            }
        }
        if self.uploaded.cap().get() != want {
            self.uploaded.resize(NonZeroUsize::new(want).unwrap());
        }
    }

    /// Bumped whenever the label set changes, so callers can cache derived views of it.
    pub fn label_generation(&self) -> u64 {
        self.label_gen
    }

    /// Match the geometry's visible world copies before CPU projection, including pitched views.
    pub fn labels_for_view(&self, visible: &[VisibleTile]) -> Vec<PlaceLabel> {
        visible.iter().flat_map(|tile| {
            self.labels_for(std::iter::once(&tile.id)).into_iter().map(move |label| {
                let mut label = label.clone();
                label.world[0] += tile.world_copy() as f64;
                label
            })
        }).collect()
    }

    /// Labels for the given visible tile ids (for the egui text pass).
    pub fn labels_for<'a>(&'a self, ids: impl Iterator<Item = &'a TileId>) -> Vec<&'a PlaceLabel> {
        let mut labels = Vec::new();
        for &id in ids {
            let n = (1u32 << id.0) as f64;
            if let Some(exact) = self.labels.get(&id) {
                labels.extend(exact.iter().filter(|l|
                    ((l.world[0] * n).floor() as u32, (l.world[1] * n).floor() as u32) == (id.1, id.2)));
                continue;
            }
            // The GPU retains cached geography while a new detail level loads. Use the same
            // fallback for names/shields; looking up only exact ids blanked every label at once.
            let sources = crate::render::select_vector_tiles(&[id], self.labels.keys().copied(), self.family_hub);
            for source in &sources {
                if let Some(tile_labels) = self.labels.get(source) {
                    labels.extend(tile_labels.iter().filter(|l| {
                        ((l.world[0] * n).floor() as u32, (l.world[1] * n).floor() as u32)
                            == (id.1, id.2)
                            && !sources.iter().any(|&(z, x, y)| {
                                let n = (1u32 << z) as f64;
                                z > source.0 && ((l.world[0] * n).floor() as u32,
                                    (l.world[1] * n).floor() as u32) == (x, y)
                            })
                    }));
                }
            }
        }
        labels
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pack_validation_rejects_invalid_required_layer_features() {
        // Protobuf envelope and metadata are valid, but the water feature has geometry type 4.
        let tile = [0x1a, 13, 0x0a, 5, b'w', b'a', b't', b'e', b'r', 0x12, 2, 0x18, 4, 0x78, 2];
        assert!(super::Reader::new(tile.to_vec()).unwrap().get_layer_metadata().is_ok());
        assert!(super::validate_tile(&tile).is_err());
    }

    #[test]
    fn vector_tile_bytes_and_inflation_are_bounded() {
        use std::io::{Read, Write};
        let mut ordinary = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        ordinary.write_all(b"vector tile").unwrap();
        assert_eq!(super::maybe_gunzip(&ordinary.finish().unwrap()).unwrap(), b"vector tile");
        assert_eq!(super::maybe_gunzip(b"vector tile").unwrap(), b"vector tile");
        assert!(super::maybe_gunzip(&vec![0; crate::tiles::MAX_TILE_BYTES + 1]).is_err());

        let mut oversized = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::copy(&mut std::io::repeat(0).take(32 * 1024 * 1024), &mut oversized).unwrap();
        let compressed = oversized.finish().unwrap();
        assert!(compressed.len() < 64 * 1024, "small gzip reproduces the expansion attack");
        assert!(super::maybe_gunzip(&compressed).unwrap_err().to_string().contains("Decompressed vector tile"));
    }

    use super::*;

    #[test]
    fn blue_map_hides_regional_clutter_and_restores_detail_on_zoom() {
        assert!(!blue_regional_detail_visible("landuse", "residential", 7.0));
        assert!(blue_regional_detail_visible("landuse", "residential", 9.0));
        assert!(!blue_regional_detail_visible("transportation", "primary", 7.0));
        assert!(blue_regional_detail_visible("transportation", "primary", 7.5));
        assert!(!blue_regional_detail_visible("transportation", "secondary", 8.0));
        assert!(blue_regional_detail_visible("transportation", "secondary", 9.0));
        assert!(blue_regional_detail_visible("transportation", "motorway", 7.0));
        assert!(blue_regional_detail_visible("water", "", 7.0));
    }

    /// A single square building with OpenMapTiles render-height fields. Keep the source bytes
    /// independent of the vector decoder and the geometry builder exercised below.
    fn building_fixture() -> Vec<u8> {
        fn varint(mut value: u64) -> Vec<u8> {
            let mut out = Vec::new();
            while value >= 128 { out.push((value as u8) | 128); value >>= 7; }
            out.push(value as u8); out
        }
        fn scalar(tag: u8, value: u64) -> Vec<u8> {
            let mut out = vec![tag << 3]; out.extend(varint(value)); out
        }
        fn bytes(tag: u8, value: &[u8]) -> Vec<u8> {
            let mut out = vec![(tag << 3) | 2];
            out.extend(varint(value.len() as u64)); out.extend(value); out
        }
        let geometry: Vec<u8> = [9, 2000, 2000, 26, 2000, 0, 0, 2000, 1999, 0, 15]
            .into_iter().flat_map(varint).collect();
        let mut feature = bytes(2, &[0, 0, 1, 1, 2, 2]);
        feature.extend(scalar(3, 3)); // Polygon
        feature.extend(bytes(4, &geometry));
        let mut layer = bytes(1, b"building");
        layer.extend(bytes(2, &feature));
        for key in ["class", "render_height", "render_min_height"] {
            layer.extend(bytes(3, key.as_bytes()));
        }
        layer.extend(bytes(4, &bytes(1, b"residential")));
        layer.extend(bytes(4, &scalar(4, 32)));
        layer.extend(bytes(4, &scalar(4, 4)));
        layer.extend(scalar(5, 4096));
        layer.extend(scalar(15, 2));
        bytes(3, &layer)
    }

    #[test]
    fn pitched_buildings_use_source_heights_and_flat_view_does_not_upload_walls() {
        let bytes = building_fixture();
        let id = (14, 4203, 6089);
        let default = basemap_style::MapDetailStyle::default();
        let flat = build_tile_detail(&bytes, id, basemap_style::Palette::Dark, 14.0,
            crate::settings::Theme::Dark, false, default).unwrap();
        assert!(flat.0.len() > 4 && flat.1.len() >= 6, "building footprint decoded");
        assert!(flat.2.is_empty(), "flat view keeps no building wall/roof payload");

        let raised = build_tile_detail(&bytes, id, basemap_style::Palette::Dark, 14.0,
            crate::settings::Theme::Dark, false,
            basemap_style::MapDetailStyle { extrude_buildings: true, ..default }).unwrap();
        assert_eq!(raised.0.len(), 4, "footprint moves to the elevated draw band");
        assert!(raised.2.len() >= 8 && raised.3.len() >= 12);
        assert!(raised.2.iter().any(|v| v.offset[2] == -33.0), "32-metre roof");
        assert!(raised.2.iter().any(|v| v.offset[2] == -5.0), "4-metre base");
        assert!(raised.3.iter().all(|&i| i < raised.2.len() as u32));
    }

    #[test]
    fn street_zoom_vector_vertices_retain_tile_local_precision() {
        let id = (20, 930000, 412345);
        let n = (1u32 << id.0) as f64;
        let tile = build_tile_detail(&building_fixture(), id, basemap_style::Palette::Dark, 20.0,
            crate::settings::Theme::Dark, false, basemap_style::MapDetailStyle::default()).unwrap();
        for (x, y) in [(1000.0, 1000.0), (2000.0, 1000.0), (2000.0, 2000.0), (1000.0, 2000.0)] {
            let expected = [(id.1 as f64 + x / 4096.0) / n, (id.2 as f64 + y / 4096.0) / n];
            assert!(tile.0.iter().any(|vertex| {
                let actual = vertex.precise_world();
                (actual[0] - expected[0]).abs() * 256.0 * n < 0.001
                    && (actual[1] - expected[1]).abs() * 256.0 * n < 0.001
            }), "decoded building corner {expected:?} lost precision");
        }
    }

    fn test_manager() -> VectorTileManager {
        let (tx, rx) = std::sync::mpsc::channel();
        let (template_tx, template_rx) = std::sync::mpsc::channel();
        VectorTileManager {
            family_hub: false,
            spawner: crate::rt::Spawner::new(tokio::runtime::Handle::current()),
            client: reqwest::Client::new(),
            tx,
            rx,
            ctx: None,
            requested: HashSet::new(),
            inflight: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            failed: HashMap::new(),
            uploaded: LruCache::new(NonZeroUsize::new(VECTOR_TILE_CACHE).unwrap()),
            vevicted: Vec::new(),
            labels: HashMap::new(),
            render_generation: 0,
            label_gen: 0,
            protected_gen: None,
            protected: crate::render::VectorSelection::default(),
            palette: basemap_style::Palette::Dark,
            theme: crate::settings::Theme::Dark,
            simplified: false,
            details: basemap_style::MapDetailStyle::default(),
            cache_root: None,
            template: None,
            template_tx,
            template_rx,
            template_requested: false,
            template_failed: None,
            speculative: None,
            preload_candidates: None,
            deferred_ready: None,
            last_request_zoom: None,
            detail_level: std::cell::Cell::new(crate::tiles::DetailLevel::default()),
        }
    }

    // Small synthetic MVT, independent of network fixtures and tile providers.
    fn detail_fixture() -> Vec<u8> {
        map_fixture(&[])
    }

    fn map_fixture(routes: &[(&str, &str, &str)]) -> Vec<u8> {
        fn varint(mut value: u64) -> Vec<u8> {
            let mut out = Vec::new();
            while value >= 128 { out.push((value as u8) | 128); value >>= 7; }
            out.push(value as u8); out
        }
        fn scalar(tag: u8, value: u64) -> Vec<u8> {
            let mut out = vec![tag << 3]; out.extend(varint(value)); out
        }
        fn bytes(tag: u8, value: &[u8]) -> Vec<u8> {
            let mut out = vec![(tag << 3) | 2]; out.extend(varint(value.len() as u64)); out.extend(value); out
        }
        fn layer(name: &str, key: &str, classes: &[&str]) -> Vec<u8> {
            let mut out = bytes(1, name.as_bytes());
            for (i, class) in classes.iter().enumerate() {
                let mut feature = bytes(2, &[0, i as u8]);
                feature.extend(scalar(3, 2)); // LineString
                let geometry: Vec<u8> = [9, 20, 20 + 80 * i as u64, 10, 200, 0]
                    .into_iter().flat_map(varint).collect();
                feature.extend(bytes(4, &geometry));
                out.extend(bytes(2, &feature));
                out.extend(bytes(4, &bytes(1, class.as_bytes())));
            }
            out.extend(bytes(3, key.as_bytes()));
            out.extend(scalar(5, 4096)); out.extend(scalar(15, 2));
            bytes(3, &out)
        }
        if !routes.is_empty() {
            let mut tile = Vec::new();
            for name in ["transportation", "transportation_name"] {
                let mut out = bytes(1, name.as_bytes());
                for key in ["class", "network", "ref"] { out.extend(bytes(3, key.as_bytes())); }
                for (i, &(class, network, number)) in routes.iter().enumerate() {
                    let k = (3 * i) as u8;
                    let mut feature = bytes(2, &[0, k, 1, k + 1, 2, k + 2]);
                    feature.extend(scalar(3, 2));
                    feature.extend(bytes(4, &[9, 20, 10 + 10 * i as u8, 10, 80, 0]));
                    out.extend(bytes(2, &feature));
                    for value in [class, network, number] {
                        out.extend(bytes(4, &bytes(1, value.as_bytes())));
                    }
                }
                out.extend(scalar(5, 4096)); out.extend(scalar(15, 2));
                tile.extend(bytes(3, &out));
            }
            return tile;
        }
        let mut out = layer("boundary", "admin_level", &["4", "6"]);
        out.extend(layer("transportation", "class", &["motorway", "secondary"]));
        out.extend(layer("transportation_name", "ref", &["35"]));
        out
    }

    #[test]
    fn track_geography_keeps_route_numbers_unambiguous() {
        let bytes = map_fixture(&[
            ("motorway", "us-interstate", "35E"),
            ("trunk", "us-highway", "77"),
            ("primary", "us-state", "TX 11"),
        ]);
        let (roads, towns) = track_geography(&bytes, (10, 240, 399)).unwrap();
        assert!(towns.is_empty());
        assert_eq!(roads.iter().map(|road| road.name.as_str()).collect::<Vec<_>>(),
            ["I-35E", "US 77", "TX 11"]);
    }

    #[test]
    fn road_strokes_are_drawn_once_above_radar() {
        let bytes = detail_fixture();
        let id = (8, 65, 95);
        let defaults = basemap_style::MapDetailStyle::default();
        let roads = build_tile_detail(&bytes, id, basemap_style::Palette::Dark, 8.0,
            crate::settings::Theme::Dark, false, defaults).unwrap();
        let no_roads = build_tile_detail(&bytes, id, basemap_style::Palette::Dark, 8.0,
            crate::settings::Theme::Dark, false,
            basemap_style::MapDetailStyle { show_city_roads: false, ..defaults }).unwrap();
        assert_eq!(roads.0.len(), no_roads.0.len(), "base geometry excludes every road class");
        assert_eq!(roads.1, no_roads.1);
        assert!(roads.2.len() > no_roads.2.len(), "roads and casings occupy the foreground");
        assert!(roads.3.len() > no_roads.3.len());
        let casing = color(basemap_style::casing_with_details(basemap_style::Palette::Dark,
            "transportation", "motorway", defaults).unwrap().0);
        let road = color(basemap_style::stroke_with_details(basemap_style::Palette::Dark,
            "transportation", "motorway", defaults).unwrap().0);
        let last_casing = roads.2.iter().rposition(|vertex| vertex.color == casing).unwrap();
        let first_road = roads.2.iter().position(|vertex| vertex.color == road).unwrap();
        assert!(last_casing < first_road, "all casings must be drawn before the road surfaces");
    }

    #[test]
    fn highway_spine_reveals_roads_and_shields_together_as_the_map_zooms() {
        let bytes = detail_fixture();
        let p = basemap_style::Palette::HighwaySpine;
        let secondary = color(basemap_style::stroke(p, "transportation", "secondary").unwrap().0);
        let motorway = color(basemap_style::stroke(p, "transportation", "motorway").unwrap().0);
        let state = color(basemap_style::stroke(p, "boundary", "4").unwrap().0);
        for (zoom, below, above) in [(5, false, false), (6, false, false), (10, true, false), (13, false, true)] {
            let (base, _, foreground, _, labels) = build_tile(&bytes, (zoom, 8, 12), p, f64::from(zoom)).unwrap();
            assert!(base.iter().any(|v| v.color == state));
            assert_eq!(base.iter().any(|v| v.color == secondary), below);
            assert_eq!(foreground.iter().any(|v| v.color == secondary), above);
            assert_eq!(foreground.iter().any(|v| v.color == motorway), zoom >= 6);
            assert_eq!(labels.iter().any(|label| label.name == "35"), zoom >= 6);
        }
        let other = build_tile(&bytes, (5, 8, 12), basemap_style::Palette::Dark, 5.0).unwrap();
        assert!(!other.2.is_empty() && !other.4.is_empty());
    }

    #[test]
    fn obsidian_emphasizes_interstate_mainlines_only() {
        let p = basemap_style::Palette::Obsidian;
        let network = ("network".to_owned(), Value::String("us-interstate".into()));
        let ramp = Some(HashMap::from([network, ("ramp".to_owned(), Value::SInt(1))]));
        assert_eq!(obsidian_highway("motorway", &ramp), None);
        let bytes = map_fixture(&[
            ("motorway", "us-interstate", "20"),
            ("motorway", "us-interstate", "30"),
            ("trunk", "us-highway", "67"),
        ]);
        let (ink, width) = basemap_style::OBSIDIAN_INTERSTATE;
        let (ordinary, ordinary_width) = basemap_style::stroke(p, "transportation", "motorway").unwrap();
        assert!(width > ordinary_width && ink[2] > ordinary[2]);
        for z in [6, 8, 9, 10, 12, 14] {
            let (_, _, front, indices, labels) = build_tile(&bytes, (z, 1, 1), p, f64::from(z)).unwrap();
            assert_eq!(labels.iter().filter(|l| l.shield == RoadShield::Interstate
                && l.visible_at(f64::from(z))).count(), 2);
            assert!(front.iter().any(|v| v.color == color(ordinary)));
            // The overlapping US highway gets drawn before either interstate.
            let first = &front[indices[0] as usize];
            assert_eq!(first.color, color(ordinary));
            assert!(indices.iter().all(|&index| (index as usize) < front.len()));
            let last = &front[*indices.last().unwrap() as usize];
            assert_eq!(last.color, color(ink));
            assert!((last.offset[1].abs() * 2.0 - width).abs() < 0.01);
            let off = basemap_style::MapDetailStyle { show_city_roads: false, ..Default::default() };
            let hidden = build_tile_detail(&bytes, (z, 1, 1), p, f64::from(z),
                crate::settings::Theme::Dark, false, off).unwrap();
            assert!(hidden.2.is_empty() && hidden.4.is_empty());
        }
    }

    #[test]
    fn obsidian_keeps_major_routes_visible_at_dfw_scale() {
        let p = basemap_style::Palette::Obsidian;
        let bytes = map_fixture(&[
            ("motorway", "us-interstate", "35E"),
            ("motorway", "us-interstate", "635"),
            ("trunk", "us-highway", "75"),
            ("motorway", "us-state", "114"),
            ("primary", "us-highway", "77"),
        ]);
        let paint = |z| build_tile(&bytes, (z, 59, 103), p, f64::from(z)).unwrap();
        let national = paint(5);
        assert!(national.2.is_empty() && national.4.is_empty());
        let road = color(basemap_style::stroke(p, "transportation", "motorway").unwrap().0);
        let interstate = color(basemap_style::OBSIDIAN_INTERSTATE.0);
        for z in [6, 7] {
            let (_, _, front, _, labels) = paint(z);
            assert!(front.iter().any(|v| v.color == interstate));
            let visible: Vec<_> = labels.iter().filter(|l| l.visible_stable(6.175, false))
                .map(|l| l.name.as_str()).collect();
            assert_eq!(visible, ["35E", "75"]);
        }
        // At camera z8.675 the visible tile is z9, with z8 as a possible cached parent.
        for z in [8, 9] {
            let (base, _, front, _, labels) = paint(z);
            assert!(front.iter().any(|v| v.color == interstate));
            assert!(!base.iter().any(|v| v.color == interstate));
            assert!(base.iter().any(|v| v.color == road), "state route remains under radar");
            let label = |name: &str| labels.iter().find(|label| label.name == name).unwrap();
            assert!(label("35E").rank < label("635").rank);
            assert!(label("635").priority() < label("75").priority());
            for name in ["35E", "635", "75", "77"] { assert!(label(name).visible_stable(8.675, false)); }
            assert!(!label("114").visible_stable(8.675, true));
        }
        let close = paint(12);
        assert!(close.4.iter().all(|label| label.visible_stable(12.0, false)));
        assert!(!close.0.iter().any(|v| v.color == road));
    }

    #[test]
    fn all_themes_share_road_detail_and_respect_visibility() {
        let reference = basemap_style::Palette::Obsidian;
        for (class, first) in [
            ("motorway", 6), ("trunk", 6), ("primary", 7), ("secondary", 9),
            ("tertiary", 11), ("minor", 12), ("street", 12), ("service", 14),
        ] {
            let bytes = map_fixture(&[(class, "us-highway", "77")]);
            let width = basemap_style::stroke(reference, "transportation", class).unwrap().1;
            let casing = |p| basemap_style::casing(p, "transportation", class).map(|(_, w)| w);
            for theme in crate::workspace_style::Colorway::ALL {
                let p = theme.basemap().vector_palette().unwrap();
                let (ink, w) = basemap_style::stroke(p, "transportation", class).unwrap();
                assert_eq!(w, width, "{theme:?} {class}");
                assert_eq!(casing(p), casing(reference), "{theme:?} {class}");
                for (z, enabled) in [(first - 1, true), (first, true), (first, false)] {
                    let details = basemap_style::MapDetailStyle {
                        show_city_roads: enabled,
                        ..Default::default()
                    };
                    let (base, _, front, _, labels) = build_tile_detail(
                        &bytes, (z, 1, 1), p, f64::from(z), crate::settings::Theme::Dark, false, details,
                    ).unwrap();
                    let shown = base.iter().chain(&front).any(|v| v.color == color(ink));
                    assert_eq!(shown, enabled && z == first, "{theme:?} {class} at z{z}");
                    if !enabled { assert!(labels.is_empty()); }
                    if class == "service" { assert!(front.is_empty()); }
                }
            }
        }
    }

    #[test]
    fn regional_road_simplification_keeps_junctions_and_endpoints() {
        let mut b = Path::builder();
        let line = geo_types::LineString::from(vec![
            (0.0, 0.0), (2.0, 0.25), (16.0, 0.0), (16.0, 16.0), (17.0, 16.0),
        ]);
        add_regional_line(&mut b, &line, 256.0, 0.5);
        let points: Vec<_> = b.build().iter().filter_map(|event| match event {
            lyon::path::Event::Begin { at } => Some(at),
            lyon::path::Event::Line { to, .. } => Some(to),
            _ => None,
        }).collect();
        assert_eq!(points, [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (17.0, 16.0)]
            .map(|(x, y)| tile_point(x, y, 256.0)));
    }

    #[test]
    fn radar_maps_preserve_landmarks_at_each_zoom_and_across_workers() {
        let bytes = detail_fixture();
        for theme in crate::workspace_style::Colorway::ALL {
            let p = theme.basemap().vector_palette().unwrap();
            assert!(p.shared_roads());
            let national = build_tile(&bytes, (5, 8, 12), p, 5.0).unwrap();
            assert!(national.4.is_empty(), "{p:?} should hide national route labels");
            let road = color(basemap_style::stroke(p, "transportation", "motorway").unwrap().0);
            let county = color(basemap_style::stroke(p, "boundary", "6").unwrap().0);
            let payload = postcard::to_allocvec(&(&bytes, (10u8, 8u32, 12u32), p, 10.0f64,
                crate::settings::Theme::Dark, false, basemap_style::MapDetailStyle::default())).unwrap();
            let regional: FetchedVector = postcard::from_bytes(&build_worker_tile(&payload).unwrap()).unwrap();
            let in_front = |c| regional.foreground_vertices.iter().any(|v| v.color == c);
            assert!(in_front(county), "{p:?}");
            assert!(!in_front(road), "{p:?}");
            assert_ne!(in_front(road), regional.vertices.iter().any(|v| v.color == road), "{p:?}");
            let close = build_tile(&bytes, (13, 8, 12), p, 13.0).unwrap();
            assert!(close.2.iter().any(|v| v.color == road), "{p:?} should restore streets");
        }
    }

    #[test]
    fn detail_controls_change_real_geometry_and_worker_results() {
        let bytes = detail_fixture();
        let id = (8, 65, 95);
        let palette = basemap_style::Palette::Presentation;
        let theme = crate::settings::Theme::Dark;
        let defaults = basemap_style::MapDetailStyle::default();
        let all = build_tile_detail(&bytes, id, palette, 8.0, theme, false, defaults).unwrap();
        assert!(all.0.len() > 4 && !all.2.is_empty());
        let hidden = basemap_style::MapDetailStyle {
            states: basemap_style::BoundaryAppearance { enabled: false, ..Default::default() },
            counties: basemap_style::BoundaryAppearance { enabled: false, ..Default::default() },
            show_city_roads: false,
            extrude_buildings: false,
        };
        let nothing = build_tile_detail(&bytes, id, palette, 8.0, theme, false, hidden).unwrap();
        assert_eq!(nothing.0.len(), 4, "only the land quad remains");
        assert!(nothing.2.is_empty() && nothing.4.is_empty());
        let only_county = basemap_style::MapDetailStyle {
            counties: basemap_style::BoundaryAppearance { enabled: true, color: Some([40,90,150]), width: Some(2.5) },
            ..hidden
        };
        let direct = build_tile_detail(&bytes, id, palette, 8.0, theme, false, only_county).unwrap();
        assert!(direct.0.len() > 4 && direct.0.len() < all.0.len());
        assert!(direct.0[4..].iter().all(|vertex| vertex.color == color([40,90,150,255])));
        let payload = postcard::to_allocvec(&(bytes, id, palette, 8.0, theme, false, only_county)).unwrap();
        let encoded = build_worker_tile(&payload).unwrap();
        let result: FetchedVector = postcard::from_bytes(&encoded).unwrap();
        assert_eq!(bytemuck::cast_slice::<_, u8>(&result.vertices), bytemuck::cast_slice::<_, u8>(&direct.0));
        assert_eq!(result.indices, direct.1);
    }

    #[tokio::test]
    async fn details_changes_discard_stale_jobs_without_cancelling_new_requests() {
        let mut manager = test_manager();
        let id = (8, 65, 95);
        let old = manager.render_generation;
        let details = basemap_style::MapDetailStyle { show_city_roads: false, ..Default::default() };
        assert!(manager.set_details(details));
        assert!(!manager.set_details(details), "stable settings must not rebuild tiles every frame");
        manager.requested.insert(id);
        manager.speculative = Some(id);
        manager.tx.send((old, Err(id))).unwrap();
        manager.tx.send((old, Ok(FetchedVector { id, vertices: vec![], indices: vec![],
            foreground_vertices: vec![], foreground_indices: vec![], labels: vec![] }))).unwrap();
        assert!(manager.drain_ready().is_empty());
        assert!(manager.requested.contains(&id));
        assert_eq!(manager.speculative, Some(id));
        assert!(!manager.failed.contains_key(&id));
        manager.tx.send((manager.render_generation, Ok(FetchedVector { id, vertices: vec![], indices: vec![],
            foreground_vertices: vec![], foreground_indices: vec![], labels: vec![] }))).unwrap();
        assert_eq!(manager.drain_ready().len(), 1);
    }

    #[tokio::test]
    async fn antimeridian_labels_follow_visible_geometry_in_flat_and_pitched_views() {
        let mut manager = test_manager();
        let vp = (1000.0, 800.0);
        for (center_lon, label_lon) in [(179.0, -179.0), (-179.0, 179.0)] {
            let world = crate::render::mercator::lonlat_to_world(label_lon, 1.0);
            let child = (5, (world.0 * 32.0).floor() as u32, (world.1 * 32.0).floor() as u32);
            let parent = (4, child.1 >> 1, child.2 >> 1);
            for resident in [child, parent] {
                manager.labels.clear();
                manager.labels.insert(resident, vec![PlaceLabel { name: "Dateline".into(),
                    world: [world.0, world.1], city: true, rank: 1,
                    shield: RoadShield::None, min_zoom: 0.0 }]);
                for pitch in [0.0, 55.0] {
                    let mut camera = Camera::at_lonlat(center_lon, 0.0, 5.0);
                    camera.pitch_deg = pitch;
                    camera.bearing_deg = if pitch == 0.0 { 0.0 } else { 30.0 };
                    let visible = crate::tiles::tile_cover(&camera, vp, 5, 0.0);
                    let labels = manager.labels_for_view(&visible);
                    assert_eq!(labels.len(), 1);
                    let tile = visible.iter().find(|tile| tile.id == child).unwrap();
                    assert_eq!(labels[0].world[0], world.0 + tile.world_copy() as f64);
                    let projected = camera.world_to_screen((labels[0].world[0], labels[0].world[1]), vp);
                    assert!((0.0..vp.0).contains(&projected.0) && (0.0..vp.1).contains(&projected.1), "{projected:?}");
                }
            }
        }
    }

    #[tokio::test]
    async fn labels_follow_cached_geography_through_zoom_and_partial_loads() {
        let mut manager = test_manager();
        let parent = (4, 3, 5);
        let child = (5, 6, 10);
        let sibling = (5, 7, 10);
        let label = |name: &str, x| PlaceLabel {
            name: name.into(), world: [x, 10.5 / 32.0], city: true,
            rank: 1, shield: RoadShield::None, min_zoom: 0.0,
        };
        manager.labels.insert(parent, vec![label("old left", 6.5 / 32.0), label("right", 7.5 / 32.0)]);
        assert_eq!(manager.labels_for([&child, &sibling].into_iter()).len(), 2,
            "zoom-in must retain names before child tiles arrive");
        manager.labels.insert(child, vec![label("new left", 6.5 / 32.0)]);
        let names: Vec<_> = manager.labels_for([&child, &sibling].into_iter())
            .into_iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["new left", "right"], "partial loads must not duplicate or erase neighbors");
        manager.labels.remove(&parent);
        assert_eq!(manager.labels_for([&parent].into_iter())[0].name, "new left",
            "zoom-out retains child labels while its parent loads");
    }

    #[tokio::test]
    async fn exact_tile_labels_win_and_stay_within_their_requested_tile() {
        let mut manager = test_manager();
        let tile = (5, 6, 10);
        let label = |name: &str, x| PlaceLabel {
            name: name.into(), world: [x, 10.5 / 32.0], city: true,
            rank: 1, shield: RoadShield::None, min_zoom: 0.0,
        };
        manager.labels.insert((4, 3, 5), vec![label("parent", 6.5 / 32.0)]);
        manager.labels.insert((6, 13, 21), vec![label("child", 6.5 / 32.0)]);
        manager.labels.insert(tile, vec![label("exact", 6.5 / 32.0), label("outside", 7.5 / 32.0)]);
        let names: Vec<_> = manager.labels_for([&tile].into_iter()).into_iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["exact"]);
        manager.labels.insert(tile, Vec::new());
        assert!(manager.labels_for([&tile].into_iter()).is_empty(), "an empty exact tile must not revive stale names");
    }

    #[tokio::test]
    async fn byte_budget_defers_a_tile_without_loss_and_discards_a_stale_deferred_generation() {
        let queue = |m: &mut VectorTileManager| {
            for x in 0..2 {
                m.tx.send((m.render_generation, Ok(FetchedVector {
                    id:(4,x,5),vertices:vec![OverlayVertex::new([0.0,0.0], [1.0;4], [0.0;3]);3],
                    indices:if x==1 { (0..(3<<20)/4).map(|i| i%3).collect() } else { vec![0,1,2] },
                    foreground_vertices:Vec::new(),foreground_indices:Vec::new(),labels:Vec::new(),
                }))).unwrap();
            }
        };
        let mut m=test_manager();queue(&mut m);
        let first=m.drain_ready_budget(&mut crate::map_work::UploadBudget::frame(true));
        assert_eq!(first.len(),1);assert_eq!(first[0].id,(4,0,5));assert!(m.deferred_ready.is_some());
        let next=m.drain_ready_budget(&mut crate::map_work::UploadBudget::frame(true));
        assert_eq!(next.len(),1);assert_eq!(next[0].id,(4,1,5));assert!(m.deferred_ready.is_none());
        let mut m=test_manager();queue(&mut m);
        assert_eq!(m.drain_ready_budget(&mut crate::map_work::UploadBudget::frame(true)).len(),1);
        m.set_simplified(true);
        assert!(m.drain_ready_budget(&mut crate::map_work::UploadBudget::frame(true)).is_empty());
        assert!(!m.uploaded.contains(&(4,1,5)));
    }

    #[test]
    fn backdrop_parents_cover_the_requested_view_before_fine_tiles() {
        let camera = Camera::at_lonlat(-93.72, 41.73, 7.4);
        let full = tile_cover(&camera, (1440.0,1000.0), MAX_VECTOR_Z, 0.0);
        let parents = VectorTileManager::backdrop(&camera,(1440.0,1000.0),&full);
        assert!(parents.len()<full.len());
        for tile in &full {
            assert!(parents.iter().any(|parent| {
                let shift=tile.id.0-parent.id.0;
                (tile.id.1>>shift,tile.id.2>>shift)==(parent.id.1,parent.id.2)
            }));
        }
    }

    #[tokio::test]
    async fn cached_zoom_coverage_prioritizes_current_detail_over_redundant_backdrops() {
        let mut manager = test_manager();
        manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let viewport = (800.0, 600.0);
        let full = VectorTileManager::centered(manager.visible(&camera, viewport), &camera);
        for tile in &full {
            let (z, x, y) = tile.id;
            manager.uploaded.put((z - 1, x >> 1, y >> 1), 0);
        }

        let drawn = manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Full);
        assert_eq!(drawn, manager.visible(&camera, viewport));

        let expected: HashSet<_> = full.iter().take(MAX_INFLIGHT).map(|tile| tile.id).collect();
        assert_eq!(manager.requested, expected,
            "cached parents already cover this zoom; spend download slots on current detail");
    }

    #[tokio::test]
    async fn zoom_defers_only_refinement_with_nearby_coverage_and_resumes_on_pan_or_settle() {
        let viewport = (800.0, 600.0);
        for (previous, zoom, pan_after) in [(8.0, 9.0, true), (10.0, 9.0, false)] {
            let mut manager = test_manager();
            let mut camera = Camera::at_lonlat(-97.0, 32.0, previous);
            // Seed the visible fallback without scheduling real I/O.
            manager.template_requested = true;
            manager.request_view(&camera, viewport, false, crate::settings::MapQuality::Auto);
            camera.zoom = zoom;
            let full = manager.visible(&camera, viewport);
            for tile in &full {
                let (z, x, y) = tile.id;
                if previous < zoom {
                    manager.uploaded.put((z - 1, x >> 1, y >> 1), 0);
                } else {
                    for dy in 0..2 {
                        for dx in 0..2 { manager.uploaded.put((z + 1, x * 2 + dx, y * 2 + dy), 0); }
                    }
                }
            }
            manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
            assert_eq!(manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Auto), full);
            let nearest = VectorTileManager::centered(full.clone(), &camera)[0].id;
            assert_eq!(manager.requested, HashSet::from([nearest]), "only refine the center while zooming");
            if pan_after { camera.pan_pixels(2.0, 0.0, viewport); }
            manager.request_view(&camera, viewport, pan_after, crate::settings::MapQuality::Auto);
            assert_eq!(manager.requested.len(), MAX_INFLIGHT, "fixed-zoom pan/settle must refine at full concurrency");
            assert!(manager.requested.iter().all(|id| id.0 == 9));
        }
    }

    #[tokio::test]
    async fn zoom_out_reserves_backdrops_for_incomplete_child_coverage() {
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let viewport = (800.0, 600.0);
        for leave_gap in [false, true] {
            let mut manager = test_manager();
            manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
            let visible = manager.visible(&camera, viewport);
            let (z, x, y) = visible[0].id;
            let gap_backdrop = (z - 2, x >> 2, y >> 2);
            for tile in &visible {
                let (z, x, y) = tile.id;
                for dy in 0..2 {
                    for dx in 0..2 {
                        if leave_gap && tile.id == visible[0].id && (dx, dy) == (0, 0) { continue; }
                        manager.uploaded.put((z + 1, x * 2 + dx, y * 2 + dy), 0);
                    }
                }
            }
            manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Auto);
            assert_eq!(manager.requested.contains(&gap_backdrop), leave_gap);
            assert!(manager.requested.iter().all(|id| id.0 == z || (leave_gap && *id == gap_backdrop)));
        }
    }

    #[tokio::test]
    async fn cold_view_still_requests_backdrops_before_current_detail() {
        let mut manager = test_manager();
        let viewport = (800.0, 600.0);
        let mut camera = Camera::at_lonlat(-97.0, 32.0, 8.0);
        manager.template_requested = true;
        manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Auto);
        manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
        camera.zoom = 9.0;
        let full = manager.visible(&camera, viewport);
        let backdrop = VectorTileManager::backdrop(&camera, viewport, &full);

        manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Full);

        assert!(!backdrop.is_empty());
        for tile in backdrop.iter().take(MAX_INFLIGHT) {
            assert!(manager.requested.contains(&tile.id), "blank areas need a backdrop first");
        }
        assert!(manager.requested.len() <= MAX_INFLIGHT);
    }

    #[tokio::test]
    async fn partial_pan_loads_backdrops_only_for_newly_exposed_geography() {
        let mut manager = test_manager();
        manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let viewport = (800.0, 600.0);
        let full = manager.visible(&camera, viewport);
        let backdrop = VectorTileManager::backdrop(&camera, viewport, &full);
        assert!(backdrop.len() > 1);
        let covered = backdrop[0].id;
        for tile in &full {
            if tile_overlaps_view(covered, std::slice::from_ref(tile)) {
                manager.uploaded.put(tile.id, 0);
            }
        }

        manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Full);

        assert!(!manager.requested.contains(&covered));
        assert!(manager.requested.contains(&backdrop[1].id));
        assert!(manager.requested.len() <= MAX_INFLIGHT);
    }

    #[tokio::test]
    async fn family_hub_bounds_cover_and_cache_without_clipping_world_copies_or_preloading() {
        let mut m = test_manager();
        m.family_hub = true;
        m.template = Some("https://example.invalid/{z}/{x}/{y}".into());
        let mut cam = Camera::at_lonlat(179.0, 5.0, 9.0);
        assert_eq!(m.visible(&cam, (800.0, 600.0))[0].id.0, 8);
        let viewport = (4096.0, 2160.0);
        for (zoom, globe) in [(9.0, false), (2.0, false), (4.0, true)] {
            cam.zoom = zoom;
            cam.set_globe(globe);
            let full = m.visible(&cam, viewport);
            assert!(!full.is_empty());
            assert!(full.iter().map(|t| t.id).collect::<HashSet<_>>().len() <= HUB_VISIBLE_TILES);
            assert_eq!(full, tile_cover(&cam, viewport, full[0].id.0, 0.0));
            if !globe { assert!(full.iter().any(|tile| tile.world_copy() != 0)); }
            m.touch_visible(&full);
            assert_eq!(m.uploaded.cap().get(), HUB_TILE_CACHE);
            for tile in full { m.uploaded.put(tile.id, 0); }
            m.request_view(&cam, viewport, false, crate::settings::MapQuality::Full);
            assert!(m.requested.is_empty());
        }
    }

    #[tokio::test]
    async fn family_hub_pending_slots_include_deferred_work_and_drop_stale_zoom_detail() {
        let mut m = test_manager();
        m.family_hub = true;
        let visible = [VisibleTile { id: (6, 12, 20), world_min: [0.0; 2], world_max: [1.0; 2] }];
        for id in [visible[0].id, (8, 48, 80)] {
            m.requested.insert(id);
            m.inflight.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            m.tx.send((0, Ok(FetchedVector {
                id, vertices: Vec::new(), indices: vec![0],
                foreground_vertices: Vec::new(), foreground_indices: Vec::new(), labels: Vec::new(),
            }))).unwrap();
        }
        assert!(m.slots_full());
        let mut budget = crate::map_work::UploadBudget::frame(true);
        assert!(budget.take(2 << 20));
        assert!(m.drain_ready_for_view(&mut budget, &visible).is_empty());
        assert!(m.deferred_ready.is_some() && m.slots_full());
        let ready = m.drain_ready_for_view(&mut crate::map_work::UploadBudget::frame(false), &visible);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].id, visible[0].id);
        assert!(!m.slots_full());
        assert!(!m.requested.contains(&(8, 48, 80)));
        assert!(!m.labels.contains_key(&(8, 48, 80)));
    }

    #[tokio::test]
    async fn current_view_drops_offscreen_uploads_but_keeps_visible_and_parent_tiles() {
        let mut manager = test_manager();
        let visible = [VisibleTile { id: (6, 12, 20), world_min: [0.0; 2], world_max: [1.0; 2] }];
        let offscreen = (6, 13, 20);
        let parent = (5, 6, 10);
        for id in [offscreen, parent, visible[0].id] {
            manager.requested.insert(id);
            manager.tx.send((manager.render_generation, Ok(FetchedVector {
                id, vertices: Vec::new(), indices: Vec::new(),
                foreground_vertices: Vec::new(), foreground_indices: Vec::new(), labels: Vec::new(),
            }))).unwrap();
        }
        let uploaded = manager.drain_ready_for_view(&mut crate::map_work::UploadBudget::frame(false), &visible);
        assert_eq!(uploaded.iter().map(|tile| tile.id).collect::<Vec<_>>(), [parent, visible[0].id]);
        assert!(!manager.requested.contains(&offscreen), "a later view may request it again");
        assert!(!manager.uploaded.contains(&offscreen));
        assert!(manager.uploaded.contains(&parent));
        assert!(tile_overlaps_view((7, 24, 40), &visible), "child fallback remains useful");
        assert!(!tile_overlaps_view((6, 13, 20), &visible));
    }

    #[tokio::test]
    async fn speculative_preload_survives_offscreen_filter() {
        let mut manager = test_manager();
        let id = (6, 13, 20);
        manager.speculative = Some(id);
        manager.requested.insert(id);
        manager.tx.send((manager.render_generation, Ok(FetchedVector {
            id, vertices: Vec::new(), indices: Vec::new(),
            foreground_vertices: Vec::new(), foreground_indices: Vec::new(), labels: Vec::new(),
        }))).unwrap();
        let visible = [VisibleTile { id: (6, 12, 20), world_min: [0.0; 2], world_max: [1.0; 2] }];
        let uploaded = manager.drain_ready_for_view(&mut crate::map_work::UploadBudget::frame(false), &visible);
        assert_eq!(uploaded.iter().map(|tile| tile.id).collect::<Vec<_>>(), [id]);
        assert_eq!(manager.speculative, None);
    }

    #[tokio::test]
    async fn completed_tiles_are_uploaded_in_bounded_batches() {
        let mut manager = test_manager();
        for x in 0..5 {
            manager.tx.send((manager.render_generation, Ok(FetchedVector {
                id: (4, x, 5), vertices: Vec::new(), indices: Vec::new(),
                foreground_vertices: Vec::new(), foreground_indices: Vec::new(), labels: Vec::new(),
            }))).unwrap();
        }
        assert_eq!(manager.drain_ready().len(), 2);
        assert_eq!(manager.drain_ready().len(), 2);
        assert_eq!(manager.drain_ready().len(), 1);
        assert!(manager.drain_ready().is_empty());
    }

    #[tokio::test]
    async fn moving_performance_view_requests_full_zoom_without_losing_settled_detail() {
        let mut manager = test_manager();
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let full = manager.visible(&camera, (800.0, 600.0));
        let moving = manager.request_view(&camera, (800.0, 600.0), true,
            crate::settings::MapQuality::Performance);
        assert_eq!(moving.iter().map(|tile| tile.id).collect::<HashSet<_>>(),
            full.iter().map(|tile| tile.id).collect());
        let settled = manager.request_view(&camera, (800.0, 600.0), false,
            crate::settings::MapQuality::Full);
        assert_eq!(settled.iter().map(|tile| tile.id).collect::<HashSet<_>>(),
            full.iter().map(|tile| tile.id).collect());
    }

    #[tokio::test]
    async fn draw_order_stays_geographic_while_requests_use_the_camera_center() {
        let viewport = (905.0, 1029.0);
        for zoom in [3.0, 5.0, 8.0, 12.0, 14.0, 17.0] {
            let mut manager = test_manager();
            manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
            manager.inflight.store(MAX_INFLIGHT, std::sync::atomic::Ordering::Relaxed);
            let camera = Camera::at_lonlat(-99.47843, 32.77719, zoom);
            let cover = manager.visible(&camera, viewport);
            let drawn = manager.request_view(&camera, viewport, true, crate::settings::MapQuality::Auto);
            assert_eq!(drawn, cover, "request priority reordered the draw list at zoom {zoom}");
            assert!(manager.requested.is_empty());
        }
    }

    #[tokio::test]
    async fn settled_prefetch_can_skip_a_cooling_candidate_until_retry() {
        let mut manager = test_manager();
        manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
        let viewport = (905.0, 1029.0);
        let camera = Camera::at_lonlat(-99.47843, 32.77719, 8.0);
        for tile in manager.visible(&camera, viewport) { manager.uploaded.put(tile.id, 0); }
        let near = VectorTileManager::centered(tile_cover(&camera, viewport, MAX_VECTOR_Z, 1.0), &camera);
        manager.failed.insert(near[0].id, wxdata::clock::Instant::now());
        manager.request_view(&camera, viewport, false, crate::settings::MapQuality::Auto);
        assert_eq!(manager.speculative, Some(near[1].id));

        manager.tx.send((manager.render_generation, Err(near[1].id))).unwrap();
        manager.drain_ready();
        manager.failed.insert(near[0].id, wxdata::clock::Instant::now() - RETRY_AFTER);
        manager.request_view(&camera, viewport, false, crate::settings::MapQuality::Auto);
        assert_eq!(manager.speculative, Some(near[0].id), "expiry must make it eligible again");
    }

    #[test]
    fn visible_tiles_are_requested_center_first() {
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let tiles = VectorTileManager::centered(
            tile_cover(&camera, (800.0, 600.0), MAX_VECTOR_Z, 0.0), &camera);
        let distance = |tile: &VisibleTile| {
            let x = (tile.world_min[0] + tile.world_max[0]) as f64 * 0.5 - camera.center.0;
            let y = (tile.world_min[1] + tile.world_max[1]) as f64 * 0.5 - camera.center.1;
            x * x + y * y
        };
        assert!(tiles.windows(2).all(|p| distance(&p[0]) <= distance(&p[1])));
    }

    #[tokio::test]
    async fn simplified_quality_invalidates_rich_geometry_once() {
        let mut manager = test_manager();
        let generation = manager.render_generation;
        assert!(manager.set_simplified(true));
        assert!(manager.render_generation > generation);
        assert!(!manager.set_simplified(true));
    }

    #[tokio::test]
    async fn preload_keeps_one_speculative_request_in_flight() {
        let mut manager = test_manager();
        manager.template = Some("https://example.invalid/{z}/{x}/{y}".into());
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let visible = manager.visible(&camera, (800.0, 600.0));
        for tile in &visible { manager.uploaded.put(tile.id, 0); }
        manager.request_view(&camera, (800.0, 600.0), false, crate::settings::MapQuality::Full);
        let first = manager.speculative.expect("preload");
        manager.request_view(&camera, (800.0, 600.0), false, crate::settings::MapQuality::Full);
        assert_eq!(manager.speculative, Some(first));
    }

    #[tokio::test]
    async fn visible_fallback_is_protected_from_eviction() {
        let mut manager = test_manager();
        manager.uploaded.resize(NonZeroUsize::new(VECTOR_TILE_CACHE + 8).unwrap());
        let parent = (5, 7, 12);
        for x in 0..VECTOR_TILE_CACHE as u32 + 7 { manager.uploaded.put((9, x, 20), 0); }
        manager.uploaded.put(parent, 0);
        manager.touch_visible(&[VisibleTile { id: (6, 14, 24), world_min: [0.0; 2], world_max: [1.0; 2] }]);
        assert!(manager.uploaded.contains(&parent));
        assert!(!manager.take_evicted().contains(&parent));
    }

    #[tokio::test]
    async fn protection_cache_follows_uploads_evictions_and_style_changes() {
        let mut manager = test_manager();
        let parent = (5, 7, 12);
        let child = (6, 14, 24);
        let visible = [VisibleTile { id: child, world_min: [0.0; 2], world_max: [1.0; 2] }];
        let queue = |manager: &mut VectorTileManager, id| {
            manager.tx.send((manager.render_generation, Ok(FetchedVector {
                id, vertices: Vec::new(), indices: Vec::new(), foreground_vertices: Vec::new(),
                foreground_indices: Vec::new(), labels: Vec::new(),
            }))).unwrap();
        };
        queue(&mut manager, parent);
        assert_eq!(manager.drain_ready().len(), 1);
        manager.touch_visible(&visible);
        assert_eq!(manager.protected.selected(), &[parent]);
        for _ in 0..60 { manager.touch_visible(&visible); }
        assert_eq!(manager.protected_gen, Some(manager.label_gen));

        queue(&mut manager, child);
        assert_eq!(manager.drain_ready().len(), 1);
        manager.touch_visible(&visible);
        assert_eq!(manager.protected.selected(), &[child], "new exact geometry replaces its parent");

        // Real completion eviction changes residency even without a different camera.
        for x in 0..VECTOR_TILE_CACHE as u32 {
            queue(&mut manager, (9, x, 0));
            manager.drain_ready();
        }
        assert!(!manager.uploaded.contains(&child));
        manager.touch_visible(&visible);
        assert!(manager.protected.selected().is_empty());

        queue(&mut manager, parent);
        manager.drain_ready();
        manager.touch_visible(&visible);
        assert_eq!(manager.protected.selected(), &[parent]);
        assert!(manager.set_style(basemap_style::Palette::Light));
        manager.touch_visible(&visible);
        assert!(manager.protected.selected().is_empty(), "style clear invalidates protection");
    }

    #[tokio::test]
    async fn zoom_out_keeps_all_visible_fallback_tiles_until_replacements_arrive() {
        let mut manager = test_manager();
        let count = VECTOR_TILE_CACHE + 16;
        manager.uploaded.resize(NonZeroUsize::new(count).unwrap());
        let visible: Vec<_> = (0..count as u32 / 4).map(|x|
            VisibleTile { id: (8, x, 0), world_min: [0.0; 2], world_max: [1.0; 2] }).collect();
        for tile in &visible {
            for dy in 0..2 {
                for dx in 0..2 {
                    let id = (9, tile.id.1 * 2 + dx, dy);
                    manager.uploaded.put(id, 0);
                    manager.labels.insert(id, Vec::new());
                }
            }
        }
        manager.touch_visible(&visible);
        assert_eq!(manager.uploaded.len(), count, "visible fallback children must not be evicted");
        assert!(manager.take_evicted().is_empty());
        // Once the camera leaves, the cache returns to its normal bound.
        manager.touch_visible(&[]);
        assert_eq!(manager.uploaded.len(), VECTOR_TILE_CACHE);
        assert_eq!(manager.labels.len(), VECTOR_TILE_CACHE);
    }

    #[test]
    fn worker_tile_matches_inline_geometry_and_rejects_invalid_jobs() {
        let id = (8, 65, 95);
        let palette = basemap_style::Palette::Dark;
        let theme = crate::settings::Theme::Dark;
        let payload = postcard::to_allocvec(&(vec![] as Vec<u8>, id, palette, 8.0, theme, false, basemap_style::MapDetailStyle::default())).unwrap();
        let encoded = build_worker_tile(&payload).unwrap();
        let result: FetchedVector = postcard::from_bytes(&encoded).unwrap();
        let (vertices, indices, _, _, labels) =
            build_tile_with_theme(&[], id, palette, 8.0, theme).unwrap();
        assert_eq!(result.id, id);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&result.vertices), bytemuck::cast_slice::<_, u8>(&vertices));
        assert_eq!(result.indices, indices);
        assert_eq!(result.labels.len(), labels.len());
        assert!(build_worker_tile(b"not a tile job").is_err());
        let invalid = postcard::to_allocvec(&(b"not MVT".to_vec(), id, palette, 8.0, theme, false, basemap_style::MapDetailStyle::default())).unwrap();
        assert!(build_worker_tile(&invalid).is_err(), "invalid MVT must not become a successful land-only tile");
        assert!(build_tile(&[0x1f, 0x8b, 0x08], id, palette, 8.0).is_err(), "truncated gzip must fail decoding");
    }

    #[tokio::test]
    async fn replacement_tiles_upload_once() {
        let mut manager = test_manager();
        let id = (6, 14, 25);
        manager.uploaded.put(id, 0);
        manager.labels.insert(id, vec![]);
        manager.requested.insert(id);
        manager.render_generation = 1;
        for _ in 0..2 {
            manager.tx.send((1, Ok(FetchedVector {
                id, vertices: vec![], indices: vec![], foreground_vertices: vec![],
                foreground_indices: vec![], labels: vec![],
            }))).unwrap();
        }
        assert_eq!(manager.drain_ready().len(), 1, "replace once, ignore duplicates");
        assert_eq!(manager.uploaded.peek(&id), Some(&1));
        assert!(manager.take_evicted().is_empty());
    }

    #[tokio::test]
    async fn obsolete_tiles_cannot_replace_new_style_or_cancel_new_requests() {
        let mut manager = test_manager();
        let id = (6, 14, 25);
        let old = manager.render_generation;
        manager.set_style(basemap_style::Palette::Light);
        manager.requested.insert(id);
        manager.tx.send((old, Err(id))).unwrap();
        manager.tx.send((old, Ok(FetchedVector { id, vertices: vec![], indices: vec![],
            foreground_vertices: vec![], foreground_indices: vec![], labels: vec![] }))).unwrap();
        assert!(manager.drain_ready().is_empty());
        assert!(manager.requested.contains(&id));
        assert!(!manager.failed.contains_key(&id));
        manager.tx.send((manager.render_generation, Ok(FetchedVector { id, vertices: vec![], indices: vec![],
            foreground_vertices: vec![], foreground_indices: vec![], labels: vec![] }))).unwrap();
        assert_eq!(manager.drain_ready().len(), 1);
    }

    #[tokio::test]
    async fn switching_vector_tiles_off_discards_completions_without_uploading() {
        let mut manager = test_manager();
        let id = (6, 14, 24);
        manager.requested.insert(id);
        manager.speculative = Some(id);
        manager.tx.send((manager.render_generation, Ok(FetchedVector {
            id, vertices: vec![], indices: vec![], foreground_vertices: vec![],
            foreground_indices: vec![], labels: vec![],
        }))).unwrap();
        manager.discard_pending();
        assert!(manager.drain_ready().is_empty());
        assert!(!manager.requested.contains(&id));
        assert!(!manager.uploaded.contains(&id));
        assert!(manager.speculative.is_none());
    }

    #[tokio::test]
    async fn metadata_failure_releases_request_and_backs_off() {
        let mut manager = test_manager();
        manager.template_requested = true;
        manager.template_tx.send(None).unwrap();
        manager.ensure_template();
        assert!(!manager.template_requested);
        assert!(manager.template_failed.is_some());
        manager.template_tx.send(Some("https://example.test/{z}/{x}/{y}".into())).unwrap();
        manager.ensure_template();
        assert!(manager.template.is_some());
        assert!(manager.template_failed.is_none());
    }

    #[test]
    fn regional_labels_keep_major_cities_and_through_routes() {
        let (name, min_zoom, rank, shield) =
            road_label("motorway", "us-interstate", String::new(), "35E".into()).unwrap();
        let mut label = PlaceLabel { world: [0.0, 0.0], name, rank, city: false, shield, min_zoom };
        assert!(!label.visible_at(5.3));
        assert!(label.visible_at(6.0));
        let highway_priority = label.priority();
        label.name = "635".into();
        assert!(!label.visible_at(6.0));
        assert!(label.visible_at(9.6));
        label.city = true;
        label.shield = RoadShield::None;
        label.rank = 2;
        assert!(label.priority() < highway_priority);
        let (place, min_zoom) = place_visibility("town").unwrap();
        label.name = "Greenville".into();
        label.city = place;
        label.min_zoom = min_zoom;
        assert!(label.visible_at(9.5));
        assert!(label.priority() <= 2, "phone maps keep town names");
    }

    #[test]
    fn empty_bytes_yield_background_quad_only() {
        // Not a valid tile: build_tile still emits the background land quad (2 triangles).
        let (verts, indices, foreground, foreground_indices, labels) =
            build_tile(b"", (7, 30, 49), basemap_style::Palette::Dark, 7.0).unwrap();
        assert_eq!(verts.len(), 4);
        assert_eq!(indices.len(), 6);
        assert!(labels.is_empty());
        assert!(foreground.is_empty() && foreground_indices.is_empty());
    }

    /// The hybrid overlay draws no background, so it must emit nothing at all for a tile with no
    /// features — otherwise every hybrid tile would be a solid quad over the satellite imagery.
    #[test]
    fn overlay_palette_emits_no_background_quad() {
        let (verts, indices, _, _, _) =
            build_tile(b"", (7, 30, 49), basemap_style::Palette::HybridOverlay, 7.0).unwrap();
        assert!(verts.is_empty());
        assert!(indices.is_empty());
    }

    #[test]
    fn template_fill() {
        assert_eq!(
            fill_template("https://x/planet/SNAP/{z}/{x}/{y}.pbf", 7, 30, 49),
            "https://x/planet/SNAP/7/30/49.pbf"
        );
    }

    #[test]
    fn road_shields_have_alternatives_on_each_component() {
        use geo_types::{Geometry, LineString, MultiLineString};
        let line = LineString::from(vec![(0.0, 0.0), (1.0, 0.0), (100.0, 0.0)]);
        assert_eq!(road_anchors(&Geometry::LineString(line.clone()), 48.0),
            vec![(50.0, 0.0), (25.0, 0.0), (75.0, 0.0)]);
        assert_eq!(road_anchors(&Geometry::LineString(line.clone()), 150.0), vec![(50.0, 0.0)]);
        let other = LineString::from(vec![(0.0, 10.0), (100.0, 10.0)]);
        let anchors = road_anchors(&Geometry::MultiLineString(MultiLineString(vec![line, other])), 48.0);
        assert_eq!(anchors.len(), 6);
        assert!(anchors.contains(&(50.0, 10.0)));
        assert!(road_anchors(&Geometry::LineString(LineString::from(vec![(0.0, 0.0), (0.0, 0.0)])), 48.0).is_empty());
    }

    #[tokio::test]
    async fn regional_overview_uses_native_tile_detail_before_route_shields() {
        let manager = test_manager();
        let viewport = (905.0, 1029.0);
        let mut camera = Camera::at_lonlat(-99.47843, 32.77719, 5.00249);
        let overview = manager.visible(&camera, viewport);
        assert!(!overview.is_empty() && overview.iter().all(|tile| tile.id.0 == 5));
        let finer = tile_cover(&camera, viewport, MAX_VECTOR_Z, 1.0);
        assert!(overview.len() < finer.len());
        camera.zoom = 6.0;
        assert!(manager.visible(&camera, viewport).iter().all(|tile| tile.id.0 == 6));
    }

    #[test]
    fn road_labels_survive_tiles_without_places() {
        // MVT with one interstate line and no `place` layer.
        let bytes = &[
            26, 102, 10, 19, 116, 114, 97, 110, 115, 112, 111, 114, 116, 97, 116, 105, 111, 110, 95, 110,
            97, 109, 101, 18, 18, 18, 6, 0, 0, 1, 1, 2, 2, 24, 2, 34, 6, 9, 20, 20,
            10, 20, 0, 26, 5, 99, 108, 97, 115, 115, 26, 7, 110, 101, 116, 119, 111, 114, 107, 26,
            3, 114, 101, 102, 34, 10, 10, 8, 109, 111, 116, 111, 114, 119, 97, 121, 34, 15, 10, 13,
            117, 115, 45, 105, 110, 116, 101, 114, 115, 116, 97, 116, 101, 34, 4, 10, 2, 51, 53, 40,
            128, 32, 120, 2,
        ];
        let (_, _, _, _, labels) = build_tile(bytes, (5, 7, 12), basemap_style::Palette::Dark, 5.0).unwrap();
        assert_eq!(labels.len(), 3);
        assert_eq!(labels[0].name, "35");
        assert_eq!(labels[0].shield, RoadShield::Interstate);
        assert!(!labels[0].visible_at(5.3));
        assert!(labels[0].visible_at(6.0));
        let hidden = basemap_style::MapDetailStyle { show_city_roads: false, ..Default::default() };
        let (_, _, _, _, hidden_labels) = build_tile_detail(bytes, (5,7,12), basemap_style::Palette::Dark,
            5.0, crate::settings::Theme::Dark, false, hidden).unwrap();
        assert!(hidden_labels.is_empty());
    }

    #[test]
    fn road_labels_prefer_highway_refs_and_keep_street_names() {
        assert_eq!(place_visibility("town"), Some((true, 6.0)));
        assert_eq!(place_visibility("village"), Some((false, 8.5)));
        assert_eq!(
            road_label(
                "motorway",
                "us-interstate",
                "Stemmons Freeway".into(),
                "35E".into()
            ),
            Some(("35E".into(), 6.0, 100, RoadShield::Interstate))
        );
        assert_eq!(
            road_label("trunk", "us-highway", String::new(), "281".into()),
            Some(("281".into(), 6.0, 110, RoadShield::Us))
        );
        assert_eq!(
            road_label("primary", "us-state", String::new(), "171".into()),
            Some(("171".into(), 8.0, 120, RoadShield::State))
        );
        assert_eq!(
            road_label("minor", "", "Main Street".into(), String::new()),
            Some((
                "Main Street".into(),
                14.0,
                160,
                RoadShield::None
            ))
        );
    }

}

#[cfg(test)]
mod label_transition_tests {
    use super::*;
    #[test]
    fn label_keeps_its_visibility_until_zoom_decisively_leaves_the_threshold() {
        let l=PlaceLabel { world:[0.2,0.2],name:"Test town".into(),rank:1,city:true,shield:RoadShield::None,min_zoom:9.0 };
        assert!(!l.visible_stable(9.01,false));assert!(l.visible_stable(9.13,false));
        assert!(l.visible_stable(8.9,true));assert!(!l.visible_stable(8.87,true));
    }
}
