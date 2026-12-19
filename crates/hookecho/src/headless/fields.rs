//! Rendering commands for gridded weather products.

use super::gpu::{render_to_png, render_to_png_stamped};
use super::{
    cam_or_env, extras, national_basemap, screen_labels, size, stamp_time, warnings_overlay,
};
use crate::render::MapCallback;
use wxdata::level2::Moment;

/// Fetch the latest MRMS national mosaic and render it over CONUS.
pub fn run_mrms(out_path: &str) -> anyhow::Result<()> {
    use crate::render::{mercator::lonlat_to_world, MrmsUpload};
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let field = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::mrms::fetch_latest(&client, wxdata::mrms::REFLECTIVITY).await
    })?;
    println!(
        "mrms grid {}x{}  lon [{:.2},{:.2}]  lat [{:.2},{:.2}]  time {}",
        field.nx,
        field.ny,
        field.lon_west,
        field.lon_east,
        field.lat_south,
        field.lat_north,
        field.time
    );
    let valid = field.values.iter().filter(|v| !v.is_nan()).count();
    let vmax = field
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MIN, f32::max);
    println!("valid gates: {valid}  max dBZ: {vmax:.1}");

    let (vmin, vspan_max) = Moment::Reflectivity.value_range();
    let span = (vspan_max - vmin).max(f32::EPSILON);
    let data: Vec<u8> = field
        .values
        .iter()
        .map(|&v| {
            if v.is_nan() {
                0
            } else {
                (2.0 + ((v - vmin) / span).clamp(0.0, 1.0) * 253.0) as u8
            }
        })
        .collect();
    let table = crate::colormap::default_table(Moment::Reflectivity);
    let (wx0, wy0) = lonlat_to_world(field.lon_west, field.lat_north);
    let (wx1, wy1) = lonlat_to_world(field.lon_east, field.lat_south);
    let upload = MrmsUpload {
        rgba: false,
        data: data.into(),
        nx: field.nx as u32,
        ny: field.ny as u32,
        world_min: [wx0 as f32, wy0 as f32],
        world_max: [wx1 as f32, wy1 as f32],
        uniform: [
            field.lon_west as f32,
            field.lat_north as f32,
            field.lon_east as f32,
            field.lat_south as f32,
            field.nx as f32,
            field.ny as f32,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
        lut: crate::colormap::bake_lut(table, (vmin, vspan_max), None).to_vec(),
    };

    let camera = cam_or_env(-97.0, 38.0, 4.0);
    let (new_tiles, visible, new_vector_tiles, visible_vector, place_labels) =
        national_basemap(&rt, &camera);
    let (center, scale) = camera.world_to_clip_uniform((size() as f32, size() as f32));
    // Same opt-in as the site renders: bare mosaic for the CLI verifier, warnings and a caption
    // for the one the server publishes.
    let client = reqwest::Client::new();
    let overlay = extras()
        .then(|| warnings_overlay(&rt, &client, camera.zoom))
        .flatten();
    let stamp = extras().then(|| crate::chrome::Stamp {
        caption: format!(
            "MRMS composite reflectivity · {} · hookecho.io",
            stamp_time(&field.time)
        ),
        bar: Some(crate::chrome::Bar {
            table: table.clone(),
            unit: Moment::Reflectivity.units(),
        }),
        // The same city names the site frames carry — a continental mosaic with no place on it
        // is a shape, not a map.
        labels: screen_labels(&place_labels, &camera, (size() as f32, size() as f32)),
    });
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
        draw_overlay: overlay.is_some(),
        warning_overlay: None, alert_opacity: 1.0,
        overlay_upload: overlay,
        field_uploads: vec![(crate::render::FieldLayer::Mrms, upload)],
        field_draws: vec![(crate::render::FieldLayer::Mrms, 1.0)],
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
    render_to_png_stamped(&rt, cb, out_path, stamp.as_ref())
}

