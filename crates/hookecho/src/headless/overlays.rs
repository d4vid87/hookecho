//! Vector overlay and placefile rendering.

use super::gpu::render_to_png;
use super::{cam_or_env, national_basemap, size};
use crate::overlay_build;
use crate::render::{mercator::Camera, MapCallback, OverlayUpload};

/// Parse a local GRLevelX placefile, tessellate its lines/polygons, and render them centered on
/// their bounding box to a PNG (verifies the parser + overlay tessellation windowless).
pub fn run_placefile(path: &str, out_path: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let text = std::fs::read_to_string(path)?;
    let pf = wxdata::placefile::parse(&text);
    println!(
        "placefile '{}': {} items, refresh {}s",
        pf.title,
        pf.items.len(),
        pf.refresh_secs
    );

    // Center on the mean of all vertex coordinates.
    use wxdata::placefile::PlaceKind;
    let mut sum = [0.0f64; 2];
    let mut n = 0u32;
    let mut acc = |lon: f64, lat: f64| {
        sum[0] += lon;
        sum[1] += lat;
        n += 1;
    };
    for it in &pf.items {
        // Object bodies are pixel offsets, not positions — their anchor is the coordinate.
        if let Some(a) = it.anchor {
            acc(a[0], a[1]);
            continue;
        }
        match &it.kind {
            PlaceKind::Line { pts, .. } => pts.iter().for_each(|p| acc(p[0], p[1])),
            PlaceKind::Triangles { verts } => verts.iter().for_each(|(p, _)| acc(p[0], p[1])),
            PlaceKind::Image { verts, .. } => verts.iter().for_each(|(p, _)| acc(p[0], p[1])),
            PlaceKind::Polygon { rings, .. } => {
                rings.iter().flatten().for_each(|p| acc(p[0], p[1]))
            }
            PlaceKind::Text { pos, .. } | PlaceKind::Icon { pos, .. } => acc(pos[0], pos[1]),
        }
    }
    anyhow::ensure!(n > 0, "placefile has no coordinates");
    let (clon, clat) = (sum[0] / n as f64, sum[1] / n as f64);

    let zoom = 8.0;
    let camera = Camera::at_lonlat(clon, clat, zoom);
    let items: Vec<(&wxdata::placefile::PlaceItem, f32)> =
        pf.items.iter().map(|i| (i, 1.0)).collect();
    let mut geom = overlay_build::OverlayGeom::default();
    overlay_build::append_placefiles(&mut geom, &items, zoom);
    println!(
        "tessellated {} verts / {} indices",
        geom.vertices.len(),
        geom.indices.len()
    );

    let (center, scale) = camera.world_to_clip_uniform((size() as f32, size() as f32));
    let cb = MapCallback {
        pane: 0,
        retain_only_pane: None, live_pane_count: None,
        radar_preload: None,
        field_paint: None,
        camera_center: center,
        camera_scale: scale,
            globe: [0.0; 4],
            planar: [1.0, 0.0, 1.0, 0.0],
        world_per_pixel: camera.world_per_pixel() as f32,
        basemap_key: 0,
        vector_over_raster: false,
        new_tiles: Vec::new(),
        visible: Vec::new(),
        radar_upload: None,
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: false,
        overlay_upload: Some(OverlayUpload {
            vertices: geom.vertices,
            indices: geom.indices,
        }),
        draw_overlay: true,
        warning_overlay: None, alert_opacity: 1.0,
        field_uploads: Vec::new(),
        field_draws: Vec::new(),
        clear_tiles: false,
        drop_tiles: Vec::new(),
        drop_fields: Vec::new(),
        new_vector_tiles: Vec::new(),
        visible_vector: Vec::new(),
        clear_vector: false,
        drop_vector_tiles: Vec::new(),
        wind_upload: None,
        wind: None,
    };
    render_to_png(&rt, cb, out_path)
}