/// Fetch + render one index-mapped national field layer (rotation / MESH / AzShear) over CONUS,
/// printing grid stats. `slug` = rotation30|rotation60|rotation120|mesh|azshear.
pub fn run_field(slug: &str, out_path: &str) -> anyhow::Result<()> {
    use crate::render::FieldLayer as FL;
    let (product, layer): (String, FL) = match slug {
        "rotation30" => (wxdata::mrms::rotation_track(30).to_string(), FL::Rotation),
        "rotation60" => (wxdata::mrms::rotation_track(60).to_string(), FL::Rotation),
        "rotation120" => (wxdata::mrms::rotation_track(120).to_string(), FL::Rotation),
        "mesh" => (wxdata::mrms::MESH.to_string(), FL::Mesh),
        "azshear" => (wxdata::mrms::AZSHEAR.to_string(), FL::AzShear),
        "qpe1h" => (wxdata::mrms::QPE_01H.to_string(), FL::Qpe1h),
        "qpe24h" => (wxdata::mrms::QPE_24H.to_string(), FL::Qpe24h),
        "preciptype" => (wxdata::mrms::PRECIP_TYPE.to_string(), FL::PrecipType),
        "flashflood" => (wxdata::mrms::FLASH_ARI30.to_string(), FL::FlashFlood),
        "hailswath" => (wxdata::mrms::MESH_1440.to_string(), FL::HailSwath),
        other => anyhow::bail!("unknown field slug '{other}' (rotation30|rotation60|rotation120|mesh|azshear|qpe1h|qpe24h|preciptype|flashflood|hailswath)"),
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let field = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::mrms::fetch_latest(&client, &product).await
    })?;
    let nonzero = field
        .values
        .iter()
        .filter(|v| !v.is_nan() && v.abs() > 0.0)
        .count();
    let vmax = field
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MIN, f32::max);
    println!(
        "{slug} grid {}x{}  nonzero: {}  max: {:.4}  time {}",
        field.nx, field.ny, nonzero, vmax, field.time
    );

    let field = field.decimated(8192); // fit oversized (14000×7000) rotation/AzShear grids
    let upload = crate::app::field_upload_indexed(layer, &field);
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
        field_uploads: vec![(layer, upload)],
        field_draws: vec![(layer, 1.0)],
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

/// Nearest-cell value at a lat/lon, for the spot checks the headless renderers print.
fn spot(f: &wxdata::mrms::MrmsField, lon: f64, lat: f64) -> Option<f32> {
    if f.nx < 2 || f.ny < 2 {
        return None;
    }
    let dx = (f.lon_east - f.lon_west) / (f.nx - 1) as f64;
    let dy = (f.lat_north - f.lat_south) / (f.ny - 1) as f64;
    let col = ((lon - f.lon_west) / dx).round() as isize;
    let row = ((f.lat_north - lat) / dy).round() as isize;
    if col < 0 || row < 0 || col as usize >= f.nx || row as usize >= f.ny {
        return None;
    }
    Some(f.values[row as usize * f.nx + col as usize])
}

/// Render one global-model field. `--headless-global <gfs|ecmwf> <slug> <out.png>`, with the
/// camera from `HOOKECHO_CAM` — which is how the dateline gets checked (a global grid that hasn't
/// been wrapped to −180..180 draws one quad across the entire map).
pub fn run_global(model: &str, slug: &str, out_path: &str) -> anyhow::Result<()> {
    use crate::render::FieldLayer as FL;
    use wxdata::global::{GlobalField, GlobalModel};
    let model = match model {
        "ecmwf" => GlobalModel::Ecmwf,
        "gefs" | "gefs-mean" => GlobalModel::GefsMean,
        "gefs-spread" => GlobalModel::GefsSpread,
        value if value.starts_with("gefs-member-") => GlobalModel::GefsMember(
            value[12..]
                .parse()
                .map_err(|_| anyhow::anyhow!("invalid GEFS member: {value}"))?,
        ),
        "gfs" => GlobalModel::Gfs,
        other => anyhow::bail!(
            "unknown global model '{other}' (gfs|gefs|gefs-spread|gefs-member-0..30|ecmwf)"
        ),
    };
    let gfield = GlobalField::from_slug(slug)
        .ok_or_else(|| anyhow::anyhow!("unknown global field '{slug}'"))?;
    let layer = match gfield {
        GlobalField::Mslp => FL::GlobalMslp,
        GlobalField::Height500 => FL::GlobalHeight500,
        GlobalField::Temp2m => FL::GlobalTemp2m,
        GlobalField::Dewpoint2m => FL::GlobalDewpoint2m,
        GlobalField::Wind10m => FL::GlobalWind10m,
        GlobalField::Precip => FL::GlobalPrecip,
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let fc = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::global::fetch(&client, model, gfield, 0).await
    })?;
    let field = fc.field;
    let finite = field.values.iter().filter(|v| v.is_finite()).count();
    let mean = field.values.iter().filter(|v| v.is_finite()).sum::<f32>() / finite.max(1) as f32;
    println!(
        "{} {slug}: {}x{} lon {:.2}..{:.2} lat {:.2}..{:.2} finite {finite} mean {mean:.2} valid {}",
        model.label(),
        field.nx,
        field.ny,
        field.lon_west,
        field.lon_east,
        field.lat_south,
        field.lat_north,
        fc.run
    );
    // Spot values at three well-separated points: a shifted or flipped grid has the right mean
    // and the wrong map, and only a named location catches that.
    for (lon, lat) in [(-97.0, 38.0), (0.0, 51.5), (140.0, -35.0)] {
        println!("  at {lon:.0},{lat:.0}: {:?}", spot(&field, lon, lat));
    }
    anyhow::ensure!(finite > 0, "global field decoded to nothing");
    anyhow::ensure!(
        field.lon_west >= -180.5 && field.lon_east <= 180.5,
        "global grid was not wrapped into -180..180 ({}..{})",
        field.lon_west,
        field.lon_east
    );

    let upload = crate::app::field_upload_indexed(layer, &field);
    let camera = cam_or_env(0.0, 20.0, 2.0);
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
        field_uploads: vec![(layer, upload)],
        field_draws: vec![(layer, 1.0)],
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