/// Fetch live severe-weather overlays and render them over CONUS to a PNG.
pub fn run_overlay(out_path: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let (alerts, outlook) = rt.block_on(async {
        let client = reqwest::Client::new();
        let alerts = wxdata::alerts::fetch_active(&client, &[])
            .await
            .unwrap_or_default();
        let outlook = wxdata::spc::fetch_outlook(&client, 1)
            .await
            .unwrap_or_default();
        (alerts, outlook)
    });
    let mut features = outlook;
    features.extend(alerts);
    println!("overlay features: {}", features.len());

    let zoom = 4.0;
    let camera = cam_or_env(-97.0, 38.0, zoom); // CONUS center
    let (new_tiles, visible, new_vector_tiles, visible_vector, _place_labels) =
        national_basemap(&rt, &camera);
    let geom = overlay_build::build(&features, zoom);
    println!(
        "tessellated {} verts / {} indices",
        geom.vertices.len(),
        geom.indices.len()
    );

    let (center, scale) = camera.world_to_clip_uniform((size() as f32, size() as f32));
    let cb = MapCallback {
        pane: 0,
        retain_only_pane: None, live_pane_count: None,
        radar_preload: None,
        field_paint: None,
        camera_center: center,
        camera_scale: scale,
            globe: [0.0; 4],
            planar: [1.0, 0.0, 1.0, 0.0],
        world_per_pixel: camera.world_per_pixel() as f32,
        basemap_key: 0,
        vector_over_raster: false,
        new_tiles,
        visible,
        radar_upload: None,
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: false,
        overlay_upload: Some(OverlayUpload {
            vertices: geom.vertices,
            indices: geom.indices,
        }),
        draw_overlay: true,
        warning_overlay: None, alert_opacity: 1.0,
        field_uploads: Vec::new(),
        field_draws: Vec::new(),
        clear_tiles: false,
        drop_tiles: Vec::new(),
        drop_fields: Vec::new(),
        new_vector_tiles,
        visible_vector,
        clear_vector: false,
        drop_vector_tiles: Vec::new(),
        wind_upload: None,
        wind: None,
    };
    render_to_png(&rt, cb, out_path)
}

/// Fetch the latest MRMS lightning-density mosaic, print stats, and render it over CONUS.
pub fn run_lightning(out_path: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let field = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::mrms::fetch_latest(&client, wxdata::mrms::LIGHTNING).await
    })?;
    let nonzero = field
        .values
        .iter()
        .filter(|v| !v.is_nan() && **v > 0.0)
        .count();
    let vmax = field
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MIN, f32::max);
    println!(
        "lightning grid {}x{}  nonzero cells: {}  max density: {:.3} strikes/km2/min  time {}",
        field.nx, field.ny, nonzero, vmax, field.time
    );

    let upload = crate::app::lightning_upload(&field);
    let camera = cam_or_env(-97.0, 38.0, 4.0);
    let (new_tiles, visible, new_vector_tiles, visible_vector, _place_labels) =
        national_basemap(&rt, &camera);
    let (center, scale) = camera.world_to_clip_uniform((size() as f32, size() as f32));
    let cb = MapCallback {
        pane: 0,
        retain_only_pane: None, live_pane_count: None,
        radar_preload: None,
        field_paint: None,
        camera_center: center,
        camera_scale: scale,
            globe: [0.0; 4],
            planar: [1.0, 0.0, 1.0, 0.0],
        world_per_pixel: camera.world_per_pixel() as f32,
        basemap_key: 0,
        vector_over_raster: false,
        new_tiles,
        visible,
        radar_upload: None,
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: false,
        overlay_upload: None,
        draw_overlay: false,
        warning_overlay: None, alert_opacity: 1.0,
        field_uploads: vec![(crate::render::FieldLayer::Lightning, upload)],
        field_draws: vec![(crate::render::FieldLayer::Lightning, 1.0)],
        clear_tiles: false,
        drop_tiles: Vec::new(),
        drop_fields: Vec::new(),
        new_vector_tiles,
        visible_vector,
        clear_vector: false,
        drop_vector_tiles: Vec::new(),
        wind_upload: None,
        wind: None,
    };
    render_to_png(&rt, cb, out_path)
}