/// Render the model-difference layer. `--headless-diff <field-slug> <out.png>` — the same two
/// fetches and the same subtract the app does, so the layer is checkable without a window.
pub fn run_diff(slug: &str, out_path: &str) -> anyhow::Result<()> {
    use crate::fielddiff::DiffField;
    use crate::render::FieldLayer as FL;
    use wxdata::global::{GlobalField, GlobalModel};
    let field = DiffField::ALL
        .into_iter()
        .find(|f| f.slug() == slug)
        .ok_or_else(|| anyhow::anyhow!("unknown difference field '{slug}'"))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let (a, b, label_a, label_b) = rt.block_on(async {
        let client = reqwest::Client::new();
        match field {
            DiffField::Global(kind) => {
                let g: GlobalField = kind.into();
                let gfs = wxdata::global::fetch(&client, GlobalModel::Gfs, g, 0).await?;
                let ecmwf = wxdata::global::fetch(&client, GlobalModel::Ecmwf, g, 0).await?;
                let (va, vb) = (gfs.valid().to_string(), ecmwf.valid().to_string());
                anyhow::Ok((gfs.field, ecmwf.field, va, vb))
            }
            DiffField::Cape | DiffField::Srh => {
                let (var, level, min_valid) = match field {
                    DiffField::Srh => ("HLCY", "3000-0 m above ground", f64::NEG_INFINITY),
                    _ => ("CAPE", "surface", 0.0),
                };
                let hrrr = wxdata::hrrr::fetch_field(
                    &client,
                    wxdata::hrrr::Model::Hrrr,
                    var,
                    level,
                    0,
                    min_valid,
                )
                .await?;
                let rap = wxdata::hrrr::fetch_field(
                    &client,
                    wxdata::hrrr::Model::Rap,
                    var,
                    level,
                    0,
                    min_valid,
                )
                .await?;
                let (va, vb) = (hrrr.run.to_string(), rap.run.to_string());
                anyhow::Ok((hrrr.field, rap.field, va, vb))
            }
        }
    })?;
    let (na, nb) = field.pair();
    let d = crate::fielddiff::diff(&a, &b)
        .ok_or_else(|| anyhow::anyhow!("the two models cover nothing in common"))?;
    let mut finite: Vec<f32> = d.values.iter().copied().filter(|v| v.is_finite()).collect();
    finite.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // Percentiles, not just the extremes: two reduction schemes always disagree wildly over high
    // terrain, and the tails say nothing about whether the field is right.
    let (lo, hi) = (
        finite.first().copied().unwrap_or(f32::NAN),
        finite.last().copied().unwrap_or(f32::NAN),
    );
    let pct = |q: f64| finite[((finite.len() - 1) as f64 * q) as usize];
    println!(
        "{na} ({label_a}) − {nb} ({label_b}) {slug}: {}x{} of {} finite, \
         spread {:.2}..{:.2}, middle 90% {:.2}..{:.2}, median {:.2} {}",
        d.nx,
        d.ny,
        finite.len(),
        lo * field.input_scale(),
        hi * field.input_scale(),
        pct(0.05) * field.input_scale(),
        pct(0.95) * field.input_scale(),
        pct(0.50) * field.input_scale(),
        field.units()
    );
    anyhow::ensure!(!finite.is_empty(), "the difference decoded to nothing");

    let (range, deadband) = field.range();
    let scale = field.input_scale();
    let upload = crate::app::field_index_upload(
        &d,
        |v| crate::fielddiff::diff_index(v * scale, range),
        crate::fielddiff::diverging_lut(range, deadband),
    );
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
        field_uploads: vec![(FL::ModelDiff, upload)],
        field_draws: vec![(FL::ModelDiff, 1.0)],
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

/// Fetch a gridded L3 product, print stats, render centered on the site.
pub fn run_l3grid(kind: &str, site: &str, out_path: &str) -> anyhow::Result<()> {
    use crate::render::FieldLayer as FL;
    let layer = match kind {
        "dvl" => FL::Vil,
        "eet" => FL::EchoTops,
        "hhc" => FL::Hca,
        "daa" => FL::Daa,
        "oha" => FL::Oha,
        "dsa" => FL::Dsa,
        other => anyhow::bail!("unknown l3grid kind '{other}' (dvl|eet|hhc|daa|oha|dsa)"),
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let field = rt.block_on(async {
        let client = reqwest::Client::new();
        match layer {
            FL::Vil => wxdata::level3::fetch_dvl(&client, site).await,
            FL::Hca => wxdata::level3::fetch_hhc(&client, site).await,
            FL::Daa => wxdata::level3::fetch_daa_frame(&client, site).await.map(|f| f.field().clone()),
            FL::Oha => wxdata::level3::fetch_oha_frame(&client, site).await.map(|f| f.field().clone()),
            FL::Dsa => wxdata::level3::fetch_dsa_frame(&client, site).await.map(|f| f.field().clone()),
            _ => wxdata::level3::fetch_eet(&client, site).await,
        }
    });
    let field = field.ok_or_else(|| anyhow::anyhow!("no {kind} grid for {site}"))?;
    let filled = field.values.iter().filter(|v| !v.is_nan()).count();
    let vmax = field
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MIN, f32::max);
    println!(
        "{kind} {site} grid {}x{}  lon[{:.2},{:.2}] lat[{:.2},{:.2}]  filled {}  max {:.2}",
        field.nx,
        field.ny,
        field.lon_west,
        field.lon_east,
        field.lat_south,
        field.lat_north,
        filled,
        vmax
    );
    let (clon, clat) = (
        (field.lon_west + field.lon_east) * 0.5,
        (field.lat_north + field.lat_south) * 0.5,
    );
    let upload = crate::app::field_upload_indexed(layer, &field);
    let camera = cam_or_env(clon, clat, 7.0);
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
        field_uploads: vec![(layer, upload)],
        field_draws: vec![(layer, 1.0)],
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

/// Fetch + regrid an HRRR environment field (CAPE/SRH), print stats, render over CONUS (feature T).
pub fn run_env(slug: &str, out_path: &str) -> anyhow::Result<()> {
    use crate::render::FieldLayer as FL;
    let (var, level, min_valid, layer): (&str, &str, f64, FL) = match slug {
        "sbcape" => ("CAPE", "surface", 0.0, FL::Cape),
        "mlcape" => ("CAPE", "90-0 mb above ground", 0.0, FL::Cape),
        "srh1" => ("HLCY", "1000-0 m above ground", f64::NEG_INFINITY, FL::Srh),
        "srh3" => ("HLCY", "3000-0 m above ground", f64::NEG_INFINITY, FL::Srh),
        other => anyhow::bail!("unknown env slug '{other}' (sbcape|mlcape|srh1|srh3)"),
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let fc = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::hrrr::fetch_field(&client, wxdata::hrrr::Model::Hrrr, var, level, 0, min_valid)
            .await
    })?;
    let f = &fc.field;
    let filled = f.values.iter().filter(|v| !v.is_nan()).count();
    let vmax = f
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MIN, f32::max);
    let vmin = f
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MAX, f32::min);
    println!(
        "{slug} ({var}:{level}) regrid {}x{}  filled {}  range [{:.1},{:.1}]  run {} valid {}",
        f.nx,
        f.ny,
        filled,
        vmin,
        vmax,
        fc.run.format("%Y-%m-%d %HZ"),
        fc.valid().format("%Y-%m-%d %H:%MZ")
    );

    let upload = crate::app::field_upload_indexed(layer, f);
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
        field_uploads: vec![(layer, upload)],
        field_draws: vec![(layer, 1.0)],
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

/// Fetch + regrid an HRRR reflectivity forecast for `fcst_hour`, print stats, render over CONUS.
pub fn run_hrrr(fcst_hour: u8, out_path: &str) -> anyhow::Result<()> {
    run_hrrr_layer(crate::render::FieldLayer::Hrrr, fcst_hour, out_path)
}

/// Render any HRRR-backed field layer (future radar, rotation tracks, smoke) for `fcst_hour`,
/// printing grid stats first — decoded ranges are how a units mistake gets caught before it
/// reaches the map.
pub fn run_hrrr_layer(
    layer: crate::render::FieldLayer,
    fcst_hour: u8,
    out_path: &str,
) -> anyhow::Result<()> {
    use crate::render::{mercator::lonlat_to_world, FieldLayer, MrmsUpload};
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let fc = rt.block_on(async {
        let client = reqwest::Client::new();
        match layer {
            FieldLayer::UpdraftHelicity => {
                wxdata::hrrr::fetch_field_swath(
                    &client,
                    "MXUPHL",
                    "5000-2000 m above ground",
                    fcst_hour.max(1),
                    0.0,
                )
                .await
            }
            FieldLayer::Smoke => {
                wxdata::hrrr::fetch_field(
                    &client,
                    wxdata::hrrr::Model::Hrrr,
                    "MASSDEN",
                    "8 m above ground",
                    fcst_hour,
                    0.0,
                )
                .await
            }
            _ => wxdata::hrrr::fetch_forecast(&client, fcst_hour).await,
        }
    })?;
    let f = &fc.field;
    if layer != FieldLayer::Hrrr {
        let vmax = f
            .values
            .iter()
            .cloned()
            .filter(|v| !v.is_nan())
            .fold(f32::MIN, f32::max);
        let ramp = crate::render::field_ramps::ramp_for(layer);
        println!(
            "{:?} F+{}h  {}x{}  filled {}  max {:.3}{}  run {}",
            layer,
            fc.fcst_hour,
            f.nx,
            f.ny,
            f.values.iter().filter(|v| !v.is_nan()).count(),
            ramp.map_or(vmax, |r| r.display(vmax)),
            ramp.map(|r| format!(" {}", r.units)).unwrap_or_default(),
            fc.run.format("%Y-%m-%d %HZ"),
        );
        let data: Vec<u8> = f
            .values
            .iter()
            .map(|&v| ramp.map_or(0, |r| if v.is_nan() { 0 } else { r.index(v) }))
            .collect();
        let lut = match ramp.map(|r| &r.scale) {
            Some(crate::render::field_ramps::FieldScale::Ramp { stops, .. }) => {
                crate::render::field_ramps::bake_ramp_lut(stops, ramp.unwrap().alpha)
            }
            _ => vec![0u8; 256 * 4],
        };
        let (wx0, wy0) = lonlat_to_world(f.lon_west, f.lat_north);
        let (wx1, wy1) = lonlat_to_world(f.lon_east, f.lat_south);
        let upload = MrmsUpload {
            rgba: false,
            data: data.into(),
            nx: f.nx as u32,
            ny: f.ny as u32,
            world_min: [wx0 as f32, wy0 as f32],
            world_max: [wx1 as f32, wy1 as f32],
            uniform: [
                f.lon_west as f32,
                f.lat_north as f32,
                f.lon_east as f32,
                f.lat_south as f32,
                f.nx as f32,
                f.ny as f32,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
            ],
            lut,
        };
        return render_field_png(&rt, layer, upload, out_path);
    }
    let valid = f.values.iter().filter(|v| !v.is_nan()).count();
    let vmax = f
        .values
        .iter()
        .cloned()
        .filter(|v| !v.is_nan())
        .fold(f32::MIN, f32::max);
    println!(
        "HRRR F+{}h regrid {}x{}  lon[{:.1},{:.1}] lat[{:.1},{:.1}]  filled {}  max {:.1} dBZ  run {} valid {}",
        fc.fcst_hour, f.nx, f.ny, f.lon_west, f.lon_east, f.lat_south, f.lat_north, valid, vmax,
        fc.run.format("%Y-%m-%d %HZ"), fc.valid().format("%Y-%m-%d %H:%MZ")
    );

    // Reflectivity index mapping (mirrors app::mrms_upload) with the default REF palette.
    let (vmin, vspan_max) = Moment::Reflectivity.value_range();
    let span = (vspan_max - vmin).max(f32::EPSILON);
    let data: Vec<u8> = f
        .values
        .iter()
        .map(|&v| {
            if v.is_nan() {
                0
            } else {
                (2.0 + ((v - vmin) / span).clamp(0.0, 1.0) * 253.0) as u8
            }
        })
        .collect();
    let table = crate::colormap::default_table(Moment::Reflectivity);
    let (wx0, wy0) = lonlat_to_world(f.lon_west, f.lat_north);
    let (wx1, wy1) = lonlat_to_world(f.lon_east, f.lat_south);
    let upload = MrmsUpload {
        rgba: false,
        data: data.into(),
        nx: f.nx as u32,
        ny: f.ny as u32,
        world_min: [wx0 as f32, wy0 as f32],
        world_max: [wx1 as f32, wy1 as f32],
        uniform: [
            f.lon_west as f32,
            f.lat_north as f32,
            f.lon_east as f32,
            f.lat_south as f32,
            f.nx as f32,
            f.ny as f32,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
        lut: crate::colormap::bake_lut(table, (vmin, vspan_max), None).to_vec(),
    };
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
        field_uploads: vec![(FieldLayer::Hrrr, upload)],
        field_draws: vec![(FieldLayer::Hrrr, 1.0)],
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

/// Draw one prepared gridded field over the national basemap and save it.
fn render_field_png(
    rt: &tokio::runtime::Runtime,
    layer: crate::render::FieldLayer,
    upload: crate::render::MrmsUpload,
    out_path: &str,
) -> anyhow::Result<()> {
    let camera = cam_or_env(-97.0, 38.0, 4.0);
    let (new_tiles, visible, new_vector_tiles, visible_vector, _place_labels) =
        national_basemap(rt, &camera);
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
        field_uploads: vec![(layer, upload)],
        field_draws: vec![(layer, 1.0)],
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
    render_to_png(rt, cb, out_path)
}
